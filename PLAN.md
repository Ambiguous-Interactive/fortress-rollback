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

- [ ] #968 (P1, reproduced): a joiner that dies right after the commit still wedges the survivors
  when the snapshot frame equals the slot's freeze frame. Design first, then red-first. Exit: a test
  with `S == f0` where the joiner dies right after `Running`, and every survivor emits
  `PeerDropped`, stays `Running`, and confirms past `F` with no `DesyncDetected`.

New items come from `bug-hunt` digests: a P0/P1 finding with a red test or benchmark is
auto-approved; anything else waits for the operator.
