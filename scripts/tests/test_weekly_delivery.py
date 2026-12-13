#!/usr/bin/env python3
"""Tests for the weekly release delivery identity and workflow gates."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "release" / "weekly_delivery.py"
sys.path.insert(0, str(SCRIPT.parent))
SPEC = importlib.util.spec_from_file_location("weekly_delivery", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
weekly_delivery = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = weekly_delivery
SPEC.loader.exec_module(weekly_delivery)

HEAD = "a" * 40
BASE = "b" * 40
BRANCH = "release/v1.3.0"
APP = "bot-auto-commit[bot]"


def _pr(**overrides: object) -> weekly_delivery.PullRequest:
    values: dict[str, object] = {
        "number": 42,
        "node_id": "PR_node",
        "state": "open",
        "draft": False,
        "head_sha": HEAD,
        "head_ref": BRANCH,
        "base_sha": BASE,
        "author": APP,
        "merged": False,
        "merge_commit": None,
    }
    values.update(overrides)
    return weekly_delivery.PullRequest(**values)  # type: ignore[arg-type]


def _run(
    *,
    workflow_event: str = "pull_request",
    status: str = "completed",
    conclusion: str = "success",
    pull_requests: list[dict[str, int]] | None = None,
    started_at: str = "2026-12-06T09:26:00Z",
) -> dict[str, object]:
    return {
        "head_sha": HEAD,
        "head_branch": BRANCH,
        "event": workflow_event,
        "status": status,
        "conclusion": conclusion,
        "pull_requests": (
            [{"number": 42}] if pull_requests is None else pull_requests
        ),
        "run_started_at": started_at,
        "run_attempt": 1,
        "run_number": 1,
        "html_url": "https://example.invalid/run",
    }


def test_exact_release_pr_identity_is_required() -> None:
    weekly_delivery.verify_pr(
        _pr(),
        expected_number=42,
        expected_head=HEAD,
        expected_base=BASE,
        expected_author=APP,
    )


@pytest.mark.parametrize(
    "pr",
    [
        _pr(number=43),
        _pr(state="closed"),
        _pr(draft=True),
        _pr(head_sha="c" * 40),
        _pr(base_sha="d" * 40),
        _pr(author="mallory"),
    ],
)
def test_mismatched_release_pr_is_rejected(
    pr: weekly_delivery.PullRequest,
) -> None:
    with pytest.raises(weekly_delivery.DeliveryError):
        weekly_delivery.verify_pr(
            pr,
            expected_number=42,
            expected_head=HEAD,
            expected_base=BASE,
            expected_author=APP,
        )


def test_author_check_is_optional() -> None:
    weekly_delivery.verify_pr(
        _pr(author="someone"),
        expected_number=42,
        expected_head=HEAD,
        expected_base=BASE,
        expected_author=None,
    )


def test_legacy_workflow_token_author_survives_app_migration() -> None:
    weekly_delivery.verify_pr(
        _pr(author="github-actions[bot]"),
        expected_number=42,
        expected_head=HEAD,
        expected_base=BASE,
        expected_author=APP,
    )


def test_closed_unmerged_pr_is_rejected() -> None:
    with pytest.raises(weekly_delivery.DeliveryError, match="not open and ready"):
        weekly_delivery.verify_pr(
            _pr(state="closed"),
            expected_number=42,
            expected_head=HEAD,
            expected_base=BASE,
            expected_author=APP,
            allow_merged=True,
        )


def test_required_workflows_use_exact_pr_associated_runs(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[tuple[str, str, str]] = []

    def fake_runs(
        _repository: str, workflow: str, *, branch: str, head: str
    ) -> list[object]:
        calls.append((workflow, branch, head))
        event = (
            "pull_request"
            if workflow == "ci-pr.yml"
            else "pull_request_target"
        )
        return [_run(workflow_event=event)]

    monkeypatch.setattr(weekly_delivery, "_workflow_runs", fake_runs)

    passed, pending = weekly_delivery.required_workflows_passed(
        "owner/repo", number=42, branch=BRANCH, head=HEAD
    )

    assert passed is True
    assert pending == []
    assert calls == [
        ("ci-pr.yml", BRANCH, HEAD),
        ("ci-release-state.yml", BRANCH, HEAD),
    ]


def test_failed_workflow_fails_fast(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def fake_runs(
        _repository: str, workflow: str, *, branch: str, head: str
    ) -> list[object]:
        event = (
            "pull_request"
            if workflow == "ci-pr.yml"
            else "pull_request_target"
        )
        conclusion = "failure" if workflow == "ci-release-state.yml" else "success"
        return [_run(workflow_event=event, conclusion=conclusion)]

    monkeypatch.setattr(weekly_delivery, "_workflow_runs", fake_runs)

    with pytest.raises(
        weekly_delivery.DeliveryError,
        match="ci-release-state.yml concluded failure on PR #42",
    ):
        weekly_delivery.required_workflows_passed(
            "owner/repo", number=42, branch=BRANCH, head=HEAD
        )


def test_missing_workflow_is_pending_with_diagnostic(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: [],
    )

    passed, pending = weekly_delivery.required_workflows_passed(
        "owner/repo", number=42, branch=BRANCH, head=HEAD
    )

    assert passed is False
    assert any("ci-pr.yml: no run" in item for item in pending)
    assert any("ci-release-state.yml: no run" in item for item in pending)


def test_newer_failed_attempt_wins(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    runs = [
        _run(started_at="2026-12-06T09:00:00Z", conclusion="success"),
        _run(started_at="2026-12-06T09:10:00Z", conclusion="failure"),
    ]
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: runs,
    )

    with pytest.raises(weekly_delivery.DeliveryError, match="concluded failure"):
        weekly_delivery._workflow_gate(
            "owner/repo",
            weekly_delivery.REQUIRED_WORKFLOWS[0],
            number=42,
            branch=BRANCH,
            head=HEAD,
        )


def test_run_for_another_pr_is_ignored(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: [_run(pull_requests=[{"number": 99}])],
    )

    assert (
        weekly_delivery._latest_workflow_run(
            "owner/repo",
            weekly_delivery.REQUIRED_WORKFLOWS[0],
            number=42,
            branch=BRANCH,
            head=HEAD,
        )
        is None
    )


def test_workflow_dispatch_run_cannot_satisfy_release_gate(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Dispatch metadata names the ref tip, not the workflow's verified input."""
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: [
            _run(workflow_event="workflow_dispatch")
        ],
    )

    run = weekly_delivery._latest_workflow_run(
        "owner/repo",
        weekly_delivery.REQUIRED_WORKFLOWS[1],
        number=42,
        branch=BRANCH,
        head=HEAD,
    )

    assert run is None
    detail = weekly_delivery._workflow_gate(
        "owner/repo",
        weekly_delivery.REQUIRED_WORKFLOWS[1],
        number=42,
        branch=BRANCH,
        head=HEAD,
    )
    assert "no run" in detail


def test_unknown_conclusion_fails_closed(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: [_run(conclusion="future_state")],
    )

    with pytest.raises(weekly_delivery.DeliveryError, match="unsupported conclusion"):
        weekly_delivery._workflow_gate(
            "owner/repo",
            weekly_delivery.REQUIRED_WORKFLOWS[0],
            number=42,
            branch=BRANCH,
            head=HEAD,
        )


def test_wait_detects_workflow_failure_without_pr_check_rollup(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The Dec 6 incident: dispatched runs exist but the PR rollup is empty."""
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: _pr(),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )

    def fake_runs(
        _repository: str, workflow: str, *, branch: str, head: str
    ) -> list[object]:
        if workflow == "ci-pr.yml":
            return [_run(workflow_event="pull_request")]
        return [
            _run(
                workflow_event="pull_request_target",
                conclusion="failure",
            )
        ]

    monkeypatch.setattr(weekly_delivery, "_workflow_runs", fake_runs)
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)

    with pytest.raises(
        weekly_delivery.DeliveryError,
        match="ci-release-state.yml concluded failure",
    ):
        weekly_delivery.wait_for_checks(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            timeout_minutes=45,
        )


def test_wait_timeout_lists_pending_workflows(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: _pr(),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_workflow_runs",
        lambda *_args, **_kwargs: [],
    )
    ticks = iter([0.0, 0.0, 0.0, 1000.0])
    monkeypatch.setattr(
        weekly_delivery.time,
        "monotonic",
        lambda: next(ticks, 1000.0),
    )
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)

    with pytest.raises(
        weekly_delivery.DeliveryError,
        match="last pending: ci-pr.yml: no run",
    ):
        weekly_delivery.wait_for_checks(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            timeout_minutes=1,
        )


def test_base_movement_fails_before_enqueue() -> None:
    original = weekly_delivery._api
    try:
        weekly_delivery._api = lambda *_args, **_kwargs: {
            "object": {"sha": "c" * 40}
        }
        with pytest.raises(
            weekly_delivery.DeliveryError,
            match="moved from .* rerun preparation",
        ):
            weekly_delivery.verify_base_unchanged(
                "owner/repo",
                default_branch="main",
                expected_base=BASE,
            )
    finally:
        weekly_delivery._api = original


def test_only_the_enqueue_mutation_uses_the_enqueue_token(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """GITHUB_TOKEN can create a queue entry, but its events start no
    `merge_group` runs, so the entry never validates. The enqueue goes out
    with the App token; every read keeps the workflow's own credentials."""
    merged_sha = "c" * 40
    reads = iter([_pr(), _pr(merged=True, merge_commit=merged_sha)])
    monkeypatch.setattr(weekly_delivery, "read_pr", lambda *_a, **_k: next(reads))
    monkeypatch.setattr(
        weekly_delivery, "verify_base_unchanged", lambda *_a, **_k: None
    )
    monkeypatch.setattr(
        weekly_delivery, "required_workflows_passed", lambda *_a, **_k: (True, [])
    )
    monkeypatch.setattr(weekly_delivery, "_tree", lambda *_a, **_k: "tree")
    monkeypatch.setattr(
        weekly_delivery, "merge_queue_entry_state", lambda *_a, **_k: "QUEUED"
    )
    monkeypatch.setattr(
        weekly_delivery, "_verify_merged_source", lambda *_a, **_k: merged_sha
    )
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)
    calls: list[tuple[str, str | None]] = []

    def fake_api(path: str, **kwargs: object) -> object:
        payload = kwargs.get("payload")
        query = str(payload.get("query", "")) if isinstance(payload, dict) else ""
        calls.append((query or path, kwargs.get("token")))  # type: ignore[arg-type]
        if "enqueuePullRequest" in query:
            return {"data": {"enqueuePullRequest": {"mergeQueueEntry": {}}}}
        # queue_is_empty runs for real: an empty queue.
        return {"data": {"repository": {"mergeQueue": None}}}

    monkeypatch.setattr(weekly_delivery, "_api", fake_api)

    weekly_delivery.merge_pr(
        "owner/repo",
        number=42,
        head=HEAD,
        base=BASE,
        author=APP,
        repo_root=Path("."),
        default_branch="main",
        timeout_minutes=1,
        enqueue_token="app-token",
    )

    enqueues = [token for call, token in calls if "enqueuePullRequest" in call]
    reads = [token for call, token in calls if "enqueuePullRequest" not in call]
    assert enqueues == ["app-token"]
    assert reads, "the merge-queue read must go through _api for this test to mean anything"
    assert all(token is None for token in reads), reads


def test_api_sends_an_explicit_token_only_to_its_own_call(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    seen: list[str | None] = []

    def fake_run(
        args: list[str],
        *,
        input_text: str | None = None,
        env: dict[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        seen.append(None if env is None else env.get("GH_TOKEN"))
        return subprocess.CompletedProcess(args, 0, stdout="{}", stderr="")

    monkeypatch.setattr(weekly_delivery, "_run", fake_run)
    monkeypatch.setenv("GH_TOKEN", "workflow-token")

    weekly_delivery._api("graphql", method="POST", payload={}, token="app-token")
    weekly_delivery._api("repos/owner/repo")

    assert seen == ["app-token", None]


def test_merge_command_reads_the_enqueue_token_from_the_environment(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    received: dict[str, object] = {}

    def fake_merge_pr(*_args: object, **kwargs: object) -> str:
        received.update(kwargs)
        return "d" * 40

    monkeypatch.setattr(weekly_delivery, "merge_pr", fake_merge_pr)
    monkeypatch.setenv("ENQUEUE_GH_TOKEN", "app-token")

    monkeypatch.setattr(
        sys,
        "argv",
        [
            "weekly_delivery.py",
            "merge",
            "--repository",
            "owner/repo",
            "--pr",
            "42",
            "--head",
            HEAD,
            "--base",
            BASE,
        ],
    )

    assert weekly_delivery.main() == 0
    assert received["enqueue_token"] == "app-token"


def test_merge_queue_ejection_is_reported(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: _pr(),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "required_workflows_passed",
        lambda *_args, **_kwargs: (True, []),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "queue_is_empty",
        lambda *_args, **_kwargs: True,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_tree",
        lambda *_args, **_kwargs: "tree",
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_api",
        lambda *_args, **_kwargs: {"data": {"enqueuePullRequest": {}}},
    )
    monkeypatch.setattr(
        weekly_delivery,
        "merge_queue_entry_state",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)

    with pytest.raises(
        weekly_delivery.DeliveryError,
        match="for 3 consecutive polls",
    ):
        weekly_delivery.merge_pr(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            repo_root=Path("."),
            default_branch="main",
            timeout_minutes=1,
        )


def test_transient_queue_entry_disappearance_recovers(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    merged_sha = "c" * 40
    reads = iter(
        [
            _pr(),
            _pr(),
            _pr(),
            _pr(),
            _pr(),
            _pr(),
            _pr(),
            _pr(state="closed", merged=True, merge_commit=merged_sha),
        ]
    )
    entries = iter(["QUEUED", None, None, "QUEUED"])
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: next(reads),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "required_workflows_passed",
        lambda *_args, **_kwargs: (True, []),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "queue_is_empty",
        lambda *_args, **_kwargs: True,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_tree",
        lambda *_args, **_kwargs: "tree",
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_api",
        lambda *_args, **_kwargs: {"data": {"enqueuePullRequest": {}}},
    )
    monkeypatch.setattr(
        weekly_delivery,
        "merge_queue_entry_state",
        lambda *_args, **_kwargs: next(entries, None),
    )
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)
    monkeypatch.setattr(
        weekly_delivery,
        "_run",
        lambda *_args, **_kwargs: subprocess.CompletedProcess([], 0),
    )

    assert (
        weekly_delivery.merge_pr(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            repo_root=Path("."),
            default_branch="main",
            timeout_minutes=1,
        )
        == merged_sha
    )


def test_queue_grace_resets_after_present_entry(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    merged_sha = "c" * 40
    reads = iter([_pr() for _ in range(11)] + [
        _pr(state="closed", merged=True, merge_commit=merged_sha)
    ])
    entries = iter(["QUEUED", None, None, "QUEUED", None, None])
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: next(reads),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "required_workflows_passed",
        lambda *_args, **_kwargs: (True, []),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "queue_is_empty",
        lambda *_args, **_kwargs: True,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_tree",
        lambda *_args, **_kwargs: "tree",
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_api",
        lambda *_args, **_kwargs: {"data": {"enqueuePullRequest": {}}},
    )
    monkeypatch.setattr(
        weekly_delivery,
        "merge_queue_entry_state",
        lambda *_args, **_kwargs: next(entries, None),
    )
    monkeypatch.setattr(weekly_delivery.time, "sleep", lambda _seconds: None)
    monkeypatch.setattr(
        weekly_delivery,
        "_run",
        lambda *_args, **_kwargs: subprocess.CompletedProcess([], 0),
    )

    assert (
        weekly_delivery.merge_pr(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            repo_root=Path("."),
            default_branch="main",
            timeout_minutes=1,
        )
        == merged_sha
    )


def test_already_merged_pr_is_success(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    merged_sha = "c" * 40
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: _pr(
            state="closed",
            merged=True,
            merge_commit=merged_sha,
        ),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_tree",
        lambda *_args, **_kwargs: "tree",
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_run",
        lambda *_args, **_kwargs: subprocess.CompletedProcess([], 0),
    )

    assert (
        weekly_delivery.merge_pr(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            repo_root=Path("."),
            default_branch="main",
            timeout_minutes=1,
        )
        == merged_sha
    )


def test_merge_completed_between_reads_is_not_reported_as_ejection(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    merged_sha = "c" * 40
    reads = iter(
        [
            _pr(),
            _pr(),
            _pr(state="closed", merged=True, merge_commit=merged_sha),
        ]
    )
    monkeypatch.setattr(
        weekly_delivery,
        "read_pr",
        lambda *_args, **_kwargs: next(reads),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "verify_base_unchanged",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "required_workflows_passed",
        lambda *_args, **_kwargs: (True, []),
    )
    monkeypatch.setattr(
        weekly_delivery,
        "queue_is_empty",
        lambda *_args, **_kwargs: True,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_tree",
        lambda *_args, **_kwargs: "tree",
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_api",
        lambda *_args, **_kwargs: {"data": {"enqueuePullRequest": {}}},
    )
    monkeypatch.setattr(
        weekly_delivery,
        "merge_queue_entry_state",
        lambda *_args, **_kwargs: None,
    )
    monkeypatch.setattr(
        weekly_delivery,
        "_run",
        lambda *_args, **_kwargs: subprocess.CompletedProcess([], 0),
    )

    assert (
        weekly_delivery.merge_pr(
            "owner/repo",
            number=42,
            head=HEAD,
            base=BASE,
            author=APP,
            repo_root=Path("."),
            default_branch="main",
            timeout_minutes=1,
        )
        == merged_sha
    )


def test_merge_queue_emptiness_is_explicit(monkeypatch: pytest.MonkeyPatch) -> None:
    def empty(*_args: object, **_kwargs: object) -> object:
        return {"data": {"repository": {"mergeQueue": {"entries": {"nodes": []}}}}}

    monkeypatch.setattr(weekly_delivery, "_api", empty)
    assert weekly_delivery.queue_is_empty("owner/repo", "main")

    def busy(*_args: object, **_kwargs: object) -> object:
        return {
            "data": {
                "repository": {"mergeQueue": {"entries": {"nodes": [{"position": 1}]}}}
            }
        }

    monkeypatch.setattr(weekly_delivery, "_api", busy)
    assert not weekly_delivery.queue_is_empty("owner/repo", "main")


def test_merge_queue_lookup_fails_closed_on_graphql_errors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        weekly_delivery,
        "_api",
        lambda *_args, **_kwargs: {"errors": [{"message": "denied"}]},
    )
    with pytest.raises(weekly_delivery.DeliveryError):
        weekly_delivery.queue_is_empty("owner/repo", "main")
