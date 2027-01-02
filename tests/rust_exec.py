"""Compare execution with Pharo, including unchanged counter/inventory methods.

Every snippet is project-authored trusted test material. No external source is
evaluated. Unhandled-error comparisons check failure, not class/message parity.
Handled explicit errors also compare returned types, messages and cleanup traces.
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
    objects = [ROOT / 'tests/fixtures/execution.st', ROOT / 'tests/fixtures/exceptions.st']
    valid = [
        (ROOT / 'examples/counter-local.st').read_text(),
        '', '1 + 2 * 3', '1 + (2 * 3)', '1-2 abs',
        '-7 // 3', '7 // -3', '-7 \\\\ 3', '7 \\\\ -3',
        '-9223372036854775808 \\\\ -1', '9223372036854775807 \\\\ -1',
        '1 \\\\ -9223372036854775808', '-9223372036854775808 \\\\ 3',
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
        (ROOT / 'examples/inventory-local.st').read_text(),
        "| pair old result | pair := 'key' -> 4. old := pair value. result := pair value: 7. {pair key. old. result == pair. pair value}",
        "{('x' -> 1) = ('x' -> 1). ('x' -> 1) ~= ('x' -> 2). ('x' -> 1) = 1}",
        "| d | d := Dictionary new. {d size. d isEmpty. d includesKey: 'x'. d at: 'x' ifAbsent: [ 3 ]}",
        "| d called | d := Dictionary new. d at: 'x' put: nil. called := 0. {d includesKey: 'x'. d at: 'x' ifAbsent: [ called := 1 ]. called}",
        "| d | d := Dictionary newFrom: {'x' -> 1. 'y' -> 2. 'x' -> 3}. {d size. d at: 'x'. d at: 'y'. d isNotEmpty}",
        "| d | d := Dictionary new. d at: 'x' put: 1. d at: ('x' copy) put: 2. {d size. d at: #x}",
        "| d a b | d := Dictionary new. a := STExecutionDerived new. b := STExecutionDerived new. d at: a put: 4. {d at: b. d includesKey: b}",
        "| d copy | d := Dictionary newFrom: {'x' -> 1}. copy := d copy. copy at: 'x' put: 2; at: 'y' put: 3. {d size. d at: 'x'. copy size. copy at: 'x'}",
        "| d copy | d := Dictionary newFrom: {'x' -> {1}}. copy := d copy. (copy at: 'x') at: 1 put: 2. d at: 'x'",
        "| a b | a := Dictionary newFrom: {'x' -> 1. 'y' -> nil}. b := Dictionary newFrom: {'y' -> nil. 'x' -> 1}. {a = b. a ~= b. a = (Dictionary newFrom: {'x' -> 1. 'z' -> nil}). a = #(1 2)}",
        "| d sum | d := Dictionary newFrom: {2 -> 3. 4 -> 5}. sum := 0. d keysAndValuesDo: [ :key :value | sum := sum + (key * value) ]. {sum. d keys sorted. d values sorted}",
        "| d sum | d := Dictionary newFrom: {'x' -> 3. 'y' -> 5}. sum := 0. d do: [ :value | sum := sum + value ]. sum",
        "| d keys | d := Dictionary newFrom: {'x' -> 1}. keys := d keys. keys at: 1 put: 'y'. {d includesKey: 'x'. d includesKey: 'y'}",
        '#() sorted', '#(1) sorted', '#(3 -1 3 0 2) sorted',
        '| a | a := {3. 2. 1}. {a sorted. a}', '#(1 3 2) sorted: [ :a :b | a >= b ]',
        "#('pen' 'notebook') sorted", "#('b' 'A' 'a' 'Z') sorted", "#('語' '本' '日') sorted",
        "{'a' < 'b'. 'b' > 'a'. 'a' <= 'a'. 'ab' >= 'a'. #a <= 'b'}",
        "{#(1 2) includes: 2. #() includes: nil. #(1 2) asArray = #(1 2)}",
        "| inventory receipt lookup | inventory := STInventory new. receipt := inventory reserve: 'pen' quantity: 3 withId: 'x'. receipt at: 'status' put: 'changed'. lookup := inventory reservation: 'x'. lookup at: 'quantity' put: 999. {(inventory reservation: 'x') at: 'status'. (inventory reservation: 'x') at: 'quantity'. (inventory catalog at: 2) at: 'available'}",
        "| inventory catalog | inventory := STInventory new. catalog := inventory catalog. (catalog at: 1) at: 'available' put: 0. (inventory catalog at: 1) at: 'available'",
        "| inventory | inventory := STInventory new. inventory reserve: 'notebook' quantity: 11 withId: 'no-stock'. inventory reserve: 'notebook' quantity: 1 withId: 'ok'. {(inventory reserve: 'notebook' quantity: 11 withId: 'no-stock') at: 'status'. (inventory catalog at: 1) at: 'available'}",
        (ROOT / 'examples/errors-local.st').read_text(),
        '[ 7 ] on: Error do: [ 9 ]', '[ Error signal: \'message\' ] on: Error do: [ 9 ]',
        "[ Error signal: '日本語' ] on: Error do: [ :error | {error class name. error messageText. error isKindOf: Exception} ]",
        "[ Error new signal: 'instance' ] on: Exception do: [ :error | error messageText ]",
        "[ Error signal ] on: Error do: [ :error | error messageText ]",
        "[ STRemoteError signal: 'remote' ] on: Error do: [ :error | {error class name. error messageText} ]",
        "[ [ STStorageError signal: 'disk' ] on: STRemoteError do: [ 1 ] ] on: STStorageError do: [ :error | error messageText ]",
        "[ [ Error signal: 'inner' ] on: Error do: [ :error | Error signal: 'outer' ] ] on: Error do: [ :error | error messageText ]",
        "| trace | trace := ''. [ [ [ Error signal: 'x' ] on: STStorageError do: [ 1 ] ] on: Error do: [ :error | STStorageError signal: 'nested' ] ] on: STStorageError do: [ :error | trace := 'outer' ]. trace",
        "| trace value | trace := ''. value := [ [ Error signal: 'x' ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'H'. 4 ]. {value. trace}",
        "| trace value | trace := ''. value := [ [ Error signal: 'x' ] on: Error do: [ :error | trace := trace , 'H'. 4 ] ] ensure: [ trace := trace , 'C' ]. {value. trace}",
        "| trace value | trace := ''. value := [ [ [ Error signal: 'x' ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'I'. error pass ] ] on: Error do: [ :error | trace := trace , 'O'. 5 ]. {value. trace}",
        "| trace value | trace := ''. value := [ [ [ Error signal: 'x' ] on: Error do: [ :error | trace := trace , 'I'. error pass ] ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'O'. 5 ]. {value. trace}",
        "| trace value | trace := ''. value := [ [ [ Error signal: 'x' ] ensure: [ trace := trace , 'C'. STStorageError signal: 'cleanup' ] ] on: Error do: [ :error | trace := trace , 'H'. 4 ] ] on: Error do: [ :error | trace := trace , 'O'. error messageText ]. {value. trace}",
        "| exception first second | exception := Error new messageText: 'reused'. first := [ exception signal ] on: Error do: [ :error | error == exception ]. second := [ exception signal ] on: Error do: [ :error | error == exception ]. {first. second}",
        "| exception | exception := [ Error signal: 'held' ] on: Error do: [ :error | error ]. {exception class name. exception messageText}",
        "[ [ Error signal: 'x' ] on: Error do: [ :error | [ Error signal: 'nested' ] on: Error do: [ :nested | nested messageText ] ] ] on: Error do: [ 'wrong' ]",
        "[ 1 // 0 ] on: Error do: [ :error | error isKindOf: Error ]",
        "[ #(1) at: 2 ] on: Error do: [ :error | error isKindOf: Error ]",
        "[ Object new unknown ] on: Error do: [ :error | error isKindOf: Error ]",
        "[ [ :a | a ] value ] on: Error do: [ :error | error isKindOf: Error ]",
        "| service | service := STErrorServiceProbe new receiver: STFailureProbe new. service invoke: #happy arguments: #()",
        "| service | service := STErrorServiceProbe new receiver: STFailureProbe new. service invoke: #remote arguments: #()",
        "| service | service := STErrorServiceProbe new receiver: STFailureProbe new. service invoke: #storage arguments: #()",
        "| service | service := STErrorServiceProbe new receiver: STFailureProbe new. service invoke: #local arguments: #()",
        "| service | service := STErrorServiceProbe new receiver: STCounter new. service invoke: #add: arguments: #(-1)",
        "| service | service := STErrorServiceProbe new receiver: STInventory new. service invoke: #reserve:quantity:withId: arguments: #('pen' 0 'bad')",
        "| object | object := STExecutionBase new. {object handlerReturn. object cleanupCount. object protectedReturn}",
        "| trace result | trace := ''. result := [ [ 1 // 0 ] ensure: [ trace := trace , 'C' ] ] on: Error do: [ :error | trace := trace , 'H'. 4 ]. {result. trace}",
        "[ :x | x ] on: Error do: [ :error | #caught ]",
        "[ [ Error signal: 'x' ] on: Error do: [ :a :b | 1 ] ] on: Error do: [ :error | #caught ]",
        "STONJSON fromString: '1.5'",
        "{(STONJSON fromString: '1.0') isInteger. (STONJSON fromString: '1.0') isFloat. (STONJSON fromString: '1.0') = 1}",
        "(STONJSON fromString: '9007199254740992.0') = 9007199254740993",
        "[ STONJSON fromString: '{' ] on: Error do: [ :error | error isKindOf: Error ]",
        "{(STONJSON fromString: '1e2') isInteger. (STONJSON fromString: '100e-2') isInteger. (STONJSON fromString: '1.0e2') isInteger}",
        "(STInventory new reserve: 'pen' quantity: (STONJSON fromString: '10e-1') withId: 'scaled') at: 'quantity'",
    ]
    invalid = [
        'STCounter new add: -1', 'STCounter new add: 1000001', 'STCounter new add: true',
        'STExecutionBase new escape value', 'STExecutionBase new cleanupFailure',
        'Object new unknown', '[ :x | x ] value', '1 // 0', '#(1) at: 0', '#(1) at: 2',
        '#(1) at: 1 put: 2', '#[1] at: 1 put: 2',
        '[ :x | x := 2 ] value: 1', 'self := 3',
        'nil ifNil: [ :x | x ]',
        "Dictionary new at: 'missing'",
        "STInventory new reserve: 'unknown' quantity: 1 withId: 'x'",
        "STInventory new reserve: 'pen' quantity: 0 withId: 'x'",
        "STInventory new reserve: 'pen' quantity: true withId: 'x'",
        "STInventory new reserve: 'pen' quantity: 1000001 withId: 'x'",
        "STInventory new reserve: 3 quantity: 1 withId: 'x'",
        "STInventory new reserve: 'pen' quantity: 1 withId: ''",
        "STInventory new reservation: 3",
        "| inventory | inventory := STInventory new. inventory reserve: 'pen' quantity: 1 withId: 'x'. inventory reserve: 'pen' quantity: 2 withId: 'x'",
        "| inventory | inventory := STInventory new. inventory reserve: 'pen' quantity: 1 withId: 'x'. inventory reserve: 'notebook' quantity: 1 withId: 'x'",
        "Error signal: 'unhandled'", "[ Error signal: 'unmatched' ] on: STStorageError do: [ 1 ]",
        "[ Error signal: 'passed' ] on: Error do: [ :error | error pass ]",
        "[ Error signal: 'handler failure' ] on: Error do: [ :error | self error: 'uncaught nested' ]",
    ]
    jobs = [{'source': source} for source in valid] + [{'source': source, 'error': True} for source in invalid]
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source', str(services), *map(str, objects),
                                 str(ROOT / 'tests/fixtures/exec-oracle.st')],
                                env=dict(os.environ, ST_EXEC_JOBS=str(request)), capture_output=True, text=True, timeout=30)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        expected = json.loads(oracle.stdout)
        for i, (job, pharo) in enumerate(zip(jobs, expected, strict=True)):
            source = path / 'input.st'
            source.write_text(job['source'])
            rust = subprocess.run([str(binary), 'run', str(services), *map(str, objects), str(source)],
                                  capture_output=True, text=True, timeout=10)
            if job.get('error'):
                assert 'error' in pharo, (job['source'], pharo)
                assert rust.returncode != 0 and not rust.stdout, (job['source'], rust.stdout)
            else:
                assert 'value' in pharo, (job['source'], pharo)
                assert rust.returncode == 0, (job['source'], rust.stderr)
                assert json.loads(rust.stdout) == pharo['value'], (job['source'], rust.stdout, pharo['value'])
            print(f"execution {i}: {'failure' if job.get('error') else 'result'} agrees")
        for name in ('counter-local.st', 'inventory-local.st', 'errors-local.st'):
            example = ROOT / 'examples' / name
            standalone = subprocess.run([str(binary), 'run', str(services), str(example)],
                                        env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
            assert standalone.returncode == 0, standalone.stderr
            assert json.loads(standalone.stdout) == expected[valid.index(example.read_text())]['value']
        source.write_text('1 + 2 * 3')
        evaluated = subprocess.run([str(binary), 'eval', str(source)],
                                   env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
        assert evaluated.returncode == 0 and json.loads(evaluated.stdout) == expected[2]['value']
    print(f'Execution compatibility: {len(valid)} results and {len(invalid)} failures agree with Pharo; '
          'original STCounter and STInventory methods loaded unchanged.')


if __name__ == '__main__':
    main()
