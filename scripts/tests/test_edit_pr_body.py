#!/usr/bin/env python3
"""Regression tests for the REST pull-request body helper (issue #653)."""

from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
from pathlib import Path

SCRIPT_PATH = Path(__file__).resolve().parent.parent / "ci" / "edit-pr-body.py"
REPO = "example/fortress-rollback"
PR_NUMBER = "653"

STUB_GH = """#!/usr/bin/env python3
import json
import os
import sys
from pathlib import Path

args = sys.argv[1:]
patch = "--method" in args and args[args.index("--method") + 1] == "PATCH"
stdin = sys.stdin.read() if patch else ""

log_path = Path(os.environ["EDIT_PR_GH_LOG"])
with log_path.open("a", encoding="utf-8") as log:
    log.write(json.dumps({"args": args, "stdin": stdin}) + "\\n")

scenario = json.loads(Path(os.environ["EDIT_PR_GH_SCENARIO"]).read_text())
state_path = Path(os.environ["EDIT_PR_GH_STATE"])

if scenario.get("non_utf8_output"):
    sys.stdout.buffer.write(b"\\xff\\xfe")
    sys.exit(0)

if args[:2] == ["repo", "view"]:
    if scenario.get("repo_view_error"):
        print(scenario["repo_view_error"], file=sys.stderr)
        sys.exit(1)
    print(json.dumps({"nameWithOwner": scenario["repo"], "url": scenario["url"]}))
    sys.exit(0)

if args and args[0] == "api":
    if "graphql" in args or "pr" in args:
        print(f"unexpected non-REST invocation: {args!r}", file=sys.stderr)
        sys.exit(2)
    expected = f"repos/{scenario['repo']}/pulls/{scenario['number']}"
    if expected not in args:
        print(f"unexpected REST path (expected {expected}): {args!r}", file=sys.stderr)
        sys.exit(9)
    if patch:
        if scenario.get("patch_error"):
            print(scenario["patch_error"], file=sys.stderr)
            sys.exit(1)
        payload = json.loads(stdin)
        with state_path.open("w", encoding="utf-8", newline="") as handle:
            handle.write(payload["body"])
        print(json.dumps({"number": scenario["number"], "body": payload["body"]}))
        sys.exit(0)
    if scenario.get("get_raw") is not None:
        sys.stdout.write(scenario["get_raw"])
        sys.exit(0)
    if scenario.get("get_body_null"):
        print(json.dumps({"number": scenario["number"], "body": None}))
        sys.exit(0)
    if scenario.get("get_error"):
        print(scenario["get_error"], file=sys.stderr)
        sys.exit(1)
    body = scenario.get("get_body")
    if body is None:
        body = ""
        if state_path.exists():
            with state_path.open("r", encoding="utf-8", newline="") as handle:
                body = handle.read()
    print(json.dumps({"number": scenario.get("get_number", scenario["number"]), "body": body}))
    sys.exit(0)

print(f"unexpected gh invocation: {args!r}", file=sys.stderr)
sys.exit(2)
"""


def _run(
    tmp_path: Path,
    *,
    body: str | None = "## Goal\n\nShip the helper.\n",
    body_path: Path | None = None,
    cli: tuple[str, ...] = (),
    scenario: dict[str, object] | None = None,
    create_gh: bool = True,
    executable: bool = True,
) -> tuple[subprocess.CompletedProcess[str], list[dict[str, object]]]:
    if create_gh:
        gh_stub = tmp_path / "gh"
        gh_stub.write_text(STUB_GH, encoding="utf-8")
        if executable:
            gh_stub.chmod(gh_stub.stat().st_mode | stat.S_IEXEC)
        else:
            gh_stub.chmod(0o644)

    scenario_path = tmp_path / "scenario.json"
    scenario_data: dict[str, object] = {
        "repo": REPO,
        "number": int(PR_NUMBER),
        "url": f"https://github.com/{REPO}",
    }
    scenario_data.update(scenario or {})
    scenario_path.write_text(json.dumps(scenario_data), encoding="utf-8")

    log_path = tmp_path / "gh.log"
    state_path = tmp_path / "stored-body.md"
    if body_path is None:
        body_path = tmp_path / "pr-body.md"
        if body is not None:
            body_path.write_text(body, encoding="utf-8")

    env = os.environ.copy()
    env.update(
        {
            "PATH": (
                f"{tmp_path}:{env['PATH']}"
                if create_gh and executable
                else str(tmp_path)
            ),
            "EDIT_PR_GH_LOG": str(log_path),
            "EDIT_PR_GH_SCENARIO": str(scenario_path),
            "EDIT_PR_GH_STATE": str(state_path),
            "GH_TOKEN": "fake-token",
        }
    )
    command = [
        sys.executable,
        str(SCRIPT_PATH),
        PR_NUMBER,
        "--body-file",
        str(body_path),
        *cli,
    ]
    result = subprocess.run(
        command,
        check=False,
        capture_output=True,
        text=True,
        env=env,
    )
    calls = (
        [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines()]
        if log_path.exists()
        else []
    )
    return result, calls


def _patch_calls(calls: list[dict[str, object]]) -> list[dict[str, object]]:
    return [
        call
        for call in calls
        if call["args"][:1] == ["api"]  # type: ignore[index]
        and "--method" in call["args"]  # type: ignore[operator]
        and call["args"][call["args"].index("--method") + 1] == "PATCH"  # type: ignore[union-attr]
    ]


def _read_calls(calls: list[dict[str, object]]) -> list[dict[str, object]]:
    return [
        call
        for call in calls
        if call["args"][:1] == ["api"] and "--method" not in call["args"]  # type: ignore[index]
    ]


def _assert_rest_only(calls: list[dict[str, object]]) -> None:
    for call in calls:
        args = call["args"]
        assert isinstance(args, list)
        assert args[:1] != ["pr"], f"unsafe gh pr edit invocation: {args!r}"
        assert "graphql" not in args, f"GraphQL invocation: {args!r}"
        if args[:2] == ["repo", "view"]:
            continue
        assert args[:1] == ["api"], f"unexpected invocation: {args!r}"
        assert "--hostname" in args, f"API call without a host: {args!r}"


def test_patches_then_verifies_the_stored_body(tmp_path: Path) -> None:
    body = "## Goal\n\nUse **REST** — not `gh pr edit`.\n\n- evidence: ünïcode\n"
    result, calls = _run(tmp_path, body=body)

    assert result.returncode == 0, result.stderr
    assert "body updated and verified" in result.stdout
    _assert_rest_only(calls)
    patches = _patch_calls(calls)
    reads = _read_calls(calls)
    assert len(patches) == 1
    assert len(reads) == 1
    assert patches[0]["args"] == [
        "api",
        "--hostname",
        "github.com",
        "--method",
        "PATCH",
        f"repos/{REPO}/pulls/{PR_NUMBER}",
        "--input",
        "-",
    ]
    assert json.loads(patches[0]["stdin"]) == {"body": body}  # type: ignore[arg-type]
    assert reads[0]["args"] == [
        "api",
        "--hostname",
        "github.com",
        f"repos/{REPO}/pulls/{PR_NUMBER}",
    ]
    assert calls[1] is patches[0], "the PATCH must precede the read-back"


def test_explicit_repo_keeps_the_checkout_hostname(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        scenario={"repo": "other/repo"},
        cli=("--repo", "other/repo"),
    )

    assert result.returncode == 0, result.stderr
    _assert_rest_only(calls)
    assert len(_patch_calls(calls)) == 1
    assert _patches_are_targeted(calls, "repos/other/repo/pulls/653")
    assert _read_calls(calls)[0]["args"] == [  # type: ignore[index]
        "api",
        "--hostname",
        "github.com",
        "repos/other/repo/pulls/653",
    ]
    assert any(call["args"][:2] == ["repo", "view"] for call in calls)  # type: ignore[index]


def test_explicit_repo_outside_a_checkout_requires_hostname(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        scenario={"repo_view_error": "not a git repository"},
        cli=("--repo", "other/repo"),
    )

    assert result.returncode == 1
    assert "pass --hostname with --repo" in result.stderr
    assert _patch_calls(calls) == []


def _patches_are_targeted(calls: list[dict[str, object]], path: str) -> bool:
    """Return whether every PATCH targets the expected REST path."""
    patches = _patch_calls(calls)
    return bool(patches) and all(path in patch["args"] for patch in patches)  # type: ignore[operator]


def _api_hosts(calls: list[dict[str, object]]) -> list[str]:
    """Return the --hostname argument of every REST call, in order."""
    hosts = []
    for call in calls:
        args = call["args"]
        assert isinstance(args, list)
        if args[:1] == ["api"]:
            assert "--hostname" in args
            hosts.append(args[args.index("--hostname") + 1])
    return hosts


def test_enterprise_host_from_the_checkout_is_used_for_both_calls(
    tmp_path: Path,
) -> None:
    result, calls = _run(
        tmp_path,
        scenario={"url": "https://github.example.com/example/fortress-rollback"},
    )

    assert result.returncode == 0, result.stderr
    assert _api_hosts(calls) == ["github.example.com", "github.example.com"]
    assert _read_calls(calls)[0]["args"] == [  # type: ignore[index]
        "api",
        "--hostname",
        "github.example.com",
        f"repos/{REPO}/pulls/{PR_NUMBER}",
    ]


def test_explicit_hostname_overrides_the_resolved_host(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path,
        scenario={"url": "https://github.example.com/example/fortress-rollback"},
        cli=("--hostname", "github.com"),
    )

    assert result.returncode == 0, result.stderr
    assert _api_hosts(calls) == ["github.com", "github.com"]
    assert _patches_are_targeted(calls, "repos/example/fortress-rollback/pulls/653")
    assert _read_calls(calls)[0]["args"] == [  # type: ignore[index]
        "api",
        "--hostname",
        "github.com",
        "repos/example/fortress-rollback/pulls/653",
    ]


def test_explicit_repo_and_hostname_are_used_without_resolution(
    tmp_path: Path,
) -> None:
    result, calls = _run(
        tmp_path,
        scenario={"repo": "other/repo"},
        cli=("--repo", "other/repo", "--hostname", "ghe.example.com"),
    )

    assert result.returncode == 0, result.stderr
    assert _api_hosts(calls) == ["ghe.example.com", "ghe.example.com"]
    assert not any(call["args"][:2] == ["repo", "view"] for call in calls)  # type: ignore[index]
    assert _read_calls(calls)[0]["args"] == [  # type: ignore[index]
        "api",
        "--hostname",
        "ghe.example.com",
        "repos/other/repo/pulls/653",
    ]


def test_invalid_hostname_override_is_a_usage_error(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, cli=("--hostname", "bad/host"))

    assert result.returncode == 2
    assert "expected a hostname" in result.stderr
    assert calls == []


def test_unparsable_repository_url_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, scenario={"url": "not-a-url"})

    assert result.returncode == 1
    assert "cannot resolve the repository host" in result.stderr
    assert _patch_calls(calls) == []


def test_malformed_ipv6_repository_url_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, scenario={"url": "http://[::1"})

    assert result.returncode == 1
    assert "cannot parse the repository URL" in result.stderr
    assert "Traceback" not in result.stderr
    assert _patch_calls(calls) == []


def test_repo_with_a_dot_segment_is_a_usage_error(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, cli=("--repo", "owner/.."))

    assert result.returncode == 2
    assert "expected OWNER/REPO" in result.stderr
    assert calls == []


def test_hostname_with_an_empty_label_is_a_usage_error(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, cli=("--hostname", "github..com"))

    assert result.returncode == 2
    assert "expected a hostname" in result.stderr
    assert calls == []


def test_body_at_the_github_limit_is_accepted(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, body="x" * 65_536)

    assert result.returncode == 0, result.stderr
    assert len(_patch_calls(calls)) == 1


def test_preserves_crlf_from_the_body_file(tmp_path: Path) -> None:
    body_path = tmp_path / "pr-body.md"
    body_path.write_bytes(b"## Goal\r\n\r\nCRLF body\r\n")
    result, calls = _run(tmp_path, body_path=body_path)

    assert result.returncode == 0, result.stderr
    patches = _patch_calls(calls)
    assert len(patches) == 1
    payload = json.loads(patches[0]["stdin"])  # type: ignore[arg-type]
    assert payload["body"] == "## Goal\r\n\r\nCRLF body\r\n"


def test_patch_failure_fails_loudly_without_reading_back(tmp_path: Path) -> None:
    result, calls = _run(
        tmp_path, scenario={"patch_error": "HTTP 403: Resource not accessible"}
    )

    assert result.returncode == 1
    assert "edit-pr-body: error:" in result.stderr
    assert "PATCH" in result.stderr
    assert "Resource not accessible" in result.stderr
    assert "updated and verified" not in result.stdout
    assert _read_calls(calls) == []


def test_stale_stored_body_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, scenario={"get_body": "stale body"})

    assert result.returncode == 1
    assert "does not match the requested body" in result.stderr
    assert "requested" in result.stderr and "stored" in result.stderr
    assert "updated and verified" not in result.stdout
    assert len(_patch_calls(calls)) == 1
    assert len(_read_calls(calls)) == 1


def test_error_output_does_not_echo_body_contents(tmp_path: Path) -> None:
    marker = "SECRET-BODY-MARKER-653"
    result, _ = _run(
        tmp_path,
        body=f"## Goal\n\n{marker}\n",
        scenario={"get_body": f"different stored body {marker}"},
    )

    assert result.returncode == 1
    assert marker not in result.stdout
    assert marker not in result.stderr


def test_read_back_failure_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_error": "HTTP 502: Bad gateway"})

    assert result.returncode == 1
    assert "HTTP 502" in result.stderr
    assert "updated and verified" not in result.stdout


def test_invalid_json_read_back_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_raw": "not json"})

    assert result.returncode == 1
    assert "invalid JSON" in result.stderr
    assert "Traceback" not in result.stderr


def test_non_object_read_back_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_raw": "[]"})

    assert result.returncode == 1
    assert "unexpected payload" in result.stderr
    assert "Traceback" not in result.stderr


def test_null_stored_body_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_body_null": True})

    assert result.returncode == 1
    assert "no body" in result.stderr
    assert "Traceback" not in result.stderr


def test_lone_surrogate_in_stored_body_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_body": "\ud800"})

    assert result.returncode == 1
    assert "not valid UTF-8" in result.stderr
    assert "Traceback" not in result.stderr


def test_wrong_number_in_read_back_fails_loudly(tmp_path: Path) -> None:
    result, _ = _run(tmp_path, scenario={"get_number": 999})

    assert result.returncode == 1
    assert "expected #653" in result.stderr


def test_missing_body_file_fails_before_gh(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, body=None, body_path=tmp_path / "missing.md")

    assert result.returncode == 1
    assert "cannot read --body-file" in result.stderr
    assert calls == []


def test_empty_body_file_is_refused_before_gh(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, body="  \n\t\n")

    assert result.returncode == 1
    assert "refusing to clear the pull request body" in result.stderr
    assert calls == []


def test_oversized_body_is_refused_before_gh(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, body="x" * 65_537)

    assert result.returncode == 1
    assert "limits pull request bodies to 65536" in result.stderr
    assert calls == []


def test_non_utf8_body_file_is_refused_before_gh(tmp_path: Path) -> None:
    body_path = tmp_path / "pr-body.md"
    body_path.write_bytes(b"\xff\xfe not utf-8")
    result, calls = _run(tmp_path, body_path=body_path)

    assert result.returncode == 1
    assert "not valid UTF-8" in result.stderr
    assert calls == []


def test_missing_body_file_option_is_a_usage_error(tmp_path: Path) -> None:
    result = subprocess.run(
        [sys.executable, str(SCRIPT_PATH), PR_NUMBER],
        check=False,
        capture_output=True,
        text=True,
    )

    assert result.returncode == 2
    assert "--body-file" in result.stderr


def test_non_positive_pr_number_is_a_usage_error(tmp_path: Path) -> None:
    body_path = tmp_path / "pr-body.md"
    body_path.write_text("body", encoding="utf-8")
    result = subprocess.run(
        [
            sys.executable,
            str(SCRIPT_PATH),
            "0",
            "--body-file",
            str(body_path),
        ],
        check=False,
        capture_output=True,
        text=True,
    )

    assert result.returncode == 2
    assert "positive integer" in result.stderr


def test_non_integer_pr_number_is_a_usage_error(tmp_path: Path) -> None:
    body_path = tmp_path / "pr-body.md"
    body_path.write_text("body", encoding="utf-8")
    result = subprocess.run(
        [
            sys.executable,
            str(SCRIPT_PATH),
            "abc",
            "--body-file",
            str(body_path),
        ],
        check=False,
        capture_output=True,
        text=True,
    )

    assert result.returncode == 2
    assert "invalid int value" in result.stderr


def test_invalid_repo_override_is_a_usage_error(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, cli=("--repo", "not-a-repo"))

    assert result.returncode == 2
    assert "expected OWNER/REPO" in result.stderr
    assert calls == []


def test_repository_resolution_failure_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, scenario={"repo_view_error": "not logged in"})

    assert result.returncode == 1
    assert "not logged in" in result.stderr
    assert _patch_calls(calls) == []


def test_missing_gh_fails_loudly_without_a_traceback(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, create_gh=False)

    assert result.returncode == 1
    assert "gh executable not found on PATH" in result.stderr
    assert "Traceback" not in result.stderr
    assert calls == []


def test_unexecutable_gh_fails_loudly_without_a_traceback(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, executable=False)

    assert result.returncode == 1
    assert "cannot run gh" in result.stderr
    assert "Traceback" not in result.stderr
    assert calls == []


def test_non_utf8_gh_output_fails_loudly(tmp_path: Path) -> None:
    result, calls = _run(tmp_path, scenario={"non_utf8_output": True})

    assert result.returncode == 1
    assert "non-UTF-8" in result.stderr
    assert "Traceback" not in result.stderr
    assert _patch_calls(calls) == []
