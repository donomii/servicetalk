"""Compare Rust/Pharo token boundaries for all project-owned Smalltalk files.

This proves lexical agreement on this corpus, not parsing or execution compatibility.
Pharo is a development oracle; the Rust binary has no dependency on it.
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
    paths = sorted(p for directory in ('src', 'smalltalk-rs/src', 'scripts', 'examples', 'tests/fixtures')
                   for p in (ROOT / directory).rglob('*.st'))
    total = 0
    for path in paths:
        source = path.read_bytes().decode('utf-8')
        rust = subprocess.run([str(binary), 'lex', str(path)], capture_output=True,
                              text=True, check=True, timeout=15)
        actual = [tuple(map(int, line.split('\t')[:2])) for line in rust.stdout.splitlines()]
        oracle = subprocess.run([str(ROOT / 'scripts/pharo'), 'st', '--no-source',
                                 str(ROOT / 'tests/fixtures/lex-oracle.st')],
                                env=dict(os.environ, ST_LEX_INPUT=str(path)),
                                capture_output=True, text=True, check=True, timeout=20)
        # Pharo uses one-based character positions and an inclusive stop;
        # Rust exposes zero-based UTF-8 byte positions and an exclusive end.
        offsets = [0]
        for character in source:
            offsets.append(offsets[-1] + len(character.encode('utf-8')))
        expected = [(offsets[start - 1], offsets[stop]) for start, stop in json.loads(oracle.stdout)]
        if actual != expected:
            first = next((i for i, pair in enumerate(zip(actual, expected)) if pair[0] != pair[1]),
                         min(len(actual), len(expected)))
            raise AssertionError(f'{path.relative_to(ROOT)} token {first}: '
                                 f'Rust {actual[first:first+3]}, Pharo {expected[first:first+3]}')
        total += len(actual)
        print(f'{path.relative_to(ROOT)}: {len(actual)} token spans agree')
    print(f'Lexical compatibility: {len(paths)} files, {total} token spans agree with Pharo.')
    # CLI failures must be explicit and must not emit a partial token stream.
    (ROOT / '.run').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / '.run') as directory:
        bad = Path(directory) / 'bad.st'
        bad.write_text("foo. 'unfinished")
        result = subprocess.run([str(binary), 'lex', str(bad)], capture_output=True, text=True)
        assert result.returncode != 0 and not result.stdout and 'byte 5' in result.stderr
    print('CLI error reporting: passed')


if __name__ == '__main__':
    main()
