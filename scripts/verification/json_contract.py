"""Shared membership guard for values parsed out of trace and manifest JSON.

A parsed JSON document may put an array or an object where the schema expects a
scalar. Set and dict membership hash the value first, so ``value in SOME_SET``
raises ``TypeError: unhashable type`` out of the wrapper instead of the
fail-closed ``error:`` line the contract promises. Tuple membership hides the
same bug because it compares without hashing, so a later "optimization" from a
tuple to a set silently reintroduces the traceback.

Route every set, frozenset, or dict membership over parsed input through
[`is_member`]. The guard rejects unhashable JSON values before the membership
test, so the container's type no longer decides whether the wrapper fails
closed. ``scripts/tests/test_verification_membership_guards.py`` enforces the
rule by walking the AST of every verifier script.
"""

# Scratch trigger check for #732: a wrapper-only change must start both lanes.

from __future__ import annotations

from collections.abc import Collection
from typing import Any


# JSON arrays and objects materialize as these types. A membership test over a
# set or dict hashes its left operand, and both are unhashable.
UNHASHABLE_JSON_VALUES = (dict, list)


def is_member(value: Any, allowed: Collection[Any]) -> bool:
    """Return whether ``value`` is a member of ``allowed`` without raising.

    Unhashable JSON values are never members. Any other ``TypeError`` from an
    exotic container is also treated as a non-match so the caller emits its
    normal diagnostics instead of a traceback.
    """
    if isinstance(value, UNHASHABLE_JSON_VALUES):
        return False
    try:
        return value in allowed
    except TypeError:
        return False
