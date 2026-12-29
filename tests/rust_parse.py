"""Compare original Rust syntax trees with the independent Pharo parser API.

No source is installed or evaluated by the oracle. This is syntax coverage,
not evidence of runtime compatibility.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def difference(actual, expected, path='root'):
    if type(actual) is not type(expected):
        return path, actual, expected
    if isinstance(actual, list):
        if len(actual) != len(expected):
            return path + '.length', len(actual), len(expected)
        for i, (left, right) in enumerate(zip(actual, expected)):
            if left != right:
                return difference(left, right, f'{path}[{i}]')
    return path, actual, expected


def main():
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                    str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    files = sorted(p for directory in ('src', 'smalltalk-rs/src', 'scripts', 'examples', 'tests/fixtures')
                   for p in (ROOT / directory).rglob('*.st'))
    jobs = [{'label': str(p.relative_to(ROOT)), 'source': p.read_bytes().decode('utf-8'), 'corpus': True,
             'mode': 'parse-file'} for p in files]
    expressions = [
        '1 + 2 * 3', '1 + (2 * 3)', 'receiver foo bar: 1 + 2 baz: other value',
        '| a b | a := b := 3. ^ a + b',
        'OrderedCollection new add: 1; add: 2; yourself',
        'receiver foo bar; baz: 1; + 2',
        '[ :arg | | temp | temp := arg + 1. ^ temp ] value: 4',
        '[ [ ^ true ] value. nil ]',
        "#(nil true false foo at: + (a 1) #'two words' 'it''s' $λ)",
        '#[0 1 255]', "{'a' -> 1. 'b' -> (2 + 3)}",
        "'line\n日本語\t'", '9999999999999999999999999999999999999999',
        'self', 'super initialize', 'thisContext', '', '[]', '[ :x | ]', '{}',
        '1-2', '1 -2 abs', '#(at:put: at: put:)', '^ 1. 2',
        '| x x | x', '[ :x :x | x ]', 'self := 1', '1..2', '{^ 1}',
        '[||]', '[:x|| t | t]',
        "'quote\" slash\\ tab\t'", "#'it''s'", '$\'', '#()', '#[]',
        '-000. 000123', '((receiver foo) bar) baz; quux',
    ]
    jobs += [{'label': f'expression {i}', 'source': source, 'mode': 'parse'}
             for i, source in enumerate(expressions)]
    methods = ['value ^ 1', '+ other ^ self add: other',
               'at: key put: value | old | old := self at: key. ^ value',
               'empty', 'block ^ [ :x | x ]']
    jobs += [{'label': f'method {i}', 'source': source, 'mode': 'parse-method'}
             for i, source in enumerate(methods)]
    jobs += [{'label': 'escaped file-in bangs', 'mode': 'parse-file', 'source':
              "Object subclass: #Example!\n!Example class methodsFor: 'testing'!\n"
              "greet ^ 'hi!!'\n! !\n'bye!!'!"}]
    invalid = ['1 +', 'foo at:', '[ :x x ]', '(1 + 2', '#[256]', '#[-1]',
               '#[foo]', '| true | true', 'nil := 1', '1; foo',
               '^', '{| x | x}', '{||}', 'foo bar := 2', 'a b; c d', '(a foo); bar']
    jobs += [{'label': f'invalid {i}', 'mode': 'parse', 'source': source, 'invalid': True}
             for i, source in enumerate(invalid)]
    jobs += [{'label': f'invalid method {i}', 'mode': 'parse-method', 'source': source, 'invalid': True}
             for i, source in enumerate(['at:', '+', '42'])]
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        result = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'tests/fixtures/parse-oracle.st')],
                                env=dict(os.environ, ST_PARSE_JOBS=str(request)),
                                capture_output=True, text=True, timeout=30)
        assert result.returncode == 0, result.stdout + result.stderr
        expected = json.loads(result.stdout)
        declarations = 0
        for job, oracle in zip(jobs, expected, strict=True):
            source = path / 'input.st'
            source.write_text(job['source'])
            rust = subprocess.run([str(binary), job['mode'], str(source)],
                                  capture_output=True, text=True, timeout=15)
            if job.get('invalid'):
                assert 'error' in oracle, (job['label'], job['source'], oracle)
                assert rust.returncode != 0 and not rust.stdout, (job, rust.stdout)
            else:
                assert 'tree' in oracle, (job['label'], oracle)
                assert rust.returncode == 0, (job['label'], rust.stderr)
                actual = json.loads(rust.stdout)
                assert actual == oracle['tree'], (job['label'], difference(actual, oracle['tree']))
                if job.get('corpus'):
                    declarations += len(actual)
            print(f"{job['label']}: {'rejection' if job.get('invalid') else 'syntax tree'} agrees")
        # Error location is a byte offset, and the CLI must not print a partial AST.
        source.write_text("'日本語'. foo at:")
        rust = subprocess.run([str(binary), 'parse', str(source)], capture_output=True, text=True)
        assert rust.returncode != 0 and not rust.stdout
        assert f"byte {len(source.read_bytes())}" in rust.stderr
    print(f'Parser compatibility: {len(files)} files, {declarations} file-in declarations, '
          f'{len(jobs) - len(files)} focused cases agree with Pharo.')


if __name__ == '__main__':
    main()
