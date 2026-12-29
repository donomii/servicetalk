"""Native lifecycle acceptance; no launcher, source checkout or executable PATH."""
import http.server
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import tempfile
import threading
import time
import unittest

from integration import ROOT, free_port, request, send

BINARY = Path(os.environ.get('ST_NATIVE_BINARY', ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'))


class RustClusterTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.binary = self.path / 'smalltalk-rs'
        shutil.copy2(BINARY, self.binary)
        self.processes = []
        self.addCleanup(self.stop_all)
        self.logs = []
        self.config = self.path / 'cluster.json'
        sockets = [socket.socket(), socket.socket()]
        for sock in sockets:
            sock.bind(('127.0.0.1', 0))
        self.base, self.front = [sock.getsockname()[1] for sock in sockets]
        for sock in sockets:
            sock.close()
        self.services = [dict(name='front', role='facade', port=self.front, peer='base'),
                         dict(name='base', role='counter', port=self.base)]
        self.write()

    def write(self):
        self.config.write_text(json.dumps(dict(services=self.services)))

    def launch(self, prepare=None):
        log = self.path / f'cluster-{len(self.processes)}.log'
        with log.open('w') as output:
            process = subprocess.Popen([str(self.binary), 'cluster', str(self.config)],
                cwd=self.path, env={'PATH': '/nonexistent', 'ST_NAME': 'inherited-name',
                                   'ST_DATA_DIR': str(self.path / 'inherited-state')},
                stdout=output, stderr=output, preexec_fn=prepare)
        self.processes.append(process)
        self.logs.append(log)
        return process, log

    def stop_all(self):
        for process in self.processes:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=12)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                for log in self.logs:
                    for pid in self.pids(log):
                        try:
                            os.killpg(pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                self.fail('native launcher failed to clean up')

    def pids(self, log):
        return [int(pid) for pid in re.findall(r'^ready .* pid=(\d+)$', log.read_text(), re.M)]

    def wait_ready(self, process, log):
        deadline = time.monotonic() + 15
        while process.poll() is None and time.monotonic() < deadline:
            if 'Cluster ready.' in log.read_text():
                return
            time.sleep(.02)
        self.fail(log.read_text())

    def stopped(self, log):
        for pid in self.pids(log):
            with self.assertRaises(ProcessLookupError):
                os.killpg(pid, 0)
        for service in self.services:
            with socket.socket() as listener:
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind(('127.0.0.1', service['port']))

    def test_dependency_order_clients_and_both_shutdown_signals(self):
        for sig in (signal.SIGINT, signal.SIGTERM):
            process, log = self.launch()
            self.wait_ready(process, log)
            self.assertEqual(re.findall(r'^ready (\w+)', log.read_text(), re.M), ['base', 'front'])
            for name, role, port in [('base', 'counter', self.base), ('front', 'facade', self.front)]:
                code, status = request(port, '/status', 'GET')
                self.assertEqual(code, 200)
                self.assertEqual(status['service'], dict(name=name, role=role, url=f'http://127.0.0.1:{port}'))
                self.assertTrue(status['ready'])
            client = subprocess.run([str(self.binary), 'client', f'http://127.0.0.1:{self.front}'],
                cwd=self.path, env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=8)
            self.assertEqual(client.returncode, 0, client.stderr)
            self.assertEqual(json.loads(client.stdout), dict(before=0, after=6, expected=6))
            self.assertFalse((self.path / 'inherited-state').exists())
            process.send_signal(sig)
            self.assertEqual(process.wait(timeout=12), 0, log.read_text())
            self.stopped(log)

    def test_inherited_ignored_sigchld_does_not_allow_automatic_child_reaping(self):
        process, log = self.launch(lambda: signal.signal(signal.SIGCHLD, signal.SIG_IGN))
        self.wait_ready(process, log)
        process.terminate()
        self.assertEqual(process.wait(timeout=12), 0, log.read_text())
        self.stopped(log)

    def test_child_failure_stops_and_reaps_all_services(self):
        process, log = self.launch()
        self.wait_ready(process, log)
        os.killpg(self.pids(log)[0], signal.SIGKILL)
        self.assertEqual(process.wait(timeout=12), 1)
        self.assertIn('base exited with status', log.read_text())
        self.stopped(log)

    def test_occupied_port_is_left_alive_and_no_state_or_child_is_created(self):
        self.services[1].update(role='inventory', data_dir='uncreated')
        self.write()
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', self.front))
            listener.listen()
            process, log = self.launch()
            self.assertEqual(process.wait(timeout=8), 1)
            self.assertIn('front: cannot bind', log.read_text())
            self.assertEqual(self.pids(log), [])
            self.assertFalse((self.path / 'uncreated').exists())
            with socket.create_connection(('127.0.0.1', self.front), timeout=1):
                pass

    def test_start_failure_releases_started_peer_and_journal_lock(self):
        self.services = [dict(name='inventory', role='inventory', port=self.base, data_dir='inventory'),
                         dict(name='orders', role='orders', port=self.front, peer='inventory', data_dir='orders')]
        orders = self.path / 'orders'
        orders.mkdir()
        (orders / '1.json').write_text('{')
        self.write()
        process, log = self.launch()
        self.assertEqual(process.wait(timeout=12), 1)
        self.assertIn('orders exited with status', log.read_text())
        self.stopped(log)
        (orders / '1.json').unlink()
        process, log = self.launch()
        self.wait_ready(process, log)
        self.assertEqual(send(self.front, 'place:quantity:withId:', 'pen', 2, 'after-failure')[0], 200)
        process.terminate()
        self.assertEqual(process.wait(timeout=12), 0)
        self.stopped(log)

    def test_stopped_child_is_force_killed_after_bounded_shutdown(self):
        process, log = self.launch()
        self.wait_ready(process, log)
        os.killpg(self.pids(log)[0], signal.SIGSTOP)
        start = time.monotonic()
        process.terminate()
        for sig in (signal.SIGINT, signal.SIGTERM) * 4:
            time.sleep(.01)
            process.send_signal(sig)
        self.assertEqual(process.wait(timeout=12), 0, log.read_text())
        self.assertLess(time.monotonic() - start, 8)
        self.stopped(log)

    def test_signal_during_startup_cleans_up_and_never_announces_ready(self):
        # A valid but large journal lets the test observe child startup before
        # readiness. The file format and domain transitions are unchanged.
        directory = self.path / 'inventory'
        directory.mkdir()
        for index in range(100):
            record = dict(id=f'id-{index}', sku='pen', quantity=1,
                          status='reserved' if index < 25 else 'outOfStock')
            (directory / f'{index + 1}.json').write_text(json.dumps(dict(version=1, reservation=record)))
        self.services = [dict(name='inventory', role='inventory', port=self.base, data_dir='inventory')]
        self.write()
        process, log = self.launch()
        # Handler setup precedes configuration checking; observe the spawned
        # child via proc, then stop while replay is still in progress.
        children = Path(f'/proc/{process.pid}/task/{process.pid}/children')
        deadline = time.monotonic() + 5
        pids = []
        while time.monotonic() < deadline and process.poll() is None:
            if children.exists():
                pids = children.read_text().split()
                if pids:
                    break
            time.sleep(.001)
        self.assertTrue(pids, log.read_text())
        process.send_signal(signal.SIGINT)
        self.assertEqual(process.wait(timeout=12), 0, log.read_text())
        self.assertNotIn('Cluster ready.', log.read_text())
        for pid in pids:
            self.assertFalse(Path(f'/proc/{pid}').exists())
        self.stopped(log)

    def test_copied_binary_runs_both_original_demos_without_runtime_files(self):
        for args in [('demo',), ('demo', '--shop')]:
            result = subprocess.run([str(self.binary), *args], cwd=self.path,
                env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            output = json.loads(result.stdout.splitlines()[-1])
            if len(args) == 1:
                self.assertEqual(output, dict(before=0, after=6, expected=6))
            else:
                self.assertEqual(output['confirmed']['status'], 'confirmed')
                self.assertEqual(output['rejected']['reason'], 'outOfStock')
                self.assertEqual([p['available'] for p in output['catalog']], [8, 25])
            for pid in re.findall(r'^ready .* pid=(\d+)$', result.stdout, re.M):
                self.assertFalse(Path(f'/proc/{pid}').exists())

    @unittest.skipUnless(os.environ.get('ST_MIXED_TESTS') == '1', 'set ST_MIXED_TESTS=1 for the installed Pharo oracle')
    def test_readiness_policy_matches_pharo(self):
        class Health(http.server.BaseHTTPRequestHandler):
            status = 200
            def do_GET(self):
                self.send_response(self.status)
                self.send_header('Content-Length', '2')
                self.end_headers()
                self.wfile.write(b'{}')
            def log_message(self, *_):
                pass
        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Health)
        self.addCleanup(server.server_close)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.shutdown)
        url = f'http://127.0.0.1:{server.server_port}'
        for status in (200, 204, 302, 500):
            Health.status = status
            source = f"STClusterConfiguration isHealthy: '{url}'"
            script = self.path / 'probe.st'
            script.write_text(source)
            result = subprocess.run([str(self.binary), 'run-json', str(ROOT / 'src/ServiceTalk-Cluster.st'), str(script)],
                env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), status == 200)
            jobs = self.path / 'jobs.json'
            jobs.write_text(json.dumps([dict(mode='source', input=source)]))
            oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                str(ROOT / 'tests/fixtures/config-host.st'), str(ROOT / 'src/ServiceTalk-Cluster.st'),
                str(ROOT / 'tests/fixtures/json-oracle.st')], env=dict(os.environ, ST_JSON_JOBS=str(jobs)),
                capture_output=True, text=True, timeout=10)
            self.assertEqual(oracle.returncode, 0, oracle.stdout + oracle.stderr)
            self.assertEqual(json.loads(oracle.stdout), [dict(value=status == 200)])


if __name__ == '__main__':
    unittest.main(verbosity=2)
