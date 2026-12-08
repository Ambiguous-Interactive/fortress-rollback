# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved production queue (operator, 2026-12-08), tracked in #903, followed by the #889 tooling
> items. The proof-drift queue (#580, operator 2026-11-26) stays approved and is tracked in its
> issue. One item per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`bug-hunt` skills first.

## In progress

_None._

## Future

Production queue, approved by the operator on 2026-12-08: correctness and speed interleaved by
impact, ranked by the `bug-hunt` rubric, mirrored in #903. One PR each. Suspected items go red-first;
perf items land with their benchmark.

- [ ] #892 P0: desync detection resumes after a missed checksum frame. Exit: a Sparse,
  interval-1, 200-frame two-peer test compares checksums and detects a seeded divergence.
- [ ] #902 Bug-hunt runner and workflow (OpenAI, Mon/Wed/Fri), placed second by the operator. Exit: mocked tests pass and an
  `artifact_only` dispatch writes `hunt-result.json` without filing issues.
- [ ] #893 P1 speed: encode local input once per frame. Exit: `h16p_mesh` advance improves at
  N=8/16, an R>1 send allocation contract pins the lower count, wire goldens unchanged.
- [ ] #894 P1: legal asymmetric input delays never fail closed mid-session. Exit: the delay-0 vs
  max-delay red test passes, or the handshake rejects the pair with a typed error.
- [ ] #813 P1: N=16 lossy coordinated removal. Exit: the lossy N=16 simulation commits the
  certificate with one confirmed history, or its red result becomes the fix.
- [ ] #895 P2: replays keep checksums at input delay 2 or more. Exit: a delay-3 recording has
  `Some` checksums for most frames.
- [ ] #896 P2 speed: one confirmed-frame fold per live advance. Exit: `h16p_mesh` fold and advance
  rows improve; a differential test shows identical results.
- [ ] #897 P2: protocol RNG seed differs across restarts. Exit: the distinct-seed red test passes.
- [ ] #898 P2 speed: skip stale frames on receive. Exit: a new k>1 receive benchmark and contract
  show fewer allocations.
- [ ] #899 P2 speed: connect-status snapshot only for spectators. Exit: a tighter receive contract.
- [ ] #823/#826 P2: name the source of the measured-frame allocations. Exit: size and thread are
  recorded, and the fixture or production fix lands.
- [ ] #900 P2: a failed rollback leaves no partial state. Exit: the mid-replay failure red test
  passes.
- [ ] #901 P3 bundle, including #871 crate size, which needs an operator decision. Exit: each line
  is fixed or closed with a reason.

Tooling-time queue (#889), approved 2026-12-08 (session-6ea3a8e5); runs after the production
queue. Evidence, scope, and measurements live in #889; take items in order, one PR each.

- [ ] #889 item 3: switch pre-commit to prek; fixers run serially and read-only hooks in parallel.
  Exit: the median of 5 warm runs of the 7-file commit benchmark in #889 is at most 2.0s (now
  3.8s), `prek run --all-files` matches pre-commit, and a test pins the fixer priority invariant.
- [ ] #889 item 4: port `check-doc-claims.sh` to single-process Python. Exit: a differential
  test matches the bash findings, and the run drops from 11.2s to under 1s.
- [ ] #889 item 5: port `check-derive-bounds.sh` to Python. Exit: a differential test matches,
  and the run drops from 7.5s to under 1s.
- [ ] #889 item 6: port `check-shell-portability.sh` to Python. Exit: a differential test
  matches, and the run drops from 6.4s to under 1s.
