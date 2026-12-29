"""Inventory contract and concurrency checks against a configured Pharo service."""
import concurrent.futures
import json
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, free_port, request, send


class InventoryTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        config = json.loads((ROOT / 'examples/shop.json').read_text())
        config['services'] = [s for s in config['services'] if s['role'] == 'inventory']
        self.port = free_port()
        config['services'][0]['port'] = self.port
        config_path = self.path / 'shop.json'
        config_path.write_text(json.dumps(config))
        self.log = self.path / 'inventory.log'
        with self.log.open('w') as log:
            self.process = subprocess.Popen([str(ROOT / 'scripts/cluster'), str(config_path)],
                                            stdout=log, stderr=log)
        self.addCleanup(self.stop)
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if 'Cluster ready.' in self.log.read_text():
                return
            if self.process.poll() is not None:
                break
            time.sleep(0.05)
        self.fail(self.log.read_text())

    def stop(self):
        self.process.terminate()
        self.assertEqual(self.process.wait(timeout=12), 0, self.log.read_text())

    def catalog(self):
        status, body = send(self.port, 'catalog')
        self.assertEqual(status, 200)
        return body['result']

    def stock(self):
        return {item['sku']: item['available'] for item in self.catalog()}

    def reserve(self, sku, quantity, reservation_id):
        return send(self.port, 'reserve:quantity:withId:', sku, quantity, reservation_id)

    def test_catalog_and_capabilities(self):
        expected = [{'sku': 'notebook', 'name': 'Notebook', 'available': 10},
                    {'sku': 'pen', 'name': 'Pen', 'available': 25}]
        self.assertEqual(self.catalog(), expected)
        self.assertEqual(request(self.port, '/capabilities', 'GET'), (200, {'messages': [
            {'selector': 'catalog', 'arity': 0},
            {'selector': 'reserve:quantity:withId:', 'arity': 3},
            {'selector': 'reservation:', 'arity': 1},
        ]}))
        self.assertEqual(send(self.port, 'reservation:', 'unknown'), (200, {'result': None}))
        self.assertEqual(send(self.port, 'initialize')[0], 404)
        self.assertEqual(send(self.port, 'validateId:', 'x')[0], 404)
        self.assertEqual(self.catalog(), expected)

    def test_smalltalk_reservation_lookup_and_retry(self):
        script = self.path / 'reserve.st'
        script.write_text(f"""| inventory reservation |
inventory := STRemoteObject at: 'http://127.0.0.1:{self.port}'.
reservation := inventory reserve: 'notebook' quantity: 2 withId: 'order-1'.
Stdio stdout nextPutAll: (STONJSON toString: reservation); lf; flush.
""")
        result = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--quit', '--no-source',
                                 str(ROOT / 'src/ServiceTalk.st'), str(script)],
                                capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        receipt = {'id': 'order-1', 'sku': 'notebook', 'quantity': 2, 'status': 'reserved'}
        self.assertEqual(json.loads(result.stdout), receipt)
        self.assertEqual(send(self.port, 'reservation:', 'order-1'), (200, {'result': receipt}))
        self.assertEqual(self.reserve('notebook', 2, 'order-1'), (200, {'result': receipt}))
        self.reserve('notebook', 1, 'order-2')
        self.assertEqual(self.reserve('notebook', 2, 'order-1'), (200, {'result': receipt}))
        self.assertEqual(self.stock(), {'notebook': 7, 'pen': 25})

    def test_out_of_stock_records_outcome_without_partial_allocation(self):
        receipt = {'id': 'too-many', 'sku': 'notebook', 'quantity': 11, 'status': 'outOfStock'}
        self.assertEqual(self.reserve('notebook', 11, 'too-many'), (200, {'result': receipt}))
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 25})
        self.assertEqual(send(self.port, 'reservation:', 'too-many'), (200, {'result': receipt}))
        self.assertEqual(self.reserve('notebook', 10, 'all')[1]['result']['status'], 'reserved')
        self.assertEqual(self.reserve('notebook', 11, 'too-many'), (200, {'result': receipt}))
        self.assertEqual(self.reserve('notebook', 1, 'empty')[1]['result']['status'], 'outOfStock')
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 25})

    def test_invalid_inputs_leave_stock_and_ids_unchanged(self):
        invalid = [('notebook', quantity, 'bad')
                   for quantity in (0, -1, 1000001, 1.5, '1', True, None, [], {})]
        invalid += [(sku, 1, 'bad') for sku in ('missing', '', None, True, [], {})]
        invalid += [('notebook', 1, key) for key in ('', 'x' * 101, None, True, 1, [], {})]
        for args in invalid:
            with self.subTest(args=args):
                self.assertEqual(self.reserve(*args)[0], 422)
        for key in ('', 'x' * 101, None, True, 1, [], {}):
            self.assertEqual(send(self.port, 'reservation:', key)[0], 422)
        self.assertEqual(send(self.port, 'reserve:quantity:withId:', 'notebook', 1)[0], 400)
        self.assertEqual(send(self.port, 'reservation:', 'bad'), (200, {'result': None}))
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 25})
        self.assertEqual(self.reserve('pen', 1, 'bad')[1]['result']['status'], 'reserved')
        self.assertEqual(self.reserve('pen', 1000000, 'x' * 100)[1]['result']['status'], 'outOfStock')

    def test_id_conflict_preserves_original_reservation(self):
        original = self.reserve('notebook', 2, 'same')
        for sku, quantity in [('notebook', 3), ('pen', 2)]:
            self.assertEqual(self.reserve(sku, quantity, 'same')[0], 422)
        self.assertEqual(send(self.port, 'reservation:', 'same'), original)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})

    def test_concurrent_reservations_cannot_oversell(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda i: self.reserve('notebook', 1, f'order-{i}'), range(40)))
        self.assertTrue(all(code == 200 for code, _ in replies))
        outcomes = [body['result']['status'] for _, body in replies]
        self.assertEqual(outcomes.count('reserved'), 10)
        self.assertEqual(outcomes.count('outOfStock'), 30)
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 25})
        for i, reply in enumerate(replies):
            self.assertEqual(send(self.port, 'reservation:', f'order-{i}'), reply)

    def test_concurrent_duplicates_consume_stock_once(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda _: self.reserve('notebook', 1, 'same'), range(40)))
        expected = (200, {'result': {'id': 'same', 'sku': 'notebook', 'quantity': 1, 'status': 'reserved'}})
        self.assertTrue(all(reply == expected for reply in replies))
        self.assertEqual(self.stock(), {'notebook': 9, 'pen': 25})

    def test_concurrent_conflicting_payloads_have_one_winner(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda sku: self.reserve(sku, 1, 'race'), ['notebook', 'pen'] * 20))
        self.assertEqual(sum(code == 200 for code, _ in replies), 20)
        self.assertEqual(sum(code == 422 for code, _ in replies), 20)
        winner = send(self.port, 'reservation:', 'race')
        self.assertTrue(all(reply == winner for reply in replies if reply[0] == 200))
        expected = {'notebook': 10, 'pen': 25}
        expected[winner[1]['result']['sku']] -= 1
        self.assertEqual(self.stock(), expected)


if __name__ == '__main__':
    unittest.main(verbosity=2)
