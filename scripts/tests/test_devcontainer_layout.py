#!/usr/bin/env python3
"""Contract tests for the devcontainer's tool layout (issue #889).

A named volume mounted over all of ``/usr/local/cargo`` hid every tool the
image installs into ``cargo/bin``: Docker seeds a named volume from the image
only once, so tools added to the image later (sccache, the pinned Kani from
#769, the pinned cargo-shear from #792, ...) never reached the container.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import posixpath
import re
import shlex
import subprocess
from pathlib import Path, PurePosixPath

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
DEVCONTAINER_DIR = REPO_ROOT / ".devcontainer"
DEVCONTAINER_JSON = DEVCONTAINER_DIR / "devcontainer.json"
DOCKERFILE = DEVCONTAINER_DIR / "Dockerfile"
CHECK_IMAGE_INPUTS = DEVCONTAINER_DIR / "check-image-inputs.sh"
BOOTSTRAP = DEVCONTAINER_DIR / "devcontainer-bootstrap.sh"
QUALITY_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-quality.yml"
WASM_RUNTIME_WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci-wasm-runtime.yml"
CARGO_LOCK = REPO_ROOT / "Cargo.lock"

CARGO_HOME = PurePosixPath("/usr/local/cargo")
CARGO_BIN = CARGO_HOME / "bin"
MANIFEST = "/etc/fortress-devcontainer/build-inputs.sha256"

_spec = importlib.util.spec_from_file_location(
    "check_json", REPO_ROOT / "scripts" / "hooks" / "check-json.py"
)
assert _spec is not None and _spec.loader is not None
_check_json = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_check_json)


def _devcontainer() -> dict[str, object]:
    text = DEVCONTAINER_JSON.read_text(encoding="utf-8")
    loaded = json.loads(_check_json.strip_jsonc_comments(text))
    assert isinstance(loaded, dict)
    return loaded


def _parse_mount_option(spec: str) -> dict[str, str]:
    """Parse Docker's `type=volume,source=x,target=/y` mount syntax."""
    fields = dict(part.split("=", 1) for part in spec.split(",") if "=" in part)
    for alias in ("dst", "destination"):
        if alias in fields:
            fields.setdefault("target", fields[alias])
    for alias in ("src",):
        if alias in fields:
            fields.setdefault("source", fields[alias])
    return fields


def _mounts() -> list[dict[str, str]]:
    """Every mount: object and string `mounts` entries, and `runArgs` mounts."""
    config = _devcontainer()
    found: list[dict[str, str]] = []
    mounts = config.get("mounts", [])
    assert isinstance(mounts, list)
    for mount in mounts:
        if isinstance(mount, dict):
            found.append({key: str(value) for key, value in mount.items()})
        else:
            found.append(_parse_mount_option(str(mount)))
    raw_run_args = config.get("runArgs", [])
    assert isinstance(raw_run_args, list)
    run_args = [str(arg) for arg in raw_run_args]
    for flag, value in zip(run_args, [*run_args[1:], ""]):
        flag_name, _, inline = flag.partition("=")
        if flag_name in ("-v", "--volume"):
            parts = (inline or value).split(":")
            found.append(
                {"source": parts[0], "target": parts[1] if len(parts) > 1 else parts[0]}
            )
        elif flag_name == "--mount":
            found.append(_parse_mount_option(inline or value))
    for mount in found:
        assert "target" in mount, f"mount without a target: {mount}"
        mount["target"] = posixpath.normpath(mount["target"])
    return found


def _dockerfile() -> str:
    return DOCKERFILE.read_text(encoding="utf-8")


def _instructions(dockerfile: str) -> list[tuple[str, str]]:
    """Each instruction as (KEYWORD, arguments), continuation lines joined."""
    joined = re.sub(r"\\[ \t]*\n", " ", dockerfile)
    found = []
    for line in joined.splitlines():
        match = re.match(r"\s*([A-Za-z]+)\s+(.*)", line)
        if match and not line.lstrip().startswith("#"):
            found.append((match.group(1).upper(), match.group(2)))
    return found


def _run_steps(dockerfile: str) -> list[str]:
    return [args for keyword, args in _instructions(dockerfile) if keyword == "RUN"]


def _locked_version(package: str) -> str:
    match = re.search(
        rf'^name = "{re.escape(package)}"\nversion = "(?P<version>[^"]+)"',
        CARGO_LOCK.read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    assert match, f"{package} is not in Cargo.lock"
    return match.group("version")


def test_no_mount_hides_the_image_cargo_bin() -> None:
    for mount in _mounts():
        target = PurePosixPath(mount["target"])
        assert target != CARGO_BIN and target not in CARGO_BIN.parents, (
            f"{mount} hides image tools in {CARGO_BIN}"
        )


def test_cargo_download_caches_persist_in_fresh_volumes() -> None:
    by_target = {mount["target"]: mount for mount in _mounts()}
    for cache in ("registry", "git"):
        mount = by_target.get(str(CARGO_HOME / cache))
        assert mount is not None, f"cargo {cache}/ cache is not persisted"
        assert mount["type"] == "volume"
        # Reusing the old whole-CARGO_HOME volume would surface its bin/ and
        # registry/ trees inside the new mount point.
        assert not mount["source"].startswith("devcontainer-cargo-cache-"), mount


def test_dockerfile_creates_writable_cache_mount_points() -> None:
    dockerfile = _dockerfile()
    for cache in ("registry", "git"):
        path = f"/usr/local/cargo/{cache}"
        assert re.search(rf"mkdir -p [^\n]*{path}", dockerfile), path
        assert re.search(rf"chown vscode:rustlang [^\n]*{path}", dockerfile), path
        assert re.search(rf"chmod 2775 [^\n]*{path}", dockerfile), path


def test_devcontainer_cargo_shear_matches_the_ci_pin() -> None:
    """Issue #792: the asset reports `Version: dev`, so pin by digest."""
    workflow = QUALITY_WORKFLOW.read_text(encoding="utf-8")
    ci_version = re.search(r'cargo_shear_version="(?P<v>[^"]+)"', workflow)
    ci_digest = re.search(
        r'echo "(?P<d>[0-9a-f]{64})  \$cargo_shear_archive"', workflow
    )
    assert ci_version and ci_digest

    dockerfile = _dockerfile()
    assert f'CARGO_SHEAR_VERSION="{ci_version.group("v")}"' in dockerfile
    assert f'CARGO_SHEAR_SHA256="{ci_digest.group("d")}"' in dockerfile
    assert "sha256sum -c" in dockerfile
    _assert_no_unpinned_install(dockerfile, "cargo-shear")


def _assert_no_unpinned_install(dockerfile: str, crate: str) -> None:
    for step in _run_steps(dockerfile):
        if re.search(r"\bcargo (?:binstall|install)\b", step):
            assert not re.search(rf"\b{re.escape(crate)}\b", step), (
                f"an unpinned install of {crate} would drift from CI: {step}"
            )


def test_devcontainer_typos_matches_the_ci_pin() -> None:
    """The agent-typos hook skips without typos; CI blocks on it."""
    workflow = QUALITY_WORKFLOW.read_text(encoding="utf-8")
    ci_version = re.search(r"crate-ci/typos@[0-9a-f]{40} # v(?P<v>[\d.]+)", workflow)
    assert ci_version
    dockerfile = _dockerfile()
    assert f'TYPOS_VERSION="{ci_version.group("v")}"' in dockerfile
    assert re.search(r'TYPOS_SHA256="[0-9a-f]{64}"', dockerfile)
    _assert_no_unpinned_install(dockerfile, "typos-cli")


def test_devcontainer_wasm_bindgen_cli_matches_the_lock() -> None:
    version = _locked_version("wasm-bindgen")
    assert f"wasm-bindgen-cli@{version}" in _dockerfile()
    assert f"wasm-bindgen-cli@{version}" in WASM_RUNTIME_WORKFLOW.read_text(
        encoding="utf-8"
    )


# Tools the image build must prove present (issue #889): the ones a stale
# cargo volume hid, the Markdown tools pre-#888 images lack, and the tools
# this change adds. The pinned Kani is checked separately.
REQUIRED_IMAGE_TOOLS = (
    "rumdl",
    "lychee",
    "typos",
    "sccache",
    "sd",
    "hyperfine",
    "cargo-binstall",
    "cargo-shear",
    "cargo-kani",
    "cargo-semver-checks",
    "cross",
    "cargo-outdated",
    "wasm-bindgen-test-runner",
)


def test_image_build_fails_without_a_required_tool() -> None:
    smoke = re.search(
        r'RUN for tool in (?P<tools>[^;]+); do \\\n\s+command -v "\$tool"',
        _dockerfile(),
    )
    assert smoke, "the image must check its required tools at build time"
    listed = set(smoke.group("tools").replace("\\", " ").split())
    assert set(REQUIRED_IMAGE_TOOLS) <= listed, set(REQUIRED_IMAGE_TOOLS) - listed
    tail = _dockerfile()[smoke.end() :]
    assert "cargo kani --version 2>&1" in tail


def _kani_pin_check() -> str:
    """The image build's Kani pin check, from ``KANI_VERSION=`` to its exit."""
    for step in _run_steps(_dockerfile()):
        start = step.find('KANI_VERSION="$(tr')
        if start != -1 and "cargo kani --version" in step[start:]:
            return step[start:]
    pytest.fail("the image must check Kani against the .kani-version pin")


# Kani 0.67 prints "cargo-kani X" on stdout; later releases print
# "Kani Rust Verifier X (cargo plugin)" on stderr (#891 CI rounds 1 and 2).
_KANI_BANNERS = {
    "0.67-stdout": ("cargo-kani {version}", ""),
    "0.68-stderr": ("", "Kani Rust Verifier {version} (cargo plugin)\nCBMC 6.11.0"),
}


@pytest.mark.parametrize("banner", sorted(_KANI_BANNERS))
@pytest.mark.parametrize(
    ("installed", "expected_rc"),
    [("0.67.0", 0), ("0.68.0", 1), ("0.67.01", 1), ("10.67.0", 1)],
)
def test_image_kani_pin_check_accepts_only_the_pinned_banner(
    tmp_path: Path, banner: str, installed: str, expected_rc: int
) -> None:
    stdout_line, stderr_line = (
        line.format(version=installed) for line in _KANI_BANNERS[banner]
    )
    stub_bin = tmp_path / "bin"
    stub_bin.mkdir()
    cargo = stub_bin / "cargo"
    cargo.write_text(
        "#!/bin/sh\n"
        f"printf '%s' {shlex.quote(stdout_line + chr(10) if stdout_line else '')}\n"
        f"printf '%s' {shlex.quote(stderr_line + chr(10) if stderr_line else '')} >&2\n",
        encoding="utf-8",
    )
    cargo.chmod(0o755)
    pin = tmp_path / "kani-version"
    pin.write_text("0.67.0\n", encoding="utf-8")
    check = _kani_pin_check()
    image_pin = re.search(r"< (?P<path>/\S+kani-version)\)", check)
    assert image_pin, check
    script = check.replace(image_pin.group("path"), str(pin))
    result = subprocess.run(
        ["bash", "-c", script],
        capture_output=True,
        text=True,
        env={"PATH": f"{stub_bin}:/usr/bin:/bin"},
        check=False,
    )
    assert result.returncode == expected_rc, (banner, installed, result.stderr)
    if expected_rc:
        assert "Kani does not match the 0.67.0 pin" in result.stderr


def _copy_sources(dockerfile: str) -> set[str]:
    """Build-context paths that COPY and ADD read (not other stages')."""
    sources: set[str] = set()
    for keyword, args in _instructions(dockerfile):
        if keyword not in ("COPY", "ADD"):
            continue
        try:
            words = json.loads(args) if args.startswith("[") else shlex.split(args)
        except (ValueError, json.JSONDecodeError) as error:
            pytest.fail(f"cannot parse {keyword} {args!r}: {error}")
        if any(word.startswith("--from") for word in words):
            continue
        paths = [word for word in words if not word.startswith("--")]
        sources.update(posixpath.normpath(path) for path in paths[:-1])
    return sources


def test_build_input_manifest_covers_every_copied_input() -> None:
    dockerfile = _dockerfile()
    manifest_step = re.search(
        r"RUN cd /etc/fortress-devcontainer/inputs && \\\n(?P<body>(?:.*\\\n)*.*)",
        dockerfile,
    )
    assert manifest_step, "the image must record its build-input manifest"
    body = manifest_step.group("body")
    assert MANIFEST in body
    hashed = set(re.findall(r"(?<!\S)(\.[\w.-]+(?:/[\w.-]+)*)(?!\S)", body))
    hashed.discard("/etc/fortress-devcontainer/inputs")
    assert _copy_sources(dockerfile) <= hashed, (
        f"inputs missing from the manifest: {_copy_sources(dockerfile) - hashed}"
    )


def _write_manifest(workspace: Path, manifest: Path, files: dict[str, str]) -> None:
    lines = []
    for relative, content in files.items():
        path = workspace / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        digest = hashlib.sha256(content.encode("utf-8")).hexdigest()
        lines.append(f"{digest}  {relative}\n")
    manifest.write_text("".join(lines), encoding="utf-8")


def _check(workspace: Path, manifest: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", str(CHECK_IMAGE_INPUTS), str(workspace)],
        capture_output=True,
        text=True,
        check=False,
        env={"PATH": "/usr/bin:/bin", "FORTRESS_IMAGE_INPUTS_MANIFEST": str(manifest)},
        timeout=30,
    )


@pytest.fixture
def built_workspace(tmp_path: Path) -> tuple[Path, Path]:
    workspace = tmp_path / "workspace"
    manifest = tmp_path / "build-inputs.sha256"
    _write_manifest(
        workspace,
        manifest,
        {".devcontainer/Dockerfile": "FROM scratch\n", ".kani-version": "0.67.0\n"},
    )
    return workspace, manifest


def test_image_input_check_is_quiet_when_current(
    built_workspace: tuple[Path, Path],
) -> None:
    result = _check(*built_workspace)
    assert result.returncode == 0
    assert result.stderr == ""


def test_image_input_check_names_each_stale_input(
    built_workspace: tuple[Path, Path],
) -> None:
    workspace, manifest = built_workspace
    (workspace / ".kani-version").write_text("0.68.0\n", encoding="utf-8")

    result = _check(workspace, manifest)

    assert result.returncode == 0, "a stale image must never block the container"
    assert "image is stale" in result.stderr
    assert ".kani-version" in result.stderr
    assert ".devcontainer/Dockerfile" not in result.stderr
    assert "Rebuild Container" in result.stderr


def test_image_input_check_flags_an_image_without_a_manifest(tmp_path: Path) -> None:
    result = _check(tmp_path, tmp_path / "absent.sha256")
    assert result.returncode == 0
    assert "predates the current Dockerfile" in result.stderr


def test_image_input_check_tolerates_a_missing_workspace(
    built_workspace: tuple[Path, Path],
) -> None:
    _, manifest = built_workspace
    result = _check(manifest.parent / "absent", manifest)
    assert result.returncode == 0
    assert "Cannot read the workspace" in result.stderr
    assert "image is stale" not in result.stderr


def test_only_post_start_runs_the_image_input_check() -> None:
    """post-start also runs on the first start, so post-create would repeat it."""
    bootstrap = BOOTSTRAP.read_text(encoding="utf-8")
    assert (
        'if [ "${HOOK_PHASE}" = "post-start" ] && [ -f .devcontainer/check-image-inputs.sh ]; then\n'
        '    bash .devcontainer/check-image-inputs.sh "${WORKSPACE_DIR}" || true\n'
    ) in bootstrap
    assert bootstrap.count("check-image-inputs.sh") == 2
