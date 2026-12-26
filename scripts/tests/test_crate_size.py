#!/usr/bin/env python3
"""Tests for the crate size report and the proof that only comments changed."""

from __future__ import annotations

import importlib.util
import io
import subprocess
import sys
import tarfile
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "dev" / "crate_size.py"
SPEC = importlib.util.spec_from_file_location("crate_size", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
SIZE = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = SIZE
SPEC.loader.exec_module(SIZE)


@pytest.mark.parametrize(
    ("old", "new"),
    [
        ("let a = 1; // why\n", "let a = 1;\n"),
        ("/// Docs.\n//! Inner.\nfn f() {}", "fn f() {}"),
        ("a /* x /* nested */ \" ' */ + b", "a + b"),
        ("f(a,\n    b)", "f(a, b)"),
        ("a// quote \" here\n+ b", "a + b"),
        ("fn f<'a>(x: &'a str) {} // 'a", "fn f<'a>(x: &'a str) {}"),
    ],
)
def test_comments_and_whitespace_do_not_count(old: str, new: str) -> None:
    assert SIZE.first_difference(old, new) is None


@pytest.mark.parametrize(
    ("old", "new"),
    [
        ("a + b", "a - b"),
        ("f(a)", "f(a);"),
        ("ab", "a b"),
        ("a && b", "a & & b"),
        ("x -= 1", "x - = 1"),
        ("0..=9", "0.. = 9"),
        # What looks like a comment inside a string or a char is code.
        ('"http://a"', '"http://b"'),
        ('"a // b"', '"a "'),
        (r'"\" // x"', r'"\" // y"'),
        ('r#"a " // b"#', 'r#"a " // c"#'),
        ('br"\\" // x', 'br"\\" + x'),
        ('cr#"a " // b"#', 'cr#"a " // c"#'),
        ("('\"', a) // \"", "('\"', b) // \""),
        (r"'\'' // x", r"'\'' + x"),
        ('"a  b"', '"a b"'),
        ("r#fn", "r#in"),
        # A macro can tell one token from several.
        ("m!(r#foo)", "m!(r # foo)"),
        ("m!(+*)", "m!(+ *)"),
        ("m!(<-)", "m!(< -)"),
        ('m!("x"tag)', 'm!("x" tag)'),
        ('m!(r#"x"#tag)', 'm!(r#"x"# tag)'),
        ("m!('x'tag)", "m!('x' tag)"),
        ("m!(1.0)", "m!(1 . 0)"),
        ("m!(1.)", "m!(1 .)"),
        ("m!(1.5e-3)", "m!(1.5e - 3)"),
        ("0..9", "0. .9"),
        # Commenting code out changes the code.
        ("a();\nb();", "a();\n// b();"),
    ],
)
def test_every_code_change_counts(old: str, new: str) -> None:
    assert SIZE.first_difference(old, new) is not None
    assert SIZE.first_difference(old, old) is None


@pytest.mark.parametrize("source", ["/* open", "/* /* */", '"open', 'r#"open"'])
def test_unterminated_text_is_an_error(source: str) -> None:
    with pytest.raises(SIZE.LexError):
        SIZE.split(source)


def test_comments_keep_their_text() -> None:
    tokens, comments = SIZE.split("//! A\nx /* b */ // c")
    assert tokens == ["x"]
    assert comments == ["//! A", "/* b */", "// c"]


def test_every_source_file_splits_without_loss() -> None:
    for path in sorted((REPO_ROOT / "src").rglob("*.rs")):
        source = path.read_text(encoding="utf-8")
        tokens, comments = SIZE.split(source)
        kept = sum(map(len, tokens)) + sum(map(len, comments))
        code_space = len(source) - kept
        assert 0 <= code_space <= sum(char.isspace() for char in source), path


def test_same_tokens_command_reports_the_changed_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    old, same, changed = (tmp_path / name for name in ("old.rs", "same.rs", "new.rs"))
    old.write_text("f(1); // why\n", encoding="utf-8")
    same.write_text("f(1);\n", encoding="utf-8")
    changed.write_text("f(2);\n", encoding="utf-8")

    assert SIZE.main(["same-tokens", str(old), str(same)]) == 0
    assert "same code tokens" in capsys.readouterr().out
    assert SIZE.main(["same-tokens", str(old), str(changed)]) == 1
    assert "token 2" in capsys.readouterr().out
    assert SIZE.main(["same-tokens", str(old), str(tmp_path / "missing.rs")]) == 2
    with pytest.raises(SystemExit):
        SIZE.main(["same-tokens", str(old)])


def test_same_tokens_with_a_base_refuses_added_and_deleted_files(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    def git(*args: str) -> None:
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        subprocess.run(
            ["git", *identity, "-c", "commit.gpgsign=false", *args],
            cwd=tmp_path,
            check=True,
            capture_output=True,
        )

    monkeypatch.setattr(SIZE, "REPO_ROOT", tmp_path)
    git("init", "-q")
    (tmp_path / "a.rs").write_text("f(); // why\n", encoding="utf-8")
    (tmp_path / "b.rs").write_text("g();\n", encoding="utf-8")
    (tmp_path / "\u00e9\r1.rs").write_text("i(); // why\n", encoding="utf-8")
    git("add", ".")
    git("commit", "-q", "--no-verify", "-m", "x")
    check = ["same-tokens", "--base", "HEAD"]

    assert SIZE.main(check) == 2, "nothing changed, so nothing is proved"
    (tmp_path / "a.rs").write_text("f();\n", encoding="utf-8")
    (tmp_path / "\u00e9\r1.rs").write_text("i();\n", encoding="utf-8")
    assert SIZE.main(check) == 0
    assert "\u00e9\r1.rs: same" in capsys.readouterr().out
    (tmp_path / "a.rs").write_bytes(b"\xff")
    assert SIZE.main(check) == 2, "not UTF-8"
    (tmp_path / "a.rs").write_text("f();\n", encoding="utf-8")
    (tmp_path / "new.rs").write_text("h();\n", encoding="utf-8")
    capsys.readouterr()
    assert SIZE.main(check) == 2
    assert "new.rs" in capsys.readouterr().err
    git("add", "new.rs")
    assert SIZE.main(check) == 2
    git("rm", "-q", "--cached", "new.rs")
    (tmp_path / "new.rs").unlink()
    (tmp_path / "b.rs").unlink()
    assert SIZE.main(check) == 2
    assert "b.rs" in capsys.readouterr().err


def _archive(files: dict[str, str]) -> bytes:
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as crate:
        for name, text in files.items():
            data = text.encode("utf-8")
            member = tarfile.TarInfo(f"demo-1.0.0/{name}")
            member.size = len(data)
            crate.addfile(member, io.BytesIO(data))
    return buffer.getvalue()


def test_measure_counts_shipped_files_and_their_comment_bytes() -> None:
    archive = _archive(
        {"src/lib.rs": "// é\nfn f() {}\n", "src/a.rs": "fn g() {}\n", "README.md": "// x"}
    )
    size = SIZE.measure_archive(archive)
    assert size.packed == len(archive)
    assert size.files == 3
    assert size.unpacked == len("// é\nfn f() {}\nfn g() {}\n// x".encode())
    assert size.comments == {"src/lib.rs": len("// é".encode()), "src/a.rs": 0}


def test_report_lists_the_most_commented_files_and_the_change(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    now = SIZE.CrateSize(1_000, 3_000, 2, {"src/a.rs": 5, "src/b.rs": 70})
    before = SIZE.CrateSize(1_200, 3_100, 1, {"src/b.rs": 90})
    monkeypatch.setattr(SIZE, "pack", lambda root: now)
    monkeypatch.setattr(SIZE, "pack_revision", lambda revision: before)

    assert SIZE.main(["report", "--base", "main", "--top", "1"]) == 0
    assert capsys.readouterr().out.splitlines() == [
        "packed_bytes=1,000  (was 1,200, -200)",
        "unpacked_bytes=3,000  (was 3,100, -100)",
        "files=2  (was 1, +1)",
        "comment_bytes=75  (was 90, -15)",
        "  src/b.rs=70  (was 90, -20)",
    ]
    assert SIZE.main(["report"]) == 0
    assert "was" not in capsys.readouterr().out
