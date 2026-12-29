"""Verify shop recovery and single-writer ownership with real Pharo VMs."""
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

from integration import ROOT, free_port, send


class PersistenceTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.state = self.path / 'state'
        self.order_state = self.path / 'orders'
        self.config_path = self.path / 'shop.json'
        self.config = json.loads((ROOT / 'examples/shop-persistent.json').read_text())
        sockets = []
        self.ports = {}
        try:
            for service in self.config['services']:
                sock = socket.socket()
                sockets.append(sock)
                sock.bind(('127.0.0.1', 0))
                service['port'] = sock.getsockname()[1]
                self.ports[service['name']] = service['port']
                if service['role'] == 'inventory':
                    service['data_dir'] = 'state'  # Relative to config, not VM working directory.
                else:
                    service['data_dir'] = 'orders'
        finally:
            for sock in sockets:
                sock.close()
        self.config_path.write_text(json.dumps(self.config))
        self.processes = []
        self.addCleanup(self.stop_all)

    def stop_all(self):
        for process in self.processes:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=12)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                self.fail('cluster did not shut down')

    def start(self, healthy=True):
        self.log = self.path / f'cluster-{len(self.processes)}.log'
        with self.log.open('w') as log:
            process = subprocess.Popen([str(ROOT / 'scripts/cluster'), str(self.config_path)],
                                       stdout=log, stderr=log)
        self.processes.append(process)
        if not healthy:
            self.assertEqual(process.wait(timeout=25), 1, self.log.read_text())
            self.assertNotIn('Cluster ready.', self.log.read_text())
            return process
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if 'Cluster ready.' in self.log.read_text():
                self.pids = {name: int(pid) for name, pid in
                             re.findall(r'^ready (\w+) .* pid=(\d+)$', self.log.read_text(), re.M)}
                return process
            if process.poll() is not None:
                break
            time.sleep(.05)
        self.fail(self.log.read_text())

    def stop(self, process):
        process.terminate()
        self.assertEqual(process.wait(timeout=12), 0, self.log.read_text())

    def reserve(self, sku, quantity, key):
        return send(self.ports['inventory'], 'reserve:quantity:withId:', sku, quantity, key)

    def place(self, sku, quantity, key):
        return send(self.ports['orders'], 'place:quantity:withId:', sku, quantity, key)

    def order(self, key):
        return send(self.ports['orders'], 'order:', key)

    def stock(self):
        code, body = send(self.ports['inventory'], 'catalog')
        self.assertEqual(code, 200)
        return {item['sku']: item['available'] for item in body['result']}

    def test_shop_retries_after_normal_restart_and_inventory_crash(self):
        process = self.start()
        for crash in (False, True):
            with self.subTest(crash=crash):
                confirmed = send(self.ports['orders'], 'place:quantity:withId:', 'notebook', 2, 'order-1')
                rejected = send(self.ports['orders'], 'place:quantity:withId:', 'pen', 100, 'order-2')
                self.assertEqual(confirmed[1]['result']['status'], 'confirmed')
                self.assertEqual(rejected[1]['result']['status'], 'rejected')
                self.assertEqual(len(list(self.state.glob('*.json'))), 2)
                if crash:
                    os.killpg(self.pids['inventory'], signal.SIGKILL)
                    self.assertEqual(process.wait(timeout=12), 1)
                else:
                    self.stop(process)
                process = self.start()
                self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
                self.assertEqual(send(self.ports['inventory'], 'reservation:', 'order-1')[1]['result']['status'], 'reserved')
                self.assertEqual(send(self.ports['inventory'], 'reservation:', 'order-2')[1]['result']['status'], 'outOfStock')
                self.assertEqual(send(self.ports['orders'], 'order:', 'order-1'), confirmed)
                self.assertEqual(send(self.ports['orders'], 'order:', 'order-2'), rejected)
                self.assertEqual(send(self.ports['orders'], 'place:quantity:withId:', 'notebook', 2, 'order-1'), confirmed)
                self.assertEqual(send(self.ports['orders'], 'place:quantity:withId:', 'pen', 100, 'order-2'), rejected)
                self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
                self.assertEqual(len(list(self.state.glob('*.json'))), 2)

    def test_concurrent_duplicates_replay_once(self):
        process = self.start()
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda i: self.reserve('pen', 1, f'id-{i % 12}'), range(36)))
        self.assertTrue(all(code == 200 and body['result']['status'] == 'reserved' for code, body in replies))
        self.assertEqual(len(list(self.state.glob('*.json'))), 12)
        self.stop(process)
        self.start()
        for i in range(12):
            self.assertEqual(self.reserve('pen', 1, f'id-{i}')[1]['result']['status'], 'reserved')
            self.assertEqual(self.reserve('notebook', 1, f'id-{i}')[0], 422)
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 13})
        self.assertEqual(len(list(self.state.glob('*.json'))), 12)

    def test_failed_write_keeps_state_and_refuses_new_writes_until_restart(self):
        process = self.start()
        original = self.reserve('pen', 1, 'saved')
        pending = self.state / 'receipt.pending'
        pending.mkdir()
        self.assertEqual(self.reserve('notebook', 2, 'failed')[0], 503)
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 24})
        self.assertEqual(send(self.ports['inventory'], 'reservation:', 'failed'), (200, {'result': None}))
        self.assertEqual(self.reserve('pen', 1, 'saved'), original)
        pending.rmdir()
        self.assertEqual(self.reserve('notebook', 2, 'failed')[0], 503)
        self.stop(process)
        self.start()
        self.assertEqual(self.reserve('notebook', 2, 'failed')[0], 200)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 24})

    def test_unpublished_partial_receipt_is_ignored(self):
        process = self.start()
        original = self.reserve('notebook', 2, 'saved')
        self.stop(process)
        pending = self.state / 'receipt.pending'
        pending.write_text('{"version": 1, "reservation":')
        self.start()
        self.assertEqual(self.reserve('notebook', 2, 'saved'), original)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
        self.assertEqual(self.reserve('pen', 1, 'new')[0], 200)
        self.assertFalse(pending.exists())
        self.assertEqual(len(list(self.state.glob('*.json'))), 2)

    def test_corrupt_published_journal_fails_startup_without_replacing_files(self):
        receipt = {'version': 1, 'reservation': {'id': 'x', 'sku': 'notebook', 'quantity': 2, 'status': 'reserved'}}
        cases = [
            {'1.json': '{'},
            {'2.json': json.dumps(receipt)},
            {'1.json': json.dumps(dict(receipt, version=99))},
            {'1.json': json.dumps(dict(receipt, reservation=dict(receipt['reservation'], status='outOfStock')))},
            {'1.json': json.dumps(receipt), '2.json': json.dumps(receipt)},
        ]
        for index, files in enumerate(cases):
            with self.subTest(files=files):
                state = self.path / f'corrupt-{index}'
                state.mkdir()
                for name, content in files.items():
                    (state / name).write_text(content)
                self.config['services'][0]['data_dir'] = str(state)
                self.config_path.write_text(json.dumps(self.config))
                self.start(healthy=False)
                self.assertEqual({p.name: p.read_text() for p in state.glob('*.json')}, files)

    def test_vm_holds_exclusive_lock_and_releases_it_on_exit(self):
        process = self.start()
        for role, directory in [('inventory', self.state), ('orders', self.order_state)]:
            result = subprocess.run([str(ROOT / 'scripts/serve'), role, str(free_port())],
                                    env=dict(os.environ, ST_DATA_DIR=str(directory)),
                                    capture_output=True, text=True, timeout=8)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('already in use', result.stderr)
        self.assertEqual(self.reserve('pen', 1, 'still-running')[0], 200)
        self.stop(process)
        self.start()
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 24})

    def test_order_crash_retains_outcomes_without_contacting_inventory_on_lookup(self):
        process = self.start()
        confirmed = self.place('notebook', 2, 'confirmed')
        rejected = self.place('pen', 100, 'rejected')
        os.killpg(self.pids['orders'], signal.SIGKILL)
        self.assertEqual(process.wait(timeout=12), 1)
        self.start()
        os.killpg(self.pids['inventory'], signal.SIGSTOP)
        try:
            self.assertEqual(self.order('confirmed'), confirmed)
            self.assertEqual(self.order('rejected'), rejected)
            self.assertEqual(self.place('notebook', 2, 'confirmed'), confirmed)
            self.assertEqual(self.place('pen', 100, 'rejected'), rejected)
        finally:
            os.killpg(self.pids['inventory'], signal.SIGCONT)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 4)

    def test_order_write_failure_after_reservation_recovers_by_same_id_retry(self):
        process = self.start()
        original = self.place('pen', 1, 'saved')
        # The new intent is record 3; block publication of its completed outcome.
        blocked_record = self.order_state / '4.json'
        blocked_record.mkdir()
        self.assertEqual(self.place('notebook', 2, 'recover')[0], 503)
        expected_pending = (200, {'result': {'id': 'recover', 'sku': 'notebook', 'quantity': 2, 'status': 'pending'}})
        self.assertEqual(self.order('recover'), expected_pending)
        self.assertEqual(send(self.ports['inventory'], 'reservation:', 'recover')[1]['result']['status'], 'reserved')
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 24})
        blocked_record.rmdir()
        # Once storage has failed, another new order must not even reserve inventory.
        self.assertEqual(self.place('pen', 1, 'blocked')[0], 503)
        self.assertEqual(send(self.ports['inventory'], 'reservation:', 'blocked'), (200, {'result': None}))
        self.assertEqual(self.order('saved'), original)
        self.assertEqual(self.place('pen', 1, 'saved'), original)
        self.stop(process)
        self.start()
        self.assertEqual(self.order('saved'), original)
        self.assertEqual(self.order('recover'), expected_pending)
        recovered = send(self.ports['orders'], 'recover:', 'recover')
        self.assertEqual(recovered[0], 200)
        self.assertEqual(recovered[1]['result']['status'], 'confirmed')
        self.assertEqual(self.order('recover'), recovered)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 24})
        self.assertEqual(len(list(self.state.glob('*.json'))), 2)
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 4)

    def test_concurrent_order_duplicates_remain_unique_after_restart(self):
        process = self.start()
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda i: self.place('pen', 2, f'order-{i % 3}'), range(30)))
        self.assertTrue(all(code == 200 and body['result']['status'] == 'confirmed' for code, body in replies))
        self.stop(process)
        self.start()
        for i in range(3):
            expected = (200, {'result': {'id': f'order-{i}', 'sku': 'pen', 'quantity': 2, 'status': 'confirmed'}})
            self.assertEqual(self.order(f'order-{i}'), expected)
            self.assertEqual(self.place('pen', 2, f'order-{i}'), expected)
            self.assertEqual(self.place('pen', 3, f'order-{i}')[0], 422)
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 19})
        self.assertEqual(len(list(self.state.glob('*.json'))), 3)
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 6)

    def test_order_crash_preserves_intent_and_recovers_without_double_allocation(self):
        process = self.start()
        inventory_pid = self.pids['inventory']
        os.killpg(inventory_pid, signal.SIGSTOP)
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            response = pool.submit(self.place, 'notebook', 2, 'crashed')
            try:
                deadline = time.monotonic() + 5
                while not (self.order_state / '1.json').exists() and time.monotonic() < deadline:
                    time.sleep(.01)
                self.assertTrue((self.order_state / '1.json').is_file())
                self.assertEqual(json.loads((self.order_state / '1.json').read_text())['order']['status'], 'pending')
                os.killpg(self.pids['orders'], signal.SIGKILL)
            finally:
                os.killpg(inventory_pid, signal.SIGCONT)
            try:
                response.result(timeout=10)
            except OSError:
                pass  # The killed service cannot return its response.
        self.assertEqual(process.wait(timeout=12), 1)
        self.start()
        expected = {'id': 'crashed', 'sku': 'notebook', 'quantity': 2, 'status': 'pending'}
        self.assertEqual(self.order('crashed'), (200, {'result': expected}))
        self.assertEqual(send(self.ports['orders'], 'pendingOrders'), (200, {'result': [expected]}))
        self.assertEqual(self.place('notebook', 3, 'crashed')[0], 422)
        recovered = send(self.ports['orders'], 'recover:', 'crashed')
        self.assertEqual(recovered, (200, {'result': dict(expected, status='confirmed')}))
        self.assertEqual(send(self.ports['orders'], 'recover:', 'crashed'), recovered)
        self.assertEqual(send(self.ports['orders'], 'pendingOrders'), (200, {'result': []}))
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
        self.assertEqual(len(list(self.state.glob('*.json'))), 1)
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 2)

    def test_intent_write_failure_does_not_contact_inventory(self):
        process = self.start()
        blocked = self.order_state / 'receipt.pending'
        blocked.mkdir()
        self.assertEqual(self.place('notebook', 2, 'unsaved')[0], 503)
        self.assertEqual(self.order('unsaved'), (200, {'result': None}))
        self.assertEqual(send(self.ports['orders'], 'pendingOrders'), (200, {'result': []}))
        self.assertEqual(send(self.ports['inventory'], 'reservation:', 'unsaved'), (200, {'result': None}))
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 25})
        self.stop(process)
        blocked.rmdir()
        self.start()
        self.assertEqual(send(self.ports['orders'], 'recover:', 'unsaved')[0], 422)
        self.assertEqual(self.place('notebook', 2, 'unsaved')[0], 200)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})

    def test_pending_list_and_recovery_of_both_outcomes_after_restart(self):
        process = self.start()
        os.killpg(self.pids['inventory'], signal.SIGSTOP)
        try:
            self.assertEqual(self.place('pen', 100, 'z-rejected')[0], 502)
            self.assertEqual(self.place('notebook', 2, 'a-confirmed')[0], 502)
        finally:
            os.killpg(self.pids['inventory'], signal.SIGCONT)
        self.stop(process)
        self.start()
        expected = [
            {'id': 'a-confirmed', 'sku': 'notebook', 'quantity': 2, 'status': 'pending'},
            {'id': 'z-rejected', 'sku': 'pen', 'quantity': 100, 'status': 'pending'},
        ]
        self.assertEqual(send(self.ports['orders'], 'pendingOrders'), (200, {'result': expected}))
        # Recovery also works through the actual Smalltalk remote-object proxy.
        script = self.path / 'recover.st'
        script.write_text(f"""| orders confirmed rejected |
orders := STRemoteObject at: 'http://127.0.0.1:{self.ports['orders']}'.
orders pendingOrders size = 2 ifFalse: [ self error: 'Missing pending orders' ].
confirmed := orders recover: 'a-confirmed'.
rejected := orders recover: 'z-rejected'.
(confirmed at: 'status') = 'confirmed' ifFalse: [ self error: 'Expected confirmed' ].
(rejected at: 'reason') = 'outOfStock' ifFalse: [ self error: 'Expected outOfStock' ].
orders pendingOrders isEmpty ifFalse: [ self error: 'Recovery incomplete' ].
Smalltalk exitSuccess.
""")
        result = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'src/ServiceTalk.st'), str(script)],
                                capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
        self.assertEqual(len(list(self.state.glob('*.json'))), 2)
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 4)

    def test_completed_only_legacy_journal_accepts_new_pending_transitions(self):
        process = self.start()
        self.assertEqual(self.reserve('pen', 2, 'legacy')[0], 200)
        self.stop(process)
        legacy = {'id': 'legacy', 'sku': 'pen', 'quantity': 2, 'status': 'confirmed'}
        (self.order_state / '1.json').write_text(json.dumps({'version': 1, 'order': legacy}))
        process = self.start()
        self.assertEqual(self.order('legacy'), (200, {'result': legacy}))
        self.assertEqual(send(self.ports['orders'], 'recover:', 'legacy'), (200, {'result': legacy}))
        current = self.place('notebook', 2, 'current')
        self.assertEqual(current[0], 200)
        self.stop(process)
        self.start()
        self.assertEqual(self.order('legacy'), (200, {'result': legacy}))
        self.assertEqual(self.order('current'), current)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 23})
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 3)

    def test_corrupt_order_journal_fails_startup_without_inventory_changes(self):
        order = {'id': 'x', 'sku': 'pen', 'quantity': 2, 'status': 'confirmed'}
        record = {'version': 1, 'order': order}
        pending = {'version': 1, 'order': dict(order, status='pending')}
        cases = [
            {'1.json': '{'},
            {'2.json': json.dumps(record)},
            {'1.json': json.dumps(dict(record, version=99))},
            {'1.json': json.dumps(dict(record, order=dict(order, quantity=0)))},
            {'1.json': json.dumps(dict(record, order=dict(order, status='unknown')))},
            {'1.json': json.dumps(dict(record, order=dict(order, status='rejected', reason='other')))},
            {'1.json': json.dumps(record), '2.json': json.dumps(record)},
            {'1.json': json.dumps(pending), '2.json': json.dumps(pending)},
            {'1.json': json.dumps(record), '2.json': json.dumps(pending)},
            {'1.json': json.dumps(pending), '2.json': json.dumps(dict(record, order=dict(order, sku='notebook')))},
            {'1.json': json.dumps(pending), '2.json': json.dumps(dict(record, order=dict(order, quantity=3)))},
            {'1.json': json.dumps({'version': 1, 'reservation': order})},
        ]
        for index, files in enumerate(cases):
            with self.subTest(files=files):
                directory = self.path / f'bad-orders-{index}'
                directory.mkdir()
                for name, content in files.items():
                    (directory / name).write_text(content)
                self.config['services'][1]['data_dir'] = str(directory)
                self.config_path.write_text(json.dumps(self.config))
                self.start(healthy=False)
                self.assertEqual({p.name: p.read_text() for p in directory.glob('*.json')}, files)
                self.assertEqual(list(self.state.glob('*.json')), [])

    def test_partial_order_file_is_ignored_and_next_order_can_be_saved(self):
        process = self.start()
        original = self.place('pen', 1, 'saved')
        self.stop(process)
        pending = self.order_state / 'receipt.pending'
        pending.write_text('{"version": 1, "order":')
        self.start()
        self.assertEqual(self.order('saved'), original)
        self.assertEqual(self.place('pen', 1, 'new')[0], 200)
        self.assertFalse(pending.exists())
        self.assertEqual(len(list(self.order_state.glob('*.json'))), 4)
        self.assertEqual(self.stock(), {'notebook': 10, 'pen': 23})


if __name__ == '__main__':
    unittest.main(verbosity=2)
