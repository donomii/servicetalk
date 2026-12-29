"""Compare execution with Pharo, including unchanged ServiceTalk counter methods.

Every snippet is project-authored trusted test material. No external source is
evaluated. Error comparisons check failure, not exception classes/messages: the
Smalltalk exception hierarchy has not yet been implemented in Rust.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                    str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    services = ROOT / 'src/ServiceTalk.st'
    objects = ROOT / 'tests/fixtures/execution.st'
    valid = [
        (ROOT / 'examples/counter-local.st').read_text(),
        '', '1 + 2 * 3', '1 + (2 * 3)', '1-2 abs',
        '-7 // 3', '7 // -3', '-7 \\\\ 3', '7 \\\\ -3',
        '3 negated abs', '4 between: 1 and: 5',
        'nil', 'true not', 'false ifTrue: [ self error: \'must not run\' ]',
        'true ifTrue: [ 1 ] ifFalse: [ 2 ]', 'false ifFalse: [ 3 ] ifTrue: [ 4 ]',
        'true and: [ 5 ]', 'false or: [ 6 ]',
        '| n | n := 0. false and: [ n := 1 ]. true or: [ n := 2 ]. n',
        'nil ifNil: [ 7 ]', '3 ifNil: [ 4 ]', 'nil ifNotNil: [ 4 ]',
        '3 ifNotNil: [ :value | value + 2 ]', '3 ifNotNil: [ 9 ]',
        'nil ifNil: [ 4 ] ifNotNil: [ 5 ]', '3 ifNotNil: [ :n | n + 1 ] ifNil: [ 5 ]',
        '| n | n := 0. [ n < 4 ] whileTrue: [ n := n + 1 ]. n',
        '| n | n := 4. [ n = 0 ] whileFalse: [ n := n - 1 ]. n',
        '| n | n := 0. 4 timesRepeat: [ n := n + 2 ]. 1 to: 3 do: [ :i | n := n + i ]. n',
        '| n | n := 0. -1 timesRepeat: [ n := 4 ]. 3 to: 1 do: [ :i | n := i ]. n',
        '[ ] value', '[ :a :b | a + b ] value: 3 value: 4',
        '[ :a :b | a + b ] valueWithArguments: #(3 4)',
        '| make a b | make := [ :start | [ :delta | start + delta ] ]. a := make value: 10. b := make value: 20. (a value: 2) + (b value: 3)',
        '| n | n := 0. [ n := 2. n ] ensure: [ n := n + 1 ]. n',
        "'日本語' size", "'日本語' at: 2", "'a' , 'b'", "#'it''s' asString", "'abc' asSymbol",
        "'foo' = #foo", "'abc' copy = 'abc'", "'a' == 'a'", '#foo == #foo', '#at:put: numArgs', '#+ numArgs',
        '#(1 2) = {1. 2}', '#(1 2) == {1. 2}', '#[0 255]',
        '| a b | a := #(1 2). b := a copy. b at: 1 put: 9. {a. b}',
        '| a | a := Array new: 2. a at: 2 put: 4. a',
        '| a | a := ByteArray new: 2. a at: 1 put: 255. a',
        'Array with: 1 with: 2', '#(1 2 3) collect: [ :n | n * 2 ]',
        '| sum | sum := 0. #(1 2 3) withIndexDo: [ :v :i | sum := sum + (v * i) ]. sum',
        '| a sum | a := {1. 2}. sum := 0. a do: [ :n | a at: 2 put: 3. sum := sum + n ]. sum',
        'STCounter new value',
        '| a b | a := STCounter new. b := STCounter new. {a add: 3. a add: 4. a value. b value}',
        'STCounter new perform: #add: withArguments: #(4)',
        'STExecutionLeaf number',
        '| object | object := STExecutionLeaf new. object add: 3. {object value. object extra}',
        '| object | object := STExecutionBase new. (object setWithoutReturn: 4) == object',
        '| a b | a := STExecutionBase new makeCounter. b := STExecutionBase new makeCounter. a value: 2. b value: 10. a value: 3',
        '| object block | object := STExecutionBase new. block := object makeSlotCounter. block value: 3. block value: 4. object value',
        'STExecutionBase new earlyReturn',
        '| object | object := STExecutionBase new. {object cleanupReturn. object cleanupCount}',
        '| object | object := STExecutionBase new. object literal == object literal',
        'STExecutionLeaf new makeSuperReader value',
        '{STExecutionDerived new} = {STExecutionDerived new}',
        'STExecutionProxy new unknown: 7',
        '{3 isInteger. true isInteger. \'x\' isString. #x isString. #(1) isArray}',
        '{STExecutionLeaf new isKindOf: STExecutionBase. STCounter new isKindOf: Object}',
    ]
    invalid = [
        'STCounter new add: -1', 'STCounter new add: 1000001', 'STCounter new add: true',
        'STExecutionBase new escape value', 'STExecutionBase new cleanupFailure',
        'Object new unknown', '[ :x | x ] value', '1 // 0', '#(1) at: 0', '#(1) at: 2',
        '#(1) at: 1 put: 2', '#[1] at: 1 put: 2',
        '[ :x | x := 2 ] value: 1', 'self := 3',
        'nil ifNil: [ :x | x ]',
    ]
    jobs = [{'source': source} for source in valid] + [{'source': source, 'error': True} for source in invalid]
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source', str(services), str(objects),
                                 str(ROOT / 'tests/fixtures/exec-oracle.st')],
                                env=dict(os.environ, ST_EXEC_JOBS=str(request)), capture_output=True, text=True, timeout=30)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        expected = json.loads(oracle.stdout)
        for i, (job, pharo) in enumerate(zip(jobs, expected, strict=True)):
            source = path / 'input.st'
            source.write_text(job['source'])
            rust = subprocess.run([str(binary), 'run', str(services), str(objects), str(source)],
                                  capture_output=True, text=True, timeout=10)
            if job.get('error'):
                assert 'error' in pharo, (job['source'], pharo)
                assert rust.returncode != 0 and not rust.stdout, (job['source'], rust.stdout)
            else:
                assert 'value' in pharo, (job['source'], pharo)
                assert rust.returncode == 0, (job['source'], rust.stderr)
                assert json.loads(rust.stdout) == pharo['value'], (job['source'], rust.stdout, pharo['value'])
            print(f"execution {i}: {'failure' if job.get('error') else 'result'} agrees")
        standalone = subprocess.run([str(binary), 'run', str(services),
                                     str(ROOT / 'examples/counter-local.st')],
                                    env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
        assert standalone.returncode == 0, standalone.stderr
        assert json.loads(standalone.stdout) == expected[0]['value']
        source.write_text('1 + 2 * 3')
        evaluated = subprocess.run([str(binary), 'eval', str(source)],
                                   env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
        assert evaluated.returncode == 0 and json.loads(evaluated.stdout) == expected[2]['value']
    print(f'Execution compatibility: {len(valid)} results and {len(invalid)} failures agree with Pharo; '
          'original STCounter methods loaded unchanged.')


if __name__ == '__main__':
    main()
