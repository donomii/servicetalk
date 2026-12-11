#!/usr/bin/env python3
"""Estimate the source bundle a worker fetches once per digest, and the round trip through the SSH tunnel."""
import json
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402

SKIP_DIRS = {"target", ".git"}


def bundle_files(directory):
    """Mirror classBundleFromClassPath/collectBundleFilesFromDir: top-level .st/.smt and foreign-class dirs."""
    for entry in sorted(directory.iterdir()):
        if entry.is_file() and entry.suffix in (".st", ".smt"):
            yield entry
        elif entry.is_dir() and (entry / f"{entry.name}.smt").exists():
            for root, dirs, names in os.walk(entry):
                dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
                for name in names:
                    generated = name in (entry.name, entry.name + ".exe", "_st.h", ".gitignore") or name.startswith("_st_")
                    if not generated:
                        yield Path(root) / name
                    else:
                        pass
        else:
            pass


def main():
    total, count, largest = 0, 0, []
    for directory in (smtnode.REPO, smtnode.HERE / "classes"):
        for path in bundle_files(directory):
            size = path.stat().st_size
            total += size
            count += 1
            largest.append((size, str(path.relative_to(smtnode.REPO))))
    # JSON encodes []byte as base64: 4/3 growth.
    print(f"bundle: {count} files, {total / 1e6:.2f} MB raw, about {total * 4 / 3 / 1e6:.2f} MB as JSON; a worker fetches it once per digest, spawns carry only the digest")
    for size, name in sorted(largest, reverse=True)[:8]:
        print(f"  {size / 1e3:9.1f} kB  {name}")
    # The Mac has no port forward to the devbox; time the devbox reaching the coordinator through the -R forward.
    subprocess.run(smtnode.remote("python3", f"{smtnode.CONFIG['devbox_dir']}/smtnode.py", "ping"), check=True)


if __name__ == "__main__":
    main()
