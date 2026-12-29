"""Exercise the shop across separate order, inventory, and client Pharo VMs."""
import concurrent.futures
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, request, send


class OrderTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        config = json.loads((ROOT / 'examples/shop.json').read_text())
        sockets = []
        self.ports = {}
        try:
            for service in config['services']:
                sock = socket.socket()
                sockets.append(sock)
                sock.bind(('127.0.0.1', 0))
                service['port'] = sock.getsockname()[1]
                self.ports[service['name']] = service['port']
        finally:
            for sock in sockets:
                sock.close()
        config['services'].reverse()  # The launcher must resolve the order dependency.
        config_path = self.path / 'shop.json'
        config_path.write_text(json.dumps(config))
        self.log = self.path / 'shop.log'
        with self.log.open('w') as log:
            self.process = subprocess.Popen([str(ROOT / 'scripts/cluster'), str(config_path)],
                                            stdout=log, stderr=log)
        self.addCleanup(self.stop)
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if 'Cluster ready.' in self.log.read_text():
                self.pids = {name: int(pid) for name, pid in
                             re.findall(r'^ready (\w+) .* pid=(\d+)$', self.log.read_text(), re.M)}
                return
            if self.process.poll() is not None:
                break
            time.sleep(0.05)
        self.fail(self.log.read_text())

    def stop(self):
        self.process.terminate()
        self.assertEqual(self.process.wait(timeout=12), 0, self.log.read_text())

    def place(self, sku, quantity, order_id):
        return send(self.ports['orders'], 'place:quantity:withId:', sku, quantity, order_id)

    def lookup(self, order_id):
        return send(self.ports['orders'], 'order:', order_id)

    def stock(self):
        code, body = send(self.ports['inventory'], 'catalog')
        self.assertEqual(code, 200)
        return {item['sku']: item['available'] for item in body['result']}

    def test_smalltalk_example_client_and_repeat(self):
        for _ in range(2):
            result = subprocess.run([str(ROOT / 'scripts/shop-client'),
                                     f'http://127.0.0.1:{self.ports["orders"]}'],
                                    capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
            body = json.loads(result.stdout)
            self.assertEqual(body['confirmed'], {'id': 'demo-order', 'sku': 'notebook',
                                                'quantity': 2, 'status': 'confirmed'})
            self.assertEqual(body['rejected'], {'id': 'demo-out-of-stock', 'sku': 'pen',
                                               'quantity': 100, 'status': 'rejected', 'reason': 'outOfStock'})
            for key in ('confirmed', 'rejected'):
                self.assertEqual(self.lookup(body[key]['id']), (200, {'result': body[key]}))
            self.assertEqual(body['catalog'], send(self.ports['inventory'], 'catalog')[1]['result'])
            self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})

    def test_capabilities_catalog_and_missing_order(self):
        self.assertEqual(request(self.ports['orders'], '/capabilities', 'GET'), (200, {'messages': [
            {'selector': 'catalog', 'arity': 0},
            {'selector': 'place:quantity:withId:', 'arity': 3},
            {'selector': 'order:', 'arity': 1},
            {'selector': 'pendingOrders', 'arity': 0},
            {'selector': 'recover:', 'arity': 1},
        ]}))
        self.assertEqual(send(self.ports['orders'], 'catalog'), send(self.ports['inventory'], 'catalog'))
        self.assertEqual(self.lookup('unknown'), (200, {'result': None}))
        self.assertEqual(send(self.ports['orders'], 'pendingOrders'), (200, {'result': []}))
        self.assertEqual(send(self.ports['orders'], 'recover:', 'unknown')[0], 422)
        for selector in ('initialize', 'validateId:', 'inventory:'):
            self.assertEqual(send(self.ports['orders'], selector, 'x')[0], 404)

    def test_concurrent_orders_cannot_oversell(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda i: self.place('notebook', 1, f'order-{i}'), range(30)))
        self.assertTrue(all(code == 200 for code, _ in replies))
        outcomes = [body['result']['status'] for _, body in replies]
        self.assertEqual(outcomes.count('confirmed'), 10)
        self.assertEqual(outcomes.count('rejected'), 20)
        for i, reply in enumerate(replies):
            self.assertEqual(self.lookup(f'order-{i}'), reply)
            reservation = send(self.ports['inventory'], 'reservation:', f'order-{i}')[1]['result']
            expected = 'reserved' if reply[1]['result']['status'] == 'confirmed' else 'outOfStock'
            self.assertEqual(reservation['status'], expected)
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 25})

    def test_duplicates_and_conflicts_preserve_order_and_stock(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda _: self.place('pen', 3, 'same'), range(30)))
        expected = (200, {'result': {'id': 'same', 'sku': 'pen', 'quantity': 3, 'status': 'confirmed'}})
        self.assertTrue(all(reply == expected for reply in replies))
        for sku, quantity in [('pen', 2), ('notebook', 3)]:
            self.assertEqual(self.place(sku, quantity, 'same')[0], 422)
        self.assertEqual(self.lookup('same'), expected)
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 22})

    def test_validation_does_not_create_orders_or_reservations(self):
        invalid = [('pen', quantity, 'bad') for quantity in (0, -1, 1000001, 1.5, '1', True, None, [], {})]
        invalid += [(sku, 1, 'bad') for sku in ('', None, True, [], {})]
        invalid += [('pen', 1, key) for key in ('', 'x' * 101, None, True, 1, [], {})]
        for args in invalid:
            with self.subTest(args=args):
                self.assertEqual(self.place(*args)[0], 422)
        for key in ('', 'x' * 101, None, True, 1, [], {}):
            self.assertEqual(self.lookup(key)[0], 422)
        self.assertEqual(send(self.ports['orders'], 'place:quantity:withId:', 'pen', 1)[0], 400)
        self.assertEqual(self.lookup('bad'), (200, {'result': None}))
        # Unknown SKUs are rejected by inventory and surface as downstream errors.
        self.assertEqual(self.place('missing', 1, 'bad')[0], 502)
        self.assertEqual(self.lookup('bad'), (200, {'result': {
            'id': 'bad', 'sku': 'missing', 'quantity': 1, 'status': 'pending'}}))
        self.assertEqual(send(self.ports['inventory'], 'reservation:', 'bad'), (200, {'result': None}))
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 25})
        self.assertEqual(self.place('pen', 1, 'bad')[0], 422)
        self.assertEqual(self.place('pen', 1, 'corrected-id')[1]['result']['status'], 'confirmed')

    def test_inventory_timeout_does_not_become_rejection_and_retry_recovers(self):
        completed = self.place('notebook', 2, 'completed')
        inventory_pid = self.pids['inventory']
        os.killpg(inventory_pid, signal.SIGSTOP)
        try:
            started = time.monotonic()
            code, body = self.place('notebook', 2, 'retry-me')
            self.assertEqual(code, 502, body)
            self.assertLess(time.monotonic() - started, 5)
            self.assertEqual(self.lookup('retry-me'), (200, {'result': {
                'id': 'retry-me', 'sku': 'notebook', 'quantity': 2, 'status': 'pending'}}))
            self.assertEqual(self.lookup('completed'), completed)
            self.assertEqual(self.place('notebook', 2, 'completed'), completed)
            self.assertEqual(request(self.ports['orders'], '/health', 'GET')[0], 200)
        finally:
            os.killpg(inventory_pid, signal.SIGCONT)
        recovered = self.place('notebook', 2, 'retry-me')
        self.assertEqual(recovered, (200, {'result': {'id': 'retry-me', 'sku': 'notebook',
                                                     'quantity': 2, 'status': 'confirmed'}}))
        self.assertEqual(self.lookup('retry-me'), recovered)
        self.assertEqual(self.place('notebook', 2, 'retry-me'), recovered)
        self.assertEqual(self.stock(), {'notebook': 6, 'pen': 25})


if __name__ == '__main__':
    unittest.main(verbosity=2)
