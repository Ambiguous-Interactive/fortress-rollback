"""Regression tests for the digest-pinned TLA+ tools fetch path."""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import zipfile
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
FETCH = ROOT / "scripts" / "verification" / "fetch-tla-tools.sh"
VERIFY_TLA = ROOT / "scripts" / "verification" / "verify-tla.sh"
TLA_DIR = ROOT / "specs" / "tla"


def _write_fixture_jar(path: Path) -> None:
    """Write a minimal TLA-tools-shaped archive used as the download fixture."""
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(
            "META-INF/MANIFEST.MF",
            "Manifest-Version: 1.0\nMain-Class: tlc2.TLC\n",
        )
        archive.writestr("tlc2/TLC.class", b"\xca\xfe\xba\xbe")


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _write_executable(path: Path, source: str) -> None:
    path.write_text(source, encoding="utf-8")
    path.chmod(0o755)


def _fetch_env(tmp_path: Path, fixture: Path) -> dict[str, str]:
    """Build a PATH whose fake curl copies the upstream fixture into place."""
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    calls = tmp_path / "curl-calls.txt"
    _write_executable(
        bin_dir / "curl",
        "#!/bin/bash\n"
        "out=''\n"
        'while [ "$#" -gt 0 ]; do\n'
        '  case "$1" in\n'
        '    -o) out="$2"; shift 2 ;;\n'
        '    *) shift ;;\n'
        '  esac\n'
        "done\n"
        'cp "$FETCH_FIXTURE" "$out"\n'
        'printf "%s\\n" "$out" >> "$FETCH_CALLS"\n',
    )
    env = os.environ.copy()
    env["PATH"] = f"{bin_dir}{os.pathsep}{env['PATH']}"
    env["FETCH_FIXTURE"] = str(fixture)
    env["FETCH_CALLS"] = str(calls)
    return env


def _run_fetch(
    tools_dir: Path,
    version_file: Path,
    digest_file: Path,
    env: dict[str, str],
    *extra: str,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            "bash",
            str(FETCH),
            "--jar",
            str(tools_dir / "tla2tools.jar"),
            "--tools-dir",
            str(tools_dir),
            "--version-file",
            str(version_file),
            "--digest-file",
            str(digest_file),
            *extra,
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def _fetch_workspace(
    tmp_path: Path,
) -> tuple[Path, Path, Path, Path, str, dict[str, str]]:
    tools_dir = tmp_path / "tools"
    fixture = tmp_path / "upstream.jar"
    _write_fixture_jar(fixture)
    digest = _sha256(fixture)
    version_file = tmp_path / ".tla-tools-version"
    version_file.write_text("9.9.9\n", encoding="utf-8")
    digest_file = tmp_path / ".tla-tools-digest"
    digest_file.write_text(digest + "\n", encoding="utf-8")
    return tools_dir, fixture, version_file, digest_file, digest, _fetch_env(
        tmp_path, fixture
    )


def test_matching_digest_downloads_once_and_writes_the_sentinel(
    tmp_path: Path,
) -> None:
    tools_dir, fixture, version_file, digest_file, digest, env = _fetch_workspace(
        tmp_path
    )

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 0, result.stdout + result.stderr
    assert (tools_dir / "tla2tools.jar").read_bytes() == fixture.read_bytes()
    assert (tools_dir / ".version").read_text(encoding="utf-8").split() == [
        "9.9.9",
        digest,
    ]
    assert Path(env["FETCH_CALLS"]).read_text(encoding="utf-8").splitlines() == [
        str(tools_dir / "tla2tools.jar")
    ]


def test_wrong_digest_fails_closed_and_removes_the_jar(tmp_path: Path) -> None:
    tools_dir, _, version_file, digest_file, digest, env = _fetch_workspace(tmp_path)
    expected = "0" * 64
    digest_file.write_text(expected + "\n", encoding="utf-8")

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 1
    lines = result.stderr.splitlines()
    assert len(lines) == 1, result.stderr
    assert lines[0].startswith("error: ")
    assert str(tools_dir / "tla2tools.jar") in lines[0]
    assert expected in lines[0]
    assert digest in lines[0]
    assert not (tools_dir / "tla2tools.jar").exists()
    assert not (tools_dir / ".version").exists()


def test_tampered_managed_cache_fails_closed_without_redownloading(
    tmp_path: Path,
) -> None:
    tools_dir, fixture, version_file, digest_file, digest, env = _fetch_workspace(
        tmp_path
    )
    tools_dir.mkdir()
    jar = tools_dir / "tla2tools.jar"
    jar.write_bytes(b"tampered")
    (tools_dir / ".version").write_text(f"9.9.9 {digest}\n", encoding="utf-8")

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 1
    lines = result.stderr.splitlines()
    assert len(lines) == 1, result.stderr
    assert str(jar) in lines[0]
    assert _sha256(fixture) in lines[0]
    assert not jar.exists()
    assert not Path(env["FETCH_CALLS"]).exists()


def test_matching_managed_cache_is_reused_without_a_download(tmp_path: Path) -> None:
    tools_dir, fixture, version_file, digest_file, digest, env = _fetch_workspace(
        tmp_path
    )
    tools_dir.mkdir()
    jar = tools_dir / "tla2tools.jar"
    jar.write_bytes(fixture.read_bytes())
    (tools_dir / ".version").write_text(f"9.9.9 {digest}\n", encoding="utf-8")

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 0, result.stdout + result.stderr
    assert not Path(env["FETCH_CALLS"]).exists()


def test_missing_digest_file_fails_closed_before_downloading(tmp_path: Path) -> None:
    tools_dir, _, version_file, digest_file, _, env = _fetch_workspace(tmp_path)
    digest_file.unlink()

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 1
    lines = result.stderr.splitlines()
    assert len(lines) == 1, result.stderr
    assert "digest" in lines[0]
    assert not Path(env["FETCH_CALLS"]).exists()


def test_malformed_digest_fails_closed_before_downloading(tmp_path: Path) -> None:
    tools_dir, _, version_file, digest_file, _, env = _fetch_workspace(tmp_path)
    digest_file.write_text("not-a-sha256\n", encoding="utf-8")

    result = _run_fetch(tools_dir, version_file, digest_file, env)

    assert result.returncode == 1
    lines = result.stderr.splitlines()
    assert len(lines) == 1, result.stderr
    assert "not-a-sha256" in lines[0]
    assert not Path(env["FETCH_CALLS"]).exists()


def test_skip_digest_uses_an_existing_custom_jar_without_touching_it(
    tmp_path: Path,
) -> None:
    tools_dir, fixture, version_file, digest_file, _, env = _fetch_workspace(tmp_path)
    digest_file.unlink()
    custom = tmp_path / "custom.jar"
    custom.write_bytes(fixture.read_bytes())

    result = subprocess.run(
        [
            "bash",
            str(FETCH),
            "--jar",
            str(custom),
            "--tools-dir",
            str(tools_dir),
            "--version-file",
            str(version_file),
            "--digest-file",
            str(digest_file),
            "--skip-digest",
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert custom.read_bytes() == fixture.read_bytes()
    assert not Path(env["FETCH_CALLS"]).exists()


def test_a_jar_outside_the_managed_cache_is_caller_managed(tmp_path: Path) -> None:
    """A different --jar path bypasses the managed digest without a flag."""
    tools_dir, fixture, version_file, digest_file, _, env = _fetch_workspace(tmp_path)
    digest_file.write_text("0" * 64 + "\n", encoding="utf-8")
    custom = tmp_path / "custom.jar"
    custom.write_bytes(fixture.read_bytes())

    result = subprocess.run(
        [
            "bash",
            str(FETCH),
            "--jar",
            str(custom),
            "--tools-dir",
            str(tools_dir),
            "--version-file",
            str(version_file),
            "--digest-file",
            str(digest_file),
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert custom.read_bytes() == fixture.read_bytes()
    assert not Path(env["FETCH_CALLS"]).exists()


def _verify_tla_workspace(
    tmp_path: Path,
) -> tuple[Path, Path, Path, dict[str, str]]:
    """Copy verify-tla.sh and one spec into an isolated project root."""
    script = tmp_path / "scripts" / "verification" / "verify-tla.sh"
    script.parent.mkdir(parents=True)
    shutil.copy2(VERIFY_TLA, script)
    shutil.copy2(FETCH, script.parent / "fetch-tla-tools.sh")
    spec_dir = tmp_path / "specs" / "tla"
    spec_dir.mkdir(parents=True)
    for name in ("InputQueue.tla", "InputQueue.cfg"):
        shutil.copyfile(TLA_DIR / name, spec_dir / name)

    fixture = tmp_path / "upstream.jar"
    _write_fixture_jar(fixture)
    digest = _sha256(fixture)
    (tmp_path / ".tla-tools-version").write_text("9.9.9\n", encoding="utf-8")
    (tmp_path / ".tla-tools-digest").write_text(digest + "\n", encoding="utf-8")

    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    java_calls = tmp_path / "java-calls.txt"
    _write_executable(
        bin_dir / "java",
        "#!/bin/bash\n"
        'if [ "${1:-}" = "-version" ]; then\n'
        '  echo \'openjdk version "17.0.9" 2023-10-17\' >&2\n'
        "  exit 0\n"
        "fi\n"
        'printf "%s\\n" "$*" >> "$JAVA_CALLS"\n'
        'echo "Model checking completed. No error has been found."\n'
        'echo "0 states generated, 0 distinct states found, 0 states left on queue."\n'
        "exit 0\n",
    )
    _write_executable(
        bin_dir / "curl",
        "#!/bin/bash\n"
        "out=''\n"
        'while [ "$#" -gt 0 ]; do\n'
        '  case "$1" in\n'
        '    -o) out="$2"; shift 2 ;;\n'
        '    *) shift ;;\n'
        '  esac\n'
        "done\n"
        'cp "$FETCH_FIXTURE" "$out"\n',
    )
    env = os.environ.copy()
    env["PATH"] = f"{bin_dir}{os.pathsep}{env['PATH']}"
    env["FETCH_FIXTURE"] = str(fixture)
    env["JAVA_CALLS"] = str(java_calls)
    env.pop("TLA_TOOLS_JAR", None)
    env.pop("TLA_TOOLS_VERSION", None)
    return script, fixture, java_calls, env


def test_verify_tla_uses_the_digest_pinned_download(tmp_path: Path) -> None:
    script, _, java_calls, env = _verify_tla_workspace(tmp_path)

    result = subprocess.run(
        ["bash", str(script), "--quick", "InputQueue"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert "InputQueue" in result.stdout
    assert "Passed: 1" in result.stdout
    assert java_calls.exists()


def test_verify_tla_fails_before_java_on_a_digest_mismatch(tmp_path: Path) -> None:
    script, _, java_calls, env = _verify_tla_workspace(tmp_path)
    (tmp_path / ".tla-tools-digest").write_text("0" * 64 + "\n", encoding="utf-8")

    result = subprocess.run(
        ["bash", str(script), "--quick", "InputQueue"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 1
    assert "digest mismatch" in result.stderr
    assert not java_calls.exists()
    assert not (tmp_path / ".tla-tools" / "tla2tools.jar").exists()


def test_naming_the_managed_jar_explicitly_still_verifies_the_digest(
    tmp_path: Path,
) -> None:
    """The devcontainer exports the managed path; that must not bypass the pin."""
    script, _, java_calls, env = _verify_tla_workspace(tmp_path)
    (tmp_path / ".tla-tools-digest").write_text("0" * 64 + "\n", encoding="utf-8")
    env["TLA_TOOLS_JAR"] = str(tmp_path / ".tla-tools" / "tla2tools.jar")

    result = subprocess.run(
        ["bash", str(script), "--quick", "InputQueue"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 1
    assert "digest mismatch" in result.stderr
    assert not java_calls.exists()


def test_relative_managed_jar_path_still_verifies_the_digest(
    tmp_path: Path,
) -> None:
    """A relative spelling of the managed path is not a custom override."""
    script, _, java_calls, env = _verify_tla_workspace(tmp_path)
    (tmp_path / ".tla-tools-digest").write_text("0" * 64 + "\n", encoding="utf-8")
    env["TLA_TOOLS_JAR"] = ".tla-tools/tla2tools.jar"

    result = subprocess.run(
        ["bash", str(script), "--quick", "InputQueue"],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 1
    assert "digest mismatch" in result.stderr
    assert not java_calls.exists()


def test_dotted_relative_managed_path_still_verifies_the_digest(
    tmp_path: Path,
) -> None:
    """Dot segments may not launder a managed path into a custom override."""
    script, _, java_calls, env = _verify_tla_workspace(tmp_path)
    (tmp_path / ".tla-tools-digest").write_text("0" * 64 + "\n", encoding="utf-8")
    env["TLA_TOOLS_JAR"] = "nested/../.tla-tools/tla2tools.jar"

    result = subprocess.run(
        ["bash", str(script), "--quick", "InputQueue"],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 1
    assert "digest mismatch" in result.stderr
    assert not java_calls.exists()


TEMPORAL = (
    "Error: Temporal property TheJoinerGetsIn was violated.\n"
    "Error: The following behavior constitutes a counter-example:\n"
    "9 states generated, 5 distinct states found, 0 states left on queue.\n"
)
INVARIANT = (
    "Error: Invariant NothingIsMissing is violated.\n"
    "Error: The behavior up to this point is:\n"
    "9 states generated, 5 distinct states found, 3 states left on queue.\n"
)


@pytest.mark.parametrize(
    ("config", "output", "code", "accepted"),
    [
        ("EarlyServe", TEMPORAL, 13, True),
        ("EarlyServe", TEMPORAL.replace("TheJoinerGetsIn", "Other"), 13, False),
        ("EarlyServe", TEMPORAL.replace(" 0 states left", " 4 states left"), 13, False),
        ("EarlyServe", TEMPORAL, 12, False),
        ("EarlyServe", TEMPORAL, 0, False),
        ("Forget", INVARIANT, 12, True),
        ("Forget", INVARIANT.replace("NothingIsMissing", "TypeOK"), 12, False),
        ("Forget", INVARIANT, 13, False),
        ("Forget", TEMPORAL, 13, False),
    ],
)
def test_an_expected_failure_must_break_the_named_property(
    tmp_path: Path, config: str, output: str, code: int, accepted: bool
) -> None:
    """TLC reports invariants and temporal properties in different words and exit codes."""
    script, _, _, env = _verify_tla_workspace(tmp_path)
    for source in TLA_DIR.glob("ReopenHistory*.*"):
        if source.suffix in {".tla", ".cfg"}:
            shutil.copyfile(source, tmp_path / "specs" / "tla" / source.name)
    canned = tmp_path / "canned.txt"
    canned.write_text(output, encoding="utf-8")
    java = tmp_path / "bin" / "java"
    source = java.read_text(encoding="utf-8")
    marker = 'printf "%s\\n" "$*" >> "$JAVA_CALLS"\n'
    assert marker in source
    _write_executable(
        java,
        source.replace(
            marker,
            marker
            + f'if [[ "$*" == *"/ReopenHistory_{config}.cfg "* ]]; then\n'
            + f'  cat "{canned}"; exit {code}\n'
            + "fi\n",
        ),
    )

    result = subprocess.run(
        ["bash", str(script), "ReopenHistory"],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    passed = f"ReopenHistory{config} produced the expected" in result.stdout
    assert passed is accepted, result.stdout + result.stderr
