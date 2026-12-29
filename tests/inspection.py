"""Read-only identity, mailbox and bounded direct-dependency inspection on both VMs."""
import http.server
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import unittest

from integration import ROOT, free_port, request, send


class InspectionTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name)
        self.processes = []
        self.addCleanup(self.stop)

    def stop(self):
        for process in reversed(self.processes):
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()

    def start(self, role, peer=None, name=None):
        port = free_port()
        environment = dict(os.environ)
        for key in ('ST_DATA_DIR', 'ST_NAME', 'ST_PEER'):
            environment.pop(key, None)
        if name is not None:
            environment['ST_NAME'] = name
        command = [str(ROOT / 'scripts/serve'), role, str(port)]
        if peer is not None:
            command.append(peer)
        log = self.path / f'{port}.log'
        with log.open('w') as output:
            process = subprocess.Popen(command, env=environment, stdout=output, stderr=output)
        self.processes.append(process)
        deadline = time.monotonic() + 20
        while process.poll() is None and time.monotonic() < deadline:
            try:
                if request(port, '/health', 'GET') == (200, {'status': 'ok'}):
                    return port
            except (OSError, ValueError):
                pass
            time.sleep(.02)
        self.fail(log.read_text())

    def status(self, port):
        code, body = request(port, '/status', 'GET')
        self.assertEqual(code, 200)
        return body

    def test_identity_all_roles_and_read_only_status(self):
        counter = self.start('counter', name='store')
        inventory = self.start('inventory')
        facade = self.start('facade', f'http://127.0.0.1:{counter}', 'front')
        orders = self.start('orders', f'http://127.0.0.1:{inventory}')
        before = send(inventory, 'catalog')
        for role, name, port, peer in [('counter', 'store', counter, None),
                ('inventory', 'inventory', inventory, None),
                ('facade', 'front', facade, counter), ('orders', 'orders', orders, inventory)]:
            with self.subTest(role=role):
                expected = dict(service=dict(name=name, role=role, url=f'http://127.0.0.1:{port}'),
                    ready=True, dependency=None if peer is None else dict(url=f'http://127.0.0.1:{peer}', ready=True),
                    mailbox=dict(outstanding=0, capacity=32, queueWaitMilliseconds=1000))
                self.assertEqual(self.status(port), expected)
                for method in ('POST', 'PUT', 'DELETE'):
                    self.assertEqual(request(port, '/status', method), (405, {'error': 'Use GET'}))
                self.assertEqual(self.status(port), expected)
        self.assertEqual(send(counter, 'value'), (200, {'result': 0}))
        self.assertEqual(send(inventory, 'catalog'), before)
        self.assertEqual(send(orders, 'pendingOrders'), (200, {'result': []}))

    def test_dependency_outage_and_recovery_do_not_change_local_health(self):
        peer = free_port()
        facade = self.start('facade', f'http://127.0.0.1:{peer}')
        status = self.status(facade)
        self.assertFalse(status['ready'])
        self.assertEqual(status['dependency'], dict(url=f'http://127.0.0.1:{peer}', ready=False))
        self.assertEqual(request(facade, '/health', 'GET'), (200, {'status': 'ok'}))
        self.assertEqual(send(facade, 'value')[0], 502)
        # Restart the dependency on the same configured endpoint, with no facade restart.
        environment = dict(os.environ)
        environment.pop('ST_DATA_DIR', None)
        with (self.path / 'recovered.log').open('w') as output:
            process = subprocess.Popen([str(ROOT / 'scripts/serve'), 'counter', str(peer)],
                env=environment, stdout=output, stderr=output)
        self.processes.append(process)
        deadline = time.monotonic() + 10
        while not self.status(facade)['ready'] and time.monotonic() < deadline:
            time.sleep(.02)
        self.assertTrue(self.status(facade)['ready'])
        self.assertEqual(send(facade, 'value'), (200, {'result': 0}))
        process.terminate()
        process.wait(timeout=5)
        self.assertFalse(self.status(facade)['ready'])
        self.assertEqual(request(facade, '/health', 'GET'), (200, {'status': 'ok'}))

    def test_health_probe_status_redirect_and_timeout_policy(self):
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.server.paths.append(self.path)
                if self.server.slow:
                    time.sleep(1.5)
                self.send_response(self.server.code)
                self.send_header('Location', '/redirected')
                self.send_header('Content-Length', '0')
                self.end_headers()

            def log_message(self, *arguments):
                pass

        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        server.paths, server.code, server.slow = [], 200, False
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        facade = self.start('facade', f'http://127.0.0.1:{server.server_port}')
        for code in (200, 204, 302, 500):
            server.code = code
            with self.subTest(code=code):
                self.assertEqual(self.status(facade)['ready'], code == 200)
        self.assertEqual(server.paths, ['/health'] * 4, 'no redirects or automatic retries')
        server.code, server.slow = 200, True
        started = time.monotonic()
        self.assertFalse(self.status(facade)['ready'])
        self.assertLess(time.monotonic() - started, 2.5)
        self.assertEqual(request(facade, '/health', 'GET'), (200, {'status': 'ok'}))
        self.assertEqual(server.paths, ['/health'] * 5)


if __name__ == '__main__':
    unittest.main(verbosity=2)
