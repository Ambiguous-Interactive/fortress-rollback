# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved work, in order. Up to three items per session, one PR each, 180-minute renewable lease,
> closed when all intended PRs are merged. Scope, evidence, red/green steps, and stop conditions live
> in each issue. Read `AGENTS.md` and the `session-loop`/`bug-hunt` skills first.

## In progress

_None._

## Future

Correctness and speed, interleaved by impact, ranked by the `bug-hunt` rubric. Suspected items go
red-first; perf items land with their benchmark.

- [ ] #1317 A lying player alone with the last inputs of a crashed player must not split a match of 4
  or more. Approved by the operator on 2026-12-30. Exit: the vote covers every input that was handed
  over, and the attack without an outage splits no match.
- [ ] #809 Measure mimalloc and jemalloc in tests and benchmarks only. Approved by the operator on
  2026-12-30. Exit: the issue holds the numbers against the system allocator, and the published crate
  gains no dependency.
