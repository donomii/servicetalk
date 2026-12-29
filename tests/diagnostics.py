"""Trace IDs and structured stderr across real Smalltalk HTTP boundaries."""
import concurrent.futures
import json
import os
import subprocess
import time
import unittest

import inspection
from integration import ROOT, free_port, request, send


class DiagnosticsTests(unittest.TestCase):
    setUp = inspection.InspectionTests.setUp
    stop = inspection.InspectionTests.stop

    def start(self, role, peer=None, backend=None, name=None):
        port = free_port()
        environment = dict(os.environ)
        for key in ('ST_DATA_DIR', 'ST_NAME', 'ST_PEER'):
            environment.pop(key, None)
        if backend:
            environment['ST_BACKEND'] = backend
        if name:
            environment['ST_NAME'] = name
        command = [str(ROOT / 'scripts/serve'), role, str(port)]
        if peer is not None:
            command.append(f'http://127.0.0.1:{peer}')
        log = self.path / f'{port}.log'
        with log.open('w') as output:
            process = subprocess.Popen(command, env=environment, stdout=output, stderr=output)
        self.processes.append(process)
        deadline = time.monotonic() + 20
        while process.poll() is None and time.monotonic() < deadline:
            try:
                if request(port, '/health', 'GET')[0] == 200:
                    return port
            except (OSError, ValueError):
                pass
            time.sleep(.02)
        self.fail(log.read_text())

    def call(self, port, selector, arguments, identity):
        return request(port, data=dict(selector=selector, arguments=arguments, requestId=identity))

    def records(self, port):
        result = []
        for line in (self.path / f'{port}.log').read_text().splitlines():
            if line.startswith('{'):
                record = json.loads(line)
                self.assertEqual(set(record), {'event', 'requestId', 'service', 'url', 'selector', 'peer', 'status'})
                result.append(record)
        return result

    def check_chain(self, front_backend=None, back_backend=None):
        counter = self.start('counter', backend=back_backend, name='store')
        facade = self.start('facade', counter, front_backend, 'front')
        self.assertEqual(self.call(facade, 'addTwice:', [3], 'customer-1'), (200, {'result': 6}))
        front, back = self.records(facade), self.records(counter)
        self.assertEqual([r['event'] for r in front], ['message.received', 'message.started',
            'remote.started', 'remote.finished', 'remote.started', 'remote.finished', 'message.finished', 'message.reply'])
        self.assertEqual([r['event'] for r in back], ['message.received', 'message.started',
            'message.finished', 'message.reply'] * 2)
        self.assertEqual({r['requestId'] for r in front + back}, {'customer-1'})
        self.assertEqual({r['service'] for r in front}, {'front'})
        self.assertEqual({r['service'] for r in back}, {'store'})
        self.assertEqual({r['selector'] for r in back}, {'add:'})
        self.assertEqual({r['peer'] for r in front if r['event'].startswith('remote.')},
                         {f'http://127.0.0.1:{counter}'})
        self.assertTrue(all(r['status'] == 200 for r in front + back
                            if r['event'].endswith(('finished', 'reply'))))

    def test_cross_service_correlation_preserves_existing_results(self):
        self.check_chain()

    @unittest.skipUnless(os.environ.get('ST_MIXED_TESTS') == '1', 'optional independent Pharo peers')
    def test_both_mixed_runtime_directions_forward_the_same_id(self):
        self.check_chain('rust', 'pharo')
        self.check_chain('pharo', 'rust')

    def test_generated_ids_are_forwarded_and_context_does_not_leak_to_next_request(self):
        counter = self.start('counter')
        facade = self.start('facade', counter)
        self.assertEqual(self.call(facade, 'value', [], 'provided'), (200, {'result': 0}))
        self.assertEqual(send(facade, 'value'), (200, {'result': 0}))
        self.assertEqual(send(facade, 'value'), (200, {'result': 0}))
        replies = [r for r in self.records(facade) if r['event'] == 'message.reply']
        expected = ['provided', f'local-{facade}-1', f'local-{facade}-2']
        self.assertEqual([r['requestId'] for r in replies], expected)
        forwarded = [r['requestId'] for r in self.records(counter) if r['event'] == 'message.received']
        self.assertEqual(forwarded, expected)

    def test_concurrent_ids_and_error_logs_do_not_contain_payloads(self):
        counter = self.start('counter')
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            replies = list(pool.map(lambda index: self.call(counter, 'add:', [1], f'parallel-{index}'), range(24)))
        self.assertTrue(all(code == 200 for code, _ in replies))
        records = self.records(counter)
        for index in range(24):
            events = [r['event'] for r in records if r['requestId'] == f'parallel-{index}']
            self.assertEqual(events, ['message.received', 'message.started', 'message.finished', 'message.reply'])
        self.assertEqual(self.call(counter, 'add:', ['private-payload-sentinel'], 'invalid')[0], 422)
        records = self.records(counter)
        self.assertEqual([r['status'] for r in records if r['requestId'] == 'invalid'], [0, 0, 422, 422])
        self.assertNotIn('private-payload-sentinel', (self.path / f'{counter}.log').read_text())
        self.assertEqual(send(counter, 'value'), (200, {'result': 24}))

    def test_invalid_ids_never_invoke_and_boundaries_remain_read_only(self):
        counter = self.start('counter')
        for identity in ('', 'x' * 65, '日', 'line\nnext', 'has space', None, True, 12, {}, []):
            self.assertEqual(self.call(counter, 'add:', [1], identity)[0], 400)
        self.assertEqual(self.records(counter), [])
        self.assertEqual(self.call(counter, 'add:', [1], 'Z' * 64), (200, {'result': 1}))
        self.assertEqual(self.call(counter, 'value', [], 'A'), (200, {'result': 1}))
        before = self.records(counter)
        for path in ('/health', '/capabilities', '/status'):
            self.assertEqual(request(counter, path, 'GET')[0], 200)
        self.assertEqual(self.records(counter), before)

    def test_transport_failure_has_correlated_zero_status_and_service_error(self):
        missing = free_port()
        facade = self.start('facade', missing)
        self.assertEqual(self.call(facade, 'value', [], 'offline')[0], 502)
        records = self.records(facade)
        self.assertEqual([r['event'] for r in records], ['message.received', 'message.started',
            'remote.started', 'remote.finished', 'message.finished', 'message.reply'])
        self.assertEqual([r['status'] for r in records], [0, 0, 0, 0, 502, 502])
        self.assertEqual({r['requestId'] for r in records}, {'offline'})


if __name__ == '__main__':
    unittest.main(verbosity=2)
