"""Complete persistent-shop acceptance using only a copied native Rust runtime.

Python's standard library is the test driver, never a service/runtime dependency.
The runtime is launched outside the checkout with no usable executable PATH.
"""
import concurrent.futures
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import unittest

from integration import ROOT, request

BINARY = Path(os.environ.get('ST_NATIVE_BINARY', ROOT / 'smalltalk-rs/target/release/smalltalk-rs'))


@unittest.skipUnless(platform.system() == 'Linux' and platform.machine() == 'x86_64',
                     'native supervision supports Linux x86-64')
class RustAcceptanceTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix='smalltalk-rs-acceptance-')
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name)
        self.binary = self.path / 'smalltalk-rs'
        shutil.copy2(BINARY, self.binary)
        self.environment = {'PATH': '/nonexistent'}
        self.processes = []
        self.addCleanup(self.cleanup)
        with socket.socket() as inventory, socket.socket() as orders:
            inventory.bind(('127.0.0.1', 0))
            orders.bind(('127.0.0.1', 0))
            self.ports = {'inventory': inventory.getsockname()[1], 'orders': orders.getsockname()[1]}
        self.config = self.path / 'shop.json'
        self.config.write_text(json.dumps({'services': [
            dict(name='orders', role='orders', port=self.ports['orders'], peer='inventory', data_dir='state/orders'),
            dict(name='inventory', role='inventory', port=self.ports['inventory'], data_dir='state/inventory')]}))

    def run_binary(self, *arguments):
        result = subprocess.run([str(self.binary), *arguments], cwd=self.path, env=self.environment,
                                capture_output=True, text=True, timeout=25)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return result

    def start(self):
        log = self.path / f'cluster-{len(self.processes)}.log'
        with log.open('w') as output:
            process = subprocess.Popen([str(self.binary), 'cluster', str(self.config)], cwd=self.path,
                                       env=self.environment, stdout=output, stderr=output)
        self.processes.append((process, log))
        deadline = time.monotonic() + 25
        while process.poll() is None and time.monotonic() < deadline:
            if 'Cluster ready.' in log.read_text():
                pids = {name: int(pid) for name, pid in re.findall(r'^ready (\w+) .* pid=(\d+)$', log.read_text(), re.M)}
                self.assertEqual(list(pids), ['inventory', 'orders'])
                return process, log, pids
            time.sleep(.02)
        self.fail(log.read_text())

    def cleanup(self):
        for process, log in reversed(self.processes):
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=12)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                for pid in re.findall(r'^ready .* pid=(\d+)$', log.read_text(), re.M):
                    try:
                        os.killpg(int(pid), signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                self.fail('native supervisor did not finish cleanup: ' + log.read_text())

    def assert_stopped(self, pids):
        for pid in pids.values():
            with self.assertRaises(ProcessLookupError):
                os.killpg(pid, 0)
        for port in self.ports.values():
            with socket.socket() as listener:
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind(('127.0.0.1', port))

    def call(self, role, selector, *arguments, trace=None):
        payload = dict(selector=selector, arguments=list(arguments))
        if trace is not None:
            payload['requestId'] = trace
        return request(self.ports[role], data=payload)

    def place(self, sku, quantity, identity, trace=None):
        return self.call('orders', 'place:quantity:withId:', sku, quantity, identity, trace=trace)

    def stock(self):
        code, body = self.call('inventory', 'catalog')
        self.assertEqual(code, 200)
        return {item['sku']: item['available'] for item in body['result']}

    def phase(self, description):
        print('acceptance: ' + description, flush=True)

    def test_complete_standalone_persistent_cluster(self):
        help_text = self.run_binary('--help')
        self.assertIn('cluster CONFIG', help_text.stdout)
        self.assertIn('demo [--shop]', help_text.stdout)
        self.assertEqual(help_text.stderr, '')
        self.assertEqual(self.run_binary('-h').stdout, help_text.stdout)
        plan = json.loads(self.run_binary('check-config', str(self.config)).stdout)
        self.assertEqual([s['name'] for s in plan], ['inventory', 'orders'])
        self.assertEqual(plan[0]['data_dir'], str(self.path / 'state/inventory'))
        self.assertFalse((self.path / 'state').exists(), 'validation must not create state')
        process, log, pids = self.start()
        for role in ('inventory', 'orders'):
            self.assertEqual(request(self.ports[role], '/health', 'GET'), (200, {'status': 'ok'}))
            code, status = request(self.ports[role], '/status', 'GET')
            self.assertEqual(code, 200)
            self.assertEqual(status['service'], dict(name=role, role=role, url=f'http://127.0.0.1:{self.ports[role]}'))
            self.assertTrue(status['ready'])
            self.assertEqual(status['mailbox']['outstanding'], 0)
        self.phase('copied binary validates, starts and identifies the persistent shop')

        accepted = self.place('notebook', 2, 'accepted', trace='accept-first')
        self.assertEqual(accepted, (200, {'result': dict(id='accepted', sku='notebook', quantity=2, status='confirmed')}))
        self.assertEqual(self.place('notebook', 2, 'accepted'), accepted)
        rejected = self.place('pen', 100, 'rejected')
        self.assertEqual(rejected[0], 200)
        self.assertEqual(rejected[1]['result']['status'], 'rejected')
        self.assertEqual(rejected[1]['result']['reason'], 'outOfStock')
        self.assertEqual(request(self.ports['orders'], raw=b'{')[0], 400)
        self.assertEqual(self.call('orders', 'initialize')[0], 404)
        self.assertEqual(self.stock(), {'notebook': 8, 'pen': 25})
        records = [json.loads(line) for line in log.read_text().splitlines() if line.startswith('{')]
        correlated = [r for r in records if r['requestId'] == 'accept-first']
        self.assertEqual({r['service'] for r in correlated}, {'orders', 'inventory'})
        self.assertTrue(any(r['event'] == 'remote.finished' and r['status'] == 200 for r in correlated))
        self.assertTrue(any(r['event'] == 'message.finished' and r['service'] == 'inventory' for r in correlated))
        self.phase('successful/rejected/invalid calls, duplicate safety and cross-service trace pass')

        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            replies = list(pool.map(lambda i: self.place('notebook', 1, f'parallel-{i}', trace=f'accept-{i}'), range(12)))
        self.assertTrue(all(code == 200 for code, _ in replies))
        self.assertEqual(sum(body['result']['status'] == 'confirmed' for _, body in replies), 8)
        self.assertEqual(sum(body['result']['status'] == 'rejected' for _, body in replies), 4)
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            duplicates = list(pool.map(lambda _: self.place('pen', 2, 'duplicate'), range(8)))
        self.assertTrue(all(reply == duplicates[0] for reply in duplicates))
        self.assertEqual(duplicates[0][1]['result']['status'], 'confirmed')
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 23})
        self.phase('concurrent orders cannot oversell and concurrent repeats allocate once')

        # A paused peer stays owned by the supervisor while HTTP calls time out.
        os.kill(pids['inventory'], signal.SIGSTOP)
        self.assertFalse(request(self.ports['orders'], '/status', 'GET')[1]['ready'])
        self.assertEqual(request(self.ports['orders'], '/health', 'GET'), (200, {'status': 'ok'}))
        self.assertEqual(self.place('pen', 3, 'unfinished', trace='accept-outage')[0], 502)
        pending = self.call('orders', 'order:', 'unfinished')
        self.assertEqual(pending[1]['result']['status'], 'pending')
        process.terminate()
        self.assertEqual(process.wait(timeout=12), 0, log.read_text())
        self.assert_stopped(pids)
        self.phase('dependency outage persists intent; bounded shutdown kills/reaps even a stopped peer')

        process, log, pids = self.start()
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 23})
        self.assertEqual(self.call('orders', 'order:', 'accepted'), accepted)
        self.assertEqual(self.call('orders', 'order:', 'rejected'), rejected)
        self.assertEqual(self.call('orders', 'order:', 'unfinished'), pending)
        unfinished = self.call('orders', 'pendingOrders')[1]['result']
        self.assertEqual([entry['id'] for entry in unfinished], ['unfinished'])
        recovered = self.call('orders', 'recover:', 'unfinished', trace='accept-recover')
        self.assertEqual(recovered[0], 200)
        self.assertEqual(recovered[1]['result']['status'], 'confirmed')
        self.assertEqual(self.call('orders', 'recover:', 'unfinished'), recovered)
        self.assertEqual(self.place('pen', 3, 'unfinished'), recovered)
        self.assertEqual(self.call('orders', 'pendingOrders'), (200, {'result': []}))
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 20})
        self.phase('restart replays accepted/pending records; explicit same-ID recovery allocates once')

        # Kill a service after acknowledged updates; supervision must stop peers.
        os.kill(pids['inventory'], signal.SIGKILL)
        self.assertEqual(process.wait(timeout=12), 1, log.read_text())
        self.assertIn('inventory exited with status', log.read_text())
        self.assert_stopped(pids)
        process, log, pids = self.start()
        self.assertEqual(self.call('orders', 'order:', 'unfinished'), recovered)
        self.assertEqual(self.place('pen', 2, 'duplicate'), duplicates[0])
        self.assertEqual(self.stock(), {'notebook': 0, 'pen': 20})
        process.send_signal(signal.SIGINT)
        self.assertEqual(process.wait(timeout=12), 0, log.read_text())
        self.assert_stopped(pids)
        self.phase('service crash cleans peers; journals/locks survive replay and SIGINT cleans all processes')

        counter_demo = self.run_binary('demo')
        counter = json.loads(counter_demo.stdout.splitlines()[-1])
        self.assertEqual(counter, dict(before=0, after=6, expected=6))
        shop_demo = self.run_binary('demo', '--shop')
        shop = json.loads(shop_demo.stdout.splitlines()[-1])
        self.assertEqual(shop['confirmed']['status'], 'confirmed')
        self.assertEqual(shop['rejected']['status'], 'rejected')
        for output in (counter_demo.stdout, shop_demo.stdout):
            demo_pids = re.findall(r'^ready .* pid=(\d+)$', output, re.M)
            self.assertEqual(len(demo_pids), 2)
            for pid in demo_pids:
                with self.assertRaises(ProcessLookupError):
                    os.killpg(int(pid), 0)
        self.phase('both embedded demos pass without Pharo, Python launchers, runtime files or PATH')


if __name__ == '__main__':
    unittest.main(verbosity=2)
