window.BENCHMARK_DATA = {
  "lastUpdate": 1796512083162,
  "repoUrl": "https://github.com/Ambiguous-Interactive/fortress-rollback",
  "entries": {
    "Fortress Rollback Informational Benchmarks": [
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "63797c26a69b39d0efc4cbfb09f11725e5f30f3b",
          "message": "fix: reject zero-sized replay count bombs from the header (#555)\n\n<!-- session: ses_df4d54357ffeURwt9tQDtWwNny started:\n2026-11-24T01:26:00Z -->\n\n# fix: reject zero-sized replay count bombs from the header\n\n## Description\n\n`Miri (macOS - misc)` was cancelled at its 30-minute job cap on `main`\nat `5cd54ec5` (run\n\n[45264276932](https://github.com/Ambiguous-Interactive/fortress-rollback/actions/runs/45264276932),\njob `138006923271`, 20:55:10Z -> 21:25:30Z). The hotspot was\n`replay_from_bytes_rejects_zero_sized_input_count_bomb`: for a\nzero-sized input type it builds 18\nframes of 65,535 inputs, and the decoder walked 16 frames (1,048,560\nzero-sized inputs) before the\ncumulative limit tripped. Measured alone under the pinned Miri flags:\n**577.7s**.\n\n`decode_replay` already knows `num_players` and `frames.len` from the\nheader, and every frame must\ncarry exactly `num_players` inputs. This change computes `frame_count *\nnum_players` with\n`checked_mul` and rejects it against `MAX_ZERO_SIZED_INPUTS` before\ndecoding any frame. The per-frame\naccumulator remains as defense in depth. Valid replays and wire bytes\nare unchanged.\n\nThis also reverts the earlier macOS lane split from the first commit on\nthis branch. The split only\nmoved ~3% of the lane's runtime (`input_queue` is 22.6s; the replay\nhotspot is 577.7s), so it did not\naddress the cause and added a macOS shard. With the header pre-check,\nthe full old `macOS - misc`\nselection runs in **90.46s** locally instead of **~708s**.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Checklist\n\n### Required\n\n- [x] I have followed the **zero-panic policy**: `checked_mul` plus\nstructured `replay_decode_error`;\n      no `unwrap`/`expect`/`panic` in production code.\n- [x] I have added tests that prove my fix is effective: a header-only\ncount bomb must fail with the\nlimit error (not truncation), and `usize::MAX * u16::MAX` must return\nthe overflow error.\n- [x] I have run `cargo fmt` and `cargo clippy --workspace --all-targets\n--features tokio,json` with\n      no warnings.\n- [x] I have run the test suite and all tests pass.\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` (`**Pre-existing:**`\nFixed).\n- [x] My changes generate no new compiler warnings.\n\n## Testing\n\nCommands were run in `/workspaces/fortress-rollback`; Miri used the\nworkflow's pinned\n`nightly-2026-08-26` with\n`MIRIFLAGS=\"-Zmiri-disable-isolation -Zmiri-many-seeds=0..1\n-Zmiri-symbolic-alignment-check\"`.\n\n**Red / negative control**\n\n- With the header pre-check temporarily removed, both new header-only\ntests fail:\n- `replay_from_bytes_rejects_zero_sized_count_bomb_from_header` stops at\nthe missing frame bytes\n    instead of the limit error.\n- `replay_from_bytes_rejects_zero_sized_count_product_overflow` reaches\nthe frame-vector bound\n    instead of the overflow error.\n- The original 18-frame bomb test still passes without the pre-check,\nbut takes **647.39s** under\nMiri; with the pre-check it takes **0.042s**. The test was retained, not\nskipped or weakened.\n\n**Green**\n\n- `cargo fmt --all -- --check` - pass.\n- `cargo c` (clippy, workspace, all targets, `tokio,json`) - pass.\n- `cargo nextest run 'replay::tests'` - **43 passed**.\n- `cargo tfull` - **3,773 passed, 77 skipped** (+2 new tests).\n- `cargo test --doc` - **160 passed, 51 ignored**.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send\n  --document-private-items` - pass.\n- `cargo check --target wasm32-unknown-unknown --no-default-features` -\npass.\n- Big-endian replay fixture under s390x QEMU - **6 passed**.\n- `python3 scripts/hooks/check-changelog-unreleased.py` - pass.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix` -\nall checks pass.\n\n## Risks\n\n- A truncated zero-sized count bomb now reports the limit error instead\nof `truncated`. Invalid\ninput has no compatibility guarantee; valid replays and wire bytes are\nunchanged.\n- The runtime evidence is local Linux. The actual macOS lane still needs\none `CI - Rust` run; the\nobserved macOS/Linux ratio is roughly 2.2-2.5x, so the expected lane is\n~3-4 minutes against the\n  30-minute cap.\n\n## Rollback\n\nRevert `src/replay.rs` and the `CHANGELOG.md` entry. The change is a\npre-decode validation only; no\nwire, hash, or public API change.\n\n## Related\n\n- Main CI failure: run `45264276932`, job `138006923271`.\n- Supersedes the lane split in commit `06d00138` on this branch.\n\n---\n\n<!-- Thank you for contributing to Fortress Rollback! -->",
          "timestamp": "2026-11-24T17:28:56Z",
          "tree_id": "e5544733740d6e8f2025e5c42b644bc3f6970ad6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/63797c26a69b39d0efc4cbfb09f11725e5f30f3b"
        },
        "date": 1795542107656,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 97,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 55,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 120,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 116,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 174,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 224,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 111,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 178,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 216,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 253,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 313,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 168,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 221,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 304,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 387,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 59,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 391,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 654,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 982,
            "range": "± 119",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 508,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 29413,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 136675,
            "range": "± 939",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "690aec33d2b8b0890c8e37cd1747099d59bed896",
          "message": "fix: derive checksum basis tokens from converged freeze history (#563)\n\n<!-- session: ses_def1a7ebaffeigHqlyiQdhcUIL started:\n2026-11-25T05:04:58Z -->\n\n## Description\n\nFixes #562 and #561. The checksum-report basis token was an additive\nmultiset of every\nconfirmed-history rewrite floor a survivor ever applied. Two survivors\nthat converge to the same\nfrozen history through different intermediate detections (for example\none freezes a slot at frame\n9 and then converges to 5, the other freezes at 5 directly) therefore\nkept different tokens\nforever, and `compare_local_checksums_against_peers` ignored every\nreport at or above the extra\nfloor: a permanent false negative in desync detection.\n\nThe token is now a pure function of each slot's converged freeze\nboundary (`last_frame + 1`): one\nterm per frozen slot at or below the report frame. A lower convergence\nreplaces the term, a higher\nre-detection is idempotent, and reactivation removes it. Folded\nboundaries keep per-slot identity\nso lowering/release subtracts the old base term exactly once. The\nhot-join basis carries\n`(freeze_floor, slot_handle)` pairs so a joiner can keep canonicalizing\nlater rewrites, and the\nadoption gates reject negative event floors (#561), non-canonical\nordering, duplicate slots, and\nslots outside the player count.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/`panic!`/`todo!` in\n      production; all fallible operations return `Result`)\n- [x] I have added tests that prove my fix is effective\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with\n      no warnings (also checked with `hot-join`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (CHANGELOG, protocol\nspec revision history,\n      network design-decision log)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(folded into the existing\n      unreleased v6 entries per the unreleased-code rule)\n- [ ] I have updated relevant examples in the `examples/` directory (not\napplicable)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `converged_freeze_histories_share_one_basis_token`: drives two\nsessions through the production\n`disconnect_player_at_frame*` paths (late freeze at 9 then converge to 5\nvs direct freeze at 5),\nasserts equal tokens for every retained frame, `Some(0)` below the\nboundary, a pre-convergence\nreport ignored, and a same-basis mismatch still latches\n`DesyncDetected`.\n- `reserved_slot_convergence_ahead_of_simulation_records_the_basis`:\nconvergence learned before\n  the local simulation reaches the boundary still records the basis.\n- `lowering_a_folded_boundary_replaces_its_base_term` and\n`releasing_a_folded_boundary_subtracts_its_term`: folded boundaries are\nreplaceable/releasable\n  without double counting.\n- `freeze_event_order_does_not_change_the_converged_token`,\n  `same_floor_on_different_slots_yields_distinct_tokens`,\n  `compacting_shared_lowest_floors_keeps_the_basis_canonical`,\n  `checksum_freeze_map_is_bounded_without_changing_current_tokens`,\n  `freeze_below_fold_floor_with_spare_capacity_goes_to_base`,\n  `freeze_at_or_below_the_fold_floor_keeps_the_snapshot_basis_valid`,\n  `adopting_a_snapshot_basis_preserves_tokens_above_the_snapshot_frame`,\n\n`apply_snapshot_rejects_a_basis_slot_outside_the_player_count_without_mutation`,\n`apply_snapshot_rejects_a_negative_basis_floor_without_mutation`, plus\nthe updated\n  `ChecksumBasis`/codec canonicality cases.\n- Red evidence: the new convergence regression failed pre-fix with\n`left: Some(11153826283903158796)` vs `right: Some(956228935199076460)`.\n- Mutation evidence: accumulate-instead-of-replace fails at `Frame(0)`;\na floor-only term fails\n`same_floor_on_different_slots_yields_distinct_tokens`; leaking a folded\nterm fails the folded\n  lowering/release regressions.\n\n**Manual testing performed:**\n\n- `cargo tfull --no-fail-fast`: 3785 passed, 77 skipped.\n- `cargo nextest run --lib` / `--features hot-join`: 2080 / 2333 passed.\n- `cargo test --doc`: 160 passed, 51 ignored.\n- `cargo clippy --workspace --all-targets --features tokio,json,hot-join\n-- -D warnings`: pass.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send\n  --document-private-items`: pass.\n- `wasm32-unknown-unknown` checks (base, `sync-send`, `hot-join`,\n`json`): pass; wasip1 replay\nprobe and the 12-test browser WASM hot-join suite pass\n(Chrome/ChromeDriver 158).\n- s390x big-endian under QEMU: `wire_golden_v6` exact-byte variants plus\n  `wire_codec_digest_is_pinned`: 3 passed.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix`:\nall checks passed.\n- Godot native/Emscripten lane was not run (this devcontainer has no\nGodot 4.7.1 or Emscripten\n4.0.20); the browser WASM lane covers the same hot-join session surface.\n\n## Evidence\n\n- Independent fresh-context review: no Blockers; two Major findings\nfixed in `bb521287`\n(ahead-of-simulation convergence not recorded; folded boundaries not\nreplaceable/releasable).\n- Diff size: ~720 net lines, above the 500 guidance and below the 1,000\nstop. Production is\n~194 net lines across four files; ~526 net lines are regressions/oracles\nin the existing test\nmodules. Splitting tests from the fix would leave it unverified, so the\noverflow is recorded.\n\n## Risks\n\n- Protocol v6 is unreleased; `ChecksumBasis.events` changes meaning from\n`(floor, count)` to\n`(floor, slot)` with identical bytes. No released peer can interoperate\nwith the old semantics,\nso this folds into the existing v6 entry rather than bumping the version\nagain.\n- A joiner cannot subtract a boundary folded before its snapshot (the\nwire carries only the\naggregate base); that corner (only reachable with >64 simultaneously\nfrozen slots) stays\nincomparable, never a false mismatch. Survivor-vs-survivor tokens are\nexact.\n- Basis tokens are opaque and not pinned cross-target; the term writes\nfixed-width LE bytes and\n  the slot handle as u32, so native/s390x/wasm derive identical values.\n\n## Rollback\n\nRevert the squash commit. No migration or state format is involved;\nprotocol v6 is unreleased and\nthe previous additive derivation can be restored with the same test\nfiles reverted.\n\n## Related Issues\n\nFixes #562\nFixes #561",
          "timestamp": "2026-11-25T07:31:24Z",
          "tree_id": "43a9356e3df102d13d27cdcf7865af7fab865b1b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/690aec33d2b8b0890c8e37cd1747099d59bed896"
        },
        "date": 1795592666985,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 176,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 260,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 216,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 328,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 500,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 120,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 162,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 198,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 256,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 333,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 346,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 420,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 588,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 279,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 380,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 528,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 669,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 105,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 575,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 977,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1482,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 880,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43481,
            "range": "± 1061",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 200024,
            "range": "± 482",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "45a6e77b5d4aa58d72046050c925cb2eeabc8825",
          "message": "test: close the #563 checksum-basis mutation survivors (#564)\n\n<!-- session: ses_debadf769ffeD7yGjLSzSYbNAj started:\n2026-11-25T20:09:25Z -->\n\n## Description\n\n`main` is red: `CI - Mutation Testing` run 45569442792 on `690aec33`\nfailed the\ndiff-scope policy with `error: diff scope has 9 missed mutants` (job\n139068848707). The `#563` merge changed the checksum-basis derivation\nbut left\nfour boundary decisions unpinned. This PR closes that coverage gap with\nfour\ntests and no production changes.\n\nThe nine survivors were:\n\n- `src/sessions/p2p_session.rs:17135:34` — `&&` → `||` in\n`record_checksum_freeze`\n- `src/sessions/p2p_session.rs:17179:12` — delete `!` in\n`checksum_basis_token_for`\n- `src/sessions/p2p_session.rs:17179:54` — `&&` → `||` in\n`checksum_basis_token_for`\n- `src/sessions/p2p_session.rs:17179:63` — `<` → `==`, `<=`, `>` in\n`checksum_basis_token_for`\n- `src/sessions/p2p_session.rs:17400:38` — `<` → `<=` in\n`check_checksum_send_interval`\n- `src/network/codec.rs:1194:17` — `>` → `==`, `>=` in\n`decode_state_snapshot`\n\nEach was a genuine untested boundary, not dead code:\n\n1. A freeze boundary **above** an adopted fold floor must stay an\nexplicit\n   event; only boundaries at or below the floor fold into the base.\n2. A frame **at** the fold floor is representable; a frame strictly\nbelow it is\n   not.\n3. A scheduled checksum **at** the release floor must still be reported;\nonly\n   strictly older schedule slots are suppressed.\n4. `u16::MAX` is inside the codec's player domain; `u16::MAX + 1` is\nnot.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change; no\nnew\n  `unwrap`/`expect`/`panic!` in production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `adopted_fold_floor_keeps_events_above_it_explicit`\n- `checksum_basis_token_rejects_only_frames_below_the_fold_floor`\n- `checksum_send_at_the_release_floor_is_not_suppressed`\n- `state_snapshot_checksum_basis_slot_domain_is_exact`\n\n**Manual testing performed:**\n\n- `cargo nextest run --features tokio,json,hot-join,violation-census -E\n'<the four tests>'`\n  → 4 passed.\n- `cargo tfull` → 3785 passed, 77 skipped (48.4s).\n- `cargo nextest run --workspace --features\ntokio,json,hot-join,violation-census`\n  → 3790 passed, 77 skipped (60.4s).\n- `cargo test --doc` → 160 passed, 51 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `.venv/bin/python3 scripts/ci/agent-preflight.py --full --auto-fix` →\nall checks pass.\n- `cargo fmt --all -- --check` and `cargo c` → pass.\n\n**Mutation evidence (cargo-mutants 27.1.0, the CI-pinned version):**\n\nBefore (HEAD `690aec33`):\n\n```text\n7 mutants tested in 3m: 7 missed      # p2p_session survivors\n4 mutants tested in 2m: 2 missed, 2 caught  # codec survivors\n```\n\nAfter (this branch):\n\n```text\n7 mutants tested in 3m: 7 caught\n4 mutants tested in 2m: 4 caught\n```\n\nThe PR's own diff-scope mutation run plans 0 mutants because the change\nis\ntest-only (`cargo mutants --list --in-diff <branch diff>` prints `No\nmutants to\nfilter`); the runs above are the oracle for the nine survivors.\n\n**Five-day review audit:** both unresolved review threads on merged PR\n#538 are\nobsolete on current main and were resolved with evidence\n\n(https://github.com/Ambiguous-Interactive/fortress-rollback/pull/538#issuecomment-7173861581).\n\n## Risks\n\n- The mutation policy only re-tests each push's diff, so these nine\nsurvivors\n  are not automatically re-run by this merge. A future full-scope\n`workflow_dispatch` run is the confirmation path; the local logs are\nattached\n  in the progress record.\n- No production behavior changes, so runtime, wire, and cross-platform\nrisk is\n  limited to the existing code paths under test.\n\n## Rollback\n\nRevert commit `fe9ec49a` (or squash-merge revert). The revert removes\nfour test\nfunctions only; no runtime, wire, or configuration state changes, so no\nmigration is required.\n\n## Related Issues\n\nRelates to #563 (the merge that introduced the survivors) and #538\n(closed\nreview threads verified as fixed).",
          "timestamp": "2026-11-25T20:46:53Z",
          "tree_id": "f78cf8f81ff2af6898401ed6d98917ca4df6cbd1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/45a6e77b5d4aa58d72046050c925cb2eeabc8825"
        },
        "date": 1795640344388,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 118,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 129,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 171,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 259,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 223,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 325,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 502,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 183,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 180,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 232,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 300,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 349,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 421,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 586,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 278,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 373,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 526,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 660,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 576,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 975,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1482,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 223,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 888,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43811,
            "range": "± 290",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 200862,
            "range": "± 1353",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "bc4d4442a9d2e5acc6f21abdae116f8e4633eeeb",
          "message": "test: make simulation schedules and shrink artifacts host-independent (#565)\n\n<!-- session: ses_deb811df6ffe0kuyQt0IlreMbr started:\n2026-11-25T20:58:08Z -->\n\n## Description\n\nCloses #547.\n\n`main` had two host-dependent determinism residuals in the simulation\nharness:\n\n1. `Draw::range_f64` derived schedule rates with `f64::mul_add`. A fused\nmultiply-add is not\nguaranteed to lower identically on every target, and a one-ULP rate\nchange can flip a seeded\n`roll_unit() < drop_rate` threshold and change the materialized\nschedule.\n2. `shrink_failure` stopped exploring when `Instant::now().elapsed()`\nexceeded\n`ShrinkConfig::max_duration`, so a fast and a slow host minimized the\nsame failure to a\n   different schedule and run count.\n\nBoth are removed:\n\n- Rates are drawn as integer basis points (`Draw::range_basis_points`)\nfrom one 32-bit stream word\nand divided by 10,000. That division is correctly rounded IEEE-754, so\nthe same seed materializes\nthe same bytes everywhere, and generation contains no `mul_add` and no\nfused-contraction hazard.\n`burst_rate` draws from 1..50 bp so the validator's\nburst-rate/burst-length pairing holds for\n  every draw.\n- `ShrinkConfig` keeps only `max_runs`. `ShrinkResult::elapsed` remains\nas reporting-only\n  observability, and `has_budget` no longer reads a clock.\n\nTwo regressions pin the result:\n\n- `generated_rate_policies_are_exact_basis_points` fails on any\nnon-basis-point rate (red on\n  `main`: `drop_rate ... got 0.004696612735278905`, expected `0.0047`).\n- `generated_schedule_digest_is_pinned` pins FNV-1a over the serialized\nschedules for five\nrepresentative `(seed, SimConfig)` cases. The digest was independently\nrecomputed in Python from\n  the dumped JSON (`0x3ea312b56ddea442`).\n- `shrink_result_is_independent_of_runner_speed` runs the same failure\ntwice, once fast and once\nwith an 8 ms sleep per confirmation, and requires identical `runs` and\n`schedule` (red on `main`:\n  39 vs 23 runs).\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-harness and CI\nonly; no production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (harness module docs)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(test/CI only, no `pub` or\n  user-observable behavior)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `generated_schedule_digest_is_pinned` (new)\n- `generated_rate_policies_are_exact_basis_points` (new)\n- `shrink_result_is_independent_of_runner_speed` (new)\n- `smoke_traces_match_checked_in_cross_architecture_digests`\n(regenerated the three x86_64\n  reference digests for the intentional generator change)\n- `scripts/tests/test_ci_rust_workflow.py` (the big-endian lane now has\n7 cargo test commands)\n- Removed the old `max_duration: Duration::ZERO` case from\n`invalid_inputs_and_bounds_do_not_overrun_the_runner_or_callback`; the\nbound it exercised no\nlonger exists, and the remaining `max_runs` boundary cases are\nunchanged.\n\n**Manual testing performed:**\n\n- `cargo nextest run --features tokio,json,hot-join,violation-census\n--test simulation` →\n  **498 passed, 28 skipped**.\n- `cargo tfull` → **3788 passed, 77 skipped** (64.5 s).\n- `cargo test --doc` → **160 passed, 51 ignored**.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send\n  --document-private-items` → pass.\n- `cargo clippy --workspace --all-targets --features\ntokio,json,hot-join,violation-census -- -D\n  warnings` → clean.\n- `.venv/bin/python3 scripts/ci/agent-preflight.py --full --auto-fix` →\nall checks pass.\n- `actionlint .github/workflows/ci-rust.yml` → clean; `pytest\nscripts/tests/test_ci_rust_workflow.py`\n  → 33 passed.\n- `cargo check --target wasm32-unknown-unknown --no-default-features` →\npass.\n`cargo check -p wasm-browser-smoke --features hot-join --target\nwasm32-unknown-unknown --lib\n--tests` → pass. The simulation harness target itself is not\nwasm-buildable (it uses\n  `std::thread`/`Instant`), so it is not part of a wasm lane.\n\n**Cross-architecture evidence (the same pinned values on every lane):**\n\n- x86_64 native: digest `4_513_471_821_997_057_090`.\n- s390x QEMU (`cargo test --target s390x-unknown-linux-gnu --test\nsimulation --features tokio,json\n  generated_schedule_digest_is_pinned`): pass.\n- aarch64 QEMU: the new digest, exact-basis-point, shrink, and\nsmoke-trace tests all pass; the\ncross-arch simulation subset (13 tests: trace digest, D14 lossy removal,\npartition CAP gate,\n  corpus replays) passes. The `cross-arch-runtime` filters now include\n`generated_schedule_digest_is_pinned` on both aarch64 and i686, asserted\nby\n  `scripts/tests/test_ci_rust_workflow.py`.\n- i686 native: same four new/changed tests pass; the same 13-test\ncross-arch subset passes.\n- aarch64 hot-join trace: pass.\n\n**Targeted mutations (oracle integrity):**\n\n- Replacing `range_basis_points` with a `mul_add`-based rate changes the\npinned digest\n(`7935885000697351495` vs `4513471821997057090`) and fails\n`generated_schedule_digest_is_pinned`.\n- Reintroducing a 300 ms wall-clock gate in `has_budget` fails\n  `shrink_result_is_independent_of_runner_speed` with 39 vs 20 runs.\n\n**Regenerated reference values:** the three `smoke_traces...` digests\nand seed 41's confirmed\nvector changed because the generator intentionally quantizes rates. The\nnew values were produced\nfrom the new generator on x86_64 and then matched under aarch64 and\ni686.\n\n## Risks\n\n- Any other consumer that pins an old generated schedule will need the\nsame one-time regeneration;\nthe only checked-in consumer was the smoke-trace table updated here.\nCorpus files store fully\n  materialized schedules, so their replays are unaffected.\n- A shrink that previously stopped at 5 minutes now runs to its\n`max_runs` budget (default 500, and\nevery call site passes an explicit budget). Runs are bounded and\ndeterministic; wall time is\n  reported but no longer gates.\n\n## Rollback\n\nRevert this PR with a squash-merge revert (`git revert <squash\ncommit>`). The revert restores the `mul_add` rates and the wall-clock\nbound; no wire,\nsession, or configuration state changes, so no migration is required.\n\n## Related Issues\n\nCloses #547.",
          "timestamp": "2026-11-25T21:56:55Z",
          "tree_id": "99d02e91110ecb339cff768c2a7b20dc798863e6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/bc4d4442a9d2e5acc6f21abdae116f8e4633eeeb"
        },
        "date": 1795644547660,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 72,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 195,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 229,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 374,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 129,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 183,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 252,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 347,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 514,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 235,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 329,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 466,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 611,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 345,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 574,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 806,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 32,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 192,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 753,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35881,
            "range": "± 167",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179244,
            "range": "± 635",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "4e400ee30f63052052c18513a8a46d384a5aa223",
          "message": "test: retire the stale desync Z3 claims and gate the comparison (#572) (#586)\n\n<!-- session: ses_de6fd17caffetszqvtSz73umoT started:\n2026-11-26T17:59:10Z -->\n\n## Description\n\nPart (b), Z3 slice of #572 (the issue authorizes splitting into\nextraction+Kani\nand TLA/Z3/docs). This removes the two stale desync claims that no\nlonger match\nproduction and replaces them with basis-aware models:\n\n1. **`z3_proof_desync_detection_no_false_negatives_on_comparison` is now\nbasis-aware.** Production skips a checksum comparison unless the\nprotocol-v6\nbasis tokens match\n(`p2p_session.rs::compare_local_checksums_against_peers`).\n   The proof now assumes the gate admitted the report (`local_basis ==\n   remote_basis`) and proves the comparison primitive detects differing\nchecksums. The old message claimed \"differing checksums always trigger\n   detection\" across every basis, which is false.\n2. **New `z3_proof_different_basis_is_never_compared`.** Models the gate\nitself:\ndifferent tokens never admit a comparison and therefore cannot latch a\ndesync.\n   This is the cross-basis half the old proof silently assumed.\n3. **`z3_proof_sync_health_state_transitions` models the rewrite\nclearing.**\n`invalidate_checksum_mismatch_from` clears the latched mismatch at or\nabove a\nconfirmed-history rewrite floor (#532), so `DesyncDetected` is latched\nwithin\none basis, not terminal for the session. The proof keeps the\nno-latch-clear\ntransition UNSAT-safety check and adds a SAT non-vacuity witness for the\n   rewrite-clears edge.\n4. **Summaries and counts are corrected.** The desync summary and the\nmodule\nsummary no longer say \"always trigger detection\" or \"terminal\"; the\nstale\ngroup counts were audited against the 65 `#[test]` functions and updated\n(the aggregate total now reports 64 proofs plus 2 summary tests = 66\ntests).\n5. **`docs/specs/formal-spec.md`**: the header was stuck at 1.1 while\nthe\nrevision table was at 1.4. It is now 1.5 with a 2026-11-26 row, and\nSAFE-7a\n(same-basis gate), SAFE-7b (converged history shares a token; target of\n#572,\nexplicitly not yet proved) and SAFE-7c (rewrite clears stale latch\nstate) are\ndocumented. The generated wiki mirror and the alignment table are\nregenerated.\n6. **Manifest:** `z3_proof_different_basis_is_never_compared` is mapped\nto the\n`checksum-basis` component so the gate proof is tracked as its\nverification\n   artifact.\n\nNo production code, wire format, or test was deleted, skipped, or\nweakened. The\none narrowed proof gained a precondition that mirrors the production\ngate; its\ncross-basis complement is a new proof.\n\nRemaining on #572: extraction of `ChecksumBasisTracker` + the five Kani\nharnesses (part a), and `specs/tla/ChecksumBasis.tla` with the\n`BasisBlind`\nexpected-fail and witness (rest of part b). The manifest residuals\n`basis-token-model` and `latch-model` correctly stay open.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `updated: docs/specs/verification-manifest.toml` — maps the new\n`z3_proof_different_basis_is_never_compared` proof to `checksum-basis`\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (see\n      Testing)\n\n`model-impact.py affected --base origin/main` reports no mapped\nproduction\nimpact; no production path or symbol changed.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no production code changed; the Z3 file is\ntest-only.\n- [x] I have added tests that prove the change (new gate proof + rewrite\nwitness)\n- [x] `cargo fmt --all -- --check` passes\n- [x] I have run the full nextest suite (`cargo tfull`, see Testing)\n\n### If Applicable\n\n- [x] Documentation updated (`docs/specs/formal-spec.md` + wiki mirror +\n      regenerated alignment table)\n- [ ] `CHANGELOG.md` not changed: test/doc-only, no user-visible crate\nbehavior\n- [ ] Examples not applicable\n- [x] No new compiler warnings\n\n## Testing\n\n```bash\n# Pinned Z3 5.1.0 library, matching ci-verification.yml's z3-verification job\nexport Z3_LIBRARY_PATH_OVERRIDE=/usr/local/lib/python3.13/dist-packages/z3/lib\nexport LD_LIBRARY_PATH=\"$Z3_LIBRARY_PATH_OVERRIDE:$LD_LIBRARY_PATH\"\nexport Z3_SYS_Z3_VERSION=5.1.0\n\ncargo test --features z3-verification --test verification z3\n# test result: ok. 66 passed; 0 failed; 0 ignored; 0 measured; 226 filtered out\n\ncargo clippy --test verification --features z3-verification,tokio,json\n# Finished, no warnings\n\ncargo tfull\n# 3788 tests run: 3788 passed, 77 skipped (42.55s)\ncargo test --doc\n# 160 passed, 0 failed, 51 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n# clean\n\npython3 scripts/ci/agent-preflight.py --full --auto-fix\n# All agent preflight checks passed.\npython3 scripts/verification/model-impact.py check\n# OK (11 components, 31 symbols, 42 artifacts)\npython3 scripts/verification/model-impact.py affected --base origin/main\n# No mapped verification impact (base HEAD).\npython3 scripts/hooks/check-plan-hygiene.py         # clean\npython3 scripts/docs/check-links.py                 # 0 errors, 0 warnings\nbash scripts/ci/check-doc-claims.sh                 # SUCCESS\npython3 scripts/docs/check-tla-config-consistency.py  # SUCCESS\nnpx markdownlint <changed markdown> --config .markdownlint.json  # clean\ntypos <changed files>                                # clean\n```\n\n**Red mutations (restored byte-for-byte after each run):**\n\n1. Replaced the new gate model's `comparison_runs = local_basis ==\nremote_basis`\n   with `Bool::from_bool(true)`:\n   `z3_proof_different_basis_is_never_compared` FAILED with\n`Z3 should prove different basis tokens are never compared` (SAT found).\n2. Made the rewrite branch return `DesyncDetected` instead of `Pending`:\n   `z3_proof_sync_health_state_transitions` FAILED with\n`Z3 should find the reachable rewrite-clears-latch transition` (UNSAT).\n3. Restored both; the full 66-test Z3 suite passed again.\n\n**Tests added/modified:**\n\n- Added `z3_proof_different_basis_is_never_compared`.\n- Narrowed `z3_proof_desync_detection_no_false_negatives_on_comparison`\nto the\nsame-basis comparison primitive (the production gate is its\nprecondition).\n- Extended `z3_proof_sync_health_state_transitions` with\n`rewrite_cleared` and a\nSAT witness; the old \"DesyncDetected -> InSync\" UNSAT check is\npreserved.\n- Updated the two summary tests (text + audited counts).\n\n## Risks and Rollback\n\n- **Risk:** the narrowed proof could hide a real false negative across\nbases.\nMitigated by the separate cross-basis proof and by SAFE-7b being\nexplicitly\n  marked \"not yet proved\" in the formal spec rather than claimed.\n- **Risk:** the model's `Pending` post-rewrite state is an abstraction;\nthe\n  production tests named in SAFE-7c are the code-level evidence.\n- **Rollback:** revert this PR; the Z3 file returns to the previous\nmodels and\n  the formal-spec header returns to 1.1. No runtime or wire change.\n\n## Related Issues\n\n- #572 (part b, Z3 slice; extraction+Kani and `ChecksumBasis.tla`\nremain)\n- Tracking: #580\n- Session-budget blocker fixed in #585",
          "timestamp": "2026-11-26T18:47:07Z",
          "tree_id": "07ba67b84cc72e752dbee3187829645bc8b93057",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4e400ee30f63052052c18513a8a46d384a5aa223"
        },
        "date": 1795719505552,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 106,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 55,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 114,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 155,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 215,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 79,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 89,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 104,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 126,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 156,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 239,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 306,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 158,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 208,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 290,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 363,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 364,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 602,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 905,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 14,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 438,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27656,
            "range": "± 632",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 128985,
            "range": "± 2131",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "2cef3ccefb83ff88f12d92e6f0676638abc8c2c4",
          "message": "test: resolve the #589 basis proof-strength and rewrite-state findings (#591)\n\n<!-- session: ses_de6fd17caffetszqvtSz73umoT started:\n2026-11-26T19:02:47Z -->\n\n## Description\n\nFixes the four post-merge findings from the fresh-context review of #586\n(#589). No production code changes; this corrects proof-strength labels,\nthe\nrewrite state model, and the formal-spec scope.\n\n1. **The basis Z3 tests are labeled `model_only`.**\n`z3_proof_different_basis_is_never_compared`\nand `z3_proof_desync_detection_no_false_negatives_on_comparison` now\nstate\nthat their gate/precondition is a definition in the model, not a proof\nof the\nRust gate, and name the code-linked Rust tests that exercise the\nproduction\ngate\n(`delayed_pre_rewrite_checksum_report_does_not_relatch_after_a_rewrite`\nand `unknown_basis_tokens_are_never_compared`). The formal spec no\nlonger says\n   the Z3 tests prove the production gate.\n2. **The post-rewrite state is modeled faithfully.**\n`z3_proof_sync_health_state_transitions`\nadds `has_verified_frame`: after a rewrite clears the latch, production\n   `sync_health()` returns `InSync` when a prior frame verified\n(`src/sessions/p2p_session.rs:13680`) and `Pending` otherwise. Both\nunlatched\ntransitions have SAT witnesses; the no-clear mutation fails the `InSync`\n   witness.\n3. **SAFE-7b is scoped to conforming sessions.** The formal spec\ndocuments that\n   `record_checksum_freeze` folds below-floor terms into the adopted\n`checksum_basis_base` and `adopt_checksum_basis` cannot subtract an\ninherited\nfolded term (`src/sessions/p2p_session.rs:17134-17142`, `:17236-17243`).\nA\npeer on that path can derive a different token for the same converged\nhistory;\nthe reports stay incomparable (skipped comparisons), so the exception\ncosts\n   availability and never false-latches.\n4. **PLAN and SAFE-7c are corrected.** `PLAN.md` drops the \"basis-aware\nproof\"\noverclaim and points at #589; SAFE-7c names both unlatched post-rewrite\nstates.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (see\n      Testing)\n\n`model-impact.py affected --base origin/main` reports no mapped\nproduction\nimpact. The checksum-basis component's mapped Z3 test changes are a\nverification-artifact update, not a production change.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no production code changed; test/doc-only.\n- [x] I have added tests that prove the change (two post-rewrite SAT\nwitnesses)\n- [x] `cargo fmt --all -- --check` passes\n- [x] I have run the full nextest suite (`cargo tfull`, see Testing)\n\n### If Applicable\n\n- [x] Documentation updated (`docs/specs/formal-spec.md` + wiki mirror;\n`PLAN.md`)\n- [ ] `CHANGELOG.md` not changed: test/doc-only, no user-visible\nbehavior\n- [ ] Examples not applicable\n- [x] No new compiler warnings\n\n## Testing\n\n```bash\nexport Z3_LIBRARY_PATH_OVERRIDE=/usr/local/lib/python3.13/dist-packages/z3/lib\nexport LD_LIBRARY_PATH=\"$Z3_LIBRARY_PATH_OVERRIDE:$LD_LIBRARY_PATH\"\nexport Z3_SYS_Z3_VERSION=5.1.0\n\ncargo test --features z3-verification --test verification z3\n# test result: ok. 66 passed; 0 failed; 226 filtered out\n\ncargo clippy --test verification --features z3-verification,tokio,json\n# Finished, no warnings\ncargo tfull\n# 3788 tests run: 3788 passed, 77 skipped\npython3 scripts/ci/agent-preflight.py --full --auto-fix\n# All agent preflight checks passed.\npython3 scripts/verification/model-impact.py check\n# OK (11 components, 31 symbols, 43 artifacts)\npython3 scripts/verification/model-impact.py affected --base origin/main\n# No mapped verification impact (base origin/main).\npython3 scripts/hooks/check-plan-hygiene.py       # clean\npython3 scripts/docs/check-links.py               # 0 errors, 0 warnings\nbash scripts/ci/check-doc-claims.sh               # SUCCESS\npython3 scripts/docs/check-tla-config-consistency.py  # SUCCESS\nnpx markdownlint <changed markdown> --config .markdownlint.json  # clean\ntypos <changed files>                              # clean\n```\n\n**Red mutation (restored byte-for-byte):** replacing the post-rewrite\n`unlatched`\nexpression with `DesyncDetected` makes\n`z3_proof_sync_health_state_transitions` fail with `Z3 should find the\nreachable\nrewrite-clears-latch-to-InSync transition` (expected SAT, got UNSAT).\nRestored,\n66/66 z3 tests pass.\n\n## Risks and Rollback\n\n- **Risk:** the label changes make the model's limits explicit; a reader\nlooking\nfor a code-linked gate proof must follow the named Rust tests, and a\nKani proof\n  remains part of #572 part (a).\n- **Risk:** SAFE-7b's fold exception is prose; the code-linked evidence\nis the\n  fold/adopt unit tests and the `record_checksum_freeze` implementation.\n- **Rollback:** revert this PR; the Z3 models return to the #586 wording\nand the\nformal spec returns to the unqualified SAFE-7b. No runtime or wire\nchange.\n\n## Related Issues\n\n- Fixes #589\n- Follow-up to #586 (merged) and #572 (part b, Z3 slice)\n- Tracking: #580",
          "timestamp": "2026-11-26T19:50:28Z",
          "tree_id": "7e7a86673139e8079033fd6c3b3dc672dfed6374",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2cef3ccefb83ff88f12d92e6f0676638abc8c2c4"
        },
        "date": 1795723385391,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 131,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 202,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 277,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 355,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 546,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 206,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 256,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 309,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 424,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 580,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 786,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 326,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 450,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 635,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 772,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 132,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 439,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 714,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 978,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 59,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 218,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1038,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 50343,
            "range": "± 413",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 236370,
            "range": "± 1486",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "4c2d33f4fbc0b0f976869a92e43295569f7004f9",
          "message": "verification: extract the checksum basis kernel and prove it (#572) (#592)\n\n## Description\n\nCompletes the remaining #572 work: the `ChecksumBasisTracker`\nextraction, the\nfive Kani proofs, and the focused `ChecksumBasis.tla` companion (with\nthe\n`BasisBlind` enforced expected-fail and a non-vacuity witness). The\nZ3/docs\nslice landed earlier in #586 and the #589 corrections in #591.\n\n### Extraction (behavior-preserving)\n\n- Moves the five basis fields and the token/freeze methods out of\n  `src/sessions/p2p_session.rs` into `src/sessions/checksum_basis.rs`\n(`ChecksumBasisTracker`). The session keeps only the remote-report\nclearing\nin `invalidate_checksum_mismatch_from`, which delegates the per-frame\ntoken\n  retain to the tracker.\n- Adds the pure `freeze_action` transition and `fold_token` fold so the\nKani\nharnesses target the actual kernels instead of a whole session.\n`record_freeze`\n  and `token_at` call them.\n- The tracker's fields are `pub(crate)` so the existing characterization\ntests\n  can insert fixtures without changing their semantics.\n- `Default` is manual: `Frame::default()` is frame 0, not `Frame::NULL`,\nso a\nderived default made floor 0 look like an adopted fold. The hot-join cap\ntest\n  caught it (`basis.is_valid()` failed); the manual default restores the\n  pre-extraction `Frame::NULL` initialization.\n\n### Kani (five registered proofs)\n\n- `proof_checksum_basis_same_converged_history_same_token`\n- `proof_checksum_basis_lower_boundary_replaces_term`\n- `proof_checksum_basis_higher_or_equal_redetection_idempotent`\n- `proof_checksum_basis_token_unchanged_below_boundary`\n- `proof_checksum_basis_adopt_preserves_tokens_above_snapshot`\n\nAll five are in Tier 1 of `scripts/verification/verify-kani.sh`;\n`check-kani-coverage.sh` reports all 131 proofs covered.\n\n### TLA+\n\n`specs/tla/ChecksumBasis.tla` + `ChecksumBasis.cfg` (2 peers, frames\n0..1, one\nslot):\n\n- `NoPermanentFalseNegative`: peers frozen at the same converged\nboundary derive\n  the same token at every frame at or above it.\n- `NoFalseLatchAcrossBasis`: a latch is only created on an equal-token\n  comparison.\n- `LatchClearedAtRewrite`: a boundary change at or above a latch frame\nretires\n  it and bumps its generation.\n- `FIX_MODE = \"BasisBlind\"` (`ChecksumBasis_BasisBlind.cfg`) is the\npre-#563\n  additive multiset and is an enforced expected-fail:\n  `NoPermanentFalseNegative` is violated.\n- `ChecksumBasis_Witness.cfg` is a manual, deliberately falsifiable\n  reachability check; TLC reaches `{\"latched\", \"discarded\", \"cleared\"}`.\n\nRegistered in `verify-tla.sh` (`ChecksumBasis` in `SPECS`,\n`ChecksumBasisBlind` in the expected-failure path); README,\n`formal-spec.md`\n(SAFE-7b/7c and the verification row, version 1.6), and the verification\nmanifest (`checksum-basis`/`checksum-latch` now `bounded`, residuals\ncleared)\nare updated; the alignment table and wiki mirror are regenerated.\n\n## Size note\n\nThe diff is 1,063 insertions / 359 deletions, but 359 of those\ninsertions are\nthe moved implementation (the deletions are the old copies) and ~300 are\nthe\nmodel/config/docs; the net behavior change is the tracker extraction\nplus the\nproof kernels (~400 net lines). The kernel, the five proofs, the TLA\nmodel, and\nthe manifest entry are one verification story and are kept in one PR;\nthe Z3\nhalf was already split into #586/#591.\n\n## Type of Change\n\n- [x] ♻️ Refactor (behavior-preserving extraction)\n- [x] 🧪 Test (five Kani proofs, characterization/differential test)\n- [x] 📚 Documentation (formal spec, README, manifest, wiki)\n- [x] 🔧 CI/Build (Kani/TLA registration)\n\n## Verification Impact\n\n- [x] `updated: docs/specs/verification-manifest.toml` +\n      `specs/tla/ChecksumBasis.tla` + `src/sessions/checksum_basis.rs`\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (see\n      Testing)\n\n`model-impact.py check` is OK (11 components, 32 symbols, 51 artifacts);\n`affected --base origin/main` reports no mapped impact because the\nmapped\nproduction paths changed by the extraction are accompanied by the\nmodel/proof\nupdate in the same diff.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no `unwrap`/`expect`/`panic!` added to\nproduction code;\nthe tracker keeps the existing `Result`/fallback style and `.get`/hash\n      fallbacks.\n- [x] I have added tests (characterization, differential, Kani, TLA).\n- [x] `cargo fmt --all -- --check` passes.\n- [x] `cargo clippy --workspace --all-targets --features tokio,json`\npasses.\n- [x] `cargo tfull` passes (`3789 passed, 77 skipped`).\n\n### If Applicable\n\n- [x] Documentation updated (formal spec, TLA README, manifest, wiki)\n- [ ] `CHANGELOG.md` not changed: internal refactor + verification only,\nno\n      user-visible behavior or API change\n- [ ] Examples not applicable\n- [x] No new compiler warnings\n\n## Testing\n\n```bash\n# Characterization baseline / after\ncargo test --lib basis\n# baseline on main: 9 passed\n# after extraction:  10 passed (the new differential test)\n\ncargo tfull\n# 3789 tests run: 3789 passed, 77 skipped\ncargo test --doc\n# 160 passed; 0 failed; 51 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n# clean\ncargo clippy --workspace --all-targets --features tokio,json\n# clean\n\n# Kani (five Tier-1 proofs)\nRUSTFLAGS=\"--cap-lints=allow\" cargo kani --harness proof_checksum_basis_same_converged_history_same_token\n# VERIFICATION:- SUCCESSFUL (1/1)\n# ... the other four: SUCCESSFUL (1/1)\nbash scripts/verification/check-kani-coverage.sh\n# SUCCESS: All 131 Kani proofs are covered in tier lists.\n\n# TLA+\n./scripts/verification/verify-tla.sh ChecksumBasis\n# ChecksumBasis: PASS\n# ChecksumBasisBlind: PASS (expected NoPermanentFalseNegative counterexample)\njava ... -config specs/tla/ChecksumBasis_Witness.cfg ...\n# Invariant WitnessGoal violated at witness = {\"latched\",\"discarded\",\"cleared\"}\n\npython3 scripts/ci/agent-preflight.py --full --auto-fix      # all checks passed\npython3 scripts/verification/model-impact.py check           # OK, 51 artifacts\npython3 scripts/hooks/check-plan-hygiene.py                  # clean\nbash scripts/ci/check-doc-claims.sh                          # SUCCESS\npython3 scripts/docs/check-links.py                          # 0 errors, 0 warnings\npython3 scripts/docs/check-tla-config-consistency.py         # SUCCESS\nnpx markdownlint <changed markdown> --config .markdownlint.json  # clean\ntypos <changed files>                                        # clean\n```\n\n**RED evidence:**\n\n1. Kani proof mutation: removing the `freeze_action` down-only guard\nmakes\n   `proof_checksum_basis_same_converged_history_same_token` FAILED\n   (`assert_failed_inner`, restored after the run).\n2. Kani proof mutation: removing the `fold_token` `floor <= frame` guard\nmakes\n`proof_checksum_basis_token_unchanged_below_boundary` FAILED on the\nassertion\n   (restored after the run).\n3. Differential unit test\n`old_additive_floor_multiset_diverges_from_converged_token`: the\npre-#563\n   multiset token differs from the converged single-term token (#562).\n4. Negative result: the first extraction used `#[derive(Default)]`,\nwhich gave\n`fold_floor = 0`; the hot-join cap test failed on `basis.is_valid()`. A\nmanual\n   `Default` with `Frame::NULL` fixed it; 9/9 basis tests then passed.\n\n**Local Kani note:** the devcontainer's active Kani is 0.68.0 while\n`.kani-version` pins 0.67.0, and 0.68 adds a pre-existing lint in\n`src/sync_layer/mod.rs` under `deny(warnings)`. The local runs used\n`RUSTFLAGS=\"--cap-lints=allow\"`; no lint allowance was committed, and CI\nruns\nthe 0.67.0 pin.\n\n## Risks and Rollback\n\n- **Risk:** the extraction changes field access paths in ~70 test sites;\nthe\ncharacterization tests and the full suite guard it. No public API, wire,\nor\n  serialization change.\n- **Risk:** the TLA model is bounded (2 peers, 2 frames) and does not\nmodel the\nfolded/adopted basis exception or the 64-bit collision bound; those stay\n  documented as scope, not proved properties.\n- **Risk:** the pure Kani kernels do not cover the BTreeMap construction\nitself;\nthe cap characterization test and the `adopt` proof cover the map\ninputs.\n- **Rollback:** revert this PR; the tracker methods return to\n`p2p_session.rs`, the Kani/TLA registrations are removed, and the\nmanifest\n  returns to the stale residual.\n\n## Post-review additions\n\n- `ChecksumReport::basis_token` and `SyncHealth::InSync` now describe\nthe\nconverged-boundary token and rewrite clearing. `src/network/messages.rs`\nis\nalso mapped to `double-failure-relay`, so the manifest carries a\none-month,\nnamed waiver for that doc-only path; `checksum-basis` is updated by the\nnew\n  spec/proofs in the same diff.\n- `PLAN.md` removes the completed #572 item and leaves `In progress`\nempty.\n\n## Related Issues\n\n- Fixes #572\n- #589 (post-merge model corrections, merged in #591)\n- Tracking: #580",
          "timestamp": "2026-11-26T21:34:29Z",
          "tree_id": "b0b18060347acf2d25cf5065239f04750ca97810",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4c2d33f4fbc0b0f976869a92e43295569f7004f9"
        },
        "date": 1795729508375,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 108,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 127,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 198,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 229,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 348,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 130,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 197,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 252,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 272,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 342,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 504,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 270,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 332,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 456,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 626,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 346,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 577,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 814,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 52,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 181,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 749,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35975,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 174933,
            "range": "± 859",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "7b695d16dd9ab9a124955209d5807d7dd5541833",
          "message": "verification: extract and prove the coordinated-drop terminal epoch table (#574) (#595)\n\n## Description\n\nExtracts the coordinated-drop terminal-attempt epoch map from\n`P2PSession` into a\n`pub(crate)` state machine and machine-checks its transition kernels.\nThis is #574 in the\napproved proof-drift queue (#580); it changes no public API, wire\nformat, or behavior.\n\nThe old map lived inline in `src/sessions/p2p_session.rs` and was pinned\nonly by prose and\ndeterministic tests. `docs/specs/formal-spec.md` claimed\n`AtMostOneCommittedCut` survives\n\"without a new model\" while the map invariant was unproven. This PR:\n\n- Adds `src/sessions/terminal_epoch.rs` with `CanonicalTargetSet`,\n`TerminalEpochKey`,\n`TerminalEpochEntry`, `TerminalEpochTable`, `TerminalEpochRecord`,\n`EpochAdmission`, and the pure\nkernels `advance_next`, `epoch_generation_is_current`,\n`epoch_space_is_retained`,\n  `canonicalize_handles`, and `epoch_admission`.\n- Moves the epoch lookup, insertion, pruning, capacity refusal, and\nadmission decision behind the\ntable. The session keeps only its local-generation and target-generation\ngates.\n- Adds five registered Kani harnesses on the real module functions:\n  - `proof_terminal_epoch_next_is_monotone`\n  - `proof_terminal_epoch_one_ahead_does_not_swallow_current`\n  - `proof_terminal_epoch_at_most_two_generations_per_target_set`\n-\n`proof_terminal_epoch_fallback_adoption_is_bounded_and_only_when_empty`\n  - `proof_terminal_epoch_entry_targets_match_key_handles`\n- Updates `formal-spec.md` to drop the unqualified \"without a new model\"\nclaim and cite the five\nkernels; the statement is now that the epoch is an admission filter over\nthe same commit path.\n- Updates the verification manifest: `terminal-epoch` moves from\n`unmodeled` to `bounded`, the\n`terminal-epoch-proof` residual closes, and the five harnesses + four\ntable tests are mapped.\n\n**Kani scope, stated plainly.** CBMC cannot model the bounded\n`BTreeMap<TerminalEpochKey, TerminalEpochEntry>` in budget: a one-entry\ninsert with heap `Vec` keys\nran for more than 30 minutes before I stopped it. The harnesses\ntherefore verify the load-bearing\ntransition kernels on production functions, including the production\n`EpochSpaceIdentity` type that\nis the authority component of `TerminalEpochKey` and is compared by the\nmap through its derived\n`Eq`/`Ord`. Table-level Rust tests cover the full key composition,\nexact-key lookup, canonical-order\nsharing, entry-target refresh, pruning, capacity refusal, and\nno-epoch-reuse. This is the stop\ncondition the issue allows (\"prove the key/admission helper and keep the\nmap construction\nconcrete\"); the module documents the split and the manifest carries the\nexplicit\n`terminal-epoch-key-ord` residual for the full-key/map layer rather than\nclaiming it is\nKani-proved.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: docs/specs/verification-manifest.toml + five Kani\nharnesses` — `terminal-epoch` is\nnow `bounded`; `model-impact.py affected --base origin/main` reports a\npresent verification\n  update.\n- [ ] `waived: <reason + approver>`\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: the old\nhandles-only identity fails\n`proof_terminal_epoch_one_ahead_does_not_swallow_current` (recorded\nbelow), and reverting `coordinator_generation` out of the production key\nfails both table tests.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** — no\n`unwrap`/`expect`/`panic!` in production; all\n  fallible paths return `Result`, and slice access uses `get`\n- [x] I have added tests that prove my fix is effective or my feature\nworks — 9 table tests plus 5\n  Kani harnesses; the targeted mutation run is recorded below\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly — `formal-spec.md`\nv1.8, regenerated wiki mirror\n  and alignment table\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nN/A, `pub(crate)` refactor\n  with no public API or behavior change\n- [ ] I have updated relevant examples in the `examples/` directory —\nN/A\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `src/sessions/terminal_epoch.rs`: 9 unit tests covering separate\ncurrent/one-ahead epochs,\ncanonical order/dedup sharing, behind-era pruning, the two-generation\nbound over eight eras,\nstale-target reclamation, capacity refusal, bounded/empty-state fallback\nadmission, direct\n`advance_next` behavior, and direct sort/dedup/descending/clamp\nbehavior.\n- `scripts/verification/verify-kani.sh`: five Tier 1 harnesses\nregistered.\n- `src/sessions/p2p_session.rs`: existing epoch/fallback tests\nunchanged; only the internal\n  `.terminal_epochs.len()`/key access adapts to the table API.\n\n**Commands and observed output:**\n\n```text\ncargo nextest run --workspace --features tokio,json,hot-join\n  Summary [38.676s] 3802 tests run: 3802 passed, 77 skipped\n\ncargo kani --harness proof_terminal_epoch_\n  Complete - 5 successfully verified harnesses, 0 failures, 5 total\n  (per-harness Verification Time 0.092s-2.799s)\n\n./scripts/verification/check-kani-coverage.sh\n  SUCCESS: All 136 Kani proofs are covered in tier lists.\n\ncargo test --doc\n  test result: ok. 160 passed; 0 failed; 51 ignored\n\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n  Finished (no warnings)\n\ncargo check --target wasm32-unknown-unknown --no-default-features\ncargo check -p wasm-browser-smoke --features hot-join --target wasm32-unknown-unknown --lib --tests\ncargo check --target wasm32-unknown-emscripten --no-default-features\n  all pass\n\ncargo kani --only-codegen\n  Finished (Kani cfg compile passes)\n\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix\n  All agent preflight checks passed.\n\npython3 scripts/verification/model-impact.py affected --base origin/main\n  terminal-epoch [bounded] ... verification update: present (exit 0)\n```\n\n**RED control (exact failure):**\n\n```text\n# production key reverted to handles + coordinator only (old #525 identity)\nFAIL sessions::terminal_epoch::tests::current_and_one_ahead_eras_keep_separate_epochs\n  left: 7\n right: 3\nFAIL sessions::terminal_epoch::tests::table_prunes_a_behind_era_when_the_local_view_advanced\n  left: 1\n right: 0\nSummary [0.094s] 2 tests run: 0 passed, 2 failed\n\n# Kani kernel reduced to the old handles-only identity\nCheck 4: ...proof_terminal_epoch_one_ahead_does_not_swallow_current.assertion.1\n  - Status: FAILURE\nVERIFICATION:- FAILED\nComplete - 0 successfully verified harnesses, 1 failures, 1 total.\n```\n\nBoth pass again once the generation is restored.\n\n**Mutation testing:**\n\n- Existing #525 evidence retained: 22 caught, 8 unviable, 0 missed on\nthe same helpers.\n- First run on the extracted file: 64 mutants, 30 caught, 19 unviable,\n15 missed. All 15 survivors\nwere in `advance_next` (3) and `canonicalize_handles` (12); the\ncanonicalization survivors\nexposed that the table tests could pass with the same broken\ncanonicalization on both sides.\n- Hardening: added direct `advance_next` and `canonicalize_handles`\ntests (unsorted, duplicate,\ndescending, already sorted, single, empty, and clamped inputs) and\nreplaced the hand-written max\n  comparison with `std::cmp::max`.\n- Final focused run on the two changed kernels:\n\n  ```text\n  cargo mutants -f src/sessions/terminal_epoch.rs \\\n-F 'advance_next|canonicalize_handles' --cargo-test-arg terminal_epoch \\\n    --baseline=skip -j4\n  Found 20 mutants to test\n  20 mutants tested in 8m: 14 caught, 6 unviable\n  ```\n\nThe rest of the file was unchanged by the hardening and stayed at 30\ncaught / 19 unviable from\nthe full-file run. The review-added `record` generation guard was\nchecked separately: removing\nthe `!` makes `record_ignores_a_generation_outside_the_local_pair` fail\n(`1 failed`), and restoring it passes. The surviving-class tests were\nalso verified directly\nagainst the mutated code (for example `index -= 1` -> `index += 1`\nproduced\n`left: Some([3, 1, 2, 4])` against `right: Some([1, 2, 3, 4])` before\nthe descending fixture).\n\n**Manual testing performed:**\n\n- None beyond the command suite above; the change is an internal\nextraction with no runtime\n  behavior change.\n\n## Risks and Rollback\n\n- **Risk:** the table's `BTreeMap` mechanics are not Kani-verified.\n**Mitigation:** table tests pin\nexact-key lookup, canonical-order sharing, pruning, capacity refusal,\nand no-epoch-reuse, and the\nexisting deterministic eviction/replay, abort, and fallback tests are\nunchanged and green.\n- **Risk:** `canonicalize_handles` is a hand-written O(n²) sort instead\nof `sort_unstable`.\n**Mitigation:** target sets are bounded by the roster (single-digit to\nlow-double-digit handles),\nthe kernel is exhaustively proof-checked for a three-handle set, and\ndirect tests cover\n  unsorted/duplicate/descending/clamped inputs.\n- **Rollback:** revert this PR; the module is `pub(crate)` and the wire\nformat is untouched, so no\n  migration or state cleanup is needed.\n\n## Diff size\n\n+1049/−171 (878 net), above the ~400-line guidance and below the 1,000\nstop. The new module is 896\nlines including five Kani proofs and nine tests; the production move is\nclose to neutral after\nremoving the old inline map. Splitting would leave an unproven\nintermediate table or a proof-only\nPR, so extraction, kernels, and tests stay together as #574 specifies.\n\n## Fresh-context review follow-up\n\nA read-only fresh-context reviewer audited the first head against\n`origin/main`; no behavior drift,\npublic API/wire change, zero-panic violation, or weakened test was\nfound. All six actionable items\nare applied in `6c44938d`:\n\n1. Regenerated the stale wiki mirror (the `Script Tests & Wiki Dry-Run`\nfailure).\n2. Made the coordinator/generation identity a production field of\n`TerminalEpochKey`\n(`EpochSpaceIdentity`, compared by the map via derived `Eq`/`Ord`) and\npointed the Kani harness at\nthat type. Removing the generation from the production identity fails\nthe harness (recorded\nbelow). The full-key/`BTreeMap` layer stays a manifest residual with\nmutation-tested table\n   tests.\n3. Added reverse-membership to the canonicalization proof and a table\ntest for entry-target refresh\n   across a target-generation change.\n4. Avoided the extra participant-prepare key lookup (`local_is_authority\n&& ...`).\n5. Corrected the table-test location in `formal-spec.md`.\n6. Made the two-generation bound a `record` invariant (ignore\nout-of-local-pair generations) with a\n   discriminating test.\n\n**Production identity RED control** (generation removed from\n`EpochSpaceIdentity`):\n\n```text\nCheck 3: core::panicking::assert_failed_inner.assertion.1\n  - Status: FAILURE\nSUMMARY: ** 1 of 41 failed\nVERIFICATION:- FAILED\nComplete - 0 successfully verified harnesses, 1 failures, 1 total.\n```\n\nRestoring the field makes all five harnesses pass again.\n\n## Related Issues\n\nCloses #574. Tracking queue: #580.",
          "timestamp": "2026-11-27T00:54:52Z",
          "tree_id": "9c14d959defa6965c9ad210b05224d69e127df61",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7b695d16dd9ab9a124955209d5807d7dd5541833"
        },
        "date": 1795741594666,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 129,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 75,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 129,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 125,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 181,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 293,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 222,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 339,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 516,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 104,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 132,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 161,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 207,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 264,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 361,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 366,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 433,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 619,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 284,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 383,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 544,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 682,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 590,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1008,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1524,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 234,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 911,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 44670,
            "range": "± 148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 206462,
            "range": "± 706",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "7df920036ced927f522969b403d2497147b0315e",
          "message": "refactor: extract ReadyTranscripts from p2p_session (#576) (#596)\n\n## Description\n\nExtracts the coordinated-drop `Ready` bookkeeping from `P2PSession` into\na\n`pub(crate)` `ReadyTranscripts` typestate in\n`src/sessions/ready_transcripts.rs`.\nThe struct now owns the locked cut digest, the locked and provisional\ntranscripts, and the counted set. `Provisional` and `Locked` transcripts\nare\ndistinct types, the counted set is private, and only promotion against\nthe\nlocked digest can count a provisional report. That makes the #529\ninvalid state\nunrepresentable rather than merely tested: a non-authority `Ready`\nreceived\nbefore the digest is locked stays provisional and never contributes to\nthe\nstrict-majority quorum.\n\nThis is phase 2 of #576 and follows the merged `checksum_basis` (#572)\nand\n`terminal_epoch` (#574) extractions. It adds three Kani harnesses on the\nreal\nmodule functions, nine module characterization tests, and keeps the\nsession-level authority and quorum decisions in `p2p_session`. The lock\nowns\nthe selected cut as well as the digest, so a matching digest under\nanother cut\nis rejected before any state changes.\n\nNo public API, wire, protocol, or behavior change. The admission,\npromotion,\ncommit-adoption, resync, and retransmission paths preserve their\nexisting\nordering and relay decisions.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: Kani + manifest + formal spec` — `provisional-ready`\nmaps the new\n`ready_admission`, `admit`, `lock_digest`, and `promote_matching`\nsymbols to\n  three Kani proofs, module tests, and the existing\n  `CoordinatedReadyDigest.tla` model. `model-impact check` passes.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below).\n\n**RED mutation:** flipping the admission guard to `None if !authority =>\nCount`\n(the #529 rule) makes 7 targeted tests fail, including all three\n`p2p_session` integration tests, and makes\n`proof_ready_transcripts_promotion_requires_matching_digest` fail at the\nfirst assertion. The mutation was restored and the file sha256\nre-checked.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n(`docs/specs/formal-spec.md`,\n`docs/specs/verification-manifest.toml`,\n`docs/specs/spec-divergences.md`)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot\napplicable: internal extraction, no public API or user-observable\nbehavior\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `sessions::ready_transcripts::tests` (9 module tests): provisional\nadmission,\n  mismatch discard, locked-digest conflict, wrong-cut conflict,\nparticipant-retry conflict, pre-lock count refusal, commit-adoption\nordering,\n  resync cut/digest rules, and locked-transcript ordering.\n- 12 targeted integration tests pass, including\n  `non_authority_ready_cannot_lock_the_digest_or_count`,\n\n`matching_provisional_ready_is_promoted_when_authority_locks_the_digest`,\nand\n\n`local_history_locks_the_digest_despite_a_conflicting_provisional_ready`.\n\n**Evidence (exact commands):**\n\n```text\ncargo fmt --all -- --check                          PASS\ncargo clippy --workspace --all-targets --features tokio,json\n                                                    PASS (no warnings)\ncargo tfull                                        3810 passed, 0 failed, 77 skipped\ncargo nextest run --workspace --features hot-join,tokio,json\n                                                   3811 passed, 0 failed, 77 skipped\ncargo test --doc                                   160 passed, 0 failed, 51 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n                                                    PASS\ncargo check --target wasm32-unknown-unknown --no-default-features\n                                                    PASS\ncargo check --target wasm32-unknown-emscripten --no-default-features\n                                                    PASS\npython3 scripts/api/public_api_census.py --check   PASS (2779 symbols)\n./scripts/verification/verify-tla.sh CoordinatedReadyDigest\n                                                   PASS (2 passed, 0 failed)\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix\n                                                   PASS (all checks)\npython3 scripts/hooks/check-plan-hygiene.py        PASS\n```\n\n**Kani (Kani 0.68.0 local; repository pin 0.67.0 runs the same harnesses\nin CI):**\n\n```text\nproof_ready_admission_count_requires_authority_or_lock       SUCCESSFUL\nproof_ready_transcripts_provisional_never_counts             SUCCESSFUL\nproof_ready_transcripts_promotion_requires_matching_digest   SUCCESSFUL\n```\n\nThe local Kani invocation needed\n`RUSTFLAGS=\"-A semicolon-in-expressions-from-non-local-macros\"` because\nthe\npinned repository toolchain and the locally installed Kani nightly\ndisagree on\nthat pre-existing lint; no repository code suppresses the lint.\n\n**Mutation evidence:**\n\n```text\nmutated: None if !authority => Admission::Count\ncargo nextest run -E 'test(/ready_transcripts|non_authority_ready|provisional/)'\n  12 tests run: 5 passed, 7 failed\ncargo kani --harness proof_ready_transcripts_promotion_requires_matching_digest\n  VERIFICATION: FAILED (assertion failed: ready.admit(... false).is_ok())\nrestored: sha256 279d5f03... matches the pre-mutation copy\n```\n\n## Risks and rollback\n\n- **Risk:** the extraction keeps `Ready` relay decisions in the caller;\na\n  missed relay would delay convergence. The admission path returns\n`newly_locked || newly_recorded`, and the full 3,810-test suite plus the\n  focused integration tests pass.\n- **Residual risk:** the `BTreeMap` composition, certificate-adoption\nordering,\nand the session-level authority decision are module/integration tested,\nnot\nKani-proved; the manifest records this as `ready-transcript-map` (review\nby\n  2027-02-01).\n- **Rollback:** revert this squash commit. It changes no persistent\nstate,\nwire format, or public API, so a revert restores the inline bookkeeping\n  without migration.\n\n## Related Issues\n\nRelates to #576 (phase 2: `ready_transcripts`). Refs #529 and #530 for\nthe\nprovisional-`Ready` gate. The earlier phases are #572 (`checksum_basis`)\nand\n#574 (`terminal_epoch`).",
          "timestamp": "2026-11-27T02:47:10Z",
          "tree_id": "673a1151cb6d99e3261837be56e81aa6fe337cf1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7df920036ced927f522969b403d2497147b0315e"
        },
        "date": 1795748396955,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 191,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 292,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 353,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 548,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 257,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 310,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 399,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 481,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 574,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 767,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 329,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 455,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 647,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 821,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 421,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 689,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 980,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 35,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 62,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 238,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1053,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49790,
            "range": "± 395",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 232086,
            "range": "± 2047",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "d76bf3b295ad539ef6cefd7b40d00bd1a9ba7cb2",
          "message": "test: bound the ReadyTranscripts promotion proof (#597) (#598)\n\n## Description\n\nFixes the red `main` at `7df92003` (CI - Verification / Kani Tier 1).\nThe new\n`proof_ready_transcripts_promotion_requires_matching_digest` harness\ncarried two fully symbolic\n`u64` digests through three BTree collections at the default `unwind(8)`\nbound. CBMC spent 480.6 s\nand hit the 300 s per-proof timeout; the harness itself reported\n`VERIFICATION:- SUCCESSFUL`, so\nthis is tractability, not a counterexample.\n\n- Lower the harness bound to `unwind(4)`: the harness stages at most one\nentry in each of the three\nBTree collections, so their drop/navigation loops unroll three times and\nthe `#[kani::unwind(4)]`\nloop assertion holds. Local solve drops from >420 s (killed) to 30.8 s.\n- Move the collection-aware harness from `TIER1_PROOFS` to\n`TIER2_PROOFS`. Tier 1 is defined as\n`<30 s each`; 30.8 s local is ~57 s on CI at the measured 1.86x local/CI\nratio, so Tier 2\n(30 s-2 min, 300 s per-proof budget) is the honest classification. The\ntwo pure kernels stay in\n  Tier 1.\n- No production code, behavior, wire format, or public API change. The\nharness keeps the same two\n  symbolic `u64` inputs and the same assertions.\n\nSession: `ses_de5049797ffeJI52U1KsRjM8PE` (red-main fix-forward).\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: Kani harness + tier registration` — the\n`provisional-ready` promotion harness bound\nand registration are updated; `python3\nscripts/verification/model-impact.py affected --base\norigin/main` reports no mapped production impact, and `model-impact.py\ncheck` passes.\n- [ ] `waived: <reason + approver>` — not applicable\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below).\n\n**RED mutation:** removing the digest-equality guard in\n`promote_matching` (so any provisional\nreport with the selected cut counts) makes the harness fail 1 of 3,492\nchecks at\n`\"the provisional report counts only when its digest matches the lock\"`\n(`src/sessions/ready_transcripts.rs:448`, 26.9 s solve). The mutation\nwas restored; the committed\ndiff contains only the unwind bound/comment and the tier registration.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks — the existing harness is\n  the test; its RED mutation and restored green are recorded above.\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly — the harness's\n`#[kani::unwind]` rationale is\n  documented in place; no user-facing docs describe tiers.\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot applicable: internal\n  verification tooling, no public API or behavior.\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable.\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- No new test cases. The `provisional-ready` promotion harness keeps its\ntwo fully symbolic `u64`\ninputs and all assertions (match counts, mismatch is discarded not\nrelabeled, wrong cut is\n  rejected); only the unwind bound changes.\n\n**Evidence (exact commands):**\n\n```text\ncargo fmt --all -- --check                                      PASS\ncargo c (clippy --workspace --all-targets --features tokio,json) PASS (no warnings)\ncargo tf                                                        3009 passed, 512 skipped\ncargo tfull                                                     3810 passed, 0 failed, 77 skipped (54 s)\ncargo test --doc                                                160 passed, 51 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n                                                                PASS\ncargo check --target wasm32-unknown-unknown --no-default-features PASS\ncargo check -p wasm-browser-smoke --features hot-join --target wasm32-unknown-unknown --lib --tests\n                                                                PASS\n./scripts/verification/verify-kani.sh --quick --tier 1          77 passed, 0 failed (263 s)\n./scripts/verification/verify-kani.sh --quick --tier 2 --part 1 --parts 6\n                                                                7 passed, 0 failed (62 s; includes the moved harness)\n./scripts/verification/verify-kani.sh --quick --harness proof_ready_transcripts_promotion_requires_matching_digest\n                                                                1 passed, 0 failed (37 s)\n./scripts/verification/check-kani-coverage.sh                   139 / 139 proofs registered\npython3 scripts/verification/model-impact.py check              OK (11 components)\nbash scripts/ci/check-shell-portability.sh                      PASS (51 scripts)\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix PASS\npython3 scripts/hooks/check-plan-hygiene.py                     PASS\n```\n\n**Mutation evidence:**\n\n```text\nmutated: if transcript.cut() == lock.cut { ... }      (digest-equality guard removed)\n./scripts/verification/verify-kani.sh --quick --harness proof_ready_transcripts_promotion_requires_matching_digest --verbose\n  EXIT 1, 1 of 3492 checks failed\n  Failed Checks: \"the provisional report counts only when its digest matches the lock\"\n  src/sessions/ready_transcripts.rs:448, Verification Time: 26.9 s\nrestored: `git diff` contains only the 11 insertions / 2 deletions described above\n```\n\nKani tiers are push-only (`if: github.event_name != 'pull_request'` in\n`.github/workflows/ci-verification.yml`); the PR's `Kani cfg Compile`\njob type-checks the harness,\nlocal Tier 1, Tier 2 part 1/6, and the single-harness run cover it here,\nand main CI executes every\ntier immediately after merge.\n\n## Risks and rollback\n\n- **Risk:** Kani tiers are push-only, so pull-request CI does not\nexecute the harness. It remains\ntype-checked by `Kani cfg Compile`, locally verified at the same bound\n(Tier 1, Tier 2 part 1/6,\nand the single-harness run), and main CI runs every tier after merge. If\nCI measures over\n2 minutes, a follow-up can re-tier to Tier 3; the 300 s per-proof budget\nstill applies.\n- **Residual risk:** the harness's `unwind(4)` assumes the one-entry\nstaging documented in the\ncomment. A future harness that stages more entries must raise the bound;\nthe unwinding assertions\n  fail loudly if it does not.\n- **Rollback:** revert the squash commit. No persistent state, wire\nformat, or public API changes.\n\n## Related Issues\n\nFixes #597. Relates to #576 (phase 2 kernel extraction) and #596 (the\nmerge that introduced the\nharness). Refs #529 for the provisional-`Ready` gate.",
          "timestamp": "2026-11-27T03:46:57Z",
          "tree_id": "8ce21258b934c3eb8d752887c46c05832338ed99",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d76bf3b295ad539ef6cefd7b40d00bd1a9ba7cb2"
        },
        "date": 1795751974534,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 147,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 206,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 313,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 380,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 568,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 176,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 208,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 277,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 333,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 411,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 581,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 786,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 324,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 442,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 625,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 800,
            "range": "± 39",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 416,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 678,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 983,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 227,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1038,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49134,
            "range": "± 275",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231663,
            "range": "± 791",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "cb13bd864c622d2cd0ba939fca6aa567708af0e9",
          "message": "verification: classify Z3 proof strength and fix summary counts (#575) (#608)\n\n<!-- session: ses_de450524bffeNVAWmjAHNwSWnO started:\n2026-11-27T06:27:07Z -->\n\n## Description\n\nCompletes #575's classification deliverable. The stale desync claims\nwere already retired by #586\nand #591, and #572 added the code-linked Kani proofs; what remained was\nan honest classification of\nevery `z3_*` test and a durable check so the labels do not drift.\n\nThis PR adds a `[z3_proof_strength]` table to\n`docs/specs/verification-manifest.toml` and extends `model-impact.py\ncheck` to enforce it. All 66\ntests in `tests/verification/z3.rs` are classified exactly once (the\neight direct\nguard/premise restatements are `tautology`, not `model_only`):\n\n| Strength | Count | Meaning |\n| --- | --- | --- |\n| `code_linked` | 0 | executes production code or fails on a targeted\nproduction mutation |\n| `model_only` | 29 | a hand-written model of a production\nalgorithm/guard; not a code proof |\n| `witness_only` | 9 | asserts satisfiability/reachability only |\n| `tautology` | 28 | restates a premise/definition, or is a print-only\nsummary |\n\n**Headline finding:** no Z3 test is code-linked. The file never imports\nor calls\n`fortress_rollback`; it constructs `z3::ast::Int`/`Bool` models. The\nproduction controls for the\nchecksum-basis/desync properties are the Kani kernels\n(`ChecksumBasisTracker`,\n`ReadyTranscripts`, `TerminalEpochTable`) and the Rust differential\ntests named in the issue, for\nexample\n`delayed_pre_rewrite_checksum_report_does_not_relatch_after_a_rewrite`;\nthe other\nmodel-only rows have no control, as the rationale table records.\n\nThe PR also corrects `z3_verified_properties_summary`: it printed \"64 Z3\nproofs (plus 2 summary\ntests = 66)\", but the file has 62 non-summary tests and four summaries.\nThe group list now includes\nthe mesh-agreed split and the runtime-delay prose section it had\nomitted, the totals are 62\nnon-summary tests + 4 summaries = 66, and the labels no longer call\nevery non-summary test a\n\"proof\".\n\n### Size note\n\nThe hand-written diff is 393 insertions / 29 deletions. The manifest\ntable is the 66 mandatory\nclassifications plus the legend; the `model-impact.py` and test changes\nare the coverage\nenforcement. The issue calls for one classification and one durable\ncheck;\nsplitting the table from the check would leave half the contract\nunenforced.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`model-impact.py check` now also validates the classification table:\nevery `z3_*` test exactly once,\nvalid strength names, no duplicates, no unknown tests, and a\n`code_linked` entry mapped to a\ncomponent's `z3` list. `affected --base origin/main` reports no mapped\nproduction impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot changed: internal\nverification tooling and test prose only, no user-visible behavior or\nAPI change\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n```bash\n# Baseline (clean bd727782)\ncargo test --features z3-verification --test verification z3\n# test result: ok. 66 passed; 0 failed; 226 filtered out; finished in 0.21s\n\n# Manifest coverage and the new checks\npython3 scripts/verification/model-impact.py check\n# model-impact check: OK (11 components, 40 symbols, 76 artifacts)\npython3 scripts/verification/model-impact.py affected --base origin/main\n# No mapped verification impact (base origin/main).\npython3 scripts/verification/model-impact.py render --check\n# model-impact render: up to date\n\n# The checker's own regression tests\n.venv/bin/python -m pytest scripts/tests/test_model_impact.py -q\n# 82 passed\n\n# Summary edit and the whole Z3 suite\ncargo test --features z3-verification --test verification z3\n# test result: ok. 66 passed; 0 failed\n\n# Full gate\ncargo fmt --all -- --check                                      # clean\ncargo c                                                          # clean\ncargo tfull                                                      # 3810 passed, 77 skipped\ncargo test --doc                                                 # 160 passed, 51 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  # clean\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix # all checks passed\nnpx markdownlint <changed markdown> --config .markdownlint.json  # clean\ntypos <changed text files>                                       # clean\n```\n\n**RED mutation evidence.** In `compare_local_checksums_against_peers`,\nthe basis gate\n`if local_token != remote.pending_checksum_basis_token(remote_frame)`\nwas temporarily changed to a\nself-comparison that never skips, so every pending checksum is compared.\nUnder that mutation the\nZ3 suite stayed green (`66 passed`) while the Rust test\n`delayed_pre_rewrite_checksum_report_does_not_relatch_after_a_rewrite`\nfailed. The mutation was\nrestored with `git checkout -- src/sessions/p2p_session.rs`; `git diff`\nthen showed only `PLAN.md`\nand this branch's files. This is the non-binding-proof evidence the\nissue asked for: the Z3 rows\nare models, and the Rust test is the production control.\n\n**Tests added/modified:**\n\n- `scripts/tests/test_model_impact.py`: coverage (including `pub async`\nand same-line-attribute\ndeclarations), comment/string-literal exclusion, unknown test,\nduplicate, invalid strength,\n  missing table, and unmapped `code_linked` cases.\n- `tests/verification/z3.rs`: corrected the summary counts, added the\nomitted runtime/mesh groups,\nand changed the summary labels from \"proofs\" to \"tests\" (no test\ndeleted, skipped, or weakened).\n\n## Classification rationale\n\n<details>\n<summary>All 66 rows (strength, control, rationale)</summary>\n\n| Test | Strength | Control | Rationale |\n| --- | --- | --- | --- |\n| `z3_proof_input_delay_increase_preserves_monotonic_frames` |\n`model_only` | none | Models the delay-increase gap fill; the UNSAT is\ndefinitional substitution, so it documents the formula but cannot fail\nif production changes. |\n| `z3_proof_input_delay_decrease_is_rejected_mid_session` | `model_only`\n| none | Models the rejected decrease; the queued-frame order follows\nfrom the assumed `new < old` inequality. |\n| `z3_proof_pending_output_capacity_sufficient_for_gap_fill` |\n`model_only` | none | Models the per-endpoint capacity precheck; the\nUNSAT is the min-over-endpoints bound. |\n| `z3_proof_confirmed_frame_ignores_disconnected_players` | `tautology`\n| none | Models exclusion of mesh-agreed dropped slots; the proof\nrestates the min definition. |\n| `z3_proof_frozen_peer_input_is_constant_after_drop` | `tautology` |\nnone | Assumes the freeze implication it checks; the contradiction is\nimmediate, so it cannot catch a wrong freeze rule. |\n| `z3_proof_halt_and_continue_without_are_mutually_exclusive_policies` |\n`tautology` | none | Asserts both transition obligations as premises,\nthen asserts a violation; the UNSAT restates the premises. |\n| `z3_proof_frame_addition_bounded` | `model_only` | none | Valid\nnon-negative-addition arithmetic; it does not model Rust overflow or\nexecute `Frame`. |\n| `z3_proof_rollback_frame_valid` | `model_only` | none | Valid\nsubtraction arithmetic under the stated window; no production code\nexecutes. |\n| `z3_proof_frame_comparison_transitive` | `model_only` | none | Integer\ntransitivity; `Frame`'s derived `Ord` is not exercised. |\n| `z3_proof_circular_buffer_index_valid` | `model_only` | none | Modulo\nrange theorem; Z3 `%` is not Rust remainder for negative frames. |\n| `z3_proof_head_advancement_wraps` | `model_only` | none | Modulo range\ntheorem for the head advance. |\n| `z3_proof_head_wraparound_to_zero` | `tautology` | none | Constant\narithmetic on `INPUT_QUEUE_LENGTH - 1`; no symbolic state. |\n| `z3_proof_queue_length_invariant_add` | `model_only` | none | One-step\nlength bound; it assumes the add rule rather than reading it. |\n| `z3_proof_circular_distance_non_wrapped` | `witness_only` | SAT\nwitness | Only asserts that a valid non-wrapped state exists. |\n| `z3_proof_rollback_target_in_past` | `tautology` | none | Models the\n`first_incorrect < current` guard; the target is defined as the guard's\ninput. |\n| `z3_proof_skip_rollback_when_frame_equal` | `tautology` | none |\nMutual exclusion follows directly from `>=` and `<` on the same pair. |\n| `z3_proof_frame_zero_misprediction_skips_rollback` | `tautology` |\nnone | Both frames are fixed to 0; `0 >= 0` is constant arithmetic. |\n| `z3_proof_rollback_within_prediction_window` | `tautology` | none |\nThe premise is the window bound; the query negates the same bound. |\n| `z3_proof_saved_state_available` | `witness_only` | SAT witness | Only\nasserts that a rollback distance fits the stated slot count. |\n| `z3_proof_frame_delay_prevents_overflow` | `model_only` | none | Bound\narithmetic; the delay validator is not executed. |\n| `z3_proof_sequential_frames_with_delay` | `tautology` | none |\nSequential-frame arithmetic identity. |\n| `z3_proof_frame_delay_increase_monotone_gap_fill` | `model_only` |\nnone | Monotonicity follows from a positive delta; the production branch\nis not read. |\n| `z3_proof_frame_delay_decrease_rejected_preserves_state` | `tautology`\n| none | Assumes the rejected post-state, then proves it is unchanged;\ndocuments the branch contract. |\n| `z3_proof_pending_output_capacity_accepts_gap_fill_delta` |\n`model_only` | none | Capacity arithmetic under the stated precheck. |\n| `z3_proof_mesh_agreed_dropped_players_excluded_from_confirmed_min` |\n`model_only` | none | Models the mesh-agreed drop exclusion; the min\ndefinition is assumed. |\n| `z3_proof_confirmed_bound_below_same_instant_subset_overrides` |\n`model_only` | none | Non-trivial subset-min lemma; it explicitly\nexcludes the cross-time and N>=4 relay cases. |\n| `z3_proof_input_position_uniqueness_in_window` | `model_only` | none |\nModulo injectivity within a window; a genuine number-theory lemma. |\n| `z3_proof_complete_rollback_safety` | `witness_only` | SAT witness |\nOnly asserts that the combined preconditions are satisfiable. |\n| `z3_proof_prediction_threshold` | `tautology` | none | The query is\nthe XOR of complementary `>=`/`<` predicates; a decision partition. |\n| `z3_proof_frame_increment_safe` | `model_only` | none | A 24-hour\nframe bound compared with `i32::MAX`; no overflow model. |\n| `z3_proof_desync_detection_no_false_positives` | `tautology` | none |\nDefines detection as `local != remote`, assumes equality, then asserts\ndetection. |\n| `z3_proof_desync_detection_no_false_negatives_on_comparison` |\n`model_only` | gate precondition | Already labeled `model_only` in the\nsource; the same-basis gate is a precondition, not proved. |\n| `z3_proof_different_basis_is_never_compared` | `model_only` |\nsecond-solver latch check | Already labeled `model_only`; the gate is\ndefined in the model, and a second solver checks the latch expression. |\n| `z3_proof_checksum_comparison_guard` | `tautology` | none | Defines\n`guard = remote < confirmed`, assumes it, then asserts `remote >=\nconfirmed`. |\n| `z3_proof_pending_checksum_becomes_comparable` | `tautology` | none |\nThe premise `frames_advanced > pending - initial` is exactly the\nconclusion's arithmetic. |\n| `z3_proof_sync_health_state_transitions` | `model_only` | SAT\nwitnesses; no-clear mutation recorded in #591 | Models the transition\ntable with both unlatched rewrite outcomes; the table is hand-written,\nnot executed. |\n| `z3_proof_last_verified_frame_monotonic` | `tautology` | none |\nDefines the update as `max(current, comparison)` and then proves the max\nnever decreases. |\n| `z3_proof_invariant_checker_soundness` | `tautology` | none | Defines\nthe error as `any_desync`, assumes none, then asserts no error. |\n| `z3_proof_invariant_checker_completeness` | `tautology` | none |\nDefines the error as `any_desync`, assumes one, then asserts the error.\n|\n| `z3_desync_detection_proofs_summary` | `tautology` | none | Prints a\nsummary; no solver query or assertion. |\n| `z3_verified_properties_summary` | `tautology` | none | Prints counts\nand prose; no solver query or assertion. |\n| `z3_proof_input_queue_head_tail_bounds` | `model_only` | none | Modulo\nrange theorem for the head; tail advancement is out of scope. |\n| `z3_proof_input_queue_length_calculation` | `witness_only` | SAT\nwitness | Only asserts that a length in range exists. |\n| `z3_proof_sync_layer_confirmed_frame_invariant` | `model_only` | none\n| One-step inductive preservation; the base case and setter validation\nare out of scope. |\n| `z3_proof_sync_layer_saved_frame_invariant` | `model_only` | none |\nOne-step inductive preservation; sparse mode is out of scope. |\n| `z3_proof_saved_states_availability` | `witness_only` | SAT witness |\nOnly asserts that a modulo cell index exists. |\n| `z3_proof_first_incorrect_frame_bound` | `model_only` | none |\nOne-step preservation of `first_incorrect < current` across\n`advance_frame`. |\n| `z3_proof_prediction_window_bounded` | `witness_only` | SAT witness |\nOnly asserts that a bounded rollback state exists. |\n| `z3_proof_frame_discard_safety` | `model_only` | none | Modulo\ninjectivity for two frames inside the window; SAT-only conclusion. |\n| `z3_proof_fnv1a_single_byte_formula` | `witness_only` | SAT witness |\nAdmits it models addition instead of XOR; only SAT is checked. |\n| `z3_proof_fnv1a_determinism` | `tautology` | none | Assumes both\nstates start equal and asserts they are equal. |\n| `z3_proof_fnv1a_empty_input_identity` | `tautology` | none | Defines\nthe final state as the initial state, then asserts the identity. |\n| `z3_proof_fnv1a_incremental_consistency` | `tautology` | none |\nCompares two syntactically identical arithmetic expressions. |\n| `z3_proof_fnv1a_prime_properties` | `tautology` | none | Checks a\nconstant's parity; no symbolic input. |\n| `z3_proof_fnv1a_single_byte_no_collision` | `witness_only` | SAT\nwitness | Explicitly says it is not a collision proof; only distinct\nbytes exist. |\n| `z3_proof_fnv1a_value_always_64bit` | `witness_only` | SAT witness |\nThe assertion is satisfiable and documents the sign cast; no safety\nproperty. |\n| `z3_hash_proofs_summary` | `tautology` | none | Prints a summary; no\nsolver query or assertion. |\n| `z3_proof_pcg32_increment_always_odd` | `model_only` | none |\nArithmetic property of `2*stream + 1`; the production shift/or is not\nexecuted. |\n| `z3_proof_pcg32_state_transition_deterministic` | `tautology` | none |\nThe source calls it a mathematical tautology; identical expressions are\ncompared. |\n| `z3_proof_pcg32_state_transition_injective` | `model_only` | none |\nInfinite-precision injectivity; the mod-2^64 wrap that makes the\nargument work is not modeled. |\n| `z3_proof_pcg32_multiplier_is_odd` | `tautology` | none | Checks a\nconstant's parity; no symbolic input. |\n| `z3_proof_pcg32_default_increment_is_odd` | `tautology` | none |\nChecks a constant's parity; no symbolic input. |\n| `z3_proof_gen_range_threshold_valid` | `model_only` | none | Modulo\nrange theorem; the u32 wrapping arithmetic is modeled with integers. |\n| `z3_proof_gen_range_acceptance_probability` | `model_only` | none |\nNon-trivial arithmetic bound on the acceptance region; the RNG draw is\nnot modeled. |\n| `z3_proof_pcg32_different_seeds_different_states` | `model_only` |\nnone | Infinite-precision injectivity of the seed map; wrapping\narithmetic is not modeled. |\n| `z3_rng_proofs_summary` | `tautology` | none | Prints a summary; no\nsolver query or assertion. |\n\n</details>\n\n## Risks and Rollback\n\n- **Risk:** classification is a judgment; a reviewer may disagree with\nindividual rows. The checker\nenforces coverage and shape, not the correctness of the judgment.\nChanging a label is a normal\n  review edit to the manifest table.\n- **Risk:** a new `z3_*` test now fails `model-impact.py check` until it\nis classified. That is\n  intentional; the error names the test and the four accepted strengths.\n- **Risk:** the table is data, not a rendered report; the per-test\nrationale lives in this PR and the\nissue. The manifest table is the durable source of truth for the labels.\n- **Rollback:** revert this PR. No production behavior, wire format, or\npublic API changes; the\nmanifest returns to no table and `z3.rs` returns to the old summary\ntext.\n\n## Related Issues\n\n- Fixes #575\n- Tracking: #580\n- Code links already delivered by #572 (Kani), #586 and #591 (desync\nmodel corrections); no new\n  production proof is added here.",
          "timestamp": "2026-11-27T07:16:33Z",
          "tree_id": "5fa0ed1e38c4bb3393069c718016461cf8fd1aef",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cb13bd864c622d2cd0ba939fca6aa567708af0e9"
        },
        "date": 1795764530903,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 76,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 132,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 127,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 175,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 272,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 228,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 332,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 511,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 105,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 148,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 182,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 205,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 256,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 309,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 356,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 429,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 599,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 288,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 386,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 542,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 679,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 594,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1013,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1524,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 238,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 931,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 44667,
            "range": "± 212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 205632,
            "range": "± 4643",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "25e8020d1a5fd40c4f16b37f97b5ec5329a8566d",
          "message": "fix(sessions): recover confirmed inputs without advancing (#607) (#610)\n\n## Description\n\nA game can stop accepting local input while its last remote rows are\nstill in flight. Once those\noriginal rows arrive, `advance_frame()` returns\n`InvalidRequestKind::MissingLocalInput` because no\nlocal sample exists for the next frame, before it can build the\ncorrection requests. The confirmed\nrow is therefore never repaired or recorded, and the exported replay\nloses it (#607).\n\nThis adds `P2PSession::recover_confirmed_inputs`, the supported entry\npoint for that state. It\nservices the inputs already received, returns the same ordered\nrollback-correction requests an\nadvance would produce, records the newly confirmed prefix in the replay\nrecorder, and leaves the\nsession at the existing boundary. It never requires, registers, sends,\nor clears a local sample,\nand never advances the simulation.\n\nImplementation: `advance_frame` now delegates to a private\n`drive_frame(FrameDriveMode)`. The\n`Recover` mode gates only the local-input proof, local-input\nregistration/sending, and the\nsimulation-advance block. Every other effect — remote polling,\ndisconnect updates, checksum\ncomparison, confirmation folding, `adjust_gamestate`, spectator flush,\nreplay recording, and\n`set_last_confirmed_frame` — runs unchanged, so recovery cannot drift\nfrom the normal path.\n`advance_frame` behavior is unchanged and still returns\n`MissingLocalInput` without a local sample.\nRecovery also stays out of the prediction-window stall metric because it\nis not an advance, and it\nflushes endpoint messages queued by its checksum/spectator work after\nthe poll's own final flush.\n\nHot-join interactions are inherited: the N-peer paused repair path is\nreused, and the existing\nhost/joiner pause request sets are returned without advancing.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below) — N/A, no proof changed.\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` → `No mapped verification\nimpact (base origin/main).` `model-impact.py check` → OK (11 components,\n40 symbols, 76 artifacts).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly — `docs/replay.md`\n(\"Finalizing After Local Input Stops\") and the regenerated\n`wiki/Replay.md`\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory —\nN/A\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**RED evidence (before the fix):**\n\n```text\ncargo nextest run --features tokio,json,hot-join \\\n  -E 'test(advance_frame_without_local_input_cannot_finalize_withheld_confirmed_frame)'\n→ PASS as a characterization of the bug: advance_frame returned MissingLocalInput and the replay\n  stayed below 257 rows.\n```\n\nTargeted revert after the fix (recovery call replaced with\n`advance_frame` in the new test):\n\n```text\ncargo nextest run --features tokio,json,hot-join \\\n  -E 'test(recover_confirmed_inputs_finalizes_withheld_confirmed_frame)'\n→ FAIL: Error: InvalidRequestStructured { kind: MissingLocalInput }\n```\n\nThe file was restored byte-identically after the revert check.\n\n**Tests added:**\n\n- `recover_confirmed_inputs_finalizes_withheld_confirmed_frame` —\nasymmetric two-peer withheld-256\nshape, run for `SaveMode::EveryFrame` and `SaveMode::Sparse`; both peers\nrecover at boundary 257,\nserialize the replay, decode it, assert row 256 contains the original\ninputs, and play it back\n  without `ReplayDesync`.\n-\n`recover_confirmed_inputs_records_prediction_matching_row_without_rollback`\n— neutral control: the\ndelayed row repeats the prediction, so recovery requests no correction\nand does not increase\n  `rollback_count`, but still records the row.\n- `recover_confirmed_inputs_does_not_invent_the_withheld_row` — the row\nnever arrives;\n`confirmed_frame` stays 255, and the decoded replay has 256 rows with no\nplaceholder.\n- `advance_frame_does_not_finalize_without_the_recovery_call` — the old\npath still refuses with\n`MissingLocalInput` and exports only 256 rows, so the recovery call is\nrequired rather than\n  optional.\n- Repeated recovery is asserted to return no second load/advance, to\nkeep `current_frame` at 257,\n  and to leave the prediction-stall metric flat.\n\n```text\ncargo nextest run --features tokio,json,hot-join -E 'test(recover_confirmed_inputs)'\n  Summary: 3 passed, 0 failed\n```\n\n**Commands and observed output:**\n\n```text\ncargo fmt --all -- --check                                        clean\ncargo clippy --workspace --all-targets \\\n  --features hot-join,tokio,json,sync-send -- -D warnings         clean\ncargo tfull                                                       3814 passed, 77 skipped\ncargo test --doc                                                  160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps \\\n  --features hot-join,tokio,json,sync-send --document-private-items  clean\ncargo check --target wasm32-unknown-unknown --no-default-features   pass\ncargo check -p wasm-browser-smoke --features hot-join \\\n  --target wasm32-unknown-unknown --lib --tests                     pass\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix   all checks passed\npython3 scripts/api/public_api_census.py --check                   pass (snapshot updated)\npython3 scripts/verification/model-impact.py check                 OK\npython3 scripts/docs/check-links.py                                0 errors\nbash scripts/ci/check-doc-claims.sh                                SUCCESS\nnpx markdownlint CHANGELOG.md docs/replay.md wiki/Replay.md        clean\npython3 scripts/hooks/check-changelog-unreleased.py                pass\npython3 scripts/hooks/check-plan-hygiene.py                        pass\npython3 scripts/docs/check-wiki-consistency.py                     pass\n```\n\n`python3` in this container lacks pytest, so the repository preflight\nwas run with the checked-in\n`.venv/bin/python` (pytest 9.0.3); the preflight itself reported \"All\nagent preflight checks passed.\"\n\n**Manual testing performed:**\n\n- Read `drive_frame` against `adjust_gamestate`,\n`set_last_confirmed_frame`,\n`record_confirmed_inputs`, and `finalize_pending_replay_checksums` to\nconfirm the correction and\n  recording order is unchanged in `Recover` mode.\n- Confirmed the N-peer paused hot-join branch is the existing\nrepair-only path and the host pause\n  returns empty without advancing.\n\n## Size\n\n618 insertions / 71 deletions (547 net) across 8 files, above the\n500-line split guidance. The\nproduction driver change is ~80 new logic lines plus a rustfmt reindent;\n~381 lines are the new\nintegration tests (four controls, both save modes, serialized\ndecode/playback), and ~38 are the\nchangelog, replay guide, user-guide pointer, and wiki mirrors. Splitting\nthe tests would land an\nuntested public method; splitting the docs would leave a user-facing API\nundocumented. Recorded\nhere rather than split. The production diff is mostly the rustfmt\nreindent of the moved driver body plus the mode gates. The API, tests,\nchangelog, docs, and wiki\nmirror are one story; splitting would either ship an undocumented API or\ntests without the method.\n\n## Risks and rollback\n\n- Primary risk: `Recover` mode skips a shared side effect. Mitigation:\nthe mode gates only the three\nlocal-input/advance spots; every other effect is on the same path, and\nthe full suite plus the\n  repeated/neutral/withheld controls exercise it in both save modes.\n- API risk: an additive inherent method on `P2PSession`; no wire,\nprotocol, trait, or public type\nchange. Rollback: `git revert <merge commit>` restores the prior driver\nbyte-for-byte.\n- The Godot differential witness (`make replay-probes GODOT=...`) is\ntracked in Godot #256 and was\nnot re-run in this environment. The Rust-side acceptance is covered\nend-to-end, including a\nserialized decode-and-playback check; the wasm compile lanes ran\nlocally.\n\n## Explain-back (author)\n\n`recover_confirmed_inputs` is a mode of the existing advance driver, not\na parallel path. It polls\nand applies disconnect knowledge, runs the checksum pass, folds the\nconfirmed frame, calls\n`adjust_gamestate` on a misprediction, flushes spectators, records\nconfirmed inputs, and advances\n`last_confirmed_frame` exactly as `advance_frame` does. It differs in\nthree deliberate ways: it does\nnot prove or consume a local sample, it does not register/send one, and\nit does not call\n`sync_layer.advance_frame`. The correction therefore starts at the state\nbefore the mispredicted\nframe and ends at the boundary the session had already reached, leaving\n`current_frame` unchanged.\nThe replay exporter already knows how to refresh checksums for\nre-simulated frames; the new test\nserializes, decodes, asserts the recovered row's original inputs, and\nreplays the result with\nchecksum validation. The withheld control proves the method does not\ninvent a row, the neutral control proves a\nmatching prediction is recorded without a synthetic rollback, and both\nassert that recovery never\nrecords a prediction-window stall. Recovery also flushes endpoint\nmessages queued after the poll's\nfinal flush, so a recovery-only caller does not defer checksum or\nspectator traffic.\n\n## Related Issues\n\nFixes #607. The Godot-side witness is tracked by Godot #256.",
          "timestamp": "2026-11-27T18:01:06Z",
          "tree_id": "9ad25fb46eb50324dea1e8ad3ff6f02e16e21823",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/25e8020d1a5fd40c4f16b37f97b5ec5329a8566d"
        },
        "date": 1795803224217,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 354,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 524,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 257,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 309,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 398,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 479,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 574,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 764,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 350,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 462,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 644,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 811,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 417,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 690,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 981,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 247,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1116,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49788,
            "range": "± 259",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 235399,
            "range": "± 1343",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "6f792c6669c3ff0abf89a37ec7a756a9f672f0f5",
          "message": "refactor: extract coordinated-drop state and transition kernels (#576) (#613)\n\n## Description\n\nPhase 4 of #576. Extracts the coordinated-drop state model from\n`p2p_session` into a\n`pub(crate)` `src/sessions/coordinated_drop.rs` and moves the pure\nattempt transitions with it.\nThis is a behavior-preserving refactor: no public API, wire format,\nprotocol, or user-observable\nchange.\n\nWhat moved:\n\n- `CoordinatedDropState`, `CoordinatedDropAttempt`, fences, pending\ntarget commits, deferred and\nrejected prepares, unseen-commit evidence, terminal watermarks, donor\nannouncements, and the\n  backfill-plan type — with their existing bounds and docs.\n- `fallback_coordinator` (the first survivor after the deterministic\ncoordinator),\n`effective_coordinator` (acting-coordinator precedence),\n`reset_backfill_grid`, and the canonical\n  1 KiB `backfill_plan` arithmetic kernel.\n\n`p2p_session` keeps message handling, cut selection, quorum policy, and\na thin adapter that derives\n`T::Input`'s encoded width for the plan kernel. The old state types were\nonly referenced inside\n`p2p_session`; every field became `pub(crate)`, so call-site logic is\nunchanged beyond the moved\nkernels. `p2p_session.rs` loses 374 net lines (31 added, 405 deleted;\n436 total churn).\n\nThree registered Kani harnesses target the production kernels:\n\n- `proof_coordinated_drop_fallback_is_not_the_coordinator`\n- `proof_coordinated_drop_effective_coordinator_precedence`\n- `proof_coordinated_drop_backfill_plan_covers_every_frame` (bounded to\n1..=64-byte inputs,\n1..=8 targets, frames 0..=4096; asserts the exact ceiling chunk count,\nnot only coverage)\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: Kani + Rust tests` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nRED evidence (each mutation applied to the extracted kernel, run, then\nrestored byte-identically):\n\n| Mutation | Failing evidence |\n| --- | --- |\n| fallback returns the first participant | module test +\n`proof_coordinated_drop_fallback_is_not_the_coordinator` fail |\n| precedence prefers the deterministic coordinator | module test +\n`proof_coordinated_drop_effective_coordinator_precedence` fail |\n| chunk count uses truncating division | module test +\n`proof_coordinated_drop_backfill_plan_covers_every_frame` fail |\n| grid reset keeps buffered chunks |\n`reset_backfill_grid_clears_only_the_uninstalled_grid_identity` fails\n(the existing session test reuses the same chunk key and does not catch\nit) |\n| chunk count over-counts by one chunk |\n`backfill_plan_uses_one_kib_chunks_and_counts_the_inclusive_range` and\n`proof_coordinated_drop_backfill_plan_covers_every_frame` fail on the\nexact-ceiling assertion |\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: internal refactor)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Seven module characterization tests in\n`src/sessions/coordinated_drop.rs`:\n  `fallback_coordinator_is_the_first_survivor_after_the_coordinator`,\n  `effective_coordinator_prefers_the_acting_authority`,\n  `backfill_plan_uses_one_kib_chunks_and_counts_the_inclusive_range`,\n  `backfill_plan_splits_a_wide_frame_into_single_frame_chunks`,\n  `backfill_plan_rejects_a_zero_width_frame`,\n  `backfill_plan_rejects_a_range_that_ends_before_it_starts`, and\n  `reset_backfill_grid_clears_only_the_uninstalled_grid_identity`.\n- Three Kani harnesses listed above; no existing test was deleted,\nskipped, or weakened.\n\n**Manual testing performed:**\n\n```text\ncargo fmt --all -- --check                                          PASS\ncargo clippy --workspace --all-targets --features hot-join,tokio,json PASS\ncargo tfull                                                         3821 passed, 77 skipped\ncargo nextest run --workspace --features hot-join,tokio,json        3822 passed, 77 skipped\ncargo test --doc                                                    160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  PASS\ncargo check --target wasm32-unknown-unknown --no-default-features   PASS\ncargo check -p wasm-browser-smoke --features hot-join --target wasm32-unknown-unknown --lib --tests  PASS\n.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix    PASS\n./scripts/verification/check-kani-coverage.sh                       all 142 proofs covered\npython3 scripts/verification/model-impact.py check                  OK (11 components, 41 symbols, 86 artifacts)\n./scripts/verification/verify-tla.sh CoordinatorFailover            PASS (1s)\n./scripts/verification/verify-tla.sh CoordinatorFailoverCompeting   PASS (2s)\n./scripts/verification/verify-tla.sh CoordinatedPeerDrop            PASS (Fair + Faults companions)\n```\n\nKani (local 0.68.0 vs the repository 0.67.0 pin, `RUSTFLAGS='--cap-lints\nallow'` for a\npre-existing `sync_layer` const-assert lint; no lint suppression was\nadded):\n\n```text\nproof_coordinated_drop_fallback_is_not_the_coordinator          1 passed, 0 failed\nproof_coordinated_drop_effective_coordinator_precedence         1 passed, 0 failed\nproof_coordinated_drop_backfill_plan_covers_every_frame         1 passed, 0 failed\n```\n\nStructural characterization: after stripping `pub(crate) `, normalizing\ntwo\n`std::collections::BTreeSet` paths, and excluding the test-only\nadopted-epoch const that stays in\n`p2p_session`, the moved state block is identical to the original block;\nthe only rewrite is\n`Option::or_else` → the explicit two-option match, and the precedence\nproof pins it. Existing coordinated-drop tests: 20 passed before and 27\nafter (seven new\nmodule tests).\n\n## Review Readiness\n\n```text\nReview Readiness\n- Build/tests: PASS\n- WASM: PASS\n- Deep lane: PASS (Kani harnesses + TLA failover/drop companions)\n- Zero-panic: PASS (expects only in cfg(test)/cfg(kani))\n- Determinism: PASS (no production HashMap/Instant::now/random additions; one test fixture\n  uses `Instant::now()` for timestamps the reset must not touch)\n- Agent preflight: PASS\n- Error handling: PASS (checked arithmetic, Result-returning kernel)\n- Evidence: refactor characterization + targeted mutations\n- Oracle: PASS (no test or check weakened)\n- Boundary/e2e: PASS (full session suite)\n- Security: PASS (N/A: no untrusted-input or wire change)\n- Independent review: 1 Major + 6 Minor findings from the fresh-context pass; all fixed and\n  rechecked (see Resolution)\n- Explain-back: PASS\n- Structural: PASS (new single-responsibility module; p2p_session loses 374 net lines)\n- Docs/changelog/design: PASS (formal spec v1.11, manifest, wiki mirror; changelog N/A)\n```\n\n## Review Resolution\n\nA fresh-context reviewer audited the diff and the explain-back. No\nCritical findings. Its Major\nfinding (the reset test was missing from the manifest, so the generated\ndivergence table still\nsaid six tests) and the Minor findings (stale reset invariant in the\nlocal log, churn-vs-net line\ncount, incomplete structural-normalization note, overstated Kani bounds,\nstale \"state machine\nbelow\" comment, and the test-only `Instant::now` wording) are all fixed\nin the head commit. The\nreviewer's note that the OpenAI reverse-range finding is a false\npositive matches the reply on\nthat thread.\n\n## Risks and Rollback\n\n- Primary risk: a visibility change could let code outside the former\nmodule mutate state that was\npreviously file-private. Every moved item is `pub(crate)` only, and the\nmoved code is textually\n  identical; no new writer was added.\n- Residual: Kani covers the authority-selection and chunk-grid\narithmetic kernels, not the\nheap-backed attempt collections; those remain covered by the session\ntests and their\n  insertion-site bounds (recorded in the manifest).\n- Rollback: revert the merge commit. The module has no wire, data, or\npublic API surface.\n\n## Related Issues\n\nCloses #576. Tracking queue: #580.",
          "timestamp": "2026-11-27T20:27:27Z",
          "tree_id": "815dfd5c463ba0f3e4b3ad5be95e2d4f78009d15",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6f792c6669c3ff0abf89a37ec7a756a9f672f0f5"
        },
        "date": 1795811905233,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 95,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 44,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 126,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 189,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 244,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 59,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 137,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 154,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 199,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 229,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 272,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 322,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 174,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 225,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 304,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 383,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 83,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 639,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 969,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 21,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 113,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 424,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28904,
            "range": "± 327",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 138073,
            "range": "± 566",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "a4bdb6a52469458552315e8db2b51c66a2c2e48a",
          "message": "chore(deps): bump the cargo-godot-emscripten group in /tests/godot-emscripten with 2 updates (#603)\n\nBumps the cargo-godot-emscripten group in /tests/godot-emscripten with 2\nupdates: [godot](https://github.com/godot-rust/gdext) and\n[smallvec](https://github.com/smallvec/smallvec).\n\nUpdates `godot` from 0.5.5 to 0.5.6\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/godot-rust/gdext/releases\">godot's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v0.5.6</h2>\n<h3>🌻 Highlights</h3>\n<ul>\n<li>Compile-time improvements of user crates (reduction of\nmonomorphizations)</li>\n<li>Runtime improvements with variant marshalling</li>\n<li><code>unbind()</code> as a new API to make <code>self</code>\neligible for reborrowing</li>\n<li>Fixed crashes for object destructions, hot-reload with C++ code,\n<code>Debug</code> output</li>\n<li>Rudimentary support for visionOS</li>\n</ul>\n<h3>📚 Further reading</h3>\n<p><a\nhref=\"https://github.com/godot-rust/gdext/blob/master/Changelog.md#v056\">Changelog</a>.</p>\n<p>Git: <a\nhref=\"https://github.com/godot-rust/gdext/compare/v0.5.5...v0.5.6\">https://github.com/godot-rust/gdext/compare/v0.5.5...v0.5.6</a></p>\n<h3>👷 New Contributors</h3>\n<p><a href=\"https://github.com/rnazali\"><code>@​rnazali</code></a> <a\nhref=\"https://github.com/chokomancarr\"><code>@​chokomancarr</code></a>\n<a href=\"https://github.com/sixpolys\"><code>@​sixpolys</code></a> <a\nhref=\"https://github.com/Beliar83\"><code>@​Beliar83</code></a></p>\n</blockquote>\n</details>\n<details>\n<summary>Changelog</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/godot-rust/gdext/blob/master/Changelog.md\">godot's\nchangelog</a>.</em></p>\n<blockquote>\n<h2><a href=\"https://docs.rs/godot/0.5.6\">v0.5.6</a></h2>\n<p><em>22 November 2026</em></p>\n<h3>🌻 Features</h3>\n<ul>\n<li>Add <code>Array::resize_default()</code> (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1675\">#1675</a>)</li>\n<li>Add: visionOS platform support <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1695\">#1695</a>\n(<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1696\">#1696</a>)</li>\n<li>Add <code>unbind()</code> for reentrant scope (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1708\">#1708</a>)</li>\n</ul>\n<h3>📈 Performance</h3>\n<ul>\n<li>Compile-time changes due to monomorphization (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1677\">#1677</a>,\n<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1684\">#1684</a>,\n<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1688\">#1688</a>,\n<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1706\">#1706</a>)</li>\n<li>Rust-side <code>Variant</code> marshalling (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1600\">#1600</a>)</li>\n<li>Cheaper main-thread checks (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1689\">#1689</a>)</li>\n</ul>\n<h3>🧹 Quality of life</h3>\n<ul>\n<li>Add <code>track_caller</code> to variant conversions (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1698\">#1698</a>)</li>\n<li>Mark GodotInstance as a Core type (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1709\">#1709</a>)</li>\n<li>Allow prints of the form <code>godot_print!(&quot;Text {var}&quot;,\nvar = 2)</code> (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1716\">#1716</a>)</li>\n</ul>\n<h3>🛠️ Bugfixes</h3>\n<ul>\n<li>Handle object destruction during Godot-&gt;Rust call (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1671\">#1671</a>)</li>\n<li><code>Debug</code> for scripts: fix class, show script name (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1701\">#1701</a>)</li>\n<li>Fix hot reload with <code>libstdc++</code> involved (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1715\">#1715</a>)</li>\n</ul>\n<h3>🏗️ Maintenance</h3>\n<ul>\n<li>Harden <code>godot-ffi</code> crate (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1676\">#1676</a>)</li>\n<li>Various cleanups (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1678\">#1678</a>)</li>\n<li>Restructure and extend benchmarks (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1681\">#1681</a>)</li>\n<li>Improve benchmark methodology (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1683\">#1683</a>)</li>\n<li>Adapt <code>#[var(no_get)]</code> test to GDScript 4.8\nabort-on-error (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1685\">#1685</a>)</li>\n<li>Benchmarks: run separately from itest, reduce noise (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1687\">#1687</a>)</li>\n<li>Delete removed stub methods on GDScriptTextDocument (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1700\">#1700</a>)</li>\n<li>CI: test <code>codegen-full</code> against latest stable (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1702\">#1702</a>)</li>\n<li>Update Quaternion tests for Godot 4.8 (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1710\">#1710</a>)</li>\n</ul>\n<h3>📚 Documentation</h3>\n<ul>\n<li>Fix minor documentation in <code>connect_builder.rs</code> (<a\nhref=\"https://redirect.github.com/godot-rust/gdext/pull/1703\">#1703</a>)</li>\n</ul>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/a139167c33195f2e002dc29defb4a5b3216b74d8\"><code>a139167</code></a>\nv0.5.6 (with doc attributes)</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/a800399f6ae5017544a17bbb67e37c71168f404c\"><code>a800399</code></a>\nUpdate crate version: 0.5.5 -&gt; 0.5.6</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/a6318ab080aba694814962fcf09a398b09af3e2f\"><code>a6318ab</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1716\">#1716</a>\nfrom godot-rust/qol/print-format-args</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/395476db593eb1cd859336fbb43eb113e5ae6cfb\"><code>395476d</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1715\">#1715</a>\nfrom godot-rust/bugfix/linux-reload-libstdcxx</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/ec72605fbc4159799d28e0f883d6854b2da97659\"><code>ec72605</code></a>\nAllow prints of the form <code>godot_print!(&quot;Text {var}&quot;, var\n= 2)</code></li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/076eeb197df67ec6c693c47e6b1eaadaf80ef044\"><code>076eeb1</code></a>\nFix Linux hot reload with C++ dependencies</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/e5e01f2accfdd43e53774b38dd4e988fbbca897d\"><code>e5e01f2</code></a>\nHot-reload test: optionally link libstdc++ on Linux</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/0b680b4d59c4790d4673b2293110687d2e5261c7\"><code>0b680b4</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1708\">#1708</a>\nfrom godot-rust/feature/reentrant-scope</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/9d3349c69413d7f1741b5a0104649127945d97e2\"><code>9d3349c</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1709\">#1709</a>\nfrom Beliar83/godot_instance_fix</li>\n<li><a\nhref=\"https://github.com/godot-rust/gdext/commit/76fb45a9f7e7b128f9521a6485aee8996cf6d777\"><code>76fb45a</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/godot-rust/gdext/issues/1710\">#1710</a>\nfrom godot-rust/mtnc/quaternion-blending</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/godot-rust/gdext/compare/v0.5.5...v0.5.6\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `smallvec` from 1.16.5 to 1.16.6\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/smallvec/smallvec/releases\">smallvec's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.16.6</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>fix: point v1 repository metadata to smallvec/smallvec by <a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n<li>feat: update v1 by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/908\">smallvec/smallvec#908</a></li>\n<li>feat: update v1 release workflow and style by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/909\">smallvec/smallvec#909</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nmade their first contribution in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/347b5c346168f9648bf4298d6ed49deda7e18aeb\"><code>347b5c3</code></a>\nfeat: update v1 release workflow and style (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/909\">#909</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/d384c966b655fdfd1919d34ca8988c1a2e90fda3\"><code>d384c96</code></a>\nfeat: update v1 (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/908\">#908</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/432a701da44bdaefb0690174a093827ca549475e\"><code>432a701</code></a>\nfix: point v1 repository metadata to smallvec/smallvec (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/869\">#869</a>)</li>\n<li>See full diff in <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\n---------\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>\nCo-authored-by: wallstop <1045249+wallstop@users.noreply.github.com>",
          "timestamp": "2026-11-27T23:43:03Z",
          "tree_id": "f0b2e7a5a9cfc6dfc94646d33c88172db50a7a44",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a4bdb6a52469458552315e8db2b51c66a2c2e48a"
        },
        "date": 1795823714719,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 116,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 129,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 198,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 225,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 377,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 102,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 147,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 188,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 255,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 339,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 504,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 235,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 330,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 464,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 583,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 356,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 572,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 804,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 41,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 185,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 762,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36577,
            "range": "± 172",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179483,
            "range": "± 767",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "41f09398cc8e9c2e4ea53b3b96ff0987112f20cc",
          "message": "chore(deps): bump smallvec from 1.16.5 to 1.16.6 in /fuzz in the cargo-fuzz group (#600)\n\nBumps the cargo-fuzz group in /fuzz with 1 update:\n[smallvec](https://github.com/smallvec/smallvec).\n\nUpdates `smallvec` from 1.16.5 to 1.16.6\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/smallvec/smallvec/releases\">smallvec's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.16.6</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>fix: point v1 repository metadata to smallvec/smallvec by <a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n<li>feat: update v1 by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/908\">smallvec/smallvec#908</a></li>\n<li>feat: update v1 release workflow and style by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/909\">smallvec/smallvec#909</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nmade their first contribution in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/347b5c346168f9648bf4298d6ed49deda7e18aeb\"><code>347b5c3</code></a>\nfeat: update v1 release workflow and style (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/909\">#909</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/d384c966b655fdfd1919d34ca8988c1a2e90fda3\"><code>d384c96</code></a>\nfeat: update v1 (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/908\">#908</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/432a701da44bdaefb0690174a093827ca549475e\"><code>432a701</code></a>\nfix: point v1 repository metadata to smallvec/smallvec (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/869\">#869</a>)</li>\n<li>See full diff in <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\n[![Dependabot compatibility\nscore](https://dependabot-badges.githubapp.com/badges/compatibility_score?dependency-name=smallvec&package-manager=cargo&previous-version=1.16.5&new-version=1.16.6)](https://docs.github.com/en/github/managing-security-vulnerabilities/about-dependabot-security-updates#about-compatibility-scores)\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-11-27T23:43:35Z",
          "tree_id": "cdc15f8672bdcfc7c0883970d1feeef6654bf10f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/41f09398cc8e9c2e4ea53b3b96ff0987112f20cc"
        },
        "date": 1795823750357,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 104,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 74,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 115,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 177,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 210,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 250,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 305,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 162,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 203,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 285,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 360,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 358,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 596,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 895,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 108,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 413,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 26819,
            "range": "± 84",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 126037,
            "range": "± 375",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "66010d20019baa920a9b1eb1f8142d226e661226",
          "message": "chore(deps): bump smallvec from 1.16.5 to 1.16.6 in /loom-tests in the cargo-loom-tests group (#599)\n\nBumps the cargo-loom-tests group in /loom-tests with 1 update:\n[smallvec](https://github.com/smallvec/smallvec).\n\nUpdates `smallvec` from 1.16.5 to 1.16.6\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/smallvec/smallvec/releases\">smallvec's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.16.6</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>fix: point v1 repository metadata to smallvec/smallvec by <a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n<li>feat: update v1 by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/908\">smallvec/smallvec#908</a></li>\n<li>feat: update v1 release workflow and style by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/909\">smallvec/smallvec#909</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a\nhref=\"https://github.com/himanchalkaushale\"><code>@​himanchalkaushale</code></a>\nmade their first contribution in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/869\">smallvec/smallvec#869</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/347b5c346168f9648bf4298d6ed49deda7e18aeb\"><code>347b5c3</code></a>\nfeat: update v1 release workflow and style (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/909\">#909</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/d384c966b655fdfd1919d34ca8988c1a2e90fda3\"><code>d384c96</code></a>\nfeat: update v1 (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/908\">#908</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/432a701da44bdaefb0690174a093827ca549475e\"><code>432a701</code></a>\nfix: point v1 repository metadata to smallvec/smallvec (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/869\">#869</a>)</li>\n<li>See full diff in <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.5...v1.16.6\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\n[![Dependabot compatibility\nscore](https://dependabot-badges.githubapp.com/badges/compatibility_score?dependency-name=smallvec&package-manager=cargo&previous-version=1.16.5&new-version=1.16.6)](https://docs.github.com/en/github/managing-security-vulnerabilities/about-dependabot-security-updates#about-compatibility-scores)\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-11-27T23:43:46Z",
          "tree_id": "7aa17a4424ab8cd4538350d9f9578df58e34b165",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/66010d20019baa920a9b1eb1f8142d226e661226"
        },
        "date": 1795823980688,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 121,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 275,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 351,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 499,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 173,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 180,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 274,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 324,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 402,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 473,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 569,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 738,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 319,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 436,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 625,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 795,
            "range": "± 77",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 134,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 427,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 688,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1006,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 227,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1048,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48732,
            "range": "± 405",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231637,
            "range": "± 835",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "ccf6c079fe33502350da9c487dfd3fa882c89683",
          "message": "fix(deps): pin godot 0.5.5 for the wasm32 Emscripten fixture (#617)\n\n## Description\n\nRestores a green `main` after #603 bumped `godot` to 0.5.6.\n\nTwo independent regressions came from that merge:\n\n1. **wasm32 build.** godot-core 0.5.6 added Rust-side `Variant`\nmarshalling with an unconditional\n`repr(C, align(8))` layout. On a 32-bit target, `OpaqueVariant` is\n`align(4)`, so\n`static_assert_eq_size_align!(RustVariant, OpaqueVariant)` fails to\ncompile:\n`error[E0080]: evaluation panicked` (exit 101). The\n`variant-ffi-marshal` feature does not gate\nthe const assert, so there is no feature escape. `Godot Emscripten\nBrowser` passed on 6f792c6\n(godot 0.5.5) and fails on 66010d2 (0.5.6); the merge-group run failed\nthe same job before the\n   queue merged.\n2. **License contract.** `supply-chain/deny-godot-licenses.toml` moved\nto 0.5.6, but\n\n`scripts/tests/test_ci_security_workflow.py::test_license_exceptions_are_exact_and_lockfile_scoped`\nstill encodes 0.5.5, so `CI - Documentation` failed on every\ndocs-triggering commit after #603.\n\nThis change pins the fixture back to `godot = \"=0.5.5\"`, downgrades the\ngodot family in the fixture\nlockfile (keeping the smallvec bump from #603), restores the 0.5.5\nMPL-2.0 exceptions, ignores\ngodot-family patch updates in dependabot until a wasm32-safe release\nexists, and makes\n`CI - Documentation` trigger on `supply-chain/**` so the license\ncontract test runs when the deny\nconfig changes.\n\nTracking: #615. The ruleset required-check gap that let these merge is\nfiled as #616.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n`No mapped verification impact (base origin/main).` (exit 0)\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no production Rust code\nchanged.\n- [x] I have added tests that prove my fix is effective or my feature\nworks — the existing wasm32\nfixture compile check and the lockfile-scoped license contract test are\nthe oracles; the\n  dependency revert is the differential.\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly — not\nuser-observable.\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\ndependency pin in a test\n  workspace; excluded by the changelog policy.\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red (before the change):**\n\n```text\ncargo +nightly-2026-08-26 check --manifest-path tests/godot-emscripten/Cargo.toml \\\n  --locked --target wasm32-unknown-emscripten\n→ error[E0080]: evaluation panicked: assertion failed: size_of::<RustVariant>() == ...\n  godot-core-0.5.6/src/builtin/variant/rust_variant.rs:31\n  error: could not compile `godot-core` (lib) due to 1 previous error; exit 101\n\n.venv/bin/python -m pytest \\\n  scripts/tests/test_ci_security_workflow.py::test_license_exceptions_are_exact_and_lockfile_scoped -q\n→ 1 failed; Left contains 7 more items: {'godot-bindings@0.5.6': ['MPL-2.0'], ...}\n```\n\n**Green (after the change):**\n\n```text\nCARGO_TARGET_DIR=/tmp/opencode/fixture-target-055 cargo +nightly-2026-08-26 check \\\n  --manifest-path tests/godot-emscripten/Cargo.toml --locked --target wasm32-unknown-emscripten\n→ Compiling godot-bindings/codegen/macros/ffi/core v0.5.5; Checking godot v0.5.5;\n  Finished dev profile in 24.03s; exit 0\n\n.venv/bin/python -m pytest \\\n  scripts/tests/test_ci_security_workflow.py::test_license_exceptions_are_exact_and_lockfile_scoped -q\n→ 1 passed\n\n.venv/bin/python -m pytest scripts/tests/test_ci_security_workflow.py \\\n  scripts/tests/test_ci_rust_workflow.py scripts/tests/test_ci_static_analysis.py \\\n  scripts/tests/test_agent_preflight.py -q\n→ 183 passed in 1.16s\n\ncargo fmt --all -- --check            → exit 0\ncargo c                               → exit 0 (9.92s)\ncargo tf                              → 3020 passed, 512 skipped in 3.375s\ncargo tfull                           → 3821 passed, 77 skipped in 37.274s\ncargo test --doc                      → 160 passed, 52 ignored in 4.37s\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send \\\n  --document-private-items            → exit 0, no warnings\nPATH=.venv/bin:$PATH python3 scripts/ci/agent-preflight.py --full --auto-fix\n                                      → 26 checks passed, exit 0\n.venv/bin/python -m pytest scripts/tests/ -q → 2521 passed, 1 skipped in 122.41s\nactionlint .github/workflows/ci-docs.yml → exit 0\n```\n\nThe browser lane itself needs emcc 4.0.20 and Godot 4.7.1, which are not\ninstalled locally; it runs\nin CI. The failing step was the wasm32 compile, which is covered by the\nclean check above, and the\nlane was green on the previous 0.5.5 main (6f792c6).\n\n**Manual testing performed:** None (CI-only lane).\n\n## Related Issues\n\n- Relates to #615 (tracking the pin and the future unpin; not closed\nhere).\n- Follow-up filed: #616 (required checks miss docs and deep Rust lanes).\n\n## Risks and Rollback\n\n- **Risk:** the Emscripten fixture stays on godot 0.5.5 until upstream\nships a wasm32-safe release;\ndependabot patch updates for the godot family are suppressed in the\nmeantime. The suppression is\nscoped to the `cargo-godot-emscripten` group and documented with a\ncomment.\n- **Rollback:** `git revert <merge commit>` restores the 0.5.6 pin and\nexceptions exactly.",
          "timestamp": "2026-11-28T00:18:13Z",
          "tree_id": "752ea17b8cfc8a4d4ca41ffa882ad9c99079cc71",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ccf6c079fe33502350da9c487dfd3fa882c89683"
        },
        "date": 1795825911337,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 120,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 142,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 194,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 276,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 250,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 346,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 519,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 184,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 270,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 303,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 384,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 475,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 569,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 756,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 347,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 479,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 650,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 804,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 422,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 687,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 998,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 226,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1048,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48521,
            "range": "± 665",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231572,
            "range": "± 1318",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "c3fb569504b4508f5c8a85b74367b34ff4affac2",
          "message": "verification: add coordinated-drop trace validation (#577) (#621)\n\n## Description\n\nImplements #577: a runtime-to-model refinement gate for the coordinated\ngraceful drop.\n\nThe new opt-in `trace-validation` recorder\n(`src/sessions/coordinated_drop_trace.rs`) projects a\nbounded post-poll snapshot into prepare, phase, cut, digest,\ncounted/provisional Ready, backfill,\ncommit, and frozen-target events. The session reserves the complete\nrecorder capacity before polling\nand never allocates while running. A deterministic four-player SimNet\nproducer drives a\nthree-survivor coordinated removal, writes three ephemeral NDJSON\ntraces, and fails on a missing\nevent or overflow.\n\n`specs/tla/CoordinatedDropTrace.tla` constrains every row through the\nreal\n`CoordinatedReadyDigest`\n`MarkReady`/`SendReady`/`DeliverReady`/`PromoteProvisional`/\n`DiscardMismatchedProvisional`/`Certify`/`Accept` actions. Prepare, cut\nselection, backfill, phase,\nand freeze rows are explicit boundary actions that leave the digest-gate\nstate unchanged.\n`scripts/verification/verify-coordinated-drop-traces.py` generates the\ntraces into a temporary\ndirectory, validates the exact three-file manifest, renders the\ngenerated TLA trace module, and runs\nTLC. `verify-tla.sh CoordinatedDropTraceContract` and the full suite run\nthe same gate.\n\n### Review follow-up\n\nThe first review pass found that the normalizer was synthesizing the\nauthority's Ready quorum at\ncommit time, which could hide missing runtime evidence. The producer now\nmerges the three\nsurvivors' newly appended events after every poll into one NDJSON trace,\nand the wrapper only uses\nrecorded `ReadyCounted` events. A participant `Accept` now fails closed\nunless the authority's\n`Certify` was already observed; no quorum deliveries are invented. A\nprovisional reporter that later\ncounts is normalized to `PromoteProvisional` instead of a second\ndelivery. The recorder also resets\nall attempt-local projection fields when a new operation begins, while\npreserving session-global\nfrozen targets.\n\n### Red evidence\n\n- The new derived mutation counts a non-authority Ready without a locked\ndigest. Under\n  `FIX_MODE = \"AuthorityLocked\"` TLC rejects it.\n- The same mutation is accepted under the pre-#530 `FIX_MODE =\n\"ProvisionalCounts\"` control. This is\nthe control that proves the trace contract has teeth rather than\nrejecting every mutation.\n- All three runtime traces are accepted. Runtime traces stay ephemeral\nand are never checked in.\n\n### Size rationale\n\nThe issue was scoped as a two-session item (recorder/producer plus\nTLA/wrapper). This change lands\nboth halves together so the recorder is not left without a consumer. The\nproduction-affecting Rust\ndiff is 246 lines (`lib.rs`, `builder.rs`, `p2p_session.rs`,\n`ready_transcripts.rs`); the rest is the\nfeature-gated recorder, the producer test, the TLA trace module, the\nwrapper, and docs. The default\nbuild is unchanged because every new behavior is behind\n`trace-validation`.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main`: no mapped verification impact.\nThe new trace gate adds the RED mutation and `ProvisionalCounts` control\ndescribed above.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::coordinated_drop_trace::tests::{recorder_derives_ordered_observable_transitions,\nrecorder_overflow_is_terminal,\nrecorder_records_rejection_without_changing_state}`\n-\n`sessions::builder::tests::{coordinated_drop_trace_capacity_accepts_semantic_session_bound,\ncoordinated_drop_trace_capacity_rejects_zero_and_above_semantic_bound}`\n-\n`simulation::coordinated_drop_trace_validation::export_runtime_coordinated_drop_traces_for_tlc`\n\n**Evidence:**\n\n- `python3 scripts/verification/verify-coordinated-drop-traces.py` → the\nmerged runtime trace\naccepted; the derived mutation rejected under `AuthorityLocked`; the\nsame mutation accepted under\n  `ProvisionalCounts`; `Coordinated-drop trace contract: PASS`.\n- `TLA_TOOLS_JAR=... ./scripts/verification/verify-tla.sh\nCoordinatedDropTraceContract` → PASS.\n- Full `./scripts/verification/verify-tla.sh` → 31 passed, 0 failed, 0\nskipped, including the existing `SyncHandshakeV1TraceContract` (before\nthe merged-trace follow-up; the target contract was re-run after the\nfollow-up and passes).\n- `cargo fmt --all -- --check` → clean.\n- `cargo clippy --workspace --all-targets --features\nhot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`\n→ no findings in changed files (pre-existing `large_stack_arrays`\nfindings in `tests/sessions/desync_harvest.rs` are outside this change\nand reproduce on `main`).\n- `cargo nextest run --workspace --features tokio,json,trace-validation`\n→ 3839 passed, 77 skipped in 37.7s.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` (run via\n`.venv/bin/python`) → all checks passed.\n- `python3 scripts/docs/check-links.py` → 0 errors.\n- `python3 scripts/api/public_api_census.py --check` → 2940 symbols; the\nhidden verification surface is recorded in\n`docs/api/public-api-snapshot.tsv`.\n- `.venv/bin/python -m pytest\nscripts/tests/test_verify_coordinated_drop_traces.py -q` → 10 passed\n(schema, manifest, prepare-identity/count consistency,\nprovisional-after-lock, participant-commit-without-certificate,\ncounted-without-lock, provisional-promotion, rendering, exit-code drift,\nparse-error drift).\n\n## Related Issues\n\nCloses #577. Relates to #573, #580, and the existing\n`SyncHandshakeV1Trace` gate.",
          "timestamp": "2026-11-28T05:25:49Z",
          "tree_id": "0f0c89a4a07d9964e0c436eb1453ab2e5bf921e7",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c3fb569504b4508f5c8a85b74367b34ff4affac2"
        },
        "date": 1795844240794,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 224,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 338,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 102,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 128,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 261,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 270,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 358,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 500,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 313,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 451,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 676,
            "range": "± 55",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 345,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 569,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 800,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 31,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 184,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 760,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36098,
            "range": "± 550",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 180777,
            "range": "± 3757",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "a7073f097611f5b785235c2f4e706c01d456fb9b",
          "message": "fix(sessions): restore hot-join clippy after the trace recorder (#623) (#624)\n\n## Description\n\nRestores the red `Hot Join Feature` lane on `main` after #621. The\nrequired `Run hot-join clippy`\nstep failed with two independent diagnostics; both are fixed here\nwithout changing runtime\nbehavior:\n\n1. `clippy::branches_sharing_code` at\n`src/sessions/coordinated_drop_trace.rs:295`: both arms of\nthe operation-change branch reset attempt-local state. The reset is now\nhoisted above the\n`if let`; the `Some` arm seeds the new operation and the `None` arm\nrecords `AttemptCleared`.\n2. `clippy::large_stack_arrays` / `clippy::large_futures`: the inline\n`Option<CoordinatedDropTraceRecorder>` added roughly 6.5 KiB to every\n`P2PSession` whenever\n`trace-validation` was enabled, even when no recorder was activated. The\nrecorder is now boxed,\n   restoring the pre-#621 session size for dormant sessions.\n\nA unit test now characterizes the `AttemptCleared` transition\n(previously untested): attempt-local\nprojection fields clear while session-global frozen targets survive.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` → `No mapped\nverification impact`.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::coordinated_drop_trace::tests::recorder_clears_attempt_local_state_but_keeps_frozen_targets`\n\n**Manual testing performed:**\n\n- Red at `c3fb5695` with the exact lane command:\n`cargo clippy --workspace --all-targets --features\nhot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census\n-- -D warnings`\n→ exit 101, `branches_sharing_code`; after that fix the same command\nreached\n`large_stack_arrays` in `tests/sessions/desync_harvest.rs` and\n`large_futures` in\n  `tests/tokio_session.rs` (all caused by enabling `trace-validation`).\n- Green: the same command now exits 0.\n- `cargo tf` → 3020 passed, 512 skipped.\n- `cargo tfull` → 3821 passed, 77 skipped.\n- `cargo test --doc` → 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → exit 0.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix` →\nall checks passed.\n- WASM: `cargo check -p fortress-rollback --target\nwasm32-unknown-unknown --no-default-features --features\nhot-join,trace-validation` → exit 0;\n`cargo check -p wasm-browser-smoke --features hot-join --target\nwasm32-unknown-unknown --lib --tests` → exit 0.\n- Targeted mutation: skipping `reset_attempt_local` on the clear\ntransition makes the new unit test\n  fail at `assert!(!event.state.active)` (0 passed, 1 failed).\n\n## Goal, Risks, and Rollback\n\n**Goal:** the `Hot Join Feature` clippy lane is green on the fix-forward\nhead and on `main`.\n\n**Risks:** the recorder is now one additional allocation at activation,\nbefore polling begins; the\nmodule's no-allocation-while-running contract is unchanged. No wire,\nhash, protocol, or default-build\nbehavior changes; every new surface remains behind `trace-validation`.\n\n**Rollback:** revert this commit; the only consumer is the\n`trace-validation` verification path.\n\n## Related Issues\n\nFixes #623.\nRelates to #621.",
          "timestamp": "2026-11-28T06:09:58Z",
          "tree_id": "576dca0b45ea19e352908c942a93bc43a2441b0f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a7073f097611f5b785235c2f4e706c01d456fb9b"
        },
        "date": 1795846931487,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 22,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 100,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 44,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 55,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 78,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 119,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 125,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 167,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 241,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 67,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 77,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 135,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 151,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 192,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 320,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 361,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 408,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 172,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 212,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 309,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 379,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 56,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 390,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 633,
            "range": "± 102",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 953,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 16,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 474,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28506,
            "range": "± 465",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 134019,
            "range": "± 2869",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "1eb57cfbd785398118e7eea3a224d8b17603683b",
          "message": "fix(verification): validate the committed coordinated-drop clear (#626) (#627)\n\n## Description\n\nThe coordinated-drop trace recorder emits `AttemptCleared` after a\ncommitted attempt finishes its\nsurvivor commit acknowledgements. That row resets every attempt-local\nfield, including\n`committed`, `counted`, `provisional`, `cut`, and `digest`, while\nkeeping the session-global frozen\ntargets. The wrapper reset only `dropPhase` and the TLA trace treated\n`AttemptCleared` as a\ndigest-gate boundary, so a valid committed-then-cleared runtime trace\nwas rejected with a\n`committed`/`counted` projection mismatch.\n\nThis change:\n\n- keeps the runtime producer polling after `PeerDropped` until each\nsurvivor clears the committed\n  attempt, so the merged trace carries the real `AttemptCleared` rows;\n- attributes a clear by its producing `session` (the recorder resets\n`localParticipant` to zero) and\nresets that session's `cutDigest`, `provisional`, `transcript`,\n`committed`, `dropPhase`,\n`traceCut`, and `backfilled` projection while keeping `network` and\nfrozen targets;\n- adds `ClearAttempt(p)` to `CoordinatedDropTrace.tla` so TLC checks the\nreset instead of accepting\n  a boundary;\n- requires the committed clear in `validate_runtime_traces` and checks\nthe committed row (not the\n  cleared last row) for cut, digest, quorum, and frozen target 3;\n- corrects the `AttemptCleared` doc and pins the complete reset\nprojection in the recorder unit test\n  and new wrapper regressions;\n- documents the committed clear in the trace README and formal spec.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` reports\n`No mapped verification impact`. The changed TLA trace action is\nexercised by a RED mutation:\nreverting `AttemptCleared -> ClearAttempt(row.peer)` to `-> Boundary`\nmakes the runtime trace fail\nTLC acceptance (`expected TLC acceptance (exit 13)`); restoring the\naction accepts the trace.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\nNo changelog entry: `trace-validation` and `CoordinatedDropTraceAction`\nare doc-hidden verification\nsurfaces; no public API, wire, or gameplay behavior changed.\n\n## Testing\n\n**Tests added/modified:**\n\n- `scripts/tests/test_verify_coordinated_drop_traces.py`:\ncommitted-then-cleared normalization resets\nonly the producing session; a clear without a producing session fails\nclosed; the validator\n  requires the committed clear.\n- `src/sessions/coordinated_drop_trace.rs`: the recorder clear test now\npins the complete reset\n  projection.\n- `tests/simulation/coordinated_drop_trace_validation.rs`: asserts every\nsurvivor trace ends with\n`AttemptCleared`, committed/cut/digest/counted/provisional cleared, and\nfrozen target 3 retained.\n\n**Manual testing performed:**\n\n```text\npython3 scripts/verification/verify-coordinated-drop-traces.py\n  runtime-drop.ndjson [AuthorityLocked] accepted in 0.87s\n  runtime-drop.ndjson-digest-mutation [AuthorityLocked] rejected in 0.64s\n  runtime-drop.ndjson-digest-mutation-control [ProvisionalCounts] accepted in 0.56s\nCoordinated-drop trace contract: PASS\n\n./scripts/verification/verify-tla.sh CoordinatedDropTraceContract  -> 1 passed, 0 failed, 30 skipped\n./scripts/verification/verify-tla.sh (full suite) -> 31 passed, 0 failed, 0 skipped\npython3 scripts/api/public_api_census.py --check -> public API snapshot matches (2940 symbols)\n.venv/bin/python -m pytest scripts/tests/ -q -> 2553 passed, 1 skipped\n.venv/bin/python -m pytest scripts/tests/test_verify_coordinated_drop_traces.py -q -> 18 passed\ncargo nextest run --lib --features ...trace-validation... coordinated_drop_trace -> 7 passed\ncargo nextest run --features trace-validation --test simulation coordinated_drop_trace_validation -> 1 passed (20/20 repeats)\ncargo tfull -> 3821 passed, 77 skipped, 33.7s\ncargo test --doc -> 160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items -> pass\ncargo clippy --workspace --all-targets --features hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census -- -D warnings -> pass\ncargo check --target wasm32-unknown-unknown --features hot-join,trace-validation -> pass\nmarkdownlint on the two changed markdown files -> pass\n.venv/bin/python scripts/ci/agent-preflight.py --full -> all checks passed\n```\n\nRED evidence before the fix: appending a recorder-faithful clear row\nraised\n`counted projection mismatch for local participant 0`; reverting the TLA\nmapping to `Boundary`\nfailed TLC acceptance; removing the normalizer reset failed the new\nwrapper regression.\n\n## Risks\n\n- The trace gate now requires all three survivor sessions to end with a\nclear; a future producer\n  shape must update the validator and TLA boundary together.\n- A committed clear resets that participant's digest-gate slice. The\nproducer commits all survivors\nbefore polling for clears, so late `Accept` after an authority clear is\nnot exercised; repeated\n  operations and that interleaving remain documented gaps.\n- Runtime protocol, wire format, and public API are unchanged; the\nrecorder and producer compile\n  only under `trace-validation`.\n\n## Rollback\n\nRevert this PR. The trace gate returns to the previous accepted trace\nshape; no runtime state or\nwire compatibility depends on it.\n\n## Related Issues\n\nFixes #626. Relates to #577/#621 (trace gate), #625 (recorder unit tests\nstill not run in CI; left\nopen intentionally), #622 (size disposition), and #616 (merge-queue\nrequired checks).",
          "timestamp": "2026-11-28T06:56:43Z",
          "tree_id": "a5022ef5e167eaf37a51142afc9ddd70b4ab80f4",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1eb57cfbd785398118e7eea3a224d8b17603683b"
        },
        "date": 1795849731222,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 99,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 104,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 79,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 102,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 135,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 207,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 183,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 267,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 398,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 108,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 127,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 182,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 221,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 294,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 334,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 406,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 546,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 245,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 322,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 572,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 494,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 837,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1287,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 203,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 779,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37541,
            "range": "± 134",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 174577,
            "range": "± 854",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "018d4edd589dcc000a634e4a402c0a8a6dcbf752",
          "message": "test: freeze the allocation-contract protocol clock (#666) (#673)\n\n## Description\n\n\n`tests/allocation_contract.rs::warmed_hot_paths_obey_allocation_contracts`\nhas flaked on the merge\nqueue twice (`Fast Gate (Linux)`, merge-group run 46223734695, and the\nearlier mutation baseline).\nThe failing assertion was the exact repetition check for the warmed\n2-player networked P2P send:\n\n```text\nleft:  Stats { allocations: 3, deallocations: 2, reallocations: 0, bytes_allocated: 58, ... }\nright: Stats { allocations: 7, deallocations: 2, reallocations: 0, bytes_allocated: 958, ... }\n```\n\n### Root cause\n\nThe fixture measures a real `P2PSession::advance_frame`, which begins\nwith `poll_remote_clients`\n(`src/sessions/p2p_session.rs:6128`). Quality reports and keepalives are\ngated by\n`Instant::now()` against the default 200 ms intervals\n(`src/network/protocol/mod.rs:1764-1776`).\nOn a loaded runner the wall clock can cross one of those boundaries\nbetween the fixture's warm-up\npolls and the measured frame. The peer's report is then queued and\n**processed inside** the\nmeasured frame, charging periodic, non-per-frame work to the contract.\n\nThis is reproducible deterministically by letting 400 ms of wall time\npass after the warm-up polls\nand polling the peer once before measuring. With the old fixture:\n\n```text\nsteady state: Stats { allocations: 3, bytes_allocated: 58 }   sends_delta=1\nsettled:      Stats { allocations: 4, bytes_allocated: 1018 } sends_delta=3\n```\n\nThe 960-byte step is one quality report; it matches the magnitude of the\nmerge-queue failure.\nIt is not a lazy global: `stats_alloc` 0.1.10 counts through\nprocess-global atomics.\n\n### Fix\n\nThe networked P2P send/receive, spectator-host, and idle spectator\nfixtures now inject a\n`ProtocolConfig::clock` frozen at construction. Periodic protocol\ntraffic is not part of the\nper-frame allocation contract and can no longer land inside a measured\nregion regardless of runner\nload. The measured exchange, the documented ceilings, and every\nproduction path are unchanged.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly — not needed,\ntest-only change\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot needed, tests are excluded by policy\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `warmed_networked_p2p_send_stats_after(players, settle)` lets the\nfixture simulate a descheduled\n  runner: sleep, then poll the peer once before the measured frame.\n- New regression in `warmed_hot_paths_obey_allocation_contracts`: a 400\nms settled measurement must\nequal the unsettled measurement and satisfy the existing `3 operations /\n64 bytes` ceiling.\n\n**Red evidence** (clock injection reverted, default intervals):\n\n```text\nPROBE settle=0ns   stats=Stats { allocations: 3, bytes_allocated: 58 }   sends_delta=1\nPROBE settle=400ms stats=Stats { allocations: 4, bytes_allocated: 1018 } sends_delta=3\nassertion `left == right` failed: measured frame must exercise one endpoint send\n  left: 17\n right: 15\n```\n\n**Green evidence:**\n\n- `cargo nextest run --test allocation_contract`: 20/20 sequential runs\npass (0.42 s each).\n- 8/8 concurrent runs pass with eight busy-loop CPU saturators on an\n8-core devcontainer.\n- `cargo tfull`: **3821 passed, 77 skipped** (62.0 s).\n- `cargo test --doc`: **160 passed, 52 ignored**.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: clean.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix`:\n**All agent preflight checks passed.**\n- `cargo fmt --all -- --check`, `cargo c`: clean, zero warnings.\n\nBase: `4a3e59df` (`main`, 96 success / 4 skipped / 0 failed check runs).\n\n## Risks and Rollback\n\n**Risks**\n\n- The fixtures no longer exercise allocations on the periodic\nquality-report/keepalive path. That\npath was never part of the documented per-frame contract, and none of\nthe published ceilings\nchanged. If a periodic-path allocation bound is wanted, it needs its own\nclock-advanced fixture.\n- `web_time` is already a production dependency; the test now uses it\ndirectly to capture the\n  frozen instant.\n\n**Rollback:** revert this single commit. The test returns to the\nprevious fixture (and the previous\nmerge-queue flake); no production code or data is affected.\n\n## Related Issues\n\nFixes #666",
          "timestamp": "2026-11-29T17:18:44Z",
          "tree_id": "4f5a49449aa23a8904ab8319e19e5207214b87de",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/018d4edd589dcc000a634e4a402c0a8a6dcbf752"
        },
        "date": 1795973390532,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 111,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 41,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 117,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 87,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 111,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 115,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 150,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 227,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 206,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 287,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 429,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 126,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 159,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 189,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 249,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 330,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 376,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 451,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 610,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 400,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 355,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 497,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 629,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 82,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 557,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 945,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1457,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 43,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 223,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 869,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41549,
            "range": "± 714",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 194111,
            "range": "± 1427",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "3947b43d6924e4df47fb73ae32453e78a76c8969",
          "message": "test: witness the allocation-contract settle poll (#666) (#675)\n\n## Description\n\nFollow-up to #673 / #666 from the fresh-context review of `018d4edd`\n(Minor finding 1).\n\nThe #666 regression compares a 400 ms settled measurement with the\nunsettled baseline, but nothing\nproved that the settle branch actually ran. Deleting `if\n!settle.is_zero()` left the comparison\ngreen (`steady_state == settled`) and silently dropped the scenario the\nregression exists to guard.\n\nThis change returns the settle-poll count from the measurement helper\nand asserts:\n\n- `0` for the unsettled baseline, and\n- `1` for the settled run.\n\nThe mutant that removes the branch now fails at the witness instead of\npassing vacuously.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or that my\nfeature works\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] Documentation — not needed, test-only change\n- [ ] `CHANGELOG.md` — not needed, tests are excluded by policy\n- [ ] Examples — not applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests modified:**\n\n- `warmed_networked_p2p_send_settled_stats` returns `(Stats, usize)`\nwhere `usize` counts settle\n  polls.\n- The regression asserts `unsettled_polls == 0` and `settle_polls == 1`\nbefore comparing stats.\n\n**Mutation evidence** (settle branch replaced with `let settle_polls =\n0; let _ = settle;`):\n\n```text\nassertion `left == right` failed: the regression must exercise exactly one settle poll\n  left: 0\n right: 1\n```\n\nRestored tree: `cargo nextest run --test allocation_contract` PASS (0.43\ns).\n\n**Full validation:**\n\n- `cargo fmt --all -- --check`, `cargo c`: clean, zero warnings.\n- `cargo tfull`: **3821 passed, 77 skipped** (34.9 s).\n- `cargo test --doc`: **160 passed, 52 ignored**.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: exit 0.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix`:\n**All agent preflight checks passed.**\n\n## Risks and Rollback\n\n**Risks:** none beyond the test file; the helper's shape changed but all\ncallers are in the same\ntest. The receive/spectator clock injection still relies on the\nexact-repetition loops rather than a\nsettled witness; that is recorded as accepted residual risk in the\nsession log.\n\n**Rollback:** revert this single commit; the #666 regression returns to\nthe previous (vacuous)\ncomparison with no production impact.\n\n## Related Issues\n\nRelates to #666 and #673.",
          "timestamp": "2026-11-29T17:45:23Z",
          "tree_id": "ab44883902af034ee15f4dbe4185c4deffffbf61",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3947b43d6924e4df47fb73ae32453e78a76c8969"
        },
        "date": 1795975091634,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 148,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 63,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 80,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 143,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 219,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 214,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 295,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 445,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 137,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 189,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 231,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 296,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 319,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 392,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 537,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 244,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 339,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 536,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 646,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 548,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 921,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1364,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 61,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 212,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 804,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 45001,
            "range": "± 113",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 218274,
            "range": "± 14214",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "a4e5c16c29bc4eb32aba3d3532ca170b59be3705",
          "message": "test: witness the allocation-contract clock injections (#676) (#677)\n\n## Description\n\nThe allocation-contract fixtures froze the protocol clock in #666/#673\nso periodic quality-report and keepalive traffic cannot land inside a\nmeasured per-frame region. Only the send fixture got a deterministic\nwitness (#675). The receive, idle-spectator, and spectator-host fixtures\nstill relied on exact-repetition assertions that pass on an idle machine\neven when `.with_protocol_config(...)` is deleted, because the only\nobservable difference is periodic work gated at 200 ms. An intermittent\nguard is not a guard: a future change could silently drop the injection\nand the #666 class would come back as a merge-queue flake.\n\nThis PR makes the injection itself observable.\n`frozen_protocol_config()` now also returns an `Arc<AtomicUsize>` that\nthe injected clock increments, and each unguarded fixture counts reads\nstrictly across its measured region. Deleting the injection falls back\nto `Instant::now()`, the count stays zero, and the fixture fails every\nrun with a message naming the lost injection.\n\nReview round 1 found that a shared counter only witnesses the measured\nsession: the peer/spectator builder's injection could be deleted while\nthe fixture stayed green. Each endpoint now gets its own counter at the\nsame frozen instant (`frozen_protocol_config_at`), and the receive peer\nand spectator-host spectator are asserted after warm-up. The `PLAN.md`\nclaim entry is removed in the same change, per plan hygiene.\n\nCloses #676. Relates to #666, #673, #675; #674 (periodic allocation\ncontract) stays out of scope.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change\n- [ ] 📚 Documentation\n- [ ] ♻️ Refactor\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed (`python3\nscripts/verification/model-impact.py affected --base origin/main` → `No\nmapped verification impact (base origin/main).`)\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: three targeted mutations, one per fixture, each 3/3\ndeterministic failures at that fixture's own witness.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: test-only change; the test file keeps its\nexisting fixture-scoped lint allowances and no production code changed.\n- [x] Tests prove the change: the mutation evidence below is the test of\nthe test.\n- [x] `cargo fmt --all -- --check` and `cargo clippy --workspace\n--all-targets --features tokio,json` pass with no warnings.\n- [x] `cargo nextest run` passes.\n\n### If Applicable\n\n- [ ] Documentation: not applicable (test-only).\n- [ ] Changelog: not applicable (test improvements are excluded by\npolicy).\n- [ ] Examples: not applicable.\n- [x] No new compiler warnings.\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/allocation_contract.rs`: `frozen_protocol_config()` returns\n`(ProtocolConfig, Arc<AtomicUsize>)`; `frozen_protocol_config_at` gives\na second endpoint its own counter at the same frozen instant; new\n`assert_injected_clock_read` helper; receive, idle-spectator, and\nspectator-host fixtures return their measured clock-read count, and the\nreceive peer and spectator-host spectator are asserted after warm-up.\n\n**Red (pre-fix):** deleting `.with_protocol_config(...)` from\n`warmed_networked_p2p_receive_stats` and running `cargo nextest run\n--test allocation_contract` three times → `exit=0` (`PASS [0.42s]`) each\ntime. The guard was vacuous.\n\n**Green:** `cargo nextest run --test allocation_contract` → 1 passed in\n0.43 s; 10/10 repeat runs green at 0.41–0.43 s.\n\n**Mutations (one injection site removed at a time, 3 runs each):**\n\n| Injection site | Exit codes | Witness |\n| --- | --- | --- |\n| receive measured session A | 100, 100, 100 | `warmed 2-player\nnetworked P2P receive did not read the injected protocol clock ...` |\n| receive peer B | 100, 100, 100 | `networked P2P receive peer B did not\nread the injected protocol clock ...` |\n| idle spectator | 100, 100, 100 | `warmed 1-host spectator poll did not\nread the injected protocol clock ...` |\n| spectator host | 100, 100, 100 | `warmed spectator-host frame did not\nread the injected protocol clock ...` |\n| spectator peer | 100, 100, 100 | `spectator-host peer spectator did\nnot read the injected protocol clock ...` |\n\nRestoring each injection returns exit 0. The #675 send settle-poll\nwitness is unchanged and still passes. The published ceilings are\nunchanged: receive `6 / 1280`, idle spectator zero-allocation, spectator\nhost `6 / 128`.\n\n**Manual testing performed:**\n\n- `python3 scripts/verification/model-impact.py affected --base\norigin/main` → no mapped impact.\n- `python3 scripts/hooks/check-plan-hygiene.py` pass.\n- Full tier on `6334293c`: fmt exit 0, clippy exit 0, 3821 passed / 77\nskipped, doctests 160 passed, rustdoc `-D warnings` exit 0.\n- `.venv/bin/python scripts/ci/agent-preflight.py --full --auto-fix` →\nexit 0, 26/26 PASS.\n\n## Risks and Rollback\n\n- Risk: a future refactor that legitimately stops reading the protocol\nclock in a measured region trips the witness. That is intentional and\nthe message names the fixture; it is small to re-baseline with a\nmaintainer-recorded reason.\n- Rollback: revert the squash commit. No production behavior depends on\nthe test helper.\n\n## Related Issues\n\nCloses #676. Relates to #666, #673, #675. Out of scope: #674.",
          "timestamp": "2026-11-29T18:28:32Z",
          "tree_id": "b812a6ac978aa9ee1578505dec2275d479ae92e6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a4e5c16c29bc4eb32aba3d3532ca170b59be3705"
        },
        "date": 1795977592260,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 121,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 120,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 142,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 187,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 264,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 270,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 352,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 524,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 172,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 180,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 278,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 325,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 413,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 475,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 570,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 736,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 327,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 425,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 606,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 774,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 416,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 685,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 976,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 39,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 238,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1052,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48236,
            "range": "± 493",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 233647,
            "range": "± 853",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "d01b9e66da5a168d9c11ddcc2086ce920bf66b28",
          "message": "release: automate the weekly release train (#686)\n\n## Goal\n\nMake the weekly release zero-touch and make the repository releasable\nagain. This implements the\napproved plan around #671:\n\n- consolidate all unreleased protocol revisions into one wire contract\n(`v3`);\n- turn `[Unreleased]` into a concise, budgeted user-facing delta;\n- add a refresh/finalize path for a `Cargo.toml` version already ahead\nof the last tag;\n- add a read-only weekly decision engine, merge-queue delivery, and a\nscheduled conductor with\n  `shadow` / `prepare` / `full` rollout modes;\n- publish with crates.io trusted publishing (OIDC) and attest the\npackaged crate;\n- protect release tags with a declarative ruleset.\n\n## Evidence\n\n- `python3 scripts/release/protocol_baseline.py`\n  - `released_protocol_version=2`, `maximum_protocol_version=3`,\n    `current_protocol_version=3`.\n- `python3 scripts/release/prepare_release.py --bump auto --date\n2026-11-29 --dry-run`\n  - `current_version=0.13.0`, `prepared_version=0.14.0`, `bump=minor`.\n- `python3 scripts/release/weekly_release.py decide --repository\nAmbiguous-Interactive/fortress-rollback`\n  - `action=prepare`, target `0.14.0`, source `6e3c2965...`.\n- `python3 scripts/hooks/check-changelog-release-ready.py`\n  - `entries=21`, `words=594`, `max_entry_chars=276`.\n- `cargo tfull`: 3,818 passed, 77 skipped.\n- `cargo test --doc --features hot-join,tokio,json,sync-send`: 171\npassed, 56 ignored.\n- `cargo clippy --workspace --all-targets --features tokio,json -- -D\nwarnings`: passed.\n- `actionlint`: passed.\n- `python3 scripts/ci/agent-preflight.py --full`: all checks passed.\n- s390x wire golden under qemu:\n`every_protocol_v3_variant_has_immutable_exact_bytes` passed and\n  `wire_codec_digest_is_pinned` passed.\n- `wasm32-unknown-unknown` no-default check: passed.\n\n## What changed\n\n- `src/network/wire_golden_v6.rs` becomes `wire_golden_v3.rs`; v3-v5\nintermediate fixtures are\ndeleted. v2 remains immutable. `check-wire-golden-immutable.py` now\nprotects versions at or below\n  the latest release tag instead of requiring a monotonic counter.\n- `release_policy.py` accepts `**Breaking:**` under `Removed` (matching\nthe changelog skill) and\nstill rejects duplicate/misplaced sections. A release-ready budget gate\nenforces 24 entries,\n  1,500 words, and 280 characters per entry.\n- `prepare_release.py` supports `auto` / `refresh`,\n`--previous-version`, and fills an existing\nempty target section. `release_state` reconstruction remains\nbyte-for-byte checked.\n- `release-weekly.yml` runs Sunday 09:17 UTC, calls the reviewed prepare\nworkflow, waits for\n`CI Gate` + `Verify prepared release state`, requires an empty merge\nqueue, enqueues the exact\nhead, verifies the merged tree, and dispatches `publish.yml` with the\nmerged SHA.\n- `publish.yml` uses the `release` environment and crates.io OIDC; the\nlong-lived\n`CRATES_IO_TOKEN` is no longer referenced. Provenance attestation is\ngenerated for the `.crate`.\n- `docs/release-automation.md` documents modes, recovery, and setup.\n`release-tags.json` protects\n  `v*` tags from update/deletion.\n\n## Risks and rollback\n\n- The first live release requires external setup that code cannot\nperform: a `release` GitHub\nenvironment, release App login variable, crates.io trusted-publisher\nentries for\n`release-weekly.yml`/`publish.yml`, and applying\n`.github/rulesets/release-tags.json`.\n- `RELEASE_AUTOMATION_MODE` defaults to `shadow`; scheduled runs will\nnot merge or publish until an\noperator sets it to `full`. `RELEASE_AUTOMATION_ENABLED=false` stops the\nconductor.\n- The merge queue must be empty before enqueueing; a busy queue defers\nthe release rather than\n  batching unrelated changes into the prospective release tree.\n- Rollback: set `RELEASE_AUTOMATION_ENABLED=false`, run the manual\nprepare/publish workflows, and\nrevert this PR if the conductor misbehaves. Existing crates.io/tag\ninvariants still fail closed.\n\n## Related\n\n- #671",
          "timestamp": "2026-11-30T00:04:18Z",
          "tree_id": "1011d945cb70efc9b4d37598114b47374ad4557e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d01b9e66da5a168d9c11ddcc2086ce920bf66b28"
        },
        "date": 1795997884454,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 98,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 151,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 194,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 267,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 269,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 363,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 512,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 183,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 254,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 304,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 401,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 473,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 565,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 734,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 380,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 425,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 604,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 829,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 131,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 416,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 687,
            "range": "± 74",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 994,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 236,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1035,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49401,
            "range": "± 573",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234033,
            "range": "± 1216",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "8bffc59166dc473152a1c2a9fa02cfe731f888ac",
          "message": "test(replay): refresh WASM wire-codec digest pins after protocol v3 (#704)\n\n## Description\n\n`d01b9e66` (#686) consolidated the unreleased protocol revisions into\nwire v3 and updated the\n`wire_codec_digest_is_pinned` / `wire_codec_hot_join_digest_is_pinned`\nunit pins in\n`src/network/codec.rs`, but left the two `EXPECTED_WIRE_CODEC_DIGEST*`\nconstants in\n`tests/replay-fixture` at their v6 values. The browser, wasip1, and\nEmscripten probes consume those\nconstants, so every merge-queue `CI - Rust` run since that merge has\nfailed:\n\n- #698 merge queue `46470927505`, #700 `46479974632`, #702 `46496474156`\n— `CI - Rust` failure on\n`WASM Build Check (wasm32-unknown-unknown)` and `WASM Build Check\n(wasm32-wasip1)`.\n- Local reproduction at `1949e068` with wasmtime 51.0.0:\n`wasip1 replay probe failed: coordinated-drop wire codec digest differs\nfrom native 0x4158ca6d93ac8a09`.\n- Browser failure: `the coordinated-drop wire codec digest differs in\nthe browser`;\n`hot-join` fixture pin fails with `left: 9270798242690779945 right:\n16224853170472705792`.\n\nThe digest legitimately changed because `wire_codec_digest()` hashes\n`SyncRequest.min_compat_version`,\nwhich embeds `PROTOCOL_VERSION` (6 → 3). This is a stale oracle pin, not\na cross-target codec\nregression.\n\nThis change:\n\n1. Refreshes `EXPECTED_WIRE_CODEC_DIGEST` to `4_778_034_551_147_971_864`\nand\n`EXPECTED_WIRE_CODEC_DIGEST_HOT_JOIN` to `9_270_798_242_690_779_945`,\nmatching the codec unit pins.\n2. Adds `wire_codec_digest_is_pinned` to the fixture's native tests. The\nfixture **constant** had\nno native pin (the codec unit pin in `src/network/codec.rs` already\nexisted); only the WASM\nprobes read it, so fixture/codec drift could not surface until after\nenqueue, and the merge queue\n   does not require those lanes (#616).\n3. Runs `cargo nextest run -p fortress-replay-fixture --features\nhot-join` in the `hot-join` CI job.\nThe workspace-level `--features hot-join` selects only the root\npackage's feature, so the\n   fixture's hot-join pin was compiled out of that lane.\n\nNo production code, wire bytes, or protocol version changes.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n      N/A — this PR changes test pins and a CI step, not a proof.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-support only; no\n`unwrap`/`expect`/`panic!`\n      added to production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n      warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `fortress_replay_fixture::tests::wire_codec_digest_is_pinned` (new\nnative pin for the core digest).\n- `fortress_replay_fixture::tests::wire_codec_hot_join_digest_is_pinned`\n(message now names both\n  pins; unchanged assertion shape).\n\n**Evidence**\n\nRed at `1949e068` before the change:\n\n- `wasmtime run target/wasm32-wasip1/debug/wasip1-replay-probe.wasm` →\n`coordinated-drop wire codec digest differs from native\n0x4158ca6d93ac8a09`, exit 1.\n- `cargo test -p fortress-replay-fixture --features hot-join\nwire_codec_hot_join_digest_is_pinned` →\n  `left: 9270798242690779945 right: 16224853170472705792`.\n- CI: `gh run view 46496474156 --log-failed` shows both WASM jobs\nfailing.\n\nGreen after the change:\n\n- `cargo test -p fortress-replay-fixture --lib\nwire_codec_digest_is_pinned` → 1 passed.\n- `cargo test -p fortress-replay-fixture --lib --features hot-join\nwire_codec` → 2 passed.\n- wasip1 probe under wasmtime 51.0.0 → `wasip1 replay ok: frames=4096\nrequests=8192\ndigest=0x56cc01bd3e28a54e0956a2fce3026d0b\nrequest_digest=0xb19535aafcc416fedf1056f78ecacf18`,\n  exit 0.\n- Browser lane with real Chromium 156 (`wasm-bindgen-test-runner`\n0.2.130, hot-join):\n12 passed, 0 failed, including\n`coordinated_drop_wire_codec_matches_native_in_browser`.\n- Targeted mutation: restoring only the old core constant fails the new\nnative pin\n(`left: 4778034551147971864 right: 4708735982393657865`); restoring the\nnew constant passes.\n- `cargo fmt --all -- --check` OK; `cargo c` OK; `cargo tf` 3014 passed,\n512 skipped (8.99s).\n- `cargo tfull` 3819 passed, 77 skipped (75.3s).\n- `cargo test --doc` 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send\n  --document-private-items` OK.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` — all checks\npassed.\n- `actionlint` OK; `python3 -m pytest\nscripts/tests/test_ci_rust_workflow.py` 34 passed;\n  `python3 scripts/hooks/check-plan-hygiene.py` and `typos` OK.\n\n**Manual testing performed:**\n\n- The wasip1 probe and the Chromium browser lane were executed locally\nagainst the updated fixture.\n- Godot Emscripten was not run locally (`emcc` is absent from this\ndevcontainer); its probe reads the\n  same two fixture constants and the CI job covers it.\n\n## Risks and Rollback\n\n- **Risk:** blessing a real cross-target codec regression by rewriting a\npin. Mitigation: both pins\nare now checked natively against the codec unit pins, and the wasip1 and\nbrowser lanes were run\n  against real WASM runtimes at the new values.\n- **Residual:** the merge queue can still merge with `CI - Rust` red;\ntracked in #616, evidence added\n  there.\n- **Rollback:** revert this PR. It changes only test pins and one CI\nstep.\n\n## Related Issues\n\nRelates to #686 (introduced the stale pins), #616 (merge queue permits\nred deep lanes).",
          "timestamp": "2026-11-30T20:53:20Z",
          "tree_id": "4562d23bb60c8888810c5312674c4ee92093b311",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/8bffc59166dc473152a1c2a9fa02cfe731f888ac"
        },
        "date": 1796072800293,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 43,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 136,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 28,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 111,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 167,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 256,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 214,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 318,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 504,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 108,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 132,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 193,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 235,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 302,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 393,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 403,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 515,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 733,
            "range": "± 78",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 360,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 485,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 698,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 889,
            "range": "± 69",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 170,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 534,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 835,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1251,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 45,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 240,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 981,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47369,
            "range": "± 5941",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234894,
            "range": "± 1125",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "5446d933884ca97b5c4386ce23bfb8b3b30037a0",
          "message": "fix(verification): bound mutation-hang loops and warn on shard headroom (#715) (#727)\n\n## Goal\n\nCloses #715. The 2026-12-01 post-#713 full sweep ([run\n46572870778](https://github.com/Ambiguous-Interactive/fortress-rollback/actions/runs/46572870778),\n`7a150588`) planned and ran all 117 shards successfully, but the summary\njob failed with `error: scope has 8 timed-out mutants`. Every one of\nthose mutants made a loop non-terminating. This PR bounds those loops so\nthe mutants fail fast (or are caught by an assertion) without removing\nbenches, examples, or any other test target from the mutation oracle,\nand adds the 80%-of-ceiling warning requested by #715.\n\nA first revision shrank the mutation target selector to `--tests`; a\nfresh-context review showed that drops three real `examples/` tests and\nthe bench fixture assertions, and the 85.34% baseline was measured with\n`--all-targets`. That revision was dequeued before merge; this one keeps\nthe oracle intact.\n\n## Description\n\n- `src/rng.rs`: the three rejection samplers (`gen_range`, both\n`gen_range_usize` branches, `gen_range_i64_inclusive`) stop after\n`MAX_REJECTION_ATTEMPTS` (32) rejected samples and map the final sample\nwith modulo. For any ordinary span the fallback needs 32 consecutive\nrejections, so the distribution is unchanged in practice; a degenerate\nRNG can no longer stall a caller. A new test drives all four samplers\nwith a constant-zero RNG and pins the bounded draw count.\n- `src/network/protocol/mod.rs`: `draw_valid_conn_id` tries 64 draws,\nthen forces the low bit of the last draw so the fallback is always\nv1-valid (nonzero, nonzero low half). A new test uses an always-invalid\ndraw and asserts the bound plus a valid result.\n- `src/rle.rs`: `write_encoded` scans with\n`iter().copied().enumerate().peekable()`. Both scan loops terminate on\nthe iterator (`while let Some(...) = iter.peek()`), so a\n`==`/`!=`/`+=`/`-=`/`*=` mutation can produce a wrong buffer but cannot\nspin forever. Existing roundtrip/length tests and all 56 RLE unit tests\npass.\n- `.github/workflows/ci-mutation.yml`: the plan step warns (GitHub\nannotation + summary line) when the live corpus exceeds 80% of `192 × 50\n= 9,600` mutants (7,680), satisfying #715's headroom item.\n- `.agents/skills/mutation-testing/SKILL.md`: corrects the stale advice\nthat `--all-targets` skips doctests, that timeouts are \"usually\nacceptable\", and that `#[mutants::skip]` is the timeout remedy. The\nrepo's aggregate fails closed on timeouts; bound the loop instead.\n\nThe recorded baseline from the failing sweep (recomputed from the 117\nshard artifacts, since the summary job failed before writing its\nreport):\n\n| Field | Value |\n| --- | ---: |\n| Planned / selected / classified | 5,823 / 5,823 / 5,823 |\n| Shards | 117 |\n| Caught | 2,958 |\n| Missed | 508 |\n| Timeout | 8 |\n| Unviable | 2,349 |\n| Mutation score | 85.34% (2,958 / 3,466) |\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` reports no mapped impact. The RED witness is the failing CI\nsummary above; each new Rust test fails when its bound is removed (the\nconstant-zero RNG and always-invalid draw tests hang or fail without the\nbound), and the filtered `cargo mutants` runs below show the previously\ntiming-out mutants are caught.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/panic added to production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n`Rng`'s observable distribution and every public signature are\nunchanged; the skill doc is agent guidance, not user documentation. No\nchangelog entry is required by policy.\n\n## Testing\n\n**Red evidence**\n\n- CI summary: `error: scope has 8 timed-out mutants` with all 117 shard\njobs green.\n- Under the old `write_encoded`, the exact `==`→`!=` mutant made `cargo\nnextest run --lib test_encode_decode_all_zeros` end at `TIMEOUT [60s]`,\nand `cargo test --benches -- --list` hung after `RLE encode/random/256`.\n- Under `Pcg32::next_u32 -> 0`, `gen_range_usize(10..20)` never accepts\na sample (`0` is below the threshold `2^32 mod 10`), so\n`gen_range_usize_small` and every `ChaosSocket` jitter test hit `TIMEOUT\n[60s]`.\n- The conn-id mutant is killed by `benches/p2p_session.rs:356` (`decode\nbenchmark Input` panics because the mutated predicate rejects the wire\nconnection id). That bench fixture assertion is part of the oracle: the\nfirst `--tests` revision would have dropped it, which is why this\nrevision keeps `--all-targets`.\n\n**Green evidence**\n\n```text\n$ cargo mutants --file src/rle.rs --re '172:25|176:25|180:33|185:29' --no-shuffle --timeout 180 --in-place\nFound 7 mutants to test\nok       Unmutated baseline in 28s build + 83s test\n7 mutants tested in 8m: 7 caught\n\n$ cargo mutants --file src/rng.rs --re 77:9 --no-shuffle --timeout 180 --in-place\nFound 2 mutants to test\nok       Unmutated baseline in 34s build + 81s test\n2 mutants tested in 3m: 2 caught\n\n$ cargo mutants --file src/lib.rs --re 319:17 --no-shuffle --timeout 180 --in-place\nFound 1 mutant to test\nok       Unmutated baseline in 35s build + 82s test\n1 mutant tested in 3m: 1 caught\n\n$ cargo fmt --all -- --check                     # rc 0\n$ cargo clippy --workspace --all-targets --features tokio,json\n$ cargo tfull\n     Summary [  76.121s] 3821 tests run: 3821 passed (1 slow), 77 skipped\n$ cargo test --doc\n     test result: ok. 160 passed; 0 failed; 52 ignored\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\n    Finished `dev` profile ... (no warnings)\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix\nAll agent preflight checks passed.\n$ bash scripts/docs/check-agent-skills.sh\nAll checks passed\n```\n\n**Tests added/modified**\n\n-\n`src/rng.rs::tests::range_samplers_are_bounded_for_a_constant_zero_rng`\n-\n`src/network/protocol/mod.rs::tests::connection_id_generation_is_bounded_for_always_invalid_draws`\n-\n`scripts/tests/test_ci_mutation_workflow.py::test_mutation_oracle_keeps_bench_and_example_targets`\n-\n`scripts/tests/test_ci_mutation_workflow.py::test_full_sweep_plan_warns_above_eighty_percent_of_the_ceiling`\n- Extended\n`test_workflow_uses_exact_head_diff_and_bounded_dynamic_shards`\n- Existing RLE roundtrip, length-prediction, and distribution tests\nstill pass.\n\n## Risks and Rollback\n\n- Risk: the RNG fallback changes the sample sequence only after 32\nconsecutive\nrejections, which is below 2^-32 probability for ordinary spans. It\ncannot\ntrigger on `Pcg32`/`ThreadRng` in normal operation; the new test covers\nthe\n  degenerate path.\n- Risk: the conn-id fallback could reuse an ID only after 64 invalid\ndraws\n(probability `2^-1024` for a live RNG); it forces the low bit so the\nresult is\n  always valid.\n- Risk: the RLE rewrite must produce byte-identical output. All 56 RLE\nunit\ntests, the property tests, and the full suite pass; the diff keeps the\nsame\n  run boundaries and output writers.\n- Rollback: `git revert` restores the previous loops and the stale skill\ntext;\n  the workflow warning is independent and can be reverted alone.\n\n## Related Issues\n\nCloses #715\nRelates to #713, #714, #717, #718\nFollow-up (now largely addressed here; remaining scope is the bench\ncomparison\nand any missed mutant after the next full sweep): #726",
          "timestamp": "2026-12-01T20:31:41Z",
          "tree_id": "e24e32b32daf9fd919327bf78584237ee86e53a6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5446d933884ca97b5c4386ce23bfb8b3b30037a0"
        },
        "date": 1796157822620,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 66,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 204,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 38,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 221,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 187,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 260,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 355,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 566,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 146,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 164,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 199,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 249,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 300,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 397,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 439,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 530,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 744,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 330,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 433,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 637,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 790,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 140,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 446,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 721,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1024,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 251,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 977,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47619,
            "range": "± 467",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 232732,
            "range": "± 3560",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "2f27eb917d25665280371f4c2ffb69ea780bf8c6",
          "message": "docs(network): separate the ChaosSocket seed from delivery-order determinism (#739)\n\n## Description\n\n`ChaosConfig::seed` only pins the fault RNG. Delivery deadlines read the\nsocket clock, which falls\nback to `Instant::now()` unless `ChaosSocket::with_clock` is installed.\nThe module docs (\"Seeded RNG\nfor reproducible test scenarios\"), the `.seed(42) // Deterministic for\ntesting` example, and the\nfield docs all implied the seed alone made a scenario deterministic, so\nthe same seed could deliver\nthe same messages in a different order on a loaded runner.\n\nThis separates the two controls in the rustdoc and pins the contract\nwith a regression:\n\n- the seed pins loss, duplication, jitter, and reorder rolls;\n- `with_clock` pins delivery order and timing;\n- a reproducible delivered sequence needs both.\n\nThe new test queues 20 distinct messages under latency 50 ms, jitter 25\nms, a reorder buffer of 4,\nand reorder rate 0.5, then polls 40 times while advancing a `TestClock`\n10 ms. The same seed and the\nsame advances deliver the same sequence and drain all 20 packets.\n\nCloses #544.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — `src/network/chaos_socket.rs` is not mapped in the\nverification manifest;\n  `model-impact.py affected --base origin/main` reports no mapped impact\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness — not applicable\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/`panic!` added to production\n  code; the test module already allows them for assertions)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` — not applicable: docs and\na test only, no user-visible\n  behavior change\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** `src/network/chaos_socket.rs` (+1 test)\n\n- `test_seed_and_test_clock_reproduce_the_delivered_sequence` — 20\ndistinct messages, latency/jitter/\nreordering, 40 `TestClock` advances; asserts all 20 are delivered and\nthe two same-seed runs match.\n\n**Red evidence:** removing `.with_clock(clock.as_clock_fn())` from the\nfixture:\n\n```text\npanicked at src/network/chaos_socket.rs:1350:9:\nassertion `left == right` failed: a 400ms virtual window must drain every 75ms-maximum packet\n  left: 0\n right: 20\ntest result: FAILED. 0 passed; 1 failed\n```\n\n**Manual testing performed:**\n\n```text\ncargo nextest run --lib chaos_socket        # 58 passed\ncargo fmt --all -- --check                  # clean\ncargo clippy --workspace --all-targets --features tokio,json -- -D warnings  # clean\ncargo tfull                                 # 3822 passed, 77 skipped\ncargo test --doc                            # 160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  # clean\npython3 scripts/verification/model-impact.py affected --base origin/main  # no mapped impact\npython3 scripts/ci/agent-preflight.py --full --auto-fix                   # all checks pass\n```\n\n## Related Issues\n\nCloses #544",
          "timestamp": "2026-12-02T02:32:28Z",
          "tree_id": "6c4088f6bd030ac05077524e979b529fe106a00d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2f27eb917d25665280371f4c2ffb69ea780bf8c6"
        },
        "date": 1796179497825,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 148,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 170,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 108,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 167,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 186,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 247,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 344,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 81,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 89,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 158,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 268,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 315,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 359,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 450,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 208,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 261,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 376,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 488,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 65,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 88,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 434,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 735,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1099,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 13,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 524,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32928,
            "range": "± 169",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 156058,
            "range": "± 883",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "cfaf1a912c2b1dcdb29592bb468901984f881867",
          "message": "docs(network): state the ChaosSocket seed/clock contract precisely (#743)\n\n## Description\n\nThe seed pins the RNG stream, not a complete run. With reordering\nenabled, `apply_reordering`\nconsumes draws only when its buffer releases, and the release batch\ndepends on delivery timing; the\nsame seed with a different clock can therefore assign a different fault\nto a later packet and\ndeliver a different order. The docs claimed the seed alone reproduced\nthe fault rolls, and the user\nguide still said `.seed(42) // Deterministic for reproducible tests`.\n\nThis states the contract precisely and strengthens the regression:\n\n- `ChaosConfig::seed`, `ChaosConfigBuilder::seed`, and the `ChaosSocket`\ndeterminism section say the\nseed pins the RNG stream and a reproducible run needs the same seed\n**and** the same clock\n  advances; the seed is read at construction.\n- `ChaosSocket::set_config` documents that it replaces the configuration\nbut does not reseed.\n- `docs/user-guide.md` no longer claims seed-only determinism; a\nparagraph explains the\n  `with_clock` pairing and the `set_config` behavior.\n- `test_seed_and_test_clock_reproduce_the_delivered_sequence` now\nstaggers arrivals (4 before the\nfirst poll, then 2 every third poll), keeps the exact multiset and\nsequence assertions, and\nasserts `stats.packets_reordered` is equal across runs and greater than\nzero. The diagnostic says\n  390ms of virtual time, matching the last poll.\n\nCloses #740.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — `src/network/chaos_socket.rs` is not mapped in the\nverification manifest;\n  `model-impact.py affected --base origin/main` reports no mapped impact\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness — not applicable\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/`panic!` added to production\n  code; the test module already allows them for assertions)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` — not applicable: docs and\na test only, no user-visible\n  behavior change\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests modified:** `src/network/chaos_socket.rs` (1 strengthened\nregression)\n\n- staggered arrivals: 4 messages before the first poll, then 2 every\nthird poll\n- exact multiset `0..20`, identical delivered sequence across two\nsame-seed runs\n- `stats.packets_reordered` equal across runs and greater than zero (6\nfor seed 7)\n- delivered order for seed 7: `[1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13,\n12, 11, 15, 14, 17, 16, 18, 19]`\n\n**Red evidence:**\n\n```text\n# with_clock removed\npanicked at src/network/chaos_socket.rs:1375:9:\nassertion `left == right` failed: 40 polls (390ms of virtual time before the last poll) must drain every distinct 75ms-maximum packet exactly once\n  left: []\n right: [0, 1, 2, ..., 19]\n\n# reorder_rate(0.0)\npanicked at src/network/chaos_socket.rs:1385:9:\nthe fixture must exercise reordering, got 0 reordered packets\n```\n\n**Manual testing performed:**\n\n```text\ncargo nextest run --lib chaos_socket        # 58 passed\ncargo fmt --all -- --check                  # clean\ncargo clippy --workspace --all-targets --features tokio,json -- -D warnings  # clean\ncargo tfull                                 # 3822 passed, 77 skipped\ncargo test --doc                            # 160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  # clean\npython3 scripts/verification/model-impact.py affected --base origin/main  # no mapped impact\npython3 scripts/ci/agent-preflight.py --full --auto-fix                   # all checks pass\nmarkdownlint docs/user-guide.md; check-links.py; check-doc-claims.sh      # clean\n```\n\n## Risks\n\n- Documentation plus one strengthened test; no runtime behavior, wire,\nor API change.\n- The regression covers one configuration (latency + jitter + reordering\nwith staggered arrivals).\nThe existing seeded loss/duplication tests cover the other fault rolls.\n- `TestClock` starts at `Instant::now()`, so absolute times differ per\nrun; only relative advances\n  matter, which is what the test compares.\n- `set_config` still does not reseed; the API docs now state that rather\nthan changing behavior.\n\n## Rollback\n\n- Revert `af68673f` (or the whole branch). The change is confined to\n`src/network/chaos_socket.rs`,\n  `docs/user-guide.md`, and the generated `wiki/User-Guide.md` mirror.\n- No production behavior, wire, or API rollback is required.\n\n## Review follow-up\n\nA fresh-context reviewer checked `1e5727a2` against this description and\nreturned FAIL with one\nblocker and two minor findings:\n\n1. the wiki mirror was stale at that commit — fixed in `eed85d80`\n(`wiki/User-Guide.md` regenerated;\n   `check-wiki-sync.py` passes);\n2. the builder doc did not require the same clock advances — fixed in\n`af68673f`;\n3. the regression's doc comment still used the old \"seed pins fault\nrolls\" framing — fixed in\n   `af68673f`.\n\nThe reviewer independently reproduced the seed-7 delivered order and\n`packets_reordered = 6`, and\nconfirmed that removing `with_clock` or disabling reordering fails the\ntest.\n\n## Related Issues\n\nCloses #740",
          "timestamp": "2026-12-02T05:18:55Z",
          "tree_id": "fcf3ed620705b504c3b5c75a683ed29a6862ee24",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cfaf1a912c2b1dcdb29592bb468901984f881867"
        },
        "date": 1796189425144,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 51,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 159,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 183,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 82,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 110,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 148,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 214,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 202,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 268,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 418,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 143,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 194,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 234,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 300,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 341,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 419,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 594,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 247,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 338,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 496,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 631,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 347,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 565,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 819,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 30,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 50,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 195,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 757,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36784,
            "range": "± 178",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 180558,
            "range": "± 752",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "61763d8384b4b38a129bb8d621c1e876a5a3aa57",
          "message": "fix(sessions): use the agreed epoch for initial-sync coordinated drops (#748)\n\n> Supersedes #747: the original PR could not receive a `pull_request`\ncheck suite during the 2026-12-02 GitHub Actions/webhook outage. The\ntree is identical.\n\n## Description\n\nFixes the 2026-12-02 nightly simulation failure ([run\n46808551131](https://github.com/Ambiguous-Interactive/fortress-rollback/actions/runs/46808551131),\nshard 2, seed `46808551131318`).\n\nA `remove_player` request issued while the requester was still in\ninitial `Synchronizing` derived its participant set from the local\nreachable view (`[1, 2, 3]`, omitting running peer 0). Peers that had\nalready reached `Running` validated every prepare against the agreed\nmembership epoch (`[0, 1, 2, 3]`) and discarded all 471 retransmissions\nas `GenerationChanged`. The requester timed out in `Inventory` with only\nits own report, failed closed, and the survivors never certified the\nremoval, so the mesh froze at the pre-removal frontier.\n\n`coordinated_drop_participants` now always derives the agreed membership\nepoch minus the target handles. A synchronizing requester emits the same\nparticipant set every `Running` peer validates against; if it cannot\nreach the epoch's strict majority the operation still fails closed as\ndocumented. Docs and their wiki mirrors no longer claim a local\nreachable view during initial synchronization.\n\n**User-visible behavior change:** a lone survivor in a\nthree-or-more-player lobby can no longer mint a local one-survivor\ncertificate for an offline peer before reaching `Running`. Such a\nrequest now fails closed (`ParticipantLost` or the operation deadline),\nlatches the terminal halt state, and requires a rebuild. The two-player\none-member certificate is unchanged and remains covered. This is the\nsame participant-set quorum already required while `Running`\n(#504/#509); the old initial-sync exception was the source of the wedge.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking API; one documented initial-sync behavior\nchange)\n\n## Verification Impact\n\n- [x] `updated: participant-split-view` — `CoordinatorSplitView.tla`\nalready encodes the shared-epoch rule; this PR registers the\nsynchronizing-state regression test under the modeled component, updates\nthe user-facing contract wording, and records the design decision in\n`.agents/skills/design-decisions/references/network.txt`. `python3\nscripts/verification/model-impact.py affected --base origin/main`\nreports `verification update: present`.\n- [x] RED witness: the new unit test fails against the old\nreachable-view branch (`[1,2,3]` instead of `[0,1,2,3]`), and the exact\nseed fails on `main` and passes with the fix (details below).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new\n`unwrap`/`expect`/`panic!`/`todo!`)\n- [x] I have added tests that prove my fix is effective\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] No new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::coordinated_drop_participants_use_the_agreed_epoch_before_running`\n— fails on the old branch (participant set `[3]` instead of `[0, 1, 2,\n3]`).\n-\n`simulation::fleet::nightly_ci_2026_12_synchronizing_requester_seed_holds_invariants`\n— ignored long regression for seed `46808551131318`.\n-\n`sessions::peer_drop::p2p_continue_without_drop_during_synchronizing_fails_closed`\n— updates the old three-player initial-sync expectation to the new\nfail-closed contract and asserts the terminal halt latch (a second\nremoval returns `WrongProtocolState { current_state: \"Halted\" }`).\n-\n`sessions::peer_drop::p2p_remove_player_during_synchronizing_commits_a_one_member_certificate`\n— keeps explicit coverage of the two-player one-member certificate\nduring initial sync.\n- `nightly_ci_2026_12_synchronizing_requester_seed_holds_invariants` is\nadded to the nightly job filter, so the exact seed runs automatically.\n\n**Manual testing performed:**\n\n- Reproduced the nightly failure on `main` @ `37a58ffd` in 0.17 s\nrelease with\n`FORTRESS_SIM_REPRO seed=46808551131318 n_players=5 steps=5000\nnoise=Rough`; instrumented validation showed every discarded prepare\ncarried `participants=[1,2,3]`.\n- Ran all eight nightly fleet shards locally with\n`FORTRESS_SIM_TIER=nightly FORTRESS_SIM_SEED_BASE=46808551131` (the\nfailing CI run id) and the `ci-simulation-nightly` profile. All eight\nsimulation assertions passed and all eight census artifacts validated; a\nclean shard-1 rerun passes after the parallel run's census-publish\ncollision.\n- Ran the four nightly targeted probes (`h_skew`, `h_osc`, `h_bloat`,\n`h_pollcap`) and `merge_nightly_sometimes_state_census` against the same\nartifacts: 4/4 probes pass and the merge validates.\n- `cargo tfull`: 3824 passed, 78 skipped, 0 failed. `cargo test --doc`:\n169 passed, 56 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: exit 0;\n`wasm32-unknown-unknown` and `wasm32-unknown-emscripten` `cargo check\n--no-default-features`: exit 0.\n- `./scripts/verification/verify-tla.sh CoordinatorSplitView` → PASS (1\npassed, 0 failed, 30 skipped).\n- `python3 scripts/verification/model-impact.py affected --base\norigin/main` → exit 0, `verification update: present`.\n\n## Risks and Rollback\n\n- **Availability:** an initial-sync removal now needs the\nparticipant-set strict majority. A lone survivor in a\nthree-or-more-player lobby cannot retire an offline peer until another\nparticipant is reachable; the attempt fails closed and the application\nmust rebuild the session. This matches the `Running` quorum and removes\nthe split-view exception that caused the wedge.\n- **No wire or state-format change:** participant derivation and\nvalidation only; existing traces and golden bytes are unaffected.\n- **Rollback:** revert commits `3c5e34d9` and `8057b058`. The TLA+ model\nand protocol are unchanged.\n\n## Explain-back\n\nThe old `coordinated_drop_participants` had two derivations: `Running`\nused the agreed epoch, while any other state used the local reachable\nendpoints. A peer that was still `Synchronizing` could therefore emit a\nprepare that omitted a peer already `Running`. Every `Running` peer\nvalidates a prepare by exact equality against its epoch, discarded the\nreduced set 471 times in the failing seed, and the requester timed out\nin `Inventory`; the survivors never certified and the mesh froze. The\ndiff deletes the second derivation. The requester now emits the epoch\nminus the target, the same set every peer validates, so reports reach\nthe coordinator and the removal commits (the green seed ends at frame\n1532 on the live peers). A requester that cannot reach the\nparticipant-set quorum still fails closed rather than minting a\nsplit-view certificate.\n\n## Related Issues\n\nFixes #746. Relates to #504, #509.",
          "timestamp": "2026-12-02T18:28:42Z",
          "tree_id": "2aa396cd206c84037c9baeba1cba82eb68e5d864",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/61763d8384b4b38a129bb8d621c1e876a5a3aa57"
        },
        "date": 1796237936278,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 40,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 90,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 138,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 186,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 274,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 174,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 212,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 258,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 297,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 371,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 180,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 222,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 360,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 434,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 53,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 359,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 600,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 904,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 482,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27083,
            "range": "± 89",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 127986,
            "range": "± 397",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "a3c0f20d56337c2bc7b3e105acf1cfdd17d5d5a1",
          "message": "fix(verification): index tests from Cargo crate roots and declarations (#759)\n\n## Description\n\nThe verification manifest uses exact libtest/nextest IDs, but\n`test_index` still\nderived `src/` module names from the file layout. A `#[path]`-renamed\nmodule was\nindexed under its file stem, a `#[cfg(not(test))]` module was indexed\neven\nthough rustc never compiles it, workspace-member tests under `tests/`\nwere\nskipped, and name-literal test macros produced names the index could not\nsee.\n\nThis change walks every Cargo package from its own crate roots (library,\nbinaries, and integration tests), following `mod` declarations,\n`#[path]`, and\n`cfg` gating. The root package and every `[workspace] members` package\nare\nincluded. Name-literal config and nightly-shard macros become explicit\n`#[test]` wrappers, so the index and compiler see the same names;\n`proptest!`\nremains the documented exception.\n\nGoal: make the model-impact exact-name contract accept the test names\nnextest\nactually reports and reject names no compiled module defines.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` reports\n`No mapped verification impact`.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`scripts/tests/test_model_impact.py::test_src_path_attribute_uses_the_declared_module_name`\n-\n`scripts/tests/test_model_impact.py::test_src_cfg_disabled_module_is_not_indexed`\n-\n`scripts/tests/test_model_impact.py::test_workspace_member_crate_tests_are_indexed`\n-\n`scripts/tests/test_model_impact.py::test_explicit_wrapper_for_a_name_literal_macro_is_indexed`\n-\n`scripts/tests/test_model_impact.py::test_explicit_test_target_outside_tests_is_indexed`\n-\n`scripts/tests/test_model_impact.py::test_autotests_false_skips_conventional_targets_but_keeps_declared`\n-\n`scripts/tests/test_model_impact.py::test_custom_lib_path_is_indexed_as_a_crate_root`\n-\n`scripts/tests/test_model_impact.py::test_autobins_false_keeps_declared_binary_tests_only`\n- `tests/config.rs`: replaced the `pastey` name-literal macros with\nexplicit\n`#[test]` wrappers for the same `new_equals_default` and `copy_clone`\ncases.\n- `tests/simulation/fleet.rs`: replaced the nightly-shard name-literal\nmacro\n  with eight explicit ignored `#[test]` wrappers.\n\n**RED witness:**\n\nA frozen `HEAD` worktree with only the new test file copied in fails the\nnew\nresolution fixtures for the intended reasons:\n\n```text\n$ git worktree add --detach /tmp/opencode/red-model-impact HEAD\n$ cp scripts/tests/test_model_impact.py /tmp/opencode/red-model-impact/scripts/tests/test_model_impact.py\n$ cd /tmp/opencode/red-model-impact && python3 -m pytest scripts/tests/test_model_impact.py -q \\\n    -k 'src_path_attribute or src_cfg_disabled or workspace_member_crate'\nE   assert None == (.../src/wire_golden_v1.rs)  # declared name missing\nE   assert 'hidden::hidden_test' not in {...}    # cfg(not(test)) indexed\nE   assert None == (.../tests/member/src/main.rs)  # member test missing\n3 failed, 148 deselected\n\n$ git worktree add --detach /tmp/opencode/red-model-impact-targets 093f5490\n$ cp scripts/tests/test_model_impact.py /tmp/opencode/red-model-impact-targets/scripts/tests/test_model_impact.py\n$ cd /tmp/opencode/red-model-impact-targets && python3 -m pytest scripts/tests/test_model_impact.py -q \\\n    -k 'explicit_test_target_outside or autotests_false or custom_lib_path or autobins_false'\n4 failed, 152 deselected\n```\n\n**Green evidence:**\n\n```text\n$ python3 -m pytest scripts/tests/test_model_impact.py -q\n163 passed\n\n$ python3 scripts/verification/model-impact.py check\nmodel-impact check: OK (11 components, 41 symbols, 87 artifacts)\n\n# Cargo behavior checked directly: tests/helper/main.rs is an automatic test\n# target (cargo metadata reports kind=test), so it stays in the target patterns.\n# Explicit [lib]/[[bin]]/[[test]] paths and autobins/autotests opt-outs are\n# covered by the new fixtures above.\n\n# Nextest reports 3867 test IDs across the targeted suites.\n# 145 are missing from test_index, all `proptest!`-generated (#736 exception);\n# every golden #[path], member-crate, config, and nightly-shard name resolves.\n# Indexed-but-not-reported feature-gated names are tracked separately in #761.\n\n$ cargo nextest run --test config\n140 tests run: 140 passed, 0 skipped\n\n$ cargo nextest list --test simulation --run-ignored ignored-only \\\n    -E 'test(nightly_seed_shard_)'\n# lists all eight simulation::fleet::nightly_seed_shard_{0..7}_holds_invariants\n\n# Differential test-ID sets, main before vs branch after:\n# config: 140 == 140, including all 7 new_equals_default/copy_clone IDs\n# nightly shards: 8 == 8, identical names\n\n$ cargo fmt --all -- --check\nexit 0\n$ cargo clippy --workspace --all-targets --features tokio,json\nexit 0, no warnings\n$ cargo tfull\n3824 tests run: 3824 passed (2 slow), 78 skipped\n$ cargo test --doc\n160 passed; 0 failed; 52 ignored\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items\nexit 0\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix\nAll agent preflight checks passed.\n$ python3 scripts/hooks/validate-agent-skills.py\nValidated 48 Agent Skills.\n$ bash scripts/docs/check-agent-skills.sh\nAll checks passed\n$ python3 scripts/docs/check-links.py\nErrors: 0, Warnings: 0\n$ bash scripts/ci/check-doc-claims.sh\nSUCCESS\n```\n\n## Review Response\n\nCodeRabbit round 1 raised five major findings against the first head.\nFour were\nvalid and are fixed in `c018cf16` with RED-then-green fixtures:\n\n- explicit `[[test]]` paths outside `tests/` are now target roots;\n- `autotests = false` skips conventional integration targets while\nexplicit\n  `[[test]]` targets remain;\n- `[lib].path`, `[[bin]].path`, and `[[test]].path` are honored;\n- automatic integration opt-outs are no longer indexed.\n\nThe nested-`tests/<name>/main.rs` finding is not applicable: `cargo\nmetadata`\nreports that file as an automatic test target, and `5afbbf38` pins it.\nThe\nremaining minor finding (implicit path-dependency workspace members and\n`workspace.exclude`) is filed as #760; no current member uses that\nlayout.\nCodeRabbit round 2 raised six more findings. Five were valid and are\nfixed in\n`25bf818f`:\n\n- `package.autolib = false` skips the conventional library root;\n- `[workspace].exclude` applies to glob-discovered members;\n- a package is anchored as soon as any Cargo target is discovered, so an\n  orphan `src/` file cannot be indexed by path;\n- the two lockfile threads are stale: `Cargo.lock` already removes\n`pastey`\n(7-line deletion in this PR; `git show HEAD:Cargo.lock` has no\n`pastey`).\n\nCodeRabbit round 3 found `test = false` targets were still indexed;\nfixed in\n`09540c42` with `test_targets_with_test_false_are_not_indexed`. Round 4\nfound a\nvirtual workspace root and example-only packages could still use the\nfallback;\nfixed in `8a92c3d3` with `test_virtual_workspace_root_is_not_indexed`\nand\n`test_package_with_only_an_example_does_not_fall_back`. Round 5 found\nthe\nexclude glob crossed directory separators; fixed in `fefdaa02` with\n`test_workspace_exclude_glob_does_not_cross_directories`. All review\nthreads are\nresolved.\n\n## Explain-back\n\nThe old index treated a file's on-disk location as its module path. That\nonly\nworks when the directory layout and `mod` declarations agree. This diff\nreplaces\nthe assumption with a Cargo-aware walk: for each package, discover\ntarget roots\nfrom the manifest and Cargo defaults, follow `mod` declarations\n(including\ninline modules and `#[path]`) to map every reachable file to the module\npath\nlibtest reports, and index `#[test]` functions only in those files.\n`cfg` is\nevaluated for a test build, so `#[cfg(not(test))]` files are excluded.\nWorkspace\nmembers are read from `members` minus `exclude`, so member tests are not\nskipped. `test_index` also scans declared targets outside\n`src/`/`tests/`.\nMacro-generated names stay invisible, so name-literal test macros became\nexplicit `#[test]` wrappers; the remaining `proptest!` exception is\ndocumented.\n\nThe remaining failure modes are a missed or misnamed test name: if Cargo\ntarget\ndiscovery misses a configured path, a compiled test is absent from the\nindex; if\nthe `mod` walk mis-resolves a path, the index can accept or reject the\nwrong\nname. The new fixtures pin explicit `[lib]`/`[[bin]]`/`[[test]]` paths,\n`autolib`/`autobins`/`autotests`, workspace excludes, `#[path]`, `cfg`,\nand\nworkspace members. Production code, the wire format, and runtime\nbehavior are\nuntouched.\n\n## Size Note\n\nThe diff is net +784 lines (883 insertions / 99 deletions), above the\nusual\n400-line review target. It stays one PR because #735, #736, #738, and\n#744 are\nthe same `test_index` exact-name root cause and share\n`scripts/verification/model-impact.py` +\n`scripts/tests/test_model_impact.py`.\nThe Python fixtures are 465 lines, and the review rounds added Cargo\ntarget-configuration cases rather than unrelated work. It remains below\nthe\n1,000-line stop threshold. Splitting now would leave the index\nhalf-correct and\nforce the same test file to be reopened four times.\n\n## Risks and Rollback\n\n- **Risk:** a `src/` file that no crate root declares was previously\nindexable\nby its path and is now rejected. That is the intended fail-closed\nbehavior:\nrustc does not compile it, so libtest cannot report a test from it. The\nsynthetic-fixture fallback keeps fixtures without a\n`src/lib.rs`/`main.rs`\n  working, while the real tree is authoritative.\n- **Risk:** replacing the test macros removes their data-driven\ncompression.\nThe explicit wrappers preserve the exact test names, attributes,\npresets, and\n  assertions; `cargo nextest run --test config` and the full tier pass.\n- **No production, wire, state-format, workflow, required-check, or\npublic API\n  change.**\n- **Rollback:** revert the squash commit. No data or protocol migration.\n\n## Related Issues\n\nFixes #735.\nFixes #736.\nFixes #738.\nFixes #744.\n\nSession: `ses_dc6c51287fferncYvfh3OMA5Dx`.",
          "timestamp": "2026-12-03T01:09:10Z",
          "tree_id": "1a83dc76c0a07b11309dd533ef8347fcca3a5b4c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a3c0f20d56337c2bc7b3e105acf1cfdd17d5d5a1"
        },
        "date": 1796260927090,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 203,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 38,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 74,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 237,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 84,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 158,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 194,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 302,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 246,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 350,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 563,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 132,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 155,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 195,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 249,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 301,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 410,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 439,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 534,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 761,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 383,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 446,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 641,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 820,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 116,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 151,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 466,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 748,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1070,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 37,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 70,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 260,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1065,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48641,
            "range": "± 377",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 241125,
            "range": "± 7560",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "532e9d18fdec8d4a0ed1ffc19660c2de53c9595e",
          "message": "fix(sessions): fail closed when a coordinated-drop cut is below held_at (#542) (#771)\n\n## Description\n\nA coordinated-drop certificate could certify a cut below a participant's\nadmitted confirmed\nhigh-water. That participant would then rewind and rewrite inputs it had\nalready reported as final,\nand a commit more than `max_prediction` below its hold would be\npartially applied. This change makes\nthe certificate fail closed instead:\n\n- `coordinated_drop_mark_ready` refuses to emit Ready when `cut <\nheld_at`.\n- `coordinated_drop_apply_commit` refuses to apply the certificate when\n`cut < held_at`.\n- a late inventory report whose `exposed_confirmed` exceeds an\nalready-locked cut is discarded as a\npeer-scoped artifact; the reporter itself refuses the matching\nReady/Commit and stays\n  fail-closed.\n- a hold-gate refusal is participant-local: the session fails closed\nwithout broadcasting an\nauthoritative abort, so the surviving strict majority can still complete\nthe removal while the\n  refusing member stops contributing.\n\n`held_at` is the maximum of the local confirmed frame and the\nexposed-confirmed high-water captured\nwhen the participant admitted the prepare. The active attempt already\nclamps `confirmed_frame()` at\n`held_at`, so later confirmation cannot move the bound. The trade is the\naffected participant's\navailability, never a silent confirmed-history rewrite.\n\nCloses #542. Per the maintainer re-scope recorded on #542, the N=5\nend-to-end one-way-loss fixture\nwith replay/spectator assertions moves to #770; #542 criteria 1, 2, and\n4 are delivered here.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: mapped Rust tests` — `provisional-ready` owns\n`coordinated_drop_mark_ready` and is\n      covered by `ready_rejects_a_cut_below_the_admitted_hold` and\n`active_attempt_caps_confirmation_at_the_admitted_hold`;\n`coordinated-barrier` now owns\n`coordinated_drop_apply_commit` / `coordinated_drop_accept_report_from`\nand is covered by\n      `commit_rejects_a_cut_below_the_admitted_hold` and\n`late_inventory_above_the_locked_cut_is_rejected`.\n`docs/specs/formal-spec.md` SAFE-12 records\n      the runtime gate.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below) —\nno new or changed proof; the mapped change is a session admission guard,\nnot a proven kernel.\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` reports\n`provisional-ready [bounded]` and `coordinated-barrier [modeled]`, both\nwith\n`verification update: present`.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory —\nN/A, no public API change\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `ready_rejects_a_cut_below_the_admitted_hold` — a five-player attempt\nwhose admitted `held_at`\nexceeds the locked cut: `mark_ready` returns `ConflictingHistory`; the\ndrive path latches\nfail-closed, caps confirmation at `held_at`, emits no removal event, and\nbroadcasts no\n  authoritative `DropAbort`.\n- `active_attempt_caps_confirmation_at_the_admitted_hold` — an active\nattempt clamps\n`confirmed_frame()` to `held_at`; advancing every slot's receipt to 20\nafter admission cannot move\nthe cap. This is a characterization pin that passes pre-fix and answers\nthe stale-hold review\n  concern.\n- `commit_rejects_a_cut_below_the_admitted_hold` — a ready-quorum\ncertificate at a cut below the\n  admitted hold is rejected without freezing or dropping the target.\n- `late_inventory_above_the_locked_cut_is_rejected` — an inventory above\na locked cut is discarded\nand not relayed; a report at the cut is still admitted (positive\ncontrol).\n\n**Red evidence (pre-fix, `main` @ `ce9b26be` + the three behavioural\ntests only):**\n\n```text\ncommit_rejects_a_cut_below_the_admitted_hold:\n  left: Ok(())  right: Err(ConflictingHistory)\nlate_inventory_above_the_locked_cut_is_rejected:\n  \"a late inventory above the locked cut must not be admitted\"\nready_rejects_a_cut_below_the_admitted_hold:\n  left: Ok(())  right: Err(ConflictingHistory)\n```\n\n**Validation run on the final head (`e933b697`):**\n\n- `cargo fmt --all -- --check` — pass\n- `cargo clippy --workspace --all-targets --features tokio,json` — pass\n- `cargo tf` — 3023 passed, 513 skipped\n- `cargo tfull` — 3828 passed (1 slow), 78 skipped\n- `cargo test --doc` — 160 passed, 52 ignored\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` — pass\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` — all checks\npassed\n- `python3 scripts/verification/model-impact.py check` — OK (11\ncomponents, 43 symbols, 91 artifacts)\n- `./scripts/verification/verify-tla.sh CoordinatedReadyDigest` — 3\npassed, 0 failed\n- `cargo check --target wasm32-unknown-unknown --no-default-features` —\npass\n- `cargo check -p wasm-browser-smoke --features hot-join --target\nwasm32-unknown-unknown --lib --tests` — pass\n- `cargo check --target wasm32-unknown-emscripten --no-default-features`\n— pass\n- `cargo +nightly-2026-08-26 check --manifest-path\ntests/godot-emscripten/Cargo.toml --locked --target\nwasm32-unknown-emscripten` — pass\n- `python3 scripts/docs/check-links.py` — 1542 links, 0 errors\n- `bash scripts/ci/check-doc-claims.sh` — pass\n- `python3 scripts/docs/check-wiki-sync.py` — 30 generated files in sync\n- `npx markdownlint ...` on changed Markdown — pass\n- `python3 scripts/hooks/check-changelog-release-ready.py` — 24 entries,\n655 words, longest 272 chars\n\n**Kani (owning harnesses for the mapped symbols):** not runnable in this\ndevcontainer because the\nlocal `cargo kani` is 0.68.0 while `.kani-version` pins 0.67.0; 0.68's\nnightly rejects the\npre-existing `src/sync_layer/mod.rs:1811` `assert!` under\n`#![deny(warnings)]` before any proof\nruns. The pinned PR lane runs the three `proof_ready_*` harnesses. Filed\n#769 for the local version\ndrift.\n\n## Adversarial review (code-review 1F)\n\n**Mode:** Pre-merge high-risk (untrusted drop-control state machine).\n\n**Scope:** `coordinated_drop_mark_ready`,\n`coordinated_drop_apply_commit`,\n`coordinated_drop_accept_report_from`, `coordinated_drop_fail_closed`,\nand the drive commit/Ready\npaths.\n\n**Questions:**\n1. Can a peer-controlled artifact force a cut below `held_at` to be\napplied? No; both gates reject\nbefore any freeze/membership mutation, and a late Inventory above the\nlock is not admitted.\n2. Can a hostile late report or commit DoS a healthy session? A late\nInventory is discarded\n(`Ok`, no relay); a commit is validated against the active\noperation/cut/digest/quorum before\n   the hold gate.\n3. Does the refusal fence the healthy majority? Fixed on `516362fc`: a\nhold-gate refusal is\nparticipant-local and does not broadcast an authoritative `DropAbort`;\nthe majority can still\n   commit, and the refusing member stays fail-closed.\n\n**Findings resolved:** the authoritative-abort liveness race (Major,\nfixed with the local-refusal\npath and a no-abort assertion), stale commit/Ready doc contradictions\n(Minor, fixed), and the\n`apply_commit`/`accept_report_from` manifest mapping gap (Minor, moved\nto `coordinated-barrier`).\n\n**Exit criteria:** no Critical/High finding remains; the behaviour\nchange has a red-first regression\nplus the cap characterization; the fresh-context review reproduced the\nred tests and found no\napply path below `held_at`.\n\n## Risks and rollback\n\n- **Risk:** a participant whose admitted hold exceeds the certified cut\nleaves `Running`\n(fail-closed) instead of continuing on a rewritten history. This is the\nintended CP posture; the\n  recovery boundary is a fresh session.\n- **Risk:** a late inventory above the locked cut is discarded, so that\nreporter cannot contribute\nto this certificate. The surviving strict majority still completes the\nremoval.\n- **Rollback:** revert the squashed merge commit on `main`; no wire or\nstate-format change, so peers on\n  the reverted build interoperate with peers on this build.\n\n## Review-round fixes\n\n- `57b6a3e0`: commit hold gate moved after active-certificate\nvalidation; added the\n  confirmation-cap test.\n- `516362fc`: hold-gate refusal stays participant-local (no\nauthoritative abort), docs accurately\ndistinguish local refusal from an authoritative fence, and the manifest\nmaps the commit/report\n  gates to `coordinated-barrier`.\n- `8b3fd0a9`: the confirmation-cap test advances every slot receipt to\n20, so the clamp is\n  exercised across the whole fold rather than one slot.\n- `e933b697`: the commit hold refusal is classified from the rejected\ncommit cut, independent of\nthe local locked cut; `apply_commit` is unreachable with `active.cut ==\nNone` from the drive path,\n  so this is defense in depth.\n\n## Related Issues\n\nCloses #542 (criteria 1, 2, 4; criterion 3 re-scoped by maintainer\ncomment to #770)\nFollow-up: #770 (N=5 one-way-loss end-to-end fixture)\nFollow-up: #769 (devcontainer Kani pin drift)\nRelates to #746",
          "timestamp": "2026-12-03T18:31:15Z",
          "tree_id": "31ff17fabd4db71e17a92952c0e93e42d99fcf25",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/532e9d18fdec8d4a0ed1ffc19660c2de53c9595e"
        },
        "date": 1796323434204,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 187,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 201,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 90,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 147,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 244,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 344,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 293,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 397,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 586,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 178,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 216,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 297,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 376,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 471,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 561,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 664,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 865,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 384,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 468,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 674,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 836,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 415,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 679,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 980,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 253,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1116,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49812,
            "range": "± 190",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 233476,
            "range": "± 1451",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "45484ebfbd0894437a58336ebaca41ba5a004b76",
          "message": "test(sessions): catch the coordinated-drop hold and abort-relay mutants (#774) (#779)\n\n## Description\n\nThe mutation lane on the #771 merge (`532e9d18`) reported six missed\nmutants in the coordinated-drop\nsafety guards (issue #774):\n\n- `coordinated_drop_local_hold_violation -> true` and its `<` → `<=`;\n- `coordinated_drop_commit_below_held_at` `<` → `<=`, `>`, and `==`;\n- `delete !` on the `commit_below_hold` relay decision in\n`drive_coordinated_drop`.\n\nThe guards were correct; the suite had no assertion at the admitted-hold\nequality boundary and no\ndrive-path check that a non-hold commit failure still relays an\nauthoritative abort. This PR adds:\n\n- `hold_guards_are_strict_about_the_admitted_boundary`: direct\nassertions at `cut <`, `==`, and `>`\n  `held_at`, plus the `cut == None` case, for both predicates.\n- `below_hold_commit_failure_stays_participant_local`: drives a\nbelow-hold commit through\n  `drive_coordinated_drop` and asserts no `DropAbort` is queued.\n- `non_hold_commit_failure_relays_an_authoritative_abort`: forces a\ngeneration rejection at\n  `cut == held_at` and asserts an authoritative `DropAbort` is queued.\n- A `ready_commit_attempt_for_relay_tests` fixture that puts the local\nparticipant first so the\n  drive path reaches the commit branch.\n\nNo production behavior changes.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` → `No mapped\nverification impact (base origin/main).` The diff is confined to\n`#[cfg(test)]` code.\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nRED evidence for this test PR is the mutation report itself: each of the\nsix mutants listed in #774\nwas missed before this PR. The targeted `cargo mutants` run below shows\neach is now caught.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly — test-only\n- [ ] I have added an entry to `CHANGELOG.md` — test-only\n- [ ] I have updated relevant examples in the `examples/` directory —\nN/A\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `hold_guards_are_strict_about_the_admitted_boundary`\n- `below_hold_commit_failure_stays_participant_local`\n- `non_hold_commit_failure_relays_an_authoritative_abort`\n- `ready_commit_attempt_for_relay_tests` (fixture)\n\n**Manual testing performed:**\n\n- Targeted `cargo mutants --file src/sessions/p2p_session.rs -F\n'4842:9:.*with true|4845:68:\nreplace < with <=|4858:46: replace < with (<=|>|==)|5718:59: delete !'`:\n**`6 mutants tested in 7m: 6 caught`** (baseline 80 s build + 73 s test;\nauto timeout 740 s).\nThe filter lists exactly the six locations from #774; the unmutated\nbaseline passes.\n- `cargo nextest run --features tokio,json,hot-join -p fortress-rollback\n--lib` for the three new\n  tests: 3 passed.\n- Full tier: `cargo tfull` → **3831 passed, 78 skipped, 0 failed** (70\ns); `cargo test --doc` →\n160 passed, 52 ignored; `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps\n--features\nhot-join,tokio,json,sync-send --document-private-items` → rc 0; `cargo\nclippy --workspace\n--all-targets --features tokio,json` → rc 0; `cargo fmt --all --\n--check` → rc 0.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal, evidence, risks, rollback\n\n- **Goal:** every mutant from #774 is caught by an assertion, not by a\ntimeout, with no production\n  change.\n- **Evidence:** the targeted mutation report and full-tier results\nabove.\n- **Risks:** test-only; the new fixture pins private attempt fields, so\na future field addition must\n  update the fixture like the other attempt literals in this module.\n- **Rollback:** revert this squash.\n\n## Related Issues\n\nFixes #774. Relates to #771, #770, #542, #616.\n\nCo-authored-by: wallstop <wallstop@users.noreply.github.com>",
          "timestamp": "2026-12-03T20:25:39Z",
          "tree_id": "22fed2b2a500944019e9f4d09163d6632597614a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/45484ebfbd0894437a58336ebaca41ba5a004b76"
        },
        "date": 1796330326659,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 187,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 201,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 141,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 165,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 221,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 310,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 295,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 391,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 603,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 177,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 216,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 320,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 372,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 472,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 560,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 663,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 866,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 349,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 454,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 674,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 825,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 412,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 697,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 981,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 254,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1187,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 50286,
            "range": "± 565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234704,
            "range": "± 1382",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "94d8cf2c552e2a24b20a86243ba1ffe803405b8c",
          "message": "fix(sessions): defer hot-join removal until the snapshot epoch is imported (#749) (#783)\n\n## Description\n\nCloses #749.\n\nA hot-join joiner starts with an empty `certified_dropped` set; the\nsurvivors' list arrives only when\nthe initial state snapshot is applied. If the application called\n`remove_player` before that apply,\nthe joiner derived its participant set from the full configured roster,\nsent a prepare naming a slot\nthe survivors had already certified dropped, and every survivor\ndiscarded it. The joiner then failed\nclosed at the two-second operation deadline and latched the terminal\nhalt, forcing a session rebuild\neven though the removal was otherwise valid.\n\nThis PR queues an explicit removal intent until the snapshot apply\nimports the certified exclusions,\nthen starts it against the imported epoch. `remove_player` still returns\n`Ok` (intent accepted, not\ncommitted), and no `PeerDropped` is emitted before the apply. Automatic\ntimeout removals keep their\nexisting fail-closed path: when the missing endpoint is the coordinator\nthe join cannot complete, and\nthe buffered-joiner teardown must not be delayed by a queued removal.\n\nThe regression test stages a real N-peer serve whose snapshot certifies\none slot dropped, requests a\nremoval before the apply, proves no attempt opens against the\npre-snapshot epoch, then concludes the\nbuffered attempt and proves the deferred operation starts with\nparticipants `[0, 3]` (imported epoch\n`[0, 2, 3]` minus target 2).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main` → \"No mapped\n  verification impact (base origin/main).\")\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nNo Kani/TLA+/Z3 proof was added or changed. The regression's non-vacuity\nwitness is the targeted\nrevert recorded below.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n(`docs/user-guide.md`,\n  `docs/specs/api-contracts.md`, rustdoc, generated `wiki/` mirror)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory (no\nexample uses this path)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Added\n`sessions::p2p_session::tests::hot_join_joiner_defers_remove_player_until_the_snapshot_imports_exclusions`\n(hot-join feature): stages a 4-player N-peer joiner, buffers a snapshot\ncertifying slot 1 dropped,\nrequests `remove_player(2)` before the apply, asserts no attempt opens,\nconcludes the buffered\nattempt with `JoinCommitted`, and asserts the imported epoch is `[0, 2,\n3]` and the deferred\n  attempt opens with participants `[0, 3]`.\n- Added\n`sessions::p2p_session::tests::hot_join_joiner_drains_queued_automatic_intent_before_snapshot_import`\n(hot-join feature): stages explicit handle 0 and automatic handle 2 so\nthe automatic intent sorts\nbehind the explicit one, proves the automatic one still drains before\nthe snapshot while the\nexplicit one waits, and pins the review finding that the snapshot gate\nmust not delay the\n  buffered-coordinator-loss teardown.\n- Added\n`sessions::p2p_session::tests::hot_join_joiner_drains_queued_automatic_coordinator_intent_before_snapshot_import`\n(hot-join feature): the automatic intent targets the coordinator (handle\n0), pinning the\n  coordinator-loss teardown path directly.\n- Added\n`sessions::p2p_session::tests::hot_join_joiner_abandons_deferred_intents_on_terminal_teardown`\n(hot-join feature): proves a queued intent is dropped on terminal\nteardown and `remove_player`\nthen reports `WrongProtocolState` instead of accepting an intent that\ncan never start.\n- Targeted revert (non-vacuity): disabling the early queue guard and the\ndrain gate makes the\ndeferral test fail with `left: Some(1), right: None` at \"no attempt may\nstart before the snapshot\nimports the exclusions\" — the pre-fix joiner opened operation sequence 1\nimmediately. Reverting\nthe drain selection to first-handle-only makes the ordering test fail\nwith \"the queued automatic\nintent must drain before the snapshot even when an explicit intent sorts\nfirst\".\n\n**Manual testing performed:**\n\n- Targeted hot-join tests: 5 passed.\n- `cargo nextest run -p fortress-rollback --features hot-join --lib\nsessions::p2p_session::tests`:\n  482 passed, 0 failed.\n- `cargo nextest run -p fortress-rollback --features tokio,json,hot-join\n--test sessions`:\n  308 passed, 0 failed.\n- Fast tier `cargo tf`: 3026 passed, 513 skipped.\n- Full tier `cargo tfull`: 3835 passed, 78 skipped, 1 slow.\n- `cargo test --doc`: 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send\n  --document-private-items`: passed.\n- `cargo clippy --workspace --all-targets --features\ntokio,json,hot-join`: passed.\n- `cargo clippy -p fortress-rollback --lib --features tokio,json -- -D\nwarnings` and\n`cargo clippy -p fortress-rollback --lib --no-default-features -- -D\nwarnings`: passed\n(the fresh-context review's Major finding: the no-`hot-join` build\npreviously hit\n  `clippy::unused_self`).\n- WASM portability: `cargo check --target wasm32-unknown-unknown\n--no-default-features` and\n`cargo check -p wasm-browser-smoke --features hot-join --target\nwasm32-unknown-unknown --lib\n  --tests`: passed.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n- Docs: `check-links.py`, `check-wiki-sync.py`, `check-doc-claims.sh`,\nmarkdownlint, `typos`,\n`check-changelog-unreleased.py`, `check-changelog-release-ready.py`, and\n`sync-version.sh\n  --check`: passed.\n\n**Fresh-context review performed:**\n\nA separate reviewer audited the diff against `origin/main` and reported\none Major and four Minor\nfindings; all were resolved on the final head:\n- **Major:** `clippy::unused_self` in the no-`hot-join` build (workspace\nclippy passed only via\nfeature unification). Fixed with `cfg_attr(not(feature = \"hot-join\"),\nallow(clippy::unused_self))`;\n  both single-package `-D warnings` lanes pass.\n- **Minor:** a deferred intent for a target the snapshot already\ncertifies dropped was silently\nconsumed. Documented the snapshot-authority outcome in rustdoc, the user\nguide, and the API\n  contract.\n- **Minor:** a queued intent could survive a terminal joiner teardown.\nTeardown now clears the queue\n  and `remove_player` reports `WrongProtocolState`; regression added.\n- **Minor:** the automatic-drain test rationale did not distinguish the\ncoordinator case. Added the\ncoordinator-target regression, generalized the rationale comment, and\nkept the ordering test.\n- **Minor:** the changelog dropped \"strict\" from the certificate\nthreshold. Restored \"participant-set\nstrict majority\" while keeping the release-ready budget (24 entries,\nlongest 272 chars).\n\n## Risks and Rollback\n\n- **Risk:** a deferred intent can wait until the join completes; if the\njoin tears down instead, the\nqueued intent is dropped with the session and the application must\nrebuild, which is the existing\n  documented teardown recovery.\n- **Note:** if the imported snapshot already certifies the queued target\ndropped, the intent is\nsatisfied by the snapshot's authority without minting a second operation\nfor that sequence space.\n- **Risk:** automatic timeout removals are deliberately not deferred;\nthey keep the pre-existing\nfail-closed path so coordinator loss during a buffered join still tears\ndown promptly.\n- **Rollback:** revert commit `c688e45f`; no wire, state-format, or\npublic-signature change.\n\n## Related Issues\n\n- Fixes #749\n- Relates to #542, #771, #779\n- Follow-up filed: #782 (big-endian s390x lane's 20-minute budget vs. a\nslow apt mirror; the\n`CI - Rust` run at `45484ebf` was cancelled for that infrastructure\nreason and passed on re-run)\n- Session: `ses_dc1f468caffewRpHbEA6ICAxmC`",
          "timestamp": "2026-12-04T00:02:42Z",
          "tree_id": "7720627119647bccb92f7721173a1b3f08eb0415",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/94d8cf2c552e2a24b20a86243ba1ffe803405b8c"
        },
        "date": 1796343312528,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 51,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 158,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 57,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 184,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 116,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 118,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 233,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 215,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 290,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 457,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 115,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 163,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 219,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 260,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 336,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 390,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 467,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 618,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 274,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 354,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 520,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 651,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 349,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 564,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 801,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 30,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 189,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 769,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37112,
            "range": "± 118",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 181454,
            "range": "± 535",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "9b3e1442a376bdaf1104e94e31ac1d599b0e010d",
          "message": "perf(rle): restore pre-#727 write_encoded throughput (#756) (#784)\n\n## Description\n\nRestores `rle::encode` throughput for long runs, which #727's\nmutation-safe\n`enumerate().peekable()` scan regressed by 33–88% (#756). The encoder\nnow uses the\npre-#727 cursor shape again, with termination driven by the `while let\nSome(..) =\nslice.get(cursor)` pattern instead of a cursor comparison. An inverted\nrun predicate can\ntherefore only shorten or lengthen a run (caught by exact-output tests);\nit cannot spin\npast the buffer. `wrapping_add` keeps the advance one-way and is not\nrewritten by\ncargo-mutants, so the four cursor-mutant classes stay non-timeouts.\n\nNo wire, allocation, API, or decode change: the encoded bytes are\nidentical.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n  `No mapped verification impact`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new\n`unwrap`/`expect`/`panic!` in production;\nthe cursor is bounds-checked with `get` and advanced with\n`wrapping_add`)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json`\n  with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (no API/behavior\nchange)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(this restores the\nreleased performance; #727 never shipped, so there is no shipped\nbehavior to document)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added:**\n\n-\n`rle::tests::write_encoded_matches_the_cursor_reference_on_exhaustive_short_inputs`:\nbyte-for-byte differential check against the pre-#727 cursor encoder for\nall 5,461 byte\n  strings of length 0–6 over `{0x00, 0x01, 0xFE, 0xFF}`.\n-\n`rle::tests::write_encoded_matches_the_cursor_reference_on_deterministic_patterns`:\nthe same oracle for 7/31/64/255/256/4096/4097-byte patterns, long\nzero/0xFF runs, and\n  every mixed transition across the single-pass limit.\n\n**Manual testing performed:**\n\nFour interleaved pinned rounds, old (`7a150588`) vs new, criterion\nmedians (ns), load\naverage ~14 on an 8-vCPU host:\n\n| Benchmark | old medians | new medians | median delta |\n| --- | --- | --- | ---: |\n| zeros/4 | 25.6, 24.5, 26.5, 25.3 | 26.3, 24.6, 25.2, 25.9 | +0.3% |\n| zeros/8 | 25.6, 24.3, 25.4, 25.7 | 24.5, 25.5, 24.5, 25.8 | -2.0% |\n| zeros/16 | 25.8, 24.7, 26.8, 25.0 | 26.1, 25.9, 24.8, 26.2 | +2.3% |\n| zeros/64 | 45.6, 43.9, 43.5, 46.1 | 43.0, 44.1, 44.4, 44.7 | -1.1% |\n| zeros/256 | 89.7, 90.1, 89.5, 93.3 | 90.4, 89.8, 90.2, 89.9 | +0.2% |\n| random/4 | 26.5, 26.1, 26.3, 26.8 | 26.9, 26.2, 26.8, 26.5 | +0.8% |\n| random/8 | 26.9, 26.8, 26.6, 26.7 | 27.4, 27.1, 28.0, 27.8 | +3.2% |\n| random/16 | 26.9, 26.7, 27.0, 26.4 | 27.4, 27.1, 27.9, 27.3 | +2.3% |\n| random/64 | 54.2, 52.7, 52.6, 51.3 | 53.9, 50.8, 52.6, 51.0 | -1.6% |\n| random/256 | 108.0, 106.8, 108.1, 104.2 | 103.7, 102.3, 110.3, 103.6 |\n-3.5% |\n\nMaximum absolute median delta: **3.5%** (acceptance: within 5%).\n\nMutation termination: `cargo mutants -f src/rle.rs --re 'write_encoded'\n--timeout 120`\n→ 10 mutants: **9 caught, 1 unviable, 0 timeout** (~9 min). The unviable\nmutant is the\n`replace write_encoded with ()` body replacement, which does not\ncompile.\n\nTargeted mutation (oracle independence): changing the contiguous\npredicate at\n`src/rle.rs:175` from `next != byte` to `next == byte` makes the new\nexhaustive\ndifferential test fail immediately on `[0, 0]` (`left: [5, 5]`, `right:\n[9]`), then the\nsource is restored. This shows the characterization test, not only a\npre-existing\nroundtrip test, kills a `write_encoded` mutant.\n\nDeviation from #756's literal wording: the four `7a150588`-era cursor\nmutants no longer\nexist because this change replaces that scan shape. The property the\nacceptance protects\n(no timeout-class mutant remains) is demonstrated by the filtered\n`write_encoded` set:\n10 mutants, 9 caught, 1 unviable, 0 timeout.\n\nValidation: `cargo fmt --all -- --check`, `cargo clippy --workspace\n--all-targets\n--features tokio,json`, `cargo tf` (3,028 passed / 513 skipped), `cargo\ntfull` (3,840\npassed / 78 skipped), doctests (160 passed), rustdoc `-D warnings`, WASM\n(`wasm32-unknown-unknown`, no-default-features and smoke crate),\n`s390x-unknown-linux-gnu`\ncheck, and `python3 scripts/ci/agent-preflight.py --full --auto-fix` all\npass.\n\n## Goal\n\nClose #756 and the remaining bench acceptance on #726: 64–256-byte `RLE\nencode` is\nwithin 5% of pre-#727 `7a150588` while the mutation lane records no\ntimeout.\n\n## Evidence\n\n- The A/B table above (four pinned, interleaved rounds; max median delta\n3.5%).\n- The differential exact-output tests (5,461 exhaustive inputs plus\ndeterministic long\n  patterns).\n- The filtered mutation run (0 timeouts; all viable `write_encoded`\nmutants caught).\n- Full validation output in the session progress log.\n\n## Risks\n\n- Microbenchmarks are host-sensitive; the host was heavily loaded.\nMitigation:\ninterleaved A/B pairs on the same pinned CPUs and four rounds per side,\nplus a\nsame-process scan-only A/B that separated scan cost from allocation\nnoise.\n- The `wrapping_add` advance relies on the `while let` guard to keep\n`cursor <=\nslice.len()`. A future edit that removes that guard must revisit the\nmutation argument.\n\n## Rollback\n\nRevert the single commit; there is no wire, config, or state-format\nchange.\n\n## Related Issues\n\nFixes #756. Relates to #727 (the source regression) and #726 (the bench\nacceptance this\ncloses).\n\n---\n\nSession: `ses_dc1708cefffebnL9HMSB8S7G65`",
          "timestamp": "2026-12-04T02:27:13Z",
          "tree_id": "af23997f09ec8412406e9315323e26010b301784",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/9b3e1442a376bdaf1104e94e31ac1d599b0e010d"
        },
        "date": 1796351985124,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 121,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 193,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 276,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 357,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 512,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 155,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 312,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 398,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 479,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 581,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 786,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 322,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 435,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 617,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 809,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 417,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 693,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 991,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 250,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1111,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49007,
            "range": "± 491",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 233861,
            "range": "± 1061",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "ca9ac1f444426f535819534b919543bef91e6962",
          "message": "test(simulation): make duplicate census publishes idempotent (#750) (#799)\n\n## Description\n\nFixes #750. The nightly census harness publishes shard artifacts with\n`std::fs::hard_link`; when\nthe destination already exists (a retried shard or two shard processes\nsharing one\n`FORTRESS_SIM_CENSUS_DIR`), `hard_link` returns `EEXIST` and\n`run_nightly_shard` panics even though\nthe existing artifact is identical and all simulation assertions passed.\n\nThe writer now compares the existing artifact through the existing\nbounded reader after `EEXIST`:\n\n- identical bytes are an idempotent success (`Ok`, one artifact, no temp\nfiles);\n- different bytes fail with\n`duplicate census artifact at <path>: existing artifact has N bytes and\nthe new publish has M\n  bytes, but their content differs; preserving the existing artifact`;\n- every other error keeps the previous atomic-publish diagnostic.\n\nThe hard-link publish stays: the link target is a fully written and\nsynced temp file, so the\ncomparison cannot observe partial bytes. `merge_nightly_at` still\nrejects duplicate shard indices.\nNo production code, wire format, or public API changed.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main` prints \"No mapped\n  verification impact\").\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness — the four new tests\nfailed against the unchanged writer with generic `EEXIST` diagnostics,\nthen passed after the\n  comparison was added.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** — no production code\nchanged; test-only harness code\n- [x] I have added tests that prove my fix is effective or my feature\nworks — duplicate identical,\nduplicate different, concurrent identical, and concurrent different\ncases\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings — `cargo fmt --all -- --check` and `cargo c` both exit 0\n- [x] I have run `cargo nextest run` and all tests pass — `cargo tfull`:\n3842 passed, 78 skipped\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly — N/A; no public\nbehavior or user-facing docs\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nN/A; test-only change\n- [ ] I have updated relevant examples in the `examples/` directory —\nN/A\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `atomic_shard_writer_is_idempotent_for_identical_duplicates` — two\nidentical publishes both\n  return `Ok`, the artifact is unchanged, and no temp file leaks.\n- `atomic_shard_writer_rejects_duplicate_with_different_bytes` — a\nsame-index artifact with\ndifferent bytes fails with the duplicate-artifact diagnostic and the\nfirst artifact is preserved.\n- `concurrent_identical_atomic_shard_writers_all_succeed` — eight\nsimultaneous identical writers\n  all succeed and publish one artifact.\n-\n`concurrent_different_atomic_shard_writers_publish_one_consistent_report`\n— eight writers split\nacross two payloads produce four successes for the winning bytes, four\nduplicate diagnostics, and\n  one consistent artifact.\n- `organic_report_with_different_run_id` pins that the two differing\npayloads keep an equal encoded\nlength, so a future length-only comparison cannot make the\nduplicate-different tests pass\n  vacuously.\n- Removed the two old tests that pinned the non-idempotent `EEXIST`\nbehavior this issue asks to\n  change; the new tests replace their coverage rather than weakening it.\n- Addressed the fresh-context review's only note (equal-length fixture\nproperty); it found no\n  blocking correctness, race, portability, or oracle findings.\n\n**Commands and observed output:**\n\n```text\n# RED (before the writer change)\ncargo nextest run -p fortress-rollback --test simulation \\\n  -E 'test(simulation::sometimes_state::tests::atomic_shard_writer) \\\n      | test(simulation::sometimes_state::tests::concurrent_identical) \\\n      | test(simulation::sometimes_state::tests::concurrent_different)'\n  Summary: 4 run, 0 passed, 4 failed\n  identical duplicate: Err(\"failed to atomically publish ...: File exists (os error 17)\")\n  different duplicate: Err(\"failed to atomically publish ...: File exists (os error 17)\")\n\n# GREEN (after the writer change)\nsame command\n  Summary [0.016s] 4 tests run: 4 passed, 509 skipped\n\ncargo nextest run -p fortress-rollback --test simulation -E 'test(simulation::sometimes_state)'\n  Summary [0.118s] 27 tests run: 27 passed, 486 skipped\n\ncargo fmt --all -- --check   # exit 0\ncargo c                      # exit 0\ncargo tfull                  # 3842 passed, 78 skipped; 74.872s\npython3 scripts/hooks/check-plan-hygiene.py   # exit 0\nnpx markdownlint PLAN.md --config .markdownlint.json   # exit 0\npython3 scripts/verification/model-impact.py affected --base origin/main   # no mapped impact\npython3 scripts/verification/model-impact.py check   # OK (11 components, 43 symbols, 91 artifacts)\n```\n\n**Manual / end-to-end testing:**\n\n- Ran the issue's repro twice against one census directory\n  (`/tmp/opencode/census-750`, `FORTRESS_SIM_TIER=nightly`,\n`FORTRESS_SIM_SEED_BASE=46808551131`,\n`nightly_seed_shard_1_holds_invariants`, release,\n`--features hot-join --run-ignored ignored-only`). The literal issue\ncommand uses the default\nnextest profile, whose 60s slow-timeout kills the shard before it\npublishes; the CI profile\n(`--profile ci-simulation-nightly`) is required. The second run then\nrepublishes\n`published/shard-1.json` and the violation-sites shard without clearing\nthe directory.\n\n  Result: both runs exited 0.\n\n  ```text\n  run 1: PASS [234.925s] 1 test run: 1 passed (1 slow), 528 skipped\n  run 2: PASS [216.873s] 1 test run: 1 passed (1 slow), 528 skipped\n  ```\n\nThe second run found the existing `published/shard-1.json` (668 bytes)\nand\n`violation-sites/shard-1.json` (141 bytes), compared them, and returned\n`Ok` without rewriting\n  them. The first artifact's mtime and SHA-256 stayed unchanged.\n\n## Risks and rollback\n\n- Risk: a genuinely divergent successful rerun now fails with a longer\ndiagnostic instead of a\ngeneric `EEXIST`; the exit status stays `Err`, so the harness still\nfails closed.\n- Risk: the post-`EEXIST` read adds one bounded read only on the\ncollision path, never on the\n  successful first publish.\n- Rollback: revert this commit. No production code, schema, or wire\nformat changes.\n\n## Related Issues\n\nFixes #750. Relates to #746 (nightly simulation harness) and #543.",
          "timestamp": "2026-12-04T17:48:09Z",
          "tree_id": "5c455ae85dcdf4bfce659f64168767da9db9294a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ca9ac1f444426f535819534b919543bef91e6962"
        },
        "date": 1796407282337,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 290,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 363,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 541,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 191,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 257,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 338,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 424,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 588,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 780,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 345,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 465,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 653,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 811,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 413,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 683,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 974,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 237,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1108,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48752,
            "range": "± 189",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231526,
            "range": "± 1259",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "e7835727dbf00378bd3060e5ba5ac238be0ceebc",
          "message": "test(rle): pin encode against an independent golden corpus (#786) (#808)\n\n## Description\n\nFixes #786.\n\n`rle::encode` is checked by two differential tests that both compare it\nagainst\n`reference_write_encoded` — a hand-copied reference **in the same file**\n(`src/rle.rs:833`). A mistake copied into both passes both tests, and\nthe\nexhaustive corpus stops at length 6 over `{0x00, 0x01, 0xFE, 0xFF}`.\n\nThis adds a third, independent witness: a checked-in golden corpus whose\nexpected\nbytes are produced by `scripts/dev/rle_encode_golden.py`, a plain\nre-implementation of the wire format documented in the module header. It\nshares no\ncode with the encoder — not `write_contiguous`, not the cursor scan, not\nthe\nvarint helper.\n\nCases (30): empty input; single-byte shapes; run-at-EOF; `0x00`/`0xFF`\ntransitions; raw blocks between runs; the `length << 1` varint\nboundaries at\n63/64/127/128; the `length << 2 | flags` boundaries at\n31/32/127/128/255/256; the\n`SINGLE_PASS_ENCODE_LIMIT` boundary at 4096/4097 bytes; a run with a raw\ntail; and\nan alternating multi-run pattern.\n\nNo production behavior, wire format, allocation, or API change. The #784\ndifferential tests are untouched and still run.\n\nThe corpus is generated into `src/rle/encode_golden.rs` (a\n`#[cfg(test)]` module)\nrather than a separate data file: the crate's `include` allowlist is\ndeliberately\npinned by `scripts/tests/test_package_payload.py`, and `/src/**/*.rs`\nalready\ncovers it, so no package-payload change is needed.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (change that neither fixes a bug nor adds a feature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n`No mapped verification impact (base origin/main).`\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production Rust\nchanged; the new\n`expect`/`panic!`/`unwrap` uses are inside `#[cfg(test)]`, which the\ntest module already allows)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass (`cargo tfull`:\n3,843 passed, 78 skipped)\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (the generator\ndocstring and the corpus\n  module docs document the format and the regeneration command)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: test-only;\n  excluded by the changelog policy)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red evidence (intended failure, final tree):**\n\n`write_contiguous` is the one helper both the production scan and the\nin-file\nreference helper call, so mutating it simulates the exact shared-drift\nclass #786\nnames. Changing `value |= 2` to `value |= 0` in `src/rle.rs:225`:\n\n```text\n$ cargo nextest run --lib write_encoded_matches_the_cursor_reference \\\n      encode_matches_the_independent_golden_corpus\nPASS [0.007s] rle::tests::write_encoded_matches_the_cursor_reference_on_deterministic_patterns\nPASS [0.014s] rle::tests::write_encoded_matches_the_cursor_reference_on_exhaustive_short_inputs\nFAIL [0.119s] rle::tests::encode_matches_the_independent_golden_corpus\n  assertion `left == right` failed: encoding diverged from the independent golden corpus\n  for single_ff (1 input bytes)\nSummary [0.119s] 3 tests run: 2 passed, 1 failed\n```\n\nBoth differential tests accept the shared mistake; the independent\ncorpus rejects\nit. The mutation was then reverted (`src/rle.rs:225` is `value |= 2`\nagain, and the\n`rle` module is green). Log: `/tmp/opencode/786-shared-drift-final.log`\n(session-local).\n\n**Green evidence:**\n\n```text\n$ cargo nextest run --lib rle::\nSummary [0.314s] 74 tests run: 74 passed, 2044 skipped\n\n$ cargo tfull\nSummary [83.800s] 3843 tests run: 3843 passed, 78 skipped\n\n$ cargo test --doc\ntest result: ok. 160 passed; 0 failed; 52 ignored\n\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features \\\n    hot-join,tokio,json,sync-send --document-private-items\nexit 0\n\n$ cargo fmt --all -- --check\nexit 0\n$ cargo clippy --workspace --all-targets --features tokio,json -- -D warnings\nexit 0\n$ cargo check --target wasm32-unknown-unknown --no-default-features\nexit 0\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix\nAll agent preflight checks passed.\n\n$ python3 scripts/dev/rle_encode_golden.py --emit | diff - src/rle/encode_golden.rs\n(no output — the generator reproduces the checked-in corpus byte-for-byte after\n`cargo fmt`)\n\n$ cargo package --list --allow-dirty | grep encode_golden\nsrc/rle/encode_golden.rs\n```\n\nTest count delta: +1 (3,842 → 3,843 in the full tier; 73 → 74 in the\n`rle` module).\n\n**Tests added/modified:**\n\n- `src/rle.rs`:\n`rle::tests::encode_matches_the_independent_golden_corpus` plus the\n  corpus parser helpers. All inside `#[cfg(test)]`.\n- `src/rle/encode_golden.rs`: generated 30-case corpus module (new).\n- `scripts/dev/rle_encode_golden.py`: the independent generator (new).\n\n**Manual testing performed:**\n\n- Confirmed `python3 scripts/dev/rle_encode_golden.py --emit` reproduces\n  `src/rle/encode_golden.rs` exactly (`diff` is empty), including after\n  `cargo fmt --all`.\n- Confirmed `cargo package --list` includes the corpus (it matches\n`/src/**/*.rs`).\n- Spot-checked the 30 encodings by hand against the documented format\nfor the\n  varint boundaries (`63→7e`, `64→8001`, `31→7d`, `32→8101`, `128→8104`,\n  `4096→818001`, `4097→858001`) and the `0xFF` flag bit (`single_ff→07`,\n  `ff_run_128→8304`).\n\n## CI note\n\nThe first push added the corpus as `src/rle/encode_golden.tsv` with a\n`Cargo.toml`\n`include` entry. `Script Tests & Wiki Dry-Run` failed because\n\n`scripts/tests/test_package_payload.py::test_manifest_uses_one_anchored_package_allowlist`\ndeliberately pins the exact allowlist. Rather than edit that guard, the\ncorpus\nmoved to `src/rle/encode_golden.rs`, which `/src/**/*.rs` already\npackages, so\n`Cargo.toml` is unchanged. First CI round: 1 failed required check,\nfixed by that\ndesign correction.\n\n## Risks and rollback\n\n- **Risk:** the corpus is a snapshot; an intentional wire change must\nregenerate it\n  rather than delete it. The generator is the migration path, and the\n  `checked == 30` assertion forces the count to be updated deliberately.\n- **Risk:** the Python generator is not run in CI, so it could drift\nfrom the Rust\n  format without the checked-in corpus noticing. A CI job that runs\n`--emit | diff` is a separate script-lane decision; noted as a\nfollow-up.\n- **Risk:** `src/rle/encode_golden.rs` is generated source in a `.rs`\nfile. It is\n  marked generated in its module docs and the header names the command.\n- **Rollback:** `git revert <merge-sha>` — test-only, no wire, state, or\nAPI impact.\n\n## Related Issues\n\nFixes #786. Relates to #756, #727, #784, #787.\n\nClaim:\nhttps://github.com/Ambiguous-Interactive/fortress-rollback/issues/786#issuecomment-7424984610",
          "timestamp": "2026-12-04T22:11:21Z",
          "tree_id": "1c66977ba9ba6d81e290d05028da55c91dfb61d2",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e7835727dbf00378bd3060e5ba5ac238be0ceebc"
        },
        "date": 1796422892715,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 112,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 167,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 235,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 71,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 139,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 177,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 197,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 236,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 296,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 157,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 207,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 349,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 358,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 599,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 900,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 13,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 421,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27253,
            "range": "± 419",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 124531,
            "range": "± 510",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "1b2f275a052f52ebb186f42b512ebf83feecbad3",
          "message": "test(alloc): contract the periodic quality-report allocation path (#674) (#810)\n\n## Description\n\nFixes #674.\n\n#666 froze the protocol clock in the per-frame allocation fixtures so\nwall-clock-gated\ntraffic could not land inside a measured region. That fixed the\nmerge-queue flake but\nremoved the **periodic** path from the allocation contract entirely: one\nprocessed\nquality report was observed to add a ~960-byte step for N=2, and nothing\npinned it.\n\nThis adds an additive fixture that puts the periodic path back under\ncontract without\nre-loosening the frozen-clock fixtures.\n`warmed_hot_paths_obey_allocation_contracts` is\nuntouched and keeps `frozen_protocol_config`.\n\nThe fixture lives in its own test binary,\n`tests/periodic_allocation_contract.rs`.\n`stats_alloc` measures the process-wide allocator, and under plain\n`cargo test` libtest\nruns same-binary tests on parallel threads and allocates from its own\nharness; a second\ntest in `tests/allocation_contract.rs` failed 1 of 3 `cargo test` runs\neven with a\ntest-level mutex, so one test per binary is required.\n\n- `AdvancedClock`: starts frozen, is advanced explicitly, and counts\nreads (the #676\ninjection witness). One instance per session, so only the peer is ever\ndue.\n- `advanced_clock_session_pair()`: two-player `SwitchableSocket` pair,\nhandshake to\n  `Running`, two warm-up frames, `pending_output_len == 0` asserted.\n- `measure_one_quality_report_exchange()`: polls the peer **outside**\nthe measured region\nand measures only the receiving session's poll. Returns `sends_delta` as\nthe\nnon-vacuity witness — no report processed means no reply, so the test\nfails instead of\n  measuring an empty region.\n-\n`periodic_quality_report_allocations_are_bounded_and_do_not_accumulate`:\ndiscards one\nexchange for first-use scratch (the #527 shape), measures two more,\nasserts non-growth,\napplies `assert_allocation_ceiling(.., 1, 1024)`, and then queues\n**three** due reports\ninto one poll and applies the same ceiling so cost cannot grow with the\nreport count.\n\nMeasured shape on this tree for N=2: `allocations: 1, bytes_allocated:\n960` on every\nmeasured cycle.\n\nTest-only change. No production behavior, wire format, allocation, or\nAPI change.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (change that would cause existing functionality\nto change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (change that neither fixes a bug nor adds a feature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n`No mapped verification impact (base origin/main).`\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production Rust\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass (`cargo tfull`:\n3,844 passed, 78 skipped)\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (the fixture doc\ncomments record the\nstaging, the clock contract, and why the peer poll is outside the\nmeasured region)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: test-only;\n  excluded by the changelog policy)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red evidence (oracle liveness, final tree):**\n\nInserting one allocation inside the measured region:\n\n```text\n$ # mutation: black_box(Vec::<u8>::with_capacity(4_096)) inside measure(..)\n$ cargo nextest run --test periodic_allocation_contract\ncycle 0 quality report used 2 allocation operations (ceiling 1):\n  Stats { allocations: 2, deallocations: 1, reallocations: 0,\n          bytes_allocated: 5056, bytes_deallocated: 960, bytes_reallocated: 0 }\ntest result: FAILED. 0 passed; 1 failed\n```\n\nReverted; the source no longer contains the mutation and the test is\ngreen.\nLog: `/tmp/opencode/674-red-live.log` (session-local).\n\n**Negative result (recorded in the issue):**\n\nThe issue's acceptance asks the fixture to fail if the processing\nbecomes \"proportional to\na retransmission count\". Two attempts to reach that state showed it is\nnot reachable by\nadding reports:\n\n```text\n# advance the clock twice, poll the peer twice, then measure the receiver\nmeasured = [(0, Stats { allocations: 1, bytes_allocated: 960, ... }),\n            (1, Stats { allocations: 1, bytes_allocated: 960, ... })]\n\n# three reports queued into the same measured poll: identical\nmeasured = [(0, Stats { allocations: 1, bytes_allocated: 960, ... }),\n            (1, Stats { allocations: 1, bytes_allocated: 960, ... })]\n```\n\nThe 960 bytes is a single fixed reply/send-queue reservation, not\nper-report work, so the\nperiodic path is already count-insensitive. The fixture pins the\nproperties that exist:\na bounded per-exchange cost and no growth across cycles. This is\nrecorded as a negative\nresult rather than claimed as a proportional-count guard.\n\n**Green evidence:**\n\n```text\n$ cargo nextest run --test allocation_contract --test periodic_allocation_contract\nPASS periodic_quality_report_allocations_are_bounded_and_do_not_accumulate [0.009s]\nPASS warmed_hot_paths_obey_allocation_contracts [0.426s]\nSummary [0.427s] 2 tests run: 2 passed\n\n$ cargo nextest run --test periodic_allocation_contract   # final head 55f2ed05\nPASS periodic_quality_report_allocations_are_bounded_and_do_not_accumulate [0.007s]\nSummary [0.008s] 1 test run: 1 passed\n\n$ cargo test --test periodic_allocation_contract   # plain libtest, repeated\ntest result: ok. 1 passed   (5 of 5 consecutive runs)\n\n$ cargo fmt --all -- --check                       -> exit 0\n$ cargo clippy --workspace --all-targets --features tokio,json -- -D warnings\n                                                   -> exit 0\n$ cargo tfull                                      -> 3,844 passed, 78 skipped\n$ cargo test --doc                                 -> 160 passed\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features \\\n    hot-join,tokio,json,sync-send --document-private-items\n                                                   -> exit 0\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix\nAll agent preflight checks passed.\n\n$ python3 scripts/verification/model-impact.py affected --base origin/main\nNo mapped verification impact (base origin/main).\n```\n\nTest count delta: +1 (3,843 → 3,844 in the full tier).\n\n**Tests added/modified:**\n\n- `tests/periodic_allocation_contract.rs`: new single-test binary with\nthe harness,\n`AdvancedClock`, `advanced_clock_session_pair`,\n`measure_one_quality_report_exchange`,\nand\n`periodic_quality_report_allocations_are_bounded_and_do_not_accumulate`.\n409 lines.\n  `tests/allocation_contract.rs` is unchanged.\n- `PLAN.md`: removed the finished `#674` claim in `9a857648` (plan\nhygiene).\n\n**Manual testing performed:**\n\n- Instrumented the fixture once to read the exact shape\n(`allocations: 1, bytes_allocated: 960` for warm-up and both measured\ncycles), then\n  removed the instrumentation.\n- Confirmed the `sends_delta > 0` witness fires on every cycle (a report\nis processed) and\n  the `AdvancedClock` read counter is non-zero at the end.\n- Confirmed `warmed_hot_paths_obey_allocation_contracts` still passes\nwith its frozen clock\n  and was not modified.\n\n## Risks and rollback\n\n- **Risk:** the exact `allocations == 1` bound couples the fixture to\nthe reply-buffer\nreservation. A future split of that reservation fails the test —\nintended, but it is an\nimplementation-detail coupling. The byte bound carries 64 bytes of\nheadroom.\n- **Risk:** `AdvancedClock` and the socket harness are duplicated from\n`tests/allocation_contract.rs`; extracting them would need a shared\nmodule that both\nsingle-test binaries link, which changes the existing binary. Noted as\nthe promotion\n  trigger if a third allocation fixture appears.\n- **Known gap:** the keepalive row #674 also names is not covered here\n(keepalives are\nsuppressed for the report witness). Filed as #811 with the constraint\nand acceptance.\n- **Rollback:** `git revert <merge-sha>` — test-only, no wire, state, or\nAPI impact.\n\n## Related Issues\n\nFixes #674 (quality-report row; the keepalive row is #811). Relates to\n#666, #527, #676.\nFinal head `55f2ed05` removes the completed plan claim so the merged\ntree has no stale\n`In progress` entry, and requires the batched poll to answer every\nqueued report.\n\nSecond item of session `ses_dbd08e69dffeEw7GJEKaQvg8iz` under the two-PR\nexception: #808\nmerged at 2026-12-04T22:14:31Z (`e7835727`) with 141 minutes remaining.\nClaim:\n\nhttps://github.com/Ambiguous-Interactive/fortress-rollback/issues/674#issuecomment-7425817050",
          "timestamp": "2026-12-05T00:41:05Z",
          "tree_id": "3623b49f84f16982637e9f6b6bc62d8bbf074652",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1b2f275a052f52ebb186f42b512ebf83feecbad3"
        },
        "date": 1796432096897,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 121,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 195,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 355,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 541,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 145,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 258,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 308,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 397,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 481,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 587,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 790,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 343,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 473,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 649,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 791,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 417,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 676,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 962,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 250,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1112,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48889,
            "range": "± 424",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234518,
            "range": "± 937",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "96b21a2e3af4a2b8fd425931aa1dd3373dc0e133",
          "message": "perf(sessions): bound coordinated-drop journal relay per poll (#812)\n\n## Description\n\nFixes #543.\n\nCoordinated-drop retransmission is deliberately poll-driven because the\n2-second\nhold consumes the prediction window and the pinned lossy/reordered\nsimulations\nrequire same-step retransmission. The problem was not that local\nartifacts were\nretried, but that every session re-broadcast **every journal entry it\nhad learned\nfrom anyone** to every endpoint on every poll. A 16-player operation\nwith ~15\ninventory reports, ~15 Ready transcripts, and ~10 backfill chunks\ntherefore\nqueued hundreds of messages per poll, competing with `Input`/`InputAck`\nand\nrisking a recoverable removal timing out.\n\nThis keeps local phase artifacts (inventory, cut announcement, Ready,\ncommit)\non every poll, which is the row the negative result in #543 showed the\nsimulations depend on. Entries learned from other participants are now\nrelayed\nthrough a rotating per-poll budget:\n\n- `COORDINATED_DROP_RELAY_BUDGET = 128`, divided by the participant\ncount, so\nN=16 relays at most 8 journal entries per poll and N=3 still relays a\nshort\n  journal in full.\n- A full-journal slice keeps the original artifact order exactly, so\nsmall\n  rosters with a short journal are behavior-identical.\n- The cursor advances modulo the current journal length after every\nbounded\nslice, so every relayable entry still reaches every endpoint over a few\npolls\n  (about five at N=16), preserving partition-healing relay.\n- The unused `last_broadcast_at` field is removed (acceptance item 4):\nno time\ncadence was adopted, because #543's recorded negative result showed the\n  pinned simulations need same-step retransmission.\n\nNo wire, API, state, or determinism contract changes.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (change that would cause existing functionality\nto change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (change that neither fixes a bug nor adds a feature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n```text\n$ python3 scripts/verification/model-impact.py affected --base origin/main\nNo mapped verification impact (base origin/main).\n```\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new `unwrap()`,\n`expect()`, `panic!()`, or `todo!()` in production code;\n`get`/`saturating_*` used on the new paths)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass (`cargo tfull`:\n3,845 passed, 78 skipped)\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (the constants and\nrelay cursor document the bound and the small-roster exception)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: coordinated removal is part of the unreleased v3 wire contract, so\nthe per-policy fix belongs in that feature's existing `[Unreleased]`\nentry; no separate `Fixed`/non-breaking `Changed` entry is allowed)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red mutation (oracle liveness, final tree):**\n\nRemoving the bound by setting `COORDINATED_DROP_RELAY_BUDGET =\nusize::MAX`\nrestores the whole-journal broadcast:\n\n```text\n$ cargo nextest run --lib n16_removal_bounds_relayed_drop_control_journal_per_poll\ntest ... FAILED\none N=16 poll sent 560 journal messages to 14 endpoints; the bounded relay\ncontract allows at most 140\n```\n\n**Green evidence:**\n\n```text\n$ cargo nextest run --lib n16_removal_bounds_relayed_drop_control_journal_per_poll\nPASS sessions::p2p_session::tests::n16_removal_bounds_relayed_drop_control_journal_per_poll\n\n# The fixture seeds 15 inventory reports, 14 locked Ready transcripts, and 10\n# relayed backfill chunks. With the bound the same poll queues 140 journal\n# messages (10 entries x 14 non-target endpoints) instead of 560 (40 x 14).\n\n$ cargo nextest run --test simulation --test sessions\nSummary [62.524s] 749 tests run: 749 passed, 29 skipped\n\n# The exact rows named in #543's negative result:\nPASS simulation::differential::\n     spectator_host_outage_after_removal_fails_over_to_surviving_host\nPASS simulation::fleet::\n     lossy_graceful_removal_rows_keep_one_history_and_recover\nPASS sessions::peer_drop::\n     p2p_n0_detect_first_remove_player_under_asymmetric_loss_converges\n\n$ cargo nextest run --test simulation -E 'test(sixteen_player)'\nSummary 4 tests run: 4 passed (includes the N=16 mesh and bit-identical replay)\n\n$ cargo tfull\nSummary [76.105s] 3,845 tests run: 3,845 passed (1 slow), 78 skipped\n\n$ cargo test --doc\ntest result: ok. 160 passed; 0 failed; 52 ignored\n\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features \\\n    hot-join,tokio,json,sync-send --document-private-items\nFinished with no warnings\n\n$ cargo check --target wasm32-unknown-unknown --no-default-features\n$ cargo check -p wasm-browser-smoke --features hot-join \\\n    --target wasm32-unknown-unknown --lib --tests\n$ cargo check --target wasm32-unknown-emscripten --no-default-features\n$ ./scripts/ci/check-emscripten-dependencies.sh\nEmscripten dependency graph is free of browser-only JS bridge crates.\n\n$ cargo fmt --all -- --check\n$ cargo clippy --workspace --all-targets --features tokio,json -- -D warnings\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix\nAll agent preflight checks passed.\n```\n\n**Tests added/modified:**\n\n- `src/sessions/p2p_session.rs`: added\n`n16_removal_bounds_relayed_drop_control_journal_per_poll`, an N=16\nper-poll\ncensus that seeds the inventory/Ready/backfill journal, drives one poll,\nand\nasserts at most 10 journal messages per non-target endpoint. The literal\nbound is independent of the production constant so raising or removing\nthe\n  bound fails the oracle.\n- The `n_player_majority_session` helper generalizes the existing\nfive-player\n  fixture; the five-player wrapper is unchanged.\n\n**Manual testing performed:**\n\n- Confirmed the three pinned rows from #543's negative result stay green\nwith\n  the bounded relay; all simulation and sessions tests pass.\n- Ran the WASM compile lanes locally because this touches session state.\n\n## Risks and rollback\n\n- **Residual:** the time-cadence row in #543 is not adopted. The issue's\nnegative result showed a 100-200 ms cadence (and 50/20/16 ms) changes or\nremoves announced-donor coverage, and only unconditional same-step local\nretransmission restored every row. The bounded relay addresses the\nmeasured\namplification without changing local retry cadence; #797 still tracks\npinning\n  that same-step dependency before any future cadence attempt.\n- **Risk:** the relay interval grows with roster size. At N=16 a\n40-entry\njournal is covered about every five polls (~83 ms at 60 fps), which is\ninside\n  the 100-200 ms range proposed in the issue. Small rosters stay on the\n  original full-journal path.\n- **Risk:** the fixture's 140-message bound counts journal reports and\nbackfills; prepare/commit carriers are separate and already bounded by\ntheir\n  own contracts.\n- **Rollback:** `git revert <merge-sha>` restores the previous\nunconditional\n  journal relay; no wire or state migration is involved.\n\n## Related Issues\n\nFixes #543. Relates to #797 (same-step retransmission dependency), #542,\n#771,\n#779.",
          "timestamp": "2026-12-05T01:03:42Z",
          "tree_id": "4474b70dbcd491617e72613765e672ee300d786e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/96b21a2e3af4a2b8fd425931aa1dd3373dc0e133"
        },
        "date": 1796433372770,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 204,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 231,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 365,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 105,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 254,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 364,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 511,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 236,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 322,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 470,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 621,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 111,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 349,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 572,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 804,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 205,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 816,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36575,
            "range": "± 146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179586,
            "range": "± 569",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "b510f36557a68f4c4ebe47f2412601af47246d08",
          "message": "test(sessions): pin the bounded relay branch and cursor (#543) (#814)\n\n## Description\n\nFixes the red `main` mutation lane from run 47459336999 (`96b21a2e`,\n#812).\n\nThe per-poll coordinated-drop relay bound added by #812 kept 19 of 36\ndiff\nmutants alive. The existing N=16 census only exercised the bounded\nbranch from a\nzero cursor and asserted an upper bound, so it could not distinguish:\n\n- the small-journal branch from the bounded branch,\n- a rotated slice from the zero-prefix slice,\n- a slice containing local entries from one that excludes them,\n- the phase/coordinator terms in the full-journal count.\n\nThis change is test-only in behavior. It extracts the full-journal count\ninto a\npure `coordinated_drop_full_journal_count` helper (same expression, same\ncall\nsite), unit-tests every phase/coordinator/cut term, tightens the N=16\ncensus to\nan exact per-endpoint count with a seeded cursor, and adds a\nshort-journal\nfixture that asserts the exact canonical relay sequence and the rotated\ncursor.\n\nNo wire, API, state, determinism, or production behavior change.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n```text\n$ python3 scripts/verification/model-impact.py affected --base origin/main\nNo mapped verification impact (base origin/main).\n```\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production\n`unwrap`/`expect`/`panic!`/`todo!` added)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (the new helper's\nrustdoc records the branch boundary and phase terms)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: test-only plus a private behavior-neutral extraction; changelog\npolicy excludes it)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red evidence (pre-fix):**\n\n```text\n$ gh run view 47459336999\nMutation Testing Summary: failure\nerror: diff scope has 19 missed mutants\n```\n\n`mutation-report-0-of-1/mutants.out/missed.txt` lists 19 survivors, all\nin\n`P2PSession::drive_coordinated_drop` at `96b21a2e`.\n\n**Oracle liveness (targeted mutation):**\n\n```text\n$ cargo mutants --config /tmp/opencode/mutants-fast.toml \\\n    -f src/sessions/p2p_session.rs --re '5585:58' -- \\\n    bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries\n1 mutant tested: 1 caught\n\n$ cargo mutants --config /tmp/opencode/mutants-fast.toml \\\n    -f src/sessions/p2p_session.rs --re '<all 19 CI survivors, shifted>' \\\n    --jobs 4 -- -E '<the three new tests>'\n24 mutants tested in 19m: 1 missed, 19 caught, 4 unviable\n```\n\nThe matched set includes every one of the 19 mutants from the failed\nrun's\n`missed.txt` (line numbers shifted by the extraction): 18 are caught,\nand the\nsingle survivor is `5785:45 replace % with +`, which is congruent modulo\nthe\njournal length and cannot change the slice or cursor without an\nimpossible\noverflow. This is the only residual and it is below the lane's 20% miss\nallowance. Log: `/tmp/opencode/mut-batch.log`.\n\n**Green evidence:**\n\n```text\n$ cargo nextest run --lib -E 'test(...three new tests...)'\nSummary [0.013s] 3 tests run: 3 passed, 2118 skipped\n\n$ cargo fmt --all -- --check                               -> exit 0\n$ cargo clippy --workspace --all-targets --features tokio,json -- -D warnings\n                                                           -> exit 0\n$ cargo tfull                  -> 3,847 passed, 78 skipped (delta +2)\n$ cargo test --doc             -> 160 passed, 52 ignored\n$ RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features \\\n    hot-join,tokio,json,sync-send --document-private-items  -> exit 0\n$ cargo check --target wasm32-unknown-unknown --no-default-features\n                                                           -> exit 0\n$ cargo check -p wasm-browser-smoke --features hot-join \\\n    --target wasm32-unknown-unknown --lib --tests           -> exit 0\n$ cargo check --target wasm32-unknown-emscripten --no-default-features\n                                                           -> exit 0\n$ ./scripts/ci/check-emscripten-dependencies.sh             -> exit 0\n$ python3 scripts/ci/agent-preflight.py --full --auto-fix   -> all checks passed\n```\n\nTest count delta: +2 (3,845 -> 3,847).\n\n**Tests added/modified:**\n\n- `src/sessions/p2p_session.rs`: `coordinated_drop_full_journal_count`\nplus\n\n`coordinated_drop_full_journal_count_includes_only_active_phase_artifacts`,\n\n`bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries`,\nthe\ntightened N=16 census, `n_player_majority_session_with_socket`, and the\nflush/capture helpers. All inside the test module except the pure\nhelper.\n\n**Manual testing performed:**\n\n- Downloaded and read the failed mutation artifact to map all 19\nsurvivors to\n  their exact operators.\n- Ran the focused mutant that flips the local-ready transcript selection\nand\n  confirmed the new bounded fixture fails.\n\n## Risks and rollback\n\n- **Risk:** the short-journal fixture pins the current N=16 budget\nboundary (its\nfull journal is 9 entries, one above the 8-entry budget). A deliberate\nbudget\nchange must update that fixture; this is the intended fail-closed\nbehavior.\n- **Risk:** the extraction is a production-code move even though\nbehavior is\nidentical. The call site is the only caller and the expression is\nunchanged.\n- **Residual:** one cursor-normalization mutant (`%` -> `+`) is\ncongruent modulo\nthe journal length and may survive; it cannot change behavior without an\n  impossible overflow. The lane's 80% floor is still met.\n- **Rollback:** `git revert <merge-sha>`; no wire or state migration.\n\n## Related Issues\n\nFixes the red mutation lane from run 47459336999 / #812.\nRelates to #543, #813.",
          "timestamp": "2026-12-05T04:00:30Z",
          "tree_id": "08bccf9e5663f264846f0a8c9ace6de70d1bb121",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/b510f36557a68f4c4ebe47f2412601af47246d08"
        },
        "date": 1796444020894,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 193,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 279,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 271,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 385,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 562,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 160,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 179,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 209,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 275,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 338,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 424,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 479,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 587,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 787,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 321,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 441,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 638,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 782,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 421,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 688,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1006,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 59,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 217,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1010,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48743,
            "range": "± 258",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 232137,
            "range": "± 748",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "a388c39cf2c7e15a71061b71b1526895f244d539",
          "message": "chore(protocol): consolidate active-version claims on v3 (#671) (#817)\n\n## Description\n\nFinishes #671's protocol-version consolidation. #686 already collapsed\nthe\nunreleased wire revisions into the single v3 contract, deleted the\nv4/v5/v6\ngoldens, and made `[Unreleased]` a budgeted user-facing delta. This PR\nremoves\nthe last duplicate version surface and pins the remaining claims to\n`PROTOCOL_VERSION`:\n\n- Removes the `pub(crate)` `MIN_SUPPORTED_PROTOCOL_VERSION` alias.\n`decode_message` now performs the exact-version check it already\nimplemented\n(`MIN == MAX == 3`), and `HandshakeConfig::new` reads `PROTOCOL_VERSION`\n  directly.\n- Pins the unreleased v3 sync-request/reply golden bytes and the codec\nfixture\nto the production compatibility floor (`3`), and adds a regression test\nthat\n  the handshake floor is the active wire version.\n- Corrects stale current-tense v1/v2 claims in `docs/architecture.md`,\n  `docs/threat-model.md`, `docs/specs/api-contracts.md`, and\n`docs/specs/formal-spec.md` (including the handshake, connection-ID, and\n  \"not part of vN\" phrasing); regenerates the `wiki/` mirrors.\n- Adds `scripts/docs/check-protocol-version-claims.py` and wires it into\n`scripts/ci/check-doc-claims.sh`, so a current-tense protocol claim\ncannot\ndrift from `PROTOCOL_VERSION` again. Historical wording in the migration\n  guide is intentionally not matched. The checker now runs for docs-only\n  preflight changes too.\n- Prunes a release-tooling lockfile clause from the bundled\n`[Unreleased]`\nWASM/timer entry so the changelog delta stays user-facing-only, per\n#671.\n\nNo user-observable wire change: production already emitted\n`min_compat_version = 3`; the active golden fixture was the drifting\nartifact.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main`\nreports `No mapped verification impact (base origin/main).`\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(no user-facing behavior change; this is an internal consolidation plus\n  corrected protocol docs, so the changelog policy excludes it)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`src/network/protocol/mod.rs::handshake_floor_is_the_current_protocol_version`\n  pins the handshake floor to `PROTOCOL_VERSION`.\n- `scripts/tests/test_check_protocol_version_claims.py` (30 cases)\nexercises\n  every current-tense pattern (including `The vN handshake`,\n`not part of vN`, `Protocol-vN connection ID`, `conforming vN sessions`,\nthe message-diagram version, and `protocol-vN bytes`), a stale v2 claim,\na\nsoft-wrapped claim, both numbers in `Vn accepts exactly version n`, Rust\ndoc\n  comments, frozen-golden exclusions, historical migration wording, wiki\n  mirrors, and malformed `PROTOCOL_VERSION` declarations.\n- The existing v3 golden suite and codec fixture now pin\n  `min_compat_version = 3` in the exact bytes.\n\n**Manual testing performed:**\n\n- `cargo tf` — 3,034 passed, 515 skipped (9.8 s).\n- `cargo tfull` — 3,848 passed (1 slow), 78 skipped (91.2 s).\n- `cargo nextest run --lib` — 2,122 passed.\n- `cargo test --doc` — 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` — pass.\n- `cargo clippy --workspace --all-targets --features tokio,json` — pass.\n- `CARGO_TARGET_S390X_UNKNOWN_LINUX_GNU_LINKER=s390x-linux-gnu-gcc\nCARGO_TARGET_S390X_UNKNOWN_LINUX_GNU_RUNNER=\"qemu-s390x -L\n/usr/s390x-linux-gnu\" cargo test -p fortress-rollback --locked\n--features hot-join --target s390x-unknown-linux-gnu --lib\nwire_golden_v3` — 1 passed.\n- `cargo check --target wasm32-unknown-unknown --no-default-features\n--features hot-join` and the same for `wasm32-wasip1` — pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` — all checks\npassed.\n- `python3 -m pytest scripts/tests/test_agent_preflight.py\nscripts/tests/test_check_protocol_version_claims.py\nscripts/tests/test_check_doc_claims_floor_ids.py\nscripts/tests/test_ci_regex_portability.py -q` — 272 passed.\n- `python3 scripts/docs/check-links.py` — 1,544 links, 0 errors;\n`check-wiki-sync.py` — 30 generated files in sync.\n- `python3 scripts/hooks/check-wire-golden-immutable.py --local` — pass.\n- `python3 scripts/hooks/check-changelog-release-ready.py` — `entries=24\nwords=648 max_entry_chars=272` (the #671 budget remains green and the\ndelta is user-facing-only).\n- `python3 scripts/release/protocol_baseline.py` — released v2, maximum\nv3, current v3.\n- `npx markdownlint ...`, `typos`, `bash\nscripts/ci/check-shell-portability.sh` — pass.\n- `python3 scripts/docs/check-protocol-version-claims.py` — `OK:\ncurrent-facing protocol claims name v3 (111 file(s) checked)` (docs,\nwiki, and src doc comments; frozen goldens excluded).\n\n**RED evidence for the new checker:** the committed test fixtures in\n`test_check_protocol_version_claims.py` fail on a stale v2 claim (exit 1\nwith\nfile/line), and the repository scan was red before the docs correction\n(the\n`wiki/` mirrors reported the stale v1/v2 lines) and is green after it.\n\n## Size\n\n`615 insertions, 72 deletions` (543 net) — above the ~400-line guideline\nfor one\nitem. The production Rust change is 8 lines; the rest is the new claim\nchecker\n(~200 lines), its 30-case regression suite (~250 lines), the\npreflight/docs\ntrigger wiring, and the generated wiki mirror. The work is one cohesive\nitem\n(#671's remaining consolidation), so splitting it would leave the docs\nguard\nwithout its checker or tests.\n\n## Related Issues\n\nFixes #671\n\nRelates to #686, #580.",
          "timestamp": "2026-12-05T06:03:08Z",
          "tree_id": "729dadb1cfd7c60e59ebad7ee23edb9860156534",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a388c39cf2c7e15a71061b71b1526895f244d539"
        },
        "date": 1796451325272,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 223,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 297,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 354,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 511,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 174,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 257,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 309,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 403,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 571,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 769,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 327,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 443,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 621,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 792,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 417,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 688,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 979,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 39,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 59,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 228,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1024,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48577,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231538,
            "range": "± 1685",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "0f1a19ed2e438713e55bb53a5b554204534a4f48",
          "message": "test(protocol): pin every handshake compatibility floor (#818) (#820)\n\n## Description\n\nCloses #818 with its option 2: keep `min_compat_version` on\n`SyncRequest`/`SyncReply` and make its\ncurrent policy explicit and testable. Production already sends\n`PROTOCOL_VERSION` on every outbound\nhandshake, but only `HandshakeConfig::new` was asserted. This change\npins the request/reply builders,\nthe inbound decoders, the wire codec round trip, and the live\n`UdpProtocol` send/reply queues. The\nmismatch tests encode and decode a real wire `Message` with a lower or\nhigher floor and require\n`IncompatibleSessionReason::ProtocolVersion` rather than silent\ncoercion. Documentation now states\nthat the locally advertised floor is always the active protocol version,\nthat exact match is the\nonly policy, and that range negotiation is not implemented.\n\nNo wire bytes, released goldens, or public APIs change. A field removal\nneeds the v4 protocol bump\n(the released v1/v2 fixtures construct the struct), so option 1 is\nintentionally deferred.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main` -> no mapped impact)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nNon-vacuity witnesses: targeted mutations were applied to\n`HandshakeConfig` and reverted:\n(1) `new` floor -> `PROTOCOL_VERSION - 1` fails 4 tests; (2) `request`\nfloor -> `- 1` fails the\nrequest-facing tests; (3) `from_request` clamps to `PROTOCOL_VERSION`\nfails the preservation\nassertion directly; (4) `from_reply` clamps fails the preservation\nassertion directly. Restored\ntree: 175/175 protocol tests pass.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only Rust changes;\nno production code change)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not applicable: test/doc-only)\n- [ ] I have updated relevant examples in the `examples/` directory (not\napplicable)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `every_local_handshake_surface_pins_the_compatibility_floor` — `new`\n-> request/reply floors, a\nforeign (`PROTOCOL_VERSION + 1`) floor preserved by both decoders, and a\n  `codec::encode`/`decode_message` round trip.\n- `live_protocol_queues_handshake_messages_with_the_exact_floor` — real\n`UdpProtocol`\n  `synchronize()` and `on_sync_request` queue paths.\n- `sync_request_with_a_different_floor_fails_as_protocol_version` and\n`sync_reply_with_a_different_floor_fails_as_protocol_version` —\nencode/decode a wire message with\n  a lower and higher floor, dispatch it, and require `ProtocolVersion`.\n- `handshake_floor_is_the_current_protocol_version` reuses the new\nconfig helper.\n- Removed the `trace-validation` floor test during review: the required\ntrace lane does not execute\n  handshake trace tests; follow-up #822 tracks adding that lane.\n\n**Manual testing performed:**\n\n- `cargo fmt --all -- --check` -> clean\n- `cargo tf` -> 3,038 passed / 515 skipped in 8.36 s\n- `cargo tfull` -> 3,852 passed / 78 skipped in 68.65 s (pre-review\nhead; re-run on the review-fix\n  head is green in CI)\n- `cargo test --doc` -> 160 passed / 52 ignored\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` -> pass\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed\n- `cargo check --target wasm32-unknown-unknown --no-default-features\n--features hot-join` -> pass\n- s390x QEMU: `wire_golden_v3` and the new handshake-floor test -> 1\npassed each\n- `bash scripts/ci/check-doc-claims.sh`,\n`check-protocol-version-claims.py`, `check-links.py`,\n`check-wiki-sync.py`, `protocol_baseline.py`,\n`check-wire-golden-immutable.py --local`,\n  `typos`, `markdownlint` -> all pass\n\n**Review rounds:** 1 (fresh-context subagent). No Critical/Major\nfindings; three Minor findings\nwere resolved: foreign-floor preservation is now direct, the mismatch\ntests are end-to-end wire\ntests, and the documentation qualifies \"advertised by this endpoint\".\nThe trace-lane gap is filed\nas #822. Follow-up #821 records a model-impact path over-trigger found\nwhile producing this change.\n\n## Risks and Rollback\n\n- **Risk:** the floor remains a duplicated field; a future edit could\nstill split the local\ncomparison value from the serialized value. The new tests pin both, and\nthe doc records the\n  policy. A v4 bump intentionally updates the pins.\n- **Rollback:** `git revert <merge-sha>`; no runtime behavior to roll\nback.\n\n## Size\n\n- 3 files, +204/-16 (net 188). No released golden or public API changes.\n\n## Related Issues\n\nCloses #818\n\nRelates to #671, #686, #817. Follow-ups: #821, #822.",
          "timestamp": "2026-12-05T07:03:04Z",
          "tree_id": "7e9a470aad540dcb7a7b3b839cc4aa8c1003129a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0f1a19ed2e438713e55bb53a5b554204534a4f48"
        },
        "date": 1796454907996,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 76,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 103,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 198,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 245,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 389,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 105,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 143,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 262,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 269,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 363,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 512,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 247,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 336,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 476,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 605,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 111,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 366,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 595,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 810,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 52,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 180,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 750,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36210,
            "range": "± 84",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 177476,
            "range": "± 856",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "cd73d493ccc64681549f0411f142e98f8f8f4982",
          "message": "test(alloc): warm the encode_into and all-local P2P shapes (#767, #823) (#824)\n\n## Description\n\nCloses #767 with a test-only change to `tests/allocation_contract.rs`.\nThe `encode_into` shape was\nthe only measured hot path without a discarded first call; it now\ndiscards one full call before\nmeasuring the warmed steady state. The documented zero-allocation\nceiling is unchanged. A fresh\nprocess probe (temporary example, not committed) measured the first,\nsecond, and third\n`codec::encode_into` calls as `Stats { allocations: 0, ... }`, so the\none-off 2x72-byte event\nrecorded on #767 is load-sensitive rather than a deterministic first-use\nallocation.\n\nThe same file also gains frame reporting for the warmed all-local P2P\nfixture from #823. This PR\ndoes **not** change that fixture's single warm-up frame and does not\nclose #823: a three-frame\nwarm-up was tried during review, but it would skip the exact frame #823\nobserved flaking. The\nmeasured repetitions still include that frame, and a failure now reports\nboth the repetition and\nthe absolute frame. The frozen-clock hypothesis was tested and rejected\n(an all-local session has\nno protocol endpoint and the injected clock counter stayed 0); the\ncorrected diagnosis is recorded\non #823.\n\nNo production code, wire format, docs, public API, ceiling, or assertion\nwas changed.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main` -> no mapped impact)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (not applicable;\ntest-only)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not applicable; test-only)\n- [ ] I have updated relevant examples in the `examples/` directory (not\napplicable)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `warmed_hot_paths_obey_allocation_contracts`: the `encode_into` shape\nnow discards one call before\n  the measured call.\n- `warmed_all_local_p2p_frame_stats` now returns `(frame, stats)` so a\n#823 recurrence names the\nabsolute frame; the single warm-up and the three measured repetitions\nare unchanged.\n- No assertion, ceiling, fixture, or test was deleted, skipped, or\nweakened.\n\n**Manual testing performed:**\n\n- `cargo fmt --all -- --check` -> clean\n- `cargo tf` -> 3,038 passed / 515 skipped in 8.58 s\n- Targeted allocation test -> 1 passed; 40/40 repetitions under six CPU\nhogs on 8 vCPUs; a full\n  `cargo tfull` under eight CPU hogs also passed\n- `cargo tfull` -> 3,852 passed / 78 skipped in 70.74 s\n- `cargo test --doc` -> 160 passed / 52 ignored\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed\n- Fresh-process `encode_into` probe -> first/second/third calls all 0\nallocations\n\n**Review rounds:** 1 (fresh-context subagent + OpenAI review). The Major\nfinding — that a\nthree-frame warm-up would hide the known #823 frame — was resolved by\nreverting the warm-up change\nand keeping frame reporting instead. The `encode_into` warm-up satisfies\n#767's acceptance; the\nresidual risk is that the loaded-run event could still hit the measured\nsecond call.\n\n## Risks and Rollback\n\n- **Risk:** the `encode_into` warm-up moves the oracle from first-call\nto second-call. #767's\nacceptance permits it and the ceiling is unchanged; if the loaded-run\nevent recurs on the measured\ncall, the next step is an allocation-size probe rather than a larger\nwarm-up.\n- **Risk:** #823 remains open. This PR adds diagnostics only; the CI\nflake may recur, and the failure\n  will now name the repetition and absolute frame.\n- **Rollback:** `git revert <merge-sha>`; test-only, no runtime behavior\nto roll back.\n\n## Size\n\n- 1 file, +25/-11 (net 14).\n\n## Related Issues\n\nCloses #767\n\nRelates to #823 (open; diagnostics only), #527, #666, #676, #820.",
          "timestamp": "2026-12-05T07:50:28Z",
          "tree_id": "415756cdae45b4c89c5d045a0dabed592ccdbda0",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cd73d493ccc64681549f0411f142e98f8f8f4982"
        },
        "date": 1796457773099,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 102,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 232,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 395,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 142,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 192,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 248,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 513,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 269,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 336,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 472,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 618,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 363,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 576,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 813,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 30,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 48,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 179,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 749,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37024,
            "range": "± 284",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182912,
            "range": "± 1769",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "d9a0740fec597a4cc785b7fc85cfa7a85dbf3ed7",
          "message": "fix(rle): bound write_encoded advance in debug/paranoid builds (#787) (#825)\n\n## Description\n\nCloses #787 with **option 2**: make the `rle::write_encoded` scan\ndefensively\nbounded so a future cargo-mutants release that rewrites the cursor\nadvance\n(`wrapping_add` to a no-op or a multiply) fails the exact-output oracle\ninstead\nof spinning until the mutation-lane timeout.\n\nThe bound is a saturating byte budget charged at every advance site. It\nis\ncompiled only when `debug_assertions` or the `paranoid` feature is\nenabled,\nbecause that is where mutation tests and hardened builds run. Ordinary\nrelease\ncodegen is byte-identical to the pre-change build, so the #756\nthroughput target\nis met by construction (0% change).\n\nNo wire format, decode path, allocation behavior, public API, or encoded\nbytes\nchange.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (mutation-lane termination guard)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  -> `No mapped verification impact`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n- No `unwrap()` in production code (the guard uses `saturating_add` and\na\n    plain `return`)\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n(the new budget-threshold test plus the existing exact-output\ndifferential/golden\nsuite are the controls; the hand-mutated no-op advance below\ndemonstrates them)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal hardening;\nthe\n  source comment records the invariant)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none:\n  encoded bytes and public behavior are unchanged)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `rle::tests::scan_advance_budget_allows_exactly_the_input_length` pins\nthe\ndebug/paranoid budget threshold: exactly `input_len` advances are valid,\nthe\n  next one stops the scan. It kills a `charge_scan_advance -> true` body\n  mutant and the `>` boundary rewrites.\n- The end-to-end control is the existing\n\n`rle::tests::write_encoded_matches_the_cursor_reference_on_exhaustive_short_inputs`\nand the independent golden/property suites, which reject a truncated or\n  misaligned encoding.\n\n**Manual testing performed:**\n\nHand no-op advance control (the failure class from #787, which\ncargo-mutants\n27.1 does not generate today): mutate the inner contiguous advance from\n`wrapping_add(1)` to `wrapping_add(0)`, then run the targeted\nexact-output test.\n\n- Before this change: `TIMEOUT [60.003s]`, exit 100.\n- After this change: `FAIL [0.119s]`, `encoding diverged from the cursor\n  reference for [0, 0]`, exit 100. It fails instead of timing out.\n\nRelease overhead: the baseline and fixed `cargo bench --bench\ncompression`\nbinaries have a byte-identical `.text` section\n(`sha256\n33dcb3a8f530001464e63158b5b361fa92d6b1a0b82c1df01367978acd12b34c`).\nCriterion run 1 against the saved `pre-bound` baseline had a max median\nchange\nof +3.64% (`random/8`); all other rows were within +-4.6% on a host with\nload\naverage ~9. Run 2 was host-noise dominated (load ~10), so the `.text`\nidentity\nis the authoritative 0% codegen witness.\n\nValidation commands and results:\n\n- `cargo fmt --all -- --check` -> clean\n- `cargo c` -> clean\n- `cargo tf` -> 3,039 passed / 515 skipped\n- `cargo tfull` -> 3,853 passed / 78 skipped\n- `cargo test --doc` -> 160 passed\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` -> pass\n- `cargo check --target wasm32-unknown-unknown --no-default-features` ->\npass\n- `cargo check --target s390x-unknown-linux-gnu` -> pass\n- `cargo check --release --features paranoid` -> pass\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed\n- `python3 scripts/simulation/violation_sites.py --check` -> 301\nbaseline entries match (one new `InternalError` entry for the guard)\n- `cargo mutants -f src/rle.rs --re 'write_encoded' --timeout 120` ->\n13 mutants tested in 15m: 12 caught, 1 unviable, 0 missed, 0 timeout.\nThe\nunviable mutant is the `replace write_encoded with ()` body replacement\n(does not compile). This is the #787 acceptance result for the scan\nline.\n- Diff-scoped list for the merge queue (`cargo mutants --list\n--in-diff`):\n  9 mutants -- 5 `charge_scan_advance` mutants, 3 `delete !` call-site\n  mutants, and the `write_encoded` body replacement.\n- `cargo mutants -f src/rle.rs --re 'charge_scan_advance' --timeout 120`\n->\n5 mutants tested in 6m: 3 caught (the `>` boundary rewrites), 2 unviable\n(`replace ... with true/false`; unused-parameter/deny warnings), 0\nmissed,\n0 timeout. The `write_encoded` run above caught the 3 `delete !`\ncall-site\n  mutants. Combined diff-scoped result: 6 caught, 3 unviable, 0 missed,\n  0 timeout.\n\n## Goal\n\nClose #787 via option 2 without paying per-byte release overhead: a\nfuture\nmutation-lane advance rewrite terminates with a caught wrong-output\nfailure, and\nthe #756 RLE throughput is unchanged.\n\n## Evidence\n\n- Red/green control above (60 s timeout -> 0.12 s exact-output failure).\n- Byte-identical release `.text` section.\n- Fast/full/doctest/rustdoc/WASM/s390x/preflight results above.\n- Filtered mutation result above (12 caught / 1 unviable / 0 timeout).\n\n## Risks\n\n- Ordinary release builds still rely on the `wrapping_add` advance for\ntermination. The conditional budget covers debug (where mutation tests\nrun)\nand `paranoid` builds; release is unchanged from the reviewed #756\nshape.\n- cargo-mutants 27.1 does not currently generate advance mutants, so the\nnext\nfull sweep will not exercise the budget; the hand mutation is the\ncontrol.\n\n## Rollback\n\nRevert this single commit. There is no wire, state, config, or public\nAPI change.\n\n## Related Issues\n\nFixes #787. Relates to #756 (throughput target), #727 (the original\nmutation-hang removal), and #815 (the separate modulo-equivalent relay\ncursor\ndecision).\n\n---\n\nSession: `ses_db8e09cdaffeYETrNQEkMeDrwM`",
          "timestamp": "2026-12-05T18:06:46Z",
          "tree_id": "01c4d2661e2d31d4102db07fe12535d83a595c7f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d9a0740fec597a4cc785b7fc85cfa7a85dbf3ed7"
        },
        "date": 1796494767732,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 193,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 290,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 363,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 564,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 176,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 192,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 295,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 334,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 410,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 585,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 791,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 339,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 453,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 639,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 810,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 418,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 659,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 970,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 228,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1004,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49283,
            "range": "± 340",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 232424,
            "range": "± 2958",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "5e9d7c05e0c7363e31d3dacb1b22e0fa93a7217c",
          "message": "test(sessions): pin abort-test clocks and assert the exact reason (#781) (#827)\n\n## Description\n\nCloses #781.\n\nThe two drive-path coordinated-drop tests added by #779 were not proving\nwhat\ntheir names claim:\n\n- `non_hold_commit_failure_relays_an_authoritative_abort` asserted only\nthat the\ncumulative `DropAbort` send count increased, so any abort reason —\nincluding\n  the bounded-operation `Timeout` — passed.\n- Both tests built `active.started_at` from wall-clock time. A\nmulti-second\nstall before `drive_coordinated_drop` made the below-hold case fail\nclosed as\n`Timeout`, which relays an abort and breaks the participant-local\nassertion.\n\nThis is test-only. It pins the active attempt clock immediately before\neach\ndrive call and captures the relayed `DropAbort` through\n`RecordingSocket`. The\nnon-hold test now requires the pending operation's\n`DropAbortReason::GenerationChanged` payload and rejects `Timeout`. The\nsame\nclock pin is applied to the two other drive-path tests that construct a\nwall-clock attempt\n(`n16_removal_bounds_relayed_drop_control_journal_per_poll`\nand `coordinator_commit_waits_for_a_reachable_missing_witness`) so the\nwhole\nfixture class is timeout-independent.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code (no production code changed)\n- No `expect()` in production code (test-side socket lock only, matching\nthe existing fixture pattern)\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (test-only, no\nuser-facing behavior)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::below_hold_commit_failure_stays_participant_local`\n  now pins `started_at` immediately before the drive call.\n-\n`sessions::p2p_session::tests::non_hold_commit_failure_relays_an_authoritative_abort`\n  now captures the relayed `MessageBody::DropAbort` and asserts\n  `abort.operation == pending_commit.operation` and\n`abort.reason == DropAbortReason::GenerationChanged`; it also asserts no\n  `Timeout` abort was relayed.\n- `n16_removal_bounds_relayed_drop_control_journal_per_poll` and\n`coordinator_commit_waits_for_a_reachable_missing_witness` receive the\nsame\n  clock pin before each drive call.\n\n**Manual testing performed:**\n\nRed evidence against the old assertions:\n\n- Forcing the generation check in `coordinated_drop_apply_commit` to\nreturn\n`DropAbortReason::Timeout` left the old send-count-only test **passing**\n  (`1 passed`, exit 0), proving it did not pin the reason. With the new\n  assertion the same mutation fails with\n`a non-hold commit failure must relay GenerationChanged for the pending\noperation`.\n- Backdating the fixture's `started_at` by 3 seconds made the old\nbelow-hold\ntest fail with `left: 3, right: 0` abort sends. With the new pin, the\nsame\n3-second backdate passes (`1 passed`), proving the clock pin removes the\n  timeout race.\n\nGreen validation on the final head:\n\n- Targeted four-test filter: 4/4 pass, repeated 20/20 times.\n- `cargo fmt --all -- --check` → clean.\n- `cargo c` → clean.\n- `cargo tf` → 3,039 passed / 515 skipped (10.3 s).\n- `cargo tfull` → 3,853 passed / 78 skipped (107.2 s).\n- `cargo test --doc` → 160 passed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n- `python3 scripts/hooks/check-plan-hygiene.py` → pass.\n\n## Goal\n\nMake the drive-path abort tests fail when the drive path times out or\nrelays the\nwrong abort reason, so a loaded runner cannot pass an assertion for the\nwrong\nproduction behavior.\n\n## Evidence\n\n- Red/green mutation outputs above.\n- Identical test counts before and after the change (no tests removed or\nskipped).\n- `git diff --stat`: `1 file changed, 46 insertions(+), 2 deletions(-)`.\n\n## Risks\n\n- Test-only. The helper pins the attempt clock only in the four\ndrive-path\n  tests that need it; production timing is untouched.\n- The non-hold assertion matches the pending operation, so a duplicate\nabort\n  for another operation cannot satisfy it.\n\n## Rollback\n\nRevert the single commit; no wire, state, config, or public API change.\n\n## Related Issues\n\nFixes #781. Relates to #779, #774, #771, #542.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T19:46:41Z",
          "tree_id": "b9fcb7ca5dd596d983c46f3aff15597994c57903",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5e9d7c05e0c7363e31d3dacb1b22e0fa93a7217c"
        },
        "date": 1796500681204,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 100,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 131,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 197,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 154,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 106,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 131,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 197,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 255,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 366,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 496,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 235,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 334,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 472,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 624,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 354,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 568,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 800,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 180,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 749,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36941,
            "range": "± 98",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179765,
            "range": "± 7916",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "521864699b4e2f6a3095f939665d52966dcb4514",
          "message": "perf(bench): gate RLE encode rows in the paired regression check (#785) (#828)\n\n## Description\n\nCloses #785.\n\nThe 64/256-byte zeros/random `RLE encode` rows were measured only in the\ninformational benchmark-history lane (`fail-on-alert: false`), so the\n#727-class\n33-88% regression could land again without failing a required check.\n\nThis adds those four rows to the existing three-pair base/candidate\nCriterion\ngate on the merge queue. Each measurement now runs\n`benches/compression.rs`\nalongside the p2p/session harnesses, and the checker applies a\ndocumented 10%\nthreshold to the RLE prefix while keeping the existing 1.50 noise gate\nfor the\nhost-sensitive session rows. The artifact records the exact commands,\n`rustc --version`, `lscpu`, and `/proc/loadavg`, and\n`benches/compression.rs` is\nadded to the unchanged-harness guard.\n\nNo production code, wire format, allocation behavior, or public API\nchanges.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (workflow comments\nrecord the threshold; no user-facing docs affected)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `scripts/tests/test_check_benchmark_regressions.py` now includes the\nfour RLE\n  IDs in every synthetic run and covers:\n  - a 20% RLE regression failing while a 20% p2p change still passes;\n  - the exact 1.10 boundary passing;\n  - malformed `--threshold-prefix` values failing closed;\n- the workflow running compression in all three paired samples, guarding\n`benches/compression.rs`, passing the 10% prefix, and recording load.\n\n**Manual testing performed:**\n\nRed before implementation:\n\n```text\npython3 -m pytest scripts/tests/test_check_benchmark_regressions.py -q\n# 9 failed, 11 passed\n# benchmark set mismatch ... extra=['RLE encode/random/256', ...]\n# missing compression harness/workflow commands\n```\n\nGreen after implementation:\n\n```text\npython3 -m pytest scripts/tests/test_check_benchmark_regressions.py -q\n# 20 passed\n```\n\nReal-Criterion end-to-end fixture (actual IDs from the three bench\nharnesses,\nsix identical pair roots):\n\n```text\nthreshold default=1.50 overrides=RLE encode/=1.10\n... all 9 rows | 1.000 | 1.000, 1.000, 1.000 | ok\n```\n\nSynthetic 20% RLE regression on the same fixture:\n\n```text\nRLE encode/random/256 | 1.200 | 1.200, 1.200, 1.200 | REGRESSION\nRLE encode/random/64  | 1.200 | 1.200, 1.200, 1.200 | REGRESSION\nRLE encode/zeros/256  | 1.200 | 1.200, 1.200, 1.200 | REGRESSION\nRLE encode/zeros/64   | 1.200 | 1.200, 1.200, 1.200 | REGRESSION\nMessage serialization/input_deserialize | 1.200 | 1.200, 1.200, 1.200 | ok\nexit=1\n```\n\nLocal noise floor before the change (three alternating pairs on\n`d9a0740f`,\nload 7-11 on 8 vCPUs): RLE per-pair ratios 0.927-1.268, medians\n0.934-1.037, so\nthe 1.10 median-plus-two-votes rule did not false-positive.\n\nValidation on the final head:\n\n- `cargo fmt --all -- --check` -> clean.\n- `cargo tf` -> 3,039 passed / 515 skipped.\n- `cargo tfull` -> 3,853 passed / 78 skipped (78.3 s).\n- `cargo test --doc` -> 160 passed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` -> pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed (including the 364-test release lane, actionlint, ruff,\nmypy, cargo-shear, typos).\n- `python3 scripts/hooks/actionlint.py` -> pass.\n- `python3 -m ruff check` on the changed Python files -> pass.\n\n## Goal\n\nMake a durable, merge-blocking RLE encode regression check that would\ncatch the\n#727-class 64/256-byte throughput regression without tying the gate to a\nhost-specific absolute baseline.\n\n## Evidence\n\n- Red/green contract tests above.\n- Real Criterion IDs and synthetic regression control above.\n- Local paired noise floor above.\n- All 9 expected benchmark IDs are validated exactly; a missing or extra\nrow\n  fails closed.\n\n## Risks\n\n- The 10% RLE gate is tighter than the 50% session gate. Three paired\nsamples,\nmedian-plus-two-votes, and recorded host/load bound false positives; the\n  local noise medians stayed below 1.05.\n- A PR that edits `benches/compression.rs` is refused by the\nunchanged-harness\n  guard, matching the existing p2p/sync contract.\n\n## Rollback\n\nRevert the single commit. The existing 50% paired gate and informational\ncompression history resume; no production state is involved.\n\n## Related Issues\n\nFixes #785. Relates to #756 and #784 (throughput restoration), #727 (the\noriginal regression), and #726.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T20:12:45Z",
          "tree_id": "ccfa84e0242428fb7342209582085c816a829425",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/521864699b4e2f6a3095f939665d52966dcb4514"
        },
        "date": 1796502292550,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 77,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 102,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 45,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 59,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 61,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 77,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 126,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 168,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 239,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 66,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 97,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 176,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 210,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 255,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 323,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 202,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 219,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 301,
            "range": "± 49",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 388,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 394,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 649,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 972,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 30,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 112,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 436,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27792,
            "range": "± 1409",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 125026,
            "range": "± 2519",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "188dacf93e9cbebffc7101b2963c1c0e476352e8",
          "message": "refactor(sessions): extract coordinated drop into a child module (#593) (#831)\n\n## Description\n\nAdvances #593 with a bounded, behavior-preserving modularization slice.\n\nThe contiguous coordinated-drop inherent-method block in\n`src/sessions/p2p_session.rs` (from `coordinated_drop_now` through\n`poll_coordinated_drop`, 4,969 lines) now lives in the child module\n`src/sessions/p2p_session/coordinated_drop.rs`. The parent keeps the\nsame\n`P2PSession` struct, fields, constructors, drive path, and public\nmethods; the\nnew module is an inherent `impl<T: Config> P2PSession<T>` block with\n`use super::*;`.\n\nOnly two kinds of edit were needed inside the moved text:\n\n- private methods became `pub(super)` so the parent module and its test\nmodule\n  can still call them (this does not change the public API);\n- rustfmt wrapped the same signatures that were already over the line\nwidth.\n\nA normalization check compared the original 4,969-line block with the\nmoved\nblock after removing the `pub(super)` prefixes and found the text\nidentical\nbefore formatting. File sizes:\n\n| File | Before | After |\n| --- | ---: | ---: |\n| `src/sessions/p2p_session.rs` | 52,181 lines | 47,237 lines |\n| `src/sessions/p2p_session/coordinated_drop.rs` | 0 | 5,033 lines |\n\nThe verification manifest now maps the moved symbols to the child\nmodule, the\ngenerated alignment table/wiki mirror were regenerated, and a\ncompile-time\nregression test asserts the mapped entry points remain callable from the\nparent\ntest module. The remaining modularization/comments/test-relocation scope\nis\ntracked in #830 as ordered follow-up slices.\n\nNo production logic, comments, wire format, allocation behavior, or\npublic API\nchanged.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing coordinated-drop suite is the characterization oracle;\nno new behavior)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added;\nno user-facing behavior change)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Original block: 4,969 lines.\n- Normalized moved block (remove `pub(super) ` prefixes) before\nformatting:\n  **identical**, 4,969 lines.\n- `python3 scripts/api/public_api_census.py --check` → `public API\nsnapshot\n  matches (2940 symbols)` (same count as before the move).\n- Targeted coordinated-drop tests → 28/28 pass.\n- New compile-time module-boundary test\n`coordinated_drop_module_keeps_mapped_entry_points_test_visible` → pass.\n- Fast tier `cargo tf` → 3,040 passed / 515 skipped (baseline plus the\none new\n  module-boundary test; no existing test changed).\n- `python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n  all five mapped components report `verification update: present`.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo c` → clean.\n- `cargo tfull` → 3,854 passed / 78 skipped (74.6 s).\n- `cargo test --doc` → 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n- `python3 scripts/verification/model-impact.py check` → OK (11\ncomponents, 43 symbols, 96 artifacts).\n\n## Goal\n\nMake `src/sessions/p2p_session.rs` smaller on a real responsibility\nboundary\nwithout changing behavior, as the first bounded slice of #593.\n\n## Evidence\n\n- Text-equivalence and public API census above.\n- File-size table above.\n- Full validation results above.\n\n## Risks\n\n- A method-visibility change could alter name resolution only inside the\ncrate;\n  the public API census and full test suite are the controls.\n- The module split does not shrink the crate payload (inline tests\nremain in\n  `p2p_session.rs`); that is explicitly deferred to #830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. The original file is restored; no state,\nwire,\nor public API migration is involved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T21:27:41Z",
          "tree_id": "9d2e2ce04ef9a4131ee11f7611e3429496579f83",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/188dacf93e9cbebffc7101b2963c1c0e476352e8"
        },
        "date": 1796506816591,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 80,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 130,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 203,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 277,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 362,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 543,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 157,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 189,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 257,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 309,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 408,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 481,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 587,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 790,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 325,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 456,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 653,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 823,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 440,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 829,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1188,
            "range": "± 41",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 234,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1098,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49579,
            "range": "± 1087",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 237695,
            "range": "± 1847",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "fd3b3c63601dd569742cf8583b12e2091c5dbe6b",
          "message": "refactor(sessions): extract hot-join orchestration into a child module (#593) (#832)\n\n## Description\n\nSecond bounded slice of #593 / #830.\n\nThe contiguous `#[cfg(feature = \"hot-join\")]` hot-join and N-peer method\nblock\nin `src/sessions/p2p_session.rs` (from `poll_hot_join` through\n`apply_buffered_npeer_snapshot`, 4,171 lines) now lives in\n`src/sessions/p2p_session/hot_join.rs`. The child module is gated on the\n`hot-join` feature, matching the moved methods and their parent callers.\n\nOnly two kinds of edit were needed inside the moved text:\n\n- 37 private methods became `pub(super)` so the parent module and its\ntest\n  module can still call them (this does not change the public API);\n- rustfmt wrapped two signatures that were already over the line width.\n\nA normalization check compared the original 4,171-line block with the\nmoved\nblock after removing the `pub(super)` prefixes and rustfmt wrapping: the\ntext\nis identical. File sizes:\n\n| File | Before | After |\n| --- | ---: | ---: |\n| `src/sessions/p2p_session.rs` | 47,237 lines | 43,071 lines |\n| `src/sessions/p2p_session/hot_join.rs` | 0 | 4,193 lines |\n\nThe compile-time mapped-entry-point guard was generalized to cover all\n`p2p_session` mapped symbols (`invalidate_checksum_mismatch_from`,\n`pessimistic_floor_relay_topology`, `remote_slot_confirmed_bound`, and\nthe\ncoordinated-drop entry points) and is listed in the affected\nverification\ncomponents. No production logic, comments outside the moved block, wire\nformat,\nallocation behavior, or public API changed.\n\nThe remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: verification-manifest` — the moved-code mapping and the\n  compile-time mapped-entry-point guard are updated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (the\n  guard is a compile-time non-vacuity witness; the hot-join suite is the\n  behavioral characterization oracle)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing hot-join/N-peer tests plus the generalized\nmapped-entry-point guard)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added;\nno user-facing behavior change)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Original block: 4,171 lines.\n- Normalized moved block after removing `pub(super) ` prefixes and\nrustfmt\n  wrapping: **identical**, 4,171 lines.\n- `cargo check --no-default-features` → pass (module correctly gated\noff).\n- `cargo clippy --workspace --all-targets --features\nhot-join,tokio,json` →\n  clean.\n- Targeted hot-join tests: 124/124 pass.\n- Targeted N-peer tests: 92/92 pass.\n- `python3 scripts/api/public_api_census.py --check` → 2,940 symbols,\n  unchanged.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo nextest run --workspace --features hot-join,tokio,json` → 3,855\n  passed / 78 skipped.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\n  passed; all mapped components report `verification update: present`.\n- `python3 scripts/verification/model-impact.py check` → OK.\n\n## Goal\n\nMake `src/sessions/p2p_session.rs` smaller on the hot-join/N-peer\nresponsibility boundary without changing behavior or the feature matrix,\nas the\nnext bounded slice of #593.\n\n## Evidence\n\n- Text-equivalence and public API census above.\n- File-size table above.\n- Full hot-join feature matrix and suite above.\n\n## Risks\n\n- A missing feature gate could break `--no-default-features`; both\nfeature\n  configurations were compiled and tested.\n- The module split does not shrink the crate payload (inline tests\nremain in\n  `p2p_session.rs`); that is deferred to #830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T21:52:09Z",
          "tree_id": "3a07185a07ca5d330a00c2cb339aeab273677b6b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/fd3b3c63601dd569742cf8583b12e2091c5dbe6b"
        },
        "date": 1796508196389,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 117,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 108,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 175,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 241,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 71,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 125,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 123,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 186,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 202,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 238,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 300,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 192,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 208,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 301,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 361,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 55,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 362,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 597,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 943,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 14,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 117,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 427,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 26507,
            "range": "± 140",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 124436,
            "range": "± 1211",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "95ee5c09b8b28cc41b5a4bb667085a67e8923d68",
          "message": "test(verification): retire the tautological Z3 tests (#609) (#833)\n\n## Description\n\nRetires the tautology half of #609.\n\nThe manifest already classified 28 `fn z3_*` tests as `tautology` (the\n#575\nclassification): they negate a premise or definition in the same test,\nassert a\nconstant/identical expression, or only print a summary. Keeping them\nmade the\nZ3 suite look larger than its actual proof surface. This change deletes\nall 28,\nleaves the 29 `model_only` and 9 `witness_only` rows in place, and\nupdates the\nmanifest, component Z3 maps, generated alignment table, wiki mirror, and\ncurrent\npublic count.\n\nDeleted set verification against `HEAD`:\n\n```text\ndeleted count: 28\ndeleted set equals base tautology list: True\nmissing from deletion: []\nextra deleted: []\n```\n\nRemaining inventory: 38 `fn z3_*`, each classified exactly once; none\nignored.\nThe 29 model-only rows still need the controls tracked by #609, so that\nissue\nstays open.\n\nNo production code, wire format, allocation behavior, or public API\nchanged.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test/verification only)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (retirement is the issue-requested disposition; the remaining Z3\nsuite is the non-vacuity witness)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (current Z3 counts\nand module note)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(test/verification-only)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Retirement evidence:**\n\n- 28 deleted tests = exactly the 28 names in the base\n  `[z3_proof_strength].tautology` list; no missing/extra names.\n- Remaining `fn z3_*` count: 38; all are classified exactly once in\n  `model_only` or `witness_only`.\n- `input-queue-freeze` no longer maps a deleted Z3 proof;\n`checksum-basis` keeps\n  the non-tautological different-basis proof.\n- `docs/specs/spec-divergences.md` and `wiki/Spec-Divergences.md`\nregenerated.\n- Current public count corrected from 65 to 38 Z3 SMT proofs.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo tf` → 3,040 passed / 515 skipped.\n- `cargo tfull` → 3,854 passed / 78 skipped (74.7 s).\n- `cargo test --doc` → 160 passed, 52 ignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- Z3 verification:\n`RUSTFLAGS=\"-L native=/usr/local/lib/python3.13/dist-packages/z3/lib\"\ncargo test --features z3-verification --test verification z3`\n  → **38 passed, 0 failed, 0 ignored**.\n- `python3 scripts/verification/model-impact.py check` → OK (11\ncomponents,\n  43 symbols, 97 artifacts).\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n- `python3 scripts/api/public_api_census.py --check` → 2,940 symbols,\nunchanged.\n\n## Goal\n\nRemove the 28 Z3 tests that were already classified as tautologies so\nthe\nremaining verification inventory is honest, while keeping the model-only\nrows\nand their outstanding control work tracked in #609.\n\n## Evidence\n\n- The exact deleted-set comparison above.\n- The 38/38 remaining Z3 tests passing.\n- The regenerated manifest/alignment/wiki artifacts and updated public\ncount.\n\n## Risks\n\n- Deleting a test that was not truly tautological would reduce coverage.\nThe\nretirement is driven by the reviewed #575 classification, the issue\nlists each\nname, and the deleted set is compared exactly against the base manifest.\n- #609 remains open; this PR does not claim the model-only controls are\ndone.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single commit; the 28 tests and their two component Z3\nmappings are\nrestored, and the docs counts return to 65.\n\n## Related Issues\n\nRelates to #609. The model-only control work remains in #609.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T22:14:28Z",
          "tree_id": "10fd8cb228828d96925300c94f043c793e1cec06",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/95ee5c09b8b28cc41b5a4bb667085a67e8923d68"
        },
        "date": 1796509559511,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 79,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 100,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 45,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 169,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 235,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 58,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 77,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 111,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 151,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 192,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 215,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 262,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 325,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 169,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 318,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 396,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 392,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 649,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 979,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 460,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 29181,
            "range": "± 600",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 135760,
            "range": "± 1692",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "a9d6f91b23133f604588b740f2115e09a3bd9496",
          "message": "refactor(sessions): move inline tests to a child module (#593) (#834)\n\n## Description\n\nThird bounded slice of #593 / #830.\n\nThe entire inline `#[cfg(test)] mod tests` body in\n`src/sessions/p2p_session.rs` (34,746 lines, 490 `#[test]` functions)\nmoved to\n`src/sessions/p2p_session/tests.rs`. The parent keeps the same\n`#[cfg(test)]`,\nlint allowances, and `mod tests;` declaration, so the test module path\nremains\n`sessions::p2p_session::tests` and every FQN is unchanged.\n\n`p2p_session.rs` is now production-only:\n\n| File | Before | After |\n| --- | ---: | ---: |\n| `src/sessions/p2p_session.rs` | 43,071 lines | 8,324 lines |\n| `src/sessions/p2p_session/tests.rs` | 0 | 34,574 lines after `cargo\nfmt` |\n\nBefore formatting, the extracted inner body was byte-identical to the\noriginal\ninner module body. `cargo fmt` de-indented it and reflowed some match\narms and\ntrailing commas; no test logic changed. No test was deleted, skipped, or\nweakened.\n\nThe moved mapped tests register as `verification update: present` for\nthe five\naffected verification components; no manifest edit was needed. Remaining\n#593\nslices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: moved mapped tests` — `model-impact.py affected --base\norigin/main`\n  reports `verification update: present` for `provisional-ready`,\n  `terminal-epoch`, `coordinated-barrier`, `coordinator-failover`, and\n  `participant-split-view`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal\ntest-location move)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Extracted inner body before `cargo fmt`: byte-identical to the\noriginal\n  34,746-line inner module body.\n- `#[test]` count: 490 before, 490 after.\n- Test list still resolves under `sessions::p2p_session::tests`; no FQN\nchanged.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- `cargo nextest run --workspace --features hot-join,tokio,json` → 3,855\n  passed / 78 skipped, identical to baseline.\n- `python3 scripts/api/public_api_census.py --check` → 2,940 symbols,\n  unchanged.\n- `python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n  five components, all `verification update: present`.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nMake `p2p_session.rs` production-only by moving its entire inline test\nsuite\ninto a child test module, without changing any test or behavior, as the\nnext\nbounded slice of #593.\n\n## Evidence\n\n- File-size table and byte-identical pre-format body above.\n- Identical fast/full test counts and unchanged public API.\n- Model-impact present for every affected component.\n\n## Risks\n\n- The diff is large but mechanical: a whole test module moves one\nnesting level\nout. Review with whitespace/reflow noise in mind; the test count and\nFQNs are\n  unchanged.\n- Moving tests does not shrink the published crate payload; production\n  modularization/comment work remains in #830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit; the inline test module returns to\n`p2p_session.rs`. No state, wire, or public API migration is involved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T22:35:15Z",
          "tree_id": "32f9fd7fb3acb1d9a4ab5feb73471827a53f2652",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a9d6f91b23133f604588b740f2115e09a3bd9496"
        },
        "date": 1796510966410,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 129,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 206,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 310,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 250,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 387,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 537,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 155,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 196,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 277,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 339,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 419,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 480,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 589,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 815,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 324,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 452,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 644,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 813,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 416,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 664,
            "range": "± 42",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 995,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 235,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1106,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49946,
            "range": "± 432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 236362,
            "range": "± 1684",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "3f738cc1a2ae3c9205a7a9072d106a6bec12ebc1",
          "message": "refactor(sessions): extract lifecycle and floor logic into a child module (#593) (#835)\n\n## Description\n\nFourth bounded slice of #593 / #830.\n\nThe contiguous connection-lifecycle / sync-health / pessimistic-floor\nblock in\n`src/sessions/p2p_session.rs` (`remote_is_connected` through\n`resolve_disconnect_handle`, 2,720 lines) now lives in\n`src/sessions/p2p_session/lifecycle.rs`.\n\nOnly two kinds of edit were needed inside the moved text:\n\n- 32 private methods became `pub(super)` so the parent and its test\nmodule can\n  still call them;\n- rustfmt wrapped three signatures that were already over the line\nwidth.\n\nBefore formatting, the moved block was identical to the original. File\nsizes:\n\n| File | Before | After |\n| --- | ---: | ---: |\n| `src/sessions/p2p_session.rs` | 8,324 lines | 5,610 lines |\n| `src/sessions/p2p_session/lifecycle.rs` | 0 | 2,732 lines |\n\nThe `double-failure-relay` manifest now maps\n`pessimistic_floor_relay_topology`\nand `remote_slot_confirmed_bound` to the child module. The\nmapped-entry-point\nguard was generalized/renamed so the path-level components still\nregister a\nverification update. `docs/api/public-api-snapshot.tsv` changed only the\nsource\npath of the one moved public method (`all_sync_health`); the symbol\ncount stays\n2,940.\n\nNo production logic, wire format, allocation behavior, or public API\nchanged.\nRemaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: verification-manifest` — moved-symbol paths and the\n  mapped-entry-point guard are updated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing lifecycle/floor suite plus the mapped-entry-point guard)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added;\nno user-facing behavior change)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Original block: 2,720 lines; moved block identical before `cargo fmt`.\n- Targeted lifecycle/floor filter → 98/98 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- `cargo nextest run --workspace --features hot-join,tokio,json` → 3,855\n  passed / 78 skipped, identical to baseline.\n- `python3 scripts/api/public_api_census.py --check` → 2,940 symbols,\nmatches\n  after the source-path snapshot update.\n- `python3 scripts/verification/model-impact.py affected --base\norigin/main` →\n  six components, all `verification update: present`.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n- `python3 scripts/verification/model-impact.py check` → OK.\n\n## Goal\n\nMake `p2p_session.rs` smaller on the\nconnection-lifecycle/pessimistic-floor\nresponsibility boundary without changing behavior or the public API, as\nthe next\nbounded slice of #593.\n\n## Evidence\n\n- Text-equivalence and file-size table above.\n- Identical test counts and unchanged public symbol count.\n- Model-impact present for every affected component.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the full suite, targeted\nfilter,\n  public API census, and preflight are the controls.\n- Moving private methods does not shrink the crate payload; remaining\nwork is in\n  #830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T22:57:33Z",
          "tree_id": "32fcaee2437508ca352685cb90b4607d4e2881ba",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3f738cc1a2ae3c9205a7a9072d106a6bec12ebc1"
        },
        "date": 1796512083118,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 130,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 154,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 234,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 392,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 212,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 276,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 370,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 515,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 245,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 332,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 483,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 620,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 84,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 345,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 552,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 792,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 205,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 816,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36534,
            "range": "± 830",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 180901,
            "range": "± 438",
            "unit": "ns/iter"
          }
        ]
      }
    ]
  }
}