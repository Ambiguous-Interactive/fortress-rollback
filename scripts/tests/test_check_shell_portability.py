#!/usr/bin/env python3
"""Tests for scripts/ci/check-shell-portability.py.

The checker is a port of the former `check-shell-portability.sh` (#889). The
later tests pin the rules the bash script applied, so the port cannot drift
from them unnoticed.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
CHECKER_SOURCE = REPO_ROOT / "scripts" / "ci" / "check-shell-portability.py"

RED = "\x1b[0;31m"
YELLOW = "\x1b[1;33m"
BLUE = "\x1b[0;34m"
NC = "\x1b[0m"


def _setup_repo(tmp_path: Path) -> tuple[Path, Path]:
    """Create a temporary repo containing the portability checker."""
    repo = tmp_path / "repo"
    checker = repo / "scripts" / "ci" / CHECKER_SOURCE.name
    checker.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(CHECKER_SOURCE, checker)
    return repo, checker


def _write_script(repo: Path, rel_path: str, content: str) -> Path:
    """Write a shell script fixture into the temporary repo."""
    path = repo / rel_path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)
    return path


def _run_checker(checker: Path) -> subprocess.CompletedProcess[str]:
    """Run the checker script and capture stdout/stderr."""
    return subprocess.run(
        [sys.executable, str(checker)],
        cwd=checker.parent.parent.parent,
        capture_output=True,
        text=True,
        check=False,
    )


def _check(
    tmp_path: Path, scripts: dict[str, str], *args: str
) -> tuple[int, list[str]]:
    """Run the checker over `scripts` and return its exit code and stdout lines."""
    repo, checker = _setup_repo(tmp_path)
    for rel_path, content in scripts.items():
        _write_script(repo, rel_path, content)
    result = subprocess.run(
        [sys.executable, str(checker), *args],
        cwd=repo,
        capture_output=True,
        check=False,
    )
    assert result.stderr == b""
    return result.returncode, result.stdout.decode("utf-8", "surrogateescape").splitlines()


def test_detects_nonportable_word_boundary_escape(tmp_path: Path) -> None:
    """grep -E with \\b is reported as non-portable."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "grep -qE '\\\\bEq\\\\b' sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "Non-portable regex escape" in combined
    assert "\\b" in combined


def test_detects_nonportable_whitespace_and_word_escapes(tmp_path: Path) -> None:
    """grep -E with \\s or \\w is reported as non-portable."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "grep -qE '^\\s*pub\\s+\\w+$' sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "Non-portable regex escape" in combined


def test_detects_nonportable_digit_escape(tmp_path: Path) -> None:
    """grep -E with \\d is reported as non-portable."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "grep -qE '^\\d+$' sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "Non-portable regex escape" in combined


def test_detects_nonportable_pattern_assignment(tmp_path: Path) -> None:
    """Variable-assigned regex escapes are also reported."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "pattern='\\\\bEq\\\\b'\n"
        "grep -qE \"$pattern\" sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "pattern assignment" in combined


def test_detects_nonportable_pattern_append_assignment(tmp_path: Path) -> None:
    """Append assignments with regex escapes are also reported."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "patterns+=('\\\\w+')\n"
        "grep -qE \"${patterns[0]}\" sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "pattern assignment" in combined


def test_detects_nonportable_pattern_array_assignment(tmp_path: Path) -> None:
    """Array index assignments with regex escapes are reported."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "patterns[0]='\\\\d+'\n"
        "grep -qE \"${patterns[0]}\" sample.txt\n",
    )

    result = _run_checker(checker)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "pattern assignment" in combined


def test_ignores_invalid_spaced_equals_pseudo_assignment(tmp_path: Path) -> None:
    """Spacing around '=' is not a valid shell assignment and is ignored."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "pattern = '\\\\bEq\\\\b'\n",
    )

    result = _run_checker(checker)

    assert result.returncode == 0


def test_allows_posix_classes_for_boundaries(tmp_path: Path) -> None:
    """POSIX-safe ERE patterns are accepted."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "grep -qE '(^|[^[:alnum:]_])Eq([^[:alnum:]_]|$)' sample.txt\n"
        "grep -qE '^[[:space:]]*pub[[:space:]]+[[:alnum:]_]+$' sample.txt\n",
    )

    result = _run_checker(checker)

    assert result.returncode == 0


def test_ignores_echoed_examples(tmp_path: Path) -> None:
    """Descriptive echo lines containing regex text are ignored."""
    repo, checker = _setup_repo(tmp_path)
    _write_script(
        repo,
        "scripts/sample.sh",
        "#!/bin/bash\n"
        "echo \"Use grep -E '\\\\bword\\\\b' patterns with care\"\n",
    )

    result = _run_checker(checker)

    assert result.returncode == 0


@pytest.mark.parametrize(
    ("line", "summary"),
    [
        ("grep -rn --include='*.rs' foo .", "GNU-specific grep flag"),
        ("grep -r --exclude-dir=target foo .", "GNU-specific grep flag"),
        ("x | grep -oP 'a+' f", "Perl regex grep flag (-P)"),
        ("sed -E 's/\\s+//' f", "Non-portable regex escape \\s with ERE (-E)"),
        ("re[1]+='\\d'", "Non-portable regex escape \\d in pattern assignment"),
        ("/usr/bin/sed 's/a/b/' f", "Hardcoded sed path"),
        ("a && timeout 3 b", "Direct 'timeout' call (not portable)"),
        ("y=$(timeout 2 z)", "Direct 'timeout' call (not portable)"),
        ("dir=$(dirname \"$(readlink -f \"$0\")\")", "readlink -f (not available on macOS)"),
        ("readlink -f", "readlink -f (not available on macOS)"),
        ("sed  -i  's/a/b/' f", "sed -i without backup suffix (GNU/BSD difference)"),
        ("date -d'2020-01-01'", "date -d (GNU-specific, not on macOS)"),
    ],
)
def test_each_rule_reports_its_finding(tmp_path: Path, line: str, summary: str) -> None:
    returncode, lines = _check(tmp_path, {"scripts/sample.sh": f"#!/bin/bash\n{line}\n"})

    assert returncode == 1
    assert f"{RED}  scripts/sample.sh:2: {summary}{NC}" in lines


@pytest.mark.parametrize(
    "line",
    [
        "  # grep -P in a comment",
        "printf '%s\\n' 'sed -i x'",
        "ISSUES+=(\"readlink -f x\")",
        "sed -i .bak 's/a/b/' f",
        "sed -i '' 's/a/b/' f",
        'sed -i "" \'s/a/b/\' f',
        "sed -i.bak 's/a/b/' f",
        "x=$(readlink -f)",
        "date -d@1",
        "egrep -E '\\s' f",
        "/bin/sed",
        "echo_timeout 5",
        "  local re='\\s'",
    ],
)
def test_exempt_forms_pass(tmp_path: Path, line: str) -> None:
    returncode, _lines = _check(tmp_path, {"scripts/sample.sh": f"#!/bin/bash\n{line}\n"})

    assert returncode == 0


@pytest.mark.parametrize(("gap", "flagged"), [(49, False), (50, True)])
def test_timeout_is_allowed_for_fifty_lines_after_the_helper(
    tmp_path: Path, gap: int, flagged: bool
) -> None:
    # The helper is on line 2, so `timeout` on line 52 (2 + 50) is still inside it.
    body = "#!/bin/bash\nrun_with_timeout() {\n" + "    : body\n" * gap + "    timeout 5 cmd\n}\n"
    returncode, _lines = _check(tmp_path, {"scripts/sample.sh": body})

    assert returncode == (1 if flagged else 0)


def test_timeout_before_the_helper_is_reported(tmp_path: Path) -> None:
    body = "#!/bin/bash\ntimeout 5 cmd\nrun_with_timeout() {\n    timeout \"$@\"\n}\n"
    returncode, lines = _check(tmp_path, {"scripts/sample.sh": body})

    assert returncode == 1
    issues = [line for line in lines if line.startswith(f"{RED}  ")]
    assert issues == [f"{RED}  scripts/sample.sh:2: Direct 'timeout' call (not portable){NC}"]


def test_the_first_listed_escape_is_reported(tmp_path: Path) -> None:
    # `\w` comes first on the line, but `\b` comes first in the checked list.
    returncode, lines = _check(tmp_path, {"scripts/sample.sh": "grep -E '\\w+\\b' f\n"})

    assert returncode == 1
    assert f"{RED}  scripts/sample.sh:1: Non-portable regex escape \\b with ERE (-E){NC}" in lines


@pytest.mark.parametrize(("final_newline", "flagged"), [(False, False), (True, True)])
def test_an_unterminated_last_line_is_not_checked(
    tmp_path: Path, final_newline: bool, flagged: bool
) -> None:
    # `while IFS= read -r line` skipped a last line without a newline.
    content = "#!/bin/bash\ngrep -P x f" + ("\n" if final_newline else "")
    returncode, _lines = _check(tmp_path, {"scripts/sample.sh": content})

    assert returncode == (1 if flagged else 0)


def test_only_top_level_build_directories_are_skipped(tmp_path: Path) -> None:
    names = [
        "target/a.sh",
        "fuzz/target/b.sh",
        "node_modules/c.sh",
        "sub/node_modules/d.sh",
        ".git/e.sh",
        ".venv/f.sh",
    ]
    returncode, lines = _check(tmp_path, dict.fromkeys(names, "true\n"), "--verbose")

    assert returncode == 0
    assert f"{BLUE}Scanning 2 shell script(s) for portability issues...{NC}" in lines
    checked = [line for line in lines if line.startswith("  Checking: ")]
    assert checked == ["  Checking: fuzz/target/b.sh", "  Checking: sub/node_modules/d.sh"]


def test_scripts_are_checked_in_byte_order(tmp_path: Path) -> None:
    # Byte order compares whole paths: `x-y.sh` < `x.sh` < `x/y.sh`.
    names = ["x.sh", "x/y.sh", "x-y.sh", "B.sh", "_u.sh", "a.sh", "dir.sh/inner.sh"]
    returncode, lines = _check(tmp_path, dict.fromkeys(names, "true\n"), "--verbose")

    checked = [line.removeprefix("  Checking: ") for line in lines if line.startswith("  Checking: ")]
    assert checked == [
        "B.sh", "_u.sh", "a.sh", "dir.sh", "dir.sh/inner.sh", "x-y.sh", "x.sh", "x/y.sh"
    ]
    # A directory named like a script is listed, as `find` did, and cannot be read.
    assert returncode == 1
    assert f"{RED}ERROR{NC}: dir.sh:0: cannot read: Is a directory" in lines


def test_a_finding_prints_the_full_report(tmp_path: Path) -> None:
    returncode, lines = _check(tmp_path, {"run.sh": "set -e\nsed -E 's/\\bx\\n//' f\n"})

    assert returncode == 1
    # Source text is printed literally; `echo -e` turned `\b` into a backspace.
    assert lines[4:] == [
        f"{BLUE}Scanning 1 shell script(s) for portability issues...{NC}",
        "",
        "",
        f"{RED}Found 1 portability issue(s):{NC}",
        "",
        f"{RED}  run.sh:2: Non-portable regex escape \\b with ERE (-E){NC}",
        f"  {YELLOW}Line:{NC} sed -E 's/\\bx\\n//' f",
        f"  {BLUE}Fix:{NC} Use POSIX classes/boundaries: [[:space:]] for \\s, "
        "[[:alnum:]_] for \\w, and (^|[^[:alnum:]_])word([^[:alnum:]_]|$) for \\bword\\b",
        "",
        f"{RED}FAILED: 1 portability issue(s) detected in 1 script(s).{NC}",
        "",
        "These patterns may break on macOS, BSD, or other non-GNU systems.",
        "See each suggestion above for a portable alternative.",
    ]


def test_a_tree_without_scripts_passes(tmp_path: Path) -> None:
    returncode, lines = _check(tmp_path, {})

    assert returncode == 0
    assert lines[-1] == f"{YELLOW}No .sh files found to check.{NC}"


@pytest.mark.parametrize(
    ("args", "expected_code", "first_line"),
    [
        (("--help",), 0, "Usage:"),
        (("--help", "--bogus"), 0, "Usage:"),
        (("--bogus",), 1, "Unknown argument: --bogus"),
        (("--bogus", "--help"), 1, "Unknown argument: --bogus"),
    ],
)
def test_arguments_are_parsed_in_order(
    tmp_path: Path, args: tuple[str, ...], expected_code: int, first_line: str
) -> None:
    returncode, lines = _check(tmp_path, {}, *args)

    assert returncode == expected_code
    assert lines[0].startswith(first_line)
