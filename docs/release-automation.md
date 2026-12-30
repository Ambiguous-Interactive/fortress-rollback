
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
  release PR (GitHub App token; normal PR CI runs automatically)
        |
        v
  required workflows: CI Gate + Verify prepared release state
        |
        v
  merge queue (exact head, solo release PR)
        |
        v
  dispatch publish.yml with the merged SHA
        |
        v
  tag checkpoint -> crates.io token -> GitHub Release -> provenance attestation
```

The decision is derived from durable state: the latest annotated `vX.Y.Z` tag, `Cargo.toml`,
`CHANGELOG.md`, crates.io, GitHub Releases, and any open `release/vX.Y.Z` PR. It never relies on
labels or a previous workflow run's memory.

## The release waits for green nightly lanes

Before it prepares a release, the conductor runs `scripts/release/nightly_gate.py`. The newest finished
run of each nightly lane (network, simulation, and fuzz) must have succeeded on a commit with the same
`src/`, `Cargo.toml`, `Cargo.lock`, and `rust-toolchain.toml`. Every run tests new seeds, so a later
failure on the same code counts. The conductor starts the lanes that have not tested this code yet, and
waits up to 80 minutes. If a lane is red, or has no result by then, the decision is `blocked` and the run
is red. The next weekly run tries again. The manual `Release - Prepare PR` workflow fails instead, and its
dry run only reports. Nothing checks the lanes again between the release PR and publishing.

To try the check without a release:

```bash
python3 scripts/release/nightly_gate.py --repository OWNER/REPO --branch main
```

## Controls and kill switches

When enabled and a release is due, the conductor uses the same prepare, merge, and publish path.
No shadow, prepare-only, or dry-run mode exists.

| Control | Values | Effect |
| --- | --- | --- |
| `RELEASE_AUTOMATION_ENABLED` repository variable | `true` (default), `false` | Stops the conductor before any write |
| `workflow_dispatch` `bump` | `auto`, `refresh`, `patch`, `minor`, `major` | Manual bump override |

A blocked decision fails the run with an annotation; `skip` is a green no-op. The run summary
records the decision, reason, previous/target version, PR, merged source, and publication result.

## Setup checklist

1. **Release App:** the conductor creates and updates the release PR with a GitHub App installation
   token. It prefers the organization's `AUTO_COMMIT_APP_ID` / `AUTO_COMMIT_APP_PRIVATE_KEY` (the
   `bot-auto-commit` App used by the sibling repository), falling back to
   `RELEASE_APP_ID` / `RELEASE_APP_PRIVATE_KEY`. The App must be installed on this repository with
   Contents and Pull requests write access. Both the weekly and manual preparation entry points
   require it, and preparation verifies the installation before any write. A token-created PR is
   what makes normal `pull_request` CI run automatically. The merge job mints a second App token
   for the merge-queue enqueue alone: an entry `GITHUB_TOKEN` creates starts no `merge_group` CI, so
   it never merges (v0.14.0's entry sat until someone enqueued it again by hand). Waiting, every
   read in the merge job, and publication dispatch use `GITHUB_TOKEN`; it is not a preparation
   fallback.
2. **crates.io token:** the existing `CRATES_IO_TOKEN` repository secret is the zero-touch
   publication credential. Trusted publishing remains an optional future hardening step; it is not
   required for the scheduled release.
3. **No environment:** no release environment or manual approval is required. Tag protection is
   optional hardening: publication revalidates the exact annotated tag object before each
   irreversible step and fails closed if a writer moves or deletes it.

The conductor waits on the exact workflow runs for `ci-pr.yml` and `ci-release-state.yml`, matched
by branch, head SHA, event, and PR association. It never relies on the PR checks rollup, which does
not include `workflow_dispatch` runs. Manual `workflow_dispatch` runs are diagnostic only: they do
not satisfy the release gate because run metadata names the dispatch ref tip, not the verified
workflow input.

## Recovery

- **No notes:** add a curated `[Unreleased]` entry and let the next run prepare.
- **Malformed changelog or overlong entry:** run `python3 scripts/hooks/check-changelog-release-ready.py`,
  fix the entries, then rerun.
- **Release PR stale:** rerun the conductor. It regenerates the branch from the current `main` with
  a compare-and-swap push, including when the branch was accidentally given a merge commit. Do not
  merge `main` into a release branch by hand and do not force-push a reviewed branch yourself.
- **Checks failed:** leave the release PR open, fix `main` through a normal PR, then rerun the
  conductor. A stale PR is never force-merged. If the default branch moved during the wait, the
  conductor fails before enqueue and the next run replaces the stale PR.
- **Merged but publication failed:** run `Release - Publish Crate` with the merged version, or
  rerun the weekly conductor; the decision returns `publish` and reuses the checkpoint
  reconciliation.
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

## Evidence and limits

The release-ready gate allows at most 280 characters per `[Unreleased]` entry, and any number of
entries. It prints the number of entries and words for information. Protocol protection comes from
`scripts/release/protocol_baseline.py`: the current protocol must equal the latest released
protocol or exactly one version above it. All unreleased protocol changes collapse into that one
successor.
