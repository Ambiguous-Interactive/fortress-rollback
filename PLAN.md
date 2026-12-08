# Fortress Rollback Plan

<!-- Claim format: - [ ] <outcome>. Claimed: <session> <ISO-8601>. Expires: <ISO-8601>. Exit: <criterion>. TTL <= 180 minutes. -->

> Approved proof-drift and verification-impact queue (operator, 2026-11-26). Tracking issue: #580.
> One issue per session, one PR, 180-minute budget. Scope, evidence, red/green steps, and stop
> conditions live in each issue. Read `AGENTS.md` and the `session-loop`/`verification` skills first.

## In progress

_None._

## Future

Tooling-time queue, approved by the operator on 2026-12-08 (session-6ea3a8e5). Evidence, scope,
and measurements live in #889; take items in order, one PR each.

- [ ] #889 item 2: mount only `cargo/registry` and `cargo/git`, so image-installed tools stop being
  hidden; warn when the image is stale. Exit: a rebuilt container resolves `rumdl lychee sccache sd
  hyperfine cargo-binstall` and the pinned Kani, and post-start warns after a Dockerfile edit.
- [ ] #889 item 3: switch pre-commit to prek; fixers run serially and read-only hooks in parallel.
  Exit: the median of 5 warm runs of the 7-file commit benchmark in #889 is at most 2.0s (now
  3.8s), `prek run --all-files` matches pre-commit, and a test pins the fixer priority invariant.
- [ ] #889 item 4: port `check-doc-claims.sh` to single-process Python. Exit: a differential
  test matches the bash findings, and the run drops from 11.2s to under 1s.
- [ ] #889 item 5: port `check-derive-bounds.sh` to Python. Exit: a differential test matches,
  and the run drops from 7.5s to under 1s.
- [ ] #889 item 6: port `check-shell-portability.sh` to Python. Exit: a differential test
  matches, and the run drops from 6.4s to under 1s.
