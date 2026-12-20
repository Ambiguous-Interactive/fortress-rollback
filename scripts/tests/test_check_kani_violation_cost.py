"""Tests for scripts/verification/check-kani-violation-cost.sh (#593)."""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "verification" / "check-kani-violation-cost.sh"

EXPENSIVE_SITE = """\
fn checked(frame: i32, limit: i32) {
    report_violation!(
        ViolationSeverity::Error,
        ViolationKind::FrameSync,
        "frame {} exceeds {}",
        frame,
        limit
    );
}
"""
PROOF = "#[kani::proof]\nfn proof_checked() {}\n"

pytestmark = pytest.mark.skipif(
    shutil.which("rg") is None or shutil.which("bash") is None,
    reason="the advisory scan needs bash and ripgrep",
)


def _run(tmp_path: Path, files: dict[str, str]) -> str:
    script = tmp_path / "scripts" / "verification" / SCRIPT.name
    script.parent.mkdir(parents=True)
    shutil.copy2(SCRIPT, script)
    for relative, body in files.items():
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")
    result = subprocess.run(
        ["bash", str(script)], capture_output=True, text=True, check=False
    )
    assert result.returncode == 0, result.stderr
    return result.stdout


@pytest.mark.parametrize(
    ("parent", "proof_file"),
    [
        ("src/rle.rs", "src/rle/kani_proofs.rs"),
        ("src/protocol/mod.rs", "src/protocol/kani_proofs.rs"),
        ("src/lib.rs", "src/kani_proofs.rs"),
        ("src/input_queue/mod.rs", "src/input_queue/kani_input_queue_proofs.rs"),
    ],
)
def test_production_parent_of_a_proof_module_is_scanned(
    tmp_path: Path, parent: str, proof_file: str
) -> None:
    output = _run(
        tmp_path,
        {parent: EXPENSIVE_SITE + "#[cfg(kani)]\nmod proofs;\n", proof_file: PROOF},
    )
    assert f"{parent}:2: report_violation! has 2 format arg(s)" in output


def test_inline_proof_file_is_scanned(tmp_path: Path) -> None:
    output = _run(tmp_path, {"src/rle.rs": EXPENSIVE_SITE + PROOF})
    assert "src/rle.rs:2: report_violation! has 2 format arg(s)" in output


def test_file_without_reachable_proofs_is_not_scanned(tmp_path: Path) -> None:
    output = _run(
        tmp_path,
        {
            "src/rle.rs": EXPENSIVE_SITE,
            "src/other/kani_proofs.rs": PROOF,
            "src/tests_only/helpers.rs": PROOF,
        },
    )
    assert "src/rle.rs" not in output
    assert "[kani-violation-cost] no findings." in output
