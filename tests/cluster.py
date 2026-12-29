"""Validate configuration and exercise launcher lifecycle with real Pharo VMs."""
import importlib.machinery
import importlib.util
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import tempfile
import threading
import time
import unittest
import urllib.error
from unittest.mock import patch

from integration import request

ROOT = Path(__file__).resolve().parents[1]
loader = importlib.machinery.SourceFileLoader('cluster_launcher', str(ROOT / 'scripts/cluster'))
spec = importlib.util.spec_from_loader(loader.name, loader)
cluster = importlib.util.module_from_spec(spec)
loader.exec_module(cluster)


class ClusterTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.config = self.path / 'cluster.json'
        self.log = self.path / 'cluster.log'
        sockets = [socket.socket(), socket.socket()]
        try:
            for sock in sockets:
                sock.bind(('127.0.0.1', 0))
            self.counter, self.facade = [s.getsockname()[1] for s in sockets]
        finally:
            for sock in sockets:
                sock.close()
        # Deliberately list the dependent first: configuration order is irrelevant.
        self.services = [
            {'name': 'front', 'role': 'facade', 'port': self.facade, 'peer': 'store'},
            {'name': 'store', 'role': 'counter', 'port': self.counter},
        ]
        self.write_config(self.services)

    def write_config(self, services):
        self.config.write_text(json.dumps({'services': services}))

    def launch(self):
        with self.log.open('w') as log:
            process = subprocess.Popen([str(ROOT / 'scripts/cluster'), str(self.config)],
                                       stdout=log, stderr=log)
        self.addCleanup(self.shutdown, process)
        return process

    def shutdown(self, process):
        process.terminate()
        try:
            process.wait(timeout=12)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            for pid in self.pids():
                try:
                    os.killpg(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            self.fail('launcher did not stop its services')

    def pids(self):
        return [int(pid) for pid in re.findall(r'^ready .* pid=(\d+)$', self.log.read_text(), re.M)]

    def wait_ready(self, process):
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if 'Cluster ready.' in self.log.read_text():
                return
            if process.poll() is not None:
                break
            time.sleep(0.05)
        self.fail(self.log.read_text())

    def assert_stopped(self, pids):
        for pid in pids:
            with self.assertRaises(ProcessLookupError):
                os.killpg(pid, 0)
        for port in (self.counter, self.facade):
            with socket.socket() as sock:
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                sock.bind(('127.0.0.1', port))

    def test_dependency_order_workflow_and_shutdown(self):
        for sig in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=sig):
                process = self.launch()
                self.wait_ready(process)
                self.assertEqual(re.findall(r'^ready (\w+)', self.log.read_text(), re.M),
                                 ['store', 'front'])
                pids = self.pids()
                for name, role, port in [('store', 'counter', self.counter), ('front', 'facade', self.facade)]:
                    code, status = request(port, '/status', 'GET')
                    self.assertEqual(code, 200)
                    self.assertEqual(status['service'], dict(name=name, role=role, url=f'http://127.0.0.1:{port}'))
                    self.assertTrue(status['ready'])
                result = subprocess.run([str(ROOT / 'scripts/client'),
                                         f'http://127.0.0.1:{self.facade}'],
                                        capture_output=True, text=True, timeout=15)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout), {'before': 0, 'after': 6, 'expected': 6})
                process.send_signal(sig)
                self.assertEqual(process.wait(timeout=12), 0, self.log.read_text())
                self.assert_stopped(pids)

    def test_service_exit_stops_cluster(self):
        process = self.launch()
        self.wait_ready(process)
        pids = self.pids()
        os.killpg(pids[0], signal.SIGTERM)
        self.assertEqual(process.wait(timeout=12), 1)
        self.assertIn('store exited with status', self.log.read_text())
        self.assert_stopped(pids)

    def test_occupied_port_does_not_launch_or_stop_any_service(self):
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', self.facade))
            listener.listen()
            process = self.launch()
            self.assertEqual(process.wait(timeout=10), 1)
            self.assertIn('front: cannot bind', self.log.read_text())
            self.assertEqual(self.pids(), [])
            with socket.create_connection(('127.0.0.1', self.facade), timeout=1):
                pass

    def test_launch_failure_cleans_up_previously_started_vm(self):
        children = []
        popen = subprocess.Popen

        def launch_once(*args, **kwargs):
            if children:
                raise OSError('simulated second process launch failure')
            child = popen(*args, **kwargs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            children.append(child)
            return child

        with patch.object(cluster.subprocess, 'Popen', side_effect=launch_once):
            with self.assertRaisesRegex(RuntimeError, 'front: could not launch'):
                cluster.run(cluster.configuration(self.config), threading.Event())
        self.assertEqual(len(children), 1)
        self.assertIsNotNone(children[0].poll())
        self.assert_stopped([children[0].pid])

    def test_invalid_configurations_fail_before_launch(self):
        valid = self.services
        invalid = [
            [], [None], [dict(valid[0], role='unknown')],
            [dict(valid[1], name='../bad')], [dict(valid[1], port=True)],
            [dict(valid[1], port=0)], [dict(valid[1], port=65536)],
            [valid[0], dict(valid[1], port=self.facade)],
            [valid[1], dict(valid[1], port=self.facade)],
            [valid[0]], [dict(valid[0], peer=[])],
            [dict(valid[0], peer='front')],
            [valid[0], dict(valid[1], role='facade', peer='front')],
            [dict(valid[1], typo='ignored?')],
            [dict(valid[1], role='orders')],
            [dict(valid[1], role='inventory', peer='front'), valid[0]],
            [dict(valid[1], role='inventory', data_dir='')],
            [dict(valid[1], role='inventory', data_dir=3)],
            [dict(valid[0], role='orders', data_dir=''), valid[1]],
            [dict(valid[1], data_dir='state')],
        ]
        with patch.object(cluster.subprocess, 'Popen') as launch:
            for services in invalid:
                with self.subTest(services=services):
                    self.write_config(services)
                    with self.assertRaises(ValueError):
                        cluster.run(cluster.configuration(self.config), threading.Event())
            for raw in ('{', '[]', '{"services": {}}', '{"services": [], "extra": 1}'):
                with self.subTest(raw=raw):
                    self.config.write_text(raw)
                    with self.assertRaises(ValueError):
                        cluster.configuration(self.config)
            launch.assert_not_called()

    def test_stop_requested_during_startup_cleans_up_vm(self):
        stopping = threading.Event()
        children = []
        popen = subprocess.Popen

        def launch_and_stop(*args, **kwargs):
            child = popen(*args, **kwargs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            children.append(child)
            stopping.set()
            return child

        with patch.object(cluster.subprocess, 'Popen', side_effect=launch_and_stop):
            cluster.run(cluster.configuration(self.config), stopping)
        self.assertEqual(len(children), 1)
        self.assert_stopped([children[0].pid])

    def test_readiness_timeout_cleans_up_vm(self):
        children = []
        popen = subprocess.Popen

        def launch(*args, **kwargs):
            child = popen(*args, **kwargs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            children.append(child)
            return child

        # Exercise the deadline without spending 20 seconds on a synthetic outage.
        with patch.object(cluster.subprocess, 'Popen', side_effect=launch), \
                patch.object(cluster.time, 'monotonic', side_effect=[0, 21]), \
                patch.object(cluster.urllib.request, 'urlopen', side_effect=urllib.error.URLError('offline')):
            with self.assertRaisesRegex(RuntimeError, 'store: not healthy within 20 seconds'):
                cluster.run(cluster.configuration(self.config), threading.Event())
        self.assertEqual(len(children), 1)
        self.assert_stopped([children[0].pid])


if __name__ == '__main__':
    unittest.main(verbosity=2)
