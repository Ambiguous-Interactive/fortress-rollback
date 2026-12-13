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

1. #986 P2 (measured, speed): a post-drop survivor's `advance_frame` is still 7.1% above a healthy
   mesh (101.3k vs 94.5k Ir, `post_drop_mesh/N=16` against `survivor_mesh/N=15`, on 17b6b500). The
   relay gate's settle check costs about 770 Ir per call, about seven calls a frame with polls
   included; the extra slot the comparison itself carries adds more. The poll cache is not material
   (#986 comment 7681122935). Left: reusing the settle verdict where no input can change between
   two calls saves at most about 1.5k Ir per advance, short of 5% on its own, and needs its own
   design and review because the gate guards `NoConfirmedDivergence`. Exit: within 5% in Ir, or a
   re-scoped bound recorded on #986.
2. P3 follow-ups: #990 (PCT row vacuity), #1016 (restage the live floor-round simulation rows),
   #1030 (the wire-endianness comment stripper mistakes lifetimes for char literals). Exit: each
   issue is closed by a merged PR whose test or check fails before the fix.
