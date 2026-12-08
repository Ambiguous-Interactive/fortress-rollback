#!/usr/bin/env python3
"""Run rumdl on markdown files with autofix.

This hook runs the Rust ``rumdl`` linter against the project's ``rumdl.toml``
configuration. The ``--fix`` flag automatically corrects fixable issues such as
list markers, heading style, and fenced-code spacing.

Cross-platform: Works on Linux, macOS, and Windows. Skips gracefully when the
binary is not installed so contributors without the devcontainer can still
commit; CI enforces the check.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

IGNORED_PATTERNS = (
    "target/",
    "fuzz/target/",
    "loom-tests/target/",
    "progress/",
)


def main() -> int:
    """Run rumdl on the files passed by pre-commit."""
    rumdl = shutil.which("rumdl")
    if rumdl is None:
        print(
            "rumdl not found. Install from "
            "https://github.com/rvben/rumdl/releases or use the devcontainer.",
            file=sys.stderr,
        )
        print("Skipping Markdown lint check.", file=sys.stderr)
        return 0

    repo_root = Path(__file__).resolve().parent.parent.parent
    config_file = repo_root / "rumdl.toml"

    files = sys.argv[1:]
    filtered_files = [
        path
        for path in files
        if not any(pattern in path for pattern in IGNORED_PATTERNS)
    ]
    if not filtered_files:
        return 0

    cmd = [
        rumdl,
        "check",
        "--config",
        str(config_file),
        "--fix",
        *filtered_files,
    ]

    result = subprocess.run(cmd, check=False)
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
