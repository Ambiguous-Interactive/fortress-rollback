#!/usr/bin/env python3
"""Fail-closed tests for the coordinated-drop trace wrapper."""

from __future__ import annotations

import importlib.util
import json
import lzma
import sys
import zipfile
import zlib
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

ROOT = Path(__file__).parent.parent.parent
SCRIPT = ROOT / "scripts" / "verification" / "verify-coordinated-drop-traces.py"
spec = importlib.util.spec_from_file_location("verify_coordinated_drop_traces", SCRIPT)
assert spec is not None
assert spec.loader is not None
trace_verifier = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = trace_verifier
spec.loader.exec_module(trace_verifier)


@pytest.fixture(autouse=True)
def isolated_tla_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """Point ``run_tlc``'s generated modules at a temporary directory.

    ``run_tlc`` writes ``GeneratedCoordinatedDrop_*`` into ``TLA_DIR``; the
    real ``specs/tla`` would race the TLA config check in another worker
    (#1129).
    """
    module_dir = tmp_path / "generated-tla"
    module_dir.mkdir()
    monkeypatch.setattr(trace_verifier, "TLA_DIR", module_dir)
    return module_dir


def _state(**overrides: object) -> dict[str, object]:
    state: dict[str, object] = {
        "active": False,
        "phase": None,
        "localParticipant": 0,
        "authority": 0,
        "quorum": 2,
        "participantCount": 3,
        "targetCount": 1,
        "cut": None,
        "digest": None,
        "counted": [False, False, False, False],
        "provisional": [False, False, False, False],
        "committed": False,
        "frozen": [False, False, False, False],
    }
    state.update(overrides)
    return state


def _operation() -> dict[str, int]:
    return {
        "coordinator": 0,
        "coordinatorGeneration": 0,
        "sequence": 1,
        "targetSetDigest": 11,
        "participantSetDigest": 22,
        "terminalEpoch": 0,
    }


def _case(rows: list[dict[str, Any]]) -> Any:
    return trace_verifier.TraceCase(
        path=Path("runtime-drop-p1.ndjson"),
        header={
            "schema": 1,
            "trace": "runtime-drop-p1",
            "expect": "accept",
            "description": "test",
        },
        rows=tuple(rows),
    )


def _write_stub_jar(path: Path) -> None:
    """Write a minimal TLA-tools ZIP so the jar guard accepts it."""
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(
            "META-INF/MANIFEST.MF",
            "Manifest-Version: 1.0\nMain-Class: tlc2.TLC\n",
        )
        archive.writestr("tlc2/TLC.class", b"\xca\xfe\xba\xbe")


def _write_trace(path: Path, rows: list[dict[str, Any]]) -> None:
    header = {
        "schema": 1,
        "trace": "runtime-drop-p1",
        "expect": "accept",
        "description": "test",
    }
    encoded = [json.dumps(header)]
    for index, row in enumerate(rows):
        encoded.append(json.dumps({"step": index, **row}))
    path.write_text("\n".join(encoded) + "\n", encoding="utf-8")


def test_manifest_requires_the_merged_runtime_trace() -> None:
    case = _case([])
    with pytest.raises(trace_verifier.TraceError, match="manifest mismatch"):
        trace_verifier.validate_runtime_traces({"runtime-drop-p1.ndjson": case})


def test_load_trace_rejects_unknown_state_key(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(
        path,
        [
            {
                "action": {"kind": "PrepareAdmitted", "operation": _operation(),
                           "participants": 3, "targets": 1},
                "state": {**_state(), "extra": True},
            }
        ],
    )
    with pytest.raises(trace_verifier.TraceError, match="state keys"):
        trace_verifier.load_trace(path)


def _write_one_row(path: Path, **state: object) -> None:
    _write_trace(
        path,
        [
            {
                "action": {
                    "kind": "PrepareAdmitted",
                    "operation": _operation(),
                    "participants": 3,
                    "targets": 1,
                },
                "state": _state(**state),
            }
        ],
    )


def test_load_trace_rejects_a_null_frozen_state(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, frozen=None)
    with pytest.raises(trace_verifier.TraceError, match="frozen must be a list"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_short_counted_state(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, counted=[True, False])
    with pytest.raises(trace_verifier.TraceError, match="counted must be a list"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_non_boolean_provisional_state(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, provisional=[False, 1, False, False])
    with pytest.raises(trace_verifier.TraceError, match="provisional must be a list"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_non_integer_local_participant(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, localParticipant="0")
    with pytest.raises(
        trace_verifier.TraceError, match="localParticipant must be an integer"
    ):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_an_unknown_phase(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, phase="Committed!")
    with pytest.raises(trace_verifier.TraceError, match="phase must be null or one of"):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize("value", [[], {}], ids=["list", "object"])
def test_load_trace_rejects_unhashable_phase_values(
    tmp_path: Path, value: object
) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, phase=value)
    with pytest.raises(trace_verifier.TraceError, match="phase must be null or one of"):
        trace_verifier.load_trace(path)

    _write_trace(
        path,
        [
            {
                "action": {"kind": "PhaseChanged", "phase": value},
                "state": _state(),
            }
        ],
    )
    with pytest.raises(trace_verifier.TraceError, match="phase must be one of"):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize("value", [[], {}], ids=["list", "object"])
def test_phase_guard_does_not_depend_on_the_container_type(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, value: object
) -> None:
    """Promoting PHASES from a tuple to a set must not reintroduce TypeError.

    Tuple membership is safe by accident: it compares without hashing. The
    shared guard is what keeps an unhashable phase fail-closed once the
    container hashes its operands.
    """
    monkeypatch.setattr(trace_verifier, "PHASES", set(trace_verifier.PHASES))

    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, phase=value)
    with pytest.raises(trace_verifier.TraceError, match="phase must be null or one of"):
        trace_verifier.load_trace(path)

    _write_trace(
        path,
        [
            {
                "action": {"kind": "PhaseChanged", "phase": value},
                "state": _state(),
            }
        ],
    )
    with pytest.raises(trace_verifier.TraceError, match="phase must be one of"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_negative_digest(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, digest=-1)
    with pytest.raises(trace_verifier.TraceError, match="digest must be null or a u64"):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize(
    ("field", "value", "message"),
    [
        ("active", "false", "active must be a boolean"),
        ("committed", 0, "committed must be a boolean"),
        ("authority", 3, "authority must be an integer"),
        ("quorum", 4, "quorum must be an integer"),
        ("participantCount", -1, "participantCount must be an integer"),
        ("targetCount", 2**16, "targetCount must be an integer"),
        ("cut", -1, "cut must be an integer"),
    ],
)
def test_load_trace_rejects_a_malformed_scalar(
    tmp_path: Path, field: str, value: object, message: str
) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_one_row(path, **{field: value})
    with pytest.raises(trace_verifier.TraceError, match=message):
        trace_verifier.load_trace(path)


def test_main_reports_a_malformed_trace_without_a_traceback(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    trace_dir = tmp_path / "traces"
    trace_dir.mkdir()
    _write_one_row(trace_dir / "runtime-drop.ndjson", frozen=None)
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "verify-coordinated-drop-traces.py",
            "--no-produce",
            "--trace-dir",
            str(trace_dir),
            "--jar",
            str(jar),
        ],
    )
    assert trace_verifier.main() == 1
    captured = capsys.readouterr()
    assert "frozen must be a list" in captured.err
    assert "Traceback" not in captured.err


HUGGING_INTEGER = "9" * 5000
DEEP_NESTING = "[" * 10_000 + "]" * 10_000


def _write_raw_row(path: Path, row: str) -> None:
    header = json.dumps(
        {
            "schema": 1,
            "trace": "runtime-drop-p1",
            "expect": "accept",
            "description": "test",
        }
    )
    path.write_text(f"{header}\n{row}\n", encoding="utf-8")


def _prepare_row(operation: str) -> str:
    return (
        '{"step": 0, "action": {"kind": "PrepareAdmitted", "operation": '
        + operation
        + ', "participants": 3, "targets": 1}, "state": '
        + json.dumps(_state())
        + "}"
    )


def _huge_integer_operation() -> str:
    return '{"coordinator": ' + HUGGING_INTEGER + "}"


def _digit_limit_enforced() -> bool:
    """Whether this interpreter rejects integers over the conversion digit limit."""
    return sys.version_info >= (3, 11) and sys.get_int_max_str_digits() > 0


def test_load_trace_rejects_an_integer_over_the_digit_limit(
    tmp_path: Path,
) -> None:
    if not _digit_limit_enforced():
        pytest.skip("the interpreter's int-conversion digit limit is disabled")
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_raw_row(path, _prepare_row(_huge_integer_operation()))
    with pytest.raises(trace_verifier.TraceError, match="Exceeds the limit"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_deeply_nested_json(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_raw_row(path, _prepare_row(DEEP_NESTING))
    with pytest.raises(trace_verifier.TraceError, match="nesting too deep"):
        trace_verifier.load_trace(path)


@pytest.mark.parametrize(
    ("operation", "message"),
    [
        pytest.param(
            _huge_integer_operation(),
            "Exceeds the limit",
            id="digit-limit",
            marks=pytest.mark.skipif(
                not _digit_limit_enforced(),
                reason="the interpreter's int-conversion digit limit is disabled",
            ),
        ),
        pytest.param(DEEP_NESTING, "nesting too deep", id="deep-nesting"),
    ],
)
def test_main_reports_parser_limit_failures_without_a_traceback(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    operation: str,
    message: str,
) -> None:
    trace_dir = tmp_path / "traces"
    trace_dir.mkdir()
    _write_raw_row(trace_dir / "runtime-drop.ndjson", _prepare_row(operation))
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "verify-coordinated-drop-traces.py",
            "--no-produce",
            "--trace-dir",
            str(trace_dir),
            "--jar",
            str(jar),
        ],
    )
    assert trace_verifier.main() == 1
    captured = capsys.readouterr()
    assert "error:" in captured.err
    assert message in captured.err
    assert "Traceback" not in captured.err


def test_normalize_rejects_provisional_after_lock() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {"kind": "PrepareAdmitted", "operation": _operation(),
                       "participants": 3, "targets": 1},
            "state": _state(active=True, phase="Inventory", localParticipant=1),
        },
        {
            "action": {"kind": "PhaseChanged", "phase": "Ready"},
            "state": _state(active=True, phase="Ready"),
        },
        {
            "action": {"kind": "CutSelected", "cut": 3},
            "state": _state(active=True, phase="Ready", cut=3),
        },
        {
            "action": {"kind": "DigestLocked", "cut": 3, "digest": 7},
            "state": _state(active=True, phase="Ready", cut=3, digest=7),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
            ),
        },
        {
            "action": {
                "kind": "ReadyProvisional",
                "participant": 2,
                "cut": 3,
                "digest": 7,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
            ),
        },
    ]
    with pytest.raises(
        trace_verifier.TraceError, match="provisional event after a locked digest"
    ):
        trace_verifier.normalize(_case(rows), {7: 0})


def test_render_module_uses_the_real_ready_actions() -> None:
    rows = [
        {"action": "Init", "state": trace_verifier.initial_model()},
        {"action": "MarkReady", "peer": 0, "state": trace_verifier.initial_model()},
        {"action": "DeliverReady", "peer": 1, "to": 0,
         "state": trace_verifier.initial_model()},
    ]
    rendered = trace_verifier.render_module("Generated", rows)
    assert "EXTENDS CoordinatedDropTrace" in rendered
    assert 'action |-> "MarkReady"' in rendered
    assert 'action |-> "DeliverReady"' in rendered
    assert "peer |-> 1" in rendered
    assert "to |-> 0" in rendered


def test_run_tlc_fails_on_exit_code_drift(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=0,
            stdout="Model checking completed. No error has been found.",
            stderr="",
        ),
    )
    rows = [{"action": "Init", "state": trace_verifier.initial_model()}]
    with pytest.raises(trace_verifier.TraceError, match="expected exit 13"):
        trace_verifier.run_tlc(
            "drift", rows, Path("missing.jar"), "AuthorityLocked", 1, False
        )


def test_run_tlc_fails_on_a_stall_index_drift(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=13,
            stdout=(
                "Error: Temporal property EventuallyTraceConsumed was violated.\n"
                "/\\ traceIndex = 7\n"
            ),
            stderr="",
        ),
    )
    rows = [{"action": "Init", "state": trace_verifier.initial_model()}]
    with pytest.raises(
        trace_verifier.TraceError, match="expected the trace to stall"
    ):
        trace_verifier.run_tlc(
            "stall",
            rows,
            Path("missing.jar"),
            "AuthorityLocked",
            1,
            False,
            expected_stall=9,
        )


def test_run_tlc_fails_on_a_parse_error_even_with_the_property_line(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        trace_verifier.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(
            returncode=13,
            stdout=(
                "Parsing or semantic analysis failed.\n"
                "Error: Temporal property EventuallyTraceConsumed was violated."
            ),
            stderr="",
        ),
    )
    rows = [{"action": "Init", "state": trace_verifier.initial_model()}]
    with pytest.raises(trace_verifier.TraceError, match="TLC tool/parse failure"):
        trace_verifier.run_tlc(
            "parse", rows, Path("missing.jar"), "AuthorityLocked", 1, False
        )


def test_normalize_rejects_participant_commit_without_authority_certificate() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=1),
        },
        {
            "action": {"kind": "PhaseChanged", "phase": "Ready"},
            "state": _state(active=True, phase="Ready", localParticipant=1),
        },
        {
            "action": {"kind": "CutSelected", "cut": 3},
            "state": _state(active=True, phase="Ready", cut=3, localParticipant=1),
        },
        {
            "action": {"kind": "DigestLocked", "cut": 3, "digest": 7},
            "state": _state(
                active=True, phase="Ready", cut=3, digest=7, localParticipant=1
            ),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
            ),
        },
        {
            "action": {"kind": "CommitApplied", "cut": 3, "digest": 7},
            "state": _state(
                active=True,
                phase="Committed",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
                committed=True,
            ),
        },
    ]
    with pytest.raises(
        trace_verifier.TraceError,
        match="participant commit without an observed authority certificate",
    ):
        trace_verifier.normalize(_case(rows), {7: 0})


def test_normalize_rejects_a_counted_ready_without_a_lock() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=0),
        },
        {
            "action": {"kind": "CutSelected", "cut": 3},
            "state": _state(active=True, phase="Ready", cut=3, localParticipant=0),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
            ),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                localParticipant=0,
                counted=[False, True, False, False],
            ),
        },
    ]
    with pytest.raises(
        trace_verifier.TraceError, match="counted Ready without a locked digest"
    ):
        trace_verifier.normalize(_case(rows), {7: 0})


def test_normalize_uses_promotion_for_a_provisional_that_counts() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=0),
        },
        {
            "action": {"kind": "PhaseChanged", "phase": "Ready"},
            "state": _state(active=True, phase="Ready", localParticipant=0),
        },
        {
            "action": {"kind": "CutSelected", "cut": 3},
            "state": _state(active=True, phase="Ready", cut=3, localParticipant=0),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=1,
                counted=[False, True, False, False],
            ),
        },
        {
            "action": {
                "kind": "ReadyProvisional",
                "participant": 1,
                "cut": 3,
                "digest": 7,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                localParticipant=0,
                provisional=[False, True, False, False],
            ),
        },
        {
            "action": {"kind": "DigestLocked", "cut": 3, "digest": 7},
            "state": _state(
                active=True, phase="Ready", cut=3, digest=7, localParticipant=0,
                provisional=[False, True, False, False],
            ),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 0,
                "cut": 3,
                "digest": 7,
                "authority": True,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=0,
                counted=[True, False, False, False],
                provisional=[False, True, False, False],
            ),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(
                active=True,
                phase="Ready",
                cut=3,
                digest=7,
                localParticipant=0,
                counted=[True, True, False, False],
            ),
        },
    ]
    normalized = trace_verifier.normalize(_case(rows), {7: 0})
    actions = [row["action"] for row in normalized]
    assert "PromoteProvisional" in actions
    promote_index = actions.index("PromoteProvisional")
    assert all(
        row["action"] != "SendReady" or row.get("to") != 0
        for row in normalized[promote_index:]
    )


def test_validate_runtime_traces_rejects_inconsistent_prepare_metadata() -> None:
    def prepare(sequence: int, local: int) -> dict[str, Any]:
        operation = _operation()
        operation["sequence"] = sequence
        return {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": operation,
                "participants": 3,
                "targets": 1,
            },
            "state": _state(
                active=True,
                phase="Inventory",
                localParticipant=local,
                participantCount=3,
                targetCount=1,
            ),
        }

    case = _case([prepare(1, 0), prepare(2, 1)])
    with pytest.raises(
        trace_verifier.TraceError, match="disagree on operation identity"
    ):
        trace_verifier.validate_runtime_traces({"runtime-drop.ndjson": case})


def test_collect_digest_map_rejects_a_non_integer_digest() -> None:
    case = _case([{"action": {"kind": "PrepareAdmitted"}, "state": _state(digest=[])}])
    with pytest.raises(trace_verifier.TraceError, match="digest must be null or a u64"):
        trace_verifier.collect_digest_map({"runtime-drop.ndjson": case})


def test_local_digests_follow_each_reporters_recorded_ready() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 8,
                "authority": False,
            },
            "state": _state(active=True, phase="Ready"),
        }
    ]
    local = trace_verifier.local_digest_map(_case(rows), {7: 0, 8: 1})
    assert local[0] == 0
    assert local[1] == 1


def test_normalize_rejects_a_conflicting_duplicate_ready_digest() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=0),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 7,
                "authority": False,
            },
            "state": _state(active=True, phase="Ready", localParticipant=0),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 1,
                "cut": 3,
                "digest": 8,
                "authority": False,
            },
            "state": _state(active=True, phase="Ready", localParticipant=0),
        },
    ]
    with pytest.raises(trace_verifier.TraceError, match="conflicting"):
        trace_verifier.normalize(_case(rows), {7: 0, 8: 1})


def test_normalize_rejects_a_projection_mismatch() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=0),
        },
        {
            "action": {
                "kind": "ReadyCounted",
                "participant": 0,
                "cut": 3,
                "digest": 7,
                "authority": True,
            },
            "state": _state(
                active=True,
                phase="Ready",
                localParticipant=0,
                counted=[True, False, True, False],
            ),
        },
    ]
    with pytest.raises(trace_verifier.TraceError, match="counted projection mismatch"):
        trace_verifier.normalize(_case(rows), {7: 0})


def _row(session: int, action: dict[str, Any], **state: object) -> dict[str, Any]:
    return {"session": session, "action": action, "state": _state(**state)}


def _prepare_action() -> dict[str, Any]:
    return {
        "kind": "PrepareAdmitted",
        "operation": _operation(),
        "participants": 3,
        "targets": 1,
    }


def test_normalize_clears_the_producing_sessions_committed_projection() -> None:
    counted_both = [True, True, False, False]
    counted_one = [True, False, False, False]
    rows = [
        _row(1, _prepare_action(), active=True, phase="Inventory", localParticipant=1),
        _row(
            1,
            {"kind": "PhaseChanged", "phase": "Ready"},
            active=True,
            phase="Ready",
            localParticipant=1,
        ),
        _row(
            1,
            {"kind": "CutSelected", "cut": 3},
            active=True,
            phase="Ready",
            cut=3,
            localParticipant=1,
        ),
        _row(
            1,
            {"kind": "DigestLocked", "cut": 3, "digest": 7},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=1,
        ),
        _row(
            0,
            {"kind": "ReadyCounted", "participant": 0, "cut": 3,
             "digest": 7, "authority": True},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=counted_one,
        ),
        _row(
            1,
            {"kind": "ReadyCounted", "participant": 1, "cut": 3,
             "digest": 7, "authority": False},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=1,
            counted=[False, True, False, False],
        ),
        _row(
            0,
            {"kind": "ReadyCounted", "participant": 1, "cut": 3,
             "digest": 7, "authority": False},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=counted_both,
        ),
        _row(
            1,
            {"kind": "ReadyCounted", "participant": 0, "cut": 3,
             "digest": 7, "authority": True},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=1,
            counted=counted_both,
        ),
        _row(
            0,
            {"kind": "PhaseChanged", "phase": "Committed"},
            active=True,
            phase="Committed",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=counted_both,
        ),
        _row(
            0,
            {"kind": "CommitApplied", "cut": 3, "digest": 7},
            active=True,
            phase="Committed",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=counted_both,
            committed=True,
        ),
        _row(
            1,
            {"kind": "CommitApplied", "cut": 3, "digest": 7},
            active=True,
            phase="Committed",
            cut=3,
            digest=7,
            localParticipant=1,
            counted=counted_both,
            committed=True,
        ),
        _row(
            1,
            {"kind": "TargetFrozen", "handle": 3, "cut": 3},
            active=True,
            phase="Committed",
            cut=3,
            digest=7,
            localParticipant=1,
            counted=counted_both,
            committed=True,
            frozen=[False, False, False, True],
        ),
        _row(1, {"kind": "AttemptCleared"}, frozen=[False, False, False, True]),
    ]

    normalized = trace_verifier.normalize(_case(rows), {7: 0})

    assert normalized[-1]["action"] == "AttemptCleared"
    state = normalized[-1]["state"]
    assert state["committed"][1] is None
    assert state["committed"][0] == 0
    assert state["cutDigest"][1] is None
    assert state["transcript"][1] == {p: None for p in trace_verifier.PARTICIPANTS}
    assert state["provisional"][1] == {p: None for p in trace_verifier.PARTICIPANTS}
    assert state["frozen"] == [3]


def test_normalize_rejects_a_clear_without_a_producing_session() -> None:
    rows = [{"action": {"kind": "AttemptCleared"}, "state": _state()}]
    with pytest.raises(
        trace_verifier.TraceError, match="must carry its producing session"
    ):
        trace_verifier.normalize(_case(rows), {})


def test_derive_uncommitted_clear_mutation_drops_the_accept() -> None:
    rows = [
        {"action": "Init", "state": {"committed": {0: 0, 1: None, 2: None}}},
        {
            "action": "Accept",
            "peer": 1,
            "state": {"committed": {0: 0, 1: 0, 2: None}},
        },
        {
            "action": "TargetFrozen",
            "peer": 1,
            "state": {"committed": {0: 0, 1: 0, 2: None}},
        },
        {
            "action": "PhaseChanged",
            "peer": 1,
            "state": {"committed": {0: 0, 1: 0, 2: None}},
        },
        {
            "action": "AttemptCleared",
            "peer": 1,
            "state": {"committed": {0: 0, 1: None, 2: None}},
        },
    ]
    mutated, clear_index = trace_verifier.derive_uncommitted_clear_mutation(rows)
    assert [row["action"] for row in mutated] == [
        "Init",
        "PhaseChanged",
        "AttemptCleared",
    ]
    assert clear_index == 2
    assert mutated[1]["state"]["committed"][1] is None
    assert mutated[-1]["state"]["committed"][1] is None


def test_derive_uncommitted_clear_mutation_requires_a_participant_clear() -> None:
    rows = [
        {"action": "Certify", "peer": 0, "state": {}},
        {"action": "AttemptCleared", "peer": 0, "state": {}},
    ]
    with pytest.raises(
        trace_verifier.TraceError, match="no committed non-authority clear"
    ):
        trace_verifier.derive_uncommitted_clear_mutation(rows)


def test_validate_runtime_traces_requires_the_committed_clear() -> None:
    committed = dict(
        active=True,
        phase="Committed",
        cut=3,
        digest=7,
        localParticipant=0,
        committed=True,
        frozen=[False, False, False, True],
    )
    rows = [
        _row(
            0,
            _prepare_action(),
            active=True,
            phase="Inventory",
            localParticipant=0,
            participantCount=3,
            targetCount=1,
        ),
        _row(
            0,
            {"kind": "PhaseChanged", "phase": "Ready"},
            active=True,
            phase="Ready",
            localParticipant=0,
        ),
        _row(
            0,
            {"kind": "CutSelected", "cut": 3},
            active=True,
            phase="Ready",
            cut=3,
            localParticipant=0,
        ),
        _row(
            0,
            {"kind": "DigestLocked", "cut": 3, "digest": 7},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=0,
        ),
        _row(
            0,
            {"kind": "ReadyCounted", "participant": 0, "cut": 3,
             "digest": 7, "authority": True},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=[True, False, False, False],
        ),
        _row(
            0,
            {"kind": "ReadyCounted", "participant": 1, "cut": 3,
             "digest": 7, "authority": False},
            active=True,
            phase="Ready",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=[True, True, False, False],
        ),
        _row(0, {"kind": "CommitApplied", "cut": 3, "digest": 7}, **committed),
        _row(0, {"kind": "TargetFrozen", "handle": 3, "cut": 3}, **committed),
    ]
    with pytest.raises(
        trace_verifier.TraceError, match="missing required runtime events"
    ):
        trace_verifier.validate_runtime_traces(
            {"runtime-drop.ndjson": _case(rows)}
        )


def test_normalize_rejects_a_cut_selection_mismatch() -> None:
    rows: list[dict[str, Any]] = [
        {
            "action": {
                "kind": "PrepareAdmitted",
                "operation": _operation(),
                "participants": 3,
                "targets": 1,
            },
            "state": _state(active=True, phase="Inventory", localParticipant=0),
        },
        {
            "action": {"kind": "CutSelected", "cut": 2},
            "state": _state(active=True, phase="Ready", cut=3, localParticipant=0),
        },
    ]
    with pytest.raises(trace_verifier.TraceError, match="cut projection mismatch"):
        trace_verifier.normalize(_case(rows), {7: 0})


def _accepted_rows() -> list[dict[str, Any]]:
    """Minimal trace that passes validation and normalization."""

    def ready(
        session: int,
        participant: int,
        counted: list[bool],
        *,
        authority: bool = False,
    ) -> dict[str, Any]:
        return _row(
            session,
            {
                "kind": "ReadyCounted",
                "participant": participant,
                "cut": 3,
                "digest": 7,
                "authority": authority,
            },
            active=True,
            phase="Ready",
            localParticipant=session,
            cut=3,
            digest=7,
            counted=counted,
        )

    def commit(session: int, counted: list[bool]) -> dict[str, Any]:
        return _row(
            session,
            {"kind": "CommitApplied", "cut": 3, "digest": 7},
            active=True,
            phase="Committed",
            localParticipant=session,
            cut=3,
            digest=7,
            counted=counted,
            committed=True,
            frozen=[False, False, False, True],
        )

    cleared = {
        "quorum": 0,
        "participantCount": 0,
        "targetCount": 0,
        "frozen": [False, False, False, True],
    }
    return [
        _row(
            0,
            _prepare_action(),
            active=True,
            phase="Inventory",
            localParticipant=0,
            participantCount=3,
            targetCount=1,
        ),
        _row(
            0,
            {"kind": "PhaseChanged", "phase": "Ready"},
            active=True,
            phase="Ready",
            localParticipant=0,
        ),
        _row(
            0,
            {"kind": "CutSelected", "cut": 3},
            active=True,
            phase="Ready",
            localParticipant=0,
            cut=3,
        ),
        _row(
            0,
            {"kind": "DigestLocked", "cut": 3, "digest": 7},
            active=True,
            phase="Ready",
            localParticipant=0,
            cut=3,
            digest=7,
        ),
        ready(0, 0, [True, False, False, False], authority=True),
        ready(1, 1, [False, True, False, False]),
        ready(0, 1, [True, True, False, False]),
        ready(2, 2, [False, False, True, False]),
        ready(0, 2, [True, True, True, False]),
        ready(1, 0, [True, True, False, False], authority=True),
        ready(2, 0, [True, False, True, False], authority=True),
        _row(
            0,
            {"kind": "PhaseChanged", "phase": "Committed"},
            active=True,
            phase="Committed",
            cut=3,
            digest=7,
            localParticipant=0,
            counted=[True, True, True, False],
        ),
        commit(0, [True, True, True, False]),
        _row(
            0,
            {"kind": "TargetFrozen", "handle": 3, "cut": 3},
            active=True,
            phase="Committed",
            localParticipant=0,
            cut=3,
            digest=7,
            counted=[True, True, True, False],
            committed=True,
            frozen=[False, False, False, True],
        ),
        commit(1, [True, True, False, False]),
        commit(2, [True, False, True, False]),
        _row(0, {"kind": "AttemptCleared"}, **cleared),
        _row(1, {"kind": "AttemptCleared"}, **cleared),
        _row(2, {"kind": "AttemptCleared"}, **cleared),
    ]


def test_normalize_accepts_the_contract_trace() -> None:
    rows = trace_verifier.normalize(_case(_accepted_rows()), {7: 0})
    trace_verifier.validate_runtime_traces(
        {"runtime-drop.ndjson": _case(_accepted_rows())}
    )
    assert rows[-1]["action"] == "AttemptCleared"


def test_load_trace_rejects_a_missing_prepare_coordinator(tmp_path: Path) -> None:
    rows = _accepted_rows()
    del rows[0]["action"]["operation"]["coordinator"]
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(path, rows)
    with pytest.raises(trace_verifier.TraceError, match="operation keys"):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_mistyped_action_field(tmp_path: Path) -> None:
    rows = _accepted_rows()
    rows[0]["action"]["participants"] = "3"
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(path, rows)
    with pytest.raises(
        trace_verifier.TraceError, match="participants must be an integer"
    ):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_an_unknown_action_kind(tmp_path: Path) -> None:
    rows = _accepted_rows()
    rows[1]["action"] = {"kind": "Teleported"}
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(path, rows)
    with pytest.raises(
        trace_verifier.TraceError, match="unsupported action kind"
    ):
        trace_verifier.load_trace(path)


def test_load_trace_rejects_a_non_utf8_trace(tmp_path: Path) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    path.write_bytes(b'{"schema": 1}\n\xff\n')
    with pytest.raises(trace_verifier.TraceError, match="unable to read trace"):
        trace_verifier.load_trace(path)


_VALID_ACTIONS = [
    {"kind": "Activated"},
    {
        "kind": "PrepareAdmitted",
        "operation": _operation(),
        "participants": 3,
        "targets": 1,
    },
    {"kind": "PrepareRejected", "operation": _operation(), "targets": 1},
    {"kind": "PhaseChanged", "phase": "Ready"},
    {"kind": "CutSelected", "cut": 3},
    {"kind": "DigestLocked", "cut": 3, "digest": 7},
    {
        "kind": "ReadyCounted",
        "participant": 1,
        "cut": 3,
        "digest": 7,
        "authority": False,
    },
    {
        "kind": "ReadyProvisional",
        "participant": 1,
        "cut": 3,
        "digest": 7,
    },
    {"kind": "ReadyDiscarded", "participant": 1},
    {"kind": "BackfillInstalled", "installed": 1},
    {"kind": "CommitApplied", "cut": 3, "digest": 7},
    {"kind": "TargetFrozen", "handle": 3, "cut": 3},
    {"kind": "AttemptCleared"},
]


@pytest.mark.parametrize("action", _VALID_ACTIONS)
def test_load_trace_accepts_every_produced_action_kind(
    tmp_path: Path, action: dict[str, Any]
) -> None:
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(path, [{"action": action, "state": _state()}])
    case = trace_verifier.load_trace(path)
    assert case.rows[0]["action"] == action


@pytest.mark.parametrize(
    ("kind", "field", "value", "message"),
    [
        ("PrepareAdmitted", "operation", [], "operation keys"),
        ("PrepareRejected", "targets", -1, "targets must be an integer"),
        ("PhaseChanged", "phase", "Nope", "phase must be one of"),
        ("CutSelected", "cut", -1, "cut must be an integer"),
        ("DigestLocked", "digest", -1, "digest must be an integer"),
        ("ReadyCounted", "participant", 3, "participant must be an integer"),
        ("ReadyCounted", "authority", 0, "authority must be a boolean"),
        ("ReadyProvisional", "digest", "7", "digest must be an integer"),
        ("ReadyDiscarded", "participant", -1, "participant must be an integer"),
        ("BackfillInstalled", "installed", -1, "installed must be an integer"),
        ("CommitApplied", "digest", 2**64, "digest must be an integer"),
        ("TargetFrozen", "handle", -1, "handle must be an integer"),
    ],
)
def test_load_trace_rejects_every_mistyped_action_metadata(
    tmp_path: Path, kind: str, field: str, value: object, message: str
) -> None:
    action = dict(next(item for item in _VALID_ACTIONS if item["kind"] == kind))
    action[field] = value
    path = tmp_path / "runtime-drop-p1.ndjson"
    _write_trace(path, [{"action": action, "state": _state()}])
    with pytest.raises(trace_verifier.TraceError, match=message):
        trace_verifier.load_trace(path)


def _run_main_with_trace(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    trace_bytes: bytes,
) -> int:
    trace_dir = tmp_path / "traces"
    trace_dir.mkdir()
    (trace_dir / "runtime-drop.ndjson").write_bytes(trace_bytes)
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "verify-coordinated-drop-traces.py",
            "--no-produce",
            "--trace-dir",
            str(trace_dir),
            "--jar",
            str(jar),
        ],
    )
    return trace_verifier.main()


@pytest.mark.parametrize("missing", ["coordinator", "phase"])
def test_main_reports_malformed_action_metadata_without_a_traceback(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    missing: str,
) -> None:
    rows = _accepted_rows()
    if missing == "coordinator":
        del rows[0]["action"]["operation"]["coordinator"]
    else:
        del rows[1]["action"]["phase"]
    source = tmp_path / "source.ndjson"
    _write_trace(source, rows)
    assert _run_main_with_trace(tmp_path, monkeypatch, source.read_bytes()) == 1
    captured = capsys.readouterr()
    assert "error:" in captured.err
    assert missing in captured.err
    assert "Traceback" not in captured.err


def test_main_reports_non_utf8_input_without_a_traceback(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert _run_main_with_trace(tmp_path, monkeypatch, b"\xff\xfe\n") == 1
    captured = capsys.readouterr()
    assert "error:" in captured.err
    assert "unable to read trace" in captured.err
    assert "Traceback" not in captured.err


def test_main_resolves_a_relative_jar_path_for_tlc(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    trace_dir = tmp_path / "traces"
    trace_dir.mkdir()
    _write_trace(trace_dir / "runtime-drop.ndjson", _accepted_rows())
    jar = tmp_path / "tools" / "tla2tools.jar"
    jar.parent.mkdir()
    _write_stub_jar(jar)
    seen: list[tuple[str, Path]] = []
    monkeypatch.setattr(
        trace_verifier,
        "run_tlc",
        lambda *arguments, **keywords: seen.append((arguments[0], arguments[2])),
    )
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "verify-coordinated-drop-traces.py",
            "--no-produce",
            "--trace-dir",
            "traces",
            "--jar",
            "tools/tla2tools.jar",
        ],
    )

    assert trace_verifier.main() == 0
    assert [name for name, _path in seen] == [
        "runtime-drop.ndjson",
        "runtime-drop.ndjson-digest-mutation",
        "runtime-drop.ndjson-digest-mutation-control",
        "runtime-drop.ndjson-uncommitted-clear-mutation",
    ], (
        "the trace wrapper must run the accept case, the digest mutation, the "
        "digest mutation control, and the uncommitted-clear mutation"
    )
    assert all(path == jar for _name, path in seen)
    assert all(path.is_absolute() for _name, path in seen)


def test_main_rejects_a_missing_relative_jar_before_resolving_it(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # A missing jar must be rejected with the caller's relative path before
    # `resolve()` runs. Resolving first would print an absolute path and change
    # the documented diagnostic.
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "verify-coordinated-drop-traces.py",
            "--no-produce",
            "--trace-dir",
            "traces",
            "--jar",
            "tools/missing.jar",
        ],
    )

    assert trace_verifier.main() == 1
    captured = capsys.readouterr()
    assert captured.err.strip() == "error: missing TLA tools jar at tools/missing.jar"
    assert "Traceback" not in captured.err


def _run_main_with_jar(
    monkeypatch: pytest.MonkeyPatch,
    jar: Path,
    *,
    produce: bool,
) -> int:
    argv = ["verify-coordinated-drop-traces.py", "--jar", str(jar)]
    if not produce:
        argv.append("--no-produce")
    monkeypatch.setattr(sys, "argv", argv)
    return trace_verifier.main()


def _reject_unusable_jar(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    jar: Path,
) -> str:
    produced: list[Path] = []
    monkeypatch.setattr(
        trace_verifier, "produce_runtime_traces", lambda path: produced.append(path)
    )
    assert _run_main_with_jar(monkeypatch, jar, produce=True) == 1
    captured = capsys.readouterr()
    assert "Traceback" not in captured.err
    assert produced == []
    return captured.err.strip()


def test_main_rejects_an_empty_jar_before_trace_production(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "empty.jar"
    jar.write_bytes(b"")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: empty TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_non_jar_file_before_trace_production(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    jar.write_bytes(b"not a zip archive")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_truncated_jar_before_trace_production(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)
    contents = jar.read_bytes()
    jar.write_bytes(contents[: len(contents) // 2])
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_corrupt_jar_before_trace_production(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w", zipfile.ZIP_STORED) as archive:
        archive.writestr("payload", b"A" * 64)
    contents = bytearray(jar.read_bytes())
    payload = contents.find(b"A" * 64)
    assert payload >= 0
    contents[payload] ^= 0xFF
    jar.write_bytes(bytes(contents))
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: corrupt TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_zip_without_the_tla_tools_entry(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr("other/payload.txt", "stub")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_fake_tla_tools_class(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr("META-INF/MANIFEST.MF", "Main-Class: tlc2.TLC\n")
        archive.writestr("tlc2/TLC.class", "not a class file")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_jar_with_the_wrong_main_class(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr("META-INF/MANIFEST.MF", "Main-Class: other.Main\n")
        archive.writestr("tlc2/TLC.class", b"\xca\xfe\xba\xbe")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_jar_guard_accepts_a_relocated_manifest_main_class(tmp_path: Path) -> None:
    """A version bump may move the main class; the manifest must decide it."""
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr(
            "META-INF/MANIFEST.MF",
            "Main-Class: tlc2.v2.RelocatedTLC\n",
        )
        archive.writestr("tlc2/v2/RelocatedTLC.class", b"\xca\xfe\xba\xbe")
    assert trace_verifier.jar_problem(jar) is None


def test_jar_guard_accepts_a_wrapped_manifest_main_class(tmp_path: Path) -> None:
    """Java wraps long manifest values at 72 bytes with a leading-space line."""
    main_class = "tlc2." + "RelocatedComponent" * 4 + ".TLC"
    raw = f"Main-Class: {main_class}"
    assert len(main_class) > 72
    wrapped = raw[:70] + "\n " + raw[70:] + "\n"
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr(
            "META-INF/MANIFEST.MF",
            "Manifest-Version: 1.0\n" + wrapped,
        )
        archive.writestr(
            main_class.replace(".", "/") + ".class",
            b"\xca\xfe\xba\xbe",
        )
    assert trace_verifier.jar_problem(jar) is None


@pytest.mark.parametrize(
    "main_class",
    [
        pytest.param("../escape", id="traversal"),
        pytest.param("tlc2/../TLC", id="embedded-traversal"),
        pytest.param("", id="empty"),
        pytest.param("1tlc2.TLC", id="leading-digit"),
        pytest.param("tlc2.TLC;", id="punctuation"),
    ],
)
def test_main_rejects_an_unsafe_manifest_main_class(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    main_class: str,
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr("META-INF/MANIFEST.MF", f"Main-Class: {main_class}\n")
        archive.writestr("tlc2/TLC.class", b"\xca\xfe\xba\xbe")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_rejects_a_jar_with_an_oversized_manifest(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    with zipfile.ZipFile(jar, "w") as archive:
        archive.writestr(
            "META-INF/MANIFEST.MF",
            "Main-Class: tlc2.TLC\n" + "x" * (64 * 1024),
        )
        archive.writestr("tlc2/TLC.class", b"\xca\xfe\xba\xbe")
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


class _RaisingArchive:
    """A ZIP-like context manager whose entry check raises the given error."""

    def __init__(self, error: Exception) -> None:
        self._error = error

    def __enter__(self) -> _RaisingArchive:
        return self

    def __exit__(self, *exc_info: object) -> bool:
        return False

    def testzip(self) -> str | None:
        raise self._error


@pytest.mark.parametrize(
    "error",
    [
        pytest.param(zlib.error("bad deflate stream"), id="deflate"),
        pytest.param(lzma.LZMAError("bad lzma stream"), id="lzma"),
    ],
)
def test_main_rejects_a_jar_with_a_corrupt_compressed_stream(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    error: Exception,
) -> None:
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)
    monkeypatch.setattr(
        trace_verifier.zipfile, "ZipFile", lambda _path: _RaisingArchive(error)
    )
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: invalid TLA tools jar at {jar}; "
        "delete it so verify-tla.sh downloads a fresh copy"
    )


def test_main_reports_an_unreadable_jar_before_trace_production(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    jar = tmp_path / "tla2tools.jar"
    _write_stub_jar(jar)

    def deny(_path: Path) -> None:
        raise PermissionError("denied")

    monkeypatch.setattr(trace_verifier.zipfile, "ZipFile", deny)
    assert _reject_unusable_jar(monkeypatch, capsys, jar) == (
        f"error: cannot read TLA tools jar at {jar}; check its permissions"
    )


README = ROOT / "specs" / "tla" / "traces" / "coordinated-drop-v1" / "README.md"


def _readme_fenced_block(heading: str) -> set[str]:
    """Return the names in the first ```text block under *heading*."""
    text = README.read_text(encoding="utf-8")
    marker = f"### {heading}"
    start = text.find(marker)
    assert start >= 0, f"README is missing the {heading!r} section"
    fence_start = text.find("```text\n", start)
    assert fence_start >= 0, f"README {heading!r} section has no text block"
    body_start = fence_start + len("```text\n")
    fence_end = text.find("```", body_start)
    assert fence_end >= 0, f"README {heading!r} text block is unterminated"
    return {
        line.strip() for line in text[body_start:fence_end].splitlines() if line.strip()
    }


def test_readme_serialized_state_keys_match_the_trace_schema() -> None:
    """The README projection cannot claim a state field the schema rejects.

    `load_trace` rejects a row whose state keys differ from `STATE_KEYS`, so a
    stale README sends readers to a field that can never appear in NDJSON.
    """
    assert _readme_fenced_block("Serialized state keys") == set(
        trace_verifier.STATE_KEYS
    )


def test_readme_lists_recorder_only_fields_separately() -> None:
    """Every documented field is either serialized state or explicitly local."""
    recorder_only = _readme_fenced_block("Recorder-only fields")

    assert {
        "countedCut",
        "countedDigest",
        "provisionalCut",
        "provisionalDigest",
        "backfillInstalled",
        "frozenCut",
    } <= recorder_only
    assert recorder_only.isdisjoint(trace_verifier.STATE_KEYS)


def test_run_tlc_writes_and_removes_its_module_only_under_tla_dir(
    monkeypatch: pytest.MonkeyPatch, isolated_tla_dir: Path
) -> None:
    seen: list[tuple[Path, Path, bool]] = []

    def fake_run(command: list[str], **kwargs: object) -> SimpleNamespace:
        module = Path(command[-1])
        written = module.is_file() and module.with_suffix(".cfg").is_file()
        seen.append((module, Path(str(kwargs["cwd"])), written))
        return SimpleNamespace(
            returncode=0,
            stdout="Model checking completed. No error has been found.",
            stderr="",
        )

    monkeypatch.setattr(trace_verifier.subprocess, "run", fake_run)
    rows = [{"action": "Init", "state": trace_verifier.initial_model()}]

    trace_verifier.run_tlc(
        "seam", rows, Path("missing.jar"), "AuthorityLocked", 1, True
    )

    [(module, cwd, written)] = seen
    assert module.parent == isolated_tla_dir
    assert module.name.startswith("GeneratedCoordinatedDrop_seam_")
    assert cwd == isolated_tla_dir
    assert written, "TLC must see the generated module and its config"
    assert list(isolated_tla_dir.iterdir()) == [], "run_tlc must remove its files"
