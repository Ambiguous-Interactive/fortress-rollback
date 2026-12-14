#!/usr/bin/env python3
"""Unit tests for scripts/hooks/check-no-tracing-macros.py (#1065).

The clippy `disallowed-macros` ban covers the tracing level macros only; these
lock in the source check that closes the rest of the gap: any tracing macro
invocation, a `use` of a tracing macro, `extern crate tracing`, a crate rename
and `#[instrument]`, in `src/`, where only the `src/telemetry.rs` sink may call
`tracing::event!`.
"""
from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

import pytest

SCRIPTS_DIR = Path(__file__).parent.parent
HOOK_PATH = SCRIPTS_DIR / "hooks" / "check-no-tracing-macros.py"
REPO_ROOT = SCRIPTS_DIR.parent

spec = importlib.util.spec_from_file_location("check_no_tracing_macros", HOOK_PATH)
assert spec is not None and spec.loader is not None
hook = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = hook
spec.loader.exec_module(hook)


def _lines(source: str) -> list[int]:
    return [line for line, _ in hook.find_violations(source)]


@pytest.mark.parametrize(
    "source",
    [
        'tracing::event!(tracing::Level::TRACE, "x");',
        'tracing :: event ! (Level::DEBUG, "x");',
        'let _span = ::tracing::span!(Level::INFO, "s");',
        'let _span = tracing::info_span!("s");',
        "if tracing::enabled!(Level::TRACE) {}",
        'tracing::warn!("level macros are clippy-banned, and flagged here too");',
        'crate::tracing::event!(Level::TRACE, "x");',
        "super::tracing::span!(Level::INFO, \"s\");",
        "$crate::__private::tracing::event!(Level::TRACE);",
        "tracing::r#event!(Level::TRACE);",
        "r#tracing::event!(Level::TRACE);",
    ],
)
def test_a_tracing_macro_path_is_flagged(source: str) -> None:
    assert _lines(f"fn f() {{\n    {source}\n}}\n") == [2]


@pytest.mark.parametrize(
    "source",
    [
        "#[instrument]\nfn f() {}\n",
        "#[tracing::instrument(skip(self))]\nfn f() {}\n",
        '#[cfg_attr(feature = "x", tracing::instrument)]\nfn f() {}\n',
    ],
)
def test_an_instrument_attribute_is_flagged(source: str) -> None:
    assert _lines(source) == [1]


@pytest.mark.parametrize(
    "source",
    [
        "use tracing::event;",
        "use tracing::{Level, event};",
        "use tracing::{\n    Level,\n    span as make_span,\n};",
        "use ::tracing::trace_span;",
        "use tracing::*;",
        "use tracing::{self as t, Level};",
        "use tracing as t;",
        "#[macro_use] extern crate tracing;",
        "extern crate tracing as t;",
        "use {tracing::event, std::fmt};",
        "use crate::tracing::event;",
        "use r#tracing::r#event;",
        "pub(crate) use tracing::{Level, info_span as span_for};",
    ],
)
def test_an_import_that_reaches_a_macro_is_flagged(source: str) -> None:
    assert _lines(source + "\n") == [1]


@pytest.mark.parametrize(
    "source",
    [
        "use tracing::{Event, Level, Subscriber};",
        "use tracing::field::{Field, Visit};",
        "use tracing::span::{Attributes, Id};",
        "use tracing::{Level as Severity, Subscriber};",
        "use tracing::field::{debug, display};",
        "use tracing::span::{self as spans};",
        "use tracing::field::*;",
        "use {tracing::Level, std::fmt::Debug};",
        "use tracing::{self, Level};",
        "fn f(level: tracing::Level) -> bool { tracing::Level::WARN != level }",
        "let result = tracing::subscriber::with_default(subscriber, f);",
        "impl tracing::Subscriber for Capture {}",
        "fn id() -> tracing::span::Id { tracing::span::Id::from_u64(1) }",
        "use tracing_subscriber::prelude::*;",
        "let event = my_tracing::event!(x);",
    ],
)
def test_tracing_types_and_other_crates_are_allowed(source: str) -> None:
    assert _lines(source + "\n") == []


@pytest.mark.parametrize(
    "source",
    [
        "// tracing::event!(Level::TRACE);\n",
        "/// Uses `tracing::event!` and `#[instrument]`.\n",
        "//! use tracing::event;\n",
        "/* outer /* tracing::span!() */ still a comment: tracing::event!() */\n",
        'let s = "tracing::event!(Level::TRACE) #[instrument]";\n',
        'let s = r#"tracing::span!("x")"#;\n',
        'let s = b"use tracing::event;";\n',
    ],
)
def test_comments_and_strings_are_ignored(source: str) -> None:
    assert _lines(source) == []


def test_a_quote_char_literal_does_not_hide_a_later_call() -> None:
    source = "let q = '\"';\ntracing::event!(Level::TRACE, \"x\");\n"
    assert _lines(source) == [2]


def test_a_hex_escape_char_literal_does_not_hide_a_later_call() -> None:
    source = "let a = ['\\x41','\"'];\nfn f() { tracing::event!(Level::TRACE, x); }\n"
    assert _lines(source) == [2]


def test_a_lifetime_does_not_hide_a_later_call() -> None:
    source = "fn f<'a>(x: &'a str) {\n    tracing::event!(Level::TRACE, x);\n}\n"
    assert _lines(source) == [2]


def test_every_finding_reports_its_line() -> None:
    source = (
        "use tracing::event;\n"
        "\n"
        "#[instrument]\n"
        "fn f() {\n"
        '    tracing::span!(Level::INFO, "s");\n'
        "}\n"
    )
    assert _lines(source) == [1, 3, 5]


def test_only_src_rust_files_are_selected(tmp_path: Path) -> None:
    for relative in (
        "src/lib.rs",
        "src/sessions/p2p_session.rs",
        "src/telemetry.rs",
        "tests/common/test_utils.rs",
        "src/notes.md",
    ):
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("", encoding="utf-8")

    selected = hook.select_paths([], tmp_path)
    assert [p.relative_to(tmp_path).as_posix() for p in selected] == [
        "src/lib.rs",
        "src/sessions/p2p_session.rs",
        "src/telemetry.rs",
    ]

    explicit = hook.select_paths(
        [
            str(tmp_path / "src/telemetry.rs"),
            str(tmp_path / "tests/common/test_utils.rs"),
            str(tmp_path / "src/lib.rs"),
        ],
        tmp_path,
    )
    assert [p.relative_to(tmp_path).as_posix() for p in explicit] == [
        "src/telemetry.rs",
        "src/lib.rs",
    ]


def test_the_sink_may_call_tracing_event_and_nothing_else() -> None:
    sink = (REPO_ROOT / "src" / "telemetry.rs").read_text(encoding="utf-8")
    assert hook.find_violations(sink), "the sink calls tracing::event!"
    assert hook.check_text("src/telemetry.rs", sink) == []

    source = (
        'tracing::event!(Level::WARN, "x");\n'
        'let _s = tracing::span!(Level::INFO, "s");\n'
        "#[instrument]\nfn f() {}\n"
    )
    assert [line for line, _ in hook.check_text("src/telemetry.rs", source)] == [2, 3]
    assert [line for line, _ in hook.check_text("src/lib.rs", source)] == [1, 2, 3]


def test_main_reports_findings_and_fails(tmp_path: Path) -> None:
    source = tmp_path / "src" / "lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text('fn f() {\n    tracing::event!(Level::TRACE, "x");\n}\n', encoding="utf-8")

    result = subprocess.run(
        [sys.executable, str(HOOK_PATH), str(source)],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 1
    assert "src/lib.rs:2:" in result.stderr
    assert "tracing::event!" in result.stderr


def test_a_run_outside_the_repository_root_fails(tmp_path: Path) -> None:
    result = subprocess.run(
        [sys.executable, str(HOOK_PATH)],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 2
    assert "repository root" in result.stderr


def test_the_repository_src_tree_passes() -> None:
    result = subprocess.run(
        [sys.executable, str(HOOK_PATH)],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr
