<!-- SYNC: This wiki page is generated from docs/release-automation.md. Edit docs source. -->

# Release Automation

Fortress Rollback uses one reviewed release state machine with two entry points: a weekly
zero-touch conductor and a manual recovery path. Both prepare and publish the same immutable
reviewed tree.

## Weekly flow

```text
Sunday 09:17 UTC / workflow_dispatch
        |
        v
  decide (read-only)
        | skip | prepare | resume | publish | blocked
        v
  release PR (GitHub App token)
        |
        v
  required checks: CI Gate + Verify prepared release state
        |
        v
  merge queue (exact head, solo release PR)
        |
        v
  dispatch publish.yml with the merged SHA
        |
        v
  tag checkpoint -> crates.io OIDC -> GitHub Release -> provenance attestation
```

The decision is derived from durable state: the latest annotated `vX.Y.Z` tag, `Cargo.toml`,
`CHANGELOG.md`, crates.io, GitHub Releases, and any open `release/vX.Y.Z` PR. It never relies on
labels or a previous workflow run's memory.

## Modes and kill switches

| Control | Values | Effect |
| --- | --- | --- |
| `RELEASE_AUTOMATION_MODE` repository variable | `shadow` (default), `prepare`, `full` | Scheduled runs validate only, open a PR only, or merge and publish |
| `RELEASE_AUTOMATION_ENABLED` repository variable | `true` (default), `false` | Stops the conductor before any write |
| `RELEASE_APP_LOGIN` repository variable | e.g. `fortress-release[bot]` | Required for `full`; verifies the release PR author |
| `workflow_dispatch` `mode` | `shadow`, `prepare`, `full` | Manual override for one run |
| `workflow_dispatch` `bump` | `auto`, `refresh`, `patch`, `minor`, `major` | Manual bump override |
| `workflow_dispatch` `dry_run` | boolean | Force preparation dry run |

A blocked decision fails the run with an annotation; `skip` is a green no-op. The run summary
records the decision, reason, previous/target version, PR, merged source, and publication result.

## Setup checklist

1. **Release GitHub App:** contents, pull requests, and actions write permissions. Store
   `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY` as repository secrets. Set
   `RELEASE_APP_LOGIN` to the App's bot login so the conductor verifies PR identity.
2. **`release` environment:** restrict deployments to `main`. Use required reviewers only during
   the supervised first release; remove them for zero-touch.
3. **crates.io trusted publishing:** add a GitHub publisher for this repository, workflow
   `release-weekly.yml` and workflow `publish.yml`, environment `release`. Remove the
   `CRATES_IO_TOKEN` secret after the first successful OIDC publication.
4. **Tag protection:** apply `.github/rulesets/release-tags.json` so `v*` tags cannot be updated,
   deleted, or non-fast-forwarded.
5. **Actions:** allow GitHub Actions to create and approve pull requests when the App token is not
   used, or keep the App path as the only writer. The App token is required so its PR triggers CI.

## Recovery

- **No notes:** add a curated `[Unreleased]` entry and let the next run prepare.
- **Malformed/verbose changelog:** run `python3 scripts/hooks/check-changelog-release-ready.py`,
  fix the entries, then rerun.
- **Release PR stale:** the conductor regenerates it from the current `main`; do not force-push a
  reviewed release branch by hand.
- **Checks failed:** leave the release PR open, fix `main` through a normal PR, then rerun the
  conductor. A stale PR is never force-merged.
- **Merged but publication failed:** run `Release - Publish Crate` with the merged version, or
  rerun the weekly conductor in `full` mode; the decision returns `publish` and reuses the
  checkpoint reconciliation.
- **Tag/crate mismatch:** publication fails closed on checksum or tag identity mismatch. Do not
  delete or rewrite a published tag; ship a corrective version.

## State-machine reference

| Action | Meaning |
| --- | --- |
| `skip` | Automation disabled, no user-facing notes, or already fully released |
| `prepare` | Target version needs a release PR, or an open PR is based on an older `main` |
| `resume` | Verified release PR is open on the current base and ready for checks |
| `publish` | The target/tag/crate/GitHub Release checkpoint is incomplete; dispatch publication |
| `blocked` | Version, changelog, tag, or PR identity is inconsistent; fail closed |

## Evidence and budgets

The release-ready gate measures `[Unreleased]` entries, words, and the longest entry. The current
budget is 24 entries, 1,500 words, and 280 characters per entry. Protocol protection comes from
`scripts/release/protocol_baseline.py`: the current protocol must equal the latest released
protocol or exactly one version above it. All unreleased protocol changes collapse into that one
successor.
