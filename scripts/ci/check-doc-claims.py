#!/usr/bin/env python3
"""Doc comment accuracy check for Fortress Rollback.

Checks that doc comments make accurate claims for safety-sensitive APIs:
- "downcast" docs must be backed by actual downcasting infrastructure
- bounded decode docs must not point callers at unbounded decode helpers
- `codec::decode_*` references in docs/allocation comments must name real helpers
- removed floor-gossip identifiers must not be claimed as current production
- current-tense protocol-version claims must name the active wire version
- Rustdoc range contracts and test names must match implementation clues

This is a single-process port of the former `check-doc-claims.sh` (#889). The
protocol-version and Rust semantic-claim checkers run in this process instead
of as subprocesses. A differential run against the bash script matched its
findings before the script was removed.

Usage:
    python3 scripts/ci/check-doc-claims.py            # Check all Rust files
    python3 scripts/ci/check-doc-claims.py --verbose  # Show all files checked

Exit codes:
    0 - No issues found
    1 - Misleading doc comments detected
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import re
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

# POSIX `[[:space:]]` in the C locale, and ASCII `[[:alnum:]]`: the bash checker
# ran grep with these classes, which Python's Unicode-aware `\s`/`\w` widen.
_SPACE = r"[ \t\n\v\f\r]"
_ALNUM_ = r"[A-Za-z0-9_]"

CODEC_DECODE_HELPER_RE = re.compile(
    rf"^{_SPACE}*(pub({_SPACE}*\([^)]*\))?{_SPACE}+)?fn{_SPACE}+decode{_ALNUM_}*"
)
# Greedy, like `sed -E 's/.*fn[[:space:]]+(decode...).*/\1/'`: the last helper
# name on the line wins.
CODEC_DECODE_NAME_RE = re.compile(rf".*fn{_SPACE}+(decode{_ALNUM_}*)")
DOWNCAST_DOC_RE = re.compile(rf"^{_SPACE}*///.*downcast|^{_SPACE}*//!.*downcast", re.IGNORECASE)
DOWNCAST_INFRA_RE = re.compile(
    r"(as_any|downcast_ref|downcast_mut|dyn Any|: Any|impl Any|Any \+|Any\+"
    r"|\.downcast([^A-Za-z0-9_]|$))"
)
# Whole-file prechecks. Each pattern below needs this text on a single line, so
# a file without it cannot produce that finding and skips the per-line scan.
DOWNCAST_WORD_RE = re.compile("downcast", re.IGNORECASE)
BOUNDED_DECODE_FN = "fn decode_bounded"
CODEC_DECODE_REF = "codec::decode_"
REMOVED_FLOOR_WORD = "pessimistic_floor"
DOC_LINE_RE = re.compile(rf"^{_SPACE}*///")
ATTRIBUTE_LINE_RE = re.compile(rf"^{_SPACE}*#\[")
UNBOUNDED_DECODE_REF_RE = re.compile(r"`((crate::network::)?codec::)?decode`")
CODEC_DECODE_REF_LINE_RE = re.compile(
    rf"^{_SPACE}*(///|//!|// alloc-bound:).*codec::decode_{_ALNUM_}+"
)
CODEC_DECODE_REF_RE = re.compile(rf"codec::(decode_{_ALNUM_}+)")

# Removed floor-gossip identifiers (S55): `UdpProtocol::peer_pessimistic_floor`
# (now `round_floor`) and the `Input::pessimistic_floor` wire field (now
# `FloorReply::floors`). A tracked line naming one must carry a same-line
# historical qualifier. The token boundaries exclude the current
# `P2PSession::pessimistic_floors` plural and the `pessimistic_floor_*` helpers.
REMOVED_FLOOR_RE = re.compile(
    r"(^|[^A-Za-z0-9_])(peer_pessimistic_floor|Input(\.|::)pessimistic_floor)([^A-Za-z0-9_]|$)"
)
# `replace` also covers `replaced`/`replaces` ("X (replaced by Y)").
HISTORICAL_QUALIFIER_RE = re.compile(
    r"(pre-s55|legacy|formerly|former|removed|remove|replace|no-longer|no longer|old"
    r"|s5[0-4]|historic)",
    re.IGNORECASE,
)
FLOOR_SCAN_GLOBS = ("*.md", "*.tla", "*.cfg", "*.rs")
FLOOR_FALLBACK_PRUNE = ("target", ".git", ".tla-tools")
FLOOR_FALLBACK_SUFFIXES = (".md", ".tla", ".cfg", ".rs")

_ASCII_LOWER = str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz")

_COLOR = sys.stdout.isatty()
RED = "\033[0;31m" if _COLOR else ""
GREEN = "\033[0;32m" if _COLOR else ""
YELLOW = "\033[1;33m" if _COLOR else ""
BLUE = "\033[0;34m" if _COLOR else ""
NC = "\033[0m" if _COLOR else ""


def repo_root_from_script() -> Path:
    """Return the repository root for a script under scripts/ci/."""
    return Path(__file__).resolve().parents[2]


def read_source(path: Path) -> str:
    """Read a file without newline translation, as bash `read` sees it.

    `Path.read_text` turns a bare CR into LF, which would split a line that
    bash keeps whole (a CR stays inside its line).
    """
    with path.open(encoding="utf-8", errors="surrogateescape", newline="") as handle:
        return handle.read()


def source_lines(text: str) -> list[str]:
    """Split like bash `while IFS= read -r line || [[ -n "$line" ]]`."""
    if not text:
        return []
    lines = text.split("\n")
    if text.endswith("\n"):
        lines.pop()
    return lines


def numbered_matches(pattern: re.Pattern[str], lines: list[str]) -> list[str]:
    """Return `grep -n` style `<line>:<text>` hits."""
    return [f"{number}:{line}" for number, line in enumerate(lines, start=1) if pattern.search(line)]


_LOADED: dict[Path, ModuleType] = {}
_LOAD_FAILURES: dict[Path, "CheckerLoadError"] = {}


class CheckerLoadError(Exception):
    """A sibling checker could not be imported into this process."""


def load_module(path: Path) -> ModuleType:
    """Import a hyphen-named sibling checker once, to run it in this process.

    A checker that exits or fails while importing raises CheckerLoadError, so a
    `sys.exit(0)` at import time can never end this run as a silent success.
    """
    if path in _LOADED:
        return _LOADED[path]
    if path in _LOAD_FAILURES:
        raise _LOAD_FAILURES[path]
    # A private name, so this never replaces a module a caller imported itself.
    name = "_doc_claims_sibling_" + path.stem.replace("-", "_")
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        _LOAD_FAILURES[path] = CheckerLoadError(f"cannot load {path}")
        raise _LOAD_FAILURES[path]
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    try:
        spec.loader.exec_module(module)
    except (Exception, SystemExit) as error:
        sys.modules.pop(name, None)
        _LOAD_FAILURES[path] = CheckerLoadError(f"cannot load {path}: {error!r}")
        raise _LOAD_FAILURES[path] from error
    _LOADED[path] = module
    return module


def report_load_error(error: CheckerLoadError) -> None:
    """Print a load failure in the checker's error format."""
    print("")
    print(f"{RED}ERROR{NC}: {error}")


def codec_decode_helpers(codec_file: Path) -> set[str]:
    """Return the `decode*` helper names that `src/network/codec.rs` defines."""
    if not codec_file.is_file():
        return set()
    helpers: set[str] = set()
    for line in source_lines(read_source(codec_file)):
        if CODEC_DECODE_HELPER_RE.search(line):
            name = CODEC_DECODE_NAME_RE.match(line)
            if name is not None:
                helpers.add(name.group(1))
    return helpers


def bounded_decode_claims(lines: list[str]) -> list[str]:
    """Return decode_bounded docs that send consumed-length callers to `decode`."""
    claims: list[str] = []
    doc_block = ""
    doc_start = 0
    has_doc = False
    for line_no, line in enumerate(lines, start=1):
        if DOC_LINE_RE.search(line):
            if not has_doc:
                doc_start = line_no
                doc_block = ""
            doc_block += line + "\n"
            has_doc = True
            continue
        if ATTRIBUTE_LINE_RE.search(line):
            continue
        if "fn decode_bounded" in line and "fn decode_bounded_with_consumed" not in line:
            lower_doc = doc_block.translate(_ASCII_LOWER)
            if (
                has_doc
                and "consumed" in lower_doc
                and "length" in lower_doc
                and UNBOUNDED_DECODE_REF_RE.search(doc_block)
                and "decode_bounded_with_consumed" not in doc_block
            ):
                claims.append(
                    f"{doc_start}: decode_bounded docs direct consumed-length callers to unbounded decode"
                )
        doc_block = ""
        doc_start = 0
        has_doc = False
    return claims


class Totals:
    """Issue and coverage counters for the final summary."""

    def __init__(self) -> None:
        self.issues = 0
        self.downcast_files = 0
        self.bounded_decode_files = 0
        self.codec_decode_ref_files = 0


def check_rust_file(path: Path, rel_path: str, helpers: set[str], totals: Totals, verbose: bool) -> None:
    """Run the downcast, bounded-decode, and codec-reference checks on one file."""
    text = read_source(path)
    lines = source_lines(text)

    doc_matches = numbered_matches(DOWNCAST_DOC_RE, lines) if DOWNCAST_WORD_RE.search(text) else []
    if not doc_matches:
        if verbose:
            print(f"  {GREEN}OK{NC}: {rel_path} (no downcast doc claims)")
    else:
        totals.downcast_files += 1
        if verbose:
            print(f"  {YELLOW}Checking{NC}: {rel_path} (has downcast doc claims)")
        infra_matches = numbered_matches(DOWNCAST_INFRA_RE, lines)
        if not infra_matches:
            totals.issues += 1
            print("")
            print(f"{RED}ERROR{NC}: {rel_path}")
            print('  Doc comments mention "downcast" but no downcasting infrastructure found.')
            print(f"  {YELLOW}Doc comment(s):{NC}")
            for match_line in doc_matches:
                print(f"    {match_line}")
            print(f"  {BLUE}Expected one of:{NC} as_any, downcast_ref, downcast_mut, dyn Any, : Any")
            print(f"  {BLUE}Fix:{NC} Either add downcasting support or update the doc comment")
            print("       to accurately describe the actual pattern used.")
        elif verbose:
            print(f"    {GREEN}OK{NC}: downcasting infrastructure found ({len(infra_matches)} occurrence(s))")
            for match_line in infra_matches[:3]:
                print(f"      match: {match_line}")

    claims = bounded_decode_claims(lines) if BOUNDED_DECODE_FN in text else []
    if claims:
        totals.bounded_decode_files += 1
        totals.issues += 1
        print("")
        print(f"{RED}ERROR{NC}: {rel_path}")
        print("  decode_bounded docs mention consumed length but point at unbounded decode.")
        print(f"  {YELLOW}Doc claim(s):{NC}")
        for claim in claims:
            print(f"    {claim}")
        print(f"  {BLUE}Fix:{NC} Reference decode_bounded_with_consumed for bounded consumed-length decoding.")

    ref_lines = numbered_matches(CODEC_DECODE_REF_LINE_RE, lines) if CODEC_DECODE_REF in text else []
    if ref_lines:
        totals.codec_decode_ref_files += 1
        for ref_line in ref_lines:
            ref_lineno, _, ref_text = ref_line.partition(":")
            for helper_name in CODEC_DECODE_REF_RE.findall(ref_text):
                if helper_name in helpers:
                    continue
                totals.issues += 1
                print("")
                print(f"{RED}ERROR{NC}: {rel_path}:{ref_lineno}")
                print(f"  Doc or alloc-bound comment references unknown codec decode helper `{helper_name}`.")
                print(f"  {YELLOW}Comment:{NC} {ref_text}")
                print(
                    f"  {BLUE}Fix:{NC} Reference an existing helper such as decode_bounded_with_consumed, "
                    "or use plain prose if no helper exists."
                )
    elif verbose:
        print(f"  {GREEN}OK{NC}: {rel_path} (no codec::decode_* doc/comment refs)")


def floor_scan_files(project_root: Path) -> list[Path]:
    """Return tracked docs/specs/sources, or a pruned walk outside a work tree."""
    try:
        inside = subprocess.run(  # noqa: S603 - fixed git arguments, no shell
            ["git", "-C", str(project_root), "rev-parse", "--is-inside-work-tree"],  # noqa: S607 - git from PATH, as the bash checker used
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        inside = None  # No git at all: walk the tree, as the bash fallback did.
    if inside is not None and inside.returncode == 0:
        listed = subprocess.run(  # noqa: S603 - fixed git arguments, no shell
            ["git", "-C", str(project_root), "ls-files", "-z", "--", *FLOOR_SCAN_GLOBS],  # noqa: S607 - git from PATH
            capture_output=True,
            text=True,
            check=False,
        )
        relative = [name for name in listed.stdout.split("\0") if name]
        return sorted(project_root / name for name in relative)

    # Like `find ... -prune -o ... -type f`: symlinks are neither followed nor listed.
    found: list[Path] = []
    for directory, subdirectories, files in os.walk(project_root):
        if Path(directory) == project_root:
            subdirectories[:] = [name for name in subdirectories if name not in FLOOR_FALLBACK_PRUNE]
        for name in files:
            path = Path(directory) / name
            if path.suffix in FLOOR_FALLBACK_SUFFIXES and not path.is_symlink():
                found.append(path)
    return sorted(found)


def check_removed_floor_identifiers(project_root: Path) -> bool:
    """Reject unqualified current-production mentions of removed floor identifiers."""
    found = 0
    for path in floor_scan_files(project_root):
        if not path.is_file():
            continue
        text = read_source(path)
        if REMOVED_FLOOR_WORD not in text:
            continue
        rel_path = path.relative_to(project_root).as_posix()
        for hit_line in numbered_matches(REMOVED_FLOOR_RE, source_lines(text)):
            hit_text = hit_line.partition(":")[2]
            if HISTORICAL_QUALIFIER_RE.search(hit_text):
                continue
            if found == 0:
                print("")
                print(f"{RED}ERROR{NC}: removed floor identifier(s) claimed as current production")
            found += 1
            print(f"  {YELLOW}{rel_path}:{hit_line}{NC}")
            print(
                f"    {BLUE}Removed:{NC} peer_pessimistic_floor -> UdpProtocol::round_floor; "
                "Input::pessimistic_floor -> FloorReply::floors"
            )
            print(
                f"    {BLUE}Fix:{NC} use the current identifier, or qualify the mention as historical "
                "(legacy/formerly/removed/pre-S55)."
            )
    if found:
        return False
    print(f"{GREEN}OK{NC}: no removed floor identifiers claimed as current production.")
    return True


def run_sibling_checker(path: Path, name: str, argv: list[str], restore_hint: str) -> bool:
    """Run another checker's `main(argv)` in this process; False on failure."""
    if not path.is_file():
        print("")
        print(f"{RED}ERROR{NC}: missing {name}: {path}")
        print(f"  {BLUE}Fix:{NC} Restore {restore_hint}.")
        return False
    try:
        main: Callable[[list[str]], int] = load_module(path).main
    except (CheckerLoadError, AttributeError) as error:
        report_load_error(CheckerLoadError(f"{name}: {error}"))
        return False
    sys.stdout.flush()
    try:
        status: object = main(argv)
    except SystemExit as exit_request:
        # As a subprocess, `raise SystemExit("message")` printed the message and
        # exited 1; keep that, and keep running the remaining checks.
        status = exit_request.code
        if isinstance(status, str):
            print(status, file=sys.stderr)
            status = 1
    except Exception as error:  # A crashed subprocess also failed only its own check.
        print(f"{name} crashed: {error!r}", file=sys.stderr)
        status = 1
    sys.stdout.flush()
    return status in (0, None)


def main(argv: list[str] | None = None) -> int:
    """Run every doc-claim check and return the process exit code."""
    parser = argparse.ArgumentParser(
        description="Checks doc comments and test names for misleading semantic claims."
    )
    parser.add_argument("--verbose", action="store_true", help="Show all files checked")
    args = parser.parse_args(argv)

    project_root = repo_root_from_script()
    print("==========================================")
    print(" Doc Comment Accuracy Check")
    print("==========================================")
    print("")

    semantic_checker = project_root / "scripts" / "hooks" / "check-rust-semantic-claims.py"
    protocol_checker = project_root / "scripts" / "docs" / "check-protocol-version-claims.py"
    helpers = codec_decode_helpers(project_root / "src" / "network" / "codec.rs")
    totals = Totals()

    # The semantic checker owns the Rust file scope, as `--list-files` did for
    # the bash script. A missing checker is reported below.
    rust_files: list[Path] = []
    if semantic_checker.is_file():
        try:
            semantic = load_module(semantic_checker)
            collect: Callable[[Path, list[str]], list[Path]] = semantic.collect_rust_files
            rust_files = collect(semantic.repo_root_from_script(), [])
        except CheckerLoadError:
            # Reported and counted once, when the semantic check itself runs.
            pass
        except AttributeError as error:
            report_load_error(CheckerLoadError(f"semantic claim checker: {error}"))
            totals.issues += 1
        except Exception as error:  # A failed file listing fails only this scan, as in bash.
            report_load_error(CheckerLoadError(f"cannot list Rust files: {error!r}"))
            totals.issues += 1
    for path in rust_files:
        if path.is_file():
            rel_path = path.relative_to(project_root).as_posix()
            check_rust_file(path, rel_path, helpers, totals, args.verbose)

    print("")
    if not check_removed_floor_identifiers(project_root):
        totals.issues += 1

    print("")
    if not run_sibling_checker(
        protocol_checker,
        "protocol-version claim checker",
        ["--repo-root", str(project_root)],
        "scripts/docs/check-protocol-version-claims.py",
    ):
        totals.issues += 1

    print("")
    if not run_sibling_checker(
        semantic_checker,
        "semantic claim checker",
        [],
        "scripts/hooks/check-rust-semantic-claims.py",
    ):
        totals.issues += 1

    print("")
    if totals.issues == 0:
        print(f"{GREEN}SUCCESS: No misleading doc claims found.{NC}")
        if totals.downcast_files:
            print(f"  ({totals.downcast_files} file(s) with downcast references verified)")
        if totals.bounded_decode_files:
            print(f"  ({totals.bounded_decode_files} file(s) with bounded decode claims verified)")
        if totals.codec_decode_ref_files:
            print(f"  ({totals.codec_decode_ref_files} file(s) with codec::decode_* references verified)")
        return 0

    print(f"{RED}FAILED: {totals.issues} misleading doc claim(s) detected.{NC}")
    print("")
    print("Doc comments and allocation-bound comments should accurately describe safety-sensitive APIs.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
