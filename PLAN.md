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

1. P1 speed: #1035 (coalesce the standalone InputAck that every received Input packet sends; -35%
   of a full frame over loopback UDP at N=16 in a scratch ablation). Exit: a full-frame bench at
   N=8/16 records the gain, and a stalled receiver still acks. It builds on the #1040 fix: before
   it, pre-ack batches from a nonzero first frame were dropped, so later acks stalled session start.
2. P2: #1034 (a deferred-prepare overflow halts the coordinator; fails closed), #1036 (O(R) clock
   reads per frame), #1037 (suspected: a 2-peer host with input delay may stream frozen values past
   `F` to spectators; P1 if a reproduction confirms it). Exit: each closed by a merged PR with a red
   test or counting witness, or #1037 closed with a passing reproduction.
3. P3 follow-ups: #990 (PCT row vacuity), #1016 (restage the live floor-round simulation rows).
   Exit: each issue is closed by a merged PR whose test or check fails before the fix.
