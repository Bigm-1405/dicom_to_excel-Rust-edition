#!/usr/bin/env python3
"""Fail if a crate that ships in a release is missing from the licence notices.

Run from the repository root. Regenerate the notices with:
    cargo about generate --fail about.hbs -o THIRD_PARTY_LICENSES.txt
"""

import subprocess
import sys
from pathlib import Path

TARGETS = [
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
]


def shipped_crates():
    crates = set()
    for target in TARGETS:
        tree = subprocess.run(
            ["cargo", "tree", "--locked", "--edges", "normal", "--target", target,
             "--prefix", "none", "--format", "{p}"],
            check=True, capture_output=True, text=True,
        ).stdout
        for line in tree.splitlines():
            name, version = line.split()[:2]
            if name != "dicom_to_excel":
                crates.add((name, version.removeprefix("v")))
    return crates


def main():
    notices = Path("THIRD_PARTY_LICENSES.txt").read_text(encoding="utf-8")
    missing = sorted(
        (name, version)
        for name, version in shipped_crates()
        if f"  {name} {version}  https://" not in notices
    )
    for name, version in missing:
        print(f"missing from THIRD_PARTY_LICENSES.txt: {name} {version}", file=sys.stderr)
    print(f"{len(missing)} crates missing from the notices")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
