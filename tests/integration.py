"""Exercise real HTTP and separate Smalltalk runtimes using Python's standard library."""
import concurrent.futures
import json
from pathlib import Path
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def request(port, path='/messages', method='POST', data=None, raw=None):
    body = raw if raw is not None else (json.dumps(data).encode() if data is not None else None)
    req = urllib.request.Request(f'http://127.0.0.1:{port}{path}', data=body,
                                 method=method, headers={'Content-Type': 'application/json'})
    try:
        response = urllib.request.urlopen(req, timeout=8)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        return response.status, json.loads(response.read())


def send(port, selector, *arguments):
    return request(port, data={'selector': selector, 'arguments': list(arguments)})


def free_port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


class ServiceTalkIntegration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.processes = []
        cls.logs = []
        cls.addClassCleanup(cls.stop_all)
        cls.counter = free_port()
        cls.start('counter', cls.counter)
        cls.facade = free_port()
        cls.start('facade', cls.facade, cls.counter)

    @classmethod
    def start(cls, role, port, peer=None):
        log_path = ROOT / '.run' / f'test-{role}-{port}.log'
        log_path.parent.mkdir(exist_ok=True)
        log = log_path.open('w+')
        cls.logs.append(log)
        args = [str(ROOT / 'scripts/serve'), role, str(port)]
        if peer is not None:
            args.append(f'http://127.0.0.1:{peer}')
        process = subprocess.Popen(args, stdout=log, stderr=log)
        cls.processes.append(process)
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            if process.poll() is not None:
                break
            try:
                status, _ = request(port, '/health', 'GET')
                if status == 200:
                    return process
            except (OSError, ValueError):
                pass
            time.sleep(0.05)
        log.seek(0)
        raise AssertionError(f'{role} failed to start: {log.read()}')

    @classmethod
    def stop_all(cls):
        for process in cls.processes:
            process.terminate()
        for process in cls.processes:
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        for log in cls.logs:
            log.close()

    def value(self):
        status, body = send(self.counter, 'value')
        self.assertEqual(status, 200)
        return body['result']

    def test_state_survives_requests(self):
        before = self.value()
        self.assertEqual(send(self.counter, 'add:', 5), (200, {'result': before + 5}))
        self.assertEqual(self.value(), before + 5)

    def test_two_http_hops(self):
        before = self.value()
        self.assertEqual(send(self.facade, 'addTwice:', 7), (200, {'result': before + 14}))
        self.assertEqual(send(self.facade, 'value'), (200, {'result': before + 14}))
        self.assertEqual(self.value(), before + 14)

    def test_smalltalk_client_and_proxy(self):
        completed = subprocess.run([str(ROOT / 'scripts/client'), f'http://127.0.0.1:{self.facade}'],
                                   capture_output=True, text=True, timeout=15)
        self.assertEqual(completed.returncode, 0, completed.stderr)
        result = json.loads(completed.stdout)
        self.assertEqual(result['after'], result['before'] + 6)
        self.assertEqual(self.value(), result['after'])

    def test_concurrent_messages_are_serialized(self):
        before = self.value()
        with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
            replies = list(pool.map(lambda _: send(self.counter, 'add:', 1), range(40)))
        self.assertTrue(all(status == 200 for status, _ in replies))
        self.assertEqual(sorted(body['result'] for _, body in replies), list(range(before + 1, before + 41)))
        self.assertEqual(self.value(), before + 40)

    def test_unexported_messages_are_rejected(self):
        for selector in ['class', 'halt', 'perform:', 'initialize', 'yourself']:
            with self.subTest(selector=selector):
                self.assertEqual(send(self.counter, selector)[0], 404)
        self.assertEqual(send(self.counter, 'value')[0], 200)

    def test_capabilities_describe_callable_exports_without_changing_state(self):
        before = self.value()
        for port, mutator in [(self.counter, 'add:'), (self.facade, 'addTwice:')]:
            with self.subTest(port=port):
                status, body = request(port, '/capabilities', 'GET')
                self.assertEqual(status, 200)
                self.assertEqual(body, {'messages': [
                    {'selector': 'value', 'arity': 0},
                    {'selector': mutator, 'arity': 1},
                ]})
                for message in body['messages']:
                    arguments = [0] * message['arity']
                    self.assertEqual(send(port, message['selector'], *arguments),
                                     (200, {'result': before}))
        self.assertEqual(self.value(), before)

    def test_capabilities_reject_write_methods(self):
        for method in ['POST', 'PUT', 'DELETE']:
            with self.subTest(method=method):
                self.assertEqual(request(self.counter, '/capabilities', method),
                                 (405, {'error': 'Use GET'}))

    def test_validation_and_recovery(self):
        before = self.value()
        cases = [b'{', b'[]', b'null', b'{}', b'{"selector":7,"arguments":[]}',
                 b'{"selector":"value","arguments":"bad"}']
        for raw in cases:
            with self.subTest(raw=raw):
                self.assertEqual(request(self.counter, raw=raw)[0], 400)
        self.assertEqual(send(self.counter, 'add:')[0], 400)
        self.assertEqual(send(self.counter, 'value', 1)[0], 400)
        for amount in ['3', None, True, -1, 1000001, 1.5]:
            with self.subTest(amount=amount):
                self.assertEqual(send(self.counter, 'add:', amount)[0], 422)
        self.assertEqual(self.value(), before)
        self.assertEqual(send(self.counter, 'add:', 0)[0], 200)

    def test_http_routing_and_size(self):
        self.assertEqual(request(self.counter, '/health', 'GET'), (200, {'status': 'ok'}))
        self.assertEqual(request(self.counter, '/missing', 'GET')[0], 404)
        self.assertEqual(request(self.counter, '/messages', 'GET')[0], 405)
        self.assertEqual(request(self.counter, '/health', 'POST')[0], 405)
        self.assertEqual(request(self.counter, raw=b'x' * 4097)[0], 413)
        self.assertEqual(request(self.counter)[0], 400)

    def test_dependency_failure_and_recovery(self):
        peer = free_port()
        facade = free_port()
        self.start('facade', facade, peer)
        self.assertEqual(request(facade, '/capabilities', 'GET'), (200, {'messages': [
            {'selector': 'value', 'arity': 0}, {'selector': 'addTwice:', 'arity': 1},
        ]}))
        started = time.monotonic()
        status, body = send(facade, 'value')
        self.assertEqual(status, 502)
        self.assertIn('error', body)
        self.assertLess(time.monotonic() - started, 5)
        self.start('counter', peer)
        self.assertEqual(send(facade, 'addTwice:', 2), (200, {'result': 4}))

    def test_remote_method_error_does_not_mutate_state(self):
        before = self.value()
        self.assertEqual(send(self.facade, 'addTwice:', -1)[0], 502)
        self.assertEqual(self.value(), before)
        self.assertEqual(send(self.facade, 'value')[0], 200)


if __name__ == '__main__':
    unittest.main(verbosity=2)
