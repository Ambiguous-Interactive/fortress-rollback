# Coordinated-drop trace contract

This directory documents the runtime-to-model refinement gate for the coordinated graceful drop
tracked by [#577](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/577). It pairs a
bounded runtime recorder and deterministic SimNet producer with
`specs/tla/CoordinatedDropTrace.tla` and `scripts/verification/verify-coordinated-drop-traces.py`.

## Producer

Run the complete gate with:

```bash
python3 scripts/verification/verify-coordinated-drop-traces.py
```

`verify-tla.sh CoordinatedDropTraceContract` and the full TLA suite run the same gate. The wrapper
generates the runtime trace into a temporary directory on every run, validates its exact manifest,
renders the generated TLA trace module, and runs TLC. Before producing anything, it rejects a
missing, empty, truncated, corrupt, or non-tool `--jar` with one `error:` line that names the path;
jar problems exit 1 here, while `verify-sync-handshake-traces.py` returns its historical exit 2 only
for a missing or empty jar. To inspect the producer alone:

```bash
FORTRESS_COORDINATED_DROP_TRACE_DIR=/tmp/coordinated-drop-traces \
  cargo test --features trace-validation --test simulation coordinated_drop_trace_validation \
  -- --nocapture
```

It builds four synchronized sessions over deterministic channels, advances four frames with
distinct inputs, then the three survivors call `remove_player` for the fourth slot. The test merges
each survivor's newly appended events after every poll, so the NDJSON preserves the deterministic
poll order. After all survivors observe `PeerDropped`, it keeps polling until each survivor clears
the committed attempt, so the merged trace carries the real `AttemptCleared` rows. It fails unless
every survivor observes `PeerDropped`, the merged trace contains a prepare admission, a locked
digest, a counted Ready, a commit, a frozen target fence, and a committed clear, the authority
observes a strict-majority Ready quorum, and no recorder overflows.

The emitted files are ephemeral. The gate must generate them fresh on every run; checked-in NDJSON
would let stale output stand in for current runtime behavior.

## Fail-closed input validation

Parsed NDJSON can put an array or object where the schema expects a scalar. Set and dict membership
hash the value first, so a raw `value in SOME_SET` raises `TypeError` out of the wrapper instead of
the single `error:` line this contract promises. Tuple membership hides the same defect because it
compares without hashing, so promoting `PHASES` or `PARTICIPANTS` from a tuple to a set must not
reopen it.

Every module-level set or dict membership over parsed input in this wrapper, the sync-handshake
sibling, and `scripts/verification/model-impact.py` goes through
`scripts/verification/json_contract.py:is_member`, which rejects unhashable JSON values before the
membership test. Function-local containers are not resolved by the meta-check; they only see values
that an earlier `require_int` or `isinstance` check already constrained to integers or strings, so
an unhashable document value cannot reach them.
`scripts/tests/test_verification_membership_guards.py` enforces the rule by walking the AST of each
verifier and reporting `path:line` for a raw membership over a set, frozenset, or dict, including
set operations such as `A - {"x"}`. Tuple membership stays allowed. The check resolves inline
literals and locally defined module-level containers; it does not resolve imported containers or
attribute access, so keep a schema set local to its verifier and reach it through a plain
module-level name.

## Projection

`CoordinatedDropTraceRecorder` takes one compact post-poll snapshot and derives ordered events from
the difference against the previous snapshot. It reserves its complete capacity before the session
starts and never allocates while the session runs. The projection is:

| Runtime observation | Serialized field | Normalization or known gap |
| ------------------- | ---------------- | -------------------------- |
| Attempt identity | `action.operation` | Coordinator, generation, sequence, target-set digest, participant-set digest, and terminal epoch are copied onto the prepare action; addresses and raw handle lists are not recorded |
| Attempt active | `state.active` | Whether the local session holds an attempt |
| Attempt phase | `state.phase` | `Inventory`, `Backfill`, `Ready`, and `Committed` are mapped directly; the fast `Inventory -> Ready` path for a two-survivor barrier is preserved |
| Local participant | `state.localParticipant` | Handle whose projection this row records |
| Effective authority | `state.authority` | Coordinator, or the acting fallback once adopted |
| Ready quorum | `state.quorum` | Strict majority of the pre-removal epoch (participants plus the target, #980), or the lone survivor of a two-member epoch; fixed at admission |
| Participant count | `state.participantCount` | Size of the operation's participant set |
| Target count | `state.targetCount` | Multi-handle target endpoints collapse to one canonical target |
| Selected cut | `state.cut`, `action.cut` | Exact frame selected by the barrier; `CutSelected` carries the same value |
| Locked digest | `state.digest`, `action.digest` | Exact `u64` computed over retained target inputs at the cut; `DigestLocked` carries the same value |
| Counted Ready reporters | `state.counted`, `action.cut`, `action.digest` | Reporter flags stay in state; the transcript's cut and digest are carried by the `ReadyCounted` action that recorded the transition |
| Provisional Ready reporters | `state.provisional`, `action.cut`, `action.digest` | Reporter flags stay in state; the held transcript's cut and digest are carried by the `ReadyProvisional` action |
| Installed backfill | `action.installed` | Monotone count on `BackfillInstalled`; chunk bytes, donor identity, and receipt vectors stay outside the model |
| Applied commit | `state.committed`, `action.cut`, `action.digest` | Local apply flag stays in state; `CommitApplied` carries the cut and digest; a target acknowledgement is not a survivor count |
| Frozen targets | `state.frozen`, `action.cut` | Fence flags stay in state; `TargetFrozen` carries the committed cut |
| Attempt clear | `action.kind` = `AttemptCleared` | Resets the clearing session's attempt-local projection (including an applied commit and counted/provisional evidence); committed target fences survive |

### Serialized state keys

Every row's `state` object contains exactly these keys. `load_trace` rejects a row whose key set
differs from the wrapper's `STATE_KEYS`, so this list is the serialized schema, not the complete
recorder projection:

```text
active
phase
localParticipant
authority
quorum
participantCount
targetCount
cut
digest
counted
provisional
committed
frozen
```

### Recorder-only fields

The recorder computes these fields from its post-poll snapshot, but the NDJSON `state` object does
not repeat them. Each is already carried by the action that produced the transition, so copying it
into every later state row would duplicate the evidence and let the two copies drift:

```text
operation
countedCut
countedDigest
provisionalCut
provisionalDigest
backfillInstalled
frozenCut
```

- `operation` is carried by `PrepareAdmitted`/`PrepareRejected` action metadata; the wrapper
  validates it there.
- `countedCut`/`countedDigest` and `provisionalCut`/`provisionalDigest` are carried by the
  `ReadyCounted`/`ReadyProvisional` action that records the transition. The state arrays keep only
  the reporter flags.
- `backfillInstalled` is the monotone count carried by `BackfillInstalled.installed`.
- `frozenCut` is carried by `TargetFrozen.cut`; `state.frozen` only records whether the fence exists.
- `commitCut`/`commitDigest` are not recorder state at all: a local apply is `state.committed` plus
  `CommitApplied.cut`/`CommitApplied.digest`.

The normalizer consumes those action fields directly, so no documented observation is lost.

The recorder does not observe every wire delivery or every rejected peer artifact. The TLA+ trace
module reconstructs a single in-flight `Ready` message around an observed counted/provisional
transition, which keeps the model's ordered-pair network bounded. Commit quorum is never invented:
the authority's `Certify` is emitted only from the authority session's recorded Ready events, and a
participant `Accept` requires an already-observed authority certificate. A provisional reporter that
later counts is normalized to `PromoteProvisional`, not to a second delivery. A prepare rejection is
recorded explicitly when the session journals a superseded or terminal attempt. A committed attempt
later clears; the clear row is attributed by its producing session (the recorder resets
`localParticipant`), resets that session's attempt-local digest-gate slice, and keeps the
session-global frozen targets.

## Known gaps

- Backfill content, donor selection, and receipt gaps are `CoordinatedPeerDrop.tla` obligations; the
  trace records only whether the local session installed a chunk.
- The coordinator-to-acting-fallback transition remains `CoordinatorFailover.tla`; the trace records
  the effective authority handle but does not re-prove failover.
- Multi-handle target endpoints are collapsed to one canonical target count. Endpoint composition
  remains a Rust-level obligation.
- The gate checks one successful three-survivor operation through its committed clear. Backfill-forcing
  loss, failover, abort, and repeated operations are not yet derived from runtime traces; their model
  obligations remain `CoordinatedPeerDrop.tla`, `CoordinatorFailover.tla`, and the existing Rust
  tests.
- The trace gate reconstructs a single in-flight Ready message for each observed transition and does
  not model duplicate retransmissions. The merged trace preserves the simulator's poll order.

## Evidence

`python3 scripts/verification/verify-coordinated-drop-traces.py` accepts the merged runtime trace,
including each survivor's committed clear, rejects a derived non-authority-without-lock mutation
under `FIX_MODE = "AuthorityLocked"`, and accepts the same mutation under the pre-#530
`FIX_MODE = "ProvisionalCounts"` control. The control is the red check that proves the mutation has
teeth: the trace contract is not merely rejecting every mutation. It also rejects a derived clear
whose participant never applied the commit; `ClearAttempt` requires an applied commit, so removing
that precondition makes the control accept. The wrapper validates the trace state schema and each
action kind's required metadata before any projection indexes them, and reads non-UTF-8 input as a
trace error, so a malformed value fails closed with `TraceError` instead of a Python traceback. The
fail-closed wrapper unit tests run from
`scripts/tests/test_verify_coordinated_drop_traces.py` in the script test lane.
