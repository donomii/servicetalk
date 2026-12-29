"""Compare original file/core operations with Pharo's independent library."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

from integration import ROOT


def main():
    binary = ROOT / 'smalltalk-rs/target/debug/smalltalk-rs'
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as temporary:
        root = Path(temporary)
        pharo = root / 'pharo'
        rust = root / 'rust'
        pharo.mkdir()
        rust.mkdir()
        programs = [
            "| f | f := directory / '雪.txt'. (File named: f fullName) writeStreamDo: [ :out | out nextPutAll: '予約😀' utf8Encoded; flush; sync ]. { f basename. f basenameWithoutExtension. f extension. f contents. f exists. f isFile }",
            "| f | f := directory / 'a.data'. (File named: f fullName) writeStreamDo: [ :out | out nextPutAll: 'moved' utf8Encoded ]. f renameTo: 'b.data'. { f basename. f contents. (directory / 'a.data') exists }",
            "| f | f := directory / 'delete'. (File named: f fullName) writeStreamDo: [ :out | nil ]. f delete. { f exists. f isFile }",
            "| f stream caught | f := directory / 'failed'. caught := false. [ (File named: f fullName) writeStreamDo: [ :out | stream := out. out nextPutAll: 'partial' utf8Encoded. self error: 'failure' ] ] on: Error do: [ :e | caught := true ]. { caught. f contents. ([ stream sync. false ] on: Error do: [ :e | true ]) }",
            "| items snapshot result | items := OrderedCollection new. items add: 'x'; add: nil; add: 2. snapshot := items asArray. snapshot at: 1 put: 'changed'. result := OrderedCollection new. items do: [ :item | result add: item ]. { items size. result asArray. snapshot }",
            "{ (directory children collect: [ :f | f basename ]) sorted. (directory / 'missing') isFile. (directory / '雪.txt') fullName = ((directory fullName , '/雪.txt')) }",
        ]
        failures = ["(directory / 'missing') contents", "(File named: directory fullName) writeStreamDo: [ :s | nil ]",
                    "(directory / 'missing') renameTo: 'absent'", "(directory / 'missing') delete"]
        sources = programs + failures
        def source(directory, program):
            name = str(directory).replace("'", "''")
            return f"| directory | directory := '{name}' asFileReference. " + program
        # Nested temporaries belong to a block so the snippets remain valid Pharo.
        def wrapped(directory, program):
            return source(directory, '[ ' + program + ' ] value')
        jobs = [dict(mode='source', input=wrapped(pharo, program)) for program in sources]
        request = root / 'jobs.json'
        request.write_text(json.dumps(jobs, ensure_ascii=False))
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'tests/fixtures/json-oracle.st')],
                                env=dict(os.environ, ST_JSON_JOBS=str(request)),
                                capture_output=True, text=True, timeout=30)
        assert oracle.returncode == 0, oracle.stdout + oracle.stderr
        expected = json.loads(oracle.stdout)
        for index, (program, result) in enumerate(zip(sources, expected, strict=True)):
            script = root / 'job.st'
            script.write_text(wrapped(rust, program))
            process = subprocess.run([str(binary), 'run-json', str(script)],
                                     env={'PATH': '/nonexistent'}, capture_output=True, text=True, timeout=5)
            if index < len(programs):
                assert 'value' in result, (program, result)
                assert process.returncode == 0, (program, process.stderr)
                assert json.loads(process.stdout) == result['value'], (program, process.stdout, result)
            else:
                assert 'error' in result and process.returncode != 0, (program, result, process.stdout)
        assert {p.name: p.read_bytes() for p in rust.iterdir()} == {p.name: p.read_bytes() for p in pharo.iterdir()}
    print('File compatibility: 6 results, 4 failures and final UTF-8 file bytes agree with independent Pharo.')


if __name__ == '__main__':
    main()
