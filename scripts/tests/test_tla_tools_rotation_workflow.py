"""Contract tests for the TLA+ tools rotation workflow (.github/workflows/tla-tools-rotation.yml).

v1.8.0 of the TLA+ tools is a rolling prerelease, so upstream rebuilds change the
published digest with no commit here. The scheduled TLA+ lane only warns about the
drift; this workflow proposes the new pin after every spec passes on the rebuilt jar.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = REPO_ROOT / ".github" / "workflows"
ROTATION = WORKFLOWS / "tla-tools-rotation.yml"
VERIFICATION = WORKFLOWS / "ci-verification.yml"
PR_GATE = WORKFLOWS / "ci-pr.yml"
APP_TOKEN_ACTION = "actions/create-github-app-token@f418cff399f7aef4c2f0ad47e25ca7a6abbdd6fc"  # noqa: S105
RECONCILER = "scripts/verification/check-tla-tools-digest.py"


def _load(path: Path) -> dict[str, Any]:
    document = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert isinstance(document, dict)
    return document


def _job(name: str) -> dict[str, Any]:
    job = _load(ROTATION)["jobs"][name]
    assert isinstance(job, dict)
    return job


def _step(steps: list[dict[str, Any]], name: str) -> tuple[int, dict[str, Any]]:
    for index, step in enumerate(steps):
        if step.get("name") == name:
            return index, step
    raise AssertionError(f"step {name!r} not found")


def _reconcile_runs(path: Path, job: str) -> list[str]:
    steps = _load(path)["jobs"][job]["steps"]
    return [str(step.get("run", "")) for step in steps if RECONCILER in str(step.get("run", ""))]


def test_rotation_runs_daily_and_on_demand_with_read_only_defaults() -> None:
    workflow = _load(ROTATION)
    triggers = workflow[True]  # PyYAML reads the bare `on` key as True.
    assert set(triggers) == {"schedule", "workflow_dispatch"}
    assert workflow["permissions"] == {"contents": "read"}
    assert set(workflow["jobs"]) == {"verify", "propose"}


def test_every_action_is_pinned_to_a_commit() -> None:
    text = ROTATION.read_text(encoding="utf-8")
    uses = re.findall(r"uses:\s*(\S+)", text)
    assert uses
    for ref in uses:
        if ref.startswith("./"):
            continue
        assert re.fullmatch(r"[\w.-]+/[\w.-]+@[0-9a-f]{40}", ref), ref


def test_verify_runs_the_new_jar_with_no_secrets_and_no_writable_cache() -> None:
    """The rebuilt jar is unreviewed: the job that runs it holds no App key,
    no write token, and no cache it could poison for main's lanes."""
    job = _job("verify")
    assert job["permissions"] == {"contents": "read", "pull-requests": "read"}
    assert job["if"] == (
        "${{ github.ref == format('refs/heads/{0}', github.event.repository.default_branch) }}"
    )
    text = yaml.safe_dump(job)
    assert "secrets." not in text
    assert "setup-rust-cache" not in text
    assert "actions/cache" not in text

    steps = job["steps"]
    _, checkout = _step(steps, "Checkout default branch")
    assert checkout["with"]["persist-credentials"] is False
    drift_at, drift = _step(steps, "Detect upstream drift")
    pending_at, pending = _step(steps, "Look for an open rotation PR for this digest")
    verify_at, verify = _step(steps, "Verify every TLA+ spec on the rebuilt jar")
    assert "--rotate" in drift["run"] and "--github-output" in drift["run"]
    assert drift_at < pending_at < verify_at
    assert verify["run"] == "./scripts/verification/verify-tla.sh"
    assert "continue-on-error" not in verify


def test_an_open_pr_not_a_branch_decides_whether_to_propose() -> None:
    _, pending = _step(_job("verify")["steps"], "Look for an open rotation PR for this digest")
    run = pending["run"]
    assert "gh pr list" in run and "--state open" in run and '--head "${branch}"' in run
    assert "branches/" not in run


def test_propose_holds_the_app_key_but_runs_nothing_from_the_jar_or_the_build() -> None:
    job = _job("propose")
    assert job["needs"] == "verify"
    assert job["if"] == "${{ needs.verify.outputs.propose == 'true' }}"
    assert "permissions" not in job, "writes go through the App token, not GITHUB_TOKEN"
    steps = job["steps"]
    uses = [str(step["uses"]) for step in steps if "uses" in step]
    assert all(
        ref.startswith(("actions/checkout@", APP_TOKEN_ACTION)) for ref in uses
    ), uses
    # Commands only: the PR body's prose may name the suite it ran elsewhere.
    commands = [
        line.strip()
        for step in steps
        for line in str(step.get("run", "")).splitlines()
        if not line.strip().startswith(("echo", "#"))
    ]
    for forbidden in ("verify-tla", "cargo", "java", "tla2tools", "fetch-tla-tools"):
        assert not any(forbidden in line for line in commands), forbidden

    _, checkout = _step(steps, "Checkout default branch")
    assert checkout["with"]["persist-credentials"] is False
    write_at, write = _step(steps, "Write the verified digest")
    token_at, token = _step(steps, "Generate automation App token")
    open_at, open_pr = _step(steps, "Open the rotation PR")
    assert write_at < token_at < open_at
    assert "^[0-9a-f]{64}$" in write["run"], "the digest is re-validated across the job boundary"

    assert str(token["uses"]).startswith(APP_TOKEN_ACTION)
    assert token["with"]["repositories"] == "${{ github.event.repository.name }}"
    permissions = {key: value for key, value in token["with"].items() if key.startswith("permission-")}
    assert permissions == {
        "permission-contents": "write",
        "permission-pull-requests": "write",
    }
    assert open_pr["env"]["GH_TOKEN"] == "${{ steps.app-token.outputs.token }}"  # noqa: S105
    _, credentials = _step(steps, "Select automation App credentials")
    run = credentials["run"]
    assert run.index("AUTO_COMMIT_APP_ID") < run.index("RELEASE_APP_ID")


def test_rotation_pr_commits_only_the_digest_and_keeps_the_token_out_of_urls() -> None:
    _, open_pr = _step(_job("propose")["steps"], "Open the rotation PR")
    run = open_pr["run"]
    assert "git add .tla-tools-digest\n" in run
    # One fresh commit on the default branch, every time: a leftover branch
    # is replaced, never reused.
    assert run.count("git commit") == 1
    assert 'git push --force origin "HEAD:refs/heads/${BRANCH}"' in run
    for reuse in ("git fetch", "FETCH_HEAD", "ls-remote", "git merge", "git rebase", "git pull"):
        assert reuse not in run, reuse
    assert re.search(r"git (add|commit)\s+(-A|-a|--all|\.\s)", run) is None
    assert "credential.helper" in run
    assert "x-access-token:" not in run and "https://x-access-token" not in run
    assert "--label internal" in run
    assert "isCrossRepository == false" in run
    assert 'startswith("automation/tla-tools-digest-")' in run


def test_scheduled_tla_lane_warns_on_drift_but_the_pr_gate_still_fails_it() -> None:
    lane = _reconcile_runs(VERIFICATION, "tla-verification")
    gate = _reconcile_runs(PR_GATE, "tla-tools-pin")
    assert lane == [f"python3 {RECONCILER} --warn-on-drift"]
    assert gate == [f"python3 {RECONCILER}"]
