#!/usr/bin/env python3
"""Decide whether a breaking change against the last release was planned (#1302).

Main may hold breaking changes until the next release. Each needs a `**Breaking:**`
entry under `[Unreleased]`. So a change that breaks the API is planned if it adds such an
entry. If it adds none, the caller compares it with its own base: a break that is not in
that comparison came with an earlier change, which was judged then.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

UNRELEASED = re.compile(r"^## \[Unreleased\]\s*$(.*?)(?=^## \[|\Z)", re.M | re.S)
BREAKING = re.compile(r"^- \*\*Breaking:?\*\*", re.M)
NO_COMMIT = "0" * 40


def breaking_entries(changelog: str) -> int:
    """Count the planned breaking changes since the last release."""
    section = UNRELEASED.search(changelog)
    if section is None:
        raise ValueError("CHANGELOG.md has no [Unreleased] section")
    return len(BREAKING.findall(section.group(1)))


def is_planned(base: str, head: str) -> bool:
    """Whether this change adds a `**Breaking:**` entry."""
    return breaking_entries(head) > breaking_entries(base)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="commit before this change")
    parser.add_argument("--github-output", type=Path, required=True)
    args = parser.parse_args()
    if args.base == NO_COMMIT or not re.fullmatch(r"[0-9a-f]{40}", args.base):
        print(f"::error::No commit to compare with: {args.base!r}", file=sys.stderr)
        return 1
    base = subprocess.run(  # noqa: S603 - the commit is a checked SHA
        ["git", "show", f"{args.base}:CHANGELOG.md"],  # noqa: S607
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    planned = is_planned(base, Path("CHANGELOG.md").read_text(encoding="utf-8"))
    with args.github_output.open("a", encoding="utf-8") as output:
        output.write(f"planned={str(planned).lower()}\n")
    if planned:
        print("This change adds a **Breaking:** entry, so its API break is planned.")
    else:
        print(f"No new **Breaking:** entry. Comparing the API with {args.base}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
