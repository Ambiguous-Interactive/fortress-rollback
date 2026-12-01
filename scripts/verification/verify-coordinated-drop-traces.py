#!/usr/bin/env python3
"""Validate runtime coordinated-drop NDJSON traces against TLA+ actions."""

from __future__ import annotations

import argparse
import copy
import json
import lzma
import os
import re
import subprocess
import sys
import tempfile
import time
import zipfile
import zlib
from dataclasses import dataclass
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[2]
if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
# Shared guard so a parsed array/object fails closed before set or dict
# membership hashes it. scripts/tests/test_verification_membership_guards.py
# rejects a raw membership over a module-level set or dict.
from json_contract import is_member  # noqa: E402

TLA_DIR = ROOT / "specs" / "tla"
DEFAULT_TRACE_DIR = TLA_DIR / "traces" / "coordinated-drop-v1"
DEFAULT_JAR = ROOT / ".tla-tools" / "tla2tools.jar"
# Jars only need a small manifest for the main-class check; cap the read so a
# crafted entry cannot materialize an unbounded buffer before the guard fails.
MAX_JAR_MANIFEST_BYTES = 64 * 1024
MAX_JAR_MAIN_CLASS_CHARS = 255
JAVA_CLASS_NAME = re.compile(
    r"[A-Za-z_$][A-Za-z0-9_$]*(?:\.[A-Za-z_$][A-Za-z0-9_$]*)*"
)
PARTICIPANTS = (0, 1, 2)
AUTHORITY = 0
NONE = 2
MAX_CUT = 3
MAX_BACKFILL = 8
TRACE_FILES = ("runtime-drop.ndjson",)
HEADER_KEYS = {"schema", "trace", "expect", "description"}
U16_MAX = 2**16 - 1
U32_MAX = 2**32 - 1
U64_MAX = 2**64 - 1
FRAME_MAX = 2**31 - 1
OPERATION_KEYS = {
    "coordinator",
    "coordinatorGeneration",
    "sequence",
    "targetSetDigest",
    "participantSetDigest",
    "terminalEpoch",
}
ACTION_KEYS = {
    "Activated": {"kind"},
    "PrepareAdmitted": {"kind", "operation", "participants", "targets"},
    "PrepareRejected": {"kind", "operation", "targets"},
    "PhaseChanged": {"kind", "phase"},
    "CutSelected": {"kind", "cut"},
    "DigestLocked": {"kind", "cut", "digest"},
    "ReadyCounted": {"kind", "participant", "cut", "digest", "authority"},
    "ReadyProvisional": {"kind", "participant", "cut", "digest"},
    "ReadyDiscarded": {"kind", "participant"},
    "BackfillInstalled": {"kind", "installed"},
    "CommitApplied": {"kind", "cut", "digest"},
    "TargetFrozen": {"kind", "handle", "cut"},
    "AttemptCleared": {"kind"},
}
STATE_KEYS = {
    "active",
    "phase",
    "localParticipant",
    "authority",
    "quorum",
    "participantCount",
    "targetCount",
    "cut",
    "digest",
    "counted",
    "provisional",
    "committed",
    "frozen",
}
PHASES_ORDER = ("Inventory", "Backfill", "Ready", "Committed")
PHASES = frozenset(PHASES_ORDER)


class TraceError(ValueError):
    """A fail-closed trace schema, normalization, or TLC error."""


@dataclass(frozen=True)
class TraceCase:
    path: Path
    header: dict[str, Any]
    rows: tuple[dict[str, Any], ...]

    @property
    def name(self) -> str:
        return str(self.header["trace"])


def fail(message: str) -> TraceError:
    return TraceError(message)


def require_int(value: Any, label: str, low: int, high: int) -> int:
    if type(value) is not int or not low <= value <= high:
        raise fail(f"{label} must be an integer in {low}..{high}")
    return value


def require_optional_u64(value: Any, label: str) -> None:
    if value is not None and (
        type(value) is not int or not 0 <= value <= 2**64 - 1
    ):
        raise fail(f"{label} must be null or a u64")


def require_bool_list(value: Any, label: str, minimum: int) -> None:
    if (
        not isinstance(value, list)
        or len(value) < minimum
        or any(type(flag) is not bool for flag in value)
    ):
        raise fail(f"{label} must be a list of at least {minimum} booleans")


def validate_operation(value: Any, label: str) -> None:
    """Reject malformed operation identity before normalization indexes it."""
    if not isinstance(value, dict) or set(value) != OPERATION_KEYS:
        raise fail(f"{label}: operation keys must be {sorted(OPERATION_KEYS)}")
    require_int(value["coordinator"], f"{label}: coordinator", 0, U16_MAX)
    require_int(
        value["coordinatorGeneration"],
        f"{label}: coordinatorGeneration",
        0,
        U16_MAX,
    )
    require_int(value["sequence"], f"{label}: sequence", 0, U32_MAX)
    require_int(value["targetSetDigest"], f"{label}: targetSetDigest", 0, U64_MAX)
    require_int(
        value["participantSetDigest"],
        f"{label}: participantSetDigest",
        0,
        U64_MAX,
    )
    require_int(value["terminalEpoch"], f"{label}: terminalEpoch", 0, U32_MAX)


def validate_action(action: dict[str, Any], label: str) -> None:
    """Reject malformed action metadata before normalization indexes it."""
    kind = action.get("kind")
    if not isinstance(kind, str):
        raise fail(f"{label}: kind must be a string")
    expected = ACTION_KEYS.get(kind)
    if expected is None:
        raise fail(f"{label}: unsupported action kind {kind!r}")
    if set(action) != expected:
        raise fail(f"{label}: {kind} keys must be {sorted(expected)}")
    if kind in ("PrepareAdmitted", "PrepareRejected"):
        validate_operation(action["operation"], f"{label}: operation")
        if kind == "PrepareAdmitted":
            require_int(
                action["participants"], f"{label}: participants", 0, U16_MAX
            )
        require_int(action["targets"], f"{label}: targets", 0, U16_MAX)
    elif kind == "PhaseChanged":
        if not is_member(action["phase"], PHASES):
            raise fail(f"{label}: phase must be one of {PHASES_ORDER}")
    elif kind == "CutSelected":
        require_int(action["cut"], f"{label}: cut", 0, FRAME_MAX)
    elif kind == "DigestLocked":
        require_int(action["cut"], f"{label}: cut", 0, FRAME_MAX)
        require_int(action["digest"], f"{label}: digest", 0, U64_MAX)
    elif kind in ("ReadyCounted", "ReadyProvisional"):
        require_int(
            action["participant"],
            f"{label}: participant",
            0,
            max(PARTICIPANTS),
        )
        require_int(action["cut"], f"{label}: cut", 0, FRAME_MAX)
        require_int(action["digest"], f"{label}: digest", 0, U64_MAX)
        if kind == "ReadyCounted" and type(action["authority"]) is not bool:
            raise fail(f"{label}: authority must be a boolean")
    elif kind == "ReadyDiscarded":
        require_int(
            action["participant"],
            f"{label}: participant",
            0,
            max(PARTICIPANTS),
        )
    elif kind == "BackfillInstalled":
        require_int(action["installed"], f"{label}: installed", 0, U16_MAX)
    elif kind == "CommitApplied":
        require_int(action["cut"], f"{label}: cut", 0, FRAME_MAX)
        require_int(action["digest"], f"{label}: digest", 0, U64_MAX)
    elif kind == "TargetFrozen":
        require_int(action["handle"], f"{label}: handle", 0, U16_MAX)
        require_int(action["cut"], f"{label}: cut", 0, FRAME_MAX)


def validate_state_values(state: dict[str, Any], label: str) -> None:
    """Reject malformed state values before any projection indexes them."""
    if type(state["active"]) is not bool:
        raise fail(f"{label}: active must be a boolean")
    if state["phase"] is not None and not is_member(state["phase"], PHASES):
        raise fail(f"{label}: phase must be null or one of {PHASES_ORDER}")
    require_int(
        state["localParticipant"],
        f"{label}: localParticipant",
        0,
        max(PARTICIPANTS),
    )
    require_int(
        state["authority"], f"{label}: authority", 0, max(PARTICIPANTS)
    )
    require_int(state["quorum"], f"{label}: quorum", 0, len(PARTICIPANTS))
    require_int(
        state["participantCount"],
        f"{label}: participantCount",
        0,
        2**16 - 1,
    )
    require_int(
        state["targetCount"], f"{label}: targetCount", 0, 2**16 - 1
    )
    if state["cut"] is not None:
        require_int(state["cut"], f"{label}: cut", 0, 2**31 - 1)
    require_optional_u64(state["digest"], f"{label}: digest")
    if type(state["committed"]) is not bool:
        raise fail(f"{label}: committed must be a boolean")
    for key in ("counted", "provisional", "frozen"):
        require_bool_list(state[key], f"{label}: {key}", len(PARTICIPANTS))


def load_trace(path: Path) -> TraceCase:
    try:
        raw_lines = path.read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as error:
        raise fail(f"{path}: unable to read trace: {error}") from error
    records: list[dict[str, Any]] = []
    for line_number, raw in enumerate(raw_lines, start=1):
        if not raw.strip():
            raise fail(f"{path}:{line_number}: blank NDJSON line")
        try:
            record = json.loads(raw)
        except TraceError:
            # ``TraceError`` is a ``ValueError`` subclass; never relabel one as
            # a JSON syntax error if the guarded block grows.
            raise
        except ValueError as error:
            # ``json.loads`` raises ``JSONDecodeError`` (a ``ValueError``
            # subclass) for syntax errors, and a plain ``ValueError`` for
            # inputs its decoder refuses, such as an integer literal longer
            # than the interpreter's int-conversion digit limit. Both must
            # fail closed with the wrapper's diagnostic, not a traceback.
            message = error.msg if isinstance(error, json.JSONDecodeError) else error
            raise fail(f"{path}:{line_number}: invalid JSON: {message}") from error
        except RecursionError as error:
            # Deeply nested input exhausts the decoder's recursion limit.
            raise fail(f"{path}:{line_number}: invalid JSON: nesting too deep") from error
        if not isinstance(record, dict):
            raise fail(f"{path}:{line_number}: record must be an object")
        records.append(record)
    if len(records) < 2:
        raise fail(f"{path}: trace must contain a header and at least one row")
    header = records[0]
    if set(header) != HEADER_KEYS:
        raise fail(f"{path}:1: header keys must be {sorted(HEADER_KEYS)}")
    if header.get("schema") != 1 or header.get("expect") != "accept":
        raise fail(f"{path}:1: schema must be 1 and expect must be 'accept'")
    if not isinstance(header.get("description"), str) or not header["description"].strip():
        raise fail(f"{path}:1: description must be a non-empty string")
    rows = records[1:]
    for index, row in enumerate(rows):
        if row.get("step") != index:
            raise fail(f"{path}:{index + 2}: step must equal {index}")
        if not isinstance(row.get("action"), dict) or not isinstance(row.get("state"), dict):
            raise fail(f"{path}:{index + 2}: action and state must be objects")
        validate_action(row["action"], f"{path}:{index + 2}")
        if set(row["state"]) != STATE_KEYS:
            raise fail(f"{path}:{index + 2}: state keys do not match the schema")
        validate_state_values(row["state"], f"{path}:{index + 2}")
    return TraceCase(path=path, header=header, rows=tuple(rows))


def validate_runtime_traces(cases: dict[str, TraceCase]) -> None:
    if set(cases) != set(TRACE_FILES):
        raise fail(
            "runtime trace manifest mismatch; "
            f"missing={sorted(set(TRACE_FILES) - set(cases))}, "
            f"extra={sorted(set(cases) - set(TRACE_FILES))}"
        )
    for case in cases.values():
        prepares = [
            row for row in case.rows if row["action"].get("kind") == "PrepareAdmitted"
        ]
        if not prepares:
            raise fail(f"{case.path}: trace has no prepare admission")
        first = prepares[0]["action"]
        operation = first.get("operation")
        counts = (first.get("participants"), first.get("targets"))
        if not isinstance(operation, dict) or any(
            type(count) is not int or count < 1 for count in counts
        ):
            raise fail(f"{case.path}: prepare metadata is malformed")
        for row in prepares:
            action = row["action"]
            if action.get("operation") != operation:
                raise fail(f"{case.path}: prepare rows disagree on operation identity")
            if (action.get("participants"), action.get("targets")) != counts:
                raise fail(
                    f"{case.path}: prepare rows disagree on participant/target counts"
                )
            state = row["state"]
            if (
                state["participantCount"] != counts[0]
                or state["targetCount"] != counts[1]
            ):
                raise fail(
                    f"{case.path}: prepare counts do not match the projected state"
                )
        names = {row["action"].get("kind") for row in case.rows}
        required = {
            "PrepareAdmitted",
            "PhaseChanged",
            "CutSelected",
            "DigestLocked",
            "ReadyCounted",
            "CommitApplied",
            "TargetFrozen",
            "AttemptCleared",
        }
        missing = required - names
        if missing:
            raise fail(f"{case.path}: missing required runtime events: {sorted(missing)}")
        committed_rows = [row for row in case.rows if row["state"]["committed"]]
        if not committed_rows:
            raise fail(f"{case.path}: trace never records a committed attempt")
        committed = committed_rows[-1]["state"]
        if not committed["committed"] or 3 not in {
            index for index, frozen in enumerate(committed["frozen"]) if frozen
        }:
            raise fail(f"{case.path}: committed row must commit and freeze target 3")
        if committed["cut"] is None or committed["digest"] is None:
            raise fail(f"{case.path}: committed row must carry a cut and digest")
        if case.rows[-1]["action"].get("kind") != "AttemptCleared":
            raise fail(f"{case.path}: trace must end with a cleared attempt")

        last_by_session: dict[int, dict[str, Any]] = {}
        for row in case.rows:
            session = row.get("session")
            if type(session) is int and session in PARTICIPANTS:
                last_by_session[session] = row
        for session in PARTICIPANTS:
            produced = [
                row for row in case.rows if row.get("session") == session
            ]
            if not any(row["state"]["committed"] for row in produced):
                raise fail(
                    f"{case.path}: session {session} must commit before clearing"
                )
            last_row = last_by_session.get(session)
            if last_row is None:
                raise fail(f"{case.path}: session {session} has no recorded rows")
            if last_row["action"].get("kind") != "AttemptCleared":
                raise fail(
                    f"{case.path}: session {session} must end with a cleared attempt"
                )
            state = last_row["state"]
            if (
                state["active"]
                or state["phase"] is not None
                or state["localParticipant"] != 0
                or state["authority"] != 0
                or state["quorum"] != 0
                or state["participantCount"] != 0
                or state["targetCount"] != 0
                or state["committed"]
                or state["cut"] is not None
                or state["digest"] is not None
                or any(state["counted"])
                or any(state["provisional"])
            ):
                raise fail(
                    f"{case.path}: session {session} clear projection must reset "
                    "attempt-local state"
                )
            if len(state["frozen"]) <= 3 or not state["frozen"][3]:
                raise fail(
                    f"{case.path}: session {session} clear must keep frozen target 3"
                )
        authority_ready = [
            row
            for row in case.rows
            if row["action"].get("kind") == "ReadyCounted"
            and row["state"]["localParticipant"] == AUTHORITY
        ]
        quorum = committed["quorum"]
        if len(authority_ready) < quorum:
            raise fail(
                f"{case.path}: authority trace must observe a strict-majority "
                f"Ready quorum ({len(authority_ready)} < {quorum})"
            )


def collect_digest_map(cases: dict[str, TraceCase]) -> dict[int, int]:
    digests: set[int] = set()
    for case in cases.values():
        for row in case.rows:
            value = row["state"]["digest"]
            if value is None:
                continue
            if type(value) is not int or not 0 <= value <= 2**64 - 1:
                raise fail(
                    f"{case.path}: digest must be null or a u64, found {value!r}"
                )
            digests.add(value)
    ordered = sorted(digests)
    if not ordered or len(ordered) > 2:
        raise fail(f"runtime trace must expose one or two digests, found {ordered}")
    return {digest: index for index, digest in enumerate(ordered)}


def local_digest_map(case: TraceCase, digests: dict[int, int]) -> dict[int, int]:
    """Use each reporter's recorded Ready digest as its local-history evidence."""
    local = {participant: 0 for participant in PARTICIPANTS}
    seen: dict[int, int] = {}
    for row in case.rows:
        action = row["action"]
        kind = action.get("kind")
        if not is_member(kind, {"ReadyCounted", "ReadyProvisional"}):
            continue
        participant = action.get("participant")
        if not is_member(participant, PARTICIPANTS):
            continue
        value = action.get("digest")
        if value is None or value not in digests:
            raise fail(f"{case.path}: Ready action has an unknown digest")
        digest = digests[value]
        if participant in seen and seen[participant] != digest:
            raise fail(
                f"{case.path}: participant {participant} reported conflicting local digests"
            )
        seen[participant] = digest
        local[participant] = digest
    return local


def tla_nested(mapping: dict[int, dict[int, Any]]) -> str:
    def render_row(row: dict[int, Any]) -> str:
        values = []
        for q in PARTICIPANTS:
            value = row[q]
            values.append("NONE" if value is None else str(value))
        return (
            "[q \\in PARTICIPANTS |-> CASE q = 0 -> "
            + values[0]
            + " [] q = 1 -> "
            + values[1]
            + " [] OTHER -> "
            + values[2]
            + "]"
        )

    return (
        "[p \\in PARTICIPANTS |-> CASE p = 0 -> "
        + render_row(mapping[0])
        + " [] p = 1 -> "
        + render_row(mapping[1])
        + " [] OTHER -> "
        + render_row(mapping[2])
        + "]"
    )


def render_state(state: dict[str, Any]) -> str:
    def digest(value: Any) -> str:
        return "NONE" if value is None else str(value)

    def peer_map(values: dict[int, Any], value_render: Any) -> str:
        return (
            "[p \\in PARTICIPANTS |-> CASE p = 0 -> "
            + str(value_render(values[0]))
            + " [] p = 1 -> "
            + str(value_render(values[1]))
            + " [] OTHER -> "
            + str(value_render(values[2]))
            + "]"
        )

    frozen = "{" + ", ".join(str(p) for p in state["frozen"]) + "}"
    return str(
        "[localDigest |-> "
        + peer_map(state["localDigest"], lambda value: str(value))
        + ", cutDigest |-> "
        + peer_map(state["cutDigest"], digest)
        + ", provisional |-> "
        + tla_nested(state["provisional"])
        + ", transcript |-> "
        + tla_nested(state["transcript"])
        + ", committed |-> "
        + peer_map(state["committed"], digest)
        + ", network |-> "
        + tla_nested(state["network"])
        + ", dropPhase |-> \""
        + state["dropPhase"]
        + "\", traceCut |-> "
        + str(state["traceCut"])
        + ", backfilled |-> "
        + str(state["backfilled"])
        + ", frozen |-> "
        + frozen
        + "]"
    )


def initial_model() -> dict[str, Any]:
    return {
        "localDigest": {p: 0 for p in PARTICIPANTS},
        "cutDigest": {p: None for p in PARTICIPANTS},
        "provisional": {p: {q: None for q in PARTICIPANTS} for p in PARTICIPANTS},
        "transcript": {p: {q: None for q in PARTICIPANTS} for p in PARTICIPANTS},
        "committed": {p: None for p in PARTICIPANTS},
        "network": {p: {q: None for q in PARTICIPANTS} for p in PARTICIPANTS},
        "counted": [],
        "dropPhase": "None",
        "traceCut": 0,
        "backfilled": 0,
        "frozen": [],
    }


def event_local(event: dict[str, Any]) -> int:
    """Return the participant whose local projection an event records.

    A clear resets the recorder's ``localParticipant`` field to zero, so the
    merged producer's ``session`` index attributes that row instead. Every
    other event carries the observed local participant directly.
    """
    if event["action"].get("kind") == "AttemptCleared":
        session = event.get("session")
        if type(session) is not int or not is_member(session, PARTICIPANTS):
            raise fail("AttemptCleared row must carry its producing session")
        return session
    local = event["state"]["localParticipant"]
    if type(local) is not int or not is_member(local, PARTICIPANTS):
        raise fail("event state must carry a valid local participant")
    return local


def assert_runtime_projection(
    case: TraceCase,
    event: dict[str, Any],
    model: dict[str, Any],
    digests: dict[int, int],
) -> None:
    """Compare the local modeled slice with the recorded post-event projection."""
    state = event["state"]
    local = event_local(event)
    for participant in PARTICIPANTS:
        expected_counted = bool(state["counted"][participant])
        actual_counted = model["transcript"][local][participant] is not None
        if actual_counted != expected_counted:
            raise fail(
                f"{case.path}: counted projection mismatch for local participant "
                f"{local}, reporter {participant}"
            )
        expected_provisional = bool(state["provisional"][participant])
        actual_provisional = model["provisional"][local][participant] is not None
        if actual_provisional != expected_provisional:
            raise fail(
                f"{case.path}: provisional projection mismatch for local participant "
                f"{local}, reporter {participant}"
            )
    if (model["committed"][local] is not None) != bool(state["committed"]):
        raise fail(f"{case.path}: committed projection mismatch for participant {local}")
    if event["action"].get("kind") != "DigestLocked":
        expected_digest = state["digest"]
        actual_digest = model["cutDigest"][local]
        if expected_digest is None:
            if actual_digest is not None:
                raise fail(
                    f"{case.path}: unexpected locked digest for participant {local}"
                )
        elif (
            actual_digest is None
            or actual_digest != digests[expected_digest]
        ):
            raise fail(f"{case.path}: locked digest mismatch for participant {local}")
    if state["cut"] is not None and model["traceCut"] != state["cut"]:
        raise fail(f"{case.path}: cut projection mismatch for participant {local}")
    if event["action"].get("kind") == "TargetFrozen":
        handle = event["action"].get("handle")
        if (
            type(handle) is not int
            or not 0 <= handle < len(state["frozen"])
            or not state["frozen"][handle]
        ):
            raise fail(f"{case.path}: frozen projection mismatch")


def normalize(case: TraceCase, digests: dict[int, int]) -> list[dict[str, Any]]:
    model = initial_model()
    model["localDigest"] = local_digest_map(case, digests)
    rows: list[dict[str, Any]] = [
        {"action": "Init", "state": copy.deepcopy(model)}
    ]

    def snapshot() -> dict[str, Any]:
        return copy.deepcopy(model)

    def push(action: str, peer: int | None = None, **extra: Any) -> None:
        row: dict[str, Any] = {"action": action}
        if peer is not None:
            row["peer"] = peer
        row.update(extra)
        row["state"] = snapshot()
        rows.append(row)

    def require_digest(value: Any) -> int:
        if value is None or value not in digests:
            raise fail(f"{case.path}: digest event lacks a modeled digest")
        return digests[value]

    def mark_ready(peer: int, digest: int) -> None:
        if model["transcript"][peer][peer] is not None:
            return
        model["cutDigest"][peer] = digest
        model["transcript"][peer][peer] = digest
        push("MarkReady", peer)

    def deliver(
        peer: int,
        receiver: int,
        digest: int,
        authority: bool,
        *,
        expect_counted: bool,
    ) -> None:
        existing = model["transcript"][receiver][peer]
        if existing is not None:
            if existing != digest:
                raise fail(
                    f"{case.path}: conflicting duplicate Ready digest for participant {peer}"
                )
            return
        provisional = model["provisional"][receiver][peer]
        if provisional is not None:
            if provisional != digest or model["cutDigest"][receiver] != digest:
                raise fail(f"{case.path}: provisional digest conflict for participant {peer}")
            model["transcript"][receiver][peer] = digest
            model["provisional"][receiver][peer] = None
            push("PromoteProvisional", receiver, **{"from": peer})
            return
        if model["transcript"][peer][peer] is None:
            raise fail(
                f"{case.path}: received Ready from participant {peer} "
                "before its observed MarkReady"
            )
        model["network"][peer][receiver] = digest
        push("SendReady", peer, to=receiver)
        if authority or model["cutDigest"][receiver] is not None:
            if model["cutDigest"][receiver] is None:
                model["cutDigest"][receiver] = digest
            if model["cutDigest"][receiver] != digest:
                raise fail(f"{case.path}: conflicting digest for participant {peer}")
            model["transcript"][receiver][peer] = digest
            model["provisional"][receiver][peer] = None
        elif expect_counted:
            raise fail(f"{case.path}: counted Ready without a locked digest")
        else:
            model["provisional"][receiver][peer] = digest
        model["network"][peer][receiver] = None
        push("DeliverReady", peer, to=receiver)

    for row in case.rows:
        action = row["action"]
        kind = action.get("kind")
        event = row
        local = event_local(event)
        if kind == "PrepareAdmitted":
            model["dropPhase"] = "Inventory"
            push("PrepareAdmitted", action["operation"]["coordinator"])
        elif kind == "PrepareRejected":
            push("PrepareRejected", action["operation"]["coordinator"])
        elif kind == "PhaseChanged":
            model["dropPhase"] = action["phase"]
            push("PhaseChanged", local)
        elif kind == "CutSelected":
            model["traceCut"] = action["cut"]
            push("CutSelected", local)
        elif kind == "DigestLocked":
            model["traceCut"] = action["cut"]
            push("DigestLocked", local)
        elif kind == "ReadyCounted":
            participant = action["participant"]
            digest = require_digest(action["digest"])
            if participant == local:
                if model["cutDigest"][local] is not None and model["cutDigest"][local] != digest:
                    raise fail(f"{case.path}: local MarkReady digest conflict")
                mark_ready(local, digest)
            else:
                deliver(
                    participant,
                    local,
                    digest,
                    action["authority"],
                    expect_counted=True,
                )
        elif kind == "ReadyProvisional":
            participant = action["participant"]
            digest = require_digest(action["digest"])
            if model["cutDigest"][local] is not None:
                raise fail(f"{case.path}: provisional event after a locked digest")
            deliver(participant, local, digest, False, expect_counted=False)
        elif kind == "ReadyDiscarded":
            participant = action["participant"]
            if model["provisional"][local][participant] is None:
                raise fail(f"{case.path}: discarded provisional is not present")
            model["provisional"][local][participant] = None
            push("DiscardMismatchedProvisional", local, **{"from": participant})
        elif kind == "BackfillInstalled":
            model["backfilled"] = action["installed"]
            push("BackfillInstalled", local)
        elif kind == "CommitApplied":
            digest = require_digest(event["state"]["digest"])
            if local == AUTHORITY:
                model["committed"][AUTHORITY] = digest
                push("Certify", AUTHORITY)
            else:
                if model["committed"][AUTHORITY] is None:
                    raise fail(
                        f"{case.path}: participant commit without an observed "
                        "authority certificate"
                    )
                model["committed"][local] = digest
                push("Accept", local)
        elif kind == "TargetFrozen":
            if action["handle"] not in model["frozen"]:
                model["frozen"].append(action["handle"])
            push("TargetFrozen", local)
        elif kind == "AttemptCleared":
            # The recorder resets every attempt-local projection field after a
            # committed attempt clears; committed target fences are
            # session-global and survive. The digest-gate network is not
            # observable by the recorder, so it is left unchanged.
            model["cutDigest"][local] = None
            model["provisional"][local] = {p: None for p in PARTICIPANTS}
            model["transcript"][local] = {p: None for p in PARTICIPANTS}
            model["committed"][local] = None
            model["dropPhase"] = "None"
            model["traceCut"] = 0
            model["backfilled"] = 0
            push("AttemptCleared", local)
        elif kind == "Activated":
            continue
        else:
            raise fail(f"{case.path}: unsupported action {kind!r}")
        assert_runtime_projection(case, event, model, digests)
    return rows


def render_module(name: str, rows: list[dict[str, Any]]) -> str:
    rendered = []
    for row in rows:
        fields = [f"action |-> \"{row['action']}\""]
        for key in ("peer", "to", "from"):
            if key in row:
                fields.append(f"{key} |-> {row[key]}")
        fields.append(f"state |-> {render_state(row['state'])}")
        rendered.append("    [" + ",\n     ".join(fields) + "]")
    return (
        f"---------------- MODULE {name} ----------------\n"
        "EXTENDS CoordinatedDropTrace\n\n"
        "TraceData == <<\n"
        + ",\n".join(rendered)
        + "\n>>\n\n"
        "=============================================================================\n"
    )


def render_config(fix_mode: str) -> str:
    return f"""SPECIFICATION TraceSpec

CONSTANT PARTICIPANTS = {{0, 1, 2}}
CONSTANT AUTHORITY = 0
CONSTANT FIX_MODE = "{fix_mode}"
CONSTANT MAX_CUT = 3
CONSTANT MAX_BACKFILL = 8
CONSTANT TRACE <- TraceData

INVARIANT TypeInvariant
INVARIANT TraceTypeInvariant

PROPERTY EventuallyTraceConsumed
"""


def run_tlc(
    name: str,
    rows: list[dict[str, Any]],
    jar: Path,
    fix_mode: str,
    timeout: int,
    expected_accept: bool,
    expected_stall: int | None = None,
) -> None:
    safe_name = re.sub(r"[^A-Za-z0-9_]", "_", name)
    fd, module_raw = tempfile.mkstemp(
        prefix=f"GeneratedCoordinatedDrop_{safe_name}_", suffix=".tla", dir=TLA_DIR
    )
    os.close(fd)
    module_path = Path(module_raw)
    module_name = module_path.stem
    config_path = module_path.with_suffix(".cfg")
    try:
        module_path.write_text(render_module(module_name, rows), encoding="utf-8")
        config_path.write_text(render_config(fix_mode), encoding="utf-8")
        with tempfile.TemporaryDirectory(prefix="coordinated_drop_states_") as metadir:
            command = [
                "java",
                "-Xmx1g",
                "-XX:+UseParallelGC",
                "-jar",
                str(jar),
                "-workers",
                "1",
                "-deadlock",
                "-lncheck",
                "final",
                "-metadir",
                metadir,
                "-config",
                str(config_path),
                str(module_path),
            ]
            started = time.monotonic()
            try:
                result = subprocess.run(
                    command,
                    cwd=TLA_DIR,
                    capture_output=True,
                    text=True,
                    timeout=timeout,
                    check=False,
                )
            except subprocess.TimeoutExpired as error:
                raise fail(f"{name}: TLC timed out after {timeout}s") from error
            duration = time.monotonic() - started
            output = result.stdout.rstrip("\n") + "\n" + result.stderr.rstrip("\n")
    finally:
        module_path.unlink(missing_ok=True)
        config_path.unlink(missing_ok=True)
        for artifact in TLA_DIR.glob(f"{module_name}_TTrace_*"):
            artifact.unlink(missing_ok=True)

    tool_errors = (
        "Parsing or semantic analysis failed",
        "Fatal errors while parsing",
        "Unexpected exception",
        "Tool failed",
        "Unable to access jarfile",
    )
    if any(marker in output for marker in tool_errors):
        raise fail(
            f"{name} [{fix_mode}]: TLC tool/parse failure\n" + output[-4000:]
        )
    if "states left on queue" in output and re.search(
        r"[1-9][0-9,]* states left on queue", output
    ):
        raise fail(
            f"{name} [{fix_mode}]: TLC left states on the queue\n" + output[-4000:]
        )

    success_line = "Model checking completed. No error has been found."
    expected_failure = "Error: Temporal property EventuallyTraceConsumed was violated."
    accepted = result.returncode == 0 and success_line in output
    rejected = result.returncode == 13 and expected_failure in output
    if expected_accept and not accepted:
        raise fail(
            f"{name} [{fix_mode}]: expected TLC acceptance (exit {result.returncode})\n"
            + output[-4000:]
        )
    if not expected_accept and not rejected:
        raise fail(
            f"{name} [{fix_mode}]: expected exit 13 with the trace-consumption "
            f"violation (exit {result.returncode})\n"
            + output[-4000:]
        )
    if expected_stall is not None:
        stalls = re.findall(r"traceIndex = (\d+)", output)
        actual_stall = int(stalls[-1]) if stalls else None
        if actual_stall != expected_stall:
            raise fail(
                f"{name} [{fix_mode}]: expected the trace to stall at "
                f"traceIndex {expected_stall}, found {actual_stall}\n"
                + output[-4000:]
            )
    print(f"  {name} [{fix_mode}] {'accepted' if expected_accept else 'rejected'} "
          f"in {duration:.2f}s")


def derive_digest_mutation(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Count a non-authority Ready without a locked digest."""
    prefix: list[dict[str, Any]] = []
    for row in rows:
        if row["action"] == "MarkReady" and row.get("peer") == 2:
            break
        if row["state"]["transcript"][2][2] is not None:
            break
        if row["state"]["cutDigest"][1] is not None:
            break
        prefix.append(row)
    if len(prefix) < 2:
        raise fail("runtime trace has no pre-Ready prefix to mutate")

    base = copy.deepcopy(prefix[-1])
    mark = copy.deepcopy(base)
    mark["action"] = "MarkReady"
    mark["peer"] = 2
    state = mark["state"]
    state["cutDigest"][2] = 0
    state["transcript"][2][2] = 0

    send = copy.deepcopy(mark)
    send["action"] = "SendReady"
    send["peer"] = 2
    send["to"] = 1
    state = send["state"]
    state["network"][2][1] = 0
    state["cutDigest"][1] = NONE
    state["transcript"][1][2] = NONE
    state["provisional"][1][2] = NONE

    deliver = copy.deepcopy(base)
    deliver["action"] = "DeliverReady"
    deliver["peer"] = 2
    deliver["to"] = 1
    state = deliver["state"]
    state["network"][2][1] = NONE
    state["cutDigest"][1] = 0
    state["cutDigest"][2] = 0
    state["transcript"][2][2] = 0
    state["transcript"][1][2] = 0
    state["provisional"][1][2] = NONE

    return copy.deepcopy(prefix) + [mark, send, deliver]


def derive_uncommitted_clear_mutation(
    rows: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], int]:
    """Clear a participant without its applied commit.

    The trace contract requires every clear to follow a committed attempt. This
    mutation drops the participant's ``Accept`` row and rewrites every later
    committed projection so the clear is the only disabled action. The caller
    asserts TLC stalls at the returned clear index, so the control cannot pass
    because of an earlier mismatch.
    """
    for index in range(len(rows) - 1, -1, -1):
        clear = rows[index]
        if clear["action"] != "AttemptCleared":
            continue
        peer = clear.get("peer")
        if peer == AUTHORITY:
            continue
        accept = next(
            (
                offset
                for offset in range(index - 1, -1, -1)
                if rows[offset]["action"] == "Accept"
                and rows[offset].get("peer") == peer
            ),
            None,
        )
        if accept is None:
            continue
        mutated = copy.deepcopy(rows[:accept])
        for row in copy.deepcopy(rows[accept + 1 :]):
            if row["action"] == "TargetFrozen" and row.get("peer") == peer:
                continue
            row["state"]["committed"][peer] = None
            mutated.append(row)
        clear_index = max(
            offset
            for offset, row in enumerate(mutated)
            if row["action"] == "AttemptCleared" and row.get("peer") == peer
        )
        return mutated, clear_index
    raise fail("runtime trace has no committed non-authority clear to mutate")


def produce_runtime_traces(output_dir: Path) -> None:
    environment = dict(os.environ)
    environment["FORTRESS_COORDINATED_DROP_TRACE_DIR"] = str(output_dir)
    result = subprocess.run(
        [
            "cargo",
            "test",
            "--features",
            "trace-validation",
            "--test",
            "simulation",
            "coordinated_drop_trace_validation",
            "--",
            "--nocapture",
        ],
        cwd=ROOT,
        env=environment,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    if result.returncode != 0:
        raise fail(
            "runtime coordinated-drop producer failed\n"
            + result.stdout[-4000:]
            + result.stderr[-2000:]
        )


def manifest_main_class(manifest: str) -> str | None:
    """Return the manifest's Main-Class value, including wrapped continuations.

    The JAR manifest format wraps long values at 72 bytes with continuation
    lines that start with a single space; the space is not part of the value.
    """
    lines = manifest.splitlines()
    for index, line in enumerate(lines):
        if not line.lower().startswith("main-class:"):
            continue
        value = line.split(":", 1)[1]
        for continuation in lines[index + 1 :]:
            if not continuation.startswith(" "):
                break
            value += continuation[1:]
        return value.strip()
    return None


def jar_problem(jar: Path) -> str | None:
    """Return the one-line diagnostic for an unusable TLA tools jar.

    The runtime traces are expensive to produce, so a missing, empty, truncated,
    corrupt, or non-tool jar is rejected before the producer or TLC runs. A jar
    is a ZIP archive: opening it checks the central directory, `testzip` reads
    every entry in chunks, and the manifest plus its declared `Main-Class` entry
    are checked with bounded reads so a crafted entry cannot exhaust memory.
    The main class comes from the archive's own manifest rather than a hardcoded
    `tlc2.TLC`, so a version bump that relocates it does not invalidate the
    guard; the pinned digest in `.tla-tools-digest` establishes the managed
    artifact's identity. The class name is validated before it selects an entry
    so a manifest cannot traverse outside the expected class path.
    `verify-tla.sh` skips the download when the cache sentinel matches, so the
    recovery text says to delete the bad file first. The sync-handshake wrapper
    returns 2 for a missing or empty jar; this wrapper keeps its existing exit 1
    for the missing-file contract (a documented, tested difference).
    """
    try:
        if not jar.is_file():
            return f"error: missing TLA tools jar at {jar}"
        if jar.stat().st_size == 0:
            return (
                f"error: empty TLA tools jar at {jar}; "
                "delete it so verify-tla.sh downloads a fresh copy"
            )
        with zipfile.ZipFile(jar) as archive:
            if archive.testzip() is not None:
                return (
                    f"error: corrupt TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            try:
                with archive.open("META-INF/MANIFEST.MF") as handle:
                    manifest_bytes = handle.read(MAX_JAR_MANIFEST_BYTES + 1)
            except KeyError:
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            if len(manifest_bytes) > MAX_JAR_MANIFEST_BYTES:
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            try:
                manifest = manifest_bytes.decode("utf-8")
            except UnicodeDecodeError:
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            main_class = manifest_main_class(manifest)
            if (
                main_class is None
                or len(main_class) > MAX_JAR_MAIN_CLASS_CHARS
                or JAVA_CLASS_NAME.fullmatch(main_class) is None
            ):
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            try:
                with archive.open(main_class.replace(".", "/") + ".class") as handle:
                    class_header = handle.read(4)
            except KeyError:
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
            if class_header != b"\xca\xfe\xba\xbe":
                return (
                    f"error: invalid TLA tools jar at {jar}; "
                    "delete it so verify-tla.sh downloads a fresh copy"
                )
    except OSError:
        return f"error: cannot read TLA tools jar at {jar}; check its permissions"
    except (
        RuntimeError,
        NotImplementedError,
        EOFError,
        zlib.error,
        lzma.LZMAError,
        zipfile.BadZipFile,
    ):
        return (
            f"error: invalid TLA tools jar at {jar}; "
            "delete it so verify-tla.sh downloads a fresh copy"
        )
    return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--jar", type=Path, default=DEFAULT_JAR)
    parser.add_argument("--trace-dir", type=Path, default=DEFAULT_TRACE_DIR)
    parser.add_argument("--no-produce", action="store_true")
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()

    problem = jar_problem(args.jar)
    if problem is not None:
        print(problem, file=sys.stderr)
        return 1
    # TLC runs with cwd=TLA_DIR, so a relative jar path must be resolved
    # against the caller's working directory first.
    jar = args.jar.resolve()

    try:
        if args.no_produce:
            trace_dir = args.trace_dir
        else:
            temporary = tempfile.TemporaryDirectory(prefix="coordinated_drop_traces_")
            trace_dir = Path(temporary.name)
            produce_runtime_traces(trace_dir)
        cases = {
            path.name: load_trace(path)
            for path in sorted(trace_dir.glob("*.ndjson"))
        }
        validate_runtime_traces(cases)
        digests = collect_digest_map(cases)
        normalized = {
            name: normalize(case, digests) for name, case in cases.items()
        }
        for name, rows in normalized.items():
            run_tlc(name, rows, jar, "AuthorityLocked", args.timeout, True)
            reject = derive_digest_mutation(rows)
            run_tlc(
                f"{name}-digest-mutation",
                reject,
                jar,
                "AuthorityLocked",
                args.timeout,
                False,
            )
            run_tlc(
                f"{name}-digest-mutation-control",
                reject,
                jar,
                "ProvisionalCounts",
                args.timeout,
                True,
            )
            uncommitted_clear, clear_index = derive_uncommitted_clear_mutation(
                rows
            )
            run_tlc(
                f"{name}-uncommitted-clear-mutation",
                uncommitted_clear,
                jar,
                "AuthorityLocked",
                args.timeout,
                False,
                expected_stall=clear_index,
            )
    except TraceError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print("Coordinated-drop trace contract: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
