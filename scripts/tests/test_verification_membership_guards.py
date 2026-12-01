#!/usr/bin/env python3
"""Enforce the type-guarded membership rule for verification parsers.

Parsed JSON can put an array or object where a scalar is expected. Set and dict
membership hash the value first, so a raw ``value in SOME_SET`` raises
``TypeError`` out of a verifier instead of the fail-closed ``error:`` line its
contract promises. Tuple membership hides the same defect because it compares
without hashing, so changing a tuple constant to a set can silently restore the
traceback.

The structural rule is: route every set, frozenset, or dict membership over
parsed input through ``json_contract.is_member``. This test walks the AST of
every script under ``scripts/verification`` and reports a raw membership over a
module-level set/dict constant (or an inline set/dict literal) as
``path:line``. Tuples and scalar constants stay allowed, so the check has no
false positives on the existing tuple-only comparisons.

Scope: module-level containers, which is where the trace/manifest schema
constants live. A container imported from another module or built inside a
function is not resolved here; keep schema constants at module scope so the
check can see them.
"""

from __future__ import annotations

import ast
import importlib.util
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).parent.parent.parent
VERIFICATION = ROOT / "scripts" / "verification"
GUARD_MODULE = VERIFICATION / "json_contract.py"

# Membership in these containers hashes the left operand.
HASH_CONTAINERS = {"set", "frozenset", "dict"}

_SPEC = importlib.util.spec_from_file_location("json_contract", GUARD_MODULE)
assert _SPEC is not None
assert _SPEC.loader is not None
json_contract = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = json_contract
_SPEC.loader.exec_module(json_contract)


def _container_kind(node: ast.AST, constants: dict[str, ast.AST]) -> str | None:
    """Return the hash-requiring container kind of ``node``, if any."""
    if isinstance(node, ast.Set):
        return "set"
    if isinstance(node, ast.Dict):
        return "dict"
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
        if node.func.id in HASH_CONTAINERS:
            return node.func.id
    if isinstance(node, ast.Name):
        assigned = constants.get(node.id)
        if assigned is not None:
            return _container_kind(assigned, constants)
    if isinstance(node, ast.BinOp) and isinstance(
        node.op, (ast.BitOr, ast.BitAnd, ast.BitXor, ast.Sub)
    ):
        # Set difference, union, intersection, and symmetric difference over
        # module constants stay hash-requiring. `PEER_MAPPED_VARIABLES =
        # INITIAL_VARIABLES - {"network"}` is the motivating schema constant.
        left = _container_kind(node.left, constants)
        right = _container_kind(node.right, constants)
        return left or right
    return None


def _module_constants(tree: ast.Module) -> dict[str, ast.AST]:
    """Collect simple module-level name bindings for container resolution."""
    constants: dict[str, ast.AST] = {}
    for node in tree.body:
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name):
                    constants[target.id] = node.value
        elif (
            isinstance(node, ast.AnnAssign)
            and isinstance(node.target, ast.Name)
            and node.value is not None
        ):
            constants[node.target.id] = node.value
    return constants


def raw_memberships(path: Path) -> list[str]:
    """Return ``path:line`` findings for raw set/dict membership in ``path``."""
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    constants = _module_constants(tree)
    findings: list[str] = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Compare):
            continue
        # A chained comparison has one left operand per operator pair:
        # `1 < value in SOME_SET` tests `value` against the set, not `1`.
        operands = [node.left, *node.comparators]
        for index, (operator, comparator) in enumerate(zip(node.ops, node.comparators, strict=False)):
            if not isinstance(operator, (ast.In, ast.NotIn)):
                continue
            # A constant left operand cannot be an unhashable JSON value.
            if isinstance(operands[index], ast.Constant):
                continue
            kind = _container_kind(comparator, constants)
            if kind is not None:
                findings.append(f"{path}:{node.lineno}: {ast.unparse(node)} [{kind}]")
    return findings


def verifier_scripts() -> list[Path]:
    """Every verification script except the guard module it routes through."""
    return sorted(path for path in VERIFICATION.glob("*.py") if path != GUARD_MODULE)


def test_verification_scripts_route_membership_through_the_guard() -> None:
    findings = [
        finding for path in verifier_scripts() for finding in raw_memberships(path)
    ]

    assert findings == [], "route set/dict membership through json_contract.is_member:\n" + "\n".join(
        findings
    )


def test_guard_module_is_not_checked_as_a_parser() -> None:
    assert GUARD_MODULE not in verifier_scripts()


def test_meta_check_reports_an_injected_unguarded_position(tmp_path: Path) -> None:
    fixture = tmp_path / "injected_parser.py"
    text = (
        "SOME_SET = {'a', 'b'}\n"
        "SOME_DICT = {'a': 1}\n"
        "FROZEN = frozenset({'a', 'b'})\n"
        "SAFE_TUPLE = ('a', 'b')\n"
        "DERIVED_SET = SOME_SET - {'a'}\n"
        "\n"
        "def validate(new_field, other):\n"
        "    if new_field not in SOME_SET:\n"
        "        return False\n"
        "    if other in SOME_DICT:\n"
        "        return False\n"
        "    if new_field not in FROZEN:\n"
        "        return False\n"
        "    if new_field not in {'x', 'y'}:\n"
        "        return False\n"
        "    if other not in DERIVED_SET:\n"
        "        return False\n"
        "    if 1 < new_field in SOME_SET:\n"
        "        return False\n"
        "    if None is not other in SOME_DICT:\n"
        "        return False\n"
        "    if new_field not in SAFE_TUPLE:\n"
        "        return False\n"
        "    if 3 not in {1, 2}:\n"
        "        return False\n"
        "    return True\n"
    )
    fixture.write_text(text, encoding="utf-8")
    lines = text.splitlines()

    def line_of(fragment: str) -> int:
        return next(
            index for index, line in enumerate(lines, start=1) if fragment in line
        )

    expected = [
        (line_of("new_field not in SOME_SET"), "new_field not in SOME_SET", "set"),
        (line_of("other in SOME_DICT"), "other in SOME_DICT", "dict"),
        (line_of("new_field not in FROZEN"), "new_field not in FROZEN", "frozenset"),
        (
            line_of("new_field not in {'x', 'y'}"),
            "new_field not in {'x', 'y'}",
            "set",
        ),
        (line_of("other not in DERIVED_SET"), "other not in DERIVED_SET", "set"),
        (
            line_of("1 < new_field in SOME_SET"),
            "1 < new_field in SOME_SET",
            "set",
        ),
        (
            line_of("None is not other in SOME_DICT"),
            "None is not other in SOME_DICT",
            "dict",
        ),
    ]

    assert raw_memberships(fixture) == [
        f"{fixture}:{line_number}: {expression} [{kind}]"
        for line_number, expression, kind in expected
    ]


def test_meta_check_accepts_tuple_and_helper_membership(tmp_path: Path) -> None:
    fixture = tmp_path / "guarded_parser.py"
    fixture.write_text(
        "from json_contract import is_member\n"
        "\n"
        "SAFE_TUPLE = ('a', 'b')\n"
        "SOME_SET = {'a', 'b'}\n"
        "\n"
        "def validate(value):\n"
        "    if not is_member(value, SOME_SET):\n"
        "        return False\n"
        "    if value not in SAFE_TUPLE:\n"
        "        return False\n"
        "    return True\n",
        encoding="utf-8",
    )

    assert raw_memberships(fixture) == []


@pytest.mark.parametrize(
    "value",
    ([], {}, {"nested": []}, ["nested"]),
    ids=["list", "object", "object-of-list", "list-of-object"],
)
def test_is_member_rejects_unhashable_json_values(value: object) -> None:
    assert json_contract.is_member(value, {"a", None, 1}) is False


def test_is_member_matches_hashable_scalars() -> None:
    assert json_contract.is_member("a", {"a", "b"}) is True
    assert json_contract.is_member("c", {"a", "b"}) is False
    assert json_contract.is_member(None, {None}) is True
    assert json_contract.is_member(2, {"2"}) is False
    assert json_contract.is_member([], {"a": 1}) is False
    assert json_contract.is_member("a", {"a": 1}) is True


def test_guard_survives_a_container_promoted_to_a_set() -> None:
    # A module constant promoted from a tuple to a set must not reintroduce the
    # TypeError the guard exists to prevent.
    assert json_contract.is_member([], set()) is False
    assert json_contract.is_member({}, frozenset()) is False
    assert json_contract.is_member("a", {"a"}) is True
