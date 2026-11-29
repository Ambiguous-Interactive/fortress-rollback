#!/usr/bin/env python3
"""Tests for the weekly release delivery identity and check gates."""

from __future__ import annotations

import importlib.util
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
APP = "bot-auto-commit[bot]"


def _pr(**overrides: object) -> weekly_delivery.PullRequest:
    values: dict[str, object] = {
        "number": 42,
        "node_id": "PR_node",
        "state": "open",
        "draft": False,
        "head_sha": HEAD,
        "base_sha": BASE,
        "author": APP,
        "merged": False,
        "merge_commit": None,
    }
    values.update(overrides)
    return weekly_delivery.PullRequest(**values)  # type: ignore[arg-type]


def test_all_required_checks_must_be_present_and_passing() -> None:
    passing = [
        {"name": "CI Gate", "bucket": "pass"},
        {"name": "Verify prepared release state", "bucket": "pass"},
    ]
    assert weekly_delivery.required_checks_passed(passing)

    for broken in (
        passing[:1],
        [passing[0], {"name": "Verify prepared release state", "bucket": "pending"}],
        [passing[0], {"name": "Verify prepared release state", "bucket": "fail"}],
    ):
        assert not weekly_delivery.required_checks_passed(broken)


def test_malformed_required_check_list_fails_closed() -> None:
    with pytest.raises(weekly_delivery.DeliveryError):
        weekly_delivery.required_checks_passed({"name": "CI Gate"})
    with pytest.raises(weekly_delivery.DeliveryError):
        weekly_delivery.required_checks_passed([{"name": "CI Gate"}])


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
