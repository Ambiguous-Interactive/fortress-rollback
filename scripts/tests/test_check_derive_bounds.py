#!/usr/bin/env python3
"""Tests for scripts/ci/check-derive-bounds.py.

The checker is a port of the former `check-derive-bounds.sh` (#889). These
tests pin the rules the bash script applied, including its windows and its
handling of an unterminated last line, so the port cannot drift from them
unnoticed.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
CHECKER_SOURCE = REPO_ROOT / "scripts" / "ci" / "check-derive-bounds.py"

RED = "\x1b[0;31m"
GREEN = "\x1b[0;32m"
YELLOW = "\x1b[1;33m"
BLUE = "\x1b[0;34m"
NC = "\x1b[0m"


def _run(tmp_path: Path, files: dict[str, str], *args: str) -> tuple[int, list[str]]:
    """Run a copy of the checker over `files` placed under a temp `src/`."""
    repo = tmp_path / "repo"
    checker = repo / "scripts" / "ci" / CHECKER_SOURCE.name
    checker.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(CHECKER_SOURCE, checker)
    for rel_path, content in files.items():
        path = repo / "src" / rel_path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content.encode("utf-8"))
    result = subprocess.run(
        [sys.executable, str(checker), *args],
        cwd=repo,
        capture_output=True,
        check=False,
    )
    assert result.stderr == b""
    # The checker passes source bytes through, so a cut can split a character.
    return result.returncode, result.stdout.decode("utf-8", "surrogateescape").splitlines()


def test_flags_a_public_generic_type_whose_bounds_lack_eq(tmp_path: Path) -> None:
    returncode, lines = _run(
        tmp_path,
        {
            "wrapper.rs": (
                "#[derive(Clone, Debug, PartialEq, Eq)]\n"
                "    pub struct Wrapper<T> {\n"
                "    value: T,\n"
                "}\n"
            )
        },
    )

    assert returncode == 1
    assert lines[4:10] == [
        "",
        f"{RED}ERROR{NC}: src/wrapper.rs:1",
        f"  Type {YELLOW}Wrapper{NC} derives Eq but its generic bounds don't require Eq.",
        f"  {BLUE}Derive line:{NC} #[derive(Clone, Debug, PartialEq, Eq)]",
        f"  {BLUE}Type line:{NC}  pub struct Wrapper<T> {{",
        f"  {BLUE}Analyzed bounds:{NC}  pub struct Wrapper<T> {{ value: T, }} ",
    ]
    assert f"{RED}FAILED: 1 type(s) have overly-strict derive bounds.{NC}" in lines


def test_partial_eq_alone_is_not_an_eq_derive(tmp_path: Path) -> None:
    returncode, lines = _run(
        tmp_path,
        {"partial.rs": "#[derive(PartialEq, EqLike)]\npub struct Partial<T> {\n    v: T,\n}\n"},
        "--verbose",
    )

    assert returncode == 0
    assert lines[-1] == f"{GREEN}SUCCESS: No overly-strict derive bounds found.{NC}"
    assert not any("partial.rs" in line for line in lines)


def test_partial_eq_is_removed_before_the_token_search(tmp_path: Path) -> None:
    # The script deleted every `PartialEq` and then looked for a standalone
    # `Eq`, so the deletion can expose one: `PartialEqEq` reads as `Eq`.
    returncode, lines = _run(
        tmp_path, {"joined.rs": "#[derive(PartialEqEq)]\npub struct Joined<T> {\n}\n"}
    )

    assert returncode == 1
    assert f"{RED}ERROR{NC}: src/joined.rs:1" in lines


@pytest.mark.parametrize(
    ("definition", "reason"),
    [
        ("pub struct Bounded<T: Clone + Eq> {\n    v: T,\n}\n", "inline generic bound"),
        ("pub struct Bounded<T>\nwhere\n    T: Eq,\n{\n    v: T,\n}\n", "where-clause bound"),
        ("pub struct Bounded<C: Config> {\n    v: C,\n}\n", "Config trait bound"),
    ],
)
def test_each_eq_bound_form_passes(tmp_path: Path, definition: str, reason: str) -> None:
    returncode, lines = _run(
        tmp_path, {"bounded.rs": "#[derive(PartialEq, Eq)]\n" + definition}, "--verbose"
    )

    assert returncode == 0
    assert f"  {GREEN}OK{NC}: src/bounded.rs:1 Bounded (Eq bound present via {reason})" in lines
    assert lines[-1] == "  (1 public generic type(s) with Eq checked)"


def test_suppression_comment_skips_the_derive(tmp_path: Path) -> None:
    returncode, lines = _run(
        tmp_path,
        {"ok.rs": "#[derive(\n    Eq, // derive-bounds:ok\n)]\npub struct Allowed<T> {\n}\n"},
        "--verbose",
    )

    assert returncode == 0
    assert f"  {GREEN}SKIP{NC}: src/ok.rs:1 (suppressed via derive-bounds:ok)" in lines


@pytest.mark.parametrize(
    "type_line",
    ["pub(crate) struct Hidden<T> {", "struct Private<T> {", "pub struct Plain {"],
)
def test_only_public_generic_types_are_checked(tmp_path: Path, type_line: str) -> None:
    returncode, lines = _run(
        tmp_path, {"skip.rs": f"#[derive(Eq)]\n{type_line}\n}}\n"}, "--verbose"
    )

    assert returncode == 0
    assert f"  {GREEN}SKIP{NC}: src/skip.rs:1 (not a public generic type)" in lines


def test_a_multi_line_derive_is_joined_and_windows_start_after_it(tmp_path: Path) -> None:
    # The type sits 5 lines after the derive's closing line: inside the window
    # only because the window starts there, not at the `#[derive(` line.
    source = "#[derive(\n    Clone,\n    Eq,\n)]\n" + "// gap\n" * 4 + "pub enum Choice<A> {\n}\n"
    returncode, lines = _run(tmp_path, {"multi.rs": source})

    assert returncode == 1
    assert f"{RED}ERROR{NC}: src/multi.rs:1" in lines
    assert f"  {BLUE}Derive line:{NC} #[derive(     Clone,     Eq, )]" in lines


@pytest.mark.parametrize(("gap", "checked"), [(4, True), (5, False)])
def test_the_type_must_start_within_five_lines(tmp_path: Path, gap: int, checked: bool) -> None:
    source = "#[derive(Eq)]\n" + "// gap\n" * gap + "pub struct Late<T> {\n}\n"
    returncode, lines = _run(tmp_path, {"late.rs": source}, "--verbose")

    assert returncode == (1 if checked else 0)
    skipped = f"  {GREEN}SKIP{NC}: src/late.rs:1 (not a public generic type)" in lines
    assert skipped is not checked


@pytest.mark.parametrize(("gap", "bounded"), [(13, True), (14, False)])
def test_bounds_come_from_fifteen_lines_after_the_derive(
    tmp_path: Path, gap: int, bounded: bool
) -> None:
    source = (
        "#[derive(Eq)]\npub struct Far<T>\n" + "// gap\n" * gap + "where T: Eq,\n{\n}\n"
    )
    returncode, _lines = _run(tmp_path, {"far.rs": source})

    assert returncode == (0 if bounded else 1)


def test_a_type_on_an_unterminated_last_line_is_checked(tmp_path: Path) -> None:
    # `wc -l` does not count the last line, so both windows end before it; sed
    # still printed that line for a range whose end precedes its start.
    returncode, lines = _run(tmp_path, {"tail.rs": "#[derive(Eq)]\npub struct Tail<T> {"})

    assert returncode == 1
    assert f"{RED}ERROR{NC}: src/tail.rs:1" in lines


@pytest.mark.parametrize(("final_newline", "flagged"), [(False, True), (True, False)])
def test_a_derive_closed_only_on_an_unterminated_last_line_stays_open(
    tmp_path: Path, final_newline: bool, flagged: bool
) -> None:
    # The join stops at the `wc -l` count. Without a final newline the closing
    # `)` is never reached, so the derive ends on its own line and the type
    # below it is checked; with one, the derive ends after the type.
    source = "#[derive(Clone, Eq,\npub struct Open<T> {\n    value: T\n} // )"
    returncode, _lines = _run(
        tmp_path, {"open.rs": source + ("\n" if final_newline else "")}
    )

    assert returncode == (1 if flagged else 0)


def test_files_are_reported_in_byte_order(tmp_path: Path) -> None:
    # Byte order compares whole paths, so `x-z.rs` < `x.rs` < `x/y.rs`; sorting
    # by path parts would put `x/y.rs` first.
    bad = "#[derive(Eq)]\npub struct Bad<T> {\n}\n"
    names = ["a.rs", "B.rs", "_x.rs", "sub/m.rs", "x.rs", "x/y.rs", "x-z.rs"]
    returncode, lines = _run(tmp_path, dict.fromkeys(names, bad))

    assert returncode == 1
    errors = [line for line in lines if line.startswith(f"{RED}ERROR")]
    assert errors == [
        f"{RED}ERROR{NC}: src/B.rs:1",
        f"{RED}ERROR{NC}: src/_x.rs:1",
        f"{RED}ERROR{NC}: src/a.rs:1",
        f"{RED}ERROR{NC}: src/sub/m.rs:1",
        f"{RED}ERROR{NC}: src/x-z.rs:1",
        f"{RED}ERROR{NC}: src/x.rs:1",
        f"{RED}ERROR{NC}: src/x/y.rs:1",
    ]


@pytest.mark.parametrize(
    ("source", "flagged"),
    [
        # `Eq` inside a longer word is not an Eq derive.
        ("#[derive(NotEq)]\npub struct Word<T> {\n}\n", False),
        # `Config2` is not the `Config` trait, so the bound does not count.
        ("#[derive(Eq)]\npub struct Cfg<C: Config2> {\n}\n", True),
        # `nowhere` is not a `where` clause, so the `Eq` beside it does not count.
        ("#[derive(Eq)]\npub struct Note<T> {\n    // nowhere Eq\n}\n", True),
    ],
)
def test_tokens_need_word_boundaries(tmp_path: Path, source: str, flagged: bool) -> None:
    returncode, _lines = _run(tmp_path, {"word.rs": source})

    assert returncode == (1 if flagged else 0)


def test_analyzed_bounds_are_cut_at_200_bytes(tmp_path: Path) -> None:
    # 25 ASCII bytes lead the squeezed block, so byte 200 falls inside the
    # 88th two-byte `é`: the cut counts bytes, not characters.
    source = "#[derive(Eq)]\npub struct Long<T> {\n    // x" + "é" * 120 + "\n}\n"
    returncode, lines = _run(tmp_path, {"long.rs": source})

    assert returncode == 1
    prefix = f"  {BLUE}Analyzed bounds:{NC} "
    analyzed = next(line for line in lines if line.startswith(prefix))
    shown = analyzed[len(prefix) :].encode("utf-8", "surrogateescape")
    assert shown == b"pub struct Long<T> { // x" + "é".encode() * 87 + b"\xc3"


def test_unreadable_entries_fail_on_their_own_count(tmp_path: Path) -> None:
    # The bash script stopped with an error here; the port reports each entry,
    # including a directory named like a Rust file, and keeps going.
    returncode, _lines = _run(tmp_path, {"good.rs": "pub struct Fine;\n"})
    src = tmp_path / "repo" / "src"
    (src / "broken.rs").symlink_to(src / "missing.rs")
    (src / "folder.rs").mkdir()
    checker = tmp_path / "repo" / "scripts" / "ci" / CHECKER_SOURCE.name
    result = subprocess.run(
        [sys.executable, str(checker)], cwd=tmp_path / "repo", capture_output=True, check=False
    )
    lines = result.stdout.decode("utf-8", "surrogateescape").splitlines()

    assert returncode == 0
    assert result.returncode == 1
    assert [line for line in lines if line.startswith(f"{RED}ERROR")] == [
        f"{RED}ERROR{NC}: src/broken.rs: cannot read: No such file or directory",
        f"{RED}ERROR{NC}: src/folder.rs: cannot read: Is a directory",
    ]
    assert lines[-1] == f"{RED}FAILED: 2 Rust source entry(ies) could not be read.{NC}"
    assert not any("type(s) have overly-strict" in line for line in lines)


def test_a_tree_without_sources_passes(tmp_path: Path) -> None:
    returncode, lines = _run(tmp_path, {})

    assert returncode == 0
    assert lines[-1] == f"{GREEN}SUCCESS: No overly-strict derive bounds found.{NC}"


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
    returncode, lines = _run(tmp_path, {}, *args)

    assert returncode == expected_code
    assert lines[0].startswith(first_line)
