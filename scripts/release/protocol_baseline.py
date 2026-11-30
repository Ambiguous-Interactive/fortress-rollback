#!/usr/bin/env python3
"""Resolve the released wire-protocol baseline from the latest release tag."""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

STRICT_TAG = re.compile(
    r"^v(?P<major>0|[1-9][0-9]*)\.(?P<minor>0|[1-9][0-9]*)\."
    r"(?P<patch>0|[1-9][0-9]*)$"
)
PROTOCOL_VERSION = re.compile(
    r"(?m)^pub const PROTOCOL_VERSION: u8 = (?P<version>[0-9]+);$"
)
MAX_PROTOCOL_VERSION = (1 << 8) - 1


class ProtocolBaselineError(RuntimeError):
    """The released protocol baseline cannot be resolved safely."""


@dataclass(frozen=True)
class ProtocolBaseline:
    """The protocol contract shipped by the latest release tag."""

    tag: str
    release_version: str
    protocol_version: int

    @property
    def maximum_protocol_version(self) -> int:
        """Return the highest protocol allowed on unreleased development."""
        return min(self.protocol_version + 1, MAX_PROTOCOL_VERSION)


def _git(repo_root: Path, args: list[str]) -> str:
    try:
        result = subprocess.run(
            ["git", "-C", str(repo_root), *args],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise ProtocolBaselineError(f"could not start git: {error}") from error
    if result.returncode != 0:
        details = (result.stderr or result.stdout).strip()
        raise ProtocolBaselineError(
            f"git {' '.join(args)} failed with exit code {result.returncode}: {details}"
        )
    return result.stdout


def parse_release_tag(tag: str) -> tuple[int, int, int]:
    """Parse one strict stable release tag."""
    match = STRICT_TAG.fullmatch(tag)
    if match is None:
        raise ProtocolBaselineError(f"release tag {tag!r} is not strict vX.Y.Z")
    return (
        int(match.group("major")),
        int(match.group("minor")),
        int(match.group("patch")),
    )


def release_tags(repo_root: Path) -> list[str]:
    """Return stable release tags reachable from HEAD, newest first."""
    output = _git(repo_root, ["tag", "--merged", "HEAD", "--list", "v*"])
    parsed: list[tuple[tuple[int, int, int], str]] = []
    for tag in (line.strip() for line in output.splitlines()):
        if not tag:
            continue
        try:
            version = parse_release_tag(tag)
        except ProtocolBaselineError:
            continue
        parsed.append((version, tag))
    parsed.sort(key=lambda item: item[0], reverse=True)
    return [tag for _version, tag in parsed]


def latest_release_version(repo_root: Path) -> str | None:
    """Return the newest stable release version, or None without a tagged commit."""
    try:
        tags = release_tags(repo_root)
    except ProtocolBaselineError as error:
        if "malformed object name HEAD" in str(error):
            return None
        raise
    if not tags:
        return None
    return tags[0].removeprefix("v")


def protocol_at_tag(repo_root: Path, tag: str) -> int:
    """Read the exact protocol version committed by one release tag."""
    text = _git(repo_root, ["show", f"{tag}:src/lib.rs"])
    matches = PROTOCOL_VERSION.findall(text)
    if len(matches) != 1:
        raise ProtocolBaselineError(
            f"{tag}:src/lib.rs must contain exactly one literal PROTOCOL_VERSION"
        )
    version = int(matches[0])
    if version > MAX_PROTOCOL_VERSION:
        raise ProtocolBaselineError(
            f"{tag} protocol version {version} exceeds the u8 wire field"
        )
    return version


def resolve(repo_root: Path) -> ProtocolBaseline | None:
    """Resolve the latest release baseline, or None when no release tag exists."""
    repo_root = repo_root.resolve()
    tags = release_tags(repo_root)
    if not tags:
        return None
    tag = tags[0]
    return ProtocolBaseline(
        tag=tag,
        release_version=tag.removeprefix("v"),
        protocol_version=protocol_at_tag(repo_root, tag),
    )


def validate_candidate(repo_root: Path, current_version: int) -> ProtocolBaseline:
    """Require the current protocol to be released or exactly one step ahead."""
    baseline = resolve(repo_root)
    if baseline is None:
        raise ProtocolBaselineError(
            "no stable vX.Y.Z release tag is reachable from HEAD"
        )
    if current_version < baseline.protocol_version:
        raise ProtocolBaselineError(
            f"current protocol {current_version} is older than released "
            f"{baseline.protocol_version} ({baseline.tag})"
        )
    if current_version > baseline.maximum_protocol_version:
        raise ProtocolBaselineError(
            f"current protocol {current_version} exceeds released "
            f"{baseline.protocol_version} ({baseline.tag}) by more than one version; "
            "collapse unreleased protocol revisions before release"
        )
    return baseline


def main() -> int:
    """CLI entry point for diagnostics and workflow gates."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo-root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    args = parser.parse_args()
    try:
        baseline = resolve(args.repo_root)
        if baseline is None:
            raise ProtocolBaselineError(
                "no stable vX.Y.Z release tag is reachable from HEAD"
            )
        current_text = (args.repo_root / "src" / "lib.rs").read_text(encoding="utf-8")
        matches = PROTOCOL_VERSION.findall(current_text)
        if len(matches) != 1:
            raise ProtocolBaselineError(
                "src/lib.rs must contain exactly one literal PROTOCOL_VERSION"
            )
        current = int(matches[0])
        validate_candidate(args.repo_root, current)
    except (OSError, UnicodeError, ProtocolBaselineError) as error:
        print(f"protocol-baseline: error: {error}", file=sys.stderr)
        return 1
    print(f"release_tag={baseline.tag}")
    print(f"release_version={baseline.release_version}")
    print(f"released_protocol_version={baseline.protocol_version}")
    print(f"maximum_protocol_version={baseline.maximum_protocol_version}")
    print(f"current_protocol_version={current}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
