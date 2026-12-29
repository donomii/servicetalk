"""Native configuration policy versus existing Python and independent Pharo core."""
import copy
import json
import os
from pathlib import Path
import random
import shutil
import socket
import subprocess
import tempfile
import unittest

from cluster import cluster
from integration import ROOT

BINARY = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'


class RustConfigurationTests(unittest.TestCase):
    def setUp(self):
        (ROOT / '.run').mkdir(exist_ok=True)
        self.directory = tempfile.TemporaryDirectory(dir=ROOT / '.run')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name)
        self.config = self.path / 'config.json'
        self.results = []

    def compare(self, source):
        if not isinstance(source, str):
            source = json.dumps(source, ensure_ascii=False)
        self.config.write_text(source)
        try:
            expected = cluster.configuration(self.config)
        except (ValueError, OSError, RuntimeError):
            expected = None
        result = subprocess.run([str(BINARY), 'check-config', str(self.config)],
                                env={'PATH': '/nonexistent', 'ST_DATA_DIR': str(self.path / 'must-not-create'),
                                     'ST_ROLE': 'inventory'}, cwd=self.path,
                                capture_output=True, text=True, timeout=10)
        self.assertFalse((self.path / 'must-not-create').exists())
        if expected is None:
            self.assertNotEqual(result.returncode, 0, source)
            self.assertEqual(result.stdout, '')
            self.assertTrue(result.stderr)
        else:
            self.assertEqual(result.returncode, 0, (source, result.stderr))
            self.assertEqual(json.loads(result.stdout), expected)
        self.results.append((source, expected))
        return expected

    def test_existing_configurations_and_generated_dependency_batches(self):
        for path in [ROOT / 'cluster.json', ROOT / 'examples/shop.json', ROOT / 'examples/shop-persistent.json']:
            self.compare(path.read_text())
        rng = random.Random(20261229)
        for _ in range(40):
            services = []
            for index in range(rng.randrange(1, 13)):
                role = rng.choice(['counter', 'inventory'] if not services else ['counter', 'inventory', 'facade', 'orders'])
                service = dict(name=f'service-{index}', role=role, port=18000 + index)
                if role in ('facade', 'orders'):
                    service['peer'] = rng.choice(services)['name']
                if role in ('inventory', 'orders') and rng.choice([False, True]):
                    service['data_dir'] = f'state/{index}'
                services.append(service)
            rng.shuffle(services)
            self.compare(dict(services=services))
        # Batch ordering is observable: newly ready nodes wait until the next batch.
        plan = self.compare(dict(services=[
            dict(name='front', role='facade', port=18002, peer='base'),
            dict(name='other', role='counter', port=18003),
            dict(name='base', role='counter', port=18001)]))
        self.assertEqual([s['name'] for s in plan], ['other', 'base', 'front'])

    def test_schema_type_name_port_peer_and_cycle_rejections(self):
        base = dict(name='base', role='counter', port=18001)
        front = dict(name='front', role='facade', port=18002, peer='base')
        invalid = [[], [None], [dict(base, role='unknown')], [front], [dict(front, peer=[])],
                   [dict(front, peer='front')], [base, dict(base, port=18003)],
                   [base, dict(front, port=18001)], [dict(base, role='facade', peer='front'), front],
                   [dict(base, extra=True)], [dict(base, data_dir='state')],
                   [dict(base, role='inventory', peer='front'), front], [dict(base, role='orders')]]
        for field in ('name', 'role', 'port'):
            invalid.append([{k: v for k, v in base.items() if k != field}])
        for name in ['', 'A', '1base', '-base', '../base', 'base_1', 'base\n', 'basé', True, 1, None, []]:
            invalid.append([dict(base, name=name)])
        for port in [True, False, None, [], '18001', 0, 1023, 65536, -1, 18001.0]:
            invalid.append([dict(base, port=port)])
        for directory in ['', ' ', '\t\r\n', '\x1c\x1f', '\u0085\u00a0', '\u2003', '\u3000', 3, [], None, '\0state']:
            invalid.append([dict(base, role='inventory', data_dir=directory)])
        for services in invalid:
            self.compare(dict(services=services))
        for source in ['{', '[]', 'null', '{}', '{"services":{}}', '{"services":[],"extra":1}',
                       '{"services":[{"name":"a","role":"counter","port":18e3}]}',
                       '{"services":[{"name":"a","role":"counter","port":180000e-1}]}',
                       '{"services":[{"name":"a","role":"counter","port":999999999999999999999999}]}']:
            self.compare(source)

    def test_path_resolution_matches_config_directory_without_creating_state(self):
        (self.path / 'real/nested').mkdir(parents=True)
        (self.path / 'link').symlink_to('real/nested', target_is_directory=True)
        (self.path / 'dangling').symlink_to('absent/nested', target_is_directory=True)
        for path in ['state', './state', '../state', 'absent/../state', 'link/../state',
                     'dangling/../state', '  state  ', "quotes'!\n雪/state", str(self.path / 'absolute'),
                     '//tmp/../state', 'state/\u200b']:
            self.compare(dict(services=[dict(name='stock', role='inventory', port=18001, data_dir=path)]))
        self.assertEqual(sorted(p.name for p in self.path.iterdir()), ['config.json', 'dangling', 'link', 'real'])
        # The configuration itself may be reached through a symlink; its real
        # parent remains the base for relative state paths.
        nested = self.path / 'configs'
        nested.mkdir()
        target = nested / 'actual.json'
        target.write_text(json.dumps(dict(services=[dict(name='stock', role='inventory', port=18001, data_dir='state')])))
        self.config.unlink()
        self.config.symlink_to(target)
        result = subprocess.run([str(BINARY), 'check-config', str(self.config)],
                                env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=5)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), cluster.configuration(self.config))
        self.assertFalse((nested / 'state').exists())

    def test_copied_binary_checks_without_sources_path_or_port_access(self):
        executable = self.path / 'standalone'
        shutil.copy2(BINARY, executable)
        with socket.socket() as occupied:
            occupied.bind(('127.0.0.1', 0))
            occupied.listen()
            self.config.write_text(json.dumps(dict(services=[dict(name='a', role='inventory',
                port=occupied.getsockname()[1], data_dir='state')])))
            result = subprocess.run([str(executable), 'check-config', 'config.json'], cwd=self.path,
                                    env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), cluster.configuration(self.config))
            self.assertFalse((self.path / 'state').exists())
            with socket.create_connection(occupied.getsockname(), timeout=1):
                pass
        for arguments in [[], ['check-config'], ['check-config', 'absent'], ['check-config', 'config.json', 'extra']]:
            result = subprocess.run([str(executable), *arguments], cwd=self.path,
                                    env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=5)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, '')

    def test_policy_execution_matches_pharo_with_its_own_collections(self):
        base = dict(name='base', role='counter', port=18001)
        front = dict(name='front', role='facade', port=18002, peer='base')
        documents = [dict(services=[front, base]), dict(services=[base]),
                     dict(services=[dict(base, role='inventory', data_dir='state/../receipts')]),
                     dict(services=[dict(front, role='orders', data_dir='orders'), base]),
                     dict(services=[]), dict(services=[None]), dict(services=[dict(base, port=True)]),
                     dict(services=[dict(base, port=18001.0)]), dict(services=[dict(base, name='A')]),
                     dict(services=[dict(base, data_dir='invalid')]), dict(services=[front]),
                     dict(services=[dict(front, peer='front')]), dict(services=[base, copy.deepcopy(base)]),
                     dict(services=[dict(base, role='inventory', data_dir='  ')]),
                     dict(services=[dict(base, typo=1)]), dict(services=[dict(front, peer=[]), base])]
        expected = [self.compare(document) for document in documents]
        jobs = self.path / 'jobs.json'
        jobs.write_text(json.dumps([dict(document=document, base=str(self.path)) for document in documents]))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'tests/fixtures/config-host.st'),
                                 str(ROOT / 'src/ServiceTalk-Cluster.st'),
                                 str(ROOT / 'tests/fixtures/config-oracle.st')],
                                env=dict(os.environ, ST_CONFIG_JOBS=str(jobs)), capture_output=True, text=True, timeout=30)
        self.assertEqual(oracle.returncode, 0, oracle.stdout + oracle.stderr)
        self.assertTrue(oracle.stdout.startswith('['), oracle.stdout + oracle.stderr)
        actual = json.loads(oracle.stdout)
        self.assertEqual(len(actual), len(expected))
        for value, result in zip(actual, expected, strict=True):
            if result is None:
                self.assertIn('error', value)
            else:
                self.assertEqual(value, dict(value=result))


if __name__ == '__main__':
    unittest.main(verbosity=2)
