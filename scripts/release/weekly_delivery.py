#!/usr/bin/env python3
"""Wait for, merge, and dispatch the verified weekly release pull request."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

STRICT_SHA = re.compile(r"^[0-9a-f]{40}$")
REQUIRED_CHECKS = ("CI Gate", "Verify prepared release state")


class DeliveryError(RuntimeError):
    """The release pull request cannot be delivered safely."""


@dataclass(frozen=True)
class PullRequest:
    """The canonical delivery identity of the release pull request."""

    number: int
    node_id: str
    state: str
    draft: bool
    head_sha: str
    base_sha: str
    author: str
    merged: bool
    merge_commit: str | None


def _run(
    args: list[str], *, input_text: str | None = None
) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            args,
            input=input_text,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise DeliveryError(f"could not start {args[0]}: {error}") from error


def _api(
    path: str, *, method: str = "GET", payload: dict[str, object] | None = None
) -> object:
    args = ["gh", "api", "--method", method, path]
    input_text = None
    if payload is not None:
        args.extend(["--input", "-"])
        input_text = json.dumps(payload)
    result = _run(args, input_text=input_text)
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
) -> None:
    """Require the exact reviewed release pull request identity."""
    if pr.number != expected_number:
        raise DeliveryError(f"PR number {pr.number} does not match {expected_number}")
    if pr.state != "open" or pr.draft:
        raise DeliveryError(f"release PR #{pr.number} is not open and ready")
    if pr.head_sha != expected_head:
        raise DeliveryError(
            f"release PR #{pr.number} head {pr.head_sha} does not match {expected_head}"
        )
    if pr.base_sha != expected_base:
        raise DeliveryError(
            f"release PR #{pr.number} base {pr.base_sha} does not match {expected_base}"
        )
    if expected_author and pr.author != expected_author:
        raise DeliveryError(
            f"release PR #{pr.number} author {pr.author} does not match {expected_author}"
        )


def required_checks_passed(raw: object) -> bool:
    """Return True only when every required check is present and passing."""
    if not isinstance(raw, list):
        raise DeliveryError("required-check lookup returned a non-list")
    by_name: dict[str, str] = {}
    for record in raw:
        if not isinstance(record, dict):
            raise DeliveryError("required-check record is malformed")
        name = record.get("name")
        bucket = record.get("bucket")
        if not isinstance(name, str) or not isinstance(bucket, str):
            raise DeliveryError("required-check record has no name or bucket")
        by_name[name] = bucket
    for name in REQUIRED_CHECKS:
        bucket = by_name.get(name)
        if bucket is None or bucket != "pass":
            return False
    return True


def _checks(repository: str, number: int) -> list[object]:
    result = _run(
        [
            "gh",
            "pr",
            "checks",
            str(number),
            "--repo",
            repository,
            "--required",
            "--json",
            "name,bucket",
        ]
    )
    if result.returncode != 0:
        # A newly opened PR may have no required checks yet.
        combined = (result.stderr or result.stdout).lower()
        if "no checks" in combined or "no required checks" in combined:
            return []
        raise DeliveryError(
            f"required-check lookup failed: {(result.stderr or result.stdout).strip()}"
        )
    try:
        parsed = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise DeliveryError(
            f"required-check lookup returned invalid JSON: {error}"
        ) from error
    if not isinstance(parsed, list):
        raise DeliveryError("required-check lookup returned a non-list")
    return parsed


def wait_for_checks(
    repository: str,
    *,
    number: int,
    head: str,
    base: str,
    author: str | None,
    timeout_minutes: int,
) -> None:
    """Wait for the exact PR's required checks, failing closed on any failure."""
    deadline = time.monotonic() + max(timeout_minutes, 1) * 60
    while time.monotonic() < deadline:
        pr = read_pr(repository, number)
        verify_pr(
            pr,
            expected_number=number,
            expected_head=head,
            expected_base=base,
            expected_author=author,
        )
        checks = _checks(repository, number)
        if required_checks_passed(checks):
            return
        buckets = {
            record.get("name"): record.get("bucket")
            for record in checks
            if isinstance(record, dict)
        }
        if any(
            value in {"fail", "cancel", "cancelled", "timed_out", "action_required"}
            for value in buckets.values()
        ):
            raise DeliveryError(f"required checks failed: {buckets}")
        time.sleep(15)
    raise DeliveryError(f"timed out waiting for required checks on PR #{number}")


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


def _tree(repository: str, sha: str) -> str:
    raw = _api(f"repos/{repository}/git/commits/{sha}")
    if not isinstance(raw, dict) or not isinstance(raw.get("tree"), dict):
        raise DeliveryError(f"commit lookup for {sha} returned no tree")
    tree = raw["tree"].get("sha")
    if not isinstance(tree, str):
        raise DeliveryError(f"commit lookup for {sha} returned no tree SHA")
    return tree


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
) -> str:
    """Enqueue the exact PR, wait for merge, and prove the merged tree matches."""
    pr = read_pr(repository, number)
    verify_pr(
        pr,
        expected_number=number,
        expected_head=head,
        expected_base=base,
        expected_author=author,
    )
    if not required_checks_passed(_checks(repository, number)):
        raise DeliveryError("required checks changed before merge")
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
    )
    if isinstance(mutation, dict) and mutation.get("errors"):
        raise DeliveryError(f"merge queue rejected PR #{number}: {mutation['errors']}")

    deadline = time.monotonic() + max(timeout_minutes, 1) * 60
    merged_sha: str | None = None
    while time.monotonic() < deadline:
        current = read_pr(repository, number)
        if current.head_sha != head or current.base_sha != base:
            raise DeliveryError("release PR identity changed while queued")
        if current.merged:
            merged_sha = current.merge_commit
            break
        if current.state == "closed":
            raise DeliveryError(f"release PR #{number} closed before merging")
        time.sleep(15)
    if merged_sha is None or STRICT_SHA.fullmatch(merged_sha) is None:
        raise DeliveryError(f"release PR #{number} did not produce a merged commit")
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
                timeout_minutes=args.timeout_minutes,
            )
            print(f"required checks passed for PR #{args.pr}")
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
