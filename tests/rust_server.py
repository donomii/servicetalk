"""Focused live Rust server checks; only mixed-peer cases need the Pharo oracle."""
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, free_port, request, send

BINARY = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'


class RustServerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
        subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                        str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)

    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.processes = []
        self.addCleanup(self.stop)

    def stop(self):
        for process in reversed(self.processes):
            process.terminate()
        for process in self.processes:
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()

    def start(self, role='counter', backend='rust', peer=None):
        port = free_port()
        # Direct Rust startup has neither shell/Python launcher nor VM fallback.
        environment = {'PATH': '/nonexistent', 'ST_ROLE': role, 'ST_PORT': str(port)}
        if peer is not None:
            environment['ST_PEER'] = f'http://127.0.0.1:{peer}'
        if backend == 'rust':
            command = [str(BINARY), 'st', str(ROOT / 'src/ServiceTalk.st'), str(ROOT / 'scripts/serve.st')]
        else:
            environment = dict(os.environ, **environment)
            environment['PATH'] = os.environ.get('PATH', '')
            environment.pop('ST_DATA_DIR', None)
            environment['ST_BACKEND'] = 'pharo'
            command = [str(ROOT / 'scripts/serve'), role, str(port)]
            if peer is not None:
                command.append(f'http://127.0.0.1:{peer}')
        log = self.path / f'{port}.log'
        with log.open('w') as output:
            process = subprocess.Popen(command, env=environment, stdout=output, stderr=output)
        self.processes.append(process)
        deadline = time.monotonic() + 15
        while process.poll() is None and time.monotonic() < deadline:
            try:
                if request(port, '/health', 'GET') == (200, {'status': 'ok'}):
                    return port, process
            except (OSError, ValueError):
                pass
            time.sleep(.02)
        self.fail(log.read_text())

    def raw(self, port, wire):
        with socket.create_connection(('127.0.0.1', port), timeout=3) as connection:
            connection.sendall(wire)
            result = bytearray()
            while True:
                try:
                    part = connection.recv(8192)
                except ConnectionResetError:
                    break
                if not part:
                    break
                result.extend(part)
        headers, body = bytes(result).split(b'\r\n\r\n', 1)
        return int(headers.split(b' ')[1]), headers.lower(), body

    def test_unchanged_scripts_run_without_external_executables(self):
        counter, _ = self.start()
        facade, _ = self.start('facade', peer=counter)
        result = subprocess.run([str(BINARY), 'st', str(ROOT / 'src/ServiceTalk.st'),
                                 str(ROOT / 'scripts/client.st')],
                                env={'PATH': '/nonexistent', 'ST_URL': f'http://127.0.0.1:{facade}'},
                                capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), dict(before=0, after=6, expected=6))
        self.assertEqual(send(counter, 'value'), (200, dict(result=6)))

    def test_chunked_utf8_requests_and_head_response(self):
        port, _ = self.start('inventory')
        payload = json.dumps(dict(selector='reserve:quantity:withId:', arguments=['pen', 2, '予約😀']),
                             ensure_ascii=False).encode()
        chunks = [payload[:7], payload[7:-3], payload[-3:]]
        wire = (b'POST /messages HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n'
                b'Transfer-Encoding: chunked\r\n\r\n'
                + b''.join(f'{len(chunk):x};test=yes\r\n'.encode() + chunk + b'\r\n' for chunk in chunks)
                + b'0\r\nX-Test: ok\r\n\r\n')
        code, headers, body = self.raw(port, wire)
        self.assertEqual(code, 200)
        self.assertIn(b'connection: close', headers)
        self.assertEqual(json.loads(body)['result'], dict(id='予約😀', sku='pen', quantity=2, status='reserved'))
        code, headers, body = self.raw(port, b'HEAD /health HTTP/1.1\r\nHost: localhost\r\n\r\n')
        self.assertEqual(code, 405)
        self.assertIn(b'content-length:', headers)
        self.assertEqual(body, b'')

    def test_bad_framing_never_invokes_the_receiver(self):
        port, _ = self.start()
        for extra in [b'Content-Length: 1\r\nContent-Length: 1',
                      b'Content-Length: 0\r\nTransfer-Encoding: chunked',
                      b'Transfer-Encoding: gzip', b' Bad: folded']:
            with self.subTest(extra=extra):
                code, _, body = self.raw(port, b'POST /messages HTTP/1.1\r\nHost: localhost\r\n' + extra + b'\r\n\r\n')
                self.assertEqual(code, 400)
                self.assertIn('error', json.loads(body))
        self.assertEqual(send(port, 'value'), (200, dict(result=0)))
        self.assertEqual(send(port, 'add:', 3), (200, dict(result=3)))

    def test_service_limit_counts_unicode_characters_not_wire_bytes(self):
        port, _ = self.start()
        prefix = '{"selector":"value","arguments":[],"padding":"'
        body = (prefix + '日' * (4096 - len(prefix) - 2) + '"}').encode()
        self.assertGreater(len(body), 8192)
        self.assertEqual(request(port, raw=body), (200, dict(result=0)))
        self.assertEqual(request(port, raw=body + b' '), (413, dict(error='Message too large')))

    def test_requests_do_not_retain_fds_or_completed_host_threads(self):
        port, process = self.start()
        before = len(list(Path(f'/proc/{process.pid}/fd').iterdir()))
        for _ in range(350):
            self.assertEqual(send(port, 'add:', 1)[0], 200)
        self.assertEqual(send(port, 'value'), (200, dict(result=350)))
        time.sleep(.05)
        after = len(list(Path(f'/proc/{process.pid}/fd').iterdir()))
        status = Path(f'/proc/{process.pid}/status').read_text()
        threads = int(next(line.split()[1] for line in status.splitlines() if line.startswith('Threads:')))
        self.assertLessEqual(after, before + 4)
        self.assertLessEqual(threads, 6)

    def test_connection_cap_and_incomplete_read_cleanup(self):
        port, _ = self.start()
        sockets = []
        try:
            for _ in range(64):
                connection = socket.create_connection(('127.0.0.1', port), timeout=1)
                connection.sendall(b'GET /health HTTP/1.1\r\n')
                sockets.append(connection)
            time.sleep(.15)
            with socket.create_connection(('127.0.0.1', port), timeout=1) as excess:
                excess.settimeout(1)
                self.assertEqual(excess.recv(1), b'')
        finally:
            for connection in sockets:
                connection.close()
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            try:
                if send(port, 'value') == (200, dict(result=0)):
                    return
            except (OSError, ValueError):
                pass
            time.sleep(.02)
        self.fail('readers did not release connection capacity')

    def test_original_startup_errors_and_invalid_persistence_are_explicit(self):
        for role, port in [('unknown', '19081'), ('counter', '0'), ('counter', 'invalid')]:
            result = subprocess.run([str(BINARY), 'st', str(ROOT / 'src/ServiceTalk.st'),
                                     str(ROOT / 'scripts/serve.st')],
                                    env={'PATH': '/nonexistent', 'ST_ROLE': role, 'ST_PORT': port},
                                    capture_output=True, text=True, timeout=3)
            self.assertNotEqual(result.returncode, 0)
            self.assertTrue(result.stderr)
        data = self.path / 'uncreated-state'
        result = subprocess.run([str(ROOT / 'scripts/serve'), 'counter', str(free_port())],
                                env=dict(os.environ, ST_BACKEND='rust', ST_DATA_DIR=str(data)),
                                capture_output=True, text=True, timeout=3)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('ST_DATA_DIR requires inventory or orders', result.stderr)
        self.assertFalse(data.exists())

    @unittest.skipUnless(os.environ.get('ST_MIXED_TESTS') == '1', 'set ST_MIXED_TESTS=1 for the installed Pharo oracle')
    def test_mixed_pharo_rust_services_in_both_directions(self):
        for backend, frontend in [('rust', 'pharo'), ('pharo', 'rust')]:
            with self.subTest(backend=backend, frontend=frontend):
                counter, _ = self.start('counter', backend)
                facade, _ = self.start('facade', frontend, counter)
                self.assertEqual(send(facade, 'addTwice:', 4), (200, dict(result=8)))
                self.assertEqual(send(counter, 'value'), (200, dict(result=8)))
                inventory, _ = self.start('inventory', backend)
                orders, _ = self.start('orders', frontend, inventory)
                result = send(orders, 'place:quantity:withId:', 'pen', 2, 'mixed')
                self.assertEqual(result, (200, dict(result=dict(id='mixed', sku='pen', quantity=2, status='confirmed'))))
                self.assertEqual(send(orders, 'place:quantity:withId:', 'pen', 2, 'mixed'), result)


if __name__ == '__main__':
    unittest.main(verbosity=2)
