# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved production queue (operator, 2026-12-08), tracked in #903. The proof-drift queue (#580,
> operator 2026-11-26) stays approved and is tracked in its issue. One item per session, one PR,
> 180-minute budget. Scope, evidence, red/green steps, and stop conditions live in each issue. Read
> `AGENTS.md` and the `session-loop`/`bug-hunt` skills first.

## In progress

_None._

## Future

Production queue, approved by the operator on 2026-12-08: correctness and speed interleaved by
impact, ranked by the `bug-hunt` rubric, mirrored in #903. One PR each. Suspected items go red-first;
perf items land with their benchmark.

- [ ] #947 P2 liveness (operator approved 2026-12-10, behind a version gate): a coordinated-drop
  survivor with no target history sends an empty receipt and installs the donor's real frame 0.
  Exit: the fail-closed test flips to a commit on both survivors, mixed-version peers still fail
  closed, and `CoordinatedPeerDrop.tla` models the empty receipt or its scope says why not.
- [ ] #912 P2 (operator approved 2026-12-10): the sync handshake carries `queue_length` behind a
  version gate and rejects a mismatch before the session runs. Exit: a mismatched pair fails the
  handshake with a clear error, and an older peer still fails closed mid-session as today.
- [ ] #901 P3 bundle. For #871 crate size, the operator decided on 2026-12-10 to exclude test and
  proof modules from the package. Exit: each line is fixed or closed with a reason.
- [ ] #908 P3 (operator approved 2026-12-10): on a re-run the bug-hunt runner pages through every
  digest, and it reports a missing or invalid verdict as not checked. Exit: the issue's two
  acceptance tests.
