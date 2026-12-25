#!/usr/bin/env python3
"""Regression tests for the safe merge-queue enqueue helper (#614)."""

from __future__ import annotations

import json
import os
import stat
import subprocess
import time
from pathlib import Path

SCRIPT_PATH = Path(__file__).resolve().parent.parent / "ci" / "merge-pr.sh"

STUB_GH = """#!/usr/bin/env python3
import json
import os
import sys
from pathlib import Path

args = sys.argv[1:]
log_path = Path(os.environ["MERGE_PR_GH_LOG"])
with log_path.open("a", encoding="utf-8") as log:
    log.write(json.dumps(args) + "\\n")

scenario = json.loads(Path(os.environ["MERGE_PR_GH_SCENARIO"]).read_text())
state_dir = Path(os.environ["MERGE_PR_GH_STATE"])

if args[:2] == ["repo", "view"]:
    print(json.dumps({"nameWithOwner": scenario["repo"]}))
    sys.exit(0)

if args and args[0] == "api":
    if args[1] != "graphql":
        print(f"expected a GraphQL call, got: {args!r}", file=sys.stderr)
        sys.exit(2)
    query_arg = next(
        (argument for argument in args if argument.startswith("query=")), ""
    )
    if any(argument.startswith("id=") for argument in args):
        if "enqueuePullRequest" not in query_arg or "expectedHeadOid" not in query_arg:
            print(f"unexpected enqueue mutation: {query_arg!r}", file=sys.stderr)
            sys.exit(2)
        error = scenario.get("enqueue_error")
        if error:
            print(error, file=sys.stderr)
            sys.exit(1)
        print(json.dumps(scenario["enqueue"]))
        sys.exit(0)

    if "pullRequest(number:$number)" not in query_arg:
        print(f"unexpected read query: {query_arg!r}", file=sys.stderr)
        sys.exit(2)
    index_path = state_dir / "query.idx"
    index = int(index_path.read_text(encoding="utf-8")) if index_path.exists() else 0
    states = scenario["pr_states"]
    state = states[min(index, len(states) - 1)]
    index_path.write_text(str(index + 1), encoding="utf-8")
    print(json.dumps({"data": {"repository": {"pullRequest": state}}}))
    sys.exit(0)

print(f"unexpected gh invocation: {args!r}", file=sys.stderr)
sys.exit(2)
"""


def _pr(
    state: str = "OPEN",
    *,
    draft: bool = False,
    merge_state: str = "CLEAN",
    queue_state: str | None = None,
    merged_at: str | None = None,
) -> dict[str, object]:
    return {
        "id": "PR_node_id",
        "number": 614,
        "state": state,
        "isDraft": draft,
        "mergeStateStatus": merge_state,
        "mergedAt": merged_at,
        "url": "https://example.test/pull/614",
        "headRefName": "test/614-safe-merge",
        "headRefOid": "head_sha",
        "baseRefName": "main",
        "mergeQueueEntry": (
            None if queue_state is None else {"state": queue_state, "position": 1}
        ),
    }


def _merged() -> dict[str, object]:
    return _pr("MERGED", merge_state="UNKNOWN", merged_at="2026-12-03T03:00:00Z")


def _run(
    tmp_path: Path,
    *,
    pr_states: list[dict[str, object]],
    enqueue: dict[str, object] | None = None,
    enqueue_error: str | None = None,
    repo: str = "example/fortress-rollback",
    cli: tuple[str, ...] = (),
    # A test that is not about the timeout ends on a PR state, so a long one costs nothing. A short
    # one failed on a busy machine, and these tests gate every pull request (#1214).
    timeout: str = "60",
    poll: str = "1",
) -> tuple[subprocess.CompletedProcess[str], list[list[str]]]:
    gh_stub = tmp_path / "gh"
    gh_stub.write_text(STUB_GH, encoding="utf-8")
    gh_stub.chmod(gh_stub.stat().st_mode | stat.S_IEXEC)

    scenario_path = tmp_path / "scenario.json"
    scenario_path.write_text(
        json.dumps(
            {
                "repo": repo,
                "pr_states": pr_states,
                "enqueue": enqueue
                or {
                    "data": {
                        "enqueuePullRequest": {
                            "mergeQueueEntry": {
                                "state": "AWAITING_CHECKS",
                                "position": 1,
                            }
                        }
                    }
                },
                "enqueue_error": enqueue_error,
            }
        ),
        encoding="utf-8",
    )
    log_path = tmp_path / "gh.log"
    state_dir = tmp_path / "state"
    state_dir.mkdir(exist_ok=True)

    env = os.environ.copy()
    env.update(
        {
            "PATH": f"{tmp_path}:{env['PATH']}",
            "MERGE_PR_GH_LOG": str(log_path),
            "MERGE_PR_GH_SCENARIO": str(scenario_path),
            "MERGE_PR_GH_STATE": str(state_dir),
            "GH_TOKEN": "fake-token",
        }
    )
    result = subprocess.run(
        [
            str(SCRIPT_PATH),
            "--timeout",
            timeout,
            "--poll",
            poll,
            *cli,
            "614",
        ],
        check=False,
        capture_output=True,
        text=True,
        env=env,
    )
    calls = (
        [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines()]
        if log_path.exists()
        else []
    )
    return result, calls


def _assert_never_merges_directly(calls: list[list[str]]) -> None:
    for call in calls:
        assert call[:2] != ["pr", "merge"], f"unsafe direct merge call: {call!r}"
        if call and call[0] == "api":
            assert call[1] == "graphql", f"non-GraphQL API call: {call!r}"
            joined = " ".join(call)
            assert "/merge" not in joined, f"rest merge endpoint call: {call!r}"
            assert "-X" not in call and "--method" not in call, (
                f"explicit HTTP method call: {call!r}"
            )


def test_enqueues_clean_pr_and_reports_merged(tmp_path: Path) -> None:
    enqueued = _pr(queue_state="AWAITING_CHECKS")
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), enqueued, _merged()],
    )

    assert result.returncode == 0, result.stderr
    assert "Enqueuing PR #614" in result.stdout
    assert "merged at 2026-12-03T03:00:00Z" in result.stdout
    _assert_never_merges_directly(calls)
    mutations = [call for call in calls if any(arg.startswith("id=") for arg in call)]
    assert len(mutations) == 1
    assert any("enqueuePullRequest" in arg for arg in mutations[0])
    assert "expectedHeadOid=head_sha" in mutations[0]


def test_already_merged_is_success_without_enqueue(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, pr_states=[_merged()])

    assert result.returncode == 0, result.stderr
    assert "already merged" in result.stdout
    assert not any(arg.startswith("id=") for call in calls for arg in call)
    _assert_never_merges_directly(calls)


def test_already_queued_pr_is_not_enqueued_again(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(queue_state="AWAITING_CHECKS"), _merged()],
    )

    assert result.returncode == 0, result.stderr
    assert "merged at" in result.stdout
    assert not any(arg.startswith("id=") for call in calls for arg in call)
    _assert_never_merges_directly(calls)


def test_merged_state_without_merged_at_is_refused(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr("MERGED", merge_state="UNKNOWN", merged_at=None)],
    )

    assert result.returncode == 1
    assert "without mergedAt" in result.stderr
    _assert_never_merges_directly(calls)


def test_failed_enqueue_with_existing_entry_is_adopted(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS"), _merged()],
        enqueue_error="GraphQL: connection reset",
    )

    assert result.returncode == 0, result.stderr
    assert "merged at" in result.stdout
    _assert_never_merges_directly(calls)


def test_closed_during_queue_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr("CLOSED", merge_state="UNKNOWN")],
    )

    assert result.returncode == 1
    assert "closed before merging" in result.stderr
    assert "may already be deleted" in result.stderr
    _assert_never_merges_directly(calls)


def test_leaving_queue_without_merge_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS"), _pr()],
    )

    assert result.returncode == 1
    assert "left the merge queue without merging" in result.stderr
    _assert_never_merges_directly(calls)


def test_queue_entry_disappearing_before_merge_is_tolerated(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS"), _pr(), _merged()],
    )

    assert result.returncode == 0, result.stderr
    assert "rechecking the PR state" in result.stdout
    assert "merged at" in result.stdout
    _assert_never_merges_directly(calls)


def test_transition_grace_survives_the_timeout_boundary(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS"), _pr(), _merged()],
        # An equal poll puts the missing-entry grace at remaining == 0, which is
        # the boundary the old `remaining > 0` gate broke (#765). The first read
        # must finish before the timeout, so leave a busy machine some seconds.
        timeout="5",
        poll="5",
    )

    assert result.returncode == 0, result.stderr
    assert "rechecking the PR state" in result.stdout
    assert "merged at" in result.stdout
    _assert_never_merges_directly(calls)


def test_queue_reentry_gets_another_transition_grace(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[
            _pr(),
            _pr(queue_state="AWAITING_CHECKS"),
            _pr(),
            _pr(queue_state="AWAITING_CHECKS"),
            _pr(),
            _merged(),
        ],
    )

    assert result.returncode == 0, result.stderr
    assert result.stdout.count("rechecking the PR state") == 2
    assert "merged at" in result.stdout
    _assert_never_merges_directly(calls)


def test_unmergeable_queue_entry_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="UNMERGEABLE")],
    )

    assert result.returncode == 1
    assert "UNMERGEABLE" in result.stderr
    _assert_never_merges_directly(calls)


def test_non_clean_pr_is_refused_without_enqueue(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, pr_states=[_pr(merge_state="BLOCKED")])

    assert result.returncode == 1
    assert "not CLEAN" in result.stderr
    assert "BLOCKED" in result.stderr
    assert not any(arg.startswith("id=") for call in calls for arg in call)
    _assert_never_merges_directly(calls)


def test_draft_pr_is_refused(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, pr_states=[_pr(draft=True)])

    assert result.returncode == 1
    assert "draft" in result.stderr
    assert not any(arg.startswith("id=") for call in calls for arg in call)
    _assert_never_merges_directly(calls)


def test_timeout_reports_still_queued_and_keeps_branch(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS")],
        timeout="1",
        poll="1",
    )

    assert result.returncode == 2
    assert "did not merge" in result.stderr
    assert "test/614-safe-merge" in result.stderr
    _assert_never_merges_directly(calls)


def test_poll_interval_never_overshoots_the_timeout(tmp_path: Path) -> None:
    started = time.monotonic()
    result, _calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr(queue_state="AWAITING_CHECKS")],
        timeout="1",
        poll="60",
    )
    elapsed = time.monotonic() - started

    assert result.returncode == 2
    assert "did not merge" in result.stderr
    assert elapsed < 10, f"helper overshot a 1s timeout by {elapsed:.1f}s"


def test_enqueue_error_without_queue_entry_fails(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr()],
        enqueue_error="GraphQL: enqueuePullRequest is not available",
    )

    assert result.returncode == 1
    assert "enqueue failed" in result.stderr
    assert "enqueuePullRequest is not available" in result.stderr
    _assert_never_merges_directly(calls)


def test_merge_during_enqueue_recovery_is_success(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _merged()],
        enqueue_error="GraphQL: connection reset",
    )

    assert result.returncode == 0, result.stderr
    assert "merged at" in result.stdout
    _assert_never_merges_directly(calls)


def test_enqueue_without_queue_entry_fails(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_pr(), _pr()],
        enqueue={"data": {"enqueuePullRequest": {"mergeQueueEntry": None}}},
    )

    assert result.returncode == 1
    assert "no merge-queue entry" in result.stderr
    _assert_never_merges_directly(calls)


def test_repo_override_skips_repository_discovery(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        pr_states=[_merged()],
        cli=("--repo", "example/fortress-rollback"),
    )

    assert result.returncode == 0, result.stderr
    assert calls[0][:2] == ["api", "graphql"]
    _assert_never_merges_directly(calls)


def test_missing_pr_number_is_a_usage_error(tmp_path: Path) -> None:
    gh_stub = tmp_path / "gh"
    gh_stub.write_text(STUB_GH, encoding="utf-8")
    gh_stub.chmod(gh_stub.stat().st_mode | stat.S_IEXEC)
    result = subprocess.run(
        [str(SCRIPT_PATH)],
        check=False,
        capture_output=True,
        text=True,
        env={**os.environ, "PATH": f"{tmp_path}:{os.environ['PATH']}"},
    )

    assert result.returncode == 64
    assert "pull request number is required" in result.stderr


def test_invalid_timeout_is_a_usage_error(tmp_path: Path) -> None:
    result, _calls = _run(
        tmp_path,
        pr_states=[_merged()],
        timeout="0",
    )

    assert result.returncode == 64
    assert "--timeout must be a positive integer" in result.stderr


def test_oversized_arithmetic_values_are_rejected_before_math(tmp_path: Path) -> None:
    timeout_result, _calls = _run(
        tmp_path,
        pr_states=[_merged()],
        timeout="999999999999999999999999",
    )
    assert timeout_result.returncode == 64
    assert "--timeout must be at most" in timeout_result.stderr

    poll_result, _calls = _run(
        tmp_path,
        pr_states=[_merged()],
        poll="999999999999999999999999",
    )
    assert poll_result.returncode == 64
    assert "--poll must be at most" in poll_result.stderr
