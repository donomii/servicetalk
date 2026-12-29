"""Compare unchanged service routing with independent Pharo request objects.

Only the mailbox handoff is replaced by a synchronous test subclass. This is
in-process request/response coverage, not a socket server or admission test.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from rust_json import same_value

ROOT = Path(__file__).resolve().parents[1]


def quoted(text):
    return "'" + text.replace("'", "''") + "'"


def call(body=None, target='/messages', method='POST'):
    return (f"service replyTo: {quoted(target)} method: #{method} body: "
            + ('nil' if body is None else quoted(body)))


def message(selector, *arguments):
    return json.dumps(dict(selector=selector, arguments=list(arguments)), ensure_ascii=False)


def main():
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                    str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    services = ROOT / 'src/ServiceTalk.st'
    fixture = ROOT / 'tests/fixtures/dispatch.st'
    jobs = []
    expected = []

    def case(label, source, value):
        jobs.append(dict(mode='source', input=source, label=label))
        expected.append(value)

    def counter(label, value, body=None, target='/messages', method='POST'):
        case(label, '| service | service := STDispatchService new '
             'receiver: STCounter new exports: #(value add:). '
             + call(body, target, method), value)

    counter('health', [200, dict(status='ok')], target='/health', method='GET')
    counter('capabilities', [200, dict(messages=[dict(selector='value', arity=0),
                                               dict(selector='add:', arity=1)])],
            target='/capabilities', method='GET')
    counter('unstarted custom status', [200, dict(service=dict(name='service', role='custom', url=None),
            ready=True, dependency=None, mailbox=dict(outstanding=0, capacity=32, queueWaitMilliseconds=1000))],
            target='/status', method='GET')
    for target in ['/health', '/capabilities', '/status']:
        for method in ['POST', 'PUT', 'DELETE', 'HEAD']:
            counter(f'{method} {target}', [405, dict(error='Use GET')], target=target, method=method)
    for target in ['/missing', '/', '/health/', '//health', '/a//b']:
        counter(f'unknown {target}', [404, dict(error='Unknown endpoint')], target=target, method='GET')
    for target in ['/health?x=1', '/%68ealth']:
        counter(f'path {target}', [200, dict(status='ok')], target=target, method='GET')
    case('configured status metadata', '| service | service := STDispatchService new '
         "receiver: STCounter new exports: #(value add:); identifyAs: 'store' role: 'counter' dependency: nil. "
         + call(target='/status', method='GET'), [200, dict(service=dict(name='store', role='counter', url=None),
              ready=True, dependency=None, mailbox=dict(outstanding=0, capacity=32, queueWaitMilliseconds=1000))])
    counter('method before body', [405, dict(error='Use POST')], body='{', method='GET')
    counter('missing entity', [400, dict(error='JSON body required')])
    for raw in ['', '{', '[1,]', '{"selector":}']:
        counter(f'invalid JSON {raw!r}', [400, dict(error='Invalid JSON message')], body=raw)
    for raw in ['[]', 'null', 'true', '3', '"value"']:
        counter(f'not object {raw}', [400, dict(error='Expected a JSON object')], body=raw)
    for payload in [{}, dict(selector=7, arguments=[]), dict(selector='value'),
                    dict(selector='value', arguments='bad'), dict(selector=None, arguments=[]),
                    dict(selector='value', arguments=None)]:
        counter(f'envelope {payload}', [400, dict(error='Expected selector string and arguments array')],
                body=json.dumps(payload))
    for selector in ['class', 'initialize', 'halt', 'perform:', 'yourself', 'Value', '']:
        counter(f'not exported {selector!r}', [404, dict(error='Message not exported')],
                body=message(selector))
    for selector, args in [('value', [1]), ('add:', []), ('add:', [1, 2])]:
        counter(f'arity {selector} {args}', [400, dict(error='Wrong argument count')],
                body=message(selector, *args))
    for identity in ['', 'x' * 65, '日', 'line\nnext', 'has space', None, True, 12, {}, []]:
        counter(f'invalid requestId {identity!r}', [400, dict(error=
                'requestId must be 1..64 ASCII letters, digits, dots, underscores or hyphens')],
                body=json.dumps(dict(selector='add:', arguments=[1], requestId=identity)))
    for identity in ['A', 'Z' * 64, 'a.b_C-7']:
        counter(f'valid requestId {identity}', [200, dict(result=0)],
                body=json.dumps(dict(selector='value', arguments=[], requestId=identity)))
    counter('initial value', [200, dict(result=0)], body=message('value'))
    counter('add', [200, dict(result=7)], body=message('add:', 7))
    for amount in ['3', None, True, -1, 1000001, 1.5]:
        counter(f'invalid amount {amount!r}',
                [422, dict(error='Amount must be an integer from 0 to 1000000')],
                body=message('add:', amount))
    body = message('value')
    counter('4096 characters allowed', [200, dict(result=0)], body=body + ' ' * (4096 - len(body)))
    counter('4097 characters rejected', [413, dict(error='Message too large')],
            body=body + ' ' * (4097 - len(body)))
    # The unchanged service counts Smalltalk characters, not UTF-8 bytes.
    prefix = '{"selector":"value","arguments":[],"padding":"'
    suffix = '"}'
    body = prefix + '日' * (4096 - len(prefix + suffix)) + suffix
    assert len(body) == 4096 and len(body.encode()) > 8192
    counter('4096 Unicode characters allowed', [200, dict(result=0)], body=body)
    counter('4097 Unicode characters rejected', [413, dict(error='Message too large')], body=body + ' ')
    for selector, status, text in [('remote', 502, 'peer offline'),
                                   ('storage', 503, 'journal unavailable'),
                                   ('local', 422, 'invalid operation')]:
        case(f'typed {selector}', '| service | service := STDispatchService new '
             'receiver: STDispatchFaults new exports: #(remote storage local). ' + call(message(selector)),
             [status, dict(error=text)])
    case('serialization error status', '| service reply | service := STDispatchService new '
         'receiver: STDispatchFaults new exports: #(unencodable). reply := ' + call(message('unencodable'))
         + '. reply at: 1', 422)
    case('failed calls preserve state and allow recovery', '| service invalid unexported good final | '
         'service := STDispatchService new receiver: STCounter new exports: #(value add:). '
         'invalid := ' + call(message('add:', -1)) + '. unexported := ' + call(message('initialize'))
         + '. good := ' + call(message('add:', 3)) + '. final := ' + call(message('value'))
         + '. {invalid. unexported. good. final}',
         [[422, dict(error='Amount must be an integer from 0 to 1000000')],
          [404, dict(error='Message not exported')], [200, dict(result=3)], [200, dict(result=3)]])
    case('binary selector export and arity', '| service | service := STDispatchService new '
         'receiver: 5 exports: #(+). ' + call(message('+', 3)), [200, dict(result=8)])
    case('binary capabilities', '| service | service := STDispatchService new '
         'receiver: 5 exports: #(+). ' + call(target='/capabilities', method='GET'),
         [200, dict(messages=[dict(selector='+', arity=1)])])
    receipt = dict(id='予約😀', sku='pen', quantity=2, status='reserved')
    case('inventory deduplicates across routed requests', '| service first repeat catalog | '
         'service := STDispatchService new receiver: STInventory new exports: #(catalog reserve:quantity:withId:). '
         'first := ' + call(message('reserve:quantity:withId:', 'pen', 2, '予約😀'))
         + '. repeat := ' + call(message('reserve:quantity:withId:', 'pen', 2, '予約😀'))
         + '. catalog := ' + call(message('catalog')) + '. {first. repeat. catalog}',
         [[200, dict(result=receipt.copy())], [200, dict(result=receipt.copy())], [200, dict(result=[
             dict(sku='notebook', name='Notebook', available=10), dict(sku='pen', name='Pen', available=23)])]])
    case('original pending listing sorted and copied', '| orders pending | '
         'orders := STOrders new inventory: STInventory new. '
         "[ orders place: 'missing' quantity: 1 withId: 'z' ] on: Error do: [ :e | nil ]. "
         "[ orders place: 'missing' quantity: 1 withId: 'a' ] on: Error do: [ :e | nil ]. "
         "orders place: 'pen' quantity: 1 withId: 'done'. pending := orders pendingOrders. "
         "(pending at: 1) at: 'status' put: 'changed'. "
         "{(pending collect: [ :each | each at: 'id' ]). (orders order: 'a') at: 'status'}",
         [['a', 'z'], 'pending'])
    for source, value in [
        ('#(1 2 3) select: [ :n | n > 1 ]', [2, 3]),
        ('#() select: [ :n | true ]', []),
        ('#(1 2) select: [ :n | false ]', []),
        ('#(nil false 3) detect: [ :n | n isNil ] ifNone: [ 7 ]', None),
        ('#() detect: [ :n | true ] ifNone: [ 7 ]', 7),
        ('| n | n := 0. #(1 2 3) detect: [ :each | n := n + 1. each = 2 ] ifNone: [ 9 ]. n', 2),
        ('| a | a := {1. 2. 3}. a select: [ :n | n = 1 ifTrue: [ a at: 2 put: 9 ]. n > 1 ]', [9, 3]),
        ('#(1 2) select: [ :n | ^ n + 7 ]', 8),
        ("[ #(1 2) select: [ :n | Error signal: 'predicate failed' ] ] on: Error do: [ :e | e messageText ]",
         'predicate failed'),
    ]:
        case('collection ' + source, source, value)
    for target in ['/a%2Fb', '/%E6%97%A5%F0%9F%98%80', '/a+b', '/%252e']:
        case('URI ' + target, '(ZnRequest get: ' + quoted(target) + ') uri path',
             {'/a%2Fb': 'a/b', '/%E6%97%A5%F0%9F%98%80': '日😀', '/a+b': 'a+b', '/%252e': '%2e'}[target])

    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source', str(services),
                                 str(fixture), str(ROOT / 'tests/fixtures/json-oracle.st')],
                                env=dict(os.environ, ST_JSON_JOBS=str(request)),
                                capture_output=True, text=True, timeout=30)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        pharo = json.loads(oracle.stdout)
        for job, reference, value in zip(jobs, pharo, expected, strict=True):
            assert 'value' in reference, (job['label'], reference)
            assert same_value(reference['value'], value), (job['label'], reference, value)
            source = path / 'input.st'
            source.write_text(job['input'].replace('!', '!!'))
            rust = subprocess.run([str(binary), 'run-json', str(services), str(fixture), str(source)],
                                  env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
            assert rust.returncode == 0, (job['label'], rust.stderr)
            actual = json.loads(rust.stdout)
            assert same_value(actual, value), (job['label'], actual, value)
            print(f"{job['label']}: expected result and Pharo agree")
    print(f'Dispatch compatibility: {len(jobs)} request/core scenarios agree with explicit expectations '
          'and independent Pharo objects; Rust runs without an external interpreter. '
          'Mailbox scheduling and sockets are not exercised.')


if __name__ == '__main__':
    main()
