#!/usr/bin/env python3
"""Prints one version's section of CHANGELOG.md: scripts/changelog-section.py 0.4.2

Exits 1 if the version has no section or the section is empty, so a release can't go out with
blank notes.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def section(text: str, version: str) -> str | None:
    head = re.compile(rf"^## \[{re.escape(version)}\].*$", re.MULTILINE)
    m = head.search(text)
    if not m:
        return None
    rest = text[m.end():]
    nxt = re.search(r"^## \[", rest, re.MULTILINE)
    body = rest[: nxt.start()] if nxt else rest
    body = re.sub(r"^\[[^\]]+\]: .*$", "", body, flags=re.MULTILINE)  # link reference footer
    return body.strip()


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    body = section((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), argv[0].lstrip("v"))
    if not body:
        print(f"CHANGELOG.md has no entry for {argv[0]}", file=sys.stderr)
        return 1
    print(body)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
