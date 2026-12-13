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

Refreshed 2026-12-13 from a four-lens pass (#903 comment 7667080449); #911, #979, #980, #981, #982,
#983, #984, #985 and #989 landed that day (#903 comment 7668763974). The operator's prompt that day approves
working this list in order; a P0/P1 fix still needs its red test or benchmark first.

1. #1003 (suspected P0 if reachable): the relay-topology gate's `running >= 2` condition fails
   `DoubleFailureRelay.tla` at N=4 on the legacy freeze path. Exit: an N=4 in-process repro decides
   reachability, then fix the gate or correct its soundness argument.
2. #995 P1 (measured, speed): the relay topology never disengages after a final drop (+76% Ir per
   frame at N=16 after #996). Blocked on #1003; the model must include the coordinated-drop
   certificate. Exit: `post_drop_mesh/N=16` within 5% of `survivor_mesh/N=15` in Ir; closes #986.
3. #933 P3: three advance error paths. Exit: the three named red tests pass.
4. #1002 P3: input-sized size hints bound element count, not bytes. Exit: no hint for input-sized
   containers, and the nested large-element blob allocates a few KiB.
5. P3 follow-ups: #993 (scope the removal-quorum docs to three or more members), #990 (PCT row
   vacuity), #992 (Kani 0.68 const assert), #987 (preflight changelog budget), #1000
   (empty-encoded sequence elements decode once per declared entry), #1004 (a fallback's Timeout
   abort is authoritative at the coordinator), #1006 (reserved-slot epoch timing during
   reactivation).
