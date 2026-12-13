#!/usr/bin/env python3
"""Wait for, merge, and dispatch the verified weekly release pull request."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import cast
from urllib.parse import quote, urlencode

STRICT_SHA = re.compile(r"^[0-9a-f]{40}$")
# A merge-queue entry can briefly disappear during a dequeue/re-enqueue or a
# queue rebuild. Do not report an ejection until it stays missing across this
# many polls; the loop still re-reads the PR for a completed merge first.
QUEUE_ENTRY_GRACE_POLLS = 3
FAILED_CONCLUSIONS = frozenset(
    {
        "failure",
        "cancelled",
        "timed_out",
        "action_required",
        "startup_failure",
        "stale",
    }
)


class DeliveryError(RuntimeError):
    """The release pull request cannot be delivered safely."""


@dataclass(frozen=True)
class RequiredWorkflow:
    """One workflow whose latest PR run gates delivery."""

    filename: str
    events: frozenset[str]


REQUIRED_WORKFLOWS = (
    RequiredWorkflow("ci-pr.yml", frozenset({"pull_request"})),
    RequiredWorkflow("ci-release-state.yml", frozenset({"pull_request_target"})),
)


@dataclass(frozen=True)
class PullRequest:
    """The canonical delivery identity of the release pull request."""

    number: int
    node_id: str
    state: str
    draft: bool
    head_sha: str
    head_ref: str
    base_sha: str
    author: str
    merged: bool
    merge_commit: str | None


def _run(
    args: list[str],
    *,
    input_text: str | None = None,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            args,
            input=input_text,
            capture_output=True,
            text=True,
            check=False,
            env=env,
        )
    except OSError as error:
        raise DeliveryError(f"could not start {args[0]}: {error}") from error


def _api(
    path: str,
    *,
    method: str = "GET",
    payload: dict[str, object] | None = None,
    token: str | None = None,
) -> object:
    """Call `gh api`; `token` replaces `GH_TOKEN` for this one call only."""
    args = ["gh", "api", "--method", method, path]
    input_text = None
    if payload is not None:
        args.extend(["--input", "-"])
        input_text = json.dumps(payload)
    env = None if token is None else {**os.environ, "GH_TOKEN": token}
    result = _run(args, input_text=input_text, env=env)
    if result.returncode != 0:
        raise DeliveryError(
            f"gh api {method} {path} failed: {(result.stderr or result.stdout).strip()}"
        )
    output = result.stdout.strip()
    if not output:
        return None
    try:
        return json.loads(output)
    except json.JSONDecodeError as error:
        raise DeliveryError(
            f"gh api {method} {path} returned invalid JSON: {error}"
        ) from error


def read_pr(repository: str, number: int) -> PullRequest:
    """Read and strictly shape one pull request."""
    raw = _api(f"repos/{repository}/pulls/{number}")
    if not isinstance(raw, dict):
        raise DeliveryError("pull request lookup returned a non-object")
    try:
        head = raw["head"]
        base = raw["base"]
        user = raw["user"]
        merge_commit = raw.get("merge_commit_sha")
        return PullRequest(
            number=int(raw["number"]),
            node_id=str(raw["node_id"]),
            state=str(raw["state"]),
            draft=bool(raw["draft"]),
            head_sha=str(head["sha"]),
            head_ref=str(head["ref"]),
            base_sha=str(base["sha"]),
            author=str(user["login"]),
            merged=raw.get("merged_at") is not None,
            merge_commit=str(merge_commit) if merge_commit else None,
        )
    except (KeyError, TypeError, ValueError) as error:
        raise DeliveryError(f"pull request record is malformed: {error}") from error


def verify_pr(
    pr: PullRequest,
    *,
    expected_number: int,
    expected_head: str,
    expected_base: str,
    expected_author: str | None,
    allow_merged: bool = False,
) -> None:
    """Require the exact reviewed release pull request identity."""
    if pr.number != expected_number:
        raise DeliveryError(f"PR number {pr.number} does not match {expected_number}")
    if not (allow_merged and pr.merged) and (pr.state != "open" or pr.draft):
        raise DeliveryError(f"release PR #{pr.number} is not open and ready")
    if pr.head_sha != expected_head:
        raise DeliveryError(
            f"release PR #{pr.number} head {pr.head_sha} does not match {expected_head}"
        )
    if pr.base_sha != expected_base:
        raise DeliveryError(
            f"release PR #{pr.number} base {pr.base_sha} does not match {expected_base}"
        )
    # github-actions[bot] is the legacy workflow-token identity. Keep it
    # acceptable so an in-flight release PR survives the App-token migration.
    if expected_author and pr.author not in {
        expected_author,
        "github-actions[bot]",
    }:
        raise DeliveryError(
            f"release PR #{pr.number} author {pr.author} does not match {expected_author}"
        )


def _workflow_runs(
    repository: str, workflow: str, *, branch: str, head: str
) -> list[object]:
    """Return workflow runs that could belong to one exact release PR head."""
    query = urlencode({"branch": branch, "head_sha": head, "per_page": 50})
    raw = _api(
        f"repos/{repository}/actions/workflows/{workflow}/runs?{query}"
    )
    if not isinstance(raw, dict) or not isinstance(raw.get("workflow_runs"), list):
        raise DeliveryError(f"{workflow} run lookup returned a malformed response")
    return cast(list[object], raw["workflow_runs"])


def _run_matches_pr(run: object, number: int) -> bool:
    if not isinstance(run, dict):
        return False
    pull_requests = run.get("pull_requests")
    if not isinstance(pull_requests, list) or not pull_requests:
        return False
    return any(
        isinstance(record, dict) and record.get("number") == number
        for record in pull_requests
    )


def _latest_workflow_run(
    repository: str,
    workflow: RequiredWorkflow,
    *,
    number: int,
    branch: str,
    head: str,
) -> dict[str, object] | None:
    matching = [
        run
        for run in _workflow_runs(
            repository, workflow.filename, branch=branch, head=head
        )
        if isinstance(run, dict)
        and run.get("head_sha") == head
        and run.get("head_branch") == branch
        and run.get("event") in workflow.events
        and _run_matches_pr(run, number)
    ]
    matching.sort(
        key=lambda run: (
            str(run.get("run_started_at") or run.get("created_at") or ""),
            int(run.get("run_attempt", 1)),
            int(run.get("run_number", 0)),
        ),
        reverse=True,
    )
    return matching[0] if matching else None


def _workflow_gate(
    repository: str,
    workflow: RequiredWorkflow,
    *,
    number: int,
    branch: str,
    head: str,
) -> str:
    """Return ``pass`` or a pending diagnostic; raise on any failed run."""
    run = _latest_workflow_run(
        repository,
        workflow,
        number=number,
        branch=branch,
        head=head,
    )
    if run is None:
        return f"{workflow.filename}: no run for {head[:12]}"
    status = str(run.get("status", ""))
    if status != "completed":
        return f"{workflow.filename}: {status or 'unknown'}"
    conclusion = str(run.get("conclusion", ""))
    if conclusion == "success":
        return "pass"
    if conclusion in FAILED_CONCLUSIONS or not conclusion:
        url = run.get("html_url")
        suffix = f" ({url})" if isinstance(url, str) and url else ""
        raise DeliveryError(
            f"required workflow {workflow.filename} concluded "
            f"{conclusion or 'unknown'} on PR #{number}{suffix}"
        )
    # Future GitHub conclusions are not implicitly accepted.
    raise DeliveryError(
        f"required workflow {workflow.filename} returned unsupported "
        f"conclusion {conclusion!r} on PR #{number}"
    )


def required_workflows_passed(
    repository: str,
    *,
    number: int,
    branch: str,
    head: str,
) -> tuple[bool, list[str]]:
    """Return whether every required workflow run passed, plus pending detail."""
    pending: list[str] = []
    for workflow in REQUIRED_WORKFLOWS:
        detail = _workflow_gate(
            repository,
            workflow,
            number=number,
            branch=branch,
            head=head,
        )
        if detail != "pass":
            pending.append(detail)
    return not pending, pending


def verify_base_unchanged(
    repository: str, *, default_branch: str, expected_base: str
) -> None:
    """Require the default branch to remain at the prepared base."""
    branch_path = quote(default_branch, safe="/")
    raw = _api(f"repos/{repository}/git/ref/heads/{branch_path}")
    if not isinstance(raw, dict) or not isinstance(raw.get("object"), dict):
        raise DeliveryError("default branch lookup returned a malformed response")
    actual = raw["object"].get("sha")
    if actual != expected_base:
        raise DeliveryError(
            f"default branch {default_branch} moved from {expected_base} to "
            f"{actual}; rerun preparation before merging"
        )


def wait_for_checks(
    repository: str,
    *,
    number: int,
    head: str,
    base: str,
    author: str | None,
    timeout_minutes: int,
    default_branch: str = "main",
) -> None:
    """Wait for the exact PR's required workflows, failing closed on failure."""
    deadline = time.monotonic() + max(timeout_minutes, 1) * 60
    started = time.monotonic()
    pending: list[str] = ["not checked yet"]
    while time.monotonic() < deadline:
        pr = read_pr(repository, number)
        verify_pr(
            pr,
            expected_number=number,
            expected_head=head,
            expected_base=base,
            expected_author=author,
        )
        verify_base_unchanged(
            repository,
            default_branch=default_branch,
            expected_base=base,
        )
        passed, pending = required_workflows_passed(
            repository,
            number=number,
            branch=pr.head_ref,
            head=head,
        )
        if passed:
            return
        elapsed = int(time.monotonic() - started)
        print(
            f"weekly-delivery: PR #{number} head={head[:12]} base={base[:12]} "
            f"elapsed={elapsed}s pending: {'; '.join(pending)}",
            flush=True,
        )
        time.sleep(15)
    raise DeliveryError(
        f"timed out waiting for required workflows on PR #{number}; "
        f"last pending: {'; '.join(pending)}"
    )


def queue_is_empty(repository: str, branch: str) -> bool:
    """Return whether the target merge queue has no pending entries."""
    owner, separator, name = repository.partition("/")
    if not separator or not owner or not name:
        raise DeliveryError("repository must use canonical owner/name form")
    raw = _api(
        "graphql",
        method="POST",
        payload={
            "query": (
                "query Queue($owner: String!, $name: String!, $branch: String!) {"
                " repository(owner: $owner, name: $name) {"
                " mergeQueue(branch: $branch) { entries(first: 1) {"
                " nodes { position state } } } } }"
            ),
            "variables": {"owner": owner, "name": name, "branch": branch},
        },
    )
    if not isinstance(raw, dict) or raw.get("errors"):
        raise DeliveryError(f"merge queue lookup failed: {raw}")
    repository_data = raw.get("data", {}).get("repository")
    if not isinstance(repository_data, dict):
        raise DeliveryError("merge queue lookup returned no repository")
    queue = repository_data.get("mergeQueue")
    if queue is None:
        return True
    if not isinstance(queue, dict):
        raise DeliveryError("merge queue lookup returned a malformed queue")
    entries = queue.get("entries")
    if not isinstance(entries, dict) or not isinstance(entries.get("nodes"), list):
        raise DeliveryError("merge queue lookup returned no entries list")
    return not entries["nodes"]


def merge_queue_entry_state(repository: str, number: int) -> str | None:
    """Return the pull request's merge-queue state, or None after ejection."""
    owner, separator, name = repository.partition("/")
    if not separator or not owner or not name:
        raise DeliveryError("repository must use canonical owner/name form")
    raw = _api(
        "graphql",
        method="POST",
        payload={
            "query": (
                "query Entry($owner: String!, $name: String!, $number: Int!) {"
                " repository(owner: $owner, name: $name) {"
                " pullRequest(number: $number) {"
                " mergeQueueEntry { state } } } }"
            ),
            "variables": {"owner": owner, "name": name, "number": number},
        },
    )
    if not isinstance(raw, dict) or raw.get("errors"):
        raise DeliveryError(f"merge queue entry lookup failed: {raw}")
    repository_data = raw.get("data", {}).get("repository")
    if not isinstance(repository_data, dict):
        raise DeliveryError("merge queue entry lookup returned no repository")
    pull_request = repository_data.get("pullRequest")
    if pull_request is None:
        raise DeliveryError(f"merge queue entry lookup returned no PR #{number}")
    if not isinstance(pull_request, dict):
        raise DeliveryError("merge queue entry lookup returned a malformed PR")
    entry = pull_request.get("mergeQueueEntry")
    if entry is None:
        return None
    if not isinstance(entry, dict):
        raise DeliveryError("merge queue entry lookup returned a malformed entry")
    state = entry.get("state")
    if not isinstance(state, str):
        raise DeliveryError("merge queue entry lookup returned no state")
    return state


def _tree(repository: str, sha: str) -> str:
    raw = _api(f"repos/{repository}/git/commits/{sha}")
    if not isinstance(raw, dict) or not isinstance(raw.get("tree"), dict):
        raise DeliveryError(f"commit lookup for {sha} returned no tree")
    tree = raw["tree"].get("sha")
    if not isinstance(tree, str):
        raise DeliveryError(f"commit lookup for {sha} returned no tree SHA")
    return tree


def _verify_merged_source(
    repository: str,
    *,
    merged_sha: str,
    expected_tree: str,
    repo_root: Path,
    default_branch: str,
) -> str:
    """Prove the merged commit is the reviewed tree and on the default branch."""
    if STRICT_SHA.fullmatch(merged_sha) is None:
        raise DeliveryError("merged release commit is not a full commit SHA")
    if _tree(repository, merged_sha) != expected_tree:
        raise DeliveryError(
            "merged release tree differs from the validated PR head; "
            "refusing to publish"
        )
    result = _run(
        ["git", "-C", str(repo_root), "fetch", "--no-tags", "origin", default_branch]
    )
    if result.returncode != 0:
        raise DeliveryError(
            f"could not fetch {default_branch}: {result.stderr.strip()}"
        )
    ancestry = _run(
        [
            "git",
            "-C",
            str(repo_root),
            "merge-base",
            "--is-ancestor",
            merged_sha,
            f"origin/{default_branch}",
        ]
    )
    if ancestry.returncode != 0:
        raise DeliveryError(
            f"merged commit {merged_sha} is not on origin/{default_branch}"
        )
    return merged_sha


def merge_pr(
    repository: str,
    *,
    number: int,
    head: str,
    base: str,
    author: str | None,
    repo_root: Path,
    default_branch: str,
    timeout_minutes: int,
    enqueue_token: str | None = None,
) -> str:
    """Enqueue the exact PR, wait for merge, and prove the merged tree matches.

    `enqueue_token` authenticates only the `enqueuePullRequest` mutation. The
    workflow passes a GitHub App token: an entry that GITHUB_TOKEN creates
    starts no `merge_group` runs, so it never validates and never merges.
    Every read uses the caller's own credentials.
    """
    pr = read_pr(repository, number)
    verify_pr(
        pr,
        expected_number=number,
        expected_head=head,
        expected_base=base,
        expected_author=author,
        allow_merged=True,
    )
    if pr.merged:
        already_merged = pr.merge_commit
        if already_merged is None:
            raise DeliveryError(
                f"release PR #{number} is merged without a merge commit"
            )
        return _verify_merged_source(
            repository,
            merged_sha=already_merged,
            expected_tree=_tree(repository, head),
            repo_root=repo_root,
            default_branch=default_branch,
        )
    verify_base_unchanged(
        repository,
        default_branch=default_branch,
        expected_base=base,
    )
    passed, pending = required_workflows_passed(
        repository,
        number=number,
        branch=pr.head_ref,
        head=head,
    )
    if not passed:
        raise DeliveryError(
            "required workflows changed before merge: " + "; ".join(pending)
        )
    expected_tree = _tree(repository, head)
    if not queue_is_empty(repository, default_branch):
        raise DeliveryError(
            f"merge queue for {default_branch} is not empty; defer this release"
        )

    mutation = _api(
        "graphql",
        method="POST",
        payload={
            "query": (
                "mutation Enqueue($pr: ID!, $head: GitObjectID!) {"
                " enqueuePullRequest(input: {pullRequestId: $pr,"
                " expectedHeadOid: $head}) { mergeQueueEntry { position state } }"
                " }"
            ),
            "variables": {"pr": pr.node_id, "head": head},
        },
        token=enqueue_token,
    )
    if isinstance(mutation, dict) and mutation.get("errors"):
        raise DeliveryError(f"merge queue rejected PR #{number}: {mutation['errors']}")

    deadline = time.monotonic() + max(timeout_minutes, 1) * 60
    merged_sha: str | None = None
    queue_entry_seen = isinstance(mutation, dict) and "errors" not in mutation
    missing_entry_polls = 0
    while time.monotonic() < deadline:
        current = read_pr(repository, number)
        if current.head_sha != head or current.base_sha != base:
            raise DeliveryError("release PR identity changed while queued")
        if current.merged:
            merged_sha = current.merge_commit
            break
        if current.state == "closed":
            raise DeliveryError(f"release PR #{number} closed before merging")
        entry_state = merge_queue_entry_state(repository, number)
        if entry_state is not None:
            queue_entry_seen = True
            missing_entry_polls = 0
        elif queue_entry_seen:
            # The PR can merge between the state read and the queue-entry
            # read. Re-read before treating the missing entry as an ejection.
            latest = read_pr(repository, number)
            if latest.merged:
                merged_sha = latest.merge_commit
                break
            missing_entry_polls += 1
            if missing_entry_polls >= QUEUE_ENTRY_GRACE_POLLS:
                raise DeliveryError(
                    f"release PR #{number} left the merge queue without merging "
                    f"for {missing_entry_polls} consecutive polls; the base "
                    "likely moved or the merge group failed"
                )
            print(
                f"weekly-delivery: PR #{number} queue entry temporarily absent; "
                f"grace {missing_entry_polls}/{QUEUE_ENTRY_GRACE_POLLS}",
                flush=True,
            )
        time.sleep(15)
    if merged_sha is None:
        raise DeliveryError(f"release PR #{number} did not produce a merged commit")
    return _verify_merged_source(
        repository,
        merged_sha=merged_sha,
        expected_tree=expected_tree,
        repo_root=repo_root,
        default_branch=default_branch,
    )


def dispatch_publish(
    repository: str, *, source: str, version: str, workflow: str, ref: str
) -> dict[str, object] | None:
    """Dispatch publication for one exact reviewed commit and version."""
    if STRICT_SHA.fullmatch(source) is None:
        raise DeliveryError("publication source must be a full commit SHA")
    if not re.fullmatch(
        r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version
    ):
        raise DeliveryError("publication version must be strict X.Y.Z")
    raw = _api(
        f"repos/{repository}/actions/workflows/{workflow}/dispatches",
        method="POST",
        payload={
            "ref": ref,
            "inputs": {
                "release_version": version,
                "expected_source_revision": source,
            },
        },
    )
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise DeliveryError("publication dispatch returned a non-object receipt")
    return raw


def _write_output(path: Path, values: dict[str, str]) -> None:
    try:
        with path.open("a", encoding="utf-8", newline="") as output:
            for key, value in values.items():
                if "\n" in value or "\r" in value:
                    raise DeliveryError(f"output {key} contains a newline")
                output.write(f"{key}={value}\n")
    except OSError as error:
        raise DeliveryError(f"cannot write workflow outputs: {error}") from error


def main() -> int:
    """CLI entry point for the weekly delivery jobs."""
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    wait = subparsers.add_parser("wait")
    wait.add_argument("--repository", required=True)
    wait.add_argument("--pr", type=int, required=True)
    wait.add_argument("--head", required=True)
    wait.add_argument("--base", required=True)
    wait.add_argument("--author")
    wait.add_argument("--default-branch", default="main")
    wait.add_argument("--timeout-minutes", type=int, default=45)

    merge = subparsers.add_parser("merge")
    merge.add_argument("--repository", required=True)
    merge.add_argument("--pr", type=int, required=True)
    merge.add_argument("--head", required=True)
    merge.add_argument("--base", required=True)
    merge.add_argument("--author")
    merge.add_argument("--repo-root", type=Path, default=Path.cwd())
    merge.add_argument("--default-branch", default="main")
    merge.add_argument("--timeout-minutes", type=int, default=45)
    merge.add_argument("--github-output", type=Path)

    dispatch = subparsers.add_parser("dispatch")
    dispatch.add_argument("--repository", required=True)
    dispatch.add_argument("--source", required=True)
    dispatch.add_argument("--version", required=True)
    dispatch.add_argument("--workflow", default="publish.yml")
    dispatch.add_argument("--ref", default="main")

    args = parser.parse_args()
    try:
        if args.command == "wait":
            wait_for_checks(
                args.repository,
                number=args.pr,
                head=args.head,
                base=args.base,
                author=args.author,
                default_branch=args.default_branch,
                timeout_minutes=args.timeout_minutes,
            )
            print(f"required workflows passed for PR #{args.pr}")
        elif args.command == "merge":
            source = merge_pr(
                args.repository,
                number=args.pr,
                head=args.head,
                base=args.base,
                author=args.author,
                repo_root=args.repo_root,
                default_branch=args.default_branch,
                timeout_minutes=args.timeout_minutes,
                enqueue_token=os.environ.get("ENQUEUE_GH_TOKEN") or None,
            )
            if args.github_output is not None:
                _write_output(args.github_output, {"source_sha": source})
            print(f"source_sha={source}")
        else:
            receipt = dispatch_publish(
                args.repository,
                source=args.source,
                version=args.version,
                workflow=args.workflow,
                ref=args.ref,
            )
            if receipt is None:
                print("publication dispatched without a run receipt")
            else:
                print(f"publication_run={receipt.get('workflow_run_id', '')}")
    except (DeliveryError, ValueError) as error:
        print(f"weekly-delivery: error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
