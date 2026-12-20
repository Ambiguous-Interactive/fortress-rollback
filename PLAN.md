# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved production queue (operator, 2026-12-08), tracked in #903. The proof-drift queue (#580,
> operator 2026-11-26) stays approved and is tracked in its issue. One item per session, one PR,
> 180-minute budget. Scope, evidence, red/green steps, and stop conditions live in each issue. Read
> `AGENTS.md` and the `session-loop`/`bug-hunt` skills first.

## In progress

- [ ] #1128 A synchronizing participant does not count as unresponsive in bare-quorum excusal. Claimed: session-20261220-1759 2026-12-20T17:59Z. Expires: 2026-12-20T20:59Z. Exit: a red test and a merged fix, or the issue closed as not planned with the negative result.

## Future

Production queue, approved by the operator on 2026-12-08: correctness and speed interleaved by
impact, ranked by the `bug-hunt` rubric, mirrored in #903. One PR each. Suspected items go red-first;
perf items land with their benchmark.

Refreshed 2026-12-13 from a four-lens pass (#903 comment 7667080449); #911, #979, #980, #981, #982,
#983, #984, #985, #989, #1002 and #1003 landed that day (#903 comment 7668763974). The operator's prompt that day approves
working this list in order; a P0/P1 fix still needs its red test or benchmark first.

Refreshed 2026-12-19: the operator approved #1094, #1095, #1128 and #1129 into this queue (#903
comment 7861833919). #1094 and #1095 were benchmarked below the 20% P1 bar and reclassified as P2;
the benchmark rows and prototypes are on #1095 (comment 7861831232). Ranked by P-level, then reach.

1. P3, suspected: #1128 (a synchronizing participant counts as unresponsive in bare-quorum excusal).
   Exit: a red test and a merged fix, or the issue closed as not planned with the negative result.
