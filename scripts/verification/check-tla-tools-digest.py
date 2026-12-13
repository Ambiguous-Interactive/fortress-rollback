#!/usr/bin/env python3
"""Reconcile the pinned TLA+ tools digest with upstream release metadata.

`.tla-tools-version` and `.tla-tools-digest` are self-consistent on their own:
the fetcher verifies that the downloaded jar matches the committed digest, but
nothing proves the committed pair names the artifact the TLA+ project actually
published. A mistyped or stale pair therefore merges green and only fails the
post-merge TLA+ lane (issue #665). This helper closes that gap by comparing the
pin with the release asset's published `sha256:` digest.

The TLA+ project rebuilds the rolling `tla2tools.jar` for an existing release
tag, so the upstream digest can change without a commit here. Every failure is
one `error:` line naming the version, the pinned digest, and the upstream
digest. Two modes handle that drift. `--warn-on-drift` reports it as one
`::warning::` line and exits 0; the scheduled `CI - Verification` lane uses it.
`--rotate` rewrites `--digest-file` to the published digest and exits 0; the
`TLA+ Tools Rotation` workflow uses it before re-running every spec. Neither mode
relaxes any other check, so a missing asset or digest still fails.

Usage:
    python3 scripts/verification/check-tla-tools-digest.py
    python3 scripts/verification/check-tla-tools-digest.py --fixture release.json

Options:
    --rotate             On drift, rewrite the digest file and exit 0
    --warn-on-drift      On drift, print one ::warning:: line and exit 0
    --github-output PATH Append rotated=, version=, pinned=, upstream= step outputs
    --version-file PATH  Pinned TLA+ release (default: <project>/.tla-tools-version)
    --digest-file PATH   Pinned jar digest (default: <project>/.tla-tools-digest)
    --repository OWNER/NAME  Source repository (default: tlaplus/tlaplus)
    --api-url URL        GitHub API base (default: https://api.github.com)
    --fixture PATH       Replay a recorded release payload instead of the network
    --timeout SECONDS    HTTP timeout (default: 30)

Authentication uses the first set of `GITHUB_PERSONAL_ACCESS_TOKEN`, `GH_TOKEN`,
or `GITHUB_TOKEN`; the token is only ever sent to the validated API URL and is
never printed. Redirects are refused so a bearer token cannot be forwarded to a
different origin.

Exit codes: 0 when the pin matches the published asset, or on a digest mismatch
under `--rotate` or `--warn-on-drift`; 1 for any other mismatch, missing
metadata, unreadable pin, or transport failure; 2 for a usage error.
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping, Sequence, cast

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
# Shared guard so a parsed array/object fails closed before set or dict
# membership hashes it. scripts/tests/test_verification_membership_guards.py
# rejects a raw membership over a module-level set or dict.
from json_contract import is_member  # noqa: E402

PROJECT_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_VERSION_FILE = PROJECT_ROOT / ".tla-tools-version"
DEFAULT_DIGEST_FILE = PROJECT_ROOT / ".tla-tools-digest"
DEFAULT_REPOSITORY = "tlaplus/tlaplus"
DEFAULT_API_URL = "https://api.github.com"
ASSET_NAME = "tla2tools.jar"
HTTP_TIMEOUT_SECONDS = 30
LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost"})
TOKEN_VARIABLES = ("GITHUB_PERSONAL_ACCESS_TOKEN", "GH_TOKEN", "GITHUB_TOKEN")
VERSION_PATTERN = re.compile(r"[0-9A-Za-z][0-9A-Za-z._-]{0,63}")
REPOSITORY_PATTERN = re.compile(r"[0-9A-Za-z_.-]+/[0-9A-Za-z_.-]+")
HEX_DIGITS = frozenset("0123456789abcdef")


class PinError(RuntimeError):
    """An actionable pin reconciliation failure."""


@dataclass(frozen=True)
class Pin:
    """The committed version and digest pair."""

    version: str
    digest: str


def _read_single_line(path: Path, label: str) -> str:
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        raise PinError(f"cannot read the {label} at {path}: {error}") from error
    value = text.strip()
    if not value:
        raise PinError(f"the {label} at {path} is empty")
    return value


def normalize_digest(value: str, source: str) -> str:
    """Return the bare lowercase hex form of a SHA-256 digest."""
    raw = value.strip()
    if raw.lower().startswith("sha256:"):
        raw = raw[len("sha256:") :]
    raw = raw.lower()
    if len(raw) != 64 or any(not is_member(character, HEX_DIGITS) for character in raw):
        raise PinError(f"{source} is not a SHA-256 digest: {value!r}")
    return raw


def read_pin(version_file: Path, digest_file: Path) -> Pin:
    """Read and validate the committed pin files."""
    version = _read_single_line(version_file, "TLA+ tools version file")
    if VERSION_PATTERN.fullmatch(version) is None:
        raise PinError(
            f"the TLA+ tools version file at {version_file} is not a release tag: {version!r}"
        )
    if version.startswith("v"):
        # Both the fetcher and the reconciler build the tag as `v<version>`, so
        # a leading `v` would request `vv<version>` from GitHub.
        raise PinError(
            f"the TLA+ tools version file at {version_file} must be a bare "
            f"release number without a leading 'v': {version!r}"
        )
    digest = normalize_digest(
        _read_single_line(digest_file, "TLA+ tools digest file"),
        f"the TLA+ tools digest file at {digest_file}",
    )
    return Pin(version=version, digest=digest)


def _mapping(value: object, source: str) -> Mapping[str, object]:
    if not isinstance(value, dict):
        raise PinError(f"{source}: expected a JSON object")
    return cast(Mapping[str, object], value)


def asset_digest(payload: object, pin: Pin) -> str:
    """Return the published SHA-256 of the pinned release's tools jar.

    Every diagnostic names the pinned version and digest, so a failure is
    actionable without re-reading the pin files.
    """
    version = pin.version
    pinned = f"pinned {pin.digest}"
    release = _mapping(payload, "release metadata")
    tag = release.get("tag_name")
    if not isinstance(tag, str) or not tag:
        raise PinError(f"release metadata has no tag_name ({pinned})")
    if tag != f"v{version}":
        raise PinError(
            f"release metadata describes {tag}, not the pinned v{version} ({pinned})"
        )
    assets = release.get("assets")
    if not isinstance(assets, list):
        raise PinError(
            f"release metadata for v{version} has no assets array ({pinned})"
        )
    for entry in assets:
        asset = _mapping(entry, f"release metadata for v{version} assets")
        if asset.get("name") != ASSET_NAME:
            continue
        digest = asset.get("digest")
        if not isinstance(digest, str) or not digest:
            raise PinError(
                f"release v{version} asset {ASSET_NAME} has no published digest "
                f"({pinned}, upstream digest unavailable)"
            )
        if not digest.lower().startswith("sha256:"):
            raise PinError(
                f"release v{version} asset {ASSET_NAME} digest is not sha256: "
                f"{digest!r} ({pinned})"
            )
        return normalize_digest(
            digest, f"release v{version} asset {ASSET_NAME} digest"
        )
    raise PinError(
        f"release v{version} has no {ASSET_NAME} asset "
        f"({pinned}, upstream digest unavailable)"
    )


def validate_api_url(api_url: str) -> str:
    """Return the API base URL without a trailing slash, or fail closed."""
    try:
        parsed = urllib.parse.urlsplit(api_url)
        host = parsed.hostname
    except ValueError as error:
        raise PinError(f"--api-url is not a valid URL: {api_url!r}: {error}") from error
    if parsed.scheme == "https" and parsed.netloc and host is not None:
        return api_url.rstrip("/")
    if parsed.scheme == "http" and is_member(host, LOOPBACK_HOSTS):
        return api_url.rstrip("/")
    raise PinError(
        "--api-url must be an https URL with a host; http is allowed only for "
        f"a loopback test endpoint: {api_url!r}"
    )


def validate_repository(repository: str) -> str:
    if REPOSITORY_PATTERN.fullmatch(repository) is None:
        raise PinError(f"--repository must be OWNER/NAME: {repository!r}")
    return repository


class _RefuseRedirects(urllib.request.HTTPRedirectHandler):
    """Refuse redirects so a bearer token cannot cross origins."""

    def redirect_request(
        self,
        req: urllib.request.Request,
        fp: Any,
        code: int,
        msg: str,
        headers: Any,
        newurl: str,
    ) -> None:
        del req, fp, headers
        raise PinError(
            f"GitHub API redirected ({code} {msg}) to {newurl}; refusing to "
            "follow a redirect with a credential"
        )


def token_from_environment(environment: Mapping[str, str] | None = None) -> str:
    """Return the first configured GitHub token, or an empty string."""
    source = os.environ if environment is None else environment
    for variable in TOKEN_VARIABLES:
        value = source.get(variable, "").strip()
        if value:
            return value
    return ""


def fetch_release(
    repository: str,
    version: str,
    api_url: str,
    timeout: float,
    token: str,
) -> object:
    """Fetch the GitHub release metadata for one tag."""
    url = f"{api_url}/repos/{repository}/releases/tags/v{version}"
    headers = {
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "fortress-rollback-tla-tools-pin",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(url, headers=headers)
    opener = urllib.request.build_opener(_RefuseRedirects)
    try:
        with opener.open(request, timeout=timeout) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        raise PinError(
            f"GitHub API returned HTTP {error.code} for {url}"
        ) from error
    except urllib.error.URLError as error:
        raise PinError(f"cannot reach the GitHub API at {url}: {error.reason}") from error
    except (TimeoutError, OSError) as error:
        raise PinError(f"cannot reach the GitHub API at {url}: {error}") from error
    except http.client.HTTPException as error:
        raise PinError(f"malformed HTTP response for {url}: {error}") from error
    except json.JSONDecodeError as error:
        raise PinError(f"GitHub API returned invalid JSON for {url}: {error}") from error
    except UnicodeError as error:
        raise PinError(
            f"GitHub API returned a non-UTF-8 body for {url}: {error}"
        ) from error


def load_fixture(path: Path) -> object:
    """Read a recorded release payload used by tests and offline triage."""
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        raise PinError(f"cannot read the fixture at {path}: {error}") from error
    try:
        return json.loads(text)
    except json.JSONDecodeError as error:
        raise PinError(f"fixture at {path} is not valid JSON: {error}") from error


def reconcile(
    pin: Pin,
    payload: object,
    repository: str,
) -> str:
    """Compare the pin with the payload and return the upstream digest."""
    upstream = asset_digest(payload, pin)
    if upstream != pin.digest:
        raise PinError(
            f"TLA+ tools digest mismatch for v{pin.version}: pinned {pin.digest}, "
            f"upstream {upstream} ({repository} release asset {ASSET_NAME})"
        )
    return upstream


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Reconcile .tla-tools-digest with the pinned release asset's "
            "published sha256 digest."
        )
    )
    parser.add_argument(
        "--version-file", type=Path, default=DEFAULT_VERSION_FILE
    )
    parser.add_argument("--digest-file", type=Path, default=DEFAULT_DIGEST_FILE)
    parser.add_argument("--repository", default=DEFAULT_REPOSITORY)
    parser.add_argument("--api-url", default=DEFAULT_API_URL)
    parser.add_argument(
        "--fixture",
        type=Path,
        help="Replay a recorded release payload instead of the network",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=HTTP_TIMEOUT_SECONDS,
        help=f"HTTP timeout in seconds (default: {HTTP_TIMEOUT_SECONDS})",
    )
    drift = parser.add_mutually_exclusive_group()
    drift.add_argument(
        "--rotate",
        action="store_true",
        help=(
            "On drift, rewrite --digest-file with the published digest and "
            "exit 0 (the TLA+ Tools Rotation workflow)"
        ),
    )
    drift.add_argument(
        "--warn-on-drift",
        action="store_true",
        help=(
            "Report drift as one ::warning:: line and exit 0 (the scheduled "
            "TLA+ lane; the rotation workflow resolves the drift)"
        ),
    )
    parser.add_argument(
        "--github-output",
        type=Path,
        help="Append rotated=, version=, pinned= and upstream= to this file",
    )
    return parser


def write_github_output(path: Path, values: Mapping[str, str]) -> None:
    """Append `key=value` lines for a GitHub Actions step output."""
    try:
        with path.open("a", encoding="utf-8") as handle:
            for key, value in values.items():
                handle.write(f"{key}={value}\n")
    except OSError as error:
        raise PinError(f"cannot write step outputs to {path}: {error}") from error


def main(argv: Sequence[str] | None = None) -> int:
    """Entry point: one error line on failure, one confirmation on success."""
    args = build_parser().parse_args(argv)
    try:
        pin = read_pin(args.version_file, args.digest_file)
        repository = validate_repository(args.repository)
        if args.fixture is not None:
            payload = load_fixture(args.fixture)
        else:
            api_url = validate_api_url(args.api_url)
            if args.timeout <= 0:
                raise PinError("--timeout must be greater than zero")
            payload = fetch_release(
                repository,
                pin.version,
                api_url,
                args.timeout,
                token_from_environment(),
            )
        if args.rotate or args.warn_on_drift:
            upstream = asset_digest(payload, pin)
        else:
            upstream = reconcile(pin, payload, repository)
        rotated = upstream != pin.digest and args.rotate
        if rotated:
            try:
                args.digest_file.write_text(f"{upstream}\n", encoding="utf-8")
            except OSError as error:
                raise PinError(
                    f"cannot rewrite the TLA+ tools digest file at "
                    f"{args.digest_file}: {error}"
                ) from error
        if args.github_output is not None:
            write_github_output(
                args.github_output,
                {
                    "rotated": "true" if rotated else "false",
                    "version": pin.version,
                    "pinned": pin.digest,
                    "upstream": upstream,
                },
            )
    except PinError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    if rotated:
        print(
            f"TLA+ tools pin v{pin.version} rotated: sha256 {pin.digest} -> "
            f"{upstream} ({repository} release asset {ASSET_NAME})"
        )
    elif upstream != pin.digest:
        print(
            f"::warning::TLA+ tools digest drift for v{pin.version}: pinned "
            f"{pin.digest}, upstream {upstream} ({repository} release asset "
            f"{ASSET_NAME}); the TLA+ Tools Rotation workflow proposes the new pin"
        )
    else:
        print(
            f"TLA+ tools pin v{pin.version} verified: sha256 {upstream} matches "
            f"{repository} release asset {ASSET_NAME}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
