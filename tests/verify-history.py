"""Check preserved refs, commit counts, ancestry and the unmodified vendor tree."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TIP = '62d432c7705c41cf9fa0681a9a0285fc71d1f6c8'


def git(*args, **kwargs):
    return subprocess.check_output(['git', '-C', str(ROOT), *args], text=True, **kwargs).strip()


refs = []
for line in (ROOT / 'upstream/pharo-refs.txt').read_text().splitlines():
    expected, original = line.split()
    if original.startswith('refs/heads/'):
        preserved = original.replace('refs/heads/', 'refs/tags/pharo/branches/', 1)
    else:
        preserved = original.replace('refs/tags/', 'refs/tags/pharo/releases/', 1)
    actual = git('rev-parse', preserved)
    assert actual == expected, f'{preserved}: {actual} != {expected}'
    refs.append(preserved)
assert git('rev-list', '--count', TIP) == '37605'
assert git('rev-list', '--count', '--stdin', input='\n'.join(refs) + '\n') == '38664'
git('merge-base', '--is-ancestor', TIP, 'HEAD')
assert git('rev-parse', 'HEAD:vendor/pharo') == git('rev-parse', TIP + '^{tree}')
assert git('rev-parse', '--is-shallow-repository') == 'false'
print(f'History verified: {len(refs)} original refs, 38,664 commits; vendor tree matches upstream.')
