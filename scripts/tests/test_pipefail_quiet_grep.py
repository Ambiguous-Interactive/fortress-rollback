#!/usr/bin/env python3
"""No ``pipefail`` script may pipe into a grep that stops at the first match.

``grep -q`` exits at the first match. If the writer is still writing, it dies of
SIGPIPE, and ``pipefail`` turns the match into "no match" (#1254). GNU grep does
the same with ``-m 1``, and without ``-q`` when its output is ``/dev/null``. Read a here-string
instead: ``grep -q PATTERN <<<"$text"``.
"""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import pytest
import yaml

PROJECT_ROOT = Path(__file__).resolve().parents[2]

# A pipe (not `||`) into grep or rg, with the arguments up to the end of that command.
_PIPED_GREP = re.compile(
    r"""(?<!\|)\|&?\s*(?:[ef]?grep|rg)\b(?P<args>(?:'[^']*'|"[^"]*"|\\.|[^|;'"\\\n])*)"""
)
_QUOTED = re.compile(r"""'[^']*'|"[^"]*"|\\.""")
_STOPS_EARLY = re.compile(
    r"\s(?:-[A-Za-z]*q[A-Za-z]*|--quiet|--silent)(?=[\s)]|$)"
    r"|\s(?:-[A-Za-z]*m|--max-count)[\s=]*[0-9]|(?<![0-9])1?>\s*/dev/null"
)


def quiet_grep_pipes(script: str) -> list[str]:
    """Return each command in ``script`` that pipes into an early-exit grep."""
    code = "\n".join(
        line for line in script.splitlines() if not line.lstrip().startswith("#")
    )
    code = re.sub(r"\\\n\s*", " ", code)
    code = re.sub(r"\|\s*\n\s*", "| ", code)
    return [
        match.group(0).strip()
        for match in _PIPED_GREP.finditer(code)
        if _STOPS_EARLY.search(_QUOTED.sub("x", match.group("args")))
    ]


def _workflow_scripts(node: object, shell: str = "") -> list[str]:
    """Return every ``run:`` body below ``node`` that runs with pipefail."""
    if isinstance(node, list):
        return [script for item in node for script in _workflow_scripts(item, shell)]
    if not isinstance(node, dict):
        return []
    defaults = node.get("defaults")
    if isinstance(defaults, dict) and isinstance(defaults.get("run"), dict):
        shell = defaults["run"].get("shell", shell)
    found = [
        script
        for key, value in node.items()
        if key != "defaults"
        for script in _workflow_scripts(value, shell)
    ]
    run = node.get("run")
    # GitHub adds pipefail when a step names `shell: bash`, but not by default.
    if isinstance(run, str) and (
        "pipefail" in run or node.get("shell", shell) == "bash"
    ):
        found.append(run)
    return found


def _pipefail_scripts() -> list[tuple[str, str]]:
    names = subprocess.run(
        ["git", "ls-files", "-z"],
        cwd=PROJECT_ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split("\0")
    scripts: list[tuple[str, str]] = []
    for name in filter(None, names):
        path = PROJECT_ROOT / name
        if not path.is_file():
            continue
        if name.startswith(".github/") and path.suffix in {".yml", ".yaml"}:
            document = yaml.safe_load(path.read_text(encoding="utf-8"))
            scripts.extend((name, body) for body in _workflow_scripts(document))
        elif path.suffix in {".sh", ".bash"} or name == "scripts/pre-commit":
            text = path.read_text(encoding="utf-8")
            if "pipefail" in text:
                scripts.append((name, text))
    return scripts


def test_no_pipefail_script_pipes_into_a_quiet_grep() -> None:
    scripts = _pipefail_scripts()
    names = {name for name, _ in scripts}
    assert "scripts/docs/verify-markdown-code.sh" in names
    assert ".github/workflows/publish.yml" in names
    assert ".github/actions/setup-kani/action.yml" in names

    found = [f"{name}: {pipe}" for name, text in scripts for pipe in quiet_grep_pipes(text)]
    assert not found, 'Use `grep -q PATTERN <<<"$text"` instead:\n' + "\n".join(found)


@pytest.mark.parametrize(
    "script",
    [
        'echo "$x" | grep -q foo',
        "echo \"$x\" | grep -qE '(a|b)'; then",
        "echo \"$x\" | grep -Eqi 'a|b'",
        "echo \"$x\" | grep -E 'a|b' --quiet",
        "cmd | grep -F '4.0' >/dev/null",
        "cmd | grep foo &>/dev/null",
        "cmd \\\n    | grep -q .; then",
        "cmd |\n  grep -Fxq foo; then",
        'check "cmd | grep -Eq \'x\'"',
        "cmd | rg -q foo",
        "cmd | grep -m1 foo",
        "cmd | grep -m 1 foo",
        "cmd | grep --max-count=1 foo",
        'found="$(cmd | grep -q)"',
    ],
)
def test_scanner_finds_early_exit_readers(script: str) -> None:
    assert len(quiet_grep_pipes(script)) == 1


@pytest.mark.parametrize(
    "script",
    [
        'grep -q foo <<<"$x"',
        "grep -q foo file.txt",
        "true || grep -q foo file.txt",
        "cmd | grep foo 2>/dev/null",
        "cmd | grep -c foo",
        "cmd | grep -E 'say -q now'",
        "cmd | grep foo; grep -q bar file.txt",
        "cmd | grep foo | sort >/dev/null",
        "# cmd | grep -q foo",
        "grep -qE 'a|grep' file.txt",
    ],
)
def test_scanner_accepts_safe_commands(script: str) -> None:
    assert quiet_grep_pipes(script) == []


@pytest.mark.parametrize(
    ("step", "expected"),
    [
        ({"run": "a"}, []),
        ({"run": "a", "shell": "bash"}, ["a"]),
        ({"run": "a", "shell": "sh"}, []),
        ({"run": "set -o pipefail"}, ["set -o pipefail"]),
        ({"defaults": {"run": {"shell": "bash"}}, "steps": [{"run": "a"}]}, ["a"]),
    ],
)
def test_workflow_scripts_follow_the_github_shell_rules(
    step: dict[str, object], expected: list[str]
) -> None:
    assert _workflow_scripts(step) == expected
