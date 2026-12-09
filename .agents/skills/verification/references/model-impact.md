# Model-Impact Gate and Proof Strength

This reference supports the `verification` skill. It explains the executable code-to-model link,
the drift taxonomy the gate enforces, and the proof-strength labels reviewers need.

## Why the gate exists

The repository has a strong TLA+/Kani/Z3 suite, but a zero-context session could not tell which
proofs a change affected. An audit of two weeks of production fixes found 27/29 `fix`/`perf`
commits touched a source file named in the TLA code-to-model table while only 3/29 changed a
`.tla` file. The mapping was prose, so missing model updates and stale scope claims were invisible
at review time.

The manifest and `scripts/verification/model-impact.py` replace the prose-only link with:

- **paths** -- production files a component owns;
- **symbols** -- `path::name` definitions used to map a hunk to a component;
- **specs** / **tla_checks** -- TLA+ files and the registered `verify-tla.sh` check names;
- **kani** / **z3** / **tests** -- executable artifacts that must exist and be registered;
- **status** -- `modeled`, `bounded`, `unmodeled`, or `stale`;
- **residuals** -- known scope gaps with an expiry date;
- **waivers** -- named, time-boxed approval to change mapped code without a model update.

## Commands

```bash
# Validate the manifest, registrations, artifact existence, residual dates, and table.
python3 scripts/verification/model-impact.py check

# Map a diff (default origin/main) to components and exact verification commands.
python3 scripts/verification/model-impact.py affected --base origin/main

# Print drift without failing (local exploration only; CI uses the failing form).
python3 scripts/verification/model-impact.py affected --base origin/main --advisory

# Regenerate or verify the generated table in docs/specs/spec-divergences.md.
python3 scripts/verification/model-impact.py render
python3 scripts/verification/model-impact.py render --check
```

`check` fails closed on a missing path, spec, Kani harness, Z3 proof, module-qualified Rust test,
unregistered TLA check, expired residual `review_by`, expired waiver, or a stale generated table.
A Rust test entry must match the test's full module path exactly; abbreviated or bare names fail,
except for library-root tests (in `src/lib.rs`), whose qualified name is the bare function name.
Cargo target roots are qualified by their crate identity: `src/main.rs` uses the package's default
binary name (or an explicit `[[bin]] name`), and `src/bin/tool.rs` and `src/bin/tool/main.rs` both
use `tool::...` (again honoring an explicit `[[bin]] name`). An integration target root
`tests/foo.rs` contributes bare test names (`test_name`); its child modules use their module path
without the target name. Same-named tests in different modules stay distinct, and a
name defined in more than one file fails `check` as ambiguous. A newly added spec counts only when it
has non-comment, non-whitespace content. A Kani harness name must have exactly one `#[kani::proof]`
definition; duplicates fail `check` with the defining paths. Symbol regex mismatches are advisory
because method-level Rust parsing is out of scope for the first pass. Git reads are normalized with
`git rev-parse --show-prefix`, so `--root` may point below the repository top; a missing base
revision or an unreadable path fails closed instead of being treated as a new file.

## Drift taxonomy

| Drift | Example | Gate behavior |
| --- | --- | --- |
| Missing artifact | Manifest names a deleted spec or test | `check` fails |
| Registration drift | New `#[kani::proof]` not in `verify-kani.sh` | `check` fails |
| Stale scope | `stale` component changed; no substantive spec/proof update | `affected` fails |
| Unmodeled change | `unmodeled` component changed; no update | `affected` fails |
| Symbol drift | Mapped `fn` code changed | `affected` fails unless a mapped spec/proof/test changed substantively |
| Comment-only mapped code | A mapped `fn` or whole-file path changed only in comments or whitespace | not an impact (#821) |
| Comment-only edit | Mapped code changed plus a spec or test changed only by comments | `affected` fails; comments and whitespace are not updates |
| Path-only drift | Changed file has no mapped symbol, and its code changed | `affected` fails (file-level fallback) |
| Waived change | Named approver + unexpired `expires` | `affected` passes, prints the waiver |
| Table drift | Manifest changed, generated block not rendered | `check` and `render --check` fail |

A comment- or whitespace-only edit to mapped code is not an impact. A hunk inside a mapped
function's lines, or anywhere in a whole-file mapped path, counts only when that code differs from
the base once comments are blanked. The whole file is sanitized before the function's lines are
sliced, so a function that starts inside a literal or comment is read correctly. Runs of whitespace
collapse to one space but are not removed, so `a && b` and `a & &b` still differ. Literal content
and the `fn` line itself still count. A changed line outside the range that defines the mapped
name counts too. An unreadable whole-file path fails closed. Doc comments and attributes above the
`fn` line (`#[cfg]`, `#[inline]`) are outside the function's range.

A change to test code alone does not trigger a symbol-mapped component: the gate compares the
changed line numbers with the mapped function's line range. A file-level mapping with no symbols
is intentionally coarser and flags any code change to that file. Comment and whitespace edits to a
mapped spec or proof function do not satisfy the update requirement; the gate compares token and
literal signatures after stripping comments. Braces inside normal, raw, and C raw strings, char
literals, and nested comments do not truncate a mapped function's range. A mapped Kani harness is
located by its `#[kani::proof]` attribute; duplicate or unrelated same-named functions do not
count. Attribute-only edits outside a function body (for example `#[ignore]`) are not counted as
proof updates. The lexer-lite scanner associates attribute blocks directly above an item, including
multi-line blocks such as `#[should_panic(expected = ...)]` and `#[cfg_attr(...)]` and a block that
shares the `fn` line; a preceding item's attribute never leaks onto the next item. Macro invocation
and `macro_rules!` token trees are skipped, so macro-generated tests and proofs are not indexed.
Name-literal test macros use explicit `#[test]` wrappers so the index and the compiler see the same
names; `proptest!` remains outside the exact-name index.
Generated build trees under ignored paths are not scanned for tests.

A shared driver file can map the symbols that carry a component's behavior instead of the whole
file. For the five coordinated-drop components, `src/sessions/p2p_session.rs` maps the functions
that start, feed, relay, or serve a drop (the entry points, the relay-budget boundary, the
confirmation hold, the backfill decoder, the hot-join voter check, the event queue, and the trace
recorder), so a `drive_frame` edit does not trigger a drop model (#821).
`test_every_drop_relevant_p2p_session_function_is_mapped` treats a function in that file as
drop-relevant when it names an identifier containing `coordinated_drop` or `CoordinatedDrop`, calls
or references a function the drop modules define, or is named by any identifier in drop-module code
(a call, a path, or a bare function item). Matching is by name, and calls through a sibling module
such as `lifecycle.rs` are not followed. Each drop-relevant definition must be the one a drop
component's symbol resolves to (the gate takes the first definition of a name), or the test's
allowlist must give a reason. A second definition of a mapped name, such as the `Session` trait
forwarder of `poll_remote_clients`, must stay the exact forward that the test records.
`drive_frame`, the struct fields, and `new()` stay unmapped; the coordinated-barrier residual
`p2p-session-driver` records that gap. double-failure-relay scopes the same file to
`poll_remote_clients` (it drives the floor round), `confirmed_frame` (the fold and its hold), and
`endpoint_is_reserved` (relay topology and floor code call it) (#879).
`test_every_relay_relevant_p2p_session_function_is_mapped` requires every function in that file that
calls or references a floor-round function of `lifecycle.rs` or `protocol/mod.rs` (selected by name:
floor, relay, prune, and the slot-bound functions), or is named in one, to be mapped at the
definition the gate resolves; it has no state-name check like the drop test's. `drive_frame` is not
mapped. `test_drive_frame_resets_the_floor_round_before_reading_the_fold` instead requires it to
call `reset_floor_round_on_prune()` as a top-level statement after the poll and the
propagated-disconnect fold, both of which must also run unconditionally at the top level (#926),
with no early exit before it, and before it reads the confirmation fold.

## Proof-strength levels

Every proof or model claim must be labeled; do not present a model check as a code proof.

| Level | Meaning | Evidence required |
| --- | --- | --- |
| `code_linked` | Proves the actual Rust guard/function | Kani on the production function, or a differential test that fails on a targeted mutation |
| `model_only` | Proves an abstract model of the algorithm | Label it; state the refinement gap to production |
| `bounded` | Proves a small configuration only | State the bound and the scope argument for larger inputs |
| `witness_only` | Demonstrates reachability/non-vacuity | Show the witness; do not count it as a safety proof |
| `tautology` | Restates its premise or the implementation | Retire it or convert it to a mutation-checked test |

Rules:

1. **Verify what executes.** A proof over a copied or re-implemented predicate is `model_only`.
   Extract the pure kernel and prove the real function, or record the gap in `residuals`.
2. **Every new proof needs a control.** Add a RED mutation (remove the guard, flip the condition)
   or a non-vacuity witness. A proof that stays green under the mutation is not evidence.
3. **No overclaim.** Remove words like "always", "terminal", or "without a new model" unless the
   model actually covers the current production behavior.
4. **Keep the summary honest.** Counts and labels in the PR body and docs must match the artifacts.

## Z3 proof-strength classification

`docs/specs/verification-manifest.toml` has a `[z3_proof_strength]` table that classifies every
`z3_*` test in `tests/verification/z3.rs` as `code_linked`, `model_only`, `witness_only`, or
`tautology`. A new test is not complete until it has a row. `model-impact.py check` fails on an
unclassified or unknown test, a duplicate entry, an invalid strength, or a `code_linked` entry that
is not mapped to a component's `z3` list. Agent preflight and the CI verification PR job run the
check. The table records the review decision; it does not decide whether the label is right.

## Status semantics

- `modeled` -- the listed model/proofs cover the mapped behavior; a change needs an update.
- `bounded` -- the model covers a stated bound; a change at production scale needs an update.
- `unmodeled` -- no model/proof exists yet; a change needs a mapped spec/proof/test update or a waiver.
- `stale` -- a model exists but predates current behavior; a change needs the model update, a
  mapped spec/proof/test update, or a waiver.

The gate accepts a substantive mapped spec/proof/test edit or an active waiver; comment-only and
whitespace-only edits do not count. Status is a review signal that decides what the reviewer should
demand, not a separate enforcement branch. `unmodeled` and
`stale` are deliberate debt markers, not passing grades. The residual `review_by` date forces
re-triage; an expired date fails `check`.

## Waivers

A waiver is an explicit, reviewable exception, not a bypass:

```toml
[[waiver]]
component = "checksum-basis"
reason = "wire-only refactor; no semantic change to the basis token"
approver = "named-maintainer"
expires = "2026-12-15"
```

- The approver must be a named maintainer or coordinator other than the implementer.
- Record the approval in the tracked PR or issue; the manifest entry is not the approval.
- Keep the expiry short. An expired waiver no longer suppresses drift and `check` fails.
- Within 14 days of `expires`, `check` fails unless the waiver links a re-triage issue with
  `issue = <number>`, so an expiry that would fail every PR is visible two weeks ahead (#879).
- Prefer updating the model/proof or narrowing the mapping over adding a waiver.

## Wiring

- PR template: `Verification Impact` (`none` / `updated: <spec>` / `waived: <reason + approver>`)
  and the RED-mutation/non-vacuity checkbox.
- Task card: `## Model Impact` records the components and the proof control.
- Agent preflight runs `model-impact.py check` when `src/` or `specs/` changes.
- CI verification runs `check`, `render --check`, and `affected --base <PR base>` in the fast
  `pull_request` job; the full TLA/Kani suite stays on merge queue, main, and the nightly schedule.
