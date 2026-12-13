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
#983, #984, #985, #989, #1002 and #1003 landed that day (#903 comment 7668763974). The operator's prompt that day approves
working this list in order; a P0/P1 fix still needs its red test or benchmark first.

1. #1022 P2 (suspected correctness, membership): a survivor still on a two-member epoch can
   remove a peer alone while an N-peer rejoin commits, so two certificates with disjoint quorums
   could each remove the other. Exit: a red test, then a fix or a recorded not-a-bug.
2. #986 P2 (measured, speed): after the settled disconnect fold, a post-drop survivor's
   `advance_frame` is still about 7% above a healthy mesh at N=16 (101k vs 94.5k Ir). Left: each caller
   re-runs the relay gate's settle check (about seven per frame), and a poll drops its cached
   confirmation fold whenever any drop is committed. Exit: `post_drop_mesh/N=16` within 5% of
   `survivor_mesh/N=15` in Ir.
3. P3 follow-ups: #993 (scope the removal-quorum docs to three or more members), #990 (PCT row
   vacuity), #992 (Kani 0.68 const assert), #987 (preflight changelog budget), #1016 (restage
   the live floor-round simulation rows).
