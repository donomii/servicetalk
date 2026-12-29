"""Direct Rust journal startup and optional bidirectional Pharo state migration."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, free_port, request, send

BINARY = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'


class RustPersistenceTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.processes = []
        self.addCleanup(self.stop_all)

    def stop(self, process):
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            self.fail('service did not stop')

    def stop_all(self):
        for process in reversed(self.processes):
            self.stop(process)

    def command(self, backend, role, directory, peer=None):
        port = free_port()
        if backend == 'rust':
            command = [str(BINARY), 'st', str(ROOT / 'src/ServiceTalk.st'), str(ROOT / 'scripts/serve.st')]
            environment = {'PATH': '/nonexistent', 'ST_ROLE': role, 'ST_PORT': str(port), 'ST_DATA_DIR': str(directory)}
        else:
            command = [str(ROOT / 'scripts/serve'), role, str(port)]
            environment = dict(os.environ, ST_BACKEND='pharo', ST_DATA_DIR=str(directory))
        if peer is not None:
            environment['ST_PEER'] = f'http://127.0.0.1:{peer}'
            if backend == 'pharo':
                command.append(environment['ST_PEER'])
        return port, command, environment

    def start(self, backend, role, directory, peer=None):
        port, command, environment = self.command(backend, role, directory, peer)
        log = self.root / f'{port}.log'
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

    def busy(self, backend, directory):
        _, command, environment = self.command(backend, 'inventory', directory)
        result = subprocess.run(command, env=environment, capture_output=True, text=True, timeout=8)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('already in use', result.stderr)

    def test_direct_binary_creates_owns_and_recovers_state_without_launchers(self):
        directory = self.root / 'nested' / 'state'
        port, process = self.start('rust', 'inventory', directory)
        expected = send(port, 'reserve:quantity:withId:', 'pen', 2, '予約😀')
        self.assertEqual(expected[0], 200)
        self.assertEqual(json.loads((directory / '1.json').read_text()), dict(version=1, reservation=expected[1]['result']))
        self.busy('rust', directory)
        process.kill()
        process.wait(timeout=5)
        port, _ = self.start('rust', 'inventory', directory)
        self.assertEqual(send(port, 'reserve:quantity:withId:', 'pen', 2, '予約😀'), expected)
        self.assertEqual(len(list(directory.glob('*.json'))), 1)
        self.assertEqual(send(port, 'catalog')[1]['result'][1]['available'], 23)

    def test_direct_invalid_state_role_fails_before_creating_directory(self):
        directory = self.root / 'uncreated'
        _, command, environment = self.command('rust', 'counter', directory)
        result = subprocess.run(command, env=environment, capture_output=True, text=True, timeout=5)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('ST_DATA_DIR requires inventory or orders', result.stderr)
        self.assertFalse(directory.exists())

    def test_direct_program_budget_replays_one_hundred_records(self):
        directory = self.root / 'many-records'
        port, process = self.start('rust', 'inventory', directory)
        for index in range(100):
            self.assertEqual(send(port, 'reserve:quantity:withId:', 'pen', 1, f'id-{index}')[0], 200)
        self.assertEqual(len(list(directory.glob('*.json'))), 100)
        # No file stream may remain open merely because its arena handle does.
        descriptors = Path(f'/proc/{process.pid}/fd')
        if descriptors.exists():
            self.assertLessEqual(len(list(descriptors.iterdir())), 10)
        self.stop(process)
        port, _ = self.start('rust', 'inventory', directory)
        self.assertEqual(send(port, 'catalog')[1]['result'][1]['available'], 0)
        for index in (0, 24, 25, 99):
            outcome = send(port, 'reservation:', f'id-{index}')
            self.assertEqual(outcome[0], 200)
            self.assertEqual(outcome[1]['result']['status'], 'reserved' if index < 25 else 'outOfStock')
        self.assertEqual(send(port, 'reserve:quantity:withId:', 'pen', 1, 'id-0')[0], 200)
        self.assertEqual(len(list(directory.glob('*.json'))), 100)

    @unittest.skipUnless(os.environ.get('ST_MIXED_TESTS') == '1', 'set ST_MIXED_TESTS=1 for the installed Pharo oracle')
    def test_both_backends_replay_each_others_completed_and_pending_journals(self):
        inventory_dir, orders_dir = self.root / 'inventory', self.root / 'orders'
        inventory, inventory_process = self.start('pharo', 'inventory', inventory_dir)
        orders, orders_process = self.start('pharo', 'orders', orders_dir, inventory)
        confirmed = send(orders, 'place:quantity:withId:', 'pen', 2, '保存😀')
        self.assertEqual(confirmed[1]['result']['status'], 'confirmed')
        # Persist two intents whose downstream outcomes are still unknown.
        self.stop(inventory_process)
        for sku, quantity, key in [('notebook', 2, 'pending-ok'), ('pen', 100, 'pending-no')]:
            self.assertEqual(send(orders, 'place:quantity:withId:', sku, quantity, key)[0], 502)
        self.stop(orders_process)
        inventory, _ = self.start('rust', 'inventory', inventory_dir)
        self.busy('pharo', inventory_dir)
        orders, _ = self.start('rust', 'orders', orders_dir, inventory)
        self.assertEqual(send(orders, 'order:', '保存😀'), confirmed)
        self.assertEqual(len(send(orders, 'pendingOrders')[1]['result']), 2)
        recovered = send(orders, 'recover:', 'pending-ok')
        rejected = send(orders, 'recover:', 'pending-no')
        self.assertEqual(recovered[1]['result']['status'], 'confirmed')
        self.assertEqual(rejected[1]['result']['status'], 'rejected')
        self.assertEqual(send(orders, 'pendingOrders'), (200, dict(result=[])))
        stock = send(inventory, 'catalog')
        self.stop_all()
        inventory, _ = self.start('pharo', 'inventory', inventory_dir)
        self.busy('rust', inventory_dir)
        orders, _ = self.start('pharo', 'orders', orders_dir, inventory)
        self.assertEqual(send(orders, 'order:', '保存😀'), confirmed)
        self.assertEqual(send(orders, 'recover:', 'pending-ok'), recovered)
        self.assertEqual(send(orders, 'recover:', 'pending-no'), rejected)
        self.assertEqual(send(inventory, 'catalog'), stock)
        extra = send(orders, 'place:quantity:withId:', 'pen', 1, 'back-to-rust')
        self.assertEqual(extra[1]['result']['status'], 'confirmed')
        self.stop_all()
        inventory, _ = self.start('rust', 'inventory', inventory_dir)
        orders, _ = self.start('rust', 'orders', orders_dir, inventory)
        self.assertEqual(send(orders, 'order:', 'back-to-rust'), extra)
        self.assertEqual(send(inventory, 'catalog')[1]['result'][1]['available'], 22)
        self.assertEqual(len(list(inventory_dir.glob('*.json'))), 4)
        self.assertEqual(len(list(orders_dir.glob('*.json'))), 8)


if __name__ == '__main__':
    unittest.main(verbosity=2)
