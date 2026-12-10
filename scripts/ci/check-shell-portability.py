#!/usr/bin/env python3
"""Shell script portability lint for Fortress Rollback.

Checks every `.sh` file in the repository for constructs that break on macOS,
BSD, or other non-GNU systems:
- (a) `grep --include` / `grep --exclude`;
- (b) `grep -P` (Perl regexes);
- (b2) a PCRE-style escape (`\\b`, `\\s`, `\\w`, ...) on a `grep -E`/`sed -E` line;
- (b3) such an escape in a variable or array assignment;
- (c) a hardcoded `/bin/sed` path;
- (d) a direct `timeout` call, outside the 50 lines that follow the first
  `run_with_timeout()` in the file;
- (e) `readlink -f`;
- (f) `sed -i` without a backup suffix;
- (g) `date -d`.

Comment lines, `echo`/`printf` lines, and `ISSUES+=`/`DETAILS+=`/`SUGGESTIONS+=`
lines are skipped. The scan covers the whole repository except the top-level
`target`, `node_modules`, `.git`, and `.venv` directories.

This is a single-process port of the former `check-shell-portability.sh`
(#889). A differential run against the bash script under `LC_ALL=C` matched
its output and exit code before the script was removed. The port differs from
the script only on unusual input:
- it prints text literally, where `echo -e` interpreted backslash escapes: the
  script showed a flagged `\\b`, and the `\\bword\\b` in the escape fixes, as
  backspaces;
- matching is the C locale's at any locale: ASCII classes, any byte matched
  by `.`, and files ordered by byte value;
- a NUL byte is ordinary input, where `read` dropped it from its line and grep
  treated the whole file as binary, which disabled the `run_with_timeout()`
  allowance;
- pruning compares paths, where `find -path` treated a root name containing
  glob characters as a pattern;
- an entry that cannot be read or listed, including a directory named `*.sh`,
  fails on its own count and the run continues. The script printed a read
  error and passed for a directory, and stopped for a dangling link, a
  permission error, or a failed walk.

Usage:
    python3 scripts/ci/check-shell-portability.py            # Check all scripts
    python3 scripts/ci/check-shell-portability.py --verbose  # Show all files checked
    python3 scripts/ci/check-shell-portability.py --help     # Show help

Exit codes:
    0 - No portability issues found
    1 - Portability issues detected
"""

from __future__ import annotations

import os
import re
import sys
from dataclasses import dataclass
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parents[2]

RED = "\x1b[0;31m"
GREEN = "\x1b[0;32m"
YELLOW = "\x1b[1;33m"
BLUE = "\x1b[0;34m"
NC = "\x1b[0m"

# Top-level directories the scan skips, like `find -path "$ROOT/<name>" -prune`.
PRUNED = frozenset({"target", "node_modules", ".git", ".venv"})

# POSIX `[[:space:]]` in the C locale; Python's `\s` is wider.
_S = r"[ \t\n\v\f\r]"

SKIP_COMMENT_RE = re.compile(rf"^{_S}*#")
SKIP_OUTPUT_RE = re.compile(rf"^{_S}*(echo|printf){_S}")
SKIP_REPORT_RE = re.compile(rf"^{_S}*(ISSUES|DETAILS|SUGGESTIONS)\+=")

GREP_FILTER_RE = re.compile(rf"grep{_S}.*--include|grep{_S}.*--exclude")
GREP_PERL_RE = re.compile(rf"grep{_S}+-[a-zA-Z]*P")
# Checked in this order: the first listed escape present is the one reported.
NONPORTABLE_ESCAPES = ("\\b", "\\B", "\\s", "\\S", "\\w", "\\W", "\\d", "\\D", "\\<", "\\>")
ERE_COMMAND_RE = re.compile(rf"(^|[ \t\n\v\f\r;|&])(grep|sed){_S}+-[a-zA-Z]*E({_S}|$)")
REGEX_ASSIGNMENT_RE = re.compile(rf"^{_S}*[A-Za-z_][A-Za-z0-9_]*(\[[^\]]+\])?(\+)?=")
SED_PATH_RE = re.compile(rf"/bin/sed{_S}")
TIMEOUT_RE = re.compile(
    rf"^{_S}*timeout{_S}|[;&|]{_S}*timeout{_S}|[$][(]timeout{_S}"
)
TIMEOUT_HELPER = "run_with_timeout()"
TIMEOUT_HELPER_SPAN = 50
READLINK_F_RE = re.compile(rf"readlink{_S}+-f({_S}|$)")
SED_IN_PLACE_RE = re.compile(rf"sed{_S}+-i{_S}")
SED_BACKUP_RE = re.compile(rf"sed{_S}+-i{_S}*(\.|''{_S}|\"\"{_S})")
DATE_D_RE = re.compile(rf"date{_S}+-d({_S}|\"|')")

ESCAPE_FIX = (
    "[[:space:]] {word} \\s, [[:alnum:]_] {word} \\w, and "
    "(^|[^[:alnum:]_])word([^[:alnum:]_]|$) {word} \\bword\\b"
)
FIX_GREP_FILTER = "Use 'find ... -exec grep' instead of grep --include/--exclude"
FIX_GREP_PERL = "Use 'grep -E' with 'sed' for post-processing instead of grep -P"
FIX_ERE_ESCAPE = "Use POSIX classes/boundaries: " + ESCAPE_FIX.format(word="for")
FIX_ASSIGNMENT_ESCAPE = "Keep regex assignments POSIX-safe too: " + ESCAPE_FIX.format(
    word="not"
)
FIX_SED_PATH = "Use bare 'sed' and rely on PATH resolution"
FIX_TIMEOUT = "Wrap in a portability function like 'run_with_timeout' (see verify-sccache.sh)"
FIX_READLINK = (
    "Use 'realpath' or a manual workaround: "
    '$(cd "$(dirname "$path")" && pwd)/$(basename "$path")'
)
FIX_SED_IN_PLACE = (
    "Use 'sed -i .bak' for portability, or use a helper function for GNU/BSD detection"
)
FIX_DATE = "Use 'date -j -f' on macOS or implement a cross-platform wrapper"


@dataclass(frozen=True)
class Issue:
    """One finding: its `path:line: summary`, the offending line, and the fix."""

    summary: str
    line: str
    fix: str


def emit(text: str = "") -> None:
    """Write one output line, passing undecodable source bytes through."""
    sys.stdout.buffer.write(text.encode("utf-8", "surrogateescape") + b"\n")


def print_usage(program: str) -> None:
    """Print the help text."""
    for line in (
        f"Usage: {program} [options]",
        "",
        "Options:",
        "  --verbose  Show all files checked",
        "  --help     Show this help message",
        "",
        "Checks .sh files for cross-platform portability issues.",
        "Excludes target/, node_modules/, .git/, and .venv/ directories.",
    ):
        emit(line)


def collect_shell_files(root: Path, errors: list[OSError]) -> list[Path]:
    """List `*.sh` entries like the script's `find ... -prune ... | sort`.

    Only the four top-level directories are pruned. Like `find`, a directory
    whose name ends in `.sh` is listed too; reading it fails, and the caller
    reports it. Directories the walk cannot list are appended to `errors`.
    """
    found: list[Path] = []
    for dirpath, dirnames, filenames in os.walk(root, onerror=errors.append):
        if Path(dirpath) == root:
            dirnames[:] = [name for name in dirnames if name not in PRUNED]
            filenames = [name for name in filenames if name not in PRUNED]
        for name in [*dirnames, *filenames]:
            if name.endswith(".sh"):
                found.append(Path(dirpath) / name)
    return sorted(found, key=lambda path: os.fsencode(path))


def relative(path: Path) -> str:
    """Return `path` relative to the project root, like `${file#"$ROOT/"}`."""
    try:
        return path.relative_to(PROJECT_ROOT).as_posix()
    except ValueError:
        return path.as_posix()


def first_nonportable_escape(line: str) -> str | None:
    """Return the first listed PCRE-style escape that occurs in `line`."""
    return next((escape for escape in NONPORTABLE_ESCAPES if escape in line), None)


def timeout_helper_start(all_lines: list[str]) -> int | None:
    """Return the 1-based line of the first `run_with_timeout()`, if any."""
    return next(
        (number for number, line in enumerate(all_lines, 1) if TIMEOUT_HELPER in line),
        None,
    )


def check_lines(text: str, rel_path: str) -> list[Issue]:
    """Return the portability issues in one script's text."""
    issues: list[Issue] = []
    all_lines = text.split("\n")
    # `while IFS= read -r line` never runs its body for an unterminated last
    # line, so only newline-terminated lines are checked.
    checked_lines = all_lines[:-1]
    helper_start: int | None = None
    helper_known = False

    for number, line in enumerate(checked_lines, 1):
        if SKIP_COMMENT_RE.search(line) or SKIP_OUTPUT_RE.search(line):
            continue
        if SKIP_REPORT_RE.search(line):
            continue

        # (summary, fix) pairs in the script's check order.
        found: list[tuple[str, str]] = []
        if GREP_FILTER_RE.search(line):
            found.append(("GNU-specific grep flag", FIX_GREP_FILTER))
        if GREP_PERL_RE.search(line):
            found.append(("Perl regex grep flag (-P)", FIX_GREP_PERL))
        bad_escape = first_nonportable_escape(line)
        if bad_escape is not None and ERE_COMMAND_RE.search(line):
            found.append(
                (f"Non-portable regex escape {bad_escape} with ERE (-E)", FIX_ERE_ESCAPE)
            )
        if bad_escape is not None and REGEX_ASSIGNMENT_RE.search(line):
            found.append(
                (
                    f"Non-portable regex escape {bad_escape} in pattern assignment",
                    FIX_ASSIGNMENT_ESCAPE,
                )
            )
        if SED_PATH_RE.search(line):
            found.append(("Hardcoded sed path", FIX_SED_PATH))
        if TIMEOUT_RE.search(line):
            if not helper_known:
                helper_start = timeout_helper_start(all_lines)
                helper_known = True
            in_helper = (
                helper_start is not None
                and helper_start <= number <= helper_start + TIMEOUT_HELPER_SPAN
            )
            if not in_helper:
                found.append(("Direct 'timeout' call (not portable)", FIX_TIMEOUT))
        if READLINK_F_RE.search(line):
            found.append(("readlink -f (not available on macOS)", FIX_READLINK))
        if SED_IN_PLACE_RE.search(line) and not SED_BACKUP_RE.search(line):
            found.append(
                ("sed -i without backup suffix (GNU/BSD difference)", FIX_SED_IN_PLACE)
            )
        if DATE_D_RE.search(line):
            found.append(("date -d (GNU-specific, not on macOS)", FIX_DATE))
        issues.extend(Issue(f"{rel_path}:{number}: {summary}", line, fix) for summary, fix in found)
    return issues


def main(argv: list[str]) -> int:
    """Run the check and return the exit code."""
    program = argv[0] if argv else "check-shell-portability.py"
    verbose = False
    # Parse in order like the bash loop: `--help` exits at once, and an unknown
    # argument fails with status 1.
    for arg in argv[1:]:
        if arg == "--verbose":
            verbose = True
        elif arg == "--help":
            print_usage(program)
            return 0
        else:
            emit(f"Unknown argument: {arg}")
            print_usage(program)
            return 1

    emit("==========================================")
    emit(" Shell Script Portability Check")
    emit("==========================================")
    emit()

    walk_errors: list[OSError] = []
    files = collect_shell_files(PROJECT_ROOT, walk_errors)
    unreadable = [
        f"{relative(Path(error.filename or PROJECT_ROOT))}:0: cannot list: {error.strerror or error}"
        for error in walk_errors
    ]
    if not files and not unreadable:
        emit(f"{YELLOW}No .sh files found to check.{NC}")
        return 0

    file_count = len(files)
    emit(f"{BLUE}Scanning {file_count} shell script(s) for portability issues...{NC}")
    emit()

    issues: list[Issue] = []
    for path in files:
        rel_path = relative(path)
        if verbose:
            emit(f"  Checking: {rel_path}")
        try:
            text = path.read_bytes().decode("utf-8", "surrogateescape")
        except OSError as error:
            # Fail closed on an entry that cannot be read, and keep checking.
            unreadable.append(f"{rel_path}:0: cannot read: {error.strerror or error}")
            continue
        issues.extend(check_lines(text, rel_path))

    if not issues and not unreadable:
        emit()
        emit(f"{GREEN}SUCCESS: No portability issues found in {file_count} script(s).{NC}")
        return 0

    if issues:
        emit()
        emit(f"{RED}Found {len(issues)} portability issue(s):{NC}")
        emit()
        for issue in issues:
            emit(f"{RED}  {issue.summary}{NC}")
            emit(f"  {YELLOW}Line:{NC} {issue.line}")
            emit(f"  {BLUE}Fix:{NC} {issue.fix}")
            emit()
        emit(
            f"{RED}FAILED: {len(issues)} portability issue(s) detected in "
            f"{file_count} script(s).{NC}"
        )
        emit()
        emit("These patterns may break on macOS, BSD, or other non-GNU systems.")
        emit("See each suggestion above for a portable alternative.")
    if unreadable:
        emit()
        for message in unreadable:
            emit(f"{RED}ERROR{NC}: {message}")
        emit(f"{RED}FAILED: {len(unreadable)} shell script entry(ies) could not be read.{NC}")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
