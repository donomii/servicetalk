"""Independent Pharo comparison for processes and the original service mailbox.

Tests use gates, semaphores and explicit outcomes rather than wall-clock ordering.
The fixture starts the original mailbox setup without a socket listener; it does
not override enqueue:, admission, response serialization, or stop.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from rust_json import same_value

ROOT = Path(__file__).resolve().parents[1]


def main():
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    subprocess.run([cargo, 'build', '--offline', '--locked', '--manifest-path',
                    str(ROOT / 'smalltalk-rs/Cargo.toml')], check=True)
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    services = ROOT / 'src/ServiceTalk.st'
    fixture = ROOT / 'tests/fixtures/mailbox.st'
    cases = [
        ('dynamic bindings nest and isolate variables', '| inside after | '
         'inside := STRequestContext value: 1 during: [ STRequestContext value: 2 during: [ '
         'STOtherRequestContext value: 3 during: [ {STRequestContext value. STOtherRequestContext value} ] ] ]. '
         'after := STRequestContext value. {inside. after. STOtherRequestContext value}', [[2, 3], None, None]),
        ('dynamic error cleanup', '| result | result := STRequestContext value: 1 during: [ '
         "[ STRequestContext value: 2 during: [ Error signal: 'test' ] ] on: Error do: [ :e | STRequestContext value ] ]. "
         '{result. STRequestContext value}', [2, None]),
        ('fork does not inherit dynamic bindings', '| child done parent | done := Semaphore new. '
         'parent := STRequestContext value: 7 during: [ [ child := STRequestContext value. done signal ] fork. '
         'done wait. STRequestContext value ]. {parent. child. STRequestContext value}', [7, None, None]),
        ('termination restores dynamic binding before outer ensure', '| process after | '
         "process := [ [ STRequestContext value: 'child' during: [ Semaphore new wait ] ] "
         'ensure: [ after := STRequestContext value ] ] forkAt: 50. process terminate. '
         '{after. STRequestContext value. process isTerminated}', [None, None, True]),
        ('nonlocal return from dynamic binding', 'STRequestContext value: 7 during: [ ^ 9 ]', 9),
        ('oracle binding cleared after nonlocal return', 'STRequestContext value', None),
        ('priorities', '{Processor activePriority. Processor userBackgroundPriority. Processor userSchedulingPriority}', [40, 30, 40]),
        ('counted signals and timeout', '| sem | sem := Semaphore new. sem signal; signal. '
         '{sem waitTimeoutMilliseconds: 10. sem waitTimeoutMilliseconds: 10. sem waitTimeoutMilliseconds: 5}', [False, False, True]),
        ('critical result and error cleanup', "| mutex result | mutex := Semaphore forMutualExclusion. "
         "[ mutex critical: [ Error signal: 'fail' ] ] on: Error do: [ :e | nil ]. "
         'result := mutex critical: [ 7 ]. {result. mutex waitTimeoutMilliseconds: 10. mutex waitTimeoutMilliseconds: 10}', [7, False, True]),
        ('captured cells and active process', '| done count process parent | done := Semaphore new. count := 0. '
         'parent := Processor activeProcess. process := [ count := count + 3. done signal ] forkAt: 50. '
         "(done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'timeout' ]. "
         '{count. process isTerminated. parent == Processor activeProcess. process == parent}', [3, True, True, False]),
        ('queue values including nil', '| queue done result | queue := SharedQueue new. done := Semaphore new. '
         '[ result := {queue next. queue next. queue next}. done signal ] forkAt: 50. '
         'queue nextPut: nil; nextPut: 2; nextPut: 3. '
         "(done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'timeout' ]. "
         '{result. queue size. queue isEmpty}', [[None, 2, 3], 0, True]),
        ('queue put result', '| queue | queue := SharedQueue new. {queue nextPut: 7. queue next}', [7, 7]),
        ('FIFO waiters', '| sem done trace | sem := Semaphore new. done := Semaphore new. trace := #(). '
         '1 to: 3 do: [ :index | [ sem wait. trace := {trace. index}. done signal ] forkAt: 50 ]. '
         'sem signal; signal; signal. 1 to: 3 do: [ :index | '
         "(done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'timeout' ] ]. trace", [[[[], 1], 2], 3]),
        ('mutex serialization across yields', '| mutex done count | mutex := Semaphore forMutualExclusion. '
         'done := Semaphore new. count := 0. 1 to: 12 do: [ :index | [ '
         '1 to: 10 do: [ :n | mutex critical: [ | old | old := count. Processor yield. count := old + 1 ] ]. '
         'done signal ] fork ]. 1 to: 12 do: [ :index | '
         "(done waitTimeoutMilliseconds: 2000) ifTrue: [ self error: 'timeout' ] ]. count", 120),
        ('terminate semaphore waiter', "| sem process trace | sem := Semaphore new. trace := ''. "
         "process := [ [ sem wait ] ensure: [ trace := trace , 'C' ] ] forkAt: 50. "
         'process terminate. process terminate. {trace. process isTerminated}', ['C', True]),
        ('terminate mutex owner', "| mutex process trace | mutex := Semaphore forMutualExclusion. trace := ''. "
         "process := [ mutex critical: [ [ Semaphore new wait ] ensure: [ trace := 'C' ] ] ] forkAt: 50. "
         'process terminate. {trace. mutex waitTimeoutMilliseconds: 10. mutex waitTimeoutMilliseconds: 10}', ['C', False, True]),
        ('cancel reserved mutex permit', '| mutex process | mutex := Semaphore forMutualExclusion. mutex wait. '
         'process := [ mutex critical: [ 7 ] ] fork. Processor yield. mutex signal. process terminate. '
         '{mutex waitTimeoutMilliseconds: 10. mutex waitTimeoutMilliseconds: 10}', [False, True]),
        ('terminate queue waiter', "| queue process trace | queue := SharedQueue new. trace := ''. "
         "process := [ [ queue next ] ensure: [ trace := 'C' ] ] forkAt: 50. "
         'process terminate. queue nextPut: 9. {trace. process isTerminated. queue size}', ['C', True, 1]),
        ('process-local handlers', '| done parentCaught childCaught | done := Semaphore new. parentCaught := false. '
         "childCaught := false. [ [ [ Error signal: 'child' ] on: Error do: [ :e | childCaught := true ]. "
         'done signal ] forkAt: 50. done waitTimeoutMilliseconds: 1000 ] '
         'on: Error do: [ :e | parentCaught := true ]. {parentCaught. childCaught}', [False, True]),
        ('high-priority fork', "| trace | trace := ''. [ trace := trace , 'H' ] forkAt: 50. trace := trace , 'P'. trace", 'HP'),
        ('cross-process nonlocal return', '| done caught process | done := Semaphore new. caught := false. '
         'process := [ [ [ ^ 9 ] value ] on: Error do: [ :e | caught := true ]. done signal ] forkAt: 50. '
         "(done waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'timeout' ]. {caught. process isTerminated}", [True, True]),
        ('original 32-slot admission', '| service counter done replies | counter := STCounter new. '
         'service := STMailboxService new receiver: counter exports: #(value add:); startMailbox; yourself. '
         'done := Semaphore new. replies := Array new: 40. 1 to: 40 do: [ :index | [ '
         'replies at: index put: (service enqueue: #add: arguments: #(1)) code. done signal ] fork ]. '
         '1 to: 40 do: [ :index | (done waitTimeoutMilliseconds: 2000) '
         "ifTrue: [ self error: 'timeout' ] ]. service stop. "
         '{(replies select: [ :code | code = 200 ]) size. (replies select: [ :code | code = 503 ]) size. '
         'counter value. service outstandingCount}', [32, 8, 32, 0]),
        ('original error recovery', '| service first second | service := STMailboxService new '
         'receiver: STCounter new exports: #(value add:); startMailbox; yourself. '
         'first := (service enqueue: #add: arguments: #(-1)) code. '
         'second := (service enqueue: #add: arguments: #(3)) code. service stop. '
         '{first. second. service outstandingCount}', [422, 200, 0]),
        ('busy inspection and cancelled callers', '| service counter gate entered done callers busy health '
         'capabilities arity hidden before cancelled | counter := STCounter new. gate := Semaphore new. '
         'entered := Semaphore new. done := Semaphore new. callers := Array new: 32. '
         'service := STGatedMailboxService new receiver: counter exports: #(value add:); '
         'pauseOn: gate notify: entered; startMailbox; yourself. '
         '1 to: 32 do: [ :index | callers at: index put: [ [ service enqueue: #add: arguments: #(1) ] '
         'ensure: [ done signal ] ] fork ]. (entered waitTimeoutMilliseconds: 1000) '
         "ifTrue: [ self error: 'gate timeout' ]. before := service outstandingCount. "
         '(callers at: 1) terminate. cancelled := service outstandingCount. '
         'busy := (service enqueue: #add: arguments: #(9)) code. '
         "health := (service handleRequest: (ZnRequest get: '/health')) code. "
         "capabilities := (service handleRequest: (ZnRequest get: '/capabilities')) code. "
         "arity := (service dispatch: (Dictionary newFrom: {'selector' -> 'add:'. 'arguments' -> #()})) code. "
         "hidden := (service dispatch: (Dictionary newFrom: {'selector' -> 'initialize'. 'arguments' -> #()})) code. "
         'gate signal. 1 to: 32 do: [ :index | (done waitTimeoutMilliseconds: 2000) '
         "ifTrue: [ self error: 'drain timeout' ] ]. service stop. "
         '{busy. health. capabilities. arity. hidden. before. cancelled. counter value. service outstandingCount}',
         [503, 200, 200, 400, 404, 32, 32, 32, 0]),
        ('queued expiry is never executed', '| service counter gate entered done first expired held final | '
         'counter := STCounter new. gate := Semaphore new. entered := Semaphore new. done := Semaphore new. '
         'service := STDeadlineMailboxService new receiver: counter exports: #(value add:); '
         'pauseOn: gate notify: entered; startMailbox; yourself. '
         '[ first := (service enqueue: #add: arguments: #(1)) code. done signal ] fork. '
         "(entered waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'gate timeout' ]. "
         'expired := (service enqueue: #add: arguments: #(9)) code. held := service outstandingCount. '
         'gate signal. (done waitTimeoutMilliseconds: 1000) '
         "ifTrue: [ self error: 'completion timeout' ]. "
         'final := (service enqueue: #value arguments: #()) code. service stop. '
         '{first. expired. held. final. counter value. service outstandingCount}', [200, 503, 2, 200, 1, 0]),
        ('running work outlives queue timer', '| service counter gate entered done response | '
         'counter := STCounter new. gate := Semaphore new. entered := Semaphore new. done := Semaphore new. '
         'service := STDeadlineMailboxService new receiver: counter exports: #(value add:); '
         'pauseOn: gate notify: entered; startMailbox; yourself. '
         '[ response := (service enqueue: #add: arguments: #(3)) code. done signal ] fork. '
         "(entered waitTimeoutMilliseconds: 1000) ifTrue: [ self error: 'gate timeout' ]. "
         '(Delay forMilliseconds: 80) wait. gate signal. (done waitTimeoutMilliseconds: 1000) '
         "ifTrue: [ self error: 'completion timeout' ]. service stop. "
         '{response. counter value. service outstandingCount}', [200, 3, 0]),
    ]
    jobs = [dict(mode='source', input=source) for _, source, _ in cases]
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        path = Path(directory)
        request = path / 'jobs.json'
        request.write_text(json.dumps(jobs))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source', str(services), str(fixture),
                                 str(ROOT / 'tests/fixtures/json-oracle.st')],
                                env=dict(os.environ, ST_JSON_JOBS=str(request)),
                                capture_output=True, text=True, timeout=40)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        references = json.loads(oracle.stdout)
        for (label, source, expected), reference in zip(cases, references, strict=True):
            assert 'value' in reference, (label, reference)
            assert same_value(reference['value'], expected), (label, reference, expected)
            file = path / 'input.st'
            file.write_text(source.replace('!', '!!'))
            rust = subprocess.run([str(binary), 'run-json', str(services), str(fixture), str(file)],
                                  env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=10)
            assert rust.returncode == 0, (label, rust.stderr)
            value = json.loads(rust.stdout)
            assert same_value(value, expected), (label, value, expected)
            print(f'{label}: explicit result and independent Pharo agree')
    print(f'Process compatibility: {len(cases)} process/mailbox scenarios agree with Pharo; '
          'original enqueue/admission/error handling execute without a socket listener. '
          'Rust runs without external interpreter dependencies.')


if __name__ == '__main__':
    main()
