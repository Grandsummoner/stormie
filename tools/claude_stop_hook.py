#!/usr/bin/env python3
"""Claude Code Stop hook: Claude can't finish while tools/check.sh fails.

It blocks again after every change that still fails. If Claude tries to stop twice
with the same files, it lets go and warns the user instead, so it can't loop.
"""

import hashlib
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PASSED = ROOT / "target/check-passed"
FAILED = ROOT / "target/check-failed"


def fingerprint():
    """A hash of every file git doesn't ignore."""
    names = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT,
        capture_output=True,
        check=True,
    ).stdout.split(b"\0")
    total = hashlib.sha256()
    for name in sorted(filter(None, names)):
        path = ROOT / name.decode()
        content = path.read_bytes() if path.is_file() else b""
        total.update(name + b"\0" + hashlib.sha256(content).digest())
    return total.hexdigest()


def read(path):
    return path.read_text() if path.exists() else ""


def main():
    again = json.load(sys.stdin).get("stop_hook_active", False)
    files = fingerprint()
    if read(PASSED) == files:
        return 0
    result = subprocess.run([ROOT / "tools/check.sh"], capture_output=True, text=True)
    PASSED.parent.mkdir(exist_ok=True)
    if result.returncode == 0:
        PASSED.write_text(files)
        return 0
    if again and read(FAILED) == files:
        print(json.dumps({"systemMessage": "tools/check.sh is still failing, and Claude stopped anyway."}))
        return 0
    FAILED.write_text(files)
    print("tools/check.sh fails. Fix it before finishing.\n" + result.stdout + result.stderr, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
