#!/usr/bin/env python3
"""Model-impact manifest and proof-drift gate for Fortress Rollback.

``check`` validates ``docs/specs/verification-manifest.toml``: every mapped
path, symbol, TLA spec/check, Kani harness, Z3 proof, and Rust test exists,
residual review dates are current, the ``[z3_proof_strength]`` table classifies
every ``z3_*`` test exactly once, and the generated alignment table in
``docs/specs/spec-divergences.md`` is fresh.

``affected --base <rev>`` maps a git diff to manifest components. A mapped
symbol (or a mapped path with no symbol mapping) that changed without a mapped
spec/proof/test update in the same diff or an unexpired waiver exits 1.

``render`` regenerates the table between the generated-block markers.

Missing files, specs, checks, harnesses, and tests fail closed. Symbol regex
checks are advisory: this pass deliberately avoids a Rust parser (see #579).
"""

from __future__ import annotations

import argparse
import datetime as dt
import fnmatch
import json
import re
import subprocess
import sys
from functools import lru_cache
from pathlib import Path
from typing import Any, NamedTuple, cast

if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
# Shared guard so a parsed array/object fails closed before set or dict
# membership hashes it. scripts/tests/test_verification_membership_guards.py
# rejects a raw membership over a module-level set or dict.
from json_contract import is_member  # noqa: E402

try:
    import tomllib  # type: ignore[import-not-found]
except ImportError:  # pragma: no cover - Python < 3.11
    import tomli as tomllib

ROOT = Path(__file__).resolve().parent.parent.parent
MANIFEST_REL = Path("docs/specs/verification-manifest.toml")
DIVERGENCES_REL = Path("docs/specs/spec-divergences.md")
VERIFY_TLA_REL = Path("scripts/verification/verify-tla.sh")
VERIFY_KANI_REL = Path("scripts/verification/verify-kani.sh")
Z3_REL = Path("tests/verification/z3.rs")
BEGIN = "<!-- BEGIN GENERATED: verification-alignment -->"
END = "<!-- END GENERATED: verification-alignment -->"
# Backwards/CLI-friendly aliases used by tests and docs.
BEGIN_MARKER = BEGIN
END_MARKER = END
STATUSES = {"modeled", "bounded", "unmodeled", "stale"}
Z3_STRENGTHS = ("code_linked", "model_only", "witness_only", "tautology")
TLA_ARRAYS = ("SPECS", "EXPECTED_FAILURE_CHECKS", "ADDITIONAL_CHECKS", "TRACE_CHECKS")
DEFINITION_RE = r"\b(?:fn|struct|enum|trait|type|const|static|mod|union)\s+{name}\b"


class ManifestError(Exception):
    """A manifest file is missing, unparsable, or structurally invalid."""


class GitError(Exception):
    """A git command needed for the impact query failed."""


class Residual(NamedTuple):
    residual_id: str
    description: str
    review_by: dt.date


class Component(NamedTuple):
    component_id: str
    status: str
    owner: str
    last_reviewed: dt.date
    paths: tuple[str, ...]
    symbols: tuple[str, ...]
    specs: tuple[str, ...]
    kani: tuple[str, ...]
    z3: tuple[str, ...]
    tests: tuple[str, ...]
    scope: str
    residuals: tuple[Residual, ...]


class Waiver(NamedTuple):
    component: str
    reason: str
    approver: str
    expires: dt.date
    issue: int | None = None


# A waiver this close to expiry must link a re-triage issue, so an expiry that
# would fail `check` on every PR is visible two weeks ahead (#879).
WAIVER_TRIAGE_DAYS = 14


class Manifest(NamedTuple):
    schema_version: int
    components: tuple[Component, ...]
    waivers: tuple[Waiver, ...]
    z3_proof_strength: dict[str, tuple[str, ...]]


class Report(NamedTuple):
    errors: list[str]
    warnings: list[str]

    @property
    def ok(self) -> bool:
        return not self.errors


class FileDiff(NamedTuple):
    path: str
    new_lines: frozenset[int]
    old_lines: frozenset[int]
    added_text: tuple[str, ...]
    removed_text: tuple[str, ...]
    deleted: bool


class ComponentImpact(NamedTuple):
    component: Component
    reasons: tuple[str, ...]
    commands: tuple[str, ...]
    verification_updated: bool
    waiver: Waiver | None

    @property
    def drifted(self) -> bool:
        return bool(self.reasons) and not self.verification_updated and self.waiver is None


class ImpactReport(NamedTuple):
    base: str
    impacts: tuple[ComponentImpact, ...]

    @property
    def drifted(self) -> tuple[ComponentImpact, ...]:
        return tuple(impact for impact in self.impacts if impact.drifted)


def _table(value: Any, where: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ManifestError(f"{where} must be a table")
    return cast(dict[str, Any], value)


def _str(table: dict[str, Any], key: str, where: str) -> str:
    value = table.get(key)
    if not isinstance(value, str) or not value.strip():
        raise ManifestError(f"{where}.{key} must be a non-empty string")
    return value.strip()


def _strs(table: dict[str, Any], key: str, where: str) -> tuple[str, ...]:
    value = table.get(key, [])
    if not isinstance(value, list) or not all(
        isinstance(item, str) and item.strip() for item in value
    ):
        raise ManifestError(f"{where}.{key} must be a list of non-empty strings")
    return tuple(item.strip() for item in value)


def _date(table: dict[str, Any], key: str, where: str) -> dt.date:
    raw = _str(table, key, where)
    try:
        return dt.date.fromisoformat(raw)
    except ValueError as error:
        raise ManifestError(f"{where}.{key} is not an ISO date: {raw}") from error


def _relpath(raw: str, where: str) -> str:
    path = raw.replace("\\", "/")
    if path.startswith(("/", "../")) or "/../" in path or path == "..":
        raise ManifestError(f"{where} must be repository-relative: {raw}")
    return path


def _symbol(raw: str, where: str) -> str:
    path, separator, name = raw.partition("::")
    if not separator or not path or not name.strip():
        raise ManifestError(f"{where} entries must be 'path::symbol': {raw}")
    return f"{_relpath(path, where)}::{name.strip()}"


def _residual(table: dict[str, Any], where: str) -> Residual:
    return Residual(
        residual_id=_str(table, "id", where),
        description=_str(table, "description", where),
        review_by=_date(table, "review_by", where),
    )


def _component(table: dict[str, Any], where: str) -> Component:
    residuals = table.get("residuals", [])
    if not isinstance(residuals, list):
        raise ManifestError(f"{where}.residuals must be a list of tables")
    return Component(
        component_id=_str(table, "id", where),
        status=_str(table, "status", where),
        owner=_str(table, "owner", where),
        last_reviewed=_date(table, "last_reviewed", where),
        paths=tuple(_relpath(path, where) for path in _strs(table, "paths", where)),
        symbols=tuple(_symbol(symbol, where) for symbol in _strs(table, "symbols", where)),
        specs=tuple(_relpath(spec, where) for spec in _strs(table, "specs", where)),
        kani=_strs(table, "kani", where),
        z3=_strs(table, "z3", where),
        tests=_strs(table, "tests", where),
        scope=_str(table, "scope", where),
        residuals=tuple(
            _residual(_table(item, f"{where}.residuals[{index}]"), f"{where}.residuals[{index}]")
            for index, item in enumerate(residuals)
        ),
    )


def _waiver(table: dict[str, Any], where: str) -> Waiver:
    issue = table.get("issue")
    if issue is not None and (
        not isinstance(issue, int) or isinstance(issue, bool) or issue <= 0
    ):
        raise ManifestError(f"{where}.issue must be a positive issue number")
    return Waiver(
        component=_str(table, "component", where),
        reason=_str(table, "reason", where),
        approver=_str(table, "approver", where),
        expires=_date(table, "expires", where),
        issue=issue,
    )


def _z3_proof_strength(data: dict[str, Any], source: str) -> dict[str, tuple[str, ...]]:
    """Parse the optional ``[z3_proof_strength]`` classification table."""
    raw = data.get("z3_proof_strength")
    if raw is None:
        return {}
    where = f"{source}: z3_proof_strength"
    table = _table(raw, where)
    unknown = sorted(set(table) - set(Z3_STRENGTHS))
    if unknown:
        raise ManifestError(f"{where} has unknown keys: {unknown}")
    result: dict[str, tuple[str, ...]] = {}
    for strength in Z3_STRENGTHS:
        names = table.get(strength, [])
        if not isinstance(names, list) or not all(
            isinstance(name, str) and name.strip() for name in names
        ):
            raise ManifestError(f"{where}.{strength} must be a list of non-empty strings")
        result[strength] = tuple(name.strip() for name in names)
    return result


def parse_manifest_text(text: str, source: str = "<manifest>") -> Manifest:
    """Parse and structurally validate manifest TOML."""
    try:
        raw: Any = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise ManifestError(f"{source}: invalid TOML: {error}") from error
    data = _table(raw, source)
    version = data.get("schema_version")
    if not isinstance(version, int) or version != 1:
        raise ManifestError(f"{source}: schema_version must be 1")
    components = data.get("component", [])
    if not isinstance(components, list) or not components:
        raise ManifestError(f"{source}: at least one [[component]] is required")
    waivers = data.get("waiver", [])
    if not isinstance(waivers, list):
        raise ManifestError(f"{source}: [[waiver]] entries must be a list")
    return Manifest(
        1,
        tuple(
            _component(_table(item, f"{source}: component[{index}]"), f"{source}: component[{index}]")
            for index, item in enumerate(components)
        ),
        tuple(
            _waiver(_table(item, f"{source}: waiver[{index}]"), f"{source}: waiver[{index}]")
            for index, item in enumerate(waivers)
        ),
        _z3_proof_strength(data, source),
    )


def load_manifest(path: Path) -> Manifest:
    """Read and parse the manifest at *path*."""
    try:
        return parse_manifest_text(path.read_text(encoding="utf-8"), str(path))
    except OSError as error:
        raise ManifestError(f"{path}: cannot read manifest: {error}") from error


def _read(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return None


def _rust_files(root: Path) -> list[Path]:
    """List tracked and untracked (non-ignored) Rust files under src and tests.

    A filesystem walk would descend into ignored build trees such as
    ``tests/godot-emscripten/target-threads``, which contain thousands of
    generated files and unrelated test names.
    """
    try:
        listing = _git(root, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    except (GitError, OSError):
        listing = ""
    files: list[Path] = []
    if listing:
        for item in listing.split("\0"):
            parts = Path(item).parts
            if item.endswith(".rs") and parts and is_member(parts[0], {"src", "tests"}):
                files.append(root / item)
    else:
        for base_name in ("src", "tests"):
            base = root / base_name
            if not base.is_dir():
                continue
            for path in base.rglob("*.rs"):
                parts = path.relative_to(root).parts
                if any(
                    part.startswith("target") or is_member(part, {".git", "node_modules"})
                    for part in parts
                ):
                    continue
                files.append(path)
    return sorted(set(files))


def _rust_quoted_span(text: str, start: int) -> tuple[int, int]:
    """Return the span of a regular Rust string literal starting at *start*."""
    index = start + 1
    while index < len(text):
        if text[index] == "\\":
            index += 2
        elif text[index] == '"':
            return start, index + 1
        else:
            index += 1
    return start, len(text)


def _rust_raw_string_span(text: str, start: int) -> tuple[int, int] | None:
    """Return the span of a raw Rust string literal starting at *start*."""
    if start > 0 and (text[start - 1].isalnum() or text[start - 1] == "_"):
        return None
    index = start + 1 if is_member(text[start], {"b", "c"}) else start
    if index >= len(text) or text[index] != "r":
        return None
    index += 1
    hashes = 0
    while index < len(text) and text[index] == "#":
        hashes += 1
        index += 1
    if index >= len(text) or text[index] != '"':
        return None
    terminator = '"' + "#" * hashes
    end = text.find(terminator, index + 1)
    return start, len(text) if end < 0 else end + len(terminator)


def _rust_char_span(text: str, start: int) -> tuple[int, int] | None:
    """Return the span of a Rust char literal, or None for a lifetime."""
    if start + 1 >= len(text):
        return None
    if text[start + 1] == "\\":
        # Skip the escaped character itself, so `'\''` ends at its last quote.
        index = start + 3
        while index < len(text) and index - start <= 12:
            if text[index] == "'":
                return start, index + 1
            if text[index] == "\n":
                return None
            index += 1
        return None
    if start + 2 < len(text) and text[start + 1] != "\n" and text[start + 2] == "'":
        return start, start + 3
    return None


def _tla_quoted_span(text: str, start: int) -> tuple[int, int]:
    """Return the span of a TLA+ string literal starting at *start*."""
    index = start + 1
    while index < len(text):
        if text[index] == '"':
            if index + 1 < len(text) and text[index + 1] == '"':
                index += 2
                continue
            return start, index + 1
        index += 1
    return start, len(text)


def _sanitize(
    text: str,
    language: str,
    *,
    keep_strings: bool,
    literals: list[str] | None = None,
) -> str:
    """Replace comments and (optionally) literal bodies with spaces.

    Newlines are preserved so callers can keep line numbers. String contents
    stay intact when *keep_strings* is true. When *literals* is provided, each
    literal's original text is appended in source order so callers can compare
    constants independently of their position.
    """
    if not is_member(language, {"rust", "tla"}):
        raise ValueError(f"unsupported language: {language}")
    out = list(text)
    length = len(text)

    def blank(start: int, end: int) -> None:
        for position in range(start, end):
            if out[position] not in "\r\n":
                out[position] = " "

    def mark(start: int, end: int) -> None:
        blank(start, end)
        out[start] = "\x01"

    def hide(start: int, end: int) -> None:
        if literals is None:
            blank(start, end)
        else:
            mark(start, end)

    index = 0
    while index < length:
        if language == "rust":
            if text.startswith("//", index):
                end = text.find("\n", index)
                end = length if end < 0 else end
                blank(index, end)
                index = end
            elif text.startswith("/*", index):
                depth = 1
                end = index + 2
                while end < length and depth:
                    if text.startswith("/*", end):
                        depth += 1
                        end += 2
                    elif text.startswith("*/", end):
                        depth -= 1
                        end += 2
                    else:
                        end += 1
                blank(index, end)
                index = end
            elif text[index] == '"':
                start, end = _rust_quoted_span(text, index)
                if literals is not None:
                    literals.append(text[start:end])
                if not keep_strings:
                    hide(start, end)
                index = end
            elif (raw := _rust_raw_string_span(text, index)) is not None:
                if literals is not None:
                    literals.append(text[raw[0] : raw[1]])
                if not keep_strings:
                    hide(*raw)
                index = raw[1]
            elif text[index] == "'":
                char = _rust_char_span(text, index)
                if char is None:
                    index += 1
                else:
                    if literals is not None:
                        literals.append(text[char[0] : char[1]])
                    if not keep_strings:
                        hide(*char)
                    index = char[1]
            else:
                index += 1
        elif text.startswith("\\*", index):
            end = text.find("\n", index)
            end = length if end < 0 else end
            blank(index, end)
            index = end
        elif text.startswith("(*", index):
            depth = 1
            end = index + 2
            while end < length and depth:
                if text.startswith("(*", end):
                    depth += 1
                    end += 2
                elif text.startswith("*)", end):
                    depth -= 1
                    end += 2
                else:
                    end += 1
            blank(index, end)
            index = end
        elif text[index] == '"':
            start, end = _tla_quoted_span(text, index)
            if literals is not None:
                literals.append(text[start:end])
            if not keep_strings:
                hide(start, end)
            index = end
        else:
            index += 1
    return "".join(out)


@lru_cache(maxsize=8)
def _strip_structure(text: str, language: str) -> str:
    """Strip comments and literals, cached because one file is reused per fn.

    The impact query normalizes many mapped functions in the same file; the
    sanitized structure is a pure function of the text, so caching it turns the
    per-test full-file scan into one scan per current/base revision.
    """
    return _sanitize(text, language, keep_strings=False)


COMPARE_TOKEN_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*|\d+|[^\sA-Za-z0-9_]")


def _normalized_substance(
    text: str, language: str
) -> tuple[tuple[str, ...], tuple[str, ...]]:
    """Return a whitespace- and comment-insensitive token/literal signature."""
    literals: list[str] = []
    structure = _sanitize(text, language, keep_strings=False, literals=literals)
    return tuple(COMPARE_TOKEN_RE.findall(structure)), tuple(literals)


TEST_ATTR_RE = re.compile(r"#\[(?:tokio::)?test(?:\(|\])")
KANI_ATTR_RE = re.compile(r"#\[kani::proof(?:\(|\])")
TOKEN_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*|[()\[\]{}<>;!]")

# Modifiers allowed between an attribute and `fn`. Any other identifier after
# the closing bracket means the attribute belongs to an item that ended on the
# same line, not to the following `fn`.
FUNCTION_MODIFIERS = frozenset(
    {"pub", "async", "const", "unsafe", "extern", "move", "default"}
)


def _last_item_boundary(text: str) -> int:
    """Return the last ``}``/``;`` outside an attribute's brackets, if any."""
    depth = 0
    boundary = -1
    for index, character in enumerate(text):
        if character == "[":
            depth += 1
        elif character == "]":
            depth = max(0, depth - 1)
        elif depth == 0 and character in "};":
            boundary = index
    return boundary


def _has_attribute(
    lines: list[str],
    line_number: int,
    pattern: re.Pattern[str],
    column: int | None = None,
) -> bool:
    """Return True when only attribute blocks separate the fn from *pattern*.

    Attribute blocks may span several lines (for example a multi-line
    ``#[cfg_attr(...)]``), so the walk balances square brackets instead of
    requiring each attribute to fit on one line. It stops at the first item
    boundary or at a line that cannot belong to an attribute block, so a
    preceding function's marker never leaks onto the next item.
    """
    if not 0 <= line_number - 1 < len(lines):
        return False
    current = lines[line_number - 1]
    if column is None:
        fn_match = re.search(r"\bfn\b", current)
        prefix_end = fn_match.start() if fn_match is not None else len(current)
    else:
        prefix_end = column
    prefix = current[:prefix_end]
    boundary = _last_item_boundary(prefix)
    # An item that ended on the fn line owns every attribute before the
    # boundary; only the text after it can belong to this `fn`.
    line_has_boundary = boundary >= 0
    segment = prefix[boundary + 1 :]
    # The only attribute that can share the fn line precedes the modifiers
    # (`pub`, `async`, `const`, `unsafe`, `extern`). Keep the leading attribute
    # text and drop the trailing modifiers.
    attribute_start = segment.find("#[")
    if attribute_start >= 0:
        segment = segment[attribute_start:]
        closing = segment.rfind("]")
        if closing >= 0:
            segment = segment[: closing + 1]
    elif "]" in segment:
        # A multi-line block may close on the fn line (`)] fn foo()`). Keep
        # the closing text so the walk continues onto the opening lines.
        segment = segment[: segment.rfind("]") + 1]
    else:
        segment = ""
    index = line_number - 2
    # Every pass consumes one line, so the walk terminates at the nearest
    # non-attribute line or at the start of the file without truncating a
    # legal (arbitrarily long) attribute block.
    while True:
        if not segment.strip():
            if line_has_boundary:
                return False
            while index >= 0 and not lines[index].strip():
                index -= 1
            if index < 0:
                return False
            segment = lines[index]
            index -= 1
            continue
        balance = segment.count("[") - segment.count("]")
        if balance != 0:
            # An unbalanced block continues on the previous line. The final
            # shape check prevents an item body from being mistaken for one.
            while index >= 0 and not lines[index].strip():
                index -= 1
            if index < 0:
                return False
            segment = lines[index] + "\n" + segment
            index -= 1
            continue
        stripped = segment.strip()
        if not (stripped.startswith("#") and stripped.endswith("]")):
            return False
        tail = segment[segment.rfind("]") + 1 :]
        if any(
            not is_member(word, FUNCTION_MODIFIERS)
            for word in re.findall(r"[A-Za-z_][A-Za-z0-9_]*", tail)
        ):
            # The closing bracket was followed by another item on the same
            # line, so this attribute is not adjacent to our `fn`.
            return False
        if pattern.search(segment):
            return True
        segment = ""
    return False


def _has_test_attribute(
    lines: list[str], line_number: int, column: int | None = None
) -> bool:
    return _has_attribute(lines, line_number, TEST_ATTR_RE, column)


_PACKAGE_NAME_CACHE: dict[str, str | None] = {}
_BINARY_TARGET_CACHE: dict[str, dict[str, str]] = {}


def _package_binary_name(root: Path) -> str:
    """Return the default binary target name for ``src/main.rs``.

    Cargo names a package's default binary after the package, with hyphens
    turned into underscores for the crate identity used by test IDs. The
    package name is read once per root; a package without ``Cargo.toml`` falls
    back to ``main`` so the file still maps to a distinct crate root instead of
    colliding with the library root.
    """
    key = str(root.resolve())
    if not is_member(key, _PACKAGE_NAME_CACHE):
        name: str | None = None
        package = _manifest_table(root).get("package")
        if isinstance(package, dict):
            candidate = package.get("name")
            if isinstance(candidate, str) and candidate:
                name = candidate.replace("-", "_")
        _PACKAGE_NAME_CACHE[key] = name
    return _PACKAGE_NAME_CACHE[key] or "main"


def _manifest_table(root: Path) -> dict[str, Any]:
    """Read the root ``Cargo.toml``, or an empty table when it is unreadable."""
    try:
        data = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def _binary_targets(root: Path) -> dict[str, str]:
    """Map binary source paths to their explicit ``[[bin]]`` target names.

    An explicit ``[[bin]]`` entry can rename ``src/main.rs`` or a file under
    ``src/bin/``, so the file stem is not authoritative when an entry matches.
    """
    key = str(root.resolve())
    if not is_member(key, _BINARY_TARGET_CACHE):
        targets: dict[str, str] = {}
        bins = _manifest_table(root).get("bin", [])
        if isinstance(bins, list):
            for entry in bins:
                if not isinstance(entry, dict):
                    continue
                name = entry.get("name")
                path = entry.get("path")
                if isinstance(name, str) and name and isinstance(path, str) and path:
                    targets[Path(path).as_posix()] = name.replace("-", "_")
        _BINARY_TARGET_CACHE[key] = targets
    return _BINARY_TARGET_CACHE[key]


def _binary_name(root: Path, relative: Path, default: str) -> str:
    return _binary_targets(root).get(relative.as_posix(), default)


def _module_tail(parts: list[str]) -> tuple[str, ...]:
    """Map path parts below a crate root to that crate's module path."""
    if not parts:
        return ()
    stem = Path(parts[-1]).stem
    if is_member(stem, {"lib", "main", "mod"}):
        return tuple(parts[:-1])
    return tuple(parts[:-1] + [stem])


MOD_ITEM_RE = re.compile(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*([;{])")
PATH_VALUE_RE = re.compile(
    r'\bpath\s*=\s*(?:"(?P<plain>[^"]+)"|r(?P<hashes>#*)"(?P<raw>.*?)"(?P=hashes))',
    re.DOTALL,
)
PATH_ATTRIBUTE_RE = re.compile(
    r'#\[\s*path\s*=\s*(?:"(?P<plain>[^"]+)"|r(?P<hashes>#*)"(?P<raw>.*?)"(?P=hashes))\s*\]',
    re.DOTALL,
)
CFG_ATTR_PATH_RE = re.compile(r"#\[\s*cfg_attr\s*\(", re.DOTALL)
MACRO_RULES_RE = re.compile(r"\bmacro_rules\s*!\s*[A-Za-z_][A-Za-z0-9_]*\s*")
MACRO_INVOCATION_RE = re.compile(r"\b[A-Za-z_][A-Za-z0-9_]*\s*!\s*(?=[({\[])")
CFG_ATTRIBUTE_RE = re.compile(r"#\[\s*cfg\s*\(")
CFG_TOKEN_RE = re.compile(r'[A-Za-z_][A-Za-z0-9_]*|"(?:[^"\\]|\\.)*"|[(),]')
_INTEGRATION_MODULE_CACHE: dict[str, dict[Path, tuple[tuple[str, ...], ...]]] = {}
_PACKAGE_MODULE_CACHE: dict[
    str,
    tuple[
        dict[Path, tuple[tuple[str, ...], ...]],
        tuple[Path, ...],
        frozenset[Path],
    ],
] = {}


def _split_top_level(body: str) -> tuple[str, str]:
    """Split ``body`` at its first depth-zero comma."""
    depth = 0
    for index, character in enumerate(body):
        if character in "([{":
            depth += 1
        elif character in ")]}":
            depth -= 1
        elif character == "," and depth == 0:
            return body[:index], body[index + 1 :]
    return body, ""


def _path_attribute(
    text: str, structure: str, mod_start: int, *, test_cfg: bool = False
) -> list[tuple[str, bool | None]]:
    """Return ``(path, applies)`` entries attached to a ``mod`` item.

    ``applies`` is ``True`` for a plain ``#[path]``, and the evaluated cfg
    predicate for a ``cfg_attr(predicate, path = "...")``; ``None`` means the
    predicate depends on a target or feature. *structure* is *text* with
    comments, literal bodies, and macro token trees blanked at the same
    offsets, so an attribute inside one of them is not honored. Both plain and
    raw string literals are accepted.
    """
    start = max(0, mod_start - 512)
    raw_window = text[start:mod_start]
    structural_window = structure[start:mod_start]
    boundary = max(
        structural_window.rfind(";"),
        structural_window.rfind("}"),
        structural_window.rfind("{"),
    )
    raw_attributes = raw_window[boundary + 1 :]
    structural_attributes = structural_window[boundary + 1 :]
    entries: list[tuple[str, bool | None]] = []
    for match in PATH_ATTRIBUTE_RE.finditer(raw_attributes):
        if not structural_attributes[match.start() : match.end()].strip():
            continue
        path = match.group("plain") or match.group("raw")
        entries.append((path, True))
    for match in CFG_ATTR_PATH_RE.finditer(raw_attributes):
        if not structural_attributes[match.start() : match.end()].strip():
            continue
        end = _delimited_end(raw_attributes, match.end() - 1)
        if end is None:
            continue
        predicate, attributes = _split_top_level(raw_attributes[match.end() : end - 1])
        path_match = PATH_VALUE_RE.search(attributes)
        if path_match is None:
            continue
        path = path_match.group("plain") or path_match.group("raw")
        value, _ = _cfg_value(CFG_TOKEN_RE.findall(predicate), test_cfg=test_cfg)
        entries.append((path, value))
    return entries


def _delimited_end(text: str, open_index: int) -> int | None:
    """Return the index just past the balanced group at *open_index*."""
    opening = text[open_index]
    closing = DELIMITER_CLOSE.get(opening)
    if closing is None:
        return None
    depth = 0
    for position in range(open_index, len(text)):
        character = text[position]
        if character == opening:
            depth += 1
        elif character == closing:
            depth -= 1
            if depth == 0:
                return position + 1
    return None


def _cfg_value(
    tokens: list[str], index: int = 0, *, test_cfg: bool = False
) -> tuple[bool | None, int]:
    """Evaluate a cfg predicate built only from literals, ``any``, ``all``, and ``not``.

    Returns ``(value, next_index)``. ``None`` means the predicate depends on a
    target, feature, or key-value pair, so its active configuration is unknown.
    ``test`` evaluates to *test_cfg*: true for test-target indexing (including
    the Z3 integration-test file), false for the ``cargo kani`` build, which
    does not set ``cfg(test)``.
    """
    if index >= len(tokens):
        return None, index
    word = tokens[index]
    if word in ("true", "false"):
        return word == "true", index + 1
    if word == "test":
        return test_cfg, index + 1
    if word in ("any", "all", "not") and index + 1 < len(tokens):
        if tokens[index + 1] == "(":
            values: list[bool | None] = []
            index += 2
            while index < len(tokens) and tokens[index] != ")":
                if tokens[index] == ",":
                    index += 1
                    continue
                value, index = _cfg_value(tokens, index, test_cfg=test_cfg)
                values.append(value)
            if index >= len(tokens):
                return None, index
            index += 1
            if word == "not":
                if len(values) != 1:
                    return None, index
                return (None if values[0] is None else not values[0]), index
            if word == "any":
                if any(value is True for value in values):
                    return True, index
                if all(value is False for value in values):
                    return False, index
                return None, index
            if any(value is False for value in values):
                return False, index
            if all(value is True for value in values):
                return True, index
            return None, index
    if word == "(":
        depth = 0
        while index < len(tokens):
            if tokens[index] == "(":
                depth += 1
            elif tokens[index] == ")":
                depth -= 1
                if depth == 0:
                    return None, index + 1
            index += 1
    return None, index + 1


def _cfg_disabled(structure: str, mod_start: int, *, test_cfg: bool = False) -> bool:
    """Return whether an attached ``#[cfg]`` predicate is statically false."""
    window = structure[max(0, mod_start - 512) : mod_start]
    boundary = max(window.rfind(";"), window.rfind("}"), window.rfind("{"))
    attributes = window[boundary + 1 :]
    for match in CFG_ATTRIBUTE_RE.finditer(attributes):
        end = _delimited_end(attributes, match.end() - 1)
        if end is None:
            continue
        predicate = attributes[match.end() : end - 1]
        value, _ = _cfg_value(CFG_TOKEN_RE.findall(predicate), test_cfg=test_cfg)
        if value is False:
            return True
    return False


def _blank_macro_tokens(structure: str) -> str:
    """Blank macro definitions and invocation token trees.

    A ``mod`` inside a macro body is not a module declaration until the macro
    is expanded, and the expansion site decides the module path.
    """
    characters = list(structure)
    for pattern in (MACRO_RULES_RE, MACRO_INVOCATION_RE):
        for match in pattern.finditer(structure):
            end = _delimited_end(structure, match.end())
            if end is None:
                continue
            for position in range(match.start(), end):
                if characters[position] not in "\r\n":
                    characters[position] = " "
    return "".join(characters)


def _unique_paths(paths: list[Path]) -> tuple[Path, ...]:
    """Return *paths* without duplicates, preserving order."""
    return tuple(dict.fromkeys(paths))


def _mod_declarations(
    text: str, file_dir: Path, file_parent: Path
) -> list[
    tuple[str, str, list[tuple[str, bool | None]], tuple[Path, ...], tuple[Path, ...], tuple[str, ...]]
]:
    """Return ``(name, kind, paths, child_dirs, attribute_dirs, inline_prefix)``.

    ``kind`` is ``"file"`` for ``mod name;`` and ``"inline"`` for
    ``mod name {``. ``paths`` are the attached ``#[path]`` and
    ``cfg_attr(..., path = "...")`` values with their applicability.
    ``child_dirs`` are the directories that hold this module's conventional
    children (the file's child directory at top level, or every enclosing
    inline module's directory inside an inline block). ``attribute_dirs`` are
    the bases for an explicit ``#[path]`` (the declaring file's directory at
    top level, or the enclosing inline directories). ``inline_prefix`` names
    the enclosing inline modules.
    """
    structure = _blank_macro_tokens(_sanitize(text, "rust", keep_strings=False))
    declarations: list[
        tuple[
            str,
            str,
            list[tuple[str, bool | None]],
            tuple[Path, ...],
            tuple[Path, ...],
            tuple[str, ...],
        ]
    ] = []
    inline: list[tuple[str, int, tuple[Path, ...]]] = []
    depth = 0
    cursor = 0
    skip_until = 0
    for match in MOD_ITEM_RE.finditer(structure):
        if match.start() < skip_until:
            continue
        for character in structure[cursor : match.start()]:
            if character == "{":
                depth += 1
            elif character == "}":
                depth -= 1
                while inline and depth < inline[-1][1]:
                    inline.pop()
        cursor = match.end()
        name, terminator = match.group(1), match.group(2)
        if _cfg_disabled(structure, match.start(), test_cfg=True):
            if terminator == "{":
                end = _delimited_end(structure, match.end() - 1)
                if end is not None:
                    cursor = end
                    skip_until = end
            continue
        prefix = tuple(entry[0] for entry in inline)
        child_dirs = inline[-1][2] if inline else (file_dir,)
        # A `#[path]` inside an inline block is relative to that block's
        # directory; outside one it is relative to the declaring file.
        attribute_dirs = child_dirs if inline else (file_parent,)
        attribute_paths = _path_attribute(text, structure, match.start(), test_cfg=True)
        if terminator == ";":
            declarations.append(
                (name, "file", attribute_paths, child_dirs, attribute_dirs, prefix)
            )
            continue
        # `#[path]` on an inline module sets the directory its children use.
        # An unconditional path replaces the default; an unknown predicate
        # keeps both the default and every existing alternate directory.
        default_dirs = [current_dir / name for current_dir in child_dirs]
        always = [value for value, applies in attribute_paths if applies is True]
        optional = [value for value, applies in attribute_paths if applies is None]
        if always:
            inline_dirs = [
                attribute_dir / value
                for attribute_dir in attribute_dirs
                for value in always
            ]
        else:
            inline_dirs = list(default_dirs)
            inline_dirs.extend(
                attribute_dir / value
                for attribute_dir in attribute_dirs
                for value in optional
            )
        depth += 1
        inline.append((name, depth, _unique_paths(inline_dirs)))
    return declarations


def _module_child_dir(path: Path, loaded_by_path: bool) -> Path:
    """Return the directory that holds a file-backed module's children.

    A module loaded by an explicit ``#[path]`` resolves its children from the
    file's parent directory; a conventional ``name.rs`` module resolves them
    from ``name/``, and ``name/mod.rs`` from its own directory.
    """
    if loaded_by_path or path.name == "mod.rs":
        return path.parent
    return path.parent / path.stem


def _integration_target_roots(root: Path) -> list[Path]:
    """Return the Cargo integration-test roots under ``tests/``."""
    tests = root / "tests"
    if not tests.is_dir():
        return []
    roots = sorted(path for path in tests.glob("*.rs") if path.is_file())
    roots.extend(sorted(path for path in tests.glob("*/main.rs") if path.is_file()))
    return roots


def _collect_module_paths(
    path: Path,
    module_path: tuple[str, ...],
    file_dir: Path,
    file_parent: Path,
    root: Path,
    mapping: dict[Path, set[tuple[str, ...]]],
    active: set[Path],
) -> None:
    """Record *path*'s module path and recurse into its ``mod`` declarations.

    *file_dir* is the directory that holds this file's child modules;
    *file_parent* is the file's own directory, which a top-level ``#[path]``
    is resolved against.
    """
    resolved = path.resolve()
    if resolved in active:
        return
    try:
        relative = resolved.relative_to(root.resolve())
    except ValueError:
        # A `#[path]` may point outside the repository; it is not part of this
        # package's test index, so fail closed instead of raising.
        return
    mapping.setdefault(relative, set()).add(module_path)
    active.add(resolved)
    try:
        for (
            name,
            kind,
            attribute_paths,
            child_dirs,
            attribute_dirs,
            prefix,
        ) in _mod_declarations(_read(path) or "", file_dir, file_parent):
            if kind == "inline":
                continue
            always = [value for value, applies in attribute_paths if applies is True]
            optional = [value for value, applies in attribute_paths if applies is None]
            candidates: list[tuple[Path, bool]] = []
            if always:
                # An unconditional path has no conventional fallback: a missing
                # file is a compile error.
                candidates.extend(
                    (attribute_dir / value, True)
                    for attribute_dir in attribute_dirs
                    for value in always
                    if (attribute_dir / value).is_file()
                )
            else:
                candidates.extend(
                    (attribute_dir / value, True)
                    for attribute_dir in attribute_dirs
                    for value in optional
                    if (attribute_dir / value).is_file()
                )
                for current_dir in child_dirs:
                    conventional = current_dir / f"{name}.rs"
                    if not conventional.is_file():
                        conventional = current_dir / name / "mod.rs"
                    if conventional.is_file():
                        candidates.append((conventional, False))
            seen: set[tuple[Path, bool]] = set()
            for candidate, loaded_by_path in candidates:
                key = (candidate, loaded_by_path)
                if key in seen:
                    continue
                seen.add(key)
                _collect_module_paths(
                    candidate,
                    module_path + prefix + (name,),
                    _module_child_dir(candidate, loaded_by_path),
                    candidate.parent,
                    root,
                    mapping,
                    active,
                )
    finally:
        active.discard(resolved)


def _integration_module_paths(root: Path) -> dict[Path, tuple[tuple[str, ...], ...]]:
    """Map each integration-test file to the module paths libtest reports.

    Cargo integration targets are crate roots, so a root file's module path is
    empty; libtest reports ``<module path>::<name>`` without the target prefix.
    Child files are resolved through ``mod`` declarations, including inline
    modules and ``#[path]`` attributes, rather than assuming that the directory
    tree mirrors the module tree. A file included under different module names
    by different targets keeps every path. Files that no target reaches are
    omitted: they are not compiled, so a manifest entry naming one is not a
    real test.
    """
    key = str(root.resolve())
    cached = _INTEGRATION_MODULE_CACHE.get(key)
    if cached is not None:
        return cached
    mapping: dict[Path, set[tuple[str, ...]]] = {}
    for target in _integration_target_roots(root):
        _collect_module_paths(target, (), target.parent, target.parent, root, mapping, set())
    resolved = {path: tuple(sorted(paths)) for path, paths in mapping.items()}
    _INTEGRATION_MODULE_CACHE[key] = resolved
    return resolved


def _workspace_excludes(root: Path) -> tuple[str, ...]:
    """Return the workspace's excluded member path patterns."""
    workspace = _manifest_table(root).get("workspace")
    excluded = workspace.get("exclude") if isinstance(workspace, dict) else None
    if not isinstance(excluded, list):
        return ()
    return tuple(item for item in excluded if isinstance(item, str) and item)


def _glob_match(parts: tuple[str, ...], pattern: tuple[str, ...]) -> bool:
    """Match a path against a Cargo-style glob without crossing separators."""
    if not pattern:
        return not parts
    if pattern[0] == "**":
        return _glob_match(parts, pattern[1:]) or (
            bool(parts) and _glob_match(parts[1:], pattern)
        )
    return (
        bool(parts)
        and fnmatch.fnmatchcase(parts[0], pattern[0])
        and _glob_match(parts[1:], pattern[1:])
    )


def _workspace_excluded(root: Path, candidate: Path) -> bool:
    """Return True when *candidate* matches a workspace exclusion pattern."""
    try:
        relative = candidate.resolve().relative_to(root.resolve())
    except ValueError:
        return False
    parts = relative.parts
    return any(
        _glob_match(parts, tuple(Path(pattern).parts))
        for pattern in _workspace_excludes(root)
    )


def _workspace_package_roots(root: Path) -> tuple[Path, ...]:
    """Return the root package and every workspace member package directory.

    Members are read from the root ``Cargo.toml`` and may use globs. A member
    without its own manifest is skipped: it is not a compiled package, so its
    files cannot be named by a test binary. ``[workspace].exclude`` wins over
    a matching member glob.
    """
    manifest = _manifest_table(root)
    roots = [root.resolve()] if isinstance(manifest.get("package"), dict) else []
    workspace = manifest.get("workspace")
    members = workspace.get("members") if isinstance(workspace, dict) else None
    if isinstance(members, list):
        for member in members:
            if not isinstance(member, str) or not member or member == ".":
                continue
            relative = Path(member)
            if relative.is_absolute():
                continue
            for candidate in sorted(root.glob(member)):
                if not candidate.is_dir() or not (candidate / "Cargo.toml").is_file():
                    continue
                if _workspace_excluded(root, candidate):
                    continue
                resolved = candidate.resolve()
                if resolved not in roots:
                    roots.append(resolved)
    return tuple(roots)


def _package_target_roots(package_root: Path) -> tuple[Path, ...]:
    """Return the library, binary, and integration-test roots to index.

    Each root starts a fresh crate, so its module path is empty. Cargo's
    automatic test/binary discovery is honored (``autotests``/``autobins``),
    and explicit ``[lib]``, ``[[bin]]``, and ``[[test]]`` paths are included even
    when they live outside the default layout. Examples and benches are indexed
    only when their manifest entry sets ``test = true`` and does not disable the
    libtest harness; Cargo's default example/bench targets are not test targets.
    """
    manifest = _manifest_table(package_root)
    package = manifest.get("package")
    package = package if isinstance(package, dict) else {}
    targets: list[Path] = []

    lib = manifest.get("lib")
    lib_tests = not (
        isinstance(lib, dict)
        and (lib.get("test") is False or lib.get("harness") is False)
    )
    if isinstance(lib, dict):
        lib_path = lib.get("path")
        candidate = (
            package_root / lib_path
            if isinstance(lib_path, str) and lib_path
            else package_root / "src" / "lib.rs"
        )
        if lib_tests and candidate.is_file():
            targets.append(candidate)
    elif (
        lib_tests
        and package.get("autolib") is not False
        and (package_root / "src" / "lib.rs").is_file()
    ):
        targets.append(package_root / "src" / "lib.rs")

    if package.get("autobins") is not False:
        for name in ("src/main.rs",):
            candidate = package_root / name
            if candidate.is_file():
                targets.append(candidate)
        for pattern in ("src/bin/*.rs", "src/bin/*/main.rs"):
            targets.extend(
                path for path in sorted(package_root.glob(pattern)) if path.is_file()
            )
    targets.extend(_declared_target_paths(package_root, "bin"))

    if package.get("autotests") is not False:
        for pattern in ("tests/*.rs", "tests/*/main.rs"):
            targets.extend(
                path for path in sorted(package_root.glob(pattern)) if path.is_file()
            )
    targets.extend(_declared_target_paths(package_root, "test"))
    for table, directory in (("example", "examples"), ("bench", "benches")):
        entries = manifest.get(table)
        if not isinstance(entries, list):
            continue
        for entry in entries:
            if not isinstance(entry, dict) or entry.get("test") is not True:
                continue
            if entry.get("harness") is False:
                continue
            relative = entry.get("path")
            if isinstance(relative, str) and relative:
                candidates = [package_root / relative]
            else:
                target_name = entry.get("name")
                if not isinstance(target_name, str) or not target_name:
                    continue
                candidates = [
                    package_root / directory / f"{target_name}.rs",
                    package_root / directory / target_name / "main.rs",
                ]
            targets.extend(path for path in candidates if path.is_file())

    disabled = {
        path.resolve()
        for table in ("bin", "test")
        for path in _declared_target_paths(
            package_root, table, include_disabled=True
        )
        if path.resolve()
        not in {
            active.resolve()
            for active in _declared_target_paths(package_root, table)
        }
    }
    return tuple(
        path for path in dict.fromkeys(targets) if path.resolve() not in disabled
    )


def _declared_target_paths(
    package_root: Path, table: str, *, include_disabled: bool = False
) -> list[Path]:
    """Return the files named by a package's explicit target table.

    Cargo infers ``tests/<name>.rs``/``tests/<name>/main.rs`` for a pathless
    ``[[test]]`` and the matching ``src/bin`` locations for a ``[[bin]]``. A
    target with ``test = false`` or ``harness = false`` is not a libtest test
    unless *include_disabled* is set (used to filter automatic discovery).
    """
    manifest = _manifest_table(package_root)
    entries = manifest.get(table)
    if not isinstance(entries, list):
        return []
    package = manifest.get("package")
    package = package if isinstance(package, dict) else {}
    paths: list[Path] = []
    for entry in entries:
        if not isinstance(entry, dict):
            continue
        if not include_disabled and (
            entry.get("test") is False or entry.get("harness") is False
        ):
            continue
        relative = entry.get("path")
        if isinstance(relative, str) and relative:
            candidates = [package_root / relative]
        else:
            name = entry.get("name")
            if not isinstance(name, str) or not name:
                continue
            if table == "test":
                candidates = [
                    package_root / "tests" / f"{name}.rs",
                    package_root / "tests" / name / "main.rs",
                ]
            elif table == "bin":
                candidates = [
                    package_root / "src" / "bin" / f"{name}.rs",
                    package_root / "src" / "bin" / name / "main.rs",
                ]
                package_name = package.get("name")
                if isinstance(package_name, str) and package_name.replace(
                    "-", "_"
                ) == name.replace("-", "_"):
                    candidates.insert(0, package_root / "src" / "main.rs")
            else:
                continue
        paths.extend(candidate for candidate in candidates if candidate.is_file())
    return paths


def _is_under(path: Path, parent: Path) -> bool:
    """Return True when *path* is inside *parent*."""
    try:
        path.resolve().relative_to(parent.resolve())
    except ValueError:
        return False
    return True


def _package_module_paths(
    root: Path,
) -> tuple[
    dict[Path, tuple[tuple[str, ...], ...]],
    tuple[Path, ...],
    frozenset[Path],
]:
    """Map indexed Cargo target files to the module paths libtest reports.

    The walk starts at each package's library/binary/integration roots instead
    of deriving names from the directory tree. That makes ``#[path]`` renames authoritative,
    applies the ``cfg`` gating rustc applies to file-backed modules, and
    reaches workspace members under ``tests/`` whose files are not part of the
    root package's integration targets.

    The returned anchored set names packages that have a real ``src`` crate
    root. It lets a synthetic fixture without a library keep the legacy
    path-derived fallback, while the real tree fails closed for a ``src`` file
    no crate root declares.
    """
    key = str(root.resolve())
    cached = _PACKAGE_MODULE_CACHE.get(key)
    if cached is not None:
        return cached
    package_roots = _workspace_package_roots(root)
    mapping: dict[Path, set[tuple[str, ...]]] = {}
    anchored: set[Path] = set()
    root_package = root.resolve()
    for package_root in package_roots:
        targets = _package_target_roots(package_root)
        manifest = _manifest_table(package_root)
        package = manifest.get("package")
        package = package if isinstance(package, dict) else {}
        build = package.get("build")
        build_script = (
            isinstance(build, str)
            and (package_root / build).is_file()
            or build is not False
            and (package_root / "build.rs").is_file()
        )
        explicit_targets = (
            isinstance(manifest.get("lib"), dict)
            or bool(manifest.get("bin"))
            or bool(manifest.get("test"))
            or package.get("autolib") is False
            or package.get("autobins") is False
            or package.get("autotests") is False
            or build_script
        )
        aux_targets = any(
            any((package_root / directory).glob(pattern))
            for directory in ("examples", "benches")
            for pattern in ("*.rs", "*/main.rs")
        )
        # Workspace members are complete Cargo packages even when their only
        # targets are examples/benches. The root synthetic fixture keeps the
        # path fallback until it has at least one discoverable target.
        if package_root != root_package or targets or explicit_targets or aux_targets:
            anchored.add(package_root)
        for target in targets:
            _collect_module_paths(
                target, (), target.parent, target.parent, root, mapping, set()
            )
    resolved = {path: tuple(sorted(paths)) for path, paths in mapping.items()}
    result = (resolved, package_roots, frozenset(anchored))
    _PACKAGE_MODULE_CACHE[key] = result
    return result


def _package_root_for(path: Path, package_roots: tuple[Path, ...]) -> Path | None:
    """Return the deepest package directory that contains *path*."""
    for package_root in sorted(
        package_roots, key=lambda candidate: len(candidate.parts), reverse=True
    ):
        if _is_under(path, package_root):
            return package_root
    return None


def _module_path(path: Path, root: Path) -> tuple[str, ...]:
    """Derive the Rust module path libtest reports for a file's items.

    Library modules keep their path from ``src/``. Cargo target roots are
    qualified by the crate identity: a binary lives at its own target name
    (``src/bin/tool.rs`` and ``src/bin/tool/main.rs`` are both ``tool::*``),
    and ``src/main.rs`` is the package's default binary, not the library root.

    An integration target under ``tests/`` is a crate root, so its module path
    is empty; libtest omits the Cargo target name from test IDs. Child modules
    follow the ``mod`` declarations rather than the file layout. A file that no
    target reaches has no compiled module path and returns ``()``.
    """
    try:
        parts = list(path.relative_to(root).parts)
    except ValueError:
        return ()
    if not parts or not is_member(parts[0], {"src", "tests"}):
        return ()
    kind, rest = parts[0], parts[1:]
    if not rest:
        return ()
    if kind == "src":
        if rest[0] == "bin" and len(rest) >= 2:
            binary = rest[1]
            if binary.endswith(".rs"):
                default = Path(binary).stem.replace("-", "_")
                name = _binary_name(root, Path(*parts), default)
                return (name, *_module_tail(rest[2:]))
            default = binary.replace("-", "_")
            name = _binary_name(root, Path("src", "bin", binary, "main.rs"), default)
            return (name, *_module_tail(rest[2:]))
        if rest == ["lib.rs"]:
            return ()
        if rest == ["main.rs"]:
            default = _package_binary_name(root)
            return (_binary_name(root, Path(*parts), default),)
        return _module_tail(rest)
    try:
        relative = path.resolve().relative_to(root.resolve())
    except ValueError:
        return ()
    paths = _integration_module_paths(root).get(relative, ())
    return paths[0] if paths else ()


def _test_module_paths(path: Path, root: Path) -> tuple[tuple[str, ...], ...]:
    """Return every module path a test file is compiled under."""
    try:
        relative = path.resolve().relative_to(root.resolve())
    except ValueError:
        return ()
    mapping, package_roots, anchored = _package_module_paths(root)
    paths = mapping.get(relative)
    if paths is not None:
        return paths
    parts = relative.parts
    if parts and parts[0] == "tests":
        # No Cargo target reaches this integration-test file, so it is not
        # compiled and cannot define a test libtest reports.
        return ()
    package_root = _package_root_for(path, package_roots)
    if package_root is None:
        # A virtual workspace has no package target for a root-level src file.
        return ()
    if package_root in anchored:
        # The package has a real crate root, but that root does not declare
        # this file (for example it is behind `#[cfg(not(test))]`). Indexing a
        # path-derived name would accept a test that is not compiled.
        return ()
    return (_module_path(path, root),)


DELIMITER_CLOSE = {"(": ")", "[": "]", "{": "}"}


def _token_tree_end(words: list[re.Match[str]], opener: int) -> int:
    """Return the index of the delimiter that closes *opener*."""
    stack: list[str] = []
    for position in range(opener, len(words)):
        part = words[position].group(0)
        if is_member(part, DELIMITER_CLOSE):
            stack.append(DELIMITER_CLOSE[part])
        elif is_member(part, {")", "]", "}"}):
            if stack and stack[-1] == part:
                stack.pop()
                if not stack:
                    return position
    return len(words) - 1


def _function_entries(
    text: str, *, test_cfg: bool = False
) -> tuple[list[tuple[tuple[str, ...], str, int, int]], list[str]]:
    """Return inline-module, name, line, and column entries for every Rust ``fn``."""
    structure = _strip_structure(text, "rust")
    lines = structure.split("\n")
    words = list(TOKEN_RE.finditer(structure))
    entries: list[tuple[tuple[str, ...], str, int, int]] = []
    depth = 0
    modules: list[tuple[str, int]] = []
    index = 0
    # Function positions are increasing, so the line cursor advances instead of
    # rescanning the prefix for every definition.
    line = 1
    line_start = 0
    cursor = 0
    while index < len(words):
        word = words[index].group(0)
        if word == "macro_rules":
            brace_index = next(
                (
                    position
                    for position in range(index + 1, min(index + 5, len(words)))
                    if words[position].group(0) == "{"
                ),
                None,
            )
            if brace_index is not None:
                index = _token_tree_end(words, brace_index) + 1
                continue
        if (
            index + 2 < len(words)
            and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", word)
            and words[index + 1].group(0) == "!"
            and is_member(words[index + 2].group(0), DELIMITER_CLOSE)
        ):
            index = _token_tree_end(words, index + 2) + 1
            continue
        if word == "mod" and index + 2 < len(words):
            name_word = words[index + 1].group(0)
            opener = words[index + 2].group(0)
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name_word) and is_member(opener, {"{", ";"}):
                if opener == "{":
                    if _cfg_disabled(
                        structure, words[index].start(), test_cfg=test_cfg
                    ):
                        index = _token_tree_end(words, index + 2) + 1
                        continue
                    modules.append((name_word, depth))
                    depth += 1
                index += 3
                continue
        if word == "{":
            depth += 1
        elif word == "}":
            depth -= 1
            while modules and modules[-1][1] == depth:
                modules.pop()
        elif word == "fn" and index + 2 < len(words):
            name = words[index + 1].group(0)
            following = words[index + 2].group(0)
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) and is_member(following, {"(", "<"}):
                position = words[index].start()
                line += structure.count("\n", cursor, position)
                newline = structure.rfind("\n", cursor, position)
                if newline >= 0:
                    line_start = newline + 1
                column = position - line_start
                cursor = position
                if not _cfg_disabled(
                    structure, words[index].start(), test_cfg=test_cfg
                ):
                    entries.append(
                        (tuple(module for module, _ in modules), name, line, column)
                    )
        index += 1
    return entries, lines


def _test_names_for_file(text: str, base: tuple[str, ...]) -> list[str]:
    """Return module-qualified ``#[test]`` names in one Rust file."""
    entries, lines = _function_entries(text, test_cfg=True)
    return [
        "::".join(base + module + (name,))
        for module, name, line, column in entries
        if _has_test_attribute(lines, line, column)
    ]


def z3_proof_index(root: Path) -> dict[str, Path]:
    """Map top-level Z3 proof functions to the verification test file."""
    path = root / Z3_REL
    entries, _lines = _function_entries(_read(path) or "", test_cfg=True)
    index: dict[str, Path] = {}
    for module, name, _line, _column in entries:
        if module == () and name.startswith("z3_"):
            index.setdefault(name, path)
    return index


def z3_test_names(root: Path) -> list[str]:
    """Return every ``fn z3_*`` name in the Z3 test file, in source order."""
    entries, _lines = _function_entries(_read(root / Z3_REL) or "", test_cfg=True)
    return [name for _module, name, _line, _column in entries if name.startswith("z3_")]


def kani_proof_index(root: Path) -> dict[str, tuple[tuple[Path, tuple[str, ...]], ...]]:
    """Map ``#[kani::proof]`` harness names to every (file, module) definition."""
    found: dict[str, list[tuple[Path, tuple[str, ...]]]] = {}
    for path in _rust_files(root):
        entries, lines = _function_entries(_read(path) or "")
        for module, name, line, column in entries:
            if _has_attribute(lines, line, KANI_ATTR_RE, column):
                found.setdefault(name, []).append((path, module))
    return {name: tuple(sorted(locations)) for name, locations in found.items()}


def test_index(root: Path) -> dict[str, tuple[Path, ...]]:
    """Map module-qualified Rust ``#[test]`` names to every defining file."""
    found: dict[str, set[Path]] = {}
    mapping, _package_roots, _anchored = _package_module_paths(root)
    paths = set(_rust_files(root))
    paths.update(root / relative for relative in mapping)
    for path in sorted(paths):
        for module_path in _test_module_paths(path, root):
            for name in _test_names_for_file(_read(path) or "", module_path):
                found.setdefault(name, set()).add(path)
    return {name: tuple(sorted(paths)) for name, paths in found.items()}


def _find_test(index: dict[str, tuple[Path, ...]], name: str) -> tuple[str, Path] | None:
    """Find a manifest test entry by its exact, unambiguous qualified name."""
    paths = index.get(name, ())
    if len(paths) != 1:
        return None
    return name, paths[0]


def registrations(root: Path) -> tuple[set[str], set[str], set[str]]:
    """Return registered TLA checks, Kani harnesses, and Z3 test names."""
    tla_text = _read(root / VERIFY_TLA_REL) or ""
    tla: set[str] = set()
    for array in TLA_ARRAYS:
        match = re.search(rf"^{array}=\((.*?)^\)", tla_text, re.DOTALL | re.MULTILINE)
        if match is not None:
            tla.update(re.findall(r'"([A-Za-z0-9_]+)"', match.group(1)))
    kani_text = _read(root / VERIFY_KANI_REL) or ""
    kani: set[str] = set()
    for tier in (1, 2, 3):
        match = re.search(rf"^TIER{tier}_PROOFS=\((.*?)^\)", kani_text, re.DOTALL | re.MULTILINE)
        if match is not None:
            kani.update(re.findall(r'"((?:proof|verify)_\w+)"', match.group(1)))
    z3_entries, _lines = _function_entries(_read(root / Z3_REL) or "", test_cfg=True)
    z3 = {name for _module, name, _line, _column in z3_entries if name.startswith("z3_")}
    return tla, kani, z3


def _symbol_state(root: Path, symbol: str, cache: dict[Path, str | None]) -> tuple[bool, str]:
    path_text, _, name = symbol.partition("::")
    path = root / path_text
    if not path.is_file():
        return False, f"symbol path does not exist: {path_text}"
    if path not in cache:
        cache[path] = _read(path)
    if re.search(DEFINITION_RE.format(name=re.escape(name)), cache[path] or ""):
        return True, ""
    return True, f"symbol '{name}' has no definition in {path_text} (advisory)"


def _covers(check: str, stem: str) -> bool:
    """Return True when a registered check name covers a spec stem.

    Trace specs are generated and registered as ``<stem>Contract``; every
    other spec must match its registered check exactly. A prefix match would
    let a variant companion satisfy an unregistered base spec.
    """
    return is_member(check, {stem, f"{stem}Contract"})


def tla_checks(component: Component) -> tuple[str, ...]:
    """Return the registered TLA check names for a component's specs."""
    names: list[str] = []
    for spec in component.specs:
        stem = Path(spec).stem
        names.append(f"{stem}Contract" if stem.endswith("Trace") else stem)
    return tuple(names)


def _check_z3_proof_strength(
    manifest: Manifest, root: Path, registered_z3: set[str]
) -> list[str]:
    """Validate the Z3 proof-strength table covers every test exactly once."""
    errors: list[str] = []
    table = manifest.z3_proof_strength
    if not table:
        errors.append(
            "z3-proof-strength: missing [z3_proof_strength] classification table"
        )
        return errors
    classified: dict[str, str] = {}
    for strength in Z3_STRENGTHS:
        for name in table.get(strength, ()):
            if name in classified:
                errors.append(
                    f"z3-proof-strength: duplicate classification for {name} "
                    f"({classified[name]} and {strength})"
                )
                continue
            classified[name] = strength
            if name not in registered_z3:
                errors.append(f"z3-proof-strength: unknown Z3 test '{name}'")
    for name in sorted(set(z3_test_names(root)) - set(classified)):
        errors.append(f"z3-proof-strength: missing classification for '{name}'")
    mapped = {proof for component in manifest.components for proof in component.z3}
    for name, strength in classified.items():
        if strength == "code_linked" and name not in mapped:
            errors.append(
                f"z3-proof-strength: code_linked proof '{name}' must be mapped "
                "to a component's z3 list"
            )
    errors.extend(_check_z3_summary_total(root))
    return errors


def _check_z3_summary_total(root: Path) -> list[str]:
    """Keep the printed non-summary total aligned with the source inventory."""
    text = _read(root / Z3_REL) or ""
    if "z3_verified_properties_summary" not in text:
        return []
    match = re.search(r"Total:\s*(\d+)\s+non-summary Z3 tests", text)
    if match is None:
        return [
            "z3-proof-strength: z3_verified_properties_summary is missing its "
            "'Total: <n> non-summary Z3 tests' line"
        ]
    tests = z3_test_names(root)
    expected = sum(1 for name in tests if "summary" not in name)
    actual = int(match.group(1))
    if actual != expected:
        return [
            f"z3-proof-strength: summary says {actual} non-summary Z3 tests, "
            f"the file has {expected}"
        ]
    return []


def check_manifest(manifest: Manifest, root: Path, today: dt.date | None = None) -> Report:
    """Validate *manifest* against the tree rooted at *root*."""
    today = today or dt.date.today()
    errors: list[str] = []
    warnings: list[str] = []
    tla, kani, z3 = registrations(root)
    kani_index = kani_proof_index(root)
    z3_index = z3_proof_index(root)
    test_idx = test_index(root)
    symbol_cache: dict[Path, str | None] = {}
    if not tla:
        errors.append(f"cannot read registered TLA checks from {VERIFY_TLA_REL}")
    if not kani:
        errors.append(f"cannot read registered Kani harnesses from {VERIFY_KANI_REL}")

    seen: set[str] = set()
    for component in manifest.components:
        cid = component.component_id
        if cid in seen:
            errors.append(f"{cid}: duplicate component id")
        seen.add(cid)
        if not is_member(component.status, STATUSES):
            errors.append(f"{cid}: status '{component.status}' is not one of {sorted(STATUSES)}")
        if is_member(component.status, {"modeled", "bounded"}) and not (
            component.specs or component.kani or component.z3 or component.tests
        ):
            errors.append(f"{cid}: status '{component.status}' requires a mapped verification artifact")
        if component.last_reviewed > today:
            errors.append(f"{cid}: last_reviewed {component.last_reviewed} is in the future")
        if not component.paths:
            errors.append(f"{cid}: at least one production path is required")
        for path_text in component.paths:
            if not (root / path_text).is_file():
                errors.append(f"{cid}: mapped path does not exist: {path_text}")
        for symbol in component.symbols:
            ok, message = _symbol_state(root, symbol, symbol_cache)
            if not ok:
                errors.append(f"{cid}: {message}")
            elif message:
                warnings.append(f"{cid}: {message}")
        for spec in component.specs:
            if not (root / spec).is_file():
                errors.append(f"{cid}: TLA spec does not exist: {spec}")
        for check in tla_checks(component):
            if check not in tla and not any(_covers(registered, check) for registered in tla):
                errors.append(f"{cid}: TLA check '{check}' is not registered in {VERIFY_TLA_REL}")
        for proof in component.kani:
            if proof not in kani:
                errors.append(f"{cid}: Kani harness '{proof}' is not registered in {VERIFY_KANI_REL}")
            kani_locations = kani_index.get(proof, ())
            if not kani_locations:
                errors.append(
                    f"{cid}: Kani harness '{proof}' has no #[kani::proof] definition "
                    "under src/ or tests/"
                )
            elif len(kani_locations) > 1:
                kani_paths = ", ".join(
                    location.relative_to(root).as_posix()
                    for location, _module in kani_locations
                )
                errors.append(
                    f"{cid}: Kani harness '{proof}' is defined in multiple files: {kani_paths}"
                )
        for proof in component.z3:
            if proof not in z3:
                errors.append(f"{cid}: Z3 proof '{proof}' is not defined in {Z3_REL}")
            elif proof not in z3_index:
                errors.append(
                    f"{cid}: Z3 proof '{proof}' has no top-level definition in {Z3_REL}"
                )
        for test in component.tests:
            test_paths = test_idx.get(test, ())
            if not test_paths:
                errors.append(f"{cid}: Rust test '{test}' has no #[test] definition under src/ or tests/")
            elif len(test_paths) > 1:
                test_locations = ", ".join(
                    path.relative_to(root).as_posix() for path in test_paths
                )
                errors.append(
                    f"{cid}: Rust test '{test}' is defined in multiple files: {test_locations}"
                )
        residual_ids: set[str] = set()
        for residual in component.residuals:
            if residual.residual_id in residual_ids:
                errors.append(f"{cid}: duplicate residual id '{residual.residual_id}'")
            residual_ids.add(residual.residual_id)
            if residual.review_by < today:
                errors.append(f"{cid}: residual '{residual.residual_id}' review_by {residual.review_by} has expired")
    errors.extend(_check_z3_proof_strength(manifest, root, z3))
    for waiver in manifest.waivers:
        if waiver.component not in seen:
            errors.append(f"waiver: unknown component '{waiver.component}'")
        if waiver.expires < today:
            errors.append(f"waiver for '{waiver.component}' expired on {waiver.expires}")
        elif (
            waiver.issue is None
            and (waiver.expires - today).days <= WAIVER_TRIAGE_DAYS
        ):
            errors.append(
                f"waiver for '{waiver.component}' expires on {waiver.expires}, within "
                f"{WAIVER_TRIAGE_DAYS} days; replace it, or link a re-triage issue "
                "with `issue = <number>`"
            )
        if is_member(waiver.approver.lower(), {"todo", "tbd", "implementer"}):
            errors.append(f"waiver for '{waiver.component}' needs a named approver")
    errors.extend(_render_errors(manifest, root))
    return Report(errors, warnings)


def _extract(text: str) -> str:
    start = text.index(BEGIN)
    return text[start : text.index(END, start) + len(END)]


def _render_errors(manifest: Manifest, root: Path) -> list[str]:
    text = _read(root / DIVERGENCES_REL)
    if text is None:
        return [f"{DIVERGENCES_REL}: cannot read the generated alignment document"]
    if BEGIN not in text or END not in text or text.index(END) < text.index(BEGIN):
        return [f"{DIVERGENCES_REL}: generated alignment markers are missing or out of order"]
    if _extract(text) != render_block(manifest):
        return [f"{DIVERGENCES_REL}: generated alignment table is stale; run render"]
    return []


def _cell(value: str) -> str:
    return value.replace("|", "\\|").replace("\n", " ").strip()


def _model_cell(component: Component) -> str:
    parts: list[str] = []
    if component.specs:
        parts.append(", ".join(f"`{Path(spec).name}`" for spec in component.specs))
    if component.kani:
        parts.append(f"{len(component.kani)} Kani")
    if component.z3:
        parts.append(f"{len(component.z3)} Z3")
    if component.tests:
        suffix = "s" if len(component.tests) != 1 else ""
        parts.append(f"{len(component.tests)} Rust test{suffix}")
    return "; ".join(parts) if parts else "none"


def render_block(manifest: Manifest) -> str:
    """Render the generated alignment table."""
    lines = [
        BEGIN,
        "<!-- Generated by scripts/verification/model-impact.py render from "
        "docs/specs/verification-manifest.toml. Do not edit by hand. -->",
        "",
        "| Component | Status | Model / proof artifacts | Production paths | Residual risks |",
        "| --------- | ------ | ----------------------- | ---------------- | -------------- |",
    ]
    for component in manifest.components:
        residuals = (
            "; ".join(f"{item.residual_id} ({item.review_by})" for item in component.residuals)
            or "none"
        )
        lines.append(
            f"| `{_cell(component.component_id)}` | {_cell(component.status)} | "
            f"{_cell(_model_cell(component))} | "
            f"{_cell(', '.join(f'`{path}`' for path in component.paths))} | "
            f"{_cell(residuals)} |"
        )
    lines.append(END)
    return "\n".join(lines)


def write_render(manifest: Manifest, root: Path) -> bool:
    """Rewrite the generated block. Return True when the file changed."""
    path = root / DIVERGENCES_REL
    text = _read(path)
    if text is None:
        raise ManifestError(f"{path}: cannot read {DIVERGENCES_REL}")
    if BEGIN not in text or END not in text:
        raise ManifestError(f"{path}: generated alignment markers are missing")
    updated = text.replace(_extract(text), render_block(manifest))
    if updated == text:
        return False
    path.write_text(updated, encoding="utf-8")
    return True


def parse_git_diff(text: str) -> dict[str, FileDiff]:
    """Parse ``git diff -U0`` output into per-file changed lines."""
    raw: dict[str, list[Any]] = {}
    current: list[Any] | None = None
    old_path = ""
    old_line = 0
    new_line = 0
    in_hunk = False
    for line in text.splitlines():
        if line.startswith("diff --git "):
            current, in_hunk, old_path = None, False, ""
            continue
        if current is not None and line.startswith("@@"):
            match = re.match(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@", line)
            old_line = int(match.group(1)) if match else 0
            new_line = int(match.group(2)) if match else 0
            in_hunk = True
            continue
        if current is not None and in_hunk:
            if line.startswith("+"):
                current[0].add(new_line)
                current[2].append(line[1:])
                new_line += 1
            elif line.startswith("-"):
                current[1].add(old_line)
                current[3].append(line[1:])
                old_line += 1
            elif line.startswith(" "):
                old_line += 1
                new_line += 1
            continue
        if line.startswith("--- "):
            old = line[4:].strip()
            old_path = old[2:] if old.startswith("a/") else old
        elif line.startswith("+++ "):
            new = line[4:].strip()
            deleted = new == "/dev/null"
            path = old_path if deleted else (new[2:] if new.startswith("b/") else new)
            current = raw.setdefault(path, [set(), set(), [], [], False])
            current[4] = deleted
            in_hunk = False
    return {
        path: FileDiff(
            path,
            frozenset(lines),
            frozenset(old_lines),
            tuple(added),
            tuple(removed),
            bool(deleted),
        )
        for path, (lines, old_lines, added, removed, deleted) in raw.items()
    }


def _git(root: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(root), *args], capture_output=True, text=True, check=False
    )
    if result.returncode != 0:
        raise GitError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result.stdout


_PREFIX_CACHE: dict[str, str] = {}


def _git_prefix(root: Path) -> str:
    """Return the repository-relative prefix of *root* (with a trailing slash).

    Git reports ``diff --name-only`` paths from the repository root while
    ``ls-files`` reports them from the invocation directory. Resolving the
    prefix once lets the impact query normalize both to the manifest's root.
    """
    key = str(root.resolve())
    if not is_member(key, _PREFIX_CACHE):
        _PREFIX_CACHE[key] = _git(root, "rev-parse", "--show-prefix").strip()
    return _PREFIX_CACHE[key]


def _relative_to_root(path_text: str, prefix: str) -> str | None:
    """Strip the repository prefix from a repo-root-relative path."""
    if not prefix:
        return path_text
    if path_text.startswith(prefix):
        return path_text[len(prefix) :]
    return None


def _path_exists_at_base(root: Path, base: str, path_text: str) -> bool:
    """Return whether *path_text* exists in *base*.

    ``git ls-tree`` fails when *base* is not a revision, so a bad base or a
    broken repository propagates instead of masquerading as an absent file.
    """
    try:
        listing = _git(root, "ls-tree", "--name-only", base, "--", f":(literal){path_text}")
    except GitError as error:
        raise GitError(f"cannot inspect {path_text} at {base}: {error}") from error
    return bool(listing.strip())


def _base_text(
    root: Path, base: str, path_text: str, cache: dict[str, str | None]
) -> str | None:
    """Return the file content at *base*, or None when it did not exist."""
    if path_text not in cache:
        if not _path_exists_at_base(root, base, path_text):
            cache[path_text] = None
        else:
            try:
                # ``rev:./path`` is resolved from the invocation directory, so
                # a ``--root`` below the repository top still reads the file.
                cache[path_text] = _git(root, "show", f"{base}:./{path_text}")
            except GitError as error:
                raise GitError(f"cannot read {path_text} at {base}: {error}") from error
    return cache[path_text]


def _file_substance_updated(
    root: Path,
    base: str,
    path_text: str,
    language: str,
    cache: dict[str, str | None],
) -> bool:
    """Return True when *path_text* gained non-comment, non-whitespace content."""
    current = _read(root / path_text)
    if current is None:
        return False
    base_text = _base_text(root, base, path_text, cache)
    if base_text is None:
        return _normalized_substance(current, language) != ((), ())
    return _normalized_substance(current, language) != _normalized_substance(base_text, language)


def _fn_substance(
    text: str,
    name: str,
    module_path: tuple[str, ...] | None = None,
    attribute: re.Pattern[str] | None = None,
    *,
    test_cfg: bool = False,
) -> tuple[tuple[str, ...], tuple[str, ...]] | None:
    span = _fn_range_text(text, name, module_path, attribute, test_cfg=test_cfg)
    if span is None:
        return None
    lines = text.split("\n")
    start_line = span[0] - 1
    structure = _strip_structure(text, "rust")
    line_start = sum(len(line) + 1 for line in lines[:start_line])
    line_structure = structure.split("\n")[start_line]
    fn_match = re.search(rf"\bfn\s+{re.escape(name)}\b", line_structure)
    if fn_match is None:
        return None
    start = line_start + fn_match.start()
    brace = structure.find("{", start)
    if brace < 0:
        return None
    depth = 0
    end = brace
    while end < len(structure):
        if structure[end] == "{":
            depth += 1
        elif structure[end] == "}":
            depth -= 1
            if depth == 0:
                end += 1
                break
        end += 1
    return _normalized_substance(text[start:end], "rust")


def _fn_substance_updated(
    root: Path,
    base: str,
    path_text: str,
    name: str,
    cache: dict[str, str | None],
    module_path: tuple[str, ...] | None = None,
    attribute: re.Pattern[str] | None = None,
    *,
    test_cfg: bool = False,
) -> bool:
    """Return True when a mapped proof/test function gained substantive content."""
    current = _read(root / path_text)
    if current is None:
        return False
    current_body = _fn_substance(
        current, name, module_path, attribute, test_cfg=test_cfg
    )
    if current_body is None:
        return False
    base_text = _base_text(root, base, path_text, cache)
    if base_text is None:
        return True
    return (
        _fn_substance(base_text, name, module_path, attribute, test_cfg=test_cfg)
        != current_body
    )


def _span_from_line(lines: list[str], start: int) -> tuple[int, int]:
    depth = 0
    seen = False
    for end in range(start, len(lines)):
        depth += lines[end].count("{") - lines[end].count("}")
        seen = seen or "{" in lines[end]
        if seen and depth <= 0:
            return start + 1, end + 1
    return start + 1, len(lines)


def _fn_range_text(
    text: str,
    name: str,
    module_path: tuple[str, ...] | None = None,
    attribute: re.Pattern[str] | None = None,
    *,
    test_cfg: bool = False,
) -> tuple[int, int] | None:
    if module_path is None and attribute is None:
        lines = _strip_structure(text, "rust").split("\n")
        for start, line in enumerate(lines):
            if re.search(rf"\bfn\s+{re.escape(name)}\b", line):
                return _span_from_line(lines, start)
        return None
    entries, lines = _function_entries(text, test_cfg=test_cfg)
    for module, fn_name, entry_line, column in entries:
        if fn_name != name:
            continue
        if module_path is not None and module != tuple(module_path):
            continue
        if attribute is not None and not _has_attribute(
            lines, entry_line, attribute, column
        ):
            continue
        return _span_from_line(lines, entry_line - 1)
    return None


def _fn_range(path: Path, name: str) -> tuple[int, int] | None:
    return _fn_range_text(_read(path) or "", name)


_ITEM_RE = r"\b(struct|enum|union|trait|type|const|static)\s+(?:mut\s+)?{name}\b"
# Items whose span is a value: they end at their terminating `;`, past any
# block inside the initializer (`const X: usize = if c {{ 1 }} else {{ 2 }};`).
_VALUE_ITEMS = frozenset({"type", "const", "static"})


def _attribute_start(lines: list[str], start: int) -> int:
    """Return the first line of the outer attributes directly above *start*.

    Blank lines (comments are already blank) are skipped. A multi-line
    attribute is followed upward through its unmatched closing brackets, so a
    `#[cfg_attr(` head is found; a preceding item's array literal is not
    taken, because its first line does not start with `#[`.
    """
    first = start
    index = start - 1
    pending = 0
    while index >= 0:
        stripped = lines[index].strip()
        if not stripped and pending == 0:
            index -= 1
            continue
        pending += stripped.count("]") - stripped.count("[")
        if pending == 0 and stripped.startswith("#["):
            first = index
        elif pending <= 0:
            break
        index -= 1
    return first


def _item_end(
    lines: list[str], start: int, *, value: bool = False, column: int = 0
) -> int:
    """Return the last line of the item starting at *start*.

    Every item ends at its first top-level `;` (a unit or tuple struct, a
    `const`, a `type`). A braced item (a struct, enum, trait, or `impl`) also
    ends where its body closes; a *value* item does not, so a block in its
    initializer stays inside the span. Scanning starts at *column* of the
    first line, so an `impl` span can start at its body's opening brace.
    """
    depth = 0
    for end in range(start, len(lines)):
        for char in lines[end][column if end == start else 0 :]:
            if char in "{([":
                depth += 1
            elif char in "})]":
                depth -= 1
                if depth == 0 and char == "}" and not value:
                    return end
            elif char == ";" and depth == 0:
                return end
    return len(lines) - 1


def _item_range_text(text: str, name: str) -> tuple[int, int] | None:
    """Return the 1-based span of a type or constant item, with its attributes.

    Outer attributes are part of the span: a changed `derive` or `serde`
    attribute changes the item as much as a changed field does.
    """
    lines = _strip_structure(text, "rust").split("\n")
    pattern = re.compile(_ITEM_RE.format(name=re.escape(name)))
    matches: list[tuple[int, int, re.Match[str]]] = []
    depth = 0
    for start, line in enumerate(lines):
        match = pattern.search(line)
        if match:
            # The depth at the match itself, so a one-line
            # `trait T { type Name; }` is nested, not file-level.
            prefix = line[: match.start()]
            matches.append((depth + prefix.count("{") - prefix.count("}"), start, match))
        depth += line.count("{") - line.count("}")
    if not matches:
        return None
    # A file-level item wins over a nested one of the same name, such as a
    # trait's associated `type Name;` declared earlier.
    _, start, match = min(matches, key=lambda found: (found[0] != 0, found[1]))
    value = is_member(match.group(1), _VALUE_ITEMS)
    return (
        _attribute_start(lines, start) + 1,
        _item_end(lines, start, value=value, column=match.start()) + 1,
    )


_IMPL_START_RE = re.compile(r"^\s*(?:unsafe\s+)?impl\b")


def _impl_header(lines: list[str], start: int) -> tuple[str, int, int]:
    """Return an `impl` header on one line, and its body's `{` line and column.

    The body opens at the first `{` outside the header's generic arguments,
    parentheses, and braced const expressions. A `->` arrow is not a closing
    `>`.
    """
    parts: list[str] = []
    angle = paren = brace = 0
    for index in range(start, len(lines)):
        line = lines[index].replace("->", "  ")
        for column, char in enumerate(line):
            if char == "{":
                if angle <= 0 and paren == 0 and brace == 0:
                    parts.append(line[:column])
                    return " ".join(parts), index, column
                brace += 1
            elif char == "}":
                brace -= 1
            elif brace == 0 and char == "<":
                angle += 1
            elif brace == 0 and char == ">":
                angle -= 1
            elif char in "([":
                paren += 1
            elif char in ")]":
                paren -= 1
        parts.append(line)
    return " ".join(parts), len(lines) - 1, 0


def _impl_is_for(header: str, name: str) -> bool:
    """Return whether an `impl` header implements something for type *name*.

    The header may span lines. Its generics are skipped by bracket depth, a
    `where` clause is ignored, and the self type is the path after `for` in a
    trait implementation, or the first path in an inherent one.
    """
    rest = _IMPL_START_RE.sub("", re.split(r"\bwhere\b", header, maxsplit=1)[0], count=1)
    rest = rest.replace("->", "  ").lstrip()
    if rest.startswith("<"):
        depth = 0
        for index, char in enumerate(rest):
            depth += (char == "<") - (char == ">")
            if depth == 0:
                rest = rest[index + 1 :]
                break
        else:
            return False
    trait_and_self = re.split(r"\bfor\s+", rest, maxsplit=1)
    self_type = trait_and_self[-1]
    return (
        re.match(
            rf"\s*(?:&\s*(?:'\w+\s+)?(?:mut\s+)?)?(?:\w+::)*{re.escape(name)}\b",
            self_type,
        )
        is not None
    )


def _impl_ranges_text(text: str, name: str) -> list[tuple[int, int]]:
    """Return the 1-based spans of every `impl` block for type *name*."""
    lines = _strip_structure(text, "rust").split("\n")
    spans: list[tuple[int, int]] = []
    for start, line in enumerate(lines):
        if not _IMPL_START_RE.match(line):
            continue
        header, body_line, body_column = _impl_header(lines, start)
        if _impl_is_for(header, name):
            end = _item_end(lines, body_line, column=body_column)
            spans.append((_attribute_start(lines, start) + 1, end + 1))
    return spans


def _symbol_spans_text(text: str, name: str) -> tuple[tuple[int, int], ...]:
    """Return a mapped symbol's spans.

    A function maps to its own span. Otherwise the symbol is a type or
    constant item: its definition, with outer attributes, and every `impl`
    block for it in the file, so a changed `Default` or method counts too.
    """
    function = _fn_range_text(text, name)
    if function is not None:
        return (function,)
    item = _item_range_text(text, name)
    if item is None:
        return ()
    return (item, *_impl_ranges_text(text, name))


def _symbol_range_text(text: str, name: str) -> tuple[int, int] | None:
    """Return a mapped symbol's defining span: a function, or a type item."""
    spans = _symbol_spans_text(text, name)
    return spans[0] if spans else None


def _spans_hit(diff: FileDiff | None, spans: tuple[tuple[int, int], ...], old: bool) -> bool:
    hit = _range_hit_old if old else _range_hit
    return any(hit(diff, span) for span in spans)


def _spans_signature(
    text: str | None, spans: tuple[tuple[int, int], ...]
) -> tuple[tuple[str, tuple[str, ...]] | None, ...]:
    return tuple(_impact_signature(text, span) for span in spans)


def _range_hit(diff: FileDiff | None, span: tuple[int, int] | None) -> bool:
    return bool(diff and span and any(span[0] <= line <= span[1] for line in diff.new_lines))


def _range_hit_old(diff: FileDiff | None, span: tuple[int, int] | None) -> bool:
    return bool(diff and span and any(span[0] <= line <= span[1] for line in diff.old_lines))


@lru_cache(maxsize=8)
def _impact_structure(text: str) -> tuple[str, tuple[str, ...]]:
    """Return the file sanitized once, with literal markers, and its literals."""
    literals: list[str] = []
    structure = _sanitize(text, "rust", keep_strings=False, literals=literals)
    return structure, tuple(literals)


def _impact_signature(
    text: str | None, span: tuple[int, int] | None = None
) -> tuple[str, tuple[str, ...]] | None:
    """Return the comment-insensitive code of *text*, or of the lines in *span*.

    The whole file is sanitized before slicing, so a span that starts inside
    a literal or comment is read correctly. Runs of whitespace collapse to one
    space but are not removed, so `a && b` and `a & &b` stay distinct. A
    literal's own text is kept, so a changed string or char counts.
    """
    if text is None:
        return None
    structure, literals = _impact_structure(text)
    if span is None:
        return " ".join(structure.split()), literals
    lines = structure.split("\n")
    before = sum(line.count("\x01") for line in lines[: span[0] - 1])
    inside = "\n".join(lines[span[0] - 1 : span[1]])
    count = inside.count("\x01")
    return " ".join(inside.split()), literals[before : before + count]


def _definition_outside(
    diff: FileDiff,
    name: str,
    current_text: str | None,
    current_span: tuple[int, int] | None,
    base_text: str | None,
    base_span: tuple[int, int] | None,
) -> bool:
    """Return True when a changed line outside the span defines *name* in code."""
    pattern = re.compile(DEFINITION_RE.format(name=re.escape(name)))
    for text, span, changed in (
        (current_text, current_span, diff.new_lines),
        (base_text, base_span, diff.old_lines),
    ):
        if text is None:
            continue
        lines = _strip_structure(text, "rust").split("\n")
        for line in changed:
            if span is not None and span[0] <= line <= span[1]:
                continue
            if 1 <= line <= len(lines) and pattern.search(lines[line - 1]):
                return True
    return False


def _symbol_hits(
    root: Path,
    component: Component,
    changed: set[str],
    diffs: dict[str, FileDiff],
    base: str,
    base_cache: dict[str, str | None],
) -> list[str]:
    reasons: list[str] = []
    symbol_paths = {symbol.partition("::")[0] for symbol in component.symbols}
    for path_text in sorted(changed & (set(component.paths) | symbol_paths)):
        names = [
            symbol.partition("::")[2]
            for symbol in component.symbols
            if symbol.partition("::")[0] == path_text
        ]
        diff = diffs.get(path_text)
        if not names:
            # A whole-file mapping counts a change only when the file's code
            # changed: comment- and whitespace-only edits are not impact (#821).
            current_text = _read(root / path_text)
            if (
                diff is None
                or diff.deleted
                or current_text is None
                or _impact_signature(current_text)
                != _impact_signature(_base_text(root, base, path_text, base_cache))
            ):
                reasons.append(f"{path_text} (mapped path)")
            continue
        if diff is None:
            reasons.append(f"{path_text} (new or untracked)")
            continue
        if diff.deleted:
            reasons.append(f"{path_text} (deleted)")
            continue
        hit_names: list[str] = []
        current_text = _read(root / path_text)
        base_text = _base_text(root, base, path_text, base_cache)
        for name in names:
            current_spans = _symbol_spans_text(current_text or "", name)
            base_spans = _symbol_spans_text(base_text or "", name)
            # A hunk inside a span counts only when the symbol's code changed:
            # comment- and whitespace-only edits are not impact.
            if (
                _spans_hit(diff, current_spans, old=False)
                or _spans_hit(diff, base_spans, old=True)
            ) and _spans_signature(current_text, current_spans) != _spans_signature(
                base_text, base_spans
            ):
                hit_names.append(name)
            elif _definition_outside(
                diff,
                name,
                current_text,
                current_spans[0] if current_spans else None,
                base_text,
                base_spans[0] if base_spans else None,
            ):
                hit_names.append(name)
        if hit_names:
            reasons.append(f"{path_text} ({', '.join(hit_names)})")
        elif not any(_symbol_spans_text(current_text or "", name) for name in names):
            reasons.append(f"{path_text} (mapped path; symbol ranges not found)")
    return reasons


def _verification_updated(
    root: Path,
    component: Component,
    changed: set[str],
    kani_index: dict[str, tuple[tuple[Path, tuple[str, ...]], ...]],
    z3_index: dict[str, Path],
    test_idx: dict[str, tuple[Path, ...]],
    base: str,
    base_cache: dict[str, str | None],
) -> bool:
    for spec in component.specs:
        if spec in changed and _file_substance_updated(root, base, spec, "tla", base_cache):
            return True
    z3_rel = Z3_REL.as_posix()
    for proof in component.z3:
        if proof in z3_index and _fn_substance_updated(
            root, base, z3_rel, proof, base_cache, (), test_cfg=True
        ):
            return True
    for name in component.kani:
        locations = kani_index.get(name, ())
        if len(locations) != 1:
            continue
        location, module = locations[0]
        if _fn_substance_updated(
            root,
            base,
            location.relative_to(root).as_posix(),
            name,
            base_cache,
            module,
            KANI_ATTR_RE,
        ):
            return True
    for test in component.tests:
        matched = _find_test(test_idx, test)
        if matched is None:
            continue
        fqn, location = matched
        modules = fqn.split("::")
        name = modules.pop()
        # A file reached under several module names keeps every alias. Try each
        # matching alias longest-first: a nested alias can describe the same
        # fqn through a shorter alias's inline module, so the first alias that
        # locates the function wins.
        matching = sorted(
            (
                file_module
                for file_module in _test_module_paths(location, root)
                if tuple(modules[: len(file_module)]) == file_module
            ),
            key=len,
            reverse=True,
        )
        inline_candidates = [tuple(modules[len(file_module) :]) for file_module in matching]
        if not inline_candidates:
            inline_candidates = [tuple(modules)]
        for inline_modules in inline_candidates:
            if _fn_substance_updated(
                root,
                base,
                location.relative_to(root).as_posix(),
                name,
                base_cache,
                inline_modules,
                TEST_ATTR_RE,
                test_cfg=True,
            ):
                return True
    return False


def _commands(component: Component) -> tuple[str, ...]:
    commands = [f"./scripts/verification/verify-tla.sh {check}" for check in tla_checks(component)]
    commands.extend(f"cargo kani --harness {proof}" for proof in component.kani)
    if component.z3:
        commands.append("cargo test --features z3-verification --test verification z3")
    commands.extend(f"cargo nextest run {test.rsplit('::', 1)[-1]}" for test in component.tests)
    return tuple(commands)


def affected_components(
    manifest: Manifest, root: Path, base: str = "origin/main", today: dt.date | None = None
) -> ImpactReport:
    """Map the diff from *base* to components and detect missing updates."""
    today = today or dt.date.today()
    prefix = _git_prefix(root)
    changed: set[str] = set()
    for line in _git(root, "diff", "--name-only", "--no-color", base).splitlines():
        relative = _relative_to_root(line.strip(), prefix)
        if relative:
            changed.add(relative)
    changed.update(
        line.strip()
        for line in _git(root, "ls-files", "--others", "--exclude-standard").splitlines()
        if line.strip()
    )
    diffs: dict[str, FileDiff] = {}
    for path_text, diff in parse_git_diff(_git(root, "diff", "-U0", "--no-color", base)).items():
        relative = _relative_to_root(path_text, prefix)
        if relative is not None:
            diffs[relative] = diff._replace(path=relative)
    kani_index = kani_proof_index(root)
    z3_index = z3_proof_index(root)
    test_idx = test_index(root)
    base_cache: dict[str, str | None] = {}
    impacts: list[ComponentImpact] = []
    for component in manifest.components:
        reasons = _symbol_hits(root, component, changed, diffs, base, base_cache)
        if not reasons:
            continue
        waiver = next(
            (
                item
                for item in manifest.waivers
                if item.component == component.component_id and item.expires >= today
            ),
            None,
        )
        impacts.append(
            ComponentImpact(
                component,
                tuple(reasons),
                _commands(component),
                _verification_updated(
                    root,
                    component,
                    changed,
                    kani_index,
                    z3_index,
                    test_idx,
                    base,
                    base_cache,
                ),
                waiver,
            )
        )
    return ImpactReport(base, tuple(impacts))


def format_impact(report: ImpactReport) -> str:
    """Format an impact report for humans."""
    if not report.impacts:
        return f"No mapped verification impact (base {report.base})."
    lines = [f"Verification impact (base {report.base}):"]
    for impact in report.impacts:
        lines.append(f"  {impact.component.component_id} [{impact.component.status}]")
        lines.extend(f"    changed: {reason}" for reason in impact.reasons)
        if impact.verification_updated:
            lines.append("    verification update: present")
        elif impact.waiver is not None:
            lines.append(
                f"    verification update: waived by {impact.waiver.approver} "
                f"until {impact.waiver.expires} ({impact.waiver.reason})"
            )
        else:
            lines.append("    verification update: MISSING (update a model/proof or add a waiver)")
        if impact.commands:
            lines.append("    commands:")
            lines.extend(f"      {command}" for command in impact.commands)
        else:
            lines.append("    commands: none mapped")
    if report.drifted:
        lines.append(
            f"ERROR: {len(report.drifted)} component(s) changed without a model/proof "
            "update or active waiver."
        )
    return "\n".join(lines)


def _manifest_path(root: Path, argument: str | None) -> Path:
    return Path(argument) if argument else root / MANIFEST_REL


def _cmd_check(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    try:
        manifest = load_manifest(_manifest_path(root, args.manifest))
        report = check_manifest(manifest, root)
    except ManifestError as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1
    if args.json:
        print(json.dumps({"ok": report.ok, "errors": report.errors, "warnings": report.warnings}))
        return 0 if report.ok else 1
    for warning in report.warnings:
        print(f"WARNING: {warning}")
    for message in report.errors:
        print(f"ERROR: {message}", file=sys.stderr)
    if report.ok:
        artifacts = sum(
            len(component.specs)
            + len(component.kani)
            + len(component.z3)
            + len(component.tests)
            for component in manifest.components
        )
        print(
            f"model-impact check: OK ({len(manifest.components)} components, "
            f"{sum(len(component.symbols) for component in manifest.components)} symbols, "
            f"{artifacts} artifacts)"
        )
    return 0 if report.ok else 1


def _cmd_affected(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    try:
        report = affected_components(
            load_manifest(_manifest_path(root, args.manifest)), root, base=args.base
        )
    except (ManifestError, GitError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1
    if args.json:
        print(
            json.dumps(
                {
                    "base": report.base,
                    "components": [
                        {
                            "id": impact.component.component_id,
                            "status": impact.component.status,
                            "reasons": list(impact.reasons),
                            "commands": list(impact.commands),
                            "verification_updated": impact.verification_updated,
                            "waived": impact.waiver is not None,
                            "drifted": impact.drifted,
                        }
                        for impact in report.impacts
                    ],
                    "drifted": [impact.component.component_id for impact in report.drifted],
                }
            )
        )
    else:
        print(format_impact(report))
    return 1 if report.drifted and not args.advisory else 0


def _cmd_render(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    try:
        manifest = load_manifest(_manifest_path(root, args.manifest))
        if args.check:
            errors = _render_errors(manifest, root)
            for message in errors:
                print(f"ERROR: {message}", file=sys.stderr)
            if not errors:
                print("model-impact render: up to date")
            return 1 if errors else 0
        changed = write_render(manifest, root)
    except ManifestError as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1
    print(f"model-impact render: {'updated' if changed else 'already up to date'}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Validate and query the code-to-verification manifest.")
    sub = parser.add_subparsers(dest="command", required=True)
    check = sub.add_parser("check")
    check.add_argument("--root", default=str(ROOT))
    check.add_argument("--manifest")
    check.add_argument("--json", action="store_true")
    check.set_defaults(func=_cmd_check)
    affected = sub.add_parser("affected")
    affected.add_argument("--root", default=str(ROOT))
    affected.add_argument("--manifest")
    affected.add_argument("--base", default="origin/main")
    affected.add_argument("--advisory", action="store_true")
    affected.add_argument("--json", action="store_true")
    affected.set_defaults(func=_cmd_affected)
    render = sub.add_parser("render")
    render.add_argument("--root", default=str(ROOT))
    render.add_argument("--manifest")
    render.add_argument("--check", action="store_true")
    render.set_defaults(func=_cmd_render)
    return parser


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    args = build_parser().parse_args(argv)
    return cast(int, args.func(args))


if __name__ == "__main__":
    sys.exit(main())
