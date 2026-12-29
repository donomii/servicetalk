"""Compare wire JSON meaning with Pharo; byte spelling/key order may differ.

JSON syntax and implementation limits are tested independently in Rust. This
suite checks the common service subset rather than adopting parser extensions.
Only project-authored source is evaluated, using public/checked-in project data.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def same_value(left, right):
    if type(left) is not type(right):
        return False
    if isinstance(left, dict):
        return left.keys() == right.keys() and all(same_value(value, right[key]) for key, value in left.items())
    if isinstance(left, list):
        return len(left) == len(right) and all(same_value(a, b) for a, b in zip(left, right))
    return left == right


def main():
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                    str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    services = ROOT / 'src/ServiceTalk.st'
    documents = [
        'null', 'true', 'false', '0', '-7', '9223372036854775807', '-9223372036854775808',
        '9007199254740993', '1.5', '1.0', '-0.0', '1e2', '1E-2', '1e+2', '5e-324',
        '""', '"日本語😀"', r'"\u65e5\u672c\ud83d\ude00"',
        r'"quote\" slash\\ solidus\/ back\b form\f tab\t line\n\r null\u0000"',
        '[]', '{}', '[null,true,false,1,"x",[],{}]',
        '{"x":null,"x":2}', '{"":1,"日本語":2}',
        '{"selector":"add:","arguments":[3]}',
        '{"result":[{"sku":"notebook","name":"Notebook","available":10}]}',
        '{"error":"Service busy; retry later"}',
        '{"version":1,"reservation":{"id":"r","sku":"pen","quantity":3,"status":"reserved"}}',
        '{"version":1,"order":{"id":"o","sku":"pen","quantity":3,"status":"pending"}}',
        '{"version":1,"order":{"id":"o","sku":"pen","quantity":30,"status":"rejected","reason":"outOfStock"}}',
        (ROOT / 'cluster.json').read_text(),
        (ROOT / 'examples/shop-persistent.json').read_text(),
    ]
    programs = [
        'Dictionary new', "Dictionary newFrom: {'x' -> 1. 'empty' -> nil}",
        "Dictionary newFrom: {#result -> #(1 true false nil)}",
        "'日本語😀'", "'quote\" backslash\\ and ''single'''", '#symbol',
        "{'same'. 'same'}",
        'STInventory new catalog',
        "| inventory | inventory := STInventory new. inventory reserve: 'notebook' quantity: 2 withId: 'r'. inventory catalog",
        "STONJSON fromString: (STONJSON toString: (Dictionary newFrom: {'nested' -> {#(1 2). Dictionary new}}))",
        "| value | value := STONJSON fromString: '{\"a\":[1,2]}'. (value at: 'a') at: 1 put: 9. value",
        "[ STInventory new reserve: 'pen' quantity: (STONJSON fromString: '1.5') withId: 'f' ] on: Error do: [ :error | Dictionary newFrom: {'error' -> error messageText} ]",
        (ROOT / 'examples/json-local.st').read_text(),
    ]
    invalid = ['{', '[', '"unfinished', '{"x" 1}', '[1 2]', 'tru', '{"x":}']
    invalid_programs = ['#[0 255]', 'Object new', '| a | a := #(1). {a. a}',
                        "| d | d := Dictionary newFrom: {'x' -> 1}. {d. d}"]
    jobs = ([dict(mode='parse', input=doc) for doc in documents]
            + [dict(mode='source', input=source) for source in programs]
            + [dict(mode='parse', input=doc, error=True) for doc in invalid]
            + [dict(mode='source', input=source, error=True) for source in invalid_programs])
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source', str(services),
                                 str(ROOT / 'tests/fixtures/json-oracle.st')],
                                env=dict(os.environ, ST_JSON_JOBS=str(request)), capture_output=True, text=True, timeout=30)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        expected = json.loads(oracle.stdout)
        for i, (job, pharo) in enumerate(zip(jobs, expected, strict=True)):
            source = job['input'] if job['mode'] == 'source' else (
                "STONJSON fromString: '" + job['input'].replace("'", "''") + "'")
            file = path / 'input.st'
            file.write_text(source.replace('!', '!!'))
            rust = subprocess.run([str(binary), 'run-json', str(services), str(file)],
                                  capture_output=True, text=True, timeout=10)
            if job.get('error'):
                assert 'error' in pharo, (job, pharo)
                assert rust.returncode != 0 and not rust.stdout, (job, rust.stdout)
            else:
                assert 'value' in pharo, (job, pharo)
                assert rust.returncode == 0, (job, rust.stderr)
                actual = json.loads(rust.stdout)
                assert same_value(actual, pharo['value']), (job, actual, pharo['value'])
                if job['mode'] == 'parse':
                    # Python keeps 1e2 as float; Pharo chooses an integer. Check
                    # numeric meaning here; runtime kind is compared above.
                    assert actual == json.loads(job['input']), (job, actual)
            print(f'JSON {i}: {"failure" if job.get("error") else "value"} agrees')
        standalone = subprocess.run([str(binary), 'run-json', str(services),
                                     str(ROOT / 'examples/json-local.st')],
                                    env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
        assert standalone.returncode == 0, standalone.stderr
        value = json.loads(standalone.stdout)
        assert value['result'] == dict(id='json-1', sku='notebook', quantity=2, status='reserved')
        assert [p['available'] for p in value['catalog']] == [8, 25]
        assert value['journal'] == dict(version=1, reservation=value['result'])
    print(f'JSON compatibility: {len(documents)} parsed documents, {len(programs)} encoded programs and '
          f'{len(invalid) + len(invalid_programs)} failures agree with Pharo; standalone JSON inventory example passed.')


if __name__ == '__main__':
    main()
