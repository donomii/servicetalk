"""Exercise bounded admission over HTTP with a gated real Smalltalk inventory."""
import concurrent.futures
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, free_port, request, send


class AdmissionTests(unittest.TestCase):
    # Capacity tests deliberately hold work; expiration has its own suite.
    queue_wait = 10000

    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name)
        self.gate = self.path / 'gate'
        self.processes = []
        self.addCleanup(self.stop)
        self.inventory = free_port()
        environment = dict(os.environ, ST_TEST_PORT=str(self.inventory), ST_TEST_GATE=str(self.gate),
                           ST_TEST_QUEUE_WAIT=str(self.queue_wait))
        environment.pop('ST_DATA_DIR', None)
        self.start(self.inventory, [str(ROOT / 'scripts/run-st'),
                                   str(ROOT / 'src/ServiceTalk.st'),
                                   str(ROOT / 'tests/fixtures/admission.st')], environment)
        self.orders = free_port()
        self.start(self.orders, [str(ROOT / 'scripts/serve'), 'orders', str(self.orders),
                                f'http://127.0.0.1:{self.inventory}'], environment)

    def start(self, port, command, environment):
        log_path = self.path / f'{port}.log'
        with log_path.open('w') as log:
            process = subprocess.Popen(command, env=environment, stdout=log, stderr=log)
        self.processes.append(process)
        deadline = time.monotonic() + 20
        while process.poll() is None and time.monotonic() < deadline:
            try:
                if request(port, '/health', 'GET')[0] == 200:
                    return
            except (OSError, ValueError):
                pass
            time.sleep(.05)
        self.fail(log_path.read_text())

    def stop(self):
        self.gate.unlink(missing_ok=True)
        for process in reversed(self.processes):
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()

    def outstanding(self):
        code, body = request(self.inventory, '/test-outstanding', 'GET')
        self.assertEqual(code, 200)
        return body['outstanding']

    def fill(self, pool, quantity=1, prefix='accepted'):
        self.gate.touch()
        futures = [pool.submit(send, self.inventory, 'reserve:quantity:withId:',
                               'pen', quantity, f'{prefix}-{i}') for i in range(32)]
        deadline = time.monotonic() + 4
        while self.outstanding() != 32 and time.monotonic() < deadline:
            time.sleep(.01)
        self.assertEqual(self.outstanding(), 32)
        return futures

    def test_overload_rejects_without_execution_and_order_can_recover(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=40) as pool:
            try:
                accepted = self.fill(pool)
                started = time.monotonic()
                rejected = list(pool.map(
                    lambda i: send(self.inventory, 'reserve:quantity:withId:', 'notebook', 1, f'rejected-{i}'),
                    range(8)))
                self.assertEqual(rejected, [(503, {'error': 'Service busy; retry later'})] * 8)
                self.assertLess(time.monotonic() - started, 2)
                self.assertEqual(self.outstanding(), 32)
                # Server inspection and invalid envelopes never join the mailbox.
                self.assertEqual(request(self.inventory, '/health', 'GET')[0], 200)
                self.assertEqual(request(self.inventory, '/capabilities', 'GET')[0], 200)
                status_code, status = request(self.inventory, '/status', 'GET')
                self.assertEqual(status_code, 200)
                self.assertTrue(status['ready'])
                self.assertEqual(status['mailbox'], dict(outstanding=32, capacity=32, queueWaitMilliseconds=10000))
                self.assertEqual(send(self.inventory, 'reserve:quantity:withId:', 'pen')[0], 400)
                self.assertEqual(send(self.inventory, 'initialize')[0], 404)
                # A downstream busy response is an unknown order outcome, not rejection.
                self.assertEqual(send(self.orders, 'place:quantity:withId:', 'notebook', 2, 'retry')[0], 502)
                self.assertEqual(send(self.orders, 'order:', 'retry')[1]['result']['status'], 'pending')
            finally:
                self.gate.unlink(missing_ok=True)
            replies = [future.result(timeout=8) for future in accepted]
        self.assertTrue(all(code == 200 for code, _ in replies))
        statuses = [body['result']['status'] for _, body in replies]
        self.assertEqual(statuses.count('reserved'), 25)
        self.assertEqual(statuses.count('outOfStock'), 7)
        self.assertEqual(self.outstanding(), 0)
        for i in range(8):
            self.assertEqual(send(self.inventory, 'reservation:', f'rejected-{i}'), (200, {'result': None}))
        self.assertEqual(send(self.inventory, 'reservation:', 'retry'), (200, {'result': None}))
        recovered = send(self.orders, 'recover:', 'retry')
        self.assertEqual(recovered[1]['result']['status'], 'confirmed')
        self.assertEqual(send(self.orders, 'recover:', 'retry'), recovered)
        self.assertEqual({p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']},
                         {'notebook': 8, 'pen': 0})

    def test_receiver_errors_release_every_slot_across_repeated_bursts(self):
        for cycle in range(2):
            with concurrent.futures.ThreadPoolExecutor(max_workers=32) as pool:
                try:
                    accepted = self.fill(pool, quantity=0, prefix=f'invalid-{cycle}')
                    self.assertEqual(send(self.inventory, 'catalog')[0], 503)
                finally:
                    self.gate.unlink(missing_ok=True)
                replies = [future.result(timeout=8) for future in accepted]
            self.assertTrue(all(code == 422 for code, _ in replies))
            self.assertEqual(self.outstanding(), 0)
            self.assertEqual({p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']},
                             {'notebook': 10, 'pen': 25})

    def test_disconnected_callers_keep_slots_until_their_work_finishes(self):
        self.gate.touch()
        sockets = []
        try:
            for i in range(32):
                sock = socket.create_connection(('127.0.0.1', self.inventory), timeout=3)
                sockets.append(sock)
                body = json.dumps({'selector': 'reserve:quantity:withId:',
                                   'arguments': ['pen', 1, f'disconnected-{i}']}).encode()
                sock.sendall((f'POST /messages HTTP/1.1\r\nHost: 127.0.0.1\r\n'
                              f'Content-Type: application/json\r\nContent-Length: {len(body)}\r\n'
                              'Connection: close\r\n\r\n').encode() + body)
            deadline = time.monotonic() + 4
            while self.outstanding() != 32 and time.monotonic() < deadline:
                time.sleep(.01)
            self.assertEqual(self.outstanding(), 32)
            for sock in sockets:
                sock.close()
            self.assertEqual(self.outstanding(), 32)
            self.assertEqual(send(self.inventory, 'catalog')[0], 503)
        finally:
            for sock in sockets:
                sock.close()
            self.gate.unlink(missing_ok=True)
        deadline = time.monotonic() + 4
        while self.outstanding() and time.monotonic() < deadline:
            time.sleep(.01)
        self.assertEqual(self.outstanding(), 0)
        self.assertEqual({p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']},
                         {'notebook': 10, 'pen': 0})
        for i in range(32):
            self.assertIsNotNone(send(self.inventory, 'reservation:', f'disconnected-{i}')[1]['result'])


if __name__ == '__main__':
    unittest.main(verbosity=2)
