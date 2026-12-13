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

Refreshed 2026-12-13 from a four-lens pass (#903 comment 7667080449); #911, #979, #980, #981 and #989
landed that day (#903 comment 7668763974). The operator's prompt that
day approves working this list in order; a P0/P1 fix still needs its red test or benchmark first.

1. #995 P1 (measured, speed): the relay topology never disengages after a final drop, so survivors
   run floor rounds forever (+76% Ir per frame at N=16 after #996). Model first: a multi-failure
   TLA+ check that the gate may disengage. Exit: `post_drop_mesh/N=16` within 5% of
   `survivor_mesh/N=15` in Ir; closes #986 (its per-slot fold walk landed in #996).
2. #982 P2: `FrameDecoder` reserves the declared payload on the prefix. Exit: capacity after a
   4-byte prefix is at most 4096 bytes; a 1 MiB frame in 1 KiB pieces still decodes.
3. #983 P2: `decode_bounded` absolute limit. Exit: an 8-byte `String` blob errs with at most 64 KiB
   allocated.
4. #984 P2: a silent non-coordinator halts the majority. Re-check against #991 first: the removal
   quorum and participant-loss rules changed. Exit: the N=5 red test certifies D, then E.
5. #985 P2: certificate corroboration counts roster slots. Exit: the removed target fails closed and
   acks within 1 s.
6. #933 P3: three advance error paths. Exit: the three named red tests pass.
7. P3 follow-ups: #993 (scope the removal-quorum docs to three or more members), #990 (PCT row
   vacuity), #992 (Kani 0.68 const assert), #987 (preflight changelog budget).
