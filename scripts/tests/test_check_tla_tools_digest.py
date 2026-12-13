#!/usr/bin/env python3
"""Regression tests for the TLA+ tools pin reconciliation (issue #665)."""

from __future__ import annotations

import http.server
import json
import os
import socketserver
import subprocess
import sys
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "scripts" / "verification" / "check-tla-tools-digest.py"

PINNED_DIGEST = "a" * 64
UPSTREAM_DIGEST = "b" * 64
TOKEN_VARIABLES = ("GITHUB_PERSONAL_ACCESS_TOKEN", "GH_TOKEN", "GITHUB_TOKEN")


def _release(
    *,
    version: str = "1.8.0",
    name: str = "tla2tools.jar",
    digest: str | None = f"sha256:{UPSTREAM_DIGEST}",
    extra_assets: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    asset: dict[str, object] = {"name": name}
    if digest is not None:
        asset["digest"] = digest
    assets = [asset, *(extra_assets or [])]
    return {"tag_name": f"v{version}", "assets": assets}


def _write_pin(
    root: Path,
    *,
    version: str = "1.8.0",
    digest: str = PINNED_DIGEST,
) -> tuple[Path, Path]:
    version_file = root / ".tla-tools-version"
    digest_file = root / ".tla-tools-digest"
    version_file.write_text(f"{version}\n", encoding="utf-8")
    digest_file.write_text(f"{digest}\n", encoding="utf-8")
    return version_file, digest_file


def _write_fixture(root: Path, payload: object) -> Path:
    fixture = root / "release.json"
    fixture.write_text(json.dumps(payload), encoding="utf-8")
    return fixture


def _run(
    root: Path,
    *args: str,
    token: str | None = None,
) -> subprocess.CompletedProcess[str]:
    version_file, digest_file = root / ".tla-tools-version", root / ".tla-tools-digest"
    env = dict(os.environ)
    for variable in TOKEN_VARIABLES:
        env.pop(variable, None)
    if token is not None:
        env["GITHUB_TOKEN"] = token
    return subprocess.run(
        [
            sys.executable,
            str(SCRIPT),
            "--version-file",
            str(version_file),
            "--digest-file",
            str(digest_file),
            *args,
        ],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env=env,
    )


def _error_lines(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [line for line in result.stderr.splitlines() if line.startswith("error:")]


class _RecordingHandler(http.server.BaseHTTPRequestHandler):
    """Serve one canned response and record every request it receives."""

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler API
        self.server.requests.append(  # type: ignore[attr-defined]
            (self.path, {key.lower(): value for key, value in self.headers.items()})
        )
        self.server.respond(self)  # type: ignore[attr-defined]

    def log_message(self, *args: object) -> None:
        """Silence the default stderr access log."""


class _Server(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True


class _RecordingServer:
    def __init__(self, respond) -> None:  # type: ignore[no-untyped-def]
        self.requests: list[tuple[str, dict[str, str]]] = []
        self._httpd = _Server(("127.0.0.1", 0), _RecordingHandler)
        self._httpd.requests = self.requests
        self._httpd.respond = respond
        self._thread = threading.Thread(target=self._httpd.serve_forever, daemon=True)
        self._thread.start()

    @property
    def url(self) -> str:
        host, port = self._httpd.server_address[:2]
        return f"http://{host}:{port}"

    def close(self) -> None:
        self._httpd.shutdown()
        self._httpd.server_close()
        self._thread.join(timeout=5)


def _json_response(payload: object):
    body = json.dumps(payload).encode("utf-8")

    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(200)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(body)))
        handler.end_headers()
        handler.wfile.write(body)

    return respond


def _raw_response(status: int, body: bytes):
    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(status)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(body)))
        handler.end_headers()
        handler.wfile.write(body)

    return respond


def _status_response(status: int, location: str | None = None):
    def respond(handler: http.server.BaseHTTPRequestHandler) -> None:
        handler.send_response(status)
        if location is not None:
            handler.send_header("Location", location)
        handler.send_header("Content-Length", "0")
        handler.end_headers()

    return respond


@contextmanager
def _serving(respond) -> Iterator[_RecordingServer]:  # type: ignore[no-untyped-def]
    server = _RecordingServer(respond)
    try:
        yield server
    finally:
        server.close()


def test_matching_fixture_digest_passes(tmp_path: Path) -> None:
    _write_pin(tmp_path, digest=f"sha256:{UPSTREAM_DIGEST}")
    fixture = _write_fixture(tmp_path, _release())

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 0, result.stderr
    assert f"v1.8.0 verified: sha256 {UPSTREAM_DIGEST}" in result.stdout
    assert "tla2tools.jar" in result.stdout
    assert "error:" not in result.stderr


def test_mismatched_fixture_digest_fails_with_one_error_line(tmp_path: Path) -> None:
    _write_pin(tmp_path, digest=PINNED_DIGEST)
    fixture = _write_fixture(tmp_path, _release())

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "mismatch" in errors[0]
    assert f"pinned {PINNED_DIGEST}" in errors[0]
    assert f"upstream {UPSTREAM_DIGEST}" in errors[0]
    assert "tla2tools.jar" in errors[0]
    assert "Traceback" not in result.stderr


def _outputs(path: Path) -> dict[str, str]:
    lines = path.read_text(encoding="utf-8").splitlines()
    return dict(line.split("=", 1) for line in lines)


def test_rotate_rewrites_a_drifted_pin_to_the_upstream_digest(tmp_path: Path) -> None:
    """v1.8.0 is a rolling prerelease: upstream rebuilds its jar under the
    same tag. --rotate moves the pin to the published digest for the
    rotation workflow, which then re-runs every spec before proposing it."""
    _, digest_file = _write_pin(tmp_path, digest=PINNED_DIGEST)
    fixture = _write_fixture(tmp_path, _release())
    outputs = tmp_path / "github-output"

    result = _run(
        tmp_path, "--fixture", str(fixture), "--rotate", "--github-output", str(outputs)
    )

    assert result.returncode == 0, result.stderr
    assert digest_file.read_text(encoding="utf-8") == f"{UPSTREAM_DIGEST}\n"
    assert f"rotated: sha256 {PINNED_DIGEST} -> {UPSTREAM_DIGEST}" in result.stdout
    assert _outputs(outputs) == {
        "rotated": "true",
        "version": "1.8.0",
        "pinned": PINNED_DIGEST,
        "upstream": UPSTREAM_DIGEST,
    }


def test_rotate_leaves_a_current_pin_alone(tmp_path: Path) -> None:
    _, digest_file = _write_pin(tmp_path, digest=UPSTREAM_DIGEST)
    before = digest_file.read_text(encoding="utf-8")
    fixture = _write_fixture(tmp_path, _release())
    outputs = tmp_path / "github-output"

    result = _run(
        tmp_path, "--fixture", str(fixture), "--rotate", "--github-output", str(outputs)
    )

    assert result.returncode == 0, result.stderr
    assert digest_file.read_text(encoding="utf-8") == before
    assert "verified" in result.stdout
    assert _outputs(outputs)["rotated"] == "false"


def test_rotate_still_fails_closed_without_a_published_digest(tmp_path: Path) -> None:
    _, digest_file = _write_pin(tmp_path, digest=PINNED_DIGEST)
    before = digest_file.read_text(encoding="utf-8")
    fixture = _write_fixture(tmp_path, _release(digest=None))

    result = _run(tmp_path, "--fixture", str(fixture), "--rotate")

    assert result.returncode == 1
    assert len(_error_lines(result)) == 1, result.stderr
    assert digest_file.read_text(encoding="utf-8") == before


def test_warn_on_drift_reports_a_warning_and_passes(tmp_path: Path) -> None:
    """The scheduled TLA+ lane reports drift without failing: the rotation
    workflow resolves it, and the PR gate still fails a drifted pin."""
    _, digest_file = _write_pin(tmp_path, digest=PINNED_DIGEST)
    before = digest_file.read_text(encoding="utf-8")
    fixture = _write_fixture(tmp_path, _release())

    result = _run(tmp_path, "--fixture", str(fixture), "--warn-on-drift")

    assert result.returncode == 0, result.stderr
    warnings = [line for line in result.stdout.splitlines() if line.startswith("::warning::")]
    assert len(warnings) == 1, result.stdout
    assert f"pinned {PINNED_DIGEST}" in warnings[0]
    assert f"upstream {UPSTREAM_DIGEST}" in warnings[0]
    assert digest_file.read_text(encoding="utf-8") == before


def test_warn_on_drift_still_fails_closed_without_a_published_digest(
    tmp_path: Path,
) -> None:
    _write_pin(tmp_path, digest=PINNED_DIGEST)
    fixture = _write_fixture(tmp_path, _release(digest=None))

    result = _run(tmp_path, "--fixture", str(fixture), "--warn-on-drift")

    assert result.returncode == 1
    assert len(_error_lines(result)) == 1, result.stderr


def test_rotate_and_warn_on_drift_are_exclusive(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    fixture = _write_fixture(tmp_path, _release())

    result = _run(tmp_path, "--fixture", str(fixture), "--rotate", "--warn-on-drift")

    assert result.returncode == 2
    assert "not allowed with" in result.stderr


def test_digest_differing_in_one_byte_fails_with_both_digests(
    tmp_path: Path,
) -> None:
    """A prefix-only comparison must not pass a near-miss digest."""
    near_miss = UPSTREAM_DIGEST[:-1] + ("c" if UPSTREAM_DIGEST[-1] != "c" else "d")
    _write_pin(tmp_path, digest=near_miss)
    fixture = _write_fixture(tmp_path, _release())

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert f"pinned {near_miss}" in errors[0]
    assert f"upstream {UPSTREAM_DIGEST}" in errors[0]


def test_missing_tools_asset_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    fixture = _write_fixture(tmp_path, _release(name="tla2tools-sources.jar"))

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    assert "has no tla2tools.jar asset" in result.stderr
    assert f"pinned {PINNED_DIGEST}" in result.stderr
    assert "upstream digest unavailable" in result.stderr


def test_asset_without_a_published_digest_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    fixture = _write_fixture(tmp_path, _release(digest=None))

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    assert "has no published digest" in result.stderr
    assert f"pinned {PINNED_DIGEST}" in result.stderr
    assert "upstream digest unavailable" in result.stderr


def test_non_sha256_asset_digest_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    fixture = _write_fixture(tmp_path, _release(digest="sha512:" + "c" * 128))

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    assert "digest is not sha256" in result.stderr
    assert f"pinned {PINNED_DIGEST}" in result.stderr


def test_release_tag_for_a_different_version_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path, version="1.8.0")
    fixture = _write_fixture(tmp_path, _release(version="1.9.0"))

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    assert "describes v1.9.0, not the pinned v1.8.0" in result.stderr
    assert f"pinned {PINNED_DIGEST}" in result.stderr


def test_version_with_a_leading_v_fails_closed(tmp_path: Path) -> None:
    """Both the fetcher and the reconciler build the URL as `v<version>`."""
    _write_pin(tmp_path, version="v1.8.0")

    result = _run(tmp_path)

    assert result.returncode == 1
    assert "without a leading 'v'" in result.stderr
    assert "vv1.8.0" not in result.stderr


@pytest.mark.parametrize("missing", ["version", "digest"])
def test_missing_pin_file_fails_closed(tmp_path: Path, missing: str) -> None:
    _write_pin(tmp_path)
    (tmp_path / f".tla-tools-{missing}").unlink()

    result = _run(tmp_path)

    assert result.returncode == 1
    assert f"cannot read the TLA+ tools {missing} file" in result.stderr


def test_malformed_pinned_digest_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path, digest="not-a-digest")

    result = _run(tmp_path)

    assert result.returncode == 1
    assert "is not a SHA-256 digest" in result.stderr


def test_malformed_fixture_fails_closed_without_a_traceback(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    fixture = tmp_path / "release.json"
    fixture.write_text("{not json", encoding="utf-8")

    result = _run(tmp_path, "--fixture", str(fixture))

    assert result.returncode == 1
    assert "is not valid JSON" in result.stderr
    assert "Traceback" not in result.stderr


def test_plain_http_to_a_public_host_fails_closed(tmp_path: Path) -> None:
    _write_pin(tmp_path)

    result = _run(tmp_path, "--api-url", "http://example.invalid")

    assert result.returncode == 1
    assert "--api-url must be an https URL" in result.stderr


def test_loopback_api_matches_the_published_digest(tmp_path: Path) -> None:
    _write_pin(tmp_path, digest=f"sha256:{UPSTREAM_DIGEST}")
    with _serving(_json_response(_release())) as server:
        result = _run(tmp_path, "--api-url", server.url)

    assert result.returncode == 0, result.stderr
    path, headers = server.requests[0]
    assert path == "/repos/tlaplus/tlaplus/releases/tags/v1.8.0"
    assert "authorization" not in headers


def test_loopback_api_sends_the_configured_token(tmp_path: Path) -> None:
    _write_pin(tmp_path, digest=f"sha256:{UPSTREAM_DIGEST}")
    with _serving(_json_response(_release())) as server:
        result = _run(tmp_path, "--api-url", server.url, token="test-credential")

    assert result.returncode == 0, result.stderr
    _, headers = server.requests[0]
    assert headers["authorization"] == "Bearer test-credential"
    assert "test-credential" not in result.stdout + result.stderr


def test_redirect_is_refused_without_forwarding_the_token(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    # The sink is the redirect target, so an unfollowed redirect is the only way
    # it can stay empty; a connection-refused decoy would not prove anything.
    with _serving(_json_response(_release())) as sink:
        with _serving(_status_response(302, f"{sink.url}/target")) as origin:
            result = _run(
                tmp_path,
                "--api-url",
                origin.url,
                "--timeout",
                "5",
                token="test-credential",
            )
        sink_requests = list(sink.requests)

    assert result.returncode == 1
    assert "refusing to follow a redirect with a credential" in result.stderr
    assert sink_requests == []
    assert "test-credential" not in result.stdout + result.stderr


def test_http_error_reports_the_status(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    with _serving(_status_response(404)) as server:
        result = _run(tmp_path, "--api-url", server.url)

    assert result.returncode == 1
    assert "HTTP 404" in result.stderr


def test_non_utf8_response_fails_closed_without_a_traceback(tmp_path: Path) -> None:
    _write_pin(tmp_path)
    with _serving(_raw_response(200, b"\xff\xff\xff\xffnot utf-8")) as server:
        result = _run(tmp_path, "--api-url", server.url)

    assert result.returncode == 1
    errors = _error_lines(result)
    assert len(errors) == 1, result.stderr
    assert "non-UTF-8 body" in errors[0]
    assert "Traceback" not in result.stderr
