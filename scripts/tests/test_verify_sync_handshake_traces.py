#!/usr/bin/env python3
"""Tests for the fail-closed SyncHandshakeV1 NDJSON trace wrapper."""

from __future__ import annotations

import copy
import importlib.util
import json
import sys
from types import SimpleNamespace
from pathlib import Path

import pytest


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "verification" / "verify-sync-handshake-traces.py"
SPEC = ROOT / "specs" / "tla" / "SyncHandshakeV1Trace.tla"
BASE_SPEC = ROOT / "specs" / "tla" / "SyncHandshakeV1.tla"

module_spec = importlib.util.spec_from_file_location("verify_sync_handshake_traces", SCRIPT)
assert module_spec is not None and module_spec.loader is not None
trace_verifier = importlib.util.module_from_spec(module_spec)
sys.modules[module_spec.name] = trace_verifier
module_spec.loader.exec_module(trace_verifier)


@pytest.fixture(autouse=True)
def isolated_tla_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """Point ``run_tlc``'s generated modules at a temporary directory.

    ``run_tlc`` writes ``GeneratedSyncTrace_*`` into ``TLA_DIR``; the real
    ``specs/tla`` would race the TLA config check in another worker (#1129).
    """
    module_dir = tmp_path / "generated-tla"
    module_dir.mkdir()
    monkeypatch.setattr(trace_verifier, "TLA_DIR", module_dir)
    return module_dir


def _load_default_cases() -> list[trace_verifier.TraceCase]:
    return [
        trace_verifier.load_trace(path)
        for path in sorted(trace_verifier.DEFAULT_TRACE_DIR.glob("*.ndjson"))
    ]


def test_default_traces_are_strict_and_mutation_is_single_field() -> None:
    cases = _load_default_cases()
    assert {case.name for case in cases} == {
        "matching",
        "mismatch",
        "timeout",
        "duplicate-reply-decrement",
    }

    by_filename = {case.path.name: case for case in cases}
    baseline = by_filename["matching.ndjson"]
    mutation = trace_verifier.materialize_mutation(
        by_filename["duplicate-reply-decrement.ndjson"], by_filename
    )

    expected = copy.deepcopy(list(baseline.rows))
    expected[9]["updates"]["syncRemaining"]["p1"] = 0
    assert list(mutation.rows) == expected
    assert baseline.rows[9]["updates"]["syncRemaining"]["p1"] == 1


def test_matching_trace_exercises_fresh_c_and_genuine_duplicate_before_both_sync() -> None:
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    states = trace_verifier.expand_trace_states(matching)
    duplication = matching.rows[5]
    duplicate = matching.rows[9]
    assert duplication["action"] == "DuplicateMessage"
    assert states[5]["network"][0] == states[5]["network"][2]
    assert duplicate["action"] == "HandleSyncReply"
    assert duplicate["updates"]["acceptedTokens"]["p1"] == [1]
    assert duplicate["updates"]["syncRemaining"]["p1"] == 1
    assert states[7]["nextToken"]["p1"] == 4
    assert [message["token"] for message in states[8]["network"]] == [2, 1, 3]
    assert states[10]["acceptedTokens"]["p1"] == [1, 3]
    assert [message["token"] for message in states[10]["network"]] == [2]
    assert states[11]["acceptedTokens"]["p1"] == [1, 3]
    assert matching.rows[-1]["updates"]["phase"] == {
        "p1": "Synced",
        "p2": "Synced",
    }


@pytest.mark.parametrize(
    "schema",
    [True, False, 1.0, "1", None],
    ids=["bool-true", "bool-false", "float", "string", "null"],
)
def test_schema_rejects_non_integer_json_types(tmp_path: Path, schema: object) -> None:
    path = tmp_path / "bad-schema.ndjson"
    path.write_text(
        json.dumps(
            {
                "schema": schema,
                "trace": "bad-schema",
                "expect": "accept",
                "description": "bad",
            }
        )
        + "\n",
        encoding="utf-8",
    )

    with pytest.raises(trace_verifier.TraceError, match="schema must equal 1"):
        trace_verifier.load_trace(path)


MATCHING_TRACE = ROOT / "specs" / "tla" / "traces" / "sync-handshake-v1" / "matching.ndjson"
UNHASHABLE_VALUES = ([], {})
UNHASHABLE_IDS = ("list", "object")
UNHASHABLE_POSITIONS = (
    ("expect", "expect must be 'accept' or 'reject'"),
    ("phase", r"phase\.p1 must be one of"),
    ("learnedFrom", r"learnedFrom\.p1 must be one of"),
    ("reasonField", r"reasonField\.p1 must be one of"),
    ("action", "unknown action"),
    ("network[].kind", r"network\[0\]\.kind is invalid"),
    ("network[].from", r"network\[0\] endpoints must be p1 or p2"),
    ("network[].to", r"network\[0\] endpoints must be p1 or p2"),
    ("mutation.variable", "peer-mapped variable"),
    ("mutation.peer", "mutation.peer must be p1 or p2"),
    ("row.peer", "peer must be p1 or p2"),
)


def _trace_with_unhashable_scalar(
    position: str, value: object
) -> tuple[dict[str, object], list[dict[str, object]]]:
    lines = MATCHING_TRACE.read_text(encoding="utf-8").splitlines()
    header = json.loads(lines[0])
    rows = [json.loads(line) for line in lines[1:]]
    if position == "expect":
        header["expect"] = value
    elif position in {"phase", "learnedFrom", "reasonField"}:
        rows[0]["state"][position]["p1"] = value
    elif position == "action":
        rows[1]["action"] = value
    elif position == "network[].kind":
        rows[1]["updates"]["network"][0]["kind"] = value
    elif position == "network[].from":
        rows[1]["updates"]["network"][0]["from"] = value
    elif position == "network[].to":
        rows[1]["updates"]["network"][0]["to"] = value
    elif position == "row.peer":
        rows[1]["peer"] = value
    elif position == "mutation.variable":
        header.update(
            {
                "expect": "reject",
                "derived_from": "matching.ndjson",
                "mutation": {
                    "step": 9,
                    "variable": value,
                    "peer": "p1",
                    "from": 1,
                    "to": 0,
                },
            }
        )
        rows = []
    elif position == "mutation.peer":
        header.update(
            {
                "expect": "reject",
                "derived_from": "matching.ndjson",
                "mutation": {
                    "step": 9,
                    "variable": "syncRemaining",
                    "peer": value,
                    "from": 1,
                    "to": 0,
                },
            }
        )
        rows = []
    else:
        raise AssertionError(f"unknown schema position {position!r}")
    return header, rows


def _write_ndjson(
    path: Path, header: dict[str, object], rows: list[dict[str, object]]
) -> None:
    records = [header, *rows]
    path.write_text(
        "\n".join(json.dumps(record) for record in records) + "\n", encoding="utf-8"
    )


@pytest.mark.parametrize("value", UNHASHABLE_VALUES, ids=UNHASHABLE_IDS)
@pytest.mark.parametrize(
    ("position", "message"),
    UNHASHABLE_POSITIONS,
    ids=[position for position, _ in UNHASHABLE_POSITIONS],
)
def test_unhashable_scalar_schema_values_fail_closed(
    tmp_path: Path, position: str, message: str, value: object
) -> None:
    header, rows = _trace_with_unhashable_scalar(position, value)
    path = tmp_path / "unhashable.ndjson"
    _write_ndjson(path, header, rows)

    with pytest.raises(trace_verifier.TraceError, match=message):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize(
    "position",
    [position for position, _ in UNHASHABLE_POSITIONS],
    ids=[position for position, _ in UNHASHABLE_POSITIONS],
)
def test_main_reports_unhashable_schema_values_without_a_traceback(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], position: str
) -> None:
    header, rows = _trace_with_unhashable_scalar(position, [])
    path = tmp_path / "unhashable.ndjson"
    _write_ndjson(path, header, rows)
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")

    assert trace_verifier.main(["--jar", str(jar), str(path)]) == 1

    captured = capsys.readouterr()
    assert "error:" in captured.err
    assert "Traceback" not in captured.err
    assert "TypeError" not in captured.err


def test_unknown_header_key_fails_closed(tmp_path: Path) -> None:
    path = tmp_path / "bad.ndjson"
    path.write_text(
        json.dumps(
            {
                "schema": 1,
                "trace": "bad",
                "expect": "accept",
                "description": "bad",
                "ignored": True,
            }
        )
        + "\n",
        encoding="utf-8",
    )
    with pytest.raises(trace_verifier.TraceError, match="unknown header keys"):
        trace_verifier.load_trace(path)


def test_blank_ndjson_line_fails_closed(tmp_path: Path) -> None:
    path = tmp_path / "blank.ndjson"
    path.write_text(
        '{"schema":1,"trace":"blank","expect":"accept","description":"bad"}\n\n',
        encoding="utf-8",
    )
    with pytest.raises(trace_verifier.TraceError, match="blank lines are not allowed"):
        trace_verifier.load_trace(path)


DEEP_NESTING = "[" * 100_000 + "]" * 100_000
SYNC_HEADER = (
    b'{"schema": 1, "trace": "parser-limit", "expect": "accept", '
    b'"description": "test"}\n'
)


def _write_raw_row(path: Path, row: bytes) -> None:
    path.write_bytes(SYNC_HEADER + row + b"\n")


def _digit_limit_enforced() -> bool:
    """Whether this interpreter rejects integers over the conversion digit limit."""
    return sys.version_info >= (3, 11) and sys.get_int_max_str_digits() > 0


def _integer_over_the_digit_limit_row() -> bytes:
    """One row whose integer literal exceeds this interpreter's active digit limit."""
    digits = "9" * (sys.get_int_max_str_digits() + 1)
    return ('{"step": 0, "v": ' + digits + "}").encode()


def _parser_limit_row(kind: str) -> bytes:
    if kind == "digit-limit":
        return _integer_over_the_digit_limit_row()
    if kind == "deep-nesting":
        return ('{"step": 0, "v": ' + DEEP_NESTING + "}").encode()
    if kind == "non-utf8":
        return b'{"step": 0, "v": "\xff\xfe"}'
    raise AssertionError(f"unknown parser-limit shape {kind!r}")


def test_load_trace_rejects_an_integer_over_the_digit_limit(tmp_path: Path) -> None:
    if not _digit_limit_enforced():
        pytest.skip("the interpreter's int-conversion digit limit is disabled")
    path = tmp_path / "parser-limit.ndjson"
    _write_raw_row(path, _integer_over_the_digit_limit_row())
    with pytest.raises(trace_verifier.TraceError, match="Exceeds the limit"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_deeply_nested_json(tmp_path: Path) -> None:
    path = tmp_path / "parser-limit.ndjson"
    _write_raw_row(path, ('{"step": 0, "v": ' + DEEP_NESTING + "}").encode())
    with pytest.raises(trace_verifier.TraceError, match="nesting too deep"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_non_utf8_input(tmp_path: Path) -> None:
    path = tmp_path / "parser-limit.ndjson"
    _write_raw_row(path, b'{"step": 0, "v": "\xff\xfe"}')
    with pytest.raises(trace_verifier.TraceError, match="unable to read trace"):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize(
    ("kind", "message"),
    [
        pytest.param(
            "digit-limit",
            "Exceeds the limit",
            marks=pytest.mark.skipif(
                not _digit_limit_enforced(),
                reason="the interpreter's int-conversion digit limit is disabled",
            ),
        ),
        pytest.param("deep-nesting", "nesting too deep"),
        pytest.param("non-utf8", "unable to read trace"),
    ],
)
def test_main_reports_parser_limit_failures_without_a_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    kind: str,
    message: str,
) -> None:
    path = tmp_path / "parser-limit.ndjson"
    _write_raw_row(path, _parser_limit_row(kind))
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")

    assert trace_verifier.main(["--jar", str(jar), str(path)]) == 1

    captured = capsys.readouterr()
    assert "error:" in captured.err
    assert message in captured.err
    assert "Traceback" not in captured.err


def test_reject_trace_cannot_supply_hidden_rows(tmp_path: Path) -> None:
    header = {
        "schema": 1,
        "trace": "bad-mutation",
        "expect": "reject",
        "description": "bad",
        "derived_from": "matching.ndjson",
        "mutation": {
            "step": 9,
            "variable": "syncRemaining",
            "peer": "p1",
            "from": 1,
            "to": 0,
        },
    }
    path = tmp_path / "bad-mutation.ndjson"
    path.write_text(
        json.dumps(header) + "\n" + json.dumps({"step": 0}) + "\n",
        encoding="utf-8",
    )
    with pytest.raises(trace_verifier.TraceError, match="must derive all rows"):
        trace_verifier.load_trace(path)


def test_wrong_mutation_source_value_fails_closed(tmp_path: Path) -> None:
    header = {
        "schema": 1,
        "trace": "wrong-source",
        "expect": "reject",
        "description": "bad",
        "derived_from": "matching.ndjson",
        "mutation": {
            "step": 9,
            "variable": "syncRemaining",
            "peer": "p1",
            "from": 2,
            "to": 0,
        },
    }
    path = tmp_path / "wrong-source.ndjson"
    path.write_text(json.dumps(header) + "\n", encoding="utf-8")
    mutation = trace_verifier.load_trace(path)
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    with pytest.raises(trace_verifier.TraceError, match="mutation.from"):
        trace_verifier.materialize_mutation(
            mutation, {"matching.ndjson": matching, path.name: mutation}
        )


def test_mutation_must_target_a_peer_mapped_variable(tmp_path: Path) -> None:
    header = {
        "schema": 1,
        "trace": "network-mutation",
        "expect": "reject",
        "description": "bad",
        "derived_from": "matching.ndjson",
        "mutation": {
            "step": 9,
            "variable": "network",
            "peer": "p1",
            "from": [],
            "to": [],
        },
    }
    path = tmp_path / "network-mutation.ndjson"
    path.write_text(json.dumps(header) + "\n", encoding="utf-8")
    with pytest.raises(trace_verifier.TraceError, match="peer-mapped variable"):
        trace_verifier.load_trace(path)


def test_mutation_must_change_its_target(tmp_path: Path) -> None:
    header = {
        "schema": 1,
        "trace": "identity-mutation",
        "expect": "reject",
        "description": "bad",
        "derived_from": "matching.ndjson",
        "mutation": {
            "step": 9,
            "variable": "syncRemaining",
            "peer": "p1",
            "from": 1,
            "to": 1,
        },
    }
    path = tmp_path / "identity-mutation.ndjson"
    path.write_text(json.dumps(header) + "\n", encoding="utf-8")
    with pytest.raises(trace_verifier.TraceError, match="must differ"):
        trace_verifier.load_trace(path)


def test_trace_spec_invokes_base_actions_and_requires_consumption() -> None:
    source = SPEC.read_text(encoding="utf-8")
    for action in trace_verifier.ACTION_UPDATES:
        assert f'{action}(row.peer)' in source
    for variable in trace_verifier.INITIAL_VARIABLES:
        assert f"{variable}' = row.{variable}" in source
    assert "WF_traceVars(TraceStep)" in source
    assert "EventuallyTraceConsumed == <> (traceIndex = Len(TRACE))" in source


def test_request_identity_namespace_is_bounded_and_independent() -> None:
    source = BASE_SPEC.read_text(encoding="utf-8")
    config = trace_verifier.render_config()
    assert "REQUEST_ID_COUNT > NUM_SYNC_PACKETS" in source
    assert "RequestIds == 1..REQUEST_ID_COUNT" in source
    assert "NextToken(token) == token + 1" in source
    assert "nextToken[p] \\in RequestIds" in source
    assert "CONSTANT REQUEST_ID_COUNT = 3" in config
    assert "CONSTANT NUM_SYNC_PACKETS = 2" in config


def test_missing_tla_jar_is_a_hard_error(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    result = trace_verifier.main(["--jar", str(tmp_path / "missing.jar")])
    assert result == 2
    assert "TLA+ tools jar not found" in capsys.readouterr().err


def test_runtime_trace_producer_failure_is_a_hard_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=101,
            stdout="runtime producer stdout\n",
            stderr="runtime producer stderr\n",
        ),
    )

    with pytest.raises(trace_verifier.TraceError, match="producer failed.*exit 101"):
        trace_verifier.generate_runtime_traces(tmp_path)


def test_runtime_trace_producer_requires_complete_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    (tmp_path / "runtime-matching.ndjson").write_text("incomplete\n", encoding="utf-8")
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(returncode=0, stdout="", stderr=""),
    )

    with pytest.raises(trace_verifier.TraceError, match="producer manifest mismatch"):
        trace_verifier.generate_runtime_traces(tmp_path)


def test_default_gate_requires_complete_canonical_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    trace_dir = tmp_path / "traces"
    trace_dir.mkdir()
    matching_source = trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    (trace_dir / "matching.ndjson").write_text(
        matching_source.read_text(encoding="utf-8"), encoding="utf-8"
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")
    monkeypatch.setattr(trace_verifier, "DEFAULT_TRACE_DIR", trace_dir)
    monkeypatch.setattr(
        trace_verifier,
        "run_tlc",
        lambda *args, **kwargs: pytest.fail("TLC must not run with an incomplete manifest"),
    )

    assert trace_verifier.main(["--jar", str(jar)]) == 1
    assert "default trace manifest mismatch" in capsys.readouterr().err


@pytest.mark.parametrize("target", ["mismatch.ndjson", "timeout.ndjson"])
def test_default_manifest_rejects_renamed_matching_scenarios(target: str) -> None:
    cases = _load_default_cases()
    by_filename = {case.path.name: case for case in cases}
    matching = by_filename["matching.ndjson"]
    original = by_filename[target]
    replacement = trace_verifier.TraceCase(
        path=original.path,
        header=original.header,
        rows=matching.rows,
    )
    replaced_cases = [replacement if case.path.name == target else case for case in cases]

    with pytest.raises(trace_verifier.TraceError, match="default (mismatch|timeout) trace"):
        trace_verifier.validate_default_manifest(replaced_cases)


def test_partial_tlc_completion_fails_closed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")

    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=0,
            stdout=(
                "Model checking completed. No error has been found.\n"
                "5 states generated, 4 distinct states found, 1 states left on queue.\n"
            ),
            stderr="",
        ),
    )

    with pytest.raises(trace_verifier.TraceError, match="expected TLC acceptance"):
        trace_verifier.run_tlc(matching, jar, timeout_seconds=1, verbose=False)


def test_accept_rejects_unrelated_tlc_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=0,
            stdout=(
                "Error: unrelated TLC diagnostic\n"
                "Model checking completed. No error has been found.\n"
                "5 states generated, 4 distinct states found, 0 states left on queue.\n"
            ),
            stderr="",
        ),
    )

    with pytest.raises(trace_verifier.TraceError, match="expected TLC acceptance"):
        trace_verifier.run_tlc(matching, jar, timeout_seconds=1, verbose=False)


def test_reject_allows_only_exact_counterexample_errors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cases = _load_default_cases()
    by_filename = {case.path.name: case for case in cases}
    mutation = trace_verifier.materialize_mutation(
        by_filename["duplicate-reply-decrement.ndjson"], by_filename
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=13,
            stdout=(
                "Error: Temporal property EventuallyTraceConsumed was violated.\n"
                "Error: The following behavior constitutes a counter-example:\n"
                "Error: unrelated TLC diagnostic\n"
                "8 states generated, 8 distinct states found, 0 states left on queue.\n"
            ),
            stderr="",
        ),
    )

    with pytest.raises(trace_verifier.TraceError, match="expected only"):
        trace_verifier.run_tlc(mutation, jar, timeout_seconds=1, verbose=False)


@pytest.mark.parametrize(
    ("stdout", "stderr"),
    [
        (
            "Model checking completed. No error has been found.\n"
            "0 states generated, 0 distinct states found, 0 states left on queue.\n",
            "",
        ),
        (
            "Model checking completed. No error has been found.\n"
            "5 states generated, 4 distinct states found, 0 states left on queue.",
            "Error: hidden stderr diagnostic\n",
        ),
        (
            "Not a verdict: Model checking completed. No error has been found.\n"
            "5 states generated, 4 distinct states found, 0 states left on queue.\n",
            "",
        ),
        (
            "Model checking completed. No error has been found.\n"
            "Model checking completed. No error has been found.\n"
            "5 states generated, 4 distinct states found, 0 states left on queue.\n",
            "",
        ),
        (
            "Model checking completed. No error has been found.\n"
            "5 states generated, 4 distinct states found, 0 states left on queue.\n"
            "5 states generated, 4 distinct states found, 0 states left on queue.\n",
            "",
        ),
    ],
)
def test_accept_requires_one_exact_positive_completion(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    stdout: str,
    stderr: str,
) -> None:
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=0,
            stdout=stdout,
            stderr=stderr,
        ),
    )

    with pytest.raises(trace_verifier.TraceError, match="expected TLC acceptance"):
        trace_verifier.run_tlc(matching, jar, timeout_seconds=1, verbose=False)


def test_run_tlc_writes_and_removes_its_module_only_under_tla_dir(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, isolated_tla_dir: Path
) -> None:
    matching = trace_verifier.load_trace(
        trace_verifier.DEFAULT_TRACE_DIR / "matching.ndjson"
    )
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"stub")
    seen: list[tuple[Path, Path, bool]] = []

    def fake_run(command: list[str], **kwargs: object) -> SimpleNamespace:
        module = Path(command[-1])
        written = module.is_file() and module.with_suffix(".cfg").is_file()
        seen.append((module, Path(str(kwargs["cwd"])), written))
        return SimpleNamespace(
            returncode=0,
            stdout=(
                "Model checking completed. No error has been found.\n"
                "5 states generated, 4 distinct states found, 0 states left on queue.\n"
            ),
            stderr="",
        )

    monkeypatch.setattr(trace_verifier.subprocess, "run", fake_run)

    trace_verifier.run_tlc(matching, jar, timeout_seconds=1, verbose=False)

    [(module, cwd, written)] = seen
    assert module.parent == isolated_tla_dir
    assert module.name.startswith("GeneratedSyncTrace_Matching_")
    assert cwd == isolated_tla_dir
    assert written, "TLC must see the generated module and its config"
    assert list(isolated_tla_dir.iterdir()) == [], "run_tlc must remove its files"
