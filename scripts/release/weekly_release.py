#!/usr/bin/env python3
"""Decide the next weekly release action from durable repository state."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path

try:
    import tomllib  # type: ignore[import-not-found]
except ImportError:  # pragma: no cover - Python 3.10 fallback
    import tomli as tomllib

import protocol_baseline
from prepare_release import bump_version, parse_version
from prepare_release import synthetic_unreleased_for_bump
from release_policy import ReleasePolicyError, minimum_bump

STRICT_SHA = re.compile(r"^[0-9a-f]{40}$")
LATEST_RELEASE_ACTIONS = frozenset(
    {"skip", "prepare", "resume", "merge", "publish", "repair", "blocked"}
)


class WeeklyReleaseError(RuntimeError):
    """Weekly release state cannot be resolved safely."""


@dataclass(frozen=True)
class OpenReleasePr:
    """The verified release pull request, when one is open."""

    number: int
    branch: str
    head_sha: str
    base_sha: str
    author: str
    draft: bool


@dataclass(frozen=True)
class ReleaseSnapshot:
    """All state needed to make one deterministic weekly decision."""

    automation_enabled: bool
    head_sha: str
    current_version: str
    latest_tag: str | None
    latest_tag_version: str | None
    latest_tag_annotated: bool
    required_bump: str
    unreleased_entries: int
    target_section_has_notes: bool
    crate_exists: bool
    github_release_exists: bool
    release_state_target: str | None
    open_pr: OpenReleasePr | None
    expected_app_login: str


@dataclass(frozen=True)
class ReleaseDecision:
    """The action the conductor should take and why."""

    action: str
    reason: str
    previous_version: str
    target_version: str
    bump: str
    source_sha: str
    pr_number: int | None = None

    def outputs(self) -> dict[str, str]:
        """Render stable GitHub Actions outputs."""
        return {
            "action": self.action,
            "reason": self.reason,
            "previous_version": self.previous_version,
            "target_version": self.target_version,
            "bump": self.bump,
            "source_sha": self.source_sha,
            "pr_number": str(self.pr_number or ""),
        }


def _blocked(
    reason: str, snapshot: ReleaseSnapshot, target: str = ""
) -> ReleaseDecision:
    return ReleaseDecision(
        action="blocked",
        reason=reason,
        previous_version=snapshot.latest_tag_version or snapshot.current_version,
        target_version=target or snapshot.current_version,
        bump=snapshot.required_bump,
        source_sha=snapshot.head_sha,
    )


def _skip(reason: str, snapshot: ReleaseSnapshot) -> ReleaseDecision:
    return ReleaseDecision(
        action="skip",
        reason=reason,
        previous_version=snapshot.latest_tag_version or snapshot.current_version,
        target_version=snapshot.current_version,
        bump=snapshot.required_bump,
        source_sha=snapshot.head_sha,
    )


def decide(snapshot: ReleaseSnapshot) -> ReleaseDecision:
    """Return one deterministic release action from a read-only snapshot."""
    if not snapshot.automation_enabled:
        return _skip("release automation is disabled", snapshot)
    if STRICT_SHA.fullmatch(snapshot.head_sha) is None:
        return _blocked("default branch head is not a full commit SHA", snapshot)
    if snapshot.latest_tag is None or snapshot.latest_tag_version is None:
        return _blocked("no stable release tag is reachable from HEAD", snapshot)
    if not snapshot.latest_tag_annotated:
        return _blocked(
            f"latest release tag {snapshot.latest_tag} is not annotated", snapshot
        )
    try:
        current = parse_version(snapshot.current_version)
        previous = parse_version(snapshot.latest_tag_version)
    except Exception as error:  # ReleasePolicyError is the expected type.
        return _blocked(f"invalid release version: {error}", snapshot)
    if current < previous:
        return _blocked(
            f"Cargo.toml version {snapshot.current_version} is older than "
            f"the latest release {snapshot.latest_tag_version}",
            snapshot,
        )

    if current == previous:
        if snapshot.crate_exists and snapshot.github_release_exists:
            if snapshot.unreleased_entries == 0:
                return _skip("no unreleased user-facing changes", snapshot)
            try:
                target = bump_version(
                    snapshot.latest_tag_version, snapshot.required_bump
                )
            except Exception as error:
                return _blocked(f"cannot compute the next version: {error}", snapshot)
        else:
            return ReleaseDecision(
                action="publish",
                reason="the current release is incomplete on crates.io or GitHub",
                previous_version=snapshot.latest_tag_version,
                target_version=snapshot.current_version,
                bump=snapshot.required_bump,
                source_sha=snapshot.head_sha,
            )
    else:
        target = snapshot.current_version
        try:
            expected = bump_version(snapshot.latest_tag_version, snapshot.required_bump)
        except Exception as error:
            return _blocked(
                f"cannot compute the expected next version: {error}", snapshot
            )
        if target != expected:
            return _blocked(
                f"Cargo.toml version {target} is not the {snapshot.required_bump} "
                f"bump from {snapshot.latest_tag_version}; expected {expected}",
                snapshot,
                target,
            )
        if snapshot.crate_exists or snapshot.release_state_target == target:
            # The version is already in the registry, or the reviewed release
            # state was merged and only publication remains. Publication
            # reconciles the checkpoint instead of preparing another PR.
            reason = (
                "the target version is on crates.io but its release checkpoint is incomplete"
                if snapshot.crate_exists
                else "the merged release state is finalized and needs publication"
            )
            return ReleaseDecision(
                action="publish",
                reason=reason,
                previous_version=snapshot.latest_tag_version,
                target_version=target,
                bump=snapshot.required_bump,
                source_sha=snapshot.head_sha,
            )
        if snapshot.unreleased_entries == 0 and not snapshot.target_section_has_notes:
            return _blocked(
                f"Cargo.toml is {target} but there are no release notes to finalize",
                snapshot,
                target,
            )

    if snapshot.open_pr is not None:
        if snapshot.open_pr.draft:
            return _blocked(
                f"release PR #{snapshot.open_pr.number} is a draft", snapshot, target
            )
        if snapshot.open_pr.branch != f"release/v{target}":
            return _blocked(
                f"open release PR #{snapshot.open_pr.number} targets "
                f"{snapshot.open_pr.branch}, expected release/v{target}",
                snapshot,
                target,
            )
        allowed_authors = {"github-actions[bot]"}
        if snapshot.expected_app_login:
            allowed_authors.add(snapshot.expected_app_login)
        if snapshot.open_pr.author not in allowed_authors:
            return _blocked(
                f"release PR #{snapshot.open_pr.number} was created by "
                f"{snapshot.open_pr.author}, not an approved automation identity",
                snapshot,
                target,
            )
        if snapshot.open_pr.base_sha != snapshot.head_sha:
            return ReleaseDecision(
                action="prepare",
                reason="the open release PR is based on an older default branch",
                previous_version=snapshot.latest_tag_version,
                target_version=target,
                bump=snapshot.required_bump,
                source_sha=snapshot.head_sha,
                pr_number=snapshot.open_pr.number,
            )
        return ReleaseDecision(
            action="resume",
            reason="the verified release PR is ready for checks and merge",
            previous_version=snapshot.latest_tag_version,
            target_version=target,
            bump=snapshot.required_bump,
            source_sha=snapshot.head_sha,
            pr_number=snapshot.open_pr.number,
        )

    return ReleaseDecision(
        action="prepare",
        reason="the target version needs a release PR",
        previous_version=snapshot.latest_tag_version,
        target_version=target,
        bump=snapshot.required_bump,
        source_sha=snapshot.head_sha,
    )


def _git(repo_root: Path, args: list[str]) -> str:
    try:
        result = subprocess.run(
            ["git", "-C", str(repo_root), *args],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise WeeklyReleaseError(f"could not start git: {error}") from error
    if result.returncode != 0:
        details = (result.stderr or result.stdout).strip()
        raise WeeklyReleaseError(
            f"git {' '.join(args)} failed with exit code {result.returncode}: {details}"
        )
    return result.stdout.strip()


def _cargo_version(repo_root: Path) -> str:
    try:
        manifest = tomllib.loads((repo_root / "Cargo.toml").read_text(encoding="utf-8"))
    except (OSError, UnicodeError, tomllib.TOMLDecodeError) as error:
        raise WeeklyReleaseError(f"cannot load Cargo.toml: {error}") from error
    version = manifest.get("package", {}).get("version")
    if not isinstance(version, str):
        raise WeeklyReleaseError("Cargo.toml [package].version is missing")
    parse_version(version)
    return version


def _changelog_counts(changelog: str, target: str) -> tuple[int, bool]:
    match = re.search(r"(?ms)^## \[Unreleased\]\s*\n(.*?)(?=^## \[|\Z)", changelog)
    if match is None:
        raise WeeklyReleaseError("CHANGELOG.md has no bounded Unreleased section")
    entries = re.findall(r"(?m)^- ", match.group(1))
    target_match = re.search(
        rf"(?ms)^## \[{re.escape(target)}\](?: - [^\n]*)?\s*\n(.*?)(?=^## \[|\Z)",
        changelog,
    )
    target_has_notes = bool(
        target_match and re.search(r"(?m)^- ", target_match.group(1))
    )
    return len(entries), target_has_notes


def _required_bump(changelog: str, previous: str) -> str:
    try:
        return minimum_bump(changelog, previous)
    except ReleasePolicyError as error:
        raise WeeklyReleaseError(str(error)) from error


def _required_bump_from_state(
    changelog: str,
    *,
    current: str,
    previous: str,
    unreleased_entries: int,
    target_notes: bool,
) -> str:
    """Resolve the bump floor for a completed, pending, or new release."""
    current_is_newer = parse_version(current) > parse_version(previous)
    if unreleased_entries == 0 and not target_notes:
        # A completed release, or a pre-bumped boundary with no notes yet, has
        # nothing to classify; decide() reports skip/blocked before any bump.
        return "patch"
    if current_is_newer:
        # A pre-bumped development boundary may already carry target notes.
        notes = synthetic_unreleased_for_bump(changelog, current, previous)
    elif unreleased_entries > 0:
        # The baseline is published; only the new Unreleased notes decide the
        # next bump. Do not let the completed target's historical notes raise it.
        notes = changelog
    elif target_notes:
        # A completed or pending target with no new notes: derive the floor from
        # the target section so decide() can classify skip/publish.
        notes = synthetic_unreleased_for_bump(changelog, current, previous)
    else:
        return "patch"
    return _required_bump(notes, previous)


def _release_state_target(repo_root: Path) -> str | None:
    """Read the committed release-state target, if the manifest is valid JSON."""
    path = repo_root / "release-state.json"
    if not path.is_file():
        return None
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as error:
        raise WeeklyReleaseError(f"cannot read release-state.json: {error}") from error
    if not isinstance(document, dict):
        raise WeeklyReleaseError("release-state.json is not an object")
    target = document.get("target_version")
    if not isinstance(target, str):
        raise WeeklyReleaseError("release-state.json target_version is missing")
    parse_version(target)
    return target


def _crate_exists(crate: str, version: str) -> bool:
    url = f"https://crates.io/api/v1/crates/{crate}/{version}"
    request = urllib.request.Request(  # noqa: S310 - fixed HTTPS registry
        url,
        headers={"User-Agent": f"fortress-rollback-weekly-release/{version}"},
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
            status: int = response.status
            return 200 <= status < 300
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise WeeklyReleaseError(
            f"crates.io returned HTTP {error.code} for {crate} {version}"
        ) from error
    except (urllib.error.URLError, TimeoutError, OSError) as error:
        raise WeeklyReleaseError(
            f"crates.io request failed for {crate} {version}: {error}"
        ) from error


def _github_release_exists(repository: str, tag: str) -> bool:
    result = subprocess.run(
        ["gh", "api", f"repos/{repository}/releases/tags/{tag}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode == 0:
        return True
    combined = (result.stderr or result.stdout).lower()
    if "http 404" in combined or "not found" in combined:
        return False
    raise WeeklyReleaseError(
        f"GitHub release lookup failed for {tag}: "
        f"{(result.stderr or result.stdout).strip()}"
    )


def _open_pr(repository: str, branch: str) -> OpenReleasePr | None:
    owner, separator, _name = repository.partition("/")
    if not separator or not owner:
        raise WeeklyReleaseError("repository must use canonical owner/name form")
    result = subprocess.run(
        [
            "gh",
            "api",
            "--method",
            "GET",
            f"repos/{repository}/pulls",
            "--raw-field",
            "state=open",
            "--raw-field",
            f"head={owner}:{branch}",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise WeeklyReleaseError(
            f"open release PR lookup failed: {(result.stderr or result.stdout).strip()}"
        )
    try:
        records = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise WeeklyReleaseError(
            f"open release PR lookup returned invalid JSON: {error}"
        ) from error
    if not isinstance(records, list):
        raise WeeklyReleaseError("open release PR lookup returned a non-list")
    if not records:
        return None
    if len(records) != 1 or not isinstance(records[0], dict):
        raise WeeklyReleaseError("more than one open release PR matched")
    record = records[0]
    try:
        head = record["head"]
        base = record["base"]
        user = record["user"]
        return OpenReleasePr(
            number=int(record["number"]),
            branch=str(head["ref"]),
            head_sha=str(head["sha"]),
            base_sha=str(base["sha"]),
            author=str(user["login"]),
            draft=bool(record["draft"]),
        )
    except (KeyError, TypeError, ValueError) as error:
        raise WeeklyReleaseError(
            f"open release PR record is malformed: {error}"
        ) from error


def collect(
    repo_root: Path,
    *,
    repository: str,
    crate: str,
    app_login: str,
    automation_enabled: bool = True,
) -> ReleaseSnapshot:
    """Read the durable state used by ``decide`` without mutating the repository."""
    repo_root = repo_root.resolve()
    head = _git(repo_root, ["rev-parse", "HEAD^{commit}"])
    current = _cargo_version(repo_root)
    baseline = protocol_baseline.resolve(repo_root)
    if baseline is None:
        return ReleaseSnapshot(
            automation_enabled=automation_enabled,
            head_sha=head,
            current_version=current,
            latest_tag=None,
            latest_tag_version=None,
            latest_tag_annotated=False,
            required_bump="minor",
            unreleased_entries=0,
            target_section_has_notes=False,
            crate_exists=False,
            github_release_exists=False,
            release_state_target=None,
            open_pr=None,
            expected_app_login=app_login,
        )
    try:
        changelog = (repo_root / "CHANGELOG.md").read_text(encoding="utf-8")
        unreleased_entries, target_notes = _changelog_counts(changelog, current)
        required = _required_bump_from_state(
            changelog,
            current=current,
            previous=baseline.release_version,
            unreleased_entries=unreleased_entries,
            target_notes=target_notes,
        )
    except OSError as error:
        raise WeeklyReleaseError(f"cannot read CHANGELOG.md: {error}") from error
    tag_type = _git(repo_root, ["cat-file", "-t", f"refs/tags/{baseline.tag}"])
    return ReleaseSnapshot(
        automation_enabled=automation_enabled,
        head_sha=head,
        current_version=current,
        latest_tag=baseline.tag,
        latest_tag_version=baseline.release_version,
        latest_tag_annotated=tag_type == "tag",
        required_bump=required,
        unreleased_entries=unreleased_entries,
        target_section_has_notes=target_notes,
        crate_exists=_crate_exists(crate, current),
        github_release_exists=_github_release_exists(repository, f"v{current}"),
        release_state_target=_release_state_target(repo_root),
        open_pr=_open_pr(repository, f"release/v{current}"),
        expected_app_login=app_login,
    )


def _write_outputs(path: Path, values: dict[str, str]) -> None:
    try:
        with path.open("a", encoding="utf-8", newline="") as output:
            for key, value in values.items():
                if "\n" in value or "\r" in value:
                    raise WeeklyReleaseError(f"output {key} contains a newline")
                output.write(f"{key}={value}\n")
    except OSError as error:
        raise WeeklyReleaseError(f"cannot write workflow outputs: {error}") from error


def main() -> int:
    """CLI entry point for the weekly conductor."""
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    decide_parser = subparsers.add_parser("decide")
    decide_parser.add_argument("--repo-root", type=Path, default=Path.cwd())
    decide_parser.add_argument("--repository", required=True)
    decide_parser.add_argument("--crate", default="fortress-rollback")
    decide_parser.add_argument("--app-login", default="bot-auto-commit[bot]")
    decide_parser.add_argument(
        "--automation-enabled", choices=("true", "false"), default="true"
    )
    decide_parser.add_argument("--github-output", type=Path)
    args = parser.parse_args()
    try:
        snapshot = collect(
            args.repo_root,
            repository=args.repository,
            crate=args.crate,
            app_login=args.app_login,
            automation_enabled=args.automation_enabled == "true",
        )
        decision = decide(snapshot)
        if args.github_output is not None:
            _write_outputs(args.github_output, decision.outputs())
    except (WeeklyReleaseError, ValueError, OSError) as error:
        print(f"weekly-release: error: {error}", file=sys.stderr)
        return 1
    print(f"action={decision.action}")
    print(f"reason={decision.reason}")
    print(f"previous_version={decision.previous_version}")
    print(f"target_version={decision.target_version}")
    print(f"bump={decision.bump}")
    print(f"source_sha={decision.source_sha}")
    if decision.pr_number is not None:
        print(f"pr_number={decision.pr_number}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
