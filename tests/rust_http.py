"""Run the unchanged Smalltalk remote proxy on Rust against live Pharo services.

The peer cluster is the existing authorized comparison implementation. The Rust
client has an empty environment and unusable PATH, with no interpreter fallback.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, free_port, request, send
from rust_json import same_value


class RustHttpTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
        subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                        str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
        cls.binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
        (ROOT / '.run').mkdir(exist_ok=True)
        cls.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        cls.addClassCleanup(cls.directory.cleanup)
        cls.path = Path(cls.directory.name)
        ports = set()
        for role in ('counter', 'facade', 'inventory', 'orders'):
            port = free_port()
            while port in ports:
                port = free_port()
            ports.add(port)
            setattr(cls, role, port)
        config = dict(services=[
            dict(name='counter', role='counter', port=cls.counter),
            dict(name='facade', role='facade', port=cls.facade, peer='counter'),
            dict(name='inventory', role='inventory', port=cls.inventory),
            dict(name='orders', role='orders', port=cls.orders, peer='inventory'),
        ])
        config_path = cls.path / 'cluster.json'
        config_path.write_text(json.dumps(config))
        cls.log_path = cls.path / 'cluster.log'
        with cls.log_path.open('w') as log:
            cls.process = subprocess.Popen([str(ROOT / 'scripts/cluster'), str(config_path)], stdout=log, stderr=log)
        cls.addClassCleanup(cls.stop)
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if 'Cluster ready.' in cls.log_path.read_text():
                return
            if cls.process.poll() is not None:
                break
            time.sleep(0.05)
        raise AssertionError(cls.log_path.read_text())

    @classmethod
    def stop(cls):
        cls.process.terminate()
        try:
            code = cls.process.wait(timeout=12)
        except subprocess.TimeoutExpired:
            cls.process.kill()
            cls.process.wait()
            raise AssertionError('comparison cluster did not stop')
        if code != 0:
            raise AssertionError(cls.log_path.read_text())

    def evaluate(self, source):
        path = self.path / 'client.st'
        path.write_text(source.replace('!', '!!'))
        result = subprocess.run([str(self.binary), 'run-json', str(ROOT / 'src/ServiceTalk.st'), str(path)],
                                env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=8)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def proxy(self, role):
        return f"(STRemoteObject at: 'http://127.0.0.1:{getattr(self, role)}')"

    def stock(self):
        return {p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']}

    def test_client_results_match_independent_pharo_client_for_read_and_error_cases(self):
        direct = (f"| client body | client := ZnClient new url: 'http://127.0.0.1:{self.counter}/messages'; "
                  "timeout: 2; numberOfRetries: 0; followRedirects: false; "
                  "entity: (ZnEntity json: '{\"selector\":\"add:\",\"arguments\":[-1]}'); yourself. "
                  "[ body := client post. {client response code. STONJSON fromString: body} ] ensure: [ client close ]")
        sources = [f'{self.proxy("counter")} value', f'{self.proxy("inventory")} catalog',
                   f'{self.proxy("orders")} pendingOrders',
                   f"[ {self.proxy('counter')} add: -1 ] on: STRemoteError do: [ :error | {{error class name. error messageText}} ]",
                   direct]
        jobs = self.path / 'jobs.json'
        jobs.write_text(json.dumps([dict(mode='source', input=source) for source in sources]))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'src/ServiceTalk.st'), str(ROOT / 'tests/fixtures/json-oracle.st')],
                                env=dict(os.environ, ST_JSON_JOBS=str(jobs)), capture_output=True, text=True, timeout=20)
        self.assertEqual(oracle.returncode, 0, oracle.stderr)
        for source, expected in zip(sources, json.loads(oracle.stdout), strict=True):
            self.assertIn('value', expected, expected)
            self.assertTrue(same_value(self.evaluate(source), expected['value']), (source, expected))

    def test_counter_state_and_original_checked_in_example(self):
        before = send(self.counter, 'value')[1]['result']
        source = (ROOT / 'examples/remote-counter.st').read_text().replace('http://127.0.0.1:19081', f'http://127.0.0.1:{self.counter}')
        self.assertEqual(self.evaluate(source), dict(before=before, after=before + 6, value=before + 6))
        self.assertEqual(send(self.counter, 'value'), (200, dict(result=before + 6)))

    def test_two_hops_through_the_existing_facade(self):
        before = send(self.counter, 'value')[1]['result']
        self.assertEqual(self.evaluate(f'{self.proxy("facade")} addTwice: 4'), before + 8)
        self.assertEqual(self.evaluate(f'{self.proxy("facade")} value'), before + 8)
        self.assertEqual(send(self.counter, 'value'), (200, dict(result=before + 8)))

    def test_inventory_receipts_duplicates_catalog_and_unknown_lookup(self):
        before = self.stock()
        source = (f"| inventory first repeat | inventory := {self.proxy('inventory')}. "
                  "first := inventory reserve: 'notebook' quantity: 2 withId: 'rust-http-予約😀'. "
                  "repeat := inventory reserve: 'notebook' quantity: 2 withId: 'rust-http-予約😀'. "
                  "{first. repeat. inventory reservation: 'rust-http-予約😀'. inventory reservation: 'missing'}")
        receipt = dict(id='rust-http-予約😀', sku='notebook', quantity=2, status='reserved')
        self.assertEqual(self.evaluate(source), [receipt, receipt, receipt, None])
        self.assertEqual(self.stock(), dict(before, notebook=before['notebook'] - 2))

    def test_order_workflow_through_the_existing_inventory_peer(self):
        before = self.stock()
        source = (f"| orders first repeat | orders := {self.proxy('orders')}. "
                  "first := orders place: 'pen' quantity: 2 withId: 'rust-http-order'. "
                  "repeat := orders place: 'pen' quantity: 2 withId: 'rust-http-order'. "
                  "{first. repeat. orders order: 'rust-http-order'. orders pendingOrders}")
        order = dict(id='rust-http-order', sku='pen', quantity=2, status='confirmed')
        self.assertEqual(self.evaluate(source), [order, order, order, []])
        self.assertEqual(self.stock(), dict(before, pen=before['pen'] - 2))

    def test_original_facade_and_order_methods_execute_on_rust_with_pharo_peers(self):
        counter_before = send(self.counter, 'value')[1]['result']
        self.assertEqual(self.evaluate(f"(STCounterFacade at: 'http://127.0.0.1:{self.counter}') addTwice: 2"), counter_before + 4)
        before = self.stock()
        source = (f"| orders first repeat rejected recovered | orders := STOrders at: 'http://127.0.0.1:{self.inventory}'. "
                  "first := orders place: 'pen' quantity: 2 withId: 'local-rust-order'. "
                  "repeat := orders place: 'pen' quantity: 2 withId: 'local-rust-order'. "
                  "rejected := orders place: 'notebook' quantity: 1000000 withId: 'local-rust-rejected'. "
                  "recovered := orders recover: 'local-rust-order'. "
                  "[ orders place: 'unknown' quantity: 1 withId: 'local-rust-pending' ] on: STRemoteError do: [ :error | nil ]. "
                  "{first. repeat. orders order: 'local-rust-order'. rejected. recovered. orders order: 'local-rust-pending'}")
        confirmed = dict(id='local-rust-order', sku='pen', quantity=2, status='confirmed')
        rejected = dict(id='local-rust-rejected', sku='notebook', quantity=1000000, status='rejected', reason='outOfStock')
        pending = dict(id='local-rust-pending', sku='unknown', quantity=1, status='pending')
        self.assertEqual(self.evaluate(source), [confirmed, confirmed, confirmed, rejected, confirmed, pending])
        self.assertEqual(self.stock(), dict(before, pen=before['pen'] - 2))

    def test_downstream_validation_and_unexported_errors_are_remote_errors(self):
        before = send(self.counter, 'value')[1]['result']
        for expression in [f"{self.proxy('counter')} add: -1",
                           f"{self.proxy('counter')} send: #initialize withArguments: #()",
                           f"{self.proxy('inventory')} reserve: 'pen' quantity: (STONJSON fromString: '1.5') withId: 'fraction'"]:
            value = self.evaluate(f'[ {expression} ] on: STRemoteError do: [ :error | {{error class name. error messageText}} ]')
            self.assertEqual(value[0], 'STRemoteError')
            self.assertTrue(value[1])
        self.assertEqual(send(self.counter, 'value'), (200, dict(result=before)))

    def test_unavailable_peer_is_bounded_and_does_not_poison_later_clients(self):
        port = free_port()
        start = time.monotonic()
        result = self.evaluate(f"[ (STRemoteObject at: 'http://127.0.0.1:{port}') value ] on: STRemoteError do: [ :error | error class name ]")
        self.assertEqual(result, 'STRemoteError')
        self.assertLess(time.monotonic() - start, 5)
        self.assertEqual(self.evaluate(f'{self.proxy("counter")} value'), send(self.counter, 'value')[1]['result'])


if __name__ == '__main__':
    unittest.main(verbosity=2)
