#!/usr/bin/env python3
"""Tests for scripts/docs/check-protocol-version-claims.py."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
CHECKER = REPO_ROOT / "scripts" / "docs" / "check-protocol-version-claims.py"


def _write(repo: Path, rel_path: str, content: str) -> Path:
    path = repo / rel_path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def _repo(tmp_path: Path, version: int = 3) -> Path:
    repo = tmp_path / "repo"
    _write(
        repo,
        "src/lib.rs",
        f"pub const PROTOCOL_VERSION: u8 = {version};\n",
    )
    return repo


def _run(repo: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys_executable(), str(CHECKER), "--repo-root", str(repo)],
        capture_output=True,
        text=True,
        check=False,
    )


def sys_executable() -> str:
    """Return the interpreter running the test suite."""
    import sys

    return sys.executable


def test_current_claim_passes(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/architecture.md",
        "Each protocol-v3 sync request and reply carries the compatibility floor.\n",
    )

    result = _run(repo)

    assert result.returncode == 0, result.stdout + result.stderr
    assert "v3" in result.stdout


def test_stale_claim_fails_with_location_and_expected_version(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/architecture.md",
        "# Network\n\nEach protocol-v2 sync request and reply carries the floor.\n",
    )

    result = _run(repo)

    assert result.returncode == 1
    combined = result.stdout + result.stderr
    assert "docs/architecture.md:3" in combined
    assert "current protocol is v3, but the line claims v2" in combined


def test_historical_wording_is_not_a_current_claim(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/migration.md",
        "Version 0.10 replaces the unversioned prefix with a protocol-v1 prefix.\n"
        "Protocol v1 intentionally rejects unversioned 0.9 packets.\n",
    )

    result = _run(repo)

    assert result.returncode == 0, result.stdout + result.stderr


def test_wiki_mirror_is_scanned(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "wiki/Architecture.md",
        "The stream envelope is not part of protocol-v1's message format.\n",
    )

    result = _run(repo)

    assert result.returncode == 1
    assert "wiki/Architecture.md:1" in result.stdout + result.stderr


def test_rust_doc_comment_is_scanned(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "src/current.rs",
        "/// Stream framing must preserve the protocol-v2 bytes.\n",
    )

    result = _run(repo)

    assert result.returncode == 1, result.stdout + result.stderr
    assert "src/current.rs:1" in result.stdout


def test_released_wire_golden_is_excluded(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "src/network/wire_golden_v2.rs",
        "//! Immutable protocol-v2 bytes.\n",
    )

    result = _run(repo)

    assert result.returncode == 0, result.stdout + result.stderr


def test_historical_diagram_is_not_flagged(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/migration.md",
        'VERSION["version: u8<br/>(exactly 1)"]\n',
    )

    result = _run(repo)

    assert result.returncode == 0, result.stdout + result.stderr


def test_soft_wrapped_claim_is_detected(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/architecture.md",
        "Each protocol-v2 sync request and\nreply carries the compatibility floor.\n",
    )

    result = _run(repo)

    assert result.returncode == 1, result.stdout + result.stderr
    assert "docs/architecture.md:1" in result.stdout
    assert "claims v2" in result.stdout


def test_both_versions_in_acceptance_claim_are_checked(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/threat-model.md",
        "V3 accepts exactly version 2.\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "claims v2" in combined


def test_newer_acceptance_version_is_checked(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/threat-model.md",
        "V3 accepts exactly version 4.\n",
    )

    result = _run(repo)

    assert result.returncode == 1
    assert "claims v4" in result.stdout + result.stderr


def test_matching_acceptance_claim_passes(tmp_path: Path) -> None:
    repo = _repo(tmp_path)
    _write(
        repo,
        "docs/threat-model.md",
        "V3 accepts exactly version 3.\n",
    )

    result = _run(repo)

    assert result.returncode == 0, result.stdout + result.stderr


@pytest.mark.parametrize(
    ("claim", "expected"),
    [
        ("Each protocol-v2 sync request and reply carries the floor.", 0),
        ("Protocol-v2 framing rejects legacy packets.", 1),
        ("decode_message validates the protocol-v2 prelude.", 2),
        ("The prefix is not part of protocol-v2's message format.", 3),
        ("The interval cannot fit the fixed protocol-v2 handshake.", 4),
        ("Framing does not alter the deterministic protocol-v2 message format.", 5),
        ("The protocol-v2 graceful-removal implementation is a barrier.", 6),
        ("Floor-round messages are part of every v2 build.", 7),
        ("V2 accepts exactly version 2.", 8),
        ("Authentication remains deferred in protocol v2.", 9),
        ("Agreement is not implemented by protocol v2.", 10),
        ("The v2 handshake compares the protocol floor.", 11),
        ("Equivocation evidence is not part of v2", 12),
        ("Protocol-v2 connection ID filters packets.", 13),
        ("The equality covers conforming v2 sessions.", 14),
        ('VERSION["version: u8<br/>(exactly 1)"]', 15),
        ("Framing must preserve the protocol-v2 bytes.", 16),
    ],
)
def test_every_current_claim_pattern_is_checked(
    tmp_path: Path, claim: str, expected: int
) -> None:
    repo = _repo(tmp_path)
    _write(repo, "docs/architecture.md", claim + "\n")

    result = _run(repo)

    patterns = _claims()
    assert expected < len(patterns), "test table is longer than the checker patterns"
    assert patterns[expected].search(claim), (
        f"pattern {expected} does not match {claim!r}"
    )
    assert result.returncode == 1, claim
    assert "current protocol is v3" in result.stdout + result.stderr


def _claims() -> list[re.Pattern[str]]:
    import importlib.util
    import sys

    spec = importlib.util.spec_from_file_location("protocol_claim_checker", CHECKER)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return list(module.CLAIM_PATTERNS)


def test_malformed_version_declaration_fails_closed(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    _write(
        repo,
        "src/lib.rs",
        "pub const PROTOCOL_VERSION: u8 = 3;\npub const PROTOCOL_VERSION: u8 = 3;\n",
    )

    result = _run(repo)

    assert result.returncode != 0
    assert "exactly one literal" in result.stderr


def test_repository_documentation_passes() -> None:
    result = subprocess.run(
        [sys_executable(), str(CHECKER), "--repo-root", str(REPO_ROOT)],
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
