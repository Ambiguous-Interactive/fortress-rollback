#!/usr/bin/env python3
"""Tests for the removed-floor-identifier guard in scripts/ci/check-doc-claims.py.

The floor-round work (S55) removed two production identifiers:
``UdpProtocol::peer_pessimistic_floor`` (now ``round_floor``) and the
``Input::pessimistic_floor`` wire field (now ``FloorReply::floors``). The guard
fails when a tracked doc/comment line names one of them WITHOUT a same-line
historical qualifier, and accepts qualified historical narrative. These tests
exercise the ``find`` fallback path (the temp repo is not a git work tree).
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
CHECKER_SOURCE = REPO_ROOT / "scripts" / "ci" / "check-doc-claims.py"
PROTOCOL_CLAIMS_SOURCE = (
    REPO_ROOT / "scripts" / "docs" / "check-protocol-version-claims.py"
)


def _setup_repo(tmp_path: Path) -> Path:
    """Create a temp tree with the checker plus the stubs it needs to run.

    The checker also runs a codec-helper scan, a protocol-version claim scan, and
    the Rust semantic-claim checker in process; provide minimal stand-ins so
    execution reaches the floor-identifier guard regardless of those unrelated
    checks.
    """
    repo = tmp_path / "repo"
    checker = repo / "scripts" / "ci" / CHECKER_SOURCE.name
    checker.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(CHECKER_SOURCE, checker)

    protocol_claims = (
        repo / "scripts" / "docs" / PROTOCOL_CLAIMS_SOURCE.name
    )
    protocol_claims.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(PROTOCOL_CLAIMS_SOURCE, protocol_claims)
    lib = repo / "src" / "lib.rs"
    lib.parent.mkdir(parents=True, exist_ok=True)
    lib.write_text("pub const PROTOCOL_VERSION: u8 = 3;\n", encoding="utf-8")

    # Minimal codec.rs so the decode-helper discovery has a file to read.
    codec = repo / "src" / "network" / "codec.rs"
    codec.parent.mkdir(parents=True, exist_ok=True)
    codec.write_text("fn decode_bounded_with_consumed() {}\n", encoding="utf-8")

    # Stub semantic-claim checker that always succeeds (it is a separate concern).
    _write_semantic_stub(repo, SEMANTIC_STUB)
    return repo


# The API check-doc-claims.py imports from the semantic checker: an empty Rust
# file scope and a passing check.
SEMANTIC_STUB = """\
from pathlib import Path


def repo_root_from_script():
    return Path(__file__).resolve().parents[2]


def collect_rust_files(repo_root, files):
    return []


def main(argv=None):
    print("stub ok")
    return 0
"""


def _write_semantic_stub(repo: Path, source: str) -> None:
    semantic = repo / "scripts" / "hooks" / "check-rust-semantic-claims.py"
    semantic.parent.mkdir(parents=True, exist_ok=True)
    semantic.write_text(source, encoding="utf-8")


def _write(repo: Path, rel_path: str, content: str) -> Path:
    path = repo / rel_path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def _run(repo: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "scripts/ci/check-doc-claims.py"],
        cwd=repo,
        capture_output=True,
        text=True,
        check=False,
    )


def test_flags_unqualified_peer_pessimistic_floor_current_claim(tmp_path: Path) -> None:
    """An unqualified `peer_pessimistic_floor` current-production claim fails."""
    repo = _setup_repo(tmp_path)
    _write(
        repo,
        "docs/guide.md",
        "The relay caches the floor in `UdpProtocol::peer_pessimistic_floor` today.\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "removed floor identifier" in combined
    assert "docs/guide.md" in combined
    assert "round_floor" in combined  # names the replacement


def test_flags_unqualified_input_pessimistic_floor_wire_field(tmp_path: Path) -> None:
    """An unqualified `Input::pessimistic_floor` wire-field claim fails."""
    repo = _setup_repo(tmp_path)
    _write(
        repo,
        "specs/tla/Model.tla",
        "\\* The floor rides on `Input::pessimistic_floor` per input packet.\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 1
    assert "Model.tla" in combined
    assert "FloorReply::floors" in combined  # names the replacement


def test_accepts_qualified_historical_mention(tmp_path: Path) -> None:
    """The same removed token is accepted when qualified historical on its line."""
    repo = _setup_repo(tmp_path)
    _write(
        repo,
        "specs/tla/Model.tla",
        "\\* The now-removed legacy cache (formerly `peer_pessimistic_floor`) is gone.\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 0
    assert "no removed floor identifiers" in combined


def test_a_bare_carriage_return_does_not_split_a_qualified_line(tmp_path: Path) -> None:
    """A bare CR stays inside its line, as bash `read` keeps it, so the qualifier still applies."""
    repo = _setup_repo(tmp_path)
    target = repo / "docs" / "guide.md"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(b"The cache `peer_pessimistic_floor`\rwas the legacy design.\n")

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 0, combined
    assert "no removed floor identifiers" in combined


def test_a_failed_rust_file_listing_fails_and_the_rest_still_run(tmp_path: Path) -> None:
    """A collector that raises (for example, no git) fails its scan; later checks still run."""
    repo = _setup_repo(tmp_path)
    _write_semantic_stub(
        repo,
        SEMANTIC_STUB.replace(
            "    return []\n",
            '    raise FileNotFoundError("git")\n',
        ),
    )

    result = _run(repo)

    assert result.returncode == 1, result.stdout
    assert "cannot list Rust files" in result.stdout
    assert "no removed floor identifiers" in result.stdout
    assert "FAILED: 1 misleading doc claim(s) detected." in result.stdout


def test_does_not_flag_current_pessimistic_floors_plural(tmp_path: Path) -> None:
    """The CURRENT `P2PSession::pessimistic_floors` plural is not a false hit."""
    repo = _setup_repo(tmp_path)
    _write(
        repo,
        "docs/guide.md",
        "The fold is defined on `P2PSession::pessimistic_floors` (plural, canonical).\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 0
    assert "no removed floor identifiers" in combined


def test_does_not_flag_current_helper_identifiers(tmp_path: Path) -> None:
    """Current helpers sharing the `pessimistic_floor` stem are not flagged."""
    repo = _setup_repo(tmp_path)
    _write(
        repo,
        "docs/guide.md",
        "The gate is `pessimistic_floor_relay_topology`; the reply is `round_floor`.\n",
    )

    result = _run(repo)

    combined = result.stdout + result.stderr
    assert result.returncode == 0
    assert "no removed floor identifiers" in combined


def test_a_checker_that_exits_at_import_fails_closed(tmp_path: Path) -> None:
    """In process, `sys.exit(0)` at import must not end the run as a success."""
    repo = _setup_repo(tmp_path)
    _write_semantic_stub(repo, "import sys\nsys.exit(0)\n")

    result = _run(repo)

    assert result.returncode == 1, result.stdout
    assert "cannot load" in result.stdout
    # The checks after the failed load still run, and the failure counts once.
    assert "no removed floor identifiers" in result.stdout
    assert "FAILED: 1 misleading doc claim(s) detected." in result.stdout
    assert result.stdout.count("cannot load") == 1


def test_a_checker_that_crashes_fails_its_check_and_the_rest_still_run(
    tmp_path: Path,
) -> None:
    """An exception inside a sibling's main fails that check, as a crashed subprocess did."""
    repo = _setup_repo(tmp_path)
    _write_semantic_stub(
        repo,
        SEMANTIC_STUB.replace('    print("stub ok")\n    return 0\n', '    raise RuntimeError("boom")\n'),
    )

    result = _run(repo)

    assert result.returncode == 1, result.stdout
    assert "crashed: RuntimeError('boom')" in result.stderr
    assert "no removed floor identifiers" in result.stdout
    assert "FAILED: 1 misleading doc claim(s) detected." in result.stdout


def test_a_checker_that_raises_systemexit_with_a_message_fails(tmp_path: Path) -> None:
    """A sibling `raise SystemExit("msg")` counts as a failure, as a subprocess did."""
    repo = _setup_repo(tmp_path)
    (repo / "src" / "lib.rs").write_text("// no version here\n", encoding="utf-8")

    result = _run(repo)

    assert result.returncode == 1, result.stdout
    assert "PROTOCOL_VERSION" in result.stderr
    assert "stub ok" in result.stdout
