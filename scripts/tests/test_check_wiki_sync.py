#!/usr/bin/env python3
"""Unit tests for scripts/docs/check-wiki-sync.py."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

scripts_dir = Path(__file__).parent.parent
spec = importlib.util.spec_from_file_location(
    "check_wiki_sync", scripts_dir / "docs" / "check-wiki-sync.py"
)
check_wiki_sync = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = check_wiki_sync
spec.loader.exec_module(check_wiki_sync)

REPO_ROOT = scripts_dir.parent
SYNC_SCRIPT = REPO_ROOT / "scripts" / "docs" / "sync-wiki.py"
VALIDATOR = REPO_ROOT / "scripts" / "docs" / "validate-wiki-output.py"


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _generate(docs: Path, wiki: Path) -> None:
    completed = subprocess.run(
        [
            sys.executable,
            str(SYNC_SCRIPT),
            "--source",
            str(docs),
            "--dest",
            str(wiki),
            "--assets",
            str(docs.parent / "missing-assets"),
        ],
        check=False,
        capture_output=True,
        text=True,
    )
    assert completed.returncode == 0, completed.stderr


def _run_check(
    tmp_path: Path,
    docs: Path,
    wiki: Path,
    *,
    validator: Path = VALIDATOR,
    sync_script: Path = SYNC_SCRIPT,
) -> int:
    return check_wiki_sync.check_wiki_sync(
        repo_root=tmp_path,
        docs_dir=docs,
        wiki_dir=wiki,
        assets_dir=tmp_path / "missing-assets",
        sync_script=sync_script,
        validator=validator,
    )


def test_run_command_reports_missing_executable(tmp_path: Path) -> None:
    """A missing helper must become a diagnostic, not a traceback."""
    completed = check_wiki_sync.run_command(
        ["definitely-not-a-real-executable"], tmp_path
    )

    assert completed.returncode == 1
    assert "cannot run definitely-not-a-real-executable" in completed.stderr


class TestCompareTrees:
    """Tests for the committed/generated tree comparison."""

    def test_identical_trees_report_no_drift(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Home.md", "same\n")
        _write(generated / "Home.md", "same\n")

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.has_drift is False
        assert diff.count == 0

    def test_generated_only_file_is_missing_from_mirror(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        committed.mkdir()
        _write(generated / "New-Page.md", "new\n")

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.missing == ("New-Page.md",)
        assert diff.extra == ()
        assert diff.stale == ()

    def test_committed_only_file_is_unexpected(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Hand-Edited.md", "edit\n")
        generated.mkdir()

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.extra == ("Hand-Edited.md",)
        assert diff.missing == ()

    def test_changed_content_is_stale(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Home.md", "old\n")
        _write(generated / "Home.md", "new\n")

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.stale == ("Home.md",)
        assert diff.has_drift is True

    def test_nested_asset_directories_are_compared(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "assets" / "logo.svg", "<svg/>\n")
        _write(generated / "assets" / "logo.svg", "<svg/>\n")
        _write(generated / "assets" / "extra.svg", "<svg/>\n")

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.missing == ("assets/extra.svg",)

    def test_unreadable_file_is_stale(self, tmp_path: Path, monkeypatch) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Home.md", "same\n")
        _write(generated / "Home.md", "same\n")
        monkeypatch.setattr(check_wiki_sync, "read_bytes", lambda path: None)

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.stale == ("Home.md",)
        assert diff.has_drift is True

    def test_git_metadata_is_ignored(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / ".git" / "config", "[core]\n")
        _write(committed / "Home.md", "same\n")
        _write(generated / "Home.md", "same\n")

        diff = check_wiki_sync.compare_trees(committed, generated)

        assert diff.has_drift is False

    def test_format_diff_names_stale_file_and_shows_lines(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Home.md", "old line\n")
        _write(generated / "Home.md", "new line\n")

        diff = check_wiki_sync.compare_trees(committed, generated)
        report = check_wiki_sync.format_diff(committed, generated, diff)

        assert "stale: wiki/Home.md" in report
        assert "--- wiki/Home.md" in report
        assert "+++ generated/Home.md" in report
        assert "-old line" in report
        assert "+new line" in report

    def test_format_diff_truncates_large_drift(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        for index in range(check_wiki_sync.MAX_DIFF_FILES + 1):
            _write(committed / f"Page-{index}.md", "old\n")
            _write(generated / f"Page-{index}.md", "new\n")

        diff = check_wiki_sync.compare_trees(committed, generated)
        report = check_wiki_sync.format_diff(committed, generated, diff)

        assert "diff truncated" in report

    def test_format_diff_marks_a_single_huge_file_truncated(
        self, tmp_path: Path
    ) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        _write(committed / "Home.md", "".join(f"old {i}\n" for i in range(1_000)))
        _write(generated / "Home.md", "".join(f"new {i}\n" for i in range(1_000)))

        diff = check_wiki_sync.compare_trees(committed, generated)
        report = check_wiki_sync.format_diff(committed, generated, diff)

        assert "diff truncated" in report
        assert len(report.splitlines()) <= check_wiki_sync.MAX_DIFF_LINES + 10

    def test_format_diff_caps_path_lists(self, tmp_path: Path) -> None:
        committed = tmp_path / "committed"
        generated = tmp_path / "generated"
        generated.mkdir()
        for index in range(50):
            _write(committed / f"Extra-{index}.md", "x\n")

        diff = check_wiki_sync.compare_trees(committed, generated)
        report = check_wiki_sync.format_diff(committed, generated, diff)

        assert "and 30 more unexpected" in report
        assert len(report.splitlines()) < 30


class TestCheckWikiSync:
    """End-to-end tests for the check entry point."""

    def test_synced_mirror_passes(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        wiki = tmp_path / "wiki"
        _write(docs / "index.md", "# Test Home\n\nHello wiki.\n")
        _generate(docs, wiki)

        result = _run_check(tmp_path, docs, wiki)

        assert result == 0
        assert "in sync with docs/" in capsys.readouterr().out

    def test_stale_docs_fail_with_sync_remedy(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        wiki = tmp_path / "wiki"
        _write(docs / "index.md", "# Test Home\n\nHello wiki.\n")
        _generate(docs, wiki)
        _write(docs / "index.md", "# Test Home\n\nHello changed wiki.\n")

        result = _run_check(tmp_path, docs, wiki)

        captured = capsys.readouterr()
        assert result == 1
        assert "python scripts/docs/sync-wiki.py" in captured.err
        assert "commit the regenerated wiki/" in captured.err
        assert "stale: wiki/Home.md" in captured.err
        assert "Hello changed wiki." in captured.err

    def test_missing_mirror_file_fails(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        wiki = tmp_path / "wiki"
        _write(docs / "index.md", "# Test Home\n\nHello wiki.\n")
        _generate(docs, wiki)
        (wiki / "Home.md").unlink()

        result = _run_check(tmp_path, docs, wiki)

        captured = capsys.readouterr()
        assert result == 1
        assert "missing: wiki/Home.md" in captured.err
        assert "python scripts/docs/sync-wiki.py" in captured.err

    def test_unexpected_mirror_file_fails(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        wiki = tmp_path / "wiki"
        _write(docs / "index.md", "# Test Home\n\nHello wiki.\n")
        _generate(docs, wiki)
        _write(wiki / "Hand-Edited.md", "manual\n")

        result = _run_check(tmp_path, docs, wiki)

        captured = capsys.readouterr()
        assert result == 1
        assert "unexpected: wiki/Hand-Edited.md" in captured.err
        assert "python scripts/docs/sync-wiki.py" in captured.err

    def test_generator_failure_fails_closed(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        docs.mkdir()
        failing_sync = tmp_path / "fail-sync.py"
        _write(
            failing_sync,
            "import sys\nprint('generator boom', file=sys.stderr)\nsys.exit(3)\n",
        )

        result = _run_check(
            tmp_path,
            docs,
            tmp_path / "wiki",
            sync_script=failing_sync,
        )

        captured = capsys.readouterr()
        assert result == 1
        assert "sync-wiki.py exited 3" in captured.err
        assert "generator boom" in captured.err

    def test_validator_failure_fails_closed(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        wiki = tmp_path / "wiki"
        _write(docs / "index.md", "# Test Home\n\nHello wiki.\n")
        _generate(docs, wiki)
        failing_validator = tmp_path / "fail-validator.py"
        _write(
            failing_validator,
            "import sys\nprint('validator boom')\nsys.exit(1)\n",
        )

        result = _run_check(
            tmp_path,
            docs,
            wiki,
            validator=failing_validator,
        )

        captured = capsys.readouterr()
        assert result == 1
        assert "validate-wiki-output.py exited 1" in captured.err
        assert "validator boom" in captured.err

    def test_missing_docs_directory_fails(self, tmp_path: Path, capsys) -> None:
        result = _run_check(
            tmp_path,
            tmp_path / "absent-docs",
            tmp_path / "wiki",
        )

        captured = capsys.readouterr()
        assert result == 1
        assert "Docs directory not found" in captured.err

    def test_missing_validator_fails(self, tmp_path: Path, capsys) -> None:
        docs = tmp_path / "docs"
        docs.mkdir()

        result = _run_check(
            tmp_path,
            docs,
            tmp_path / "wiki",
            validator=tmp_path / "absent-validator.py",
        )

        captured = capsys.readouterr()
        assert result == 1
        assert "Wiki validator not found" in captured.err
