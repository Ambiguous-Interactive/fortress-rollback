#!/usr/bin/env python3
"""Pin the fast doc-claim scanners to the reference algorithms they replaced (#889).

The Rust masking lexer, function-match iterator, and protocol-claim prefilter
were rewritten for speed with exactly the same results. Each test here compares
the fast code with a small reference copy of the original character-by-character
algorithm on seeded random input built from the tokens that matter.
"""

from __future__ import annotations

import importlib.util
import random
import re
import sys
from pathlib import Path
from types import ModuleType

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]


def _load(relative: str, name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(name, REPO_ROOT / relative)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


SEMANTIC = _load("scripts/hooks/check-rust-semantic-claims.py", "semantic_claims_equivalence")
PROTOCOL = _load("scripts/docs/check-protocol-version-claims.py", "protocol_claims_equivalence")


def _reference_quoted_string_end(text: str, index: int) -> int:
    cursor = index + 1
    while cursor < len(text):
        if text[cursor] == "\\":
            cursor += 2
            continue
        if text[cursor] == '"':
            return cursor + 1
        cursor += 1
    return len(text)


def _reference_mask_non_code(text: str) -> str:
    """The original one-character-at-a-time masking loop."""
    chars = list(text)

    def blank(start: int, end: int) -> None:
        for index in range(start, min(end, len(chars))):
            if chars[index] != "\n":
                chars[index] = " "

    cursor = 0
    while cursor < len(text):
        raw_end = SEMANTIC.raw_string_end(text, cursor)
        if raw_end is not None:
            blank(cursor, raw_end)
            cursor = raw_end
            continue
        if text.startswith("//", cursor):
            end = text.find("\n", cursor)
            end = len(text) if end == -1 else end
            blank(cursor, end)
            cursor = end
            continue
        if text.startswith("/*", cursor):
            depth = 1
            inner = cursor + 2
            while inner < len(text) and depth > 0:
                if text.startswith("/*", inner):
                    depth += 1
                    inner += 2
                elif text.startswith("*/", inner):
                    depth -= 1
                    inner += 2
                else:
                    inner += 1
            blank(cursor, inner)
            cursor = inner
            continue
        if text.startswith('b"', cursor):
            end = _reference_quoted_string_end(text, cursor + 1)
            blank(cursor, end)
            cursor = end
            continue
        if text[cursor] == '"':
            end = _reference_quoted_string_end(text, cursor)
            blank(cursor, end)
            cursor = end
            continue
        if text[cursor] == "'":
            char_end = SEMANTIC.char_literal_end(text, cursor)
            if char_end is not None:
                blank(cursor, char_end)
                cursor = char_end
                continue
        cursor += 1
    return "".join(chars)


def _reference_find_matching_brace(masked: str, open_brace: int) -> int | None:
    depth = 0
    for cursor in range(open_brace, len(masked)):
        if masked[cursor] == "{":
            depth += 1
        elif masked[cursor] == "}":
            depth -= 1
            if depth == 0:
                return cursor
    return None


def _random_texts(seed: int, alphabet: list[str], count: int, max_tokens: int) -> list[str]:
    rng = random.Random(seed)  # noqa: S311 - seeded fuzz input, not security
    return [
        "".join(rng.choice(alphabet) for _ in range(rng.randint(0, max_tokens)))
        for _ in range(count)
    ]


RUST_TOKENS = ["r", "b", "#", '"', "'", "/", "*", "\\", "a", "\n", " ", "{", "}", "x"]


def test_mask_non_code_matches_the_reference_lexer() -> None:
    for text in _random_texts(889, RUST_TOKENS, 6000, 18):
        assert SEMANTIC.mask_non_code(text) == _reference_mask_non_code(text), repr(text)


def test_quoted_string_end_matches_the_reference_scan() -> None:
    for text in _random_texts(890, RUST_TOKENS, 3000, 16):
        for index, char in enumerate(text):
            if char == '"':
                expected = _reference_quoted_string_end(text, index)
                assert SEMANTIC.quoted_string_end(text, index) == expected, (text, index)


def test_find_matching_brace_matches_the_reference_scan() -> None:
    for text in _random_texts(891, ["{", "}", "a", "\n"], 3000, 16):
        for index, char in enumerate(text):
            if char == "{":
                expected = _reference_find_matching_brace(text, index)
                assert SEMANTIC.find_matching_brace(text, index) == expected, (text, index)


# A candidate rejected for its word boundary can contain a real match inside
# its generic parameters, which `finditer` still finds.
FN_EDGE_CASES = ["xfn f<a fn x<b>>(", "_fn f<fn g<T>>(", "fn a(fn b(", "xfn fn(", "éfn x(", "fn\nx<>(" ]


def test_iter_fn_matches_matches_finditer() -> None:
    tokens = ["fn", " ", "x", "_", "(", "<", ">", "{", ";", "\n", "é", "fnfn", "1", " fn "]
    for text in FN_EDGE_CASES + _random_texts(892, tokens, 6000, 12):
        fast = [(m.span(), m.groups()) for m in SEMANTIC.iter_fn_matches(text)]
        reference = [(m.span(), m.groups()) for m in SEMANTIC.FN_RE.finditer(text)]
        assert fast == reference, repr(text)


def test_line_start_offsets_match_newline_positions() -> None:
    for text in _random_texts(893, ["a", "\n", "\r", " "], 2000, 12):
        expected = [0] + [match.end() for match in re.finditer("\n", text)]
        assert SEMANTIC.line_start_offsets(text) == expected, repr(text)


CLAIM_PHRASES = [
    "Each protocol-v2 sync request and reply",
    "Protocol-v1 framing rejects",
    "V1 accepts exactly version 2",
    "The v1 handshake compares",
    "version: u8<br/>(exactly 1)",
    "protocol-v1 bytes",
]


def test_protocol_claim_prefilter_never_skips_a_claim(monkeypatch: pytest.MonkeyPatch) -> None:
    """Wrapping a claim across lines at any space must not hide it from the prefilter."""
    texts = []
    for phrase in CLAIM_PHRASES:
        words = phrase.split(" ")
        for split in range(len(words) + 1):
            for separator in ("\n", "  \n  ", " ", "\t\n"):
                body = " ".join(words[:split]) + separator + " ".join(words[split:])
                texts.append(f"Intro.\n\n{body}\n\nOther v9 text.\n")
    paths = ("docs/architecture.md", "docs/other.md")

    filtered = [PROTOCOL.find_claims(text, 3, path) for text in texts for path in paths]
    monkeypatch.setattr(PROTOCOL, "_CLAIM_PREFILTER", re.compile(""))
    unfiltered = [PROTOCOL.find_claims(text, 3, path) for text in texts for path in paths]

    assert filtered == unfiltered
    assert sum(len(claims) for claims in unfiltered) > len(texts)
