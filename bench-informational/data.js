window.BENCHMARK_DATA = {
  "lastUpdate": 1798756124736,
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
          "distinct": true,
          "id": "cefa8046de01d203c5be986fa5c2e06fac418089",
          "message": "fix(session): stop trusting relay floors from before a joiner left the fold (#1167) (#1190)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Never trust a relay's confirmed-frame floor from before an\nendpoint left the fold (#1167).\n\n**Problem.** A survivor that reopens a hot-joiner's slot has the joiner\nin its fold before the host commits the join. In a mesh of 5 or more\nplayers with another drop outstanding, the prune check missed three ways\nfor that attempt to end:\n\n- The joiner dies. Its endpoint is pruned and re-armed within one poll,\nand the rebuild loses the \"was running\" flag.\n- The host aborts the serve. The slot is reserved again while the\njoiner's endpoint keeps running.\n- The survivor misses the abort. It closes the old attempt and reopens\nthe slot in one poll, on the retry's directive.\n\nRelay floors from before that point stayed fresh, so the survivor\nskipped the new floor round. For ordinary drops, the reset also came\nonly at the next check, so `confirmed_frame()` called right after a poll\ncould fold a stale floor.\n\n**Change.** The reset runs at the step that takes an endpoint out of the\nfold: `disconnect_player_at_frames` for a drop,\n`restore_pre_reopen_frozen_state` for an aborted attempt, and\n`apply_buffered_npeer_snapshot` for a joiner whose snapshot reserves an\nendpoint that already runs. The per-poll check stays as a backstop. It\nnow tracks fold membership (running and not reserved) instead of\n\"running\", and `rearm_for_rejoin` keeps the last observed value. A\nreserved endpoint that stops was never in the fold, so it no longer\ntriggers a round.\n\n**CAP:** consistency over availability. The survivor holds confirmation\nfor about one round trip after such an exit. **Risk.** An extra floor\nround after an aborted join. **Rollback.** Revert; nothing on the wire\nchanges.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: docs/specs/confirmed-frame-fold.md` and the mapped tests\nbelow. The hot-join reopen is outside both relay TLA+ models, as the\nspec already states.\n- [ ] `waived: <reason + approver>`\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: the session tests failed before the fix, and six hand mutants\nare killed (no carry-over across the re-arm, ignoring the reservation,\nignoring whether it runs, and dropping any of the three immediate\nresets)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with no features and with\n`tokio,json,hot-join,sync-send`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added:** four with five real sessions driven through the public\nAPI (`reopened_joiner_death_…`, `aborted_serve_of_a_live_joiner_…`,\n`unheard_serve_abort_…` and\n`dropped_player_resets_every_relays_floor_freshness…`),\n`npeer_joiner_snapshot_apply_resets_relay_floor_freshness`, and two unit\ntests of `detect_fold_exit`.\n\n**Checks run locally on this commit:** clippy (default and all\nfeatures), nextest with `tokio,json,hot-join` (4,202 passed) and `cargo\ntfull` (4,201 passed), doctests, rustdoc and its link check, script\ntests (3,675 passed, 2 skipped), model impact, API census, changelog,\nlinks and preflight all pass.\n\n**Review.** The first reviewer disproved my initial claim that this was\nunreachable, with a reproduction. A second found the missed-abort case,\nand a third the joiner's snapshot apply. All are fixed here.\n\n## Related Issues\n\nCloses #1167.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T23:05:42Z",
          "tree_id": "c144ada6275b9ae47fc563f015f257d1605563ba",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cefa8046de01d203c5be986fa5c2e06fac418089"
        },
        "date": 1798154405735,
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
            "value": 111,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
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
            "value": 20,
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
            "value": 33,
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
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 94,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 121,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 240,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 381,
            "range": "± 2",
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
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 268,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 355,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 504,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 230,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 315,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 563,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 397,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 637,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 898,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 628,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 624,
            "range": "± 16",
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32327,
            "range": "± 62",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 149697,
            "range": "± 568",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26766,
            "range": "± 111",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24866,
            "range": "± 980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 138513,
            "range": "± 654",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130736,
            "range": "± 834",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50240,
            "range": "± 177",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 369399,
            "range": "± 830",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241049,
            "range": "± 1214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1596323,
            "range": "± 64502",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48691,
            "range": "± 107",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51450,
            "range": "± 311",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 90621,
            "range": "± 565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 172463,
            "range": "± 2191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62482,
            "range": "± 481",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 213892,
            "range": "± 1253",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 238231,
            "range": "± 746",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 252866,
            "range": "± 1436",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 437509,
            "range": "± 2192",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 809268,
            "range": "± 5212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 295578,
            "range": "± 2070",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 982559,
            "range": "± 6518",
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
          "id": "be3b12839b9f7312a13baa6fe540d13989a12023",
          "message": "refactor(api): hide the sessions and network module paths (#1173) (#1192)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Rest of part C of the API review #1173 (operator-approved):\nhide the duplicate paths under `sessions` and `network`, so that every\npublic item keeps one path outside the unstable `__internal`.\n\n**Change.** Both modules were `pub` but `#[doc(hidden)]`. They are now\n`pub(crate)`.\n\n- The wire codec had no other path and is used by custom transports, so\nit moves from `network::codec` to `fortress_rollback::codec`, now\ndocumented.\n- The few test-only items without another path move to `__internal`:\n`CompressionError`, `MAX_DELTA_DECODED_FRAMES`, `try_encode`,\n`try_delta_encode`, `HostileGossipDiagnostic` and\n`MAX_COORDINATED_DROP_TRACE_EVENTS`.\n- `tokio_socket::TokioUdpSocket` and everything else already had a\nsupported path.\n\nNo behavior changes.\n\n**Effect.**\n\n| | Before | After |\n| --- | --- | --- |\n| Public symbols (API census) | 2,627 | 1,986 |\n| Crate download (`.crate`) | 605,689 bytes | 605,680 bytes |\n| Unpacked | 2,588,056 bytes | 2,586,750 bytes |\n\n**CAP:** no distributed behavior touched. **Risk.** Code that imports\nthrough the hidden modules stops compiling; `docs/migration.md` lists\nthe replacements. **Rollback.** Revert.\n\n**Order.** #1190 and #1191 are merged; this is the last of the three.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (no behavior change; the API census gate covers the paths)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with no features and with\nCI's all-feature set)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** imports only. The checked-in API census\nrecords every removed and added path.\n\n**Manual testing performed:** `cargo nextest run` with\n`tokio,json,hot-join` (4,202 passed) and `cargo tfull` (4,201 passed),\ndoctests (169 passed), rustdoc and its link check, clippy with no\nfeatures and with CI's all-feature set, the script tests, and `cargo\ncheck` on the six crates outside the workspace. An independent reviewer\nfound that `trace-validation` did not compile, two doctests used the old\npath, and `try_encode` had lost its only path. All are fixed here.\n\n## Related Issues\n\nRelates to #1173 (A2 and B remain open).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T00:09:34Z",
          "tree_id": "246e438ed58c01cb51424c74c1e423f7ce0fc894",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/be3b12839b9f7312a13baa6fe540d13989a12023"
        },
        "date": 1798158206353,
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
            "value": 123,
            "range": "± 2",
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
            "value": 41,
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
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 190,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 280,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 277,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 351,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 526,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 154,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 185,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 335,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 423,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 481,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 596,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 776,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 351,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 432,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 612,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 775,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 116,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 158,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 439,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 735,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1044,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 783,
            "range": "± 53",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 782,
            "range": "± 145",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42879,
            "range": "± 315",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191516,
            "range": "± 1021",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35234,
            "range": "± 251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32303,
            "range": "± 168",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 180034,
            "range": "± 2017",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169538,
            "range": "± 1225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68784,
            "range": "± 408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 451149,
            "range": "± 3548",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 313945,
            "range": "± 2931",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1936022,
            "range": "± 57417",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64815,
            "range": "± 244",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67411,
            "range": "± 433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 119304,
            "range": "± 2389",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 226346,
            "range": "± 1289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83444,
            "range": "± 312",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 282729,
            "range": "± 1145",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303858,
            "range": "± 1979",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 312741,
            "range": "± 2387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 536019,
            "range": "± 3745",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1006439,
            "range": "± 20717",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 371924,
            "range": "± 2348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1225661,
            "range": "± 18619",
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
          "id": "06399e57250b64f23d2eebf52065ecacd4530bfa",
          "message": "fix(hot-join): refuse joins for a slot that shares its address (#1186) (#1193)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1186. **Merge order: first of three this session.**\n\nA hot-join request for a reserved slot whose address also holds another\nslot went wrong in three ways:\n\n- a live player at that address was disconnected (2 machines);\n- the whole mesh stopped until the serve timed out (3+ machines);\n- when the join completed, for example for one slot of a departed couch\nco-op peer, the match desynced.\n\nThe cause is shared. A joiner sends input for exactly one player, but an\nendpoint splits each packet over every slot it owns.\n\n**Can anyone use this layout legitimately? No.** It looks fine while\nexactly two frames are in flight, and desyncs otherwise. Evidence and\nthe full reasoning are on the issue.\n\n**Fix, in both places:**\n\n- `start_p2p_session` rejects a reserved slot that shares its address\nwith another remote player.\n- The host refuses such a request at runtime too, because the slots of a\ndropped couch co-op peer become reserved after the build. A live\nplayer's request is ignored. A joiner is turned away at once instead of\nwaiting forever.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\nThe builder now returns an error for a layout that could only desync.\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added** (each failed first on be3b1283, except the halted-host\ncases):\n\n- `a_join_request_from_a_live_player_opens_no_serve`: running and halted\nhost, 2 and 3+ machines. The halted cases already passed since #1182 and\nstay as controls.\n- `a_joiner_for_a_slot_that_shares_its_address_is_turned_away`: 2 and 3+\nmachines.\n- `a_reserved_slot_that_shares_its_address_is_rejected`: the builder,\nwith a spectator at the same address as the accepted control.\n\n**Checks:** 4,204 tests (`tfull`) and 4,189 (`tokio,json,hot-join`)\npass, as do doctests, rustdoc, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests and the full preflight. Six\nhand mutants of the new logic were all killed.\n\n**Risk:** a session built with the rejected layout now fails at start.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nFixes #1186\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:01:27Z",
          "tree_id": "b5497a7176567bbfb7d09ebd90641e128dbd4bd8",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/06399e57250b64f23d2eebf52065ecacd4530bfa"
        },
        "date": 1798164940649,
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
            "range": "± 1",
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
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 120,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 240,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 200,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 271,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 359,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 509,
            "range": "± 12",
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
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 183,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 256,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 307,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 386,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 584,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 770,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 309,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 414,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 599,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 764,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 461,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 735,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1018,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 749,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 781,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 353,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43341,
            "range": "± 380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193083,
            "range": "± 1379",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35192,
            "range": "± 370",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32284,
            "range": "± 171",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 178019,
            "range": "± 1216",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 170223,
            "range": "± 973",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67739,
            "range": "± 986",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 452050,
            "range": "± 4432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 313514,
            "range": "± 20077",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1933810,
            "range": "± 54406",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 65860,
            "range": "± 416",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69123,
            "range": "± 563",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121047,
            "range": "± 561",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 228771,
            "range": "± 1198",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 84858,
            "range": "± 358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 283039,
            "range": "± 1220",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 308177,
            "range": "± 2856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 314612,
            "range": "± 4108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 546047,
            "range": "± 5073",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1010212,
            "range": "± 4808",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 372941,
            "range": "± 1907",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1230256,
            "range": "± 4725",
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
          "id": "560a6ce0e2e633d07824954e1a9da092dc699570",
          "message": "refactor(api): name halt_and_disconnect and keep one form per method (#1173) (#1197)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nCloses #1173 (parts A2 and B). **Merge order: second of three this\nsession, after #1193.** Breaking, with no behavior change.\n\n| Before | After |\n| --- | --- |\n| `P2PSession::disconnect_player` | `halt_and_disconnect`, documented as\nending the session. `remove_player` stays the way to drop one player and\nkeep playing |\n| `to_json` (`Option`) and `try_to_json` (`Result`), same for `_pretty`\n| `to_json` and `to_json_pretty`, returning `Result` |\n| Two forms of each handle getter: `x()` and `x_iter()` | `x()`,\nreturning a `HandleVec` |\n| `add_local_player(usize)`, `add_remote_player(usize, addr)`,\n`add_reserved_player(addr, PlayerHandle)` | All take a `PlayerHandle`,\nand take it first |\n\n**Why the plain getters stay.** Outside `src`, our tests, examples and\ndocs call the plain form 20 times and the `_iter` form 3 times. The\nplain form also returns an owned list, so a loop over it can call\n`add_local_input`; an iterator borrows the session and cannot. It does\nnot allocate for up to eight handles, and `allocation_contract` now\nasserts that. The `_iter` forms on `PlayerRegistry` stay crate-private\nfor internal use.\n\n**One exception worth knowing:** `halt_and_disconnect` on a *spectator*\nhandle disconnects only that spectator, and the session keeps running,\nas before. The rustdoc and user guide now say so.\n\n`start_replay_session_with_validation` is unchanged.\n\nPublic symbols: 1,986 before, **1,948** after.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests changed:** call sites only, plus these.\n\n- Assertions that compared two forms of one method are gone with the\nsecond form. The values they checked are still asserted on the form that\nstays.\n- `allocation_contract`: the zero-allocation check of\n`local_player_handles_iter` moved to `local_player_handles` with eight\nplayers. The 16-player ceiling is unchanged.\n\n**Checks:** 4,204 tests (`tokio,json`) and 4,189 (`tokio,json,hot-join`)\npass, as do doctests, rustdoc, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests, the API census and the full\npreflight. There is no new logic, so no hand mutants.\n\n**Risk:** callers must rename; `docs/migration.md` has a table.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nCloses #1173\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:15:56Z",
          "tree_id": "5b2221c921c24741feeff16c1368f084ca59cead",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/560a6ce0e2e633d07824954e1a9da092dc699570"
        },
        "date": 1798165811469,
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
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 41,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 110,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 29,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 30,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 49,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 125,
            "range": "± 9",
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
            "value": 41,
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
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 121,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 4",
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
            "value": 272,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 357,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 497,
            "range": "± 9",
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
            "value": 152,
            "range": "± 3",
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
            "value": 255,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 303,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 412,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 571,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 318,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 435,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 595,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 775,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 435,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 718,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1005,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 742,
            "range": "± 74",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 751,
            "range": "± 62",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42936,
            "range": "± 344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191807,
            "range": "± 817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35336,
            "range": "± 245",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32794,
            "range": "± 184",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 177653,
            "range": "± 708",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168091,
            "range": "± 1643",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68431,
            "range": "± 300",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 450329,
            "range": "± 3242",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 311191,
            "range": "± 1557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1928568,
            "range": "± 51299",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64350,
            "range": "± 186",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67969,
            "range": "± 233",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121902,
            "range": "± 1557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 226691,
            "range": "± 953",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83544,
            "range": "± 1154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 279690,
            "range": "± 1163",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303929,
            "range": "± 2063",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 316169,
            "range": "± 2342",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 541900,
            "range": "± 2362",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 995458,
            "range": "± 7577",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 370775,
            "range": "± 4950",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1219356,
            "range": "± 6238",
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
          "id": "ff6ace3af147fafdb10fc3df9fb0ba0af36c94f2",
          "message": "docs(sessions): trim p2p_session and coordinated_drop comments (#593) (#1198)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nPart of #593. **Merge order: last of three this session, after #1197.**\nComments and docs only; no code changes.\n\nTrims `src/sessions/p2p_session.rs` and\n`src/sessions/p2p_session/coordinated_drop.rs`: history, repetition, and\nwhat the code already says. Safety arguments, invariants and the\ncontract of every public item stay. Two long arguments moved to\n`docs/specs/coordinated-removal.md`, which is not packaged.\n\n| Bytes | Before | After |\n| --- | --- | --- |\n| `.crate` | 605,130 | **591,430** (−2.3%) |\n| Unpacked | 2,575,649 | **2,532,489** (−1.7%) |\n| `coordinated_drop.rs` | 217,616 | 187,890 (−13.7%) |\n| `p2p_session.rs` | 211,665 | 198,348 (−6.3%) |\n\n`p2p_session.rs` shrank less because #1166 already trimmed it.\n\n**Wrong claims fixed.** Every kept claim was checked against the code.\nThe ones that matter to users:\n\n- `network_stats` said its checksum fields hold the last comparison.\nThey hold only reports still waiting to be compared, so they are often\n`None`, even after a mismatch. The rustdoc now says so and points to\n`sync_health`. The behavior itself is #1196.\n- `advance_frame` listed an error about a remote player's handle, which\nit cannot return, and left out the one for a missing local input.\n- `last_verified_frame` and `peer_metrics` promised slightly more than\nthe code does.\n\nAnother 19 were internal comments in `coordinated_drop.rs`, for example\non who may relay a prepare and what ends an attempt. One was in\n`src/sessions/coordinated_drop.rs`, and one in the spec.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n\n## Testing\n\n**No code changed.** With comments and doc comments removed, the token\nstreams before and after are identical: 17,700 tokens in\n`p2p_session.rs` and 21,293 in `coordinated_drop.rs`. A one-token\ncontrol change is detected in each. A fresh reviewer confirmed this with\na separate comment stripper.\n\n**Checks:** 4,204 and 4,189 tests pass, as do 165 doctests, rustdoc with\nwarnings denied, rustdoc links, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests and the full preflight. The\none compiled doc example in the trimmed text stays; some short examples\nmarked `ignore` are gone.\n\n**Risk:** a removed comment someone needed; it stays in git history.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nPart of #593. Found on the way: #1196.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:25:44Z",
          "tree_id": "e6478c3a4639962d74783db4d58bedeeaf6689bc",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ff6ace3af147fafdb10fc3df9fb0ba0af36c94f2"
        },
        "date": 1798166410314,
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
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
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
            "value": 20,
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
            "value": 33,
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
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 351,
            "range": "± 5",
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
            "value": 99,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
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
            "value": 244,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 484,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 226,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 307,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 436,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 563,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 608,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 864,
            "range": "± 49",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 618,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 634,
            "range": "± 17",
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
            "value": 35,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32113,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 148092,
            "range": "± 980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26393,
            "range": "± 138",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24680,
            "range": "± 130",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137020,
            "range": "± 622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 129563,
            "range": "± 303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 49608,
            "range": "± 367",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370499,
            "range": "± 900",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 238087,
            "range": "± 4491",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1615187,
            "range": "± 62696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 47818,
            "range": "± 172",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 49958,
            "range": "± 384",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 88797,
            "range": "± 418",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 167871,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 60597,
            "range": "± 322",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 209124,
            "range": "± 1403",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 231610,
            "range": "± 3948",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 248077,
            "range": "± 3065",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 427749,
            "range": "± 1741",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 789486,
            "range": "± 16565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 287756,
            "range": "± 2635",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 953744,
            "range": "± 6716",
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
          "id": "a01a4e4eef11dc5a21f552172d8e9cc795b9e35f",
          "message": "chore(deps): bump smallvec from 1.16.6 to 1.16.7 in /fuzz in the cargo-fuzz group (#1205)\n\nBumps the cargo-fuzz group in /fuzz with 1 update:\n[smallvec](https://github.com/smallvec/smallvec).\n\nUpdates `smallvec` from 1.16.6 to 1.16.7\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/smallvec/smallvec/releases\">smallvec's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.16.7</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>fix(v1): avoid &amp;mut [T] over moved-out slots and pointer\ninvalidation in DrainFilter::next by <a\nhref=\"https://github.com/rahulku\"><code>@​rahulku</code></a> in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/970\">smallvec/smallvec#970</a></li>\n<li>error instead of looping forever by <a\nhref=\"https://github.com/GauravPawar101\"><code>@​GauravPawar101</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/973\">smallvec/smallvec#973</a></li>\n<li>bincode: don't trust the length prefix when decoding SmallVec by <a\nhref=\"https://github.com/GauravPawar101\"><code>@​GauravPawar101</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/972\">smallvec/smallvec#972</a></li>\n<li>Fix advisory by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/979\">smallvec/smallvec#979</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a href=\"https://github.com/rahulku\"><code>@​rahulku</code></a> made\ntheir first contribution in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/970\">smallvec/smallvec#970</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7\">https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/e159bb3369c2271e2138d65bd805f6bf3c890af3\"><code>e159bb3</code></a>\nFix advisory (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/979\">#979</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/dd9694a119151dea34d515c4ffb84072398a1ddd\"><code>dd9694a</code></a>\nbincode: don't trust the length prefix when decoding SmallVec (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/972\">#972</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/a9e9e71d0d84af1fd784e7637472ea12ad982120\"><code>a9e9e71</code></a>\nerror instead of looping forever (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/973\">#973</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/3de9b2636614215f41f9a911f4fb4e110d01e0b8\"><code>3de9b26</code></a>\nfix(v1): avoid &amp;mut [T] over moved-out slots and pointer\ninvalidation in Drai...</li>\n<li>See full diff in <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\n[![Dependabot compatibility\nscore](https://dependabot-badges.githubapp.com/badges/compatibility_score?dependency-name=smallvec&package-manager=cargo&previous-version=1.16.6&new-version=1.16.7)](https://docs.github.com/en/github/managing-security-vulnerabilities/about-dependabot-security-updates#about-compatibility-scores)\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-25T03:58:06Z",
          "tree_id": "f129a6b1790b958d0af3490ad96061454fc8f84d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a01a4e4eef11dc5a21f552172d8e9cc795b9e35f"
        },
        "date": 1798171893906,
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
            "value": 75,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 96,
            "range": "± 4",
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
            "value": 26,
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
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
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
            "value": 107,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 109,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 175,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 235,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 78,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 138,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 175,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 202,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 235,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 293,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 207,
            "range": "± 39",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 289,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 382,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 371,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 633,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 964,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 15,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 424,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 427,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 67,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 215,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24469,
            "range": "± 263",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 111273,
            "range": "± 1358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 20118,
            "range": "± 851",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18371,
            "range": "± 445",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 101862,
            "range": "± 2117",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 93309,
            "range": "± 7016",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 36150,
            "range": "± 670",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 340528,
            "range": "± 6394",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 168487,
            "range": "± 5620",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1422694,
            "range": "± 86429",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 35261,
            "range": "± 2685",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 37370,
            "range": "± 509",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 64062,
            "range": "± 1241",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 122948,
            "range": "± 3441",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 43381,
            "range": "± 416",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 146002,
            "range": "± 1846",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 168636,
            "range": "± 1810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 170619,
            "range": "± 2929",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 302718,
            "range": "± 5364",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 563570,
            "range": "± 3970",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 210028,
            "range": "± 14630",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 674254,
            "range": "± 30400",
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
          "id": "7e2c972b8b4688a506660371bb9ab5a9e3dab720",
          "message": "fix(protocol): pace the sync retry on its own timer (#1194, #1199) (#1211)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (then #1196, then the #593 slice).\n\n**#1194.** An endpoint that is still synchronizing sent its next\n`SyncRequest` only after `sync_retry_interval` without sending\n*anything*. Checksum reports and replies to the peer's requests also\ncounted, so they postponed the retry of a lost request, forever at\n`DesyncDetection::On { interval: 1 }`. The retry now has its own timer.\n\n**#1199.** Tests for `SyncTestSession::local_player_handle`, and a doc\nexample that asserts `Some`. The acting-source condition in\n`coordinated_drop_accept_prepare_with_act` is gone: an active drop\nattempt can never meet an acting prepare. The argument is on #1199.\n\nCloses #1194\nCloses #1199\n\n## Evidence\n\n- **Red first:** with the old timer the joiner never gets in at interval\n1 (\"the host sent 1 in all\"), and no retry leaves while checksum reports\nare sent every 10 ms.\n- **No other timer has the fault.** Details, and why checksum reports to\nendpoints that are not running stay, are on #1194.\n- **Hand mutants:** 11 of 11 caught, over every changed function body.\n- **Full suites:** 4,208 tests (`ci-rust.yml` feature set) and 4,193\n(`hot-join`), 163 doctests, 3,669 script tests, clippy with no features\nand with the exact CI set, rustdoc links, preflight. Digests also pass\non i686.\n- **Nightly simulation filter, run locally:** all 8 seed shards and the\ntargeted probes pass. It caught one stale count that PR CI cannot see\n(H-POLLCAP).\n- **TLA+:** `CoordinatorFailover`, `CoordinatorFailoverCompeting` and\n`CoordinatedDropTraceContract` pass.\n- **Review:** a fresh-context reviewer tried to refute the reachability\nargument and could not. Its findings are fixed.\n\n## Risks\n\n- **More handshake traffic on slow links.** Sync requests per endpoint\ngo from 5 to 6 at 200 to 400 ms round trip, well under the default\nwarning at 10. Sessions start sooner: at 300 ms after 60 steps instead\nof 100.\n- **Many pinned simulation numbers moved**, because each seed's timing\nshifts:\n- The digests, the severe pacing row and `sweep-v3.json` are\nre-measured. The six 2-player sweep rows had drifted earlier and only\nnow got refreshed.\n- The announced-donor row and the lagging-freeze rows needed new seeds\nto reach the same code. Their assertions did not change.\n- The input-delay lag check compares the mean of 8 seeds instead of one\nseed, with the same 1% bound. One seed varies by a few percent either\nway.\n\n**Rollback:** revert the commit. No wire or API change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T04:43:47Z",
          "tree_id": "f373c37b3cde32383679eb6f8999bc39fbc153f9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7e2c972b8b4688a506660371bb9ab5a9e3dab720"
        },
        "date": 1798174726456,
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
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 133,
            "range": "± 2",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 91,
            "range": "± 1",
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
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 180,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 265,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 301,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 474,
            "range": "± 5",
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
            "value": 113,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 148,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 189,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 228,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 319,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 335,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 408,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 589,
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
            "value": 350,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 541,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 670,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 614,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1026,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1536,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 730,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 727,
            "range": "± 22",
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 311,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37750,
            "range": "± 375",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 164345,
            "range": "± 1482",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30680,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28261,
            "range": "± 136",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 150020,
            "range": "± 1123",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 139467,
            "range": "± 706",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 57109,
            "range": "± 829",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 243933,
            "range": "± 585",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 249962,
            "range": "± 1408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1057964,
            "range": "± 15693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 54604,
            "range": "± 191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 57968,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 103462,
            "range": "± 397",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 195608,
            "range": "± 968",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70784,
            "range": "± 344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 237428,
            "range": "± 1029",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 242703,
            "range": "± 582",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 260425,
            "range": "± 2583",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 465107,
            "range": "± 2622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 898804,
            "range": "± 4552",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 310700,
            "range": "± 2909",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1076359,
            "range": "± 8512",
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
          "id": "7fe561213623681a6d3e5cb833e71fc569286dd3",
          "message": "refactor(api): remove the NetworkStats checksum fields (#1196) (#1215)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three** (after #1211, before the #593 slice).\n\n**Breaking:** removes `last_compared_frame`, `local_checksum`,\n`remote_checksum` and `checksums_match` from `NetworkStats`. They were\nfilled only from reports still waiting for comparison, so they were\nempty right after one. The check that the user guide showed missed real\ndesyncs.\n\n**Adds** one gauge, `PeerMetrics::last_verified_frame`: the newest frame\nat which this peer's checksum matched ours. The operator chose it to\nclose the one gap found: with three or more players, nothing else said\nhow far one given peer is verified.\n\nCloses #1196\n\n## Evidence\n\n- **Red first** (numbers on #1196): in 271 checks after a real desync,\n`checksums_match` reported it 0 times and `sync_health` 271 times. That\nscenario is now `sync_health_reports_a_real_desync_on_every_check`.\n- **Coverage of the four fields:** `sync_health` and `DesyncDetected`\ngive the desync, its frame and both checksums. `Pending` and `InSync`\ngive the rest.\n- **Public symbols:** 1,948 before, 1,942 after (8 paths removed, 2\nadded).\n- **Hand mutants:** 8 of 8 caught. Two were missed at first, so there\nare new tests for a spectator's statistics and for every `NetworkStats`\nvalue.\n- **Full suites:** 4,207 tests (`tokio,json`, workspace) and 4,192 (with\n`hot-join`), 163 doctests, script tests, clippy with no features and\nwith the exact CI set, rustdoc links, census.\n- **Review:** a fresh-context reviewer found only wording to fix, which\nis done.\n\n## Risks\n\n- Code that reads these fields stops compiling. `docs/migration.md` maps\neach field, and the user guide now uses `sync_health`.\n- `last_verified_frame` never goes down. After a later drop rewrites\nconfirmed history, it can name a frame compared before the rewrite. Its\ndocs say so.\n\n**Rollback:** revert. No wire change.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T04:54:43Z",
          "tree_id": "589794b9fe28722b7882ec9acb5f3f4597133e4e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7fe561213623681a6d3e5cb833e71fc569286dd3"
        },
        "date": 1798175396929,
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
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 1",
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
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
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
            "value": 21,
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
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 67,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 183,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 223,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 353,
            "range": "± 3",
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
            "value": 118,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 135,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 245,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 269,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 362,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 492,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 224,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 334,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 476,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 597,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 379,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 617,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 847,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 614,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 616,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35695,
            "range": "± 152",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 165595,
            "range": "± 1333",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26306,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24545,
            "range": "± 303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137466,
            "range": "± 1425",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130621,
            "range": "± 1431",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50093,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 368970,
            "range": "± 1496",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 239490,
            "range": "± 456",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1599666,
            "range": "± 65015",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49647,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 53143,
            "range": "± 397",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 93489,
            "range": "± 2257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179122,
            "range": "± 985",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62453,
            "range": "± 514",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 214632,
            "range": "± 1649",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 241663,
            "range": "± 2075",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258973,
            "range": "± 1161",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 449255,
            "range": "± 1632",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 837259,
            "range": "± 3678",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 296585,
            "range": "± 1713",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 986422,
            "range": "± 6567",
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
          "id": "355ecfee5601a7f66af0b9a21e5fb1337ad7fc76",
          "message": "docs(sessions): trim builder and spectator session comments (#593) (#1216)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: last of three.** One more slice of #593: trims the\ncomments and docs in `src/sessions/builder.rs` and\n`src/sessions/p2p_spectator_session.rs`, with the method of #1198.\n\nIt removes history, repetition and what the code already says. Safety\narguments, invariants and the contract of every public item stay. Every\nclaim that stayed was checked against the code, and wrong ones are\ncorrected. Examples:\n\n- The LAN preset does not change the input delay.\n- Spectators need handles from `num_players` up.\n- A failover spectator's `network_stats` describes its first remaining\nhost.\n\nRelates to #593\n\n## Evidence\n\n- **No code changed.** The token streams without comments are identical\n(6,233 and 7,835 tokens; also in the two other Rust files touched). The\ncheck does flag a changed token.\n- **Size:**\n\n| | Before | After |\n| --- | --- | --- |\n| `.crate` | 590,633 bytes | 575,240 bytes (-2.6%) |\n| Unpacked | 2,528,647 bytes | 2,480,111 bytes (-1.9%) |\n\n- **Doc examples:** all 163 doctests pass, 42 ignored as before. No\nexample changed.\n- **Full suites:** 4,207 and 4,192 tests, script tests, clippy (no\nfeatures, and the exact CI set), rustdoc links, doc claims.\n- **Review:** a fresh-context reviewer compared the old text, the new\ntext and the code. It found three imprecise claims, one lost sentence\nand two stale references. The review bots found three more unclear\nsentences. All are fixed.\n\n**Risk:** a reader may miss a removed note; it stays in git history.\n**Rollback:** revert.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T05:18:04Z",
          "tree_id": "22c332dfdfdbf083bef9d8fa9b6549acb77a7c27",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/355ecfee5601a7f66af0b9a21e5fb1337ad7fc76"
        },
        "date": 1798176832934,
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
            "value": 38,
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
            "range": "± 1",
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
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 132,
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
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
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 163,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 249,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 306,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 467,
            "range": "± 7",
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
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 169,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 165,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 226,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 314,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 331,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 405,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 577,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 265,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 346,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 517,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 687,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 103,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 132,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 598,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1012,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1531,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 705,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 698,
            "range": "± 55",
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 307,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36323,
            "range": "± 595",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 159142,
            "range": "± 1143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29943,
            "range": "± 338",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 27692,
            "range": "± 358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 143964,
            "range": "± 2895",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 136119,
            "range": "± 1085",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 55823,
            "range": "± 296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 236935,
            "range": "± 1792",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 245619,
            "range": "± 1313",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1036569,
            "range": "± 14355",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 53784,
            "range": "± 430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 56708,
            "range": "± 449",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 99505,
            "range": "± 782",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 193870,
            "range": "± 1473",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70724,
            "range": "± 387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 237439,
            "range": "± 1348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 243541,
            "range": "± 1088",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258986,
            "range": "± 805",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 470419,
            "range": "± 3131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 887136,
            "range": "± 6251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 309235,
            "range": "± 2588",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1061059,
            "range": "± 10672",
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
          "id": "a8167c3425b631754d989e84248de90337883d67",
          "message": "fix(sessions): one input delay for all local players (#1200) (#1217)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (before protocol v6 for #1195, then a\n#593 slice).\n\n**Breaking:** `P2PSession::set_input_delay` and `input_delay` take no\nplayer handle. All local players of a session share one input delay, and\n`input_delay` returns the `usize` itself.\n\n**Why:** an `Input` packet has one frame number for all of its sender's\nplayers. Two local players with different delays made the peers play\ndifferent inputs, and the session desynced at frame 2. Now this setup\ncannot be written.\n\nCloses #1200\n\n## Evidence\n\n- **Red first:**\n`p2p_set_input_delay_with_two_local_players_stays_in_sync` failed on\nmain with `DesyncDetected { frame: 2, .. }`.\n- **Uses of a per-player delay** (builder, hot-join, mid-session\nchanges, tests, examples, bindings): no networked case needs different\ndelays. With them, only a session without remote players worked, and no\ndocument promised that. The migration guide says so.\n- **Public symbols:** 1,942 before, 1,942 after.\n- **Hand mutants:** 14 of 14 caught. One was missed at first (the frame\ncount in the \"pending output is full\" error), so that test now also\nstarts from a delay above zero.\n- **Full local checks:** workspace tests, `hot-join` tests, doctests,\nscript tests, clippy with no features and with the exact CI set, rustdoc\nlinks, census, model impact.\n- **Review:** a fresh-context reviewer found nothing blocking. Its four\nsmall documentation points are fixed.\n\n## Unchanged on purpose\n\nA mid-session *increase* with more than one local player is still\nrefused (`InputDelayMidSessionMultiLocalUnsupported`). With one shared\ndelay it could be allowed, but that is new behavior and needs its own\ndecision.\n\nTwo tests are removed because the new API cannot express them: one\npassed a remote player's handle, and one pinned that two local players\ncan have different delays.\n\n**Rollback:** revert. No wire change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T07:12:46Z",
          "tree_id": "8a76df1d4d498284cd39e6b0a6cc410aec8b4f12",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a8167c3425b631754d989e84248de90337883d67"
        },
        "date": 1798183749773,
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
            "value": 40,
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
            "range": "± 1",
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
            "value": 123,
            "range": "± 4",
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
            "value": 43,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 148,
            "range": "± 3",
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
            "value": 279,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 357,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 525,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 162,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 203,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 326,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 422,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 571,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 769,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 335,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 455,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 648,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 792,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 436,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 699,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1022,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 739,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 733,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 45,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42045,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 189225,
            "range": "± 2438",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 34705,
            "range": "± 801",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31956,
            "range": "± 104",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176766,
            "range": "± 2104",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 165338,
            "range": "± 450",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67957,
            "range": "± 3083",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 452654,
            "range": "± 4157",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 312028,
            "range": "± 1628",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1927825,
            "range": "± 53426",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64991,
            "range": "± 191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67661,
            "range": "± 365",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121288,
            "range": "± 728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227789,
            "range": "± 2339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82970,
            "range": "± 204",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 280349,
            "range": "± 820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303909,
            "range": "± 3421",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 319927,
            "range": "± 2282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 541846,
            "range": "± 3844",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1009340,
            "range": "± 7567",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 367474,
            "range": "± 2613",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1203760,
            "range": "± 9541",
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
          "id": "292ed7ee5b53bd1aa45c3b6c1338f2849b1a21cd",
          "message": "feat(protocol)!: compare player slots in the handshake, protocol v6 (#1195) (#1218)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three** (after #1217, before a #593 slice).\n\n**Breaking:** protocol v6. The handshake compares who plays which slot.\nv5 peers are rejected at the header check, so all peers must upgrade\ntogether.\n\n**Why:** an endpoint splits each `Input` packet over the slots it\nregistered for the sender. Peers that disagreed played wrong inputs,\noften without any report.\n\n**How:** both sync messages carry a slot claim: how many slots the\nsender plays, and a digest of those slots followed by the slots it\nregistered for the receiver. The receiver compares it with the same pair\nfrom its own registration. Because the digest covers both lists, **both\nends** always reach the same verdict, also when only one of them is\nwrong. That matters with three machines, where A swaps B and C and only\nA is wrong.\n\nThere is one new `IncompatibleSessionReason` variant, `PlayerSlots {\nours, theirs }`. There is no receiver-side check, as decided. Spectator\nlinks send zeros and compare nothing.\n\nCloses #1195\n\n## Hot-join: one wrong joiner must not shut out the next\n\nA refused handshake is final for an endpoint. For a slot that waits for\na hot-joiner that is wrong: one joiner with the wrong slot would have\nshut out every later one, which main does not do. My own first version\nhad this regression, and review found two more ways into it (another\njoiner that is itself still joining, and a late packet of the wrong\njoiner).\n\nNow an endpoint whose peer may be a joiner refuses each wrong message by\nitself and continues its handshake. That covers reserved slots, slots of\npeers that left, and a joiner's endpoints to every peer but its host.\nThe refusal event is still sent once per endpoint. This also applies to\nthe reasons that existed before, such as a different FPS.\n\n## Evidence\n\n- **Red first:** the four mismatched layouts in\n`tests/sessions/slot_mismatch.rs` failed on main. All are now refused by\nevery peer with `PlayerSlots`, and no game plays a frame. This holds on\na clean network and when packets are held or lost from the first one of\nthe handshake on.\n- **Honest sessions:** the control layouts, and the hot-join, rejoin,\ndrop and spectator suites pass.\n- **Wire:** new v6 golden file; v1 to v5 golden bytes are unchanged. The\nsync messages are 10 bytes longer.\n- **Public symbols:** 1,942 before, 1,950 after: the variant and its two\nfields (each also in the prelude), and two fields of a hidden trace\ntype.\n- **Full local checks:** workspace tests, `hot-join` tests, doctests,\nscript tests, clippy with no features and with the exact CI set, rustdoc\nlinks, census: all pass.\n- **Nightly wire probes** (the filter of `ci-simulation-nightly.yml`):\n13 of 13 pass.\n- **Hand mutants** of every changed function: all caught, except two\nthat change nothing: comparing only the digest (it already covers the\ncount), and `any` for `all` over an endpoint's reserved slots (the\nbuilder rejects mixed addresses).\n\n- **TLA+:** the four `SyncHandshakeV1` models pass.\n- **Review:** three reviews by fresh reviewers. One older problem they\nfound is not fixed here: a joiner that dies in the middle of its\nhandshake leaves the slot's endpoint locked (#1219).\n\n## Tests that changed\n\nTwo #1186 tests need a layout that the handshake now refuses, to reach\nthe session's own guard behind it. They now state matching slots with a\ntest-only helper. One of them also checks the new refusal.\n\n**Rollback:** revert before a release. After a release, going back needs\nanother protocol version.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `updated:\nhandshake_mismatch_reports_each_field_in_locked_precedence_order` — the\nmapped test now covers the slots, as the last field compared\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (the hand mutants include the order and both sides of the\ncomparison)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T09:05:52Z",
          "tree_id": "c706d7d74d7e1676347a709c7617971f965fde69",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/292ed7ee5b53bd1aa45c3b6c1338f2849b1a21cd"
        },
        "date": 1798190440425,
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
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 35,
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
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 67,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 353,
            "range": "± 12",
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
            "value": 114,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 245,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 484,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 225,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 305,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 436,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 539,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 613,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 879,
            "range": "± 36",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 611,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 601,
            "range": "± 8",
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
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33579,
            "range": "± 97",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 155404,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27614,
            "range": "± 524",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25759,
            "range": "± 200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 145508,
            "range": "± 647",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 135474,
            "range": "± 585",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 52364,
            "range": "± 236",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370014,
            "range": "± 2615",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 248224,
            "range": "± 895",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1590882,
            "range": "± 63371",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49697,
            "range": "± 134",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51743,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91607,
            "range": "± 712",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 176751,
            "range": "± 4820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62731,
            "range": "± 403",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 221499,
            "range": "± 17512",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 241592,
            "range": "± 949",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 251418,
            "range": "± 6173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 442140,
            "range": "± 25993",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 837960,
            "range": "± 15720",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 299178,
            "range": "± 1832",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 993770,
            "range": "± 8121",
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
          "id": "93f82d12e25e074fefd749526b498a2ccafdc937",
          "message": "docs(api): trim the comments of the crate root (#593) (#1220)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: last of three.** One more slice of #593: trims the\ncomments and docs in `src/lib.rs`, with the method of #1216.\n\nIt removes history, repetition and what the code already says. Errors,\nlimits, ordering rules and warnings of public items stay. Every changed\nsentence was checked against the code, and wrong ones are corrected.\nExamples:\n\n- `AdvanceFrame`: a player who left has `InputStatus::Disconnected`. The\ndocs named a `NULL_FRAME` marker that does not exist there.\n- `SessionState::Synchronizing`: a halted session also reports it, and\ndoes not advance again.\n- `PeerDropped`: a peer that closes the connection also causes it, not\nonly a timeout or a removal.\n- `InputDelayRecommendation`: the docs now say plainly that nothing in\nthis crate emits it.\n\nIt also corrects the `converge_frozen_era` comment in `convergence.rs`:\na freeze is never lowered below the follow before it, but it can be\nequal.\n\nRelates to #593\n\n## Evidence\n\n- **No code changed.** The token streams without comments are identical\n(6,890 and 4,443 tokens).\n- **Size:**\n\n| | Before | After |\n| --- | --- | --- |\n| `.crate` | 576,987 bytes | 569,506 bytes (-1.3%) |\n| Unpacked | 2,486,382 bytes | 2,460,232 bytes (-1.1%) |\n| Comment lines in `src/lib.rs` | 1,611 | 1,094 |\n\n- **Full suites:** workspace and `hot-join` tests, doctests, script\ntests, clippy (no features, and the exact CI set), rustdoc links, public\nAPI census: all pass. No doc example changed.\n- **Review:** a fresh-context reviewer compared the text with the code\nand found eight inexact sentences. All are fixed.\n\n**Risk:** a reader may miss a removed note; it stays in git history.\n**Rollback:** revert.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T09:16:57Z",
          "tree_id": "04b8820352c11cb6e7ded641f38ba5fd9291949f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/93f82d12e25e074fefd749526b498a2ccafdc937"
        },
        "date": 1798191089596,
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
            "value": 23,
            "range": "± 1",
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
            "value": 124,
            "range": "± 3",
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
            "value": 41,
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
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 119,
            "range": "± 2",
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
            "value": 198,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 270,
            "range": "± 5",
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
            "value": 372,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 506,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 140,
            "range": "± 2",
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
            "value": 181,
            "range": "± 3",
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
            "value": 328,
            "range": "± 4",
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
            "value": 475,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 586,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 749,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 309,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 424,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 600,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 763,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 489,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 744,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1055,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 785,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 748,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42076,
            "range": "± 265",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190507,
            "range": "± 915",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 34851,
            "range": "± 100",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31975,
            "range": "± 377",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176176,
            "range": "± 721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168675,
            "range": "± 1749",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67044,
            "range": "± 388",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 451570,
            "range": "± 3437",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 308957,
            "range": "± 1433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1923049,
            "range": "± 53664",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64926,
            "range": "± 728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69369,
            "range": "± 295",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121693,
            "range": "± 678",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 229711,
            "range": "± 1264",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82361,
            "range": "± 1137",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 277888,
            "range": "± 1392",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 305927,
            "range": "± 6064",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 317683,
            "range": "± 1421",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 551959,
            "range": "± 48872",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1022128,
            "range": "± 6212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 375395,
            "range": "± 1288",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1217458,
            "range": "± 47063",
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
          "id": "c2fa42ca6175214edcdafbf61c3ce2ef7674d0c9",
          "message": "fix(sessions): keep the origin of a re-queued timeout removal (#1221) (#1224)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (next: #1223, then a #593 slice).\n\nA timeout removal that lost its attempt to another removal was queued\nagain without its origin. It then counted as an explicit request and\nskipped the survivor-majority check. If the other removal had shrunk the\nsession to two machines, one of them removed the other alone, although\nthat peer was alive and connected. Both could then play on with\ndifferent histories.\n\n**Reproduced.** Three real sessions on `ContinueWithout`, no hot-join: A\ntimes out on B, B's removal of C supersedes A's attempt, the link\nrecovers, C is removed, and A then certifies B's removal alone. Before\nthe fix the new test fails with\n\n```text\nassertion `left == right` failed: A must not certify B's removal alone after its own timeout\n  left: [PlayerHandle(2), PlayerHandle(1)]\n right: [PlayerHandle(2)]\n```\n\n**Fix.** Each recorded local request now has its origin, and all three\nrequeue branches use one helper that keeps it. Only an explicit request\n(`remove_player`, or a goodbye that the session handled) makes a removal\nexplicit. In the case above, A now fails closed, as it does for any\ntimeout in a two-machine session.\n\nIf an endpoint plays several slots, a request for any of them counts,\nalso one made after the removal was queued again. A reviewer found that\ncase in the first version of this fix.\n\n**Behavior to know:** a goodbye that arrives after the same peer already\ntimed out changes nothing, because the endpoint reports only the first\nof the two. Such a removal now fails closed in a two-machine session. It\ndid so before too, unless it had been queued again.\n\nFixes #1221\n\n## CAP posture\n\nUnchanged: membership is PC/EC and fails closed. This closes a path\naround the rule. `docs/specs/consensus-posture.md` and\n`docs/reconnect-playbook.md` now say what happens to a removal that is\nqueued again.\n\n## Risks and rollback\n\nA session that used to go on alone after this sequence now stops. That\nis the documented rule. No wire or API change. Rollback: revert this\ncommit.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`rebased_timeout_does_not_become_lone_explicit_drop_after_epoch_shrink`:\nthe three-session test from the issue.\n- The existing tests of the three requeue branches now check the origin,\nwith a new automatic case.\n- `a_rebased_removal_in_a_two_member_session_needs_an_explicit_request`:\nexplicit still succeeds with two members, automatic fails closed.\n- Hand mutants: 14 faults in the new code, each caught by a test.\n- Repeated requests (also for a join coordinator after the snapshot),\nendpoints with several slots, and a joiner before its snapshot.\n\nRun locally on `72e91839`: `cargo tfull`, the `hot-join` suite,\ndoctests, Clippy with no features and with the full set, rustdoc, script\ntests, and `agent-preflight.py --full`. The real-UDP peer tests ran too.\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:23:31Z",
          "tree_id": "2bf480b22fefd4e98485eea5bfdfe486ceed8458",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c2fa42ca6175214edcdafbf61c3ce2ef7674d0c9"
        },
        "date": 1798220224419,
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
            "value": 33,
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
            "value": 39,
            "range": "± 1",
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
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 34,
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
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 176,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 162,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 241,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 367,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 96,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 260,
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
            "value": 370,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 503,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 306,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 570,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 123,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 383,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 604,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 929,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 594,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 593,
            "range": "± 13",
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
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 297,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33698,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 157255,
            "range": "± 688",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27651,
            "range": "± 261",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25708,
            "range": "± 190",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 145249,
            "range": "± 1254",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 137754,
            "range": "± 1654",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51945,
            "range": "± 276",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371771,
            "range": "± 772",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 250361,
            "range": "± 2051",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1612351,
            "range": "± 85870",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 50589,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 52580,
            "range": "± 148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 92931,
            "range": "± 476",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179103,
            "range": "± 813",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 63108,
            "range": "± 480",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 219475,
            "range": "± 1817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 246288,
            "range": "± 1590",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258484,
            "range": "± 1514",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 449519,
            "range": "± 1813",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 839617,
            "range": "± 4669",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 301608,
            "range": "± 2289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1005725,
            "range": "± 4517",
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
          "id": "7449bce13be77ae94fcda5ca1e8fc104b5d09d0b",
          "message": "refactor(api)!: remove InputDelayRecommendation (#1223) (#1225)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three.** #1224 is merged. Next: a #593 slice.\n\nRemoves `FortressEvent::InputDelayRecommendation` and\n`EventKind::InputDelayRecommendation`. Nothing in the crate ever sent\nthis event, yet every exhaustive `match` on `FortressEvent` needed an\narm for it.\n\nChecked before the change: in `src`, the event is only declared,\nclassified, formatted and matched. Only tests constructed it.\n\n- `EventKind::COUNT` goes from 13 to 12, or from 15 to 14 with\n`hot-join`. The JSON of event counts loses its\n`input_delay_recommendation` key.\n- Tests that used the event as filler now use `WaitRecommendation`,\nwhich has the same priority.\n- The public API census goes from 1,950 to 1,940 symbols.\n- Two changelog entries about hidden modules (#1173) are now one, to\nstay within the limit of 24. No module is lost from the list.\n\nThere is no deprecation and no replacement, as approved in the issue.\nInput delay behaves as before.\n\nCloses #1223\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nCode that names the event no longer compiles. The fix is to delete the\nmatch arm; `docs/migration.md` says so. Rollback: revert this commit.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] ♻️ Refactoring (no functional changes)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:** no new test, because this only removes an API.\nThe existing `EventKind` tests check the new count and indexes with and\nwithout `hot-join`.\n\nRun locally on this commit: `cargo tfull`, the `hot-join` suite,\ndoctests, Clippy with no features and with the full set, rustdoc, script\ntests, the API census, and `agent-preflight.py --full`.\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:34:58Z",
          "tree_id": "87e628ff8d7c7d90337d2173735326a832425535",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7449bce13be77ae94fcda5ca1e8fc104b5d09d0b"
        },
        "date": 1798220979618,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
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
            "value": 112,
            "range": "± 2",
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 33,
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
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 95,
            "range": "± 1",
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
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 224,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 3",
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
            "value": 96,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 251,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 340,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 489,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 229,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 310,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 446,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 557,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 598,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 880,
            "range": "± 11",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 616,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 617,
            "range": "± 13",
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33706,
            "range": "± 146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 156226,
            "range": "± 666",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27567,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25688,
            "range": "± 58",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 143630,
            "range": "± 472",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 136594,
            "range": "± 311",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51916,
            "range": "± 173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370546,
            "range": "± 924",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 248323,
            "range": "± 1474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1598967,
            "range": "± 65365",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 50574,
            "range": "± 224",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 53037,
            "range": "± 273",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 94181,
            "range": "± 784",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179877,
            "range": "± 1892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 64464,
            "range": "± 622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 221943,
            "range": "± 2844",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 245265,
            "range": "± 1721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 257473,
            "range": "± 1692",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 450407,
            "range": "± 2776",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 840927,
            "range": "± 8128",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 301611,
            "range": "± 2759",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1009201,
            "range": "± 13918",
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
          "id": "5883de00610e3fd9e3322e6bf1c48364db4b035c",
          "message": "docs(sessions): trim the comments of config.rs (#593) (#1226)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: third of three.** #1224 and #1225 are merged.\n\nOne comment-trim slice for #593: `src/sessions/config.rs`. Comments and\ndocs only.\n\n| | Before | After |\n| --- | ---: | ---: |\n| Lines of `config.rs` | 1,658 | 1,221 |\n| Comment lines | 932 | 496 |\n| `.crate` (bytes) | 570,001 | 563,905 |\n| Unpacked (bytes) | 2,461,692 | 2,440,594 |\n\n\"Before\" is the commit of #1225.\n\n**Proof that no code changed:** a lexer that drops comments gives the\nsame 3,515 tokens for both versions of the file.\n\nEach claim that stays was checked against the code. These were wrong or\nout of date, and are corrected or gone:\n\n- `pending_output_limit` was described as a warning level. A peer that\nreaches it is disconnected.\n- `queue_length` \"should be a power of 2\" for speed. The length is a\nruntime value, so this gains nothing.\n- `max_frames_behind` counted from the host's current frame. It counts\nfrom the newest frame that `stream_delay` allows.\n- `sync_retry_warning_threshold` did not say that successful requests\ncount too.\n- `DisconnectBehavior` was said to cover only timeouts. It also decides\nwhat a goodbye does.\n- Two file paths named files that have moved.\n\nNew: `SaveMode` says that lockstep saves nothing for rollback in either\nmode.\n\nNo behavior bug was found in the code.\n\nPart of #593, which stays open.\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nNone at runtime. Rollback: revert this commit.\n\n## Type of Change\n\n- [x] 📝 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n\n## Testing\n\n**Tests added/modified:** none, because no code changed.\n\nRun locally on this commit: doctests, rustdoc with warnings as errors,\nthe rustdoc link check, `cargo tfull`, the `hot-join` suite, Clippy,\nscript tests, and `agent-preflight.py --full`.\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:56:46Z",
          "tree_id": "a76350c05387baad24aaa14054fa3a96ba486aa6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5883de00610e3fd9e3322e6bf1c48364db4b035c"
        },
        "date": 1798222193793,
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
            "range": "± 1",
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
            "value": 76,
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 100,
            "range": "± 7",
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
            "range": "± 1",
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
            "value": 14,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 34,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 51,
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
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 112,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 109,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 204,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 79,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 177,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 195,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 230,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 291,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 160,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 210,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 288,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 362,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 86,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 373,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 620,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 959,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 14,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 444,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 442,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 220,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24753,
            "range": "± 4510",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 110052,
            "range": "± 1320",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 19798,
            "range": "± 783",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18403,
            "range": "± 307",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 99990,
            "range": "± 3200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 100448,
            "range": "± 2089",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 37604,
            "range": "± 710",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 329674,
            "range": "± 18422",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 170688,
            "range": "± 986",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1467807,
            "range": "± 42148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 35861,
            "range": "± 660",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 36372,
            "range": "± 746",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 64700,
            "range": "± 3503",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 125220,
            "range": "± 4432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 45611,
            "range": "± 4500",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 151102,
            "range": "± 952",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 171004,
            "range": "± 2754",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 179871,
            "range": "± 2353",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 308545,
            "range": "± 4351",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 597276,
            "range": "± 4040",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 214274,
            "range": "± 4398",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 695925,
            "range": "± 82029",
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
          "id": "7867dc6d23c544fb919e8602cef1a61e3951e9d7",
          "message": "fix(protocol): let go of a joiner that dies in the middle of its handshake (#1219) (#1230)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (next: #1201, then #1214).\n\nThe first good sync reply locks a reserved slot's endpoint to the\njoiner's connection ID. If the joiner died before the handshake\nfinished, nothing released that lock: the endpoint was not running yet,\nso it never reported a disconnect. Every later joiner was refused until\nthe host session ended.\n\n**Reproduced** with two real sessions. The joiner stops after the host\nhas counted one of its replies, and a new session starts at the same\naddress:\n\n```text\nafter 1 roundtrips with a dead joiner, a fresh one must join: joined false, HotJoining\n```\n\n**Fix.** While an endpoint waits for a joiner and is locked to one that\nhas not finished the handshake, it starts the handshake again once that\njoiner has been silent for the disconnect timeout (2 s by default), or\nfor four sync retry intervals if that is longer. It forgets the old\nconnection ID, the completed roundtrips and the open requests.\n\nA joiner can also say goodbye during the handshake and still finish it.\nThe endpoint then never reported its silence later, so a host that polls\nwithout advancing kept the slot closed. It now forgets such a goodbye\nwhen the handshake completes.\n\n**A live joiner is not let go:**\n\n- Any packet from it counts, also one the endpoint drops because its own\nside is not finished.\n- The four retry intervals cover a disconnect timeout shorter than the\npace of the handshake.\n- The endpoint keeps its own connection ID, so a joiner that only\nstalled can still finish.\n\nThe same endpoints are used by a mesh joiner towards its other peers,\nand after a drop, so both are covered.\n\nFixes #1219\n\n## CAP posture\n\nUnchanged. This is the handshake before a join; membership still needs\nits certificate.\n\n## Risks and rollback\n\nA replacement joiner waits until the old one has been silent for the\ntimeout. A joiner that polls slower than the four retry intervals (every\n900 ms with a 500 ms disconnect timeout, for example) no longer finishes\nits handshake. In the review's runs such a joiner did not complete its\njoin before this change either. No wire or API change. Rollback: revert\nthis commit.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:**\n\n- `a_joiner_that_goes_silent_mid_handshake_leaves_the_slot_joinable`:\ntwo sessions, 0 to 4 roundtrips done, then a new joiner later, a new\njoiner at once, or the same joiner after a stall.\n- Six protocol tests: a joiner that finishes after its goodbye, the\nexact timeout, what is reset, signs of life, a short disconnect timeout,\na peer that is no joiner, and an empty slot that asks only once per\nretry interval.\n- 16 hand mutants: 14 caught. One missed mutant also counts signs of\nlife in states where the new code does not read them. The other also\nforgets the goodbye for peers that are no joiners.\n\nRun locally: `cargo tfull` (with the real-UDP peer tests), the\n`hot-join` suite, doctests, Clippy with no features and with the full\nset, rustdoc, script tests, and `agent-preflight.py --full`.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T19:22:48Z",
          "tree_id": "0f7b2edf8019f53f96c743ea7bf397e2755b9089",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7867dc6d23c544fb919e8602cef1a61e3951e9d7"
        },
        "date": 1798227454762,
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
            "value": 30,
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
            "value": 42,
            "range": "± 0",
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 50,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 137,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 26,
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
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 70,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 89,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 232,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 193,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 294,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 440,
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
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 155,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 187,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 247,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 314,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 539,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 673,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 814,
            "range": "± 3",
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
            "value": 396,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 573,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 729,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 159,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 477,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 763,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1104,
            "range": "± 18",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 743,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 751,
            "range": "± 13",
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
            "value": 46,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 378,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42876,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 198747,
            "range": "± 2683",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 36288,
            "range": "± 274",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 33774,
            "range": "± 175",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 189679,
            "range": "± 811",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 179067,
            "range": "± 890",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 66567,
            "range": "± 418",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 479994,
            "range": "± 4453",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 315303,
            "range": "± 1207",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2065507,
            "range": "± 66940",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 62756,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 66015,
            "range": "± 482",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 117500,
            "range": "± 712",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 225835,
            "range": "± 731",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 78785,
            "range": "± 334",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 271880,
            "range": "± 892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 311088,
            "range": "± 1430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 330648,
            "range": "± 2841",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 572143,
            "range": "± 46019",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1074153,
            "range": "± 3085",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 379754,
            "range": "± 1817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1270835,
            "range": "± 5560",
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
          "id": "cdc18b94574e1aa5f03d7cf883e9084e77aedfc9",
          "message": "fix(spectator): play from the first synchronized host (#1201) (#1235)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three** (after #1230, before #1234).\n\nA failover spectator followed the first host that it did not know to be\ngone. A first host that never answered was not known to be gone either.\nSo nothing played, and the healthy hosts were dropped once they ran a\nbuffer ahead.\n\n**Fix** (option 1 of the issue): the spectator follows the first\n*synchronized* host.\n\n- A host that is not synchronized supplies no frames and does not count\nas a survivor when others leave.\n- If it synchronizes later, playback moves back to it. Its inputs are\ncompared with the frames already played, and a difference is reported as\na divergence.\n- If no host in the list is synchronized, the old rule applies, so hosts\nthat leave together are still compared.\n\nTwo sessions play, a third spectates both, and the first host's sync\nreplies are lost until a given step (1,000 steps in total):\n\n| First replies arrive at step | Frames played before | Frames played\nnow |\n| --- | --- | --- |\n| 100 | 0 | 992 |\n| 200 | 0 | 992 |\n| 600 (that host has given up by then) | 0 | 993 |\n\nFixes #1201\n\n## CAP posture\n\nUnchanged for the players. The spectator plays earlier, so it can now\nplay frames from a later host before it can compare them with the first\none. That is the trade-off approved on the issue.\n\n## Risks and rollback\n\n- **Not covered, #1231:** a first host that has already closed the\nspectator's link still answers for 5 seconds. If it is heard only then,\nthe stream still ends early.\n- **Not covered, #1232:** if a player drops and comes back just before\nthe first host synchronizes, that player can stay frozen.\n- If the first host starts its match late, playback follows it again as\nsoon as it synchronizes.\n\nIn all three cases the old rule played nothing until then. No API or\nwire change. Rollback: revert this pull request.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 📝 Documentation update\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes.\n`SpectatorFailover.tla` is still widened: any live host may supply a\nframe. TLC finds no error in 142,197 distinct states, and without the\nwitness rule it still finds the false reactivation.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n- Two tests with full sessions: a first host that is heard late or\nnever, and a late first host with other inputs.\n- Two unit tests: the healthy host plays on, and hosts that leave\ntogether are still compared.\n- Four existing tests now mark their silent first host as synchronized,\nwhich is the case they describe.\n- All four new tests fail with the old rule. Five hand mutants of the\nnew code are all caught.\n\nRun locally: `cargo tfull` (with the real-UDP peer tests), the\n`hot-join` suite, doctests, Clippy with no features and with the full\nset, rustdoc, script tests, and `agent-preflight.py --full`.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T19:33:50Z",
          "tree_id": "4ae2febe08c0b34132d949c9f1ccd535d9f305aa",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cdc18b94574e1aa5f03d7cf883e9084e77aedfc9"
        },
        "date": 1798228071748,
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
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 26,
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
            "value": 91,
            "range": "± 1",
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 27,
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
            "value": 123,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 130,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 165,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 249,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 391,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 89,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 110,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 131,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 158,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 211,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 267,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 292,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 389,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 516,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 236,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 321,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 474,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 608,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 100,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 136,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 413,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 673,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 995,
            "range": "± 27",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 683,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 682,
            "range": "± 22",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 310,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35738,
            "range": "± 690",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 163564,
            "range": "± 3120",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28914,
            "range": "± 614",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 27451,
            "range": "± 439",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 157543,
            "range": "± 3823",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 151000,
            "range": "± 2412",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 56515,
            "range": "± 884",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 405458,
            "range": "± 20281",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 277517,
            "range": "± 3683",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1716877,
            "range": "± 76960",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 52818,
            "range": "± 1104",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 54285,
            "range": "± 962",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 97802,
            "range": "± 2322",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 188611,
            "range": "± 3173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 66574,
            "range": "± 1025",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 232914,
            "range": "± 3637",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 257881,
            "range": "± 3677",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 275854,
            "range": "± 6183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 484697,
            "range": "± 19894",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 888110,
            "range": "± 9742",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 315304,
            "range": "± 6562",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1044112,
            "range": "± 17914",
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
          "id": "9a4155b2c9a4e91e083893e334d85ebee25bcf51",
          "message": "fix(api): reject setups and seeks that cannot play (#1202, #1203) (#1236)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of two**, before the #593 slice. #1202 and #1203\nshare this pull request with the operator's approval (2026-12-25).\n\nThree calls succeeded although the session could never play afterwards.\nEach now returns an error at the call and changes nothing.\n\n| Call | Now rejected | Error |\n| --- | --- | --- |\n| `with_num_players(n)` | A player or spectator registered before does\nnot fit `n`. A spectator could end up in a player slot, and a player\nbeyond the last slot. | The same `Invalid…Handle` kinds as `add_player`\n|\n| `start_hot_join_session(socket, host_addr)` | No remote player is\nregistered at `host_addr`. A spectator's address does not count. |\n`NotSupported` |\n| `seek_to_frame(f)` | The state is saved, but the inputs of the next\nframe have left the buffer. | `InvalidFrameStructured` with\n`MissingState` |\n| `seek_to_frame(f)` | The hosts have diverged, so no frame can play any\nmore. | `SpectatorDivergence` |\n| `seek_to_frame(f)` | `catchup_speed` is 0, a host is connected and `f`\nis more than `max_frames_behind` behind, so every later advance would\nreturn no requests. | `SpectatorTooFarBehind` |\n\n- **Why `MissingState`** and not `SpectatorTooFarBehind` for inputs that\nleft the buffer: `seek_to_frame` already returns it for a frame that\nleft the buffer, and the answer is the same, a later frame. The guide's\nadvice for `SpectatorTooFarBehind` is to reconnect, which this session\ndoes not need.\n- **The first check is in `with_num_players`**, not at the start as\n#1203 suggests. The player count changes only there, so a wrong setup\ncan no longer exist.\n- **Not covered:** inputs that arrive after a seek to the oldest\nplayable frame can still overwrite the next one. The documentation says\nso.\n\nNo new public types. The changelog was at its limit of 24 entries, so\ntwo related entries are merged into one.\n\nFixes #1202\nFixes #1203\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nAn application that raised or lowered the player count after registering\nplayers, and got away with it, now gets an error. Rollback: revert this\npull request.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n- Three tests written before the fix, and each failed for the reason in\nits issue. The seek test runs full sessions with a buffer of 20 and a\ndelay of 5: seeks of 1 to 15 frames play on, 16 to 20 return the error,\nand playback then goes on as before.\n- Review found the `catchup_speed` 0 case; its test also failed first.\nSeeks of 11 to 15 frames return the error, and work again once the host\nhas left. `advance_frame` and the seek share one helper for the\ndecision.\n- One more test covers the seek after a divergence. It fails without\nthat check.\n- 8 hand mutants of the checks in the first commit, all caught.\n\nRun locally on the last commit: the `hot-join` suite (4,231 tests),\nClippy with no features and with the full CI set, the rustdoc link\ncheck, the API census and `agent-preflight.py --full`. On the first\ncommit also: `cargo tfull` (4,245 tests, with the real-UDP peers), all\ndoctests, and all script tests (3,673).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T20:33:03Z",
          "tree_id": "a5fabf468b4c87106db74ec852f92a5076ebf1f6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/9a4155b2c9a4e91e083893e334d85ebee25bcf51"
        },
        "date": 1798231604269,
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
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 3",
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
            "value": 20,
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 67,
            "range": "± 1",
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
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 205,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 151,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 383,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 86,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 99,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 157,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 269,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 366,
            "range": "± 76",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 500,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 258,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 317,
            "range": "± 2",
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
            "value": 569,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 380,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 603,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 886,
            "range": "± 20",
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
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 614,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 608,
            "range": "± 70",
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33294,
            "range": "± 217",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 155137,
            "range": "± 679",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26977,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25167,
            "range": "± 985",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 141567,
            "range": "± 2151",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 134666,
            "range": "± 5394",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50535,
            "range": "± 206",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 373219,
            "range": "± 701",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 246340,
            "range": "± 1268",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1624867,
            "range": "± 64930",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48476,
            "range": "± 156",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 50919,
            "range": "± 225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91406,
            "range": "± 422",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 175769,
            "range": "± 926",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62006,
            "range": "± 2621",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 217058,
            "range": "± 1679",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 238374,
            "range": "± 1339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 253707,
            "range": "± 1706",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 443835,
            "range": "± 10829",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 840268,
            "range": "± 11024",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 298344,
            "range": "± 1641",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 994472,
            "range": "± 6853",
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
          "id": "ad4980142de0e927278d4e4534ca57355e5636ec",
          "message": "docs(sessions): trim the comments of p2p_session.rs (#593) (#1237)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of two**, after #1236.\n\nOne comment-trim slice for #593: `src/sessions/p2p_session.rs`. Comments\nand docs only.\n\n| | Before | After |\n| --- | ---: | ---: |\n| Lines of `p2p_session.rs` | 4,086 | 3,983 |\n| Comment lines | 1,151 | 1,048 |\n| `.crate` (bytes) | 564,645 | 562,645 |\n| Unpacked (bytes) | 2,504,704 | 2,498,048 |\n\n\"Before\" is the commit of #1234. The saving is small because #1198\nalready trimmed this file.\n\n**Proof that no code changed:** a lexer that drops comments gives the\nsame 17,362 tokens for both versions of the file.\n\nWhat went:\n\n- Comments that repeat the name or the type of what they describe,\nincluding those on private `mod` lines, whose files have their own docs.\n- Details of the hot-join lifecycle that\n`docs/specs/hot-join-lifecycle.md` explains. The reason for each rule\nand the link stay.\n- Text that public docs said twice: `remove_player` repeated the rules\nof `DisconnectBehavior` and of `halt_and_disconnect`.\n\nOne correction: the ack-resend default applies to a 2-peer joiner only,\nand its comment now says so. No behavior bug was found in the code.\n\nPart of #593, which stays open.\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nNone at runtime. Rollback: revert this commit.\n\n## Type of Change\n\n- [x] 📝 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n\n## Testing\n\n**Tests added/modified:** none, because no code changed.\n\nRun locally on this commit: rustdoc with warnings as errors (also for\nprivate items), the rustdoc link check, Clippy with no features and with\nthe full CI set, the docs contract tests, the API census, and\n`agent-preflight.py --full`.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T20:37:26Z",
          "tree_id": "9c44d4d577928fd291ac178ca51b7503e6862df8",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ad4980142de0e927278d4e4534ca57355e5636ec"
        },
        "date": 1798231974416,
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
            "value": 23,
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
            "value": 41,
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
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 278,
            "range": "± 2",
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
            "value": 358,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 526,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 161,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 151,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 200,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 327,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 411,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 578,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 750,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 315,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 425,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 598,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 763,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 111,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 161,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 460,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 756,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1059,
            "range": "± 20",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 747,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 750,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42740,
            "range": "± 131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191445,
            "range": "± 830",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35087,
            "range": "± 208",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32083,
            "range": "± 131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176322,
            "range": "± 729",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 167277,
            "range": "± 14261",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67325,
            "range": "± 341",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 454091,
            "range": "± 4009",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 313159,
            "range": "± 1205",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1938678,
            "range": "± 56159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64938,
            "range": "± 191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 68950,
            "range": "± 420",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 120229,
            "range": "± 1474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227695,
            "range": "± 929",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82499,
            "range": "± 227",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 277976,
            "range": "± 2890",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 305534,
            "range": "± 1032",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 317799,
            "range": "± 2054",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 550478,
            "range": "± 2240",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1014135,
            "range": "± 5150",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 370505,
            "range": "± 2394",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1210481,
            "range": "± 16877",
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
          "id": "6f6051656a632c81253970eabf6310243a1946ed",
          "message": "fix(protocol): a closed spectator link no longer answers sync requests (#1231) (#1242)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1231. The operator approved this narrower version on the issue.\n\n**Bug.** A host closes a spectator's link when the spectator\nacknowledges nothing for too long. For 5 s the closed link still\nanswered sync requests, so a slow spectator could synchronize with a\nhost that sends no more inputs. Playback waited for that host, the\nhealthy host was dropped, and the stream ended.\n\n**Fix.** On a spectator link, a closed endpoint no longer answers sync\nrequests. The spectator then treats it like a dead host, which #1201\nalready handles. Player links keep answering, because a player removed\nin the middle of its handshake learns from those answers that it was\nremoved.\n\n**Cost.** A spectator that a host removes before hearing a single reply\nnow waits for `SyncTimeout` instead of synchronizing and then hearing\n`Disconnected`. This is from reading the code, not measured.\n\n**Tests**\n\n- `a_first_host_that_already_closed_the_link_does_not_end_the_stream`\nfails without the fix.\n- `a_player_removed_before_it_synchronized_reports_disconnected` passes\nbefore and after. It fails if player links stop answering too; nothing\ncovered that.\n- 4,198 tests pass with `hot-join`. Clippy (no features and the full CI\nset), preflight `--full` and the API census pass. The real-UDP tests\nwere not run locally.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T21:20:42Z",
          "tree_id": "1d022ff3422fe905cff26b68e73e45627a4eb693",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6f6051656a632c81253970eabf6310243a1946ed"
        },
        "date": 1798234429157,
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
            "value": 20,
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
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 93,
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 134,
            "range": "± 7",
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
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 18,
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 51,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 70,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 136,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 198,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 258,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 76,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 154,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 220,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 248,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 300,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 370,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 208,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 256,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 406,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 465,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 76,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 493,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 788,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1135,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 16,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 543,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 545,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 14,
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
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 273,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 29975,
            "range": "± 313",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 137751,
            "range": "± 1698",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 24503,
            "range": "± 419",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 22755,
            "range": "± 1317",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 130146,
            "range": "± 1352",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 122168,
            "range": "± 2198",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 45650,
            "range": "± 743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 415663,
            "range": "± 5993",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 214403,
            "range": "± 2621",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1804942,
            "range": "± 91248",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 42676,
            "range": "± 399",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 45222,
            "range": "± 396",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 81648,
            "range": "± 1154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 151092,
            "range": "± 1682",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 54075,
            "range": "± 634",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 182917,
            "range": "± 2193",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 214087,
            "range": "± 4622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 220486,
            "range": "± 3998",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 394052,
            "range": "± 7221",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 740259,
            "range": "± 9537",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 261819,
            "range": "± 3633",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 854396,
            "range": "± 13568",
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
          "id": "e2ce92e2f7d559ddcdfbce35f0554aa38d2a6024",
          "message": "refactor(api)!: remove public paths and error variants nobody needs (#1240) (#1243)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nRelates to #1240. The operator approved groups 1, 3, 4, 5 and 8 to\nstart. No capability is lost. The public API snapshot goes from 1,940 to\n1,713 symbols.\n\n| Group | Removed | Use instead |\n| --- | --- | --- |\n| 1 | The public module `metrics` | The same names at the crate root |\n| 3 | `PlayerRegistry`, also from `__internal` | `P2PSession`'s own\nmethods |\n| 4 | The public module `replay` | The same names at the crate root;\n`MAX_ZERO_SIZED_INPUTS` is now there too |\n| 5 | `DeltaDecodeReason`, `InternalErrorKind::{DeltaDecodeError,\nDeltaEncodeEmptyReference, DeltaEncodeInputLengthMismatch}` | Nothing.\nThese report library bugs, now as `InternalErrorKind::Custom` |\n| 8 | Error variants that nothing built:\n`InvalidRequestKind::{InputDelayTooLarge, MaxFramesBehindInvalid,\nCatchupSpeedInvalid}`,\n`SerializationErrorKind::SpectatorEndpointCreationFailed`,\n`InvalidFrameReason::Negative` | Nothing |\n\n**Worth a look**\n\n- For group 5, the two byte lengths of a delta-encode mismatch are no\nlonger in the error. They are still in the violation that is reported at\nthe same place.\n- The overview texts of the `metrics` and `replay` modules no longer\nappear in the generated docs. Each type keeps its own docs, and\n`docs/replay.md` covers replays.\n- Seven doc examples of `PlayerRegistry` are gone with the type. Its\nunit tests cover the same methods.\n- The changelog was full, so two #1173 entries became one.\n\nThe migration guide lists every removed item. The other groups of #1240\nare untouched.\n\n**Checks:** 4,204 tests with `hot-join,json`, doc tests, rustdoc links,\n3,673 script tests, Clippy (no features and the full CI set), preflight\n`--full`, and `cargo check` of the fuzz and replay-fixture crates.\n\"Semver Check\" is expected to be red until the release.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T21:33:45Z",
          "tree_id": "eb81630ee9f31d2fadcb89f682fce938ca202665",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e2ce92e2f7d559ddcdfbce35f0554aa38d2a6024"
        },
        "date": 1798235390161,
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
            "value": 106,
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
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 5",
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
            "range": "± 1",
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
            "value": 42,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 204,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 291,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 364,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 527,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 140,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 186,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 307,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 409,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 478,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 581,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 770,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 309,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 429,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 622,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 790,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 446,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 745,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1039,
            "range": "± 33",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 756,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 785,
            "range": "± 42",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 355,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43452,
            "range": "± 461",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193710,
            "range": "± 995",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35923,
            "range": "± 453",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32973,
            "range": "± 258",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 185201,
            "range": "± 2840",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 172806,
            "range": "± 892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68978,
            "range": "± 224",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 454813,
            "range": "± 2884",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 318859,
            "range": "± 1373",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1939612,
            "range": "± 52427",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64950,
            "range": "± 333",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69626,
            "range": "± 510",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 123753,
            "range": "± 538",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 232623,
            "range": "± 2620",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83950,
            "range": "± 487",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 284254,
            "range": "± 5556",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 310736,
            "range": "± 1931",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 326468,
            "range": "± 2171",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 561076,
            "range": "± 2666",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1040637,
            "range": "± 7952",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 377120,
            "range": "± 1149",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1224544,
            "range": "± 3400",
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
          "id": "c03582a0b6a13a2e3830e6d8b17367166f5e0f3f",
          "message": "test(verification): check that one removal gets one certificate (#573) (#1241)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nRelates to #573 and #580.\n\n**Question:** can two participants commit different digests at the same\ncut?\n\nThe earlier answer (\"unreachable\") rested on a model with one hard-coded\nauthority, which cannot reach two commits under any rule. This PR checks\nit properly. No production code changes.\n\n**Model.** `RemovalCertificateAgreement.tla` lets the coordinator and\nthe fallback both pick cuts and certify, retries attempts, and lets the\nremoved player send different inputs to different peers.\n\n- Shipped rule: no two participants commit different certificates\n(967,168 states; five participants also pass, 23.7 million states, run\nby hand).\n- Weakening any one rule breaks it: a smaller quorum, counting votes for\nanother digest, or voting twice. CI expects each of these to fail.\n\n**Real sessions.** Five players, one of whom lies and is then removed.\n\n- Lie at the cut frame: nobody commits and all four survivors stop. With\nthe digest blinded by hand, all four commit over different inputs, so\nthe test does catch the failure.\n- Lie below the cut: all four commit **the same certificate over\ndifferent histories**, because the digest covers the cut frame only. The\nchecksum exchange then reports a desync on every survivor.\n\nThe second case is a real limit that the docs did not state. It is\nordinary equivocation (B1 in the threat model: detected, not prevented).\nSAFE-12c and `coordinated-removal.md` now say so, and a test and an\nexpected-fail config pin it.\n\n**Not covered by the model:** changing membership epochs\n(`MembershipEpochChain.tla`) and hot-join.\n\n**Checks:** 2,712 library tests, Clippy with and without features,\npreflight `--full`, 285 script tests, and all seven configs through\n`verify-tla.sh`.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T21:53:54Z",
          "tree_id": "b56544ce6a8866bc5f2fbd474b260812d5763e16",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c03582a0b6a13a2e3830e6d8b17367166f5e0f3f"
        },
        "date": 1798236594237,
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
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 128,
            "range": "± 0",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 74,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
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
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 167,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 251,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 218,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 309,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 484,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 137,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 172,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 187,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 232,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 322,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 332,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 418,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 589,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 272,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 373,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 543,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 735,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 614,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1036,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1552,
            "range": "± 34",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 724,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 733,
            "range": "± 35",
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
            "value": 46,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 322,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37177,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 162976,
            "range": "± 575",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30612,
            "range": "± 151",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28334,
            "range": "± 141",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 150769,
            "range": "± 611",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 141161,
            "range": "± 570",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 57591,
            "range": "± 989",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 244861,
            "range": "± 2339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 254946,
            "range": "± 1028",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1071927,
            "range": "± 27469",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 55177,
            "range": "± 249",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 58304,
            "range": "± 337",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 102968,
            "range": "± 727",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 197921,
            "range": "± 1046",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 71147,
            "range": "± 777",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 240407,
            "range": "± 2916",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 248570,
            "range": "± 2237",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 263430,
            "range": "± 1871",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 476831,
            "range": "± 3096",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 954278,
            "range": "± 16890",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 320010,
            "range": "± 3885",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1090750,
            "range": "± 12507",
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
          "id": "16283337f7c6d2ceb05d6a93555e96b93ad18093",
          "message": "fix(hot-join): survivors play on when a join loses its coordinator (#1238) (#1251)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1238. No wire change.\n\n**Bug.** When the host that serves a join died silently in the middle of\nit, the whole match stopped. The survivors had already reopened the\njoiner's slot and waited for its inputs. The joiner had failed closed,\nbut its links kept answering, so nobody ever timed it out.\n\n**Fix.**\n\n- A joiner that can no longer finish says goodbye to every peer and goes\ndark. The survivors close the slot at once and play on.\n- A joiner that already holds the snapshot waits up to 500 ms for proof\nthat the join committed. The proof is a survivor's removal of the host\nthat names the joiner as a voter. The joiner then applies its snapshot,\nvotes and plays. With four players that vote is needed: the removal\ntakes three of four.\n- A slot reserved at build time now becomes a voter only when its join\ncommits, as a slot that was dropped earlier already did. Without this,\nthe proof above was false for such slots, and the survivors halted.\n- While the joiner waits, it no longer halts because players who left\nlong ago still count against its majority.\n\n**Still a halt** (documented in `docs/specs/hot-join-lifecycle.md`): the\nsurvivors' removal reaches the joiner after the wait; only some\nsurvivors know the commit; or a single survivor is left and the join did\nnot commit, which it cannot tell from its own network failing.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `updated: docs/specs/verification-manifest.toml` — the new mesh\ntests are mapped to the affected components\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Testing\n\n- `survivors_play_on_when_a_join_loses_its_coordinator`: full sessions;\neight combinations of who is in the mesh and how far the join got, each\nwith the joiner losing the host before, with and after the others.\nEveryone who plays must agree on every confirmed state.\n-\n`only_a_removal_of_the_coordinator_that_names_the_joiner_proves_its_commit`,\n`a_silent_host_ends_a_two_peer_join`.\n- The mesh test fails on the old code and with each of these parts\nremoved: the goodbye, going dark, the proof, the wait, the later\nmajority check, the later voter.\n- An independent review of the first version found the last two parts\nmissing; both are now covered.\n\nLocal checks on abf52430 all pass: the full test suite with real-UDP\npeers, doctests, clippy (default, PR and full feature sets), rustdoc\nlinks, API census, preflight and the script tests.\n\n## Related Issues\n\nFixes #1238\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T02:43:07Z",
          "tree_id": "c2d8b89d690f669ab99789cb76b1b900333c41a0",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/16283337f7c6d2ceb05d6a93555e96b93ad18093"
        },
        "date": 1798253904002,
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
            "range": "± 1",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 125,
            "range": "± 5",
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
            "value": 41,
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
            "value": 96,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 4",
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
            "value": 278,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 254,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 362,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 524,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 140,
            "range": "± 2",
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
            "value": 189,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 307,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 399,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 477,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 586,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 767,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 323,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 431,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 632,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 770,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 449,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 704,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1023,
            "range": "± 32",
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
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 724,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 717,
            "range": "± 26",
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
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 360,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43204,
            "range": "± 378",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191553,
            "range": "± 1474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35245,
            "range": "± 788",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32559,
            "range": "± 402",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 177710,
            "range": "± 4191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169338,
            "range": "± 1563",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 69350,
            "range": "± 1392",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 449243,
            "range": "± 3701",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 316200,
            "range": "± 1747",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1942848,
            "range": "± 85592",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 65363,
            "range": "± 367",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69501,
            "range": "± 393",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 120416,
            "range": "± 877",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 233808,
            "range": "± 6643",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 84039,
            "range": "± 671",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 282986,
            "range": "± 2029",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303228,
            "range": "± 1143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 315089,
            "range": "± 1358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 542736,
            "range": "± 2799",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1018064,
            "range": "± 9019",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 374388,
            "range": "± 8320",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1226513,
            "range": "± 14390",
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
          "id": "478bf02ce44dde6bafd09b861d3ed6fd1b52bcbd",
          "message": "test(simulation): add a feel scorecard with realistic inputs (#1246) (#1253)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1246. Tests, docs and one nightly test only. No protocol or\nlibrary change.\n\n**Feel scorecard.** One command prints what a player notices, for 2, 3,\n4 and 8 players, 50 to 150 ms, and 0, 1 and 5% loss. Inputs are held for\n48 to 384 ms like a person holds a stick; the old \"new input on every\nframe\" stays as the worst case. Each row pools ten seeds. It takes about\nfive seconds in release mode.\n\n```bash\ncargo test --release --test simulation feel_scorecard_full -- --ignored --nocapture\n```\n\n**What it shows**\n\n- With 3 or more players at 100 ms, the game stalls 11 to 20 times a\nsecond without any loss (#1244). With 2 players it does not stall.\n- The long freezes are not in play. They come right after the start,\nwhen some players start before the others are ready. Filed as #1252, and\nmeasured in its own column.\n\n**Gate.** `feel_pr_gate` holds four rows to a baseline and takes about\nhalf a second in a debug build. It fails when any column gets worse.\n\n**Targets for approval** are in `docs/tuning.md`: at most 5 stalls a\nminute, no freeze over 50 ms in play or 250 ms at the start, corrections\nwithin 8 frames, at most 60 re-simulated frames a second for up to 4\nplayers, and one frame of input latency. Nothing enforces them yet.\n\n**Telemetry.**\n`every_telemetry_callback_reports_what_a_real_session_did` attaches the\ncallbacks to three real sessions and compares each with the requests and\nmetrics. It found no bug.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Testing\n\n- `a_worse_column_is_a_regression_and_a_better_one_is_not`: the gate\nreports each of its ten columns.\n- `held_inputs_need_fewer_corrections_than_changing_ones`,\n`held_input_words_change_after_every_hold`,\n`a_freeze_belongs_to_the_phase_it_began_in`.\n\n## Related Issues\n\nFixes #1246. Part of #1249.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T02:47:51Z",
          "tree_id": "af9c1a1b69d59a7d24d6010ff88e1abd969521e9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/478bf02ce44dde6bafd09b861d3ed6fd1b52bcbd"
        },
        "date": 1798254208687,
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
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 1",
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
            "value": 20,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 34,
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
            "value": 70,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 90,
            "range": "± 1",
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
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 188,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 231,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 363,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 182,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 252,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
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
            "value": 496,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 237,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 307,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 443,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 565,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 401,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 616,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 862,
            "range": "± 16",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 623,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 610,
            "range": "± 19",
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
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 303,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 34165,
            "range": "± 272",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 157238,
            "range": "± 749",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26966,
            "range": "± 84",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25105,
            "range": "± 85",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 142062,
            "range": "± 2079",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 134596,
            "range": "± 572",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50992,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371263,
            "range": "± 701",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 245305,
            "range": "± 446",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1605764,
            "range": "± 64742",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49040,
            "range": "± 94",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51720,
            "range": "± 397",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91729,
            "range": "± 6820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 177258,
            "range": "± 939",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62086,
            "range": "± 314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 214923,
            "range": "± 1692",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 242453,
            "range": "± 601",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 257176,
            "range": "± 1045",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 446758,
            "range": "± 1877",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 836560,
            "range": "± 4026",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 298247,
            "range": "± 1625",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 990445,
            "range": "± 6760",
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
          "id": "cb050aa1e6e34082c9a5142d6876038046d4f40c",
          "message": "fix(session)!: let 3+ machines run past the wait for reports (#1244) (#1262)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nWith three or more machines, the game froze about 13 times a second at a\n100 ms round trip. The inputs had arrived, but the session also waited\nfor every machine to report that it had them, which takes one more trip.\n\nThe session now has two limits:\n\n1. At most `max_prediction` (8) frames past the inputs it **received**.\nThis is the old limit, and it bounds the usual correction.\n2. At most `2 * max_prediction` (16) frames past the **confirmed**\nframe. Saved states, corrections and checksums need this one.\n\nThe rule for confirming a frame does not change. Sessions of two\nmachines behave exactly as before. Players that share a machine count as\none machine.\n\n**Breaking:** with three or more machines, the input queue must hold `2\n* max_prediction + input_delay`. With the default queue of 128, the\nlargest window is 63 (it was 127).\n\n### Feel, before and after\n\nInputs that players hold, from `feel_scorecard_full`:\n\n| Players | Round trip | Loss | Stalls a minute | Longest freeze |\nFrames re-simulated a second | KiB/s |\n| ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n| 4 | 100 ms | 1% | 804.8 → **0.2** | 80 → 48 ms | 26.9 → 40.7 | 11.2 →\n14.2 |\n| 4 | 100 ms | 5% | 899.5 → **0.9** | 144 → 48 ms | 25.2 → 40.7 | 10.7 →\n14.1 |\n| 4 | 150 ms | 1% | 1251.5 → **1.4** | 160 → 16 ms | 26.5 → 57.1 | 9.5 →\n15.0 |\n| 4 | 150 ms | 5% | 1350.7 → **5.7** | 192 → 48 ms | 24.6 → 56.4 | 8.9 →\n14.8 |\n| 8 | 100 ms | 1% | 959.3 → **0.0** | 128 → 48 ms | 47.9 → 83.1 | 32.5 →\n44.4 |\n| 8 | 100 ms | 5% | 1126.7 → **1.6** | 240 → 48 ms | 42.9 → 81.7 | 29.7\n→ 43.8 |\n\nOnly two rows still miss the target of 5 stalls a minute: 4 players\n(5.7) and 8 players (15.3), both at 150 ms with 5% loss. The PR gate\nenforces only the targets that this change reaches.\n\n### Cost\n\nMedian of 25 interleaved runs each, on an otherwise idle machine\n(`representative_tier_ledger`, release):\n\n| Tier | p50 per update | p99 per update | Frames re-simulated |\nAllocated by the whole match |\n| --- | ---: | ---: | ---: | ---: |\n| 2 players, mobile | 0.036 → 0.036 ms | 0.061 → 0.063 ms | 377 → 377 |\n1.6 → 1.6 MiB |\n| 4 players, wifi | 0.075 → 0.083 ms | 0.274 → 0.294 ms | 375 → 375 |\n9.0 → 17.0 MiB |\n| 4 players, severe | 0.285 → 0.368 ms | 0.483 → 0.545 ms | 2084 → 2891\n| 13.1 → 25.1 MiB |\n| 16 players, regional | 0.098 → 0.102 ms | 0.136 → 0.155 ms | 3530 →\n4060 | 9.6 → 17.7 MiB |\n\n- **Memory:** 17 saved states instead of 9 for each machine. For a 256\nKiB state that is 2 MiB more.\n- **CPU:** part of the extra work is progress. In the severe tier, 166\nframes are confirmed instead of 142.\n\n### Places that use the second limit\n\nThe saved states, the rollback floor, the forced save of sparse saving,\nthe resend request, the checksum ring and its resume point, the replay\nchecksum refresh, the hot-join serve check, and both checks of the input\nqueue.\n\nI put each place back to the old limit, one at a time, and ran the\nlibrary, session and simulation tests. Five of the nine changes failed a\ntest at once. Three survived, so this PR adds a test for each: the\nchecksum ring, the replay refresh and `set_input_delay`. The hot-join\nserve check also survives, but it only runs for two machines, where the\nlimits are equal. Four changes to the limits themselves all failed\ntests.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n`z3_proof_rollback_window_bounded` replaces\n`z3_proof_prediction_window_bounded`. The confirmed-frame document and\nthe TLA+ comments name the two limits.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `gate_rows_reach_the_feel_targets` failed before the fix (3 players:\n704 stalls a minute, 4 players: 807).\n- `three_machines_correct_twice_the_window_and_no_more`: corrections of\n9 and 16 frames work, and 17 stops the session.\n- `a_drop_corrects_the_whole_rollback_window`: the same through a real\nplayer drop, for windows 5, 8 and 12.\n- `each_window_limits_the_advance`,\n`the_rollback_window_doubles_with_the_second_remote_machine`,\n`missing_reports_ask_for_a_resend_only_at_the_second_limit`, and the\nthree tests named above.\n\n**Manual testing performed:**\n\n- Crash runs with 3, 4 and 8 players: 1,080 passed, and no correction\nwas deeper than 8 frames.\n- The same simulation digests on x86_64, i686 and aarch64 (qemu).\n- A separate reviewer fuzzed the change with 24,000 random matches (3 to\n5 players, windows 1 to 12, delays 0 to 6, both save modes, joins and\ndrops). It found no failure that this change causes. 2,581 runs failed\nbecause the fuzz harness gave the spectator another window than its\nhost. On the 2,500 of those seeds that it also ran on the parent commit,\nthe number of failures was the same.\n\n## Related Issues\n\nFixes #1244. Relates to #1249, #1252.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T19:05:05Z",
          "tree_id": "5b015aa5b2349f70ef1be64884738fdbb9fb19b5",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cb050aa1e6e34082c9a5142d6876038046d4f40c"
        },
        "date": 1798312810413,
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
            "value": 23,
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 118,
            "range": "± 4",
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
            "value": 128,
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 74,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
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
            "value": 120,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 165,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 249,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 231,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 327,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 497,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 113,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 147,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 186,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 230,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 321,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 329,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 415,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 590,
            "range": "± 11",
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
            "value": 369,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 531,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 663,
            "range": "± 10",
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
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 603,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1020,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1524,
            "range": "± 42",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 719,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 705,
            "range": "± 13",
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
            "value": 40,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 308,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37329,
            "range": "± 272",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 163155,
            "range": "± 967",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30626,
            "range": "± 158",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28186,
            "range": "± 167",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 148662,
            "range": "± 1362",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 141502,
            "range": "± 1063",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 57198,
            "range": "± 353",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 241161,
            "range": "± 2331",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 254004,
            "range": "± 4358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1057259,
            "range": "± 17532",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 54987,
            "range": "± 348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 57951,
            "range": "± 347",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 105978,
            "range": "± 536",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 199107,
            "range": "± 1500",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70150,
            "range": "± 549",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 236934,
            "range": "± 1704",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 244581,
            "range": "± 1617",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 264632,
            "range": "± 1496",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 479022,
            "range": "± 3103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 931583,
            "range": "± 4082",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 313533,
            "range": "± 2479",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1075404,
            "range": "± 106081",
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
          "id": "1185efc8dd1930af57a818d2a3553cdd50a2b455",
          "message": "perf(network)!: make packets a third to two thirds smaller (#1248) (#1263)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nMost of what we sent was not input. An `Input` packet now has:\n\n| Field | Before | After |\n| --- | ---: | ---: |\n| Message tag | 4 bytes | 1 |\n| Each of the two lengths | 8 | 1 to 5, usually 1 |\n| Status of one player | 7 | 1, or 8 when it does not fit |\n\nA one-byte status holds the disconnected bit and the distance (-32 to\n31) to the packet's own ack frame. A spectator link acknowledges\nnothing, so it counts from the start frame instead. A status with a\nnonzero epoch, or a frame further away, is sent in full.\n\n**A lost packet cannot hide a change.** Every packet still holds the\nstatus of every player, and refers to no earlier packet. That is why\nthis does not send statuses as changes.\n\n### Measured\n\n`N` sessions in one process, 60 Hz, 4-byte inputs that change ten times\na second, 1,500 frames. Sizes are exact. Times are the middle of 3\ninterleaved runs of 41 rounds each.\n\n| Players | Payload KiB/s per player | Bytes per packet | Encode ns |\nDecode ns | KiB/s with UDP and IP headers |\n| ---: | ---: | ---: | ---: | ---: | ---: |\n| 2 | 4.33 → 2.59 | 62.4 → 37.4 | 9 → 14 | 66 → 56 | 6.27 → 4.54 |\n| 4 | 15.44 → 8.14 | 74.2 → 39.1 | 9 → 14 | 78 → 65 | 21.26 → 13.96 |\n| 8 | 47.51 → 20.62 | 97.9 → 42.5 | 17 → 24 | 104 → 73 | 61.10 → 34.21 |\n| 16 | 151.03 → 51.23 | 145.2 → 49.3 | 26 → 37 | 135 → 85 | 180.15 →\n80.35 |\n\nEncoding costs 5 to 11 ns more per packet, decoding 10 to 50 ns less.\nWith 32-byte inputs the sweep's byte rate falls by only 8% to 25%.\n\n**The game plays the same.** All 40 rows of the feel scorecard differ in\nKiB/s only. With the one packet-size field masked, the hashes of all 5\npinned simulation traces equal those of `main`.\n\n### Breaking\n\n- The wire format of v6 changes without a new version number. **0.16.0\nshipped v5**, so its packets are refused at the version check\n(`every_released_packet_is_rejected_at_the_version_gate`). The comment\nin #1248 that says 0.16.0 has the same number is wrong.\n- `Message` no longer implements `Deserialize`: a generic decoder would\nskip the checks on a hostile packet. A custom socket must use\n`codec::decode_message`. The migration guide says so, and the\n`custom_socket` example does it.\n\n### Decoder limits\n\nEvery message has exactly one encoding: padded lengths, full statuses\nthat fit in one byte and unknown markers are refused. A packet can claim\nat most 65,535 statuses (512 KiB), and only if it holds as many bytes.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] ✨ New feature (non-breaking change that adds functionality)\n\n## Verification Impact\n\n- [x] `updated: input_statuses_roundtrip_in_one_byte_or_in_full` — the\nmodels of `checksum-basis` and `double-failure-relay` assume that a\nstatus arrives as it was sent. This new test checks that at every\nboundary, and the manifest now maps it to both.\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: 14 hand mutants of the encoder and decoder each fail at least\none test.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull`: 4,264 passed. Doc tests: 145 passed. Script tests:\n3,674 passed. The `network::` library tests pass on i686 too.\n- Fuzzing for 60 s each: `fuzz_message_parsing` 2,159,480 runs and\n`fuzz_protocol_input_packet` 936,239 runs, no finding. The first now\nasserts one encoding per accepted message, and also fuzzes `Input`\nbodies behind a valid prefix.\n- A separate reviewer tried to break the format. It found a test that\nfailed on 32-bit, an example that no longer compiled, and that spectator\nlinks lost most of the saving. All three are fixed; the last has a test.\n- The bandwidth census probes have new limits, because smaller packets\nno longer filled their queues.\n\n## Related Issues\n\nCloses #1248. Part of #1249.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T19:31:52Z",
          "tree_id": "4225ca81891c30515a329371500f155d3446eae9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1185efc8dd1930af57a818d2a3553cdd50a2b455"
        },
        "date": 1798314388513,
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
            "value": 33,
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 36,
            "range": "± 1",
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
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 122,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 172,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 360,
            "range": "± 3",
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
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 254,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 350,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 493,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 231,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 325,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 473,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 584,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 123,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 409,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 632,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 890,
            "range": "± 14",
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
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 596,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 612,
            "range": "± 10",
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35423,
            "range": "± 86",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 166561,
            "range": "± 674",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29329,
            "range": "± 245",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 27148,
            "range": "± 120",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 154763,
            "range": "± 760",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 146333,
            "range": "± 1520",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 54024,
            "range": "± 427",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 367833,
            "range": "± 1522",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 264153,
            "range": "± 743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1588831,
            "range": "± 64748",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 51952,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 54563,
            "range": "± 510",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 98588,
            "range": "± 1080",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 187674,
            "range": "± 2000",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 65126,
            "range": "± 391",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 227396,
            "range": "± 1181",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 258061,
            "range": "± 2387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 274954,
            "range": "± 8858",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 483908,
            "range": "± 3460",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 917834,
            "range": "± 7268",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 315824,
            "range": "± 1663",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1070004,
            "range": "± 5089",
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
          "id": "2667cc8f38c99203a92dbc48db18b88b51438d7f",
          "message": "test(hot-join): cover the lost-coordinator join path and trim comments (#593, #1259) (#1264)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Five changes that no test caught (#1259).**\n\n| Function | Change that went unnoticed | Now |\n| --- | --- | --- |\n| `join_on_survivor_evidence` | each of three `\\|\\|` becomes `&&` |\nThree of the four conditions could never matter, so they are gone. A\ntest covers the one that is left. |\n| `prepare_fits_buffered_snapshot` | `&&` becomes `\\|\\|` in the choice\nof voters |\n`a_removal_proves_the_commit_only_with_the_voters_of_the_snapshot` |\n| `expire_commit_grace` | `<` becomes `<=` |\n`the_wait_for_a_commit_ends_at_its_deadline` |\n\nWhy the three conditions could never matter:\n\n- **No buffer:** `prepare_fits_buffered_snapshot` returns `false`\nwithout one, before any side effect.\n- **Already applied:** the apply takes the buffer, and a joiner that\napplied never buffers again.\n- **Halted:** the only caller checks this before every message.\n\nI made each change again by hand, and for the remaining condition I\nswitched it off. Each time exactly the new test fails.\n\n**Comments of `hot_join.rs` (#593).** 54,290 bytes become 43,982. The\ncode tokens before and after the trim are identical (17,148 tokens,\ncompared with a small lexer). Two claims were wrong since #1238 and are\ncorrected: that only `JoinCommitted` applies the buffered snapshot, and\nthat losing the coordinator discards it at once.\n\n**`pin-project-lite` 0.2.17 was yanked.** All four lock files now have\n0.2.19.\n\n| Packed crate | Bytes |\n| --- | ---: |\n| `main` before this change | 565,514 |\n| This change | 562,069 |\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n## Testing\n\n- `cargo tfull`: 4,265 passed. Doc tests: 145 passed. Script tests:\n3,674 passed. After the last comment and lint fixes: the library tests\nagain (2,753 passed), clippy with no features and with all, rustdoc and\nthe preflight.\n- A separate reader compared the new comments with the code and looked\nfor a path where a removed condition matters. It found no such path and\nseven unclear comments, which are fixed.\n\n## Related Issues\n\nCloses #1259. Part of #593.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T19:38:40Z",
          "tree_id": "1e6aeab54d07511a0310f28b23809db27c2125b1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2667cc8f38c99203a92dbc48db18b88b51438d7f"
        },
        "date": 1798314849867,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 39,
            "range": "± 1",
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
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 128,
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
            "value": 190,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 248,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 397,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 557,
            "range": "± 5",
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
            "value": 154,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 207,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 272,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 323,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 411,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 474,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 579,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 762,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 316,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 441,
            "range": "± 7",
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
            "value": 809,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 443,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 739,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1038,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 7,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 713,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 732,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 115,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 410,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 45268,
            "range": "± 162",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 208462,
            "range": "± 900",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 36696,
            "range": "± 171",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 34172,
            "range": "± 162",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 190504,
            "range": "± 469",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 181605,
            "range": "± 1315",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 70321,
            "range": "± 228",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 456549,
            "range": "± 3146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 330311,
            "range": "± 1555",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1956460,
            "range": "± 53147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 66334,
            "range": "± 269",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 71518,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 125801,
            "range": "± 429",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 238390,
            "range": "± 902",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 84601,
            "range": "± 506",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 287706,
            "range": "± 1814",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 322272,
            "range": "± 1416",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 340631,
            "range": "± 3176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 595688,
            "range": "± 9984",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1104877,
            "range": "± 11507",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 387827,
            "range": "± 2051",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1297903,
            "range": "± 7827",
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
          "id": "0341a679e9a85407cd5131dca21c2fe2924c494d",
          "message": "test(network): sample four exhaustive codec tests under Miri (#1266)\n\n## Description\n\n`main` was red beyond Semver Check: `Miri (Windows - network)` passed\nits 30-minute limit on 1185efc8 and 2667cc8f. Two exhaustive codec tests\ntook about 1,000 of its 1,550 seconds, and #1263 added about 330 more.\n\nFour tests now check a sample under Miri. Native runs stay exhaustive.\nThe timeout stays at 30 minutes.\n\n| Test | Windows Miri before | Under Miri now |\n| --- | ---: | --- |\n| `encoded_len_matches_exact_wire_bytes` | 660 s | ignored, like its\nthree sibling proptests; the golden and round-trip tests still run the\nsame code |\n| `slot_claims_differ_for_every_split_of_eight_slots` | 370 s | 4 slots\ninstead of 8 |\n| `input_statuses_roundtrip_in_one_byte_or_in_full` | 242 s | every 17th\ndistance |\n| `input_lengths_roundtrip_at_every_size_boundary` | 86 s | the lengths\nup to 128 |\n\nThis only unblocks `main`. It is not one of the session's three items,\nand it merges before them.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test code only)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] All `network::` library tests pass\n\n## Testing\n\n- Pinned Miri toolchain on Linux with the filter of the Windows lane, in\nthree shards: 263, 290 and 79 tests pass, 4 ignored.\n- Native: the four tests pass and stay exhaustive. Clippy with no\nfeatures and with the full feature set. `agent-preflight.py --full`.\n\n**Risk:** Miri sees fewer values. The crate forbids unsafe code, so Miri\ncan only find problems in dependencies, on code paths that still run.\n**Rollback:** revert the commit.\n\nPacked size: unchanged, because tests are not shipped.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T20:40:47Z",
          "tree_id": "11cc63735d46134b520f6aa7287fb6b8ac8ee688",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0341a679e9a85407cd5131dca21c2fe2924c494d"
        },
        "date": 1798318527693,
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
            "value": 84,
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
            "range": "± 4",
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
            "value": 21,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 126,
            "range": "± 2",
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
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 230,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 100,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 254,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 358,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 511,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 316,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 461,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 587,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 99,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 130,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 371,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 603,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 869,
            "range": "± 22",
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
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 615,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 633,
            "range": "± 14",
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35173,
            "range": "± 80",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 168061,
            "range": "± 1132",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28866,
            "range": "± 85",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 26776,
            "range": "± 93",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 155040,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 145281,
            "range": "± 602",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 53535,
            "range": "± 157",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 373492,
            "range": "± 1840",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 263230,
            "range": "± 1178",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1622242,
            "range": "± 128176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 52105,
            "range": "± 149",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 55047,
            "range": "± 305",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 98390,
            "range": "± 661",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 190295,
            "range": "± 1903",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 65041,
            "range": "± 431",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 225492,
            "range": "± 1565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 259375,
            "range": "± 1032",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 280137,
            "range": "± 1262",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 491652,
            "range": "± 2727",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 930274,
            "range": "± 4684",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 319034,
            "range": "± 2737",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1075020,
            "range": "± 6966",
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
          "id": "8c4ac9e64a35520ce20b5a4e4fe91b212deeacec",
          "message": "feat(network)!: notice a player who sends different inputs to different players (#1260) (#1268)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## What changes\n\nWith three or more machines, a player can send one input to you and\nanother to somebody else. Until now only a checksum comparison could\nshow that, up to a second later. Now the two deceived players notice\nafter about one network round trip and get `FortressEvent::InputMismatch\n{ frame, addr }`.\n\nEach pair of machines agrees on a random secret while it connects. Each\ninput packet then carries a 4-byte keyed hash (SipHash-2-4, written in\nthis crate) of the inputs that its sender received from the *other*\nmachines. The receiver compares it with what it received itself.\n\n**It only reports.** It never holds back a frame, removes a player or\nends the match. A test sends false values in every packet, through a\nremoval, a crash and a hot-join: every other result of the run is\nidentical to the honest run.\n\nWith two machines it is off. No new dependency. Protocol v6 changes\nwithout a new number; packets from 0.16.0 are still refused at the\nhandshake.\n\n## Evidence\n\n- **Failing first:** with the comparison switched off, both liar\nsimulations fail with \"player 0 did not notice the lie\".\n- **Speed:** 2, 4 and 8 steps of 16 ms at 0, 60 and 120 ms round trip. 4\nto 5 steps at 60 ms with 10% loss, and with 4 and 8 players.\n- **No false report:** the simulation harness now panics if an honest\nrun reports anything. It covers the sweeps, loss, removal, hot-join, and\ntwo players on one machine.\n- **Nothing else moved:** with the packet-size field masked, the trace\ndigests equal those of main.\n- **SipHash** matches all 64 published vectors, and the standard\nlibrary's version for other keys and lengths.\n\nA fresh reviewer tried to break it and found two real problems, both\nfixed here with tests:\n\n1. A packet from before a slot was reused could arrive afterwards and\ncause a false report. Packets now name the first frames of players in\nreused slots (4 more bytes, only after a slot was reused).\n2. A lie sent during a hot-join went unnoticed even between two old\nplayers. Their links now compare without a gap.\n\nOne hand-made mutant survives: skipping the hash for an input that a\nremoval had already delivered. 180 lossy removals never reach that line;\nthe effect would be a link that stops comparing, not a false report.\n\n## Cost\n\nPer player, 60 frames per second, one small input each. Time is the\nmedian per frame; instructions come from callgrind and do not depend on\nmachine load.\n\n| Players | Payload KiB/s | With UDP/IP KiB/s | Native µs | Native\ninstructions | WASM µs |\n| ---: | ---: | ---: | ---: | ---: | ---: |\n| 2 | 2.59 → 2.59 | 4.54 → 4.54 | 1.76 → 1.74 | 15,705 → 15,952 (+2%) |\n5.6 → 5.7 |\n| 3 | 5.31 → 5.78 | 9.19 → 9.66 | 3.00 → 3.30 | 27,470 → 29,953 (+9%) |\n5.9 → 5.9 |\n| 4 | 8.14 → 8.84 | 13.96 → 14.66 | 4.27 → 4.79 | 39,553 → 44,616 (+13%)\n| 6.6 → 7.2 |\n| 8 | 20.62 → 22.26 | 34.21 → 35.85 | 9.71 → 11.86 | 90,995 → 115,973\n(+27%) | 14.2 → 16.8 |\n| 16 | 51.23 → 54.74 | 80.35 → 83.86 | 21.06 → 31.78 | 204,313 → 316,391\n(+55%) | 28.2 → 43.3 |\n\nThe times are noisy, because other work ran on the same computer; WASM\nmost of all. At 16 players the extra 11 µs are 0.06% of a 16.7 ms frame.\nThe feel targets hold; only KiB/s changed in the feel baseline.\n\n**Packed crate:** 564,028 → 572,371 bytes (+8,343).\n\n## What it cannot catch\n\n- A player who can read the traffic between the two others, for example\nas their relay. The secret is sent without encryption.\n- Two players who lie together, if one of them is an end of the link.\n- Who lied. `addr` is often the other victim, so a game must not punish\nthat peer.\n- A lie before the first comparison on a joiner's own links, and the\nlast inputs of a player who leaves.\n- Anything, if the game sets `protocol_rng_seed` and a player knows the\nseed.\n\n`docs/specs/protocol-review.md` has the full list. It no longer asks for\n16 bytes, and no longer suggests ending a three-player match.\n\n## Differences from the design in #1260\n\n- The hash covers only players on neither end of the link: both ends\nalready know their own inputs.\n- It is a sum of one hash per input, not a chain. So a removed player\ncan be left out, and no frame has to be agreed at which the value\nrestarts.\n\nFixes #1260. Part of #1245.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T22:19:12Z",
          "tree_id": "2fa7a098e8286ad36e216e4f0fe70fb803d8bb46",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/8c4ac9e64a35520ce20b5a4e4fe91b212deeacec"
        },
        "date": 1798324574166,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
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
            "value": 23,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 39,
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
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 200,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 287,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 268,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 375,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 556,
            "range": "± 6",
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
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 189,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 272,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 323,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 426,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 472,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 572,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 782,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 494,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 467,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 649,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 804,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 110,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 160,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 454,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 770,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1076,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 8,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 780,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 778,
            "range": "± 16",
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
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 55752,
            "range": "± 424",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 298720,
            "range": "± 1398",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 44493,
            "range": "± 1279",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 40160,
            "range": "± 335",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 273640,
            "range": "± 2596",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 263618,
            "range": "± 1205",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 89526,
            "range": "± 1051",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 481541,
            "range": "± 3653",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 514041,
            "range": "± 4236",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2162314,
            "range": "± 61077",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 86903,
            "range": "± 696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 91965,
            "range": "± 438",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 163417,
            "range": "± 787",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 304544,
            "range": "± 2398",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 105598,
            "range": "± 2017",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 363058,
            "range": "± 1546",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 506377,
            "range": "± 2519",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 521485,
            "range": "± 3691",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 899887,
            "range": "± 9486",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1650158,
            "range": "± 16141",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 575508,
            "range": "± 3277",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1997946,
            "range": "± 8865",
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
          "id": "930b18675dc2f2e70db1e530f4ce4957561f9025",
          "message": "refactor(sessions): trim the graceful drop's comments, the manifest and dead code (#593) (#1270)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nPart of #593: the comments of\n`src/sessions/p2p_session/coordinated_drop.rs`, plus size beyond\ncomments.\n\n**Packed crate:** 564,028 → 553,794 bytes (-10,234), measured on main at\nad90c33d with `python3 scripts/dev/crate_size.py report --base\norigin/main`. On top of #1268: 572,371 → 562,180 (-10,191).\n\n## What changes\n\n1. **`coordinated_drop.rs`:** 192,148 → 169,915 bytes. Comments that\nonly repeat the code are gone, the others are shorter. Long arguments\nmoved to `docs/specs/coordinated-removal.md`, which is not shipped.\n`crate_size.py same-tokens` proves for this commit that the code tokens\ndid not change.\n2. **`Cargo.toml`:** notes that repeat the name of a lint are gone\n(about 2,200 packed bytes). The parsed manifest is identical.\n3. **Dead code** (about 1,050 packed bytes):\n- three snapshot helpers that only tests called now live in the tests;\n- `SyncLayer::unfreeze_player` had no caller outside its own test, so\nboth are gone;\n- 28 `#[allow(dead_code)]` markers were stale (\"consumed by chunk 5\").\nThe code is in use now, and a marker would hide it if it became dead\nagain.\n\n## Wrong text corrected\n\nThe spec said that a prepare that sorts before an active attempt ends\nthe session. Since #505 that is so only if it comes from its own\ncoordinator; from anybody else the attempt goes on. The spec also did\nnot mention that a newer epoch from the coordinator wins against the\nusual order.\n\nA fresh reviewer compared every shortened comment with the code and\nfound eleven places where the shorter text had lost a condition or could\nbe misread. All are fixed.\n\n## Not done, on purpose\n\nMerging the repeated `DropReport` literals into a helper made the crate\n34 bytes larger, because gzip already folds repeats. What is left\nbesides comments is measured in #1269.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-26T22:26:51Z",
          "tree_id": "ff74df06fa642e58b46ff5deb8a1e2b355b4a788",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/930b18675dc2f2e70db1e530f4ce4957561f9025"
        },
        "date": 1798324885684,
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
            "value": 97,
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
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 14,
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
            "value": 34,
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
            "range": "± 3",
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
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 112,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 176,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 236,
            "range": "± 9",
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
            "value": 81,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 168,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 211,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 249,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 308,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 159,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 201,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 290,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 367,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 81,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 372,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 624,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 923,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 421,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 425,
            "range": "± 6",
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
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 206,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28911,
            "range": "± 62",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 160813,
            "range": "± 248",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 23704,
            "range": "± 77",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 21711,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 145298,
            "range": "± 633",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 139023,
            "range": "± 454",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 45945,
            "range": "± 100",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 341209,
            "range": "± 3401",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 267026,
            "range": "± 412",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1493334,
            "range": "± 36730",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 44436,
            "range": "± 109",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 46191,
            "range": "± 121",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 83362,
            "range": "± 85",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 157600,
            "range": "± 277",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 53890,
            "range": "± 87",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 183931,
            "range": "± 449",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 263173,
            "range": "± 554",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 270404,
            "range": "± 2409",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 479647,
            "range": "± 613",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 898873,
            "range": "± 2027",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 302763,
            "range": "± 1081",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1050519,
            "range": "± 2403",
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
          "id": "428ffbc5a9bcc9e728d90f6b7fcd0533120b53b9",
          "message": "fix(hot-join): let a session that can serve also take part in another host's join (#1250) (#1276)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nWith three or more machines, a player could not join a slot that every\nmachine kept free with `add_reserved_player`, although the docs tell\nevery peer to do that. The same happened to a rejoin when every machine\nsets `with_hot_join(true)`. Each attempt paused the match until it timed\nout.\n\n**Cause.** A session that can serve refused every `ReactivateSlot`, so\nit never took part in another host's join.\n\n**Change**\n\n- A session that can serve now also takes part in the joins of other\nhosts, never both at once. While it takes part in one, it defers its\nown.\n- If two hosts start a join at the same time, the one with the lower\nslot goes first. The other aborts its own, which is safe before the\ncommit, and serves its joiner next.\n- With three or more machines a host sends no inputs to a free slot\nbefore the join. They were never acknowledged, so they filled the queue\nand cut the joiner off (#1057).\n- A join that ended without a machine hearing of it no longer blocks\nlater joins.\n- Survivors compare activation frames per host. Before, a joiner that\nchanged to a host that is some frames behind had to wait for a serve\ntimeout.\n\n**Tests.** `tests/sessions/hot_join_mesh.rs` builds full sessions the\nway the docs say: every slot and host with 3 and 4 machines, two and\nthree joins at once, loss and jitter, a host that dies, a lost outcome,\na changed host, a raised input delay, and repeated rejoins. All of the\nfirst tests failed before the change, and each new rule was removed once\nto see a test fail. In the simulation every peer can now serve; the\nnightly tests passed with fresh seeds (15 of 15, before the last two\nbullets).\n\nThe pinned hot-join trace changed on purpose: 4 more frames confirm,\nbecause survivors are ready for the joiner earlier.\n\n**Packed size:** 562,177 → 562,984 bytes (+807).\n\nFixes #1250\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T00:31:40Z",
          "tree_id": "39f9ce1854baddbdf033cd68b7c758b34a3077b3",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/428ffbc5a9bcc9e728d90f6b7fcd0533120b53b9"
        },
        "date": 1798332385369,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 1",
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
            "value": 123,
            "range": "± 3",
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
            "value": 24,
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 5",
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
            "value": 128,
            "range": "± 2",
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
            "value": 190,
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
            "value": 251,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 359,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 520,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 159,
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
            "value": 202,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 273,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 329,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 414,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 474,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 586,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 784,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 320,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 464,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 654,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 788,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 440,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 712,
            "range": "± 39",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1024,
            "range": "± 69",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 8,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 781,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 810,
            "range": "± 17",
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
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 55978,
            "range": "± 212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 301651,
            "range": "± 1583",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 45009,
            "range": "± 200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 40670,
            "range": "± 257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 277958,
            "range": "± 1302",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 265799,
            "range": "± 1935",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 89707,
            "range": "± 404",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 483063,
            "range": "± 3916",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 517661,
            "range": "± 2173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2208214,
            "range": "± 82943",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 86815,
            "range": "± 299",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 91430,
            "range": "± 261",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 160833,
            "range": "± 444",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 302967,
            "range": "± 1706",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 106654,
            "range": "± 385",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 366911,
            "range": "± 2047",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 507334,
            "range": "± 1800",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 516940,
            "range": "± 1820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 896047,
            "range": "± 3220",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1667722,
            "range": "± 13029",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 583486,
            "range": "± 2057",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2019079,
            "range": "± 20307",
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
          "id": "5d7ae70f2b0ac5986e7abd78827b385b30b4b684",
          "message": "fix(sessions): an outage of about the disconnect timeout no longer ends the match for everybody (#1255) (#1277)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nPart of #1255. Before I could compare shorter timeouts, I measured\noutages, and found that an outage about as long as the disconnect\ntimeout often ended the match for **everybody**.\n\nWith three or more players, `ContinueWithout`, and an outage equal to\nthe timeout, 22 to 30% of the runs ended for all (timeouts of 0.7, 1 and\n2 s; 8% at 1.5 s).\n\n**Two causes**\n\n1. The cut-off player's timeouts fire a few milliseconds apart. After\nthe first one it still believed that it was in the majority, and asked\nfor the removal of a healthy player. If its network came back just then,\nthat request replaced the right one.\n2. A session that had halted still answered keepalives, so nobody timed\nit out and the others waited for its inputs forever.\n\n**Change**\n\n- A timeout waits while the majority depends on players that are silent\nas well. If they speak, the timeout counts. If they time out too, this\nsession is the one that is cut off. The wait is bounded, it asks silent\nplayers for a reply on every frame, and it never applies during a\nrunning removal.\n- A halted session repeats its goodbye, and the others remove it by the\nordinary vote. The votes and the certificate are unchanged.\n\n`docs/specs/coordinated-removal.md` has the reasoning (\"Who is cut off\",\n\"A halted player\").\n\n**Measured** (simulation, 1 s timeout, 90 runs for each of 3, 4 and 5\nplayers; \"stopped\" means that healthy players stopped too)\n\n| Trouble | Stopped before | Stopped now |\n| --- | ---: | ---: |\n| One player cut off | 38 of 270 | 0 |\n| One player hears nobody | 205 of 270 | 0 |\n| A second player also has a short outage | 37 of 270 | 0 |\n| Repeated short outages | 20 of 270 | 10 |\n| A crash, and a short outage of another player | 0 of 1,350 | 0 of\n1,350 |\n\n- Remaining players never disagreed with each other in the raw histories\nof the 66 runs of the new test. A removed player can have confirmed last\ninputs of its own that nobody received, as before.\n- 1,080 crash runs passed on the first version of this change. The\nlongest freeze after a crash is unchanged.\n\n**Other behaviour that changes**\n\n- **Two players:** if only one side timed out before the link returned,\nthe other used to wait forever. Now it hears the goodbye and plays on\nalone. That cannot split the match, because the halted side never plays\nagain.\n- **A liar that sends one player another last input:** that player halts\nand the others play on, if they are a majority with the coordinator.\nBefore, all halted.\n- **`halt_and_disconnect`** under `ContinueWithout`: the other players\nremove the caller and play on. Before, some of them halted too.\n\nA fresh reviewer tried to break the change twice and found two\nregressions and two gaps (a crash plus a short outage, a double loss\nwith 5 players, a player who had joined by hot-join, a network that\nreturns in one direction only). All are fixed, and their scenarios are\ntests now. Each rule was removed once to see a test fail.\n\nThe default timeout stays at 2 s. `docs/specs/protocol-review.md` has\nthe table for choosing another one.\n\n**Packed size:** 562,976 → 564,772 bytes (+1,796).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T02:19:51Z",
          "tree_id": "5974eaf8856d3ac6885dab3a0283f8856c1bc882",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5d7ae70f2b0ac5986e7abd78827b385b30b4b684"
        },
        "date": 1798338987901,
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
            "value": 84,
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
            "value": 114,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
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
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 1",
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
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 126,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 192,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 151,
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
            "value": 374,
            "range": "± 4",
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
            "value": 101,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 144,
            "range": "± 0",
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
            "value": 266,
            "range": "± 2",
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
            "value": 358,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 497,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 231,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 314,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 460,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 588,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 390,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 606,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 864,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 628,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 616,
            "range": "± 14",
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 40492,
            "range": "± 2391",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234667,
            "range": "± 1751",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 33562,
            "range": "± 65",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 29945,
            "range": "± 131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 217822,
            "range": "± 1956",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 202850,
            "range": "± 1180",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 64282,
            "range": "± 194",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 387979,
            "range": "± 1724",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 404170,
            "range": "± 2650",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1835540,
            "range": "± 94069",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 62273,
            "range": "± 257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 64401,
            "range": "± 452",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 117189,
            "range": "± 750",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 223274,
            "range": "± 1677",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 76308,
            "range": "± 599",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 268240,
            "range": "± 1425",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 395728,
            "range": "± 1527",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 418087,
            "range": "± 13098",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 720906,
            "range": "± 11441",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1402602,
            "range": "± 36898",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 453234,
            "range": "± 6224",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1587878,
            "range": "± 21236",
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
          "id": "bfb672673a58e56aa9b5c2a72c1159e085bdbe1e",
          "message": "refactor: move test-only and Kani-only code out of the shipped files, and test the input fingerprint (#1269, #1275) (#1278)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1269\nFixes #1275\n\n**#1269: test-only and proof-only code leaves the shipped files**\n\n- Methods that only tests use move to the tests file of their module,\nwhich the package leaves out.\n- Code that only Kani uses moves to files of its own\n(`kani_inline_vec.rs`, `kani_cell.rs`) and to the proof files.\n- `SyncTestSession` had two test-only constructors in its shipped file.\nWhile moving them I found that the real builder path did not report\nviolations during construction to the session's observer. It does now.\n\n**#1275: tests for the input fingerprint's untested paths**\n\nFour new tests: a reused slot gets its own tag, each seed gives its own\nsecret, an input that cannot be hashed ends only the comparison that\nneeds it, and the test helper that changes inputs. All 7 mutants I tried\nby hand are caught.\n\nA fresh reviewer checked the package builds, the test list and each new\ntest. Their three findings are fixed: the mutation exclusion of the\nmoved Kani files, a link rule that was too wide, and a missing CHANGELOG\nentry.\n\nThe released golden wire files are unchanged, and `cargo kani\n--only-codegen` passes.\n\n**Also: main is red since #1277.** The \"No Panics Check\" lane runs\nClippy on the library without `hot-join`, where a loop in\n`prepare_timeouts` did not use the key of the map. It iterates over the\nvalues now. No pull request check runs that combination.\n\n**Packed size:** 564,772 → 553,904 bytes (−10,868).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T02:42:48Z",
          "tree_id": "c6cbd65cefd347afd217d974cea722b2cb468ec2",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/bfb672673a58e56aa9b5c2a72c1159e085bdbe1e"
        },
        "date": 1798340217063,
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
            "value": 84,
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
            "range": "± 3",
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
            "value": 20,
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
            "value": 34,
            "range": "± 1",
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
            "range": "± 3",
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
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 131,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 195,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 167,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 248,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 386,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 113,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 146,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 144,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 199,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 274,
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
            "value": 374,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 514,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 228,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 312,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 459,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 596,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 402,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 612,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 895,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 625,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 613,
            "range": "± 28",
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 40969,
            "range": "± 119",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234438,
            "range": "± 1116",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 33741,
            "range": "± 735",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 30560,
            "range": "± 81",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 216256,
            "range": "± 835",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 202024,
            "range": "± 1122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 64747,
            "range": "± 205",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 390804,
            "range": "± 2172",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 397764,
            "range": "± 5604",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1777418,
            "range": "± 65382",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 62924,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 66039,
            "range": "± 225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 118693,
            "range": "± 514",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227627,
            "range": "± 1028",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 76605,
            "range": "± 285",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 267592,
            "range": "± 1218",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 394882,
            "range": "± 1420",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 420756,
            "range": "± 4021",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 710945,
            "range": "± 4049",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1339840,
            "range": "± 4696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 459581,
            "range": "± 3235",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1569594,
            "range": "± 10755",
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
          "id": "d4fab3b388157129916e29ed3776468b75b43ca7",
          "message": "test: catch the 8 mutants that #1276 and #1277 left (#1250, #1255) (#1280)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nThe mutation lane is red on main since #1276: it left 3 mutants that no\ntest caught, and #1277 left 5. This PR closes all 8.\n\n- **#1250, 3 mutants:** a new test covers which join of another host is\nkept and which one gives way. The third mutant changed nothing, because\ntwo hosts never have the same slot; the comparison is written so that it\ncannot occur.\n- **#1255, 5 mutants:** new tests for the exact limits of the outage\nrules, and for when a silence is reported.\n\nI applied each of the 7 mutants that change something by hand, and each\nmade a new or extended test fail. The behaviour of the library does not\nchange.\n\n**Packed size:** 553,904 → 553,903 bytes.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T03:39:33Z",
          "tree_id": "8d7a0396fc9bb1542bc1d99d9e2bb0c6018bfa3a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d4fab3b388157129916e29ed3776468b75b43ca7"
        },
        "date": 1798343642446,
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
            "value": 84,
            "range": "± 0",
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
            "value": 40,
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
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 74,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 96,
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
            "value": 129,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 195,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 233,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 379,
            "range": "± 12",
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
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 141,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 189,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 259,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 357,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 513,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 239,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 355,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 473,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 597,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 387,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 602,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 908,
            "range": "± 15",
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
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 636,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 629,
            "range": "± 11",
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 40914,
            "range": "± 373",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234127,
            "range": "± 1244",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 33342,
            "range": "± 206",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 29914,
            "range": "± 107",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 215721,
            "range": "± 769",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 200394,
            "range": "± 638",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 64058,
            "range": "± 460",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 386367,
            "range": "± 1591",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 393630,
            "range": "± 1965",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1752022,
            "range": "± 63995",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 62840,
            "range": "± 68",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 65699,
            "range": "± 279",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 117568,
            "range": "± 509",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 224008,
            "range": "± 637",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 76128,
            "range": "± 570",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 267234,
            "range": "± 396",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 389202,
            "range": "± 6949",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 407028,
            "range": "± 2634",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 711272,
            "range": "± 3366",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1326821,
            "range": "± 2947",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 449506,
            "range": "± 1688",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1546241,
            "range": "± 4246",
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
          "id": "144745b77d55f077d596555ec717b3e1ae9b3980",
          "message": "fix(sessions): play on when one player withholds its inputs from another (#1256) (#1285)\n\n## Description\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1256. One player could keep its inputs from one other player on a\nlink that stayed alive. Then nobody could confirm a frame, no timeout\nfired, and everybody stopped for good. The victim looked guilty.\n\n**Change:** the other players pass the missing inputs on. Nobody is\nblamed or removed for it.\n\n- A player that misses inputs which others report asks them for a copy\n(`InputRequest`, `RelayedInput`).\n- With four or more machines, two of them must send the same copy. So\none liar cannot forge an input.\n- With three machines, only one other can answer, so its copy counts\nafter 250 ms on top of a round trip. That player could forge a copy\nwhile an honest player is late. No rule can avoid both this and the\nstop: the victim sees exactly the same in both cases. The docs show why.\nSigned inputs (#1261) would solve it.\n- A copy can complete a removal that this session agreed to, but never\ncause one.\n\n`docs/specs/protocol-review.md` (\"Withheld inputs\") has the rule, its\nlimits and its cost.\n\n**Measured in the simulation**\n\n| | main | this PR |\n| --- | --- | --- |\n| Inputs, all input packets, all but 1 in 40, or only the reports\nwithheld from one player; 3 to 5 players; 0 to 150 ms; 0 to 5% loss;\n2,304 matches | the probes with 3, 4 and 5 players stop for good at\nframe 108 to 134 | all go on; longest freeze in play 0.67 s |\n| Another player crashes meanwhile | - | only that player is removed |\n| Usual match, 1% loss, equal links | - | not one request |\n| Packed crate | 553,904 bytes | 560,908 bytes (+7,004) |\n\n**What still stops a match:** inputs withheld from everybody or from all\nbut one of four or more machines, two liars together, and often a player\nthat joins within about two seconds after the withholding began. The\ndocs list these, and the last one is #1282.\n\n**Review:** a fresh reviewer tried to break the first version and found\nsix problems, among them a memory exhaustion by one packet and three\nways to stop the match in spite of the relay. All are fixed, or\ndocumented where they are limits. The same reviewer checked the fixes\nand found one more freeze during a join, which the last commit fixes.\n\n**Changed expectations:** one cross-architecture trace digest (packet\ncounts only, the confirmed frames are the same; also checked on i686)\nand two pacing rows of the severe 4-player path.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n`MessageKind` has two new variants. The wire format has two new messages\nin protocol version 6.\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: <spec/proof>` — the mapped test\n`simulation::withheld_input::a_crash_while_inputs_are_withheld_removes_only_the_crashed_player`\nis new and covers the relay next to a removal. No TLA+ model covers the\nrelay itself; an exhaustive unit test covers its voting rule with 2 to 6\nother machines.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** `tests/simulation/withheld_input.rs` (10\nsimulations), the rule in `input_relay/tests.rs`, six endpoint tests,\ncodec and golden packets. Eight hand-made mutants (single copy trusted\nwith four machines, reports ignored, a hidden removal ignored, pausing\nfor silence, a removal or a join, a short history, a joining player\ncounted as a helper) each fail a test.\n\n## Related Issues\n\nFixes #1256. Relates to #1261. Follow-ups: #1282, #1283, #1284.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T06:33:01Z",
          "tree_id": "2bba8d8b5ed371446e0e6003603658d37548a6b1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/144745b77d55f077d596555ec717b3e1ae9b3980"
        },
        "date": 1798354091454,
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
            "value": 84,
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
            "value": 112,
            "range": "± 2",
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
            "value": 20,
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
            "value": 34,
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
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 99,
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
            "value": 130,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 203,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 238,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 413,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 101,
            "range": "± 1",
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
            "value": 156,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 203,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 275,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 357,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 511,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 239,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 327,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 478,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 602,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 612,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 880,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 6,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 640,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 640,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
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
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 45391,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 265939,
            "range": "± 1146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 38123,
            "range": "± 195",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 33919,
            "range": "± 308",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 244190,
            "range": "± 1587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 229263,
            "range": "± 1065",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 78521,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 405595,
            "range": "± 1784",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 484899,
            "range": "± 1195",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1875798,
            "range": "± 64693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 76547,
            "range": "± 155",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 79828,
            "range": "± 193",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 137617,
            "range": "± 681",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 253710,
            "range": "± 1177",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 90194,
            "range": "± 341",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 297667,
            "range": "± 741",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 477208,
            "range": "± 1331",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 490822,
            "range": "± 1850",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 816033,
            "range": "± 3202",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1475559,
            "range": "± 3289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 533096,
            "range": "± 1371",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1738515,
            "range": "± 6056",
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
          "id": "3cf2bbb4b141df58d43a4ab51288e4ea0c44b8db",
          "message": "docs: trim the comments of the input queue and the sync layer (#593) (#1286)\n\n## Description\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nPart of #593. Shortens the comments of `src/input_queue/mod.rs` and\n`src/sync_layer/mod.rs`. No code changes: `scripts/dev/crate_size.py\nsame-tokens` finds the same code tokens in both files.\n\n| | main | this PR |\n| --- | --- | --- |\n| Packed crate | 553,904 bytes | 540,921 bytes (-12,983) |\n| Unpacked | 2,405,070 bytes | 2,360,611 bytes (-44,459) |\n\nMeasured against main at d4fab3b3.\n\nSome old comments were wrong, so these say something new now:\n\n- `InputQueue::head` is the slot of the next input, not of the newest\none.\n- The Z3 proofs live in `tests/verification/z3.rs`, not\n`tests/test_z3_verification.rs`.\n- `SyncLayer::max_prediction` holds the rollback window of a P2P\nsession, which can be twice the configured value (#1244).\n- `last_saved_frame` is the frame that was saved or loaded last.\n- `players_with_incorrect_predictions` has no limit for a NULL frame.\n\nA fresh reviewer checked every new comment against the code. It found 12\ninexact claims and four lost facts, and then one mistake in the fixes.\nAll are corrected.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>`\n- [ ] `waived: <reason + approver>`\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (comments only)\n- [ ] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (formatted; Clippy is left to\nCI)\n- [ ] I have run `cargo nextest run` and all tests pass (left to CI: the\ncode tokens are identical)\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\nRustdoc with warnings as errors (with and without private items), the\nrustdoc link check, the public API snapshot, and the docs contract tests\npass.\n\n## Related Issues\n\nPart of #593.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T06:50:17Z",
          "tree_id": "40285d9621c107a65b74016934abc3daf3b75d71",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3cf2bbb4b141df58d43a4ab51288e4ea0c44b8db"
        },
        "date": 1798355195055,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 20,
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
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 148,
            "range": "± 1",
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 82,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 217,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 189,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 275,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 428,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 134,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 166,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 276,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 323,
            "range": "± 11",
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
            "value": 552,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 245,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 338,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 506,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 647,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 136,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 567,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 955,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1407,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 7,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 727,
            "range": "± 41",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 719,
            "range": "± 25",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 104,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 338,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 55540,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 338952,
            "range": "± 1452",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 46319,
            "range": "± 1151",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 41273,
            "range": "± 299",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 308417,
            "range": "± 1700",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 285222,
            "range": "± 1503",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 97498,
            "range": "± 99",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 299830,
            "range": "± 1581",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 616649,
            "range": "± 2001",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1526270,
            "range": "± 32474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 95243,
            "range": "± 288",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 98422,
            "range": "± 587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 166067,
            "range": "± 382",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 309937,
            "range": "± 646",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 110604,
            "range": "± 316",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 355622,
            "range": "± 1203",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 607982,
            "range": "± 1691",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 643644,
            "range": "± 3810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1080383,
            "range": "± 10748",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1946115,
            "range": "± 6871",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 690393,
            "range": "± 2940",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2213231,
            "range": "± 7233",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "291196754+bot-auto-commit[bot]@users.noreply.github.com",
            "name": "bot-auto-commit[bot]",
            "username": "bot-auto-commit[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "329441cfeaa137e858137fe5e70f0d4ad93e6409",
          "message": "Prepare v0.17.0 release (#1288)\n\nAutomated preparation for Fortress Rollback v0.17.0.\n\nCloses #227\n\nThe weekly release workflow waits for CI, merges this PR, and dispatches\npublication.\n\nCo-authored-by: github-actions[bot] <github-actions[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-27T09:33:25Z",
          "tree_id": "31f2bc6578e3763be80906088ccdd17c91068832",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/329441cfeaa137e858137fe5e70f0d4ad93e6409"
        },
        "date": 1798365122052,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 105,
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 2",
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
            "value": 39,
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
            "value": 141,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 199,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 378,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 565,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 178,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 208,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 273,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 336,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 426,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 473,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 581,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 760,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 426,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 449,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 633,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 803,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 149,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 468,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 731,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1069,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 7,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 778,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 779,
            "range": "± 17",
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
            "value": 42,
            "range": "± 0",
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
            "value": 351,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 63126,
            "range": "± 878",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 343699,
            "range": "± 1062",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 51595,
            "range": "± 815",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 45933,
            "range": "± 469",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 319542,
            "range": "± 1873",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 297765,
            "range": "± 1388",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 111911,
            "range": "± 462",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 505621,
            "range": "± 6249",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 632348,
            "range": "± 2425",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2297325,
            "range": "± 55585",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 108712,
            "range": "± 677",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 111752,
            "range": "± 869",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 191657,
            "range": "± 7473",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 347540,
            "range": "± 1187",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 128495,
            "range": "± 1582",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 414329,
            "range": "± 1626",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 627809,
            "range": "± 4779",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 630007,
            "range": "± 4130",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1054966,
            "range": "± 5964",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1891641,
            "range": "± 16724",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 695928,
            "range": "± 4105",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2286286,
            "range": "± 60468",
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
          "id": "e64bfe3b04592a93c61b51c6f4535c2c186a3e91",
          "message": "fix(sessions): one player cannot stop another with a false report of a removal (#1283) (#1289)\n\n## Description\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1283. Each input packet says which players its sender counts as\nremoved. A session that heard of a removal only this way halted at once.\nSo one player could stop another one with a false report, and the others\nthen removed the victim.\n\n**Change:** under `ContinueWithout`, one player's word raises a\nsuspicion and nothing more (\"suspected / exposed\", as in PeerReview and\nSWIM).\n\n- A report counts at once if this session removed the player itself, or\nif a second machine reports the same.\n- Otherwise the peer's last honest report stays in place for a moment.\nIf the named player is still heard 200 ms after the report arrived, the\nreport is refuted, and that peer holds no frame back any more.\n- A report about this session itself is refuted at once.\n- A report that names an earlier last frame than the agreed one is\ncorrected. It would block the next join otherwise.\n\n`docs/specs/coordinated-removal.md` (\"False reports of a removal\") has\nthe rule and why it is safe with 3, 4, 5 and more players. A safe rule\nexists for 3 players, because every removal among three needs the vote\nof this session. With 2 players there is no third player to lie about.\n\n**Measured in the simulation**\n\n| | main | this PR |\n| --- | --- | --- |\n| One player lies to one or to all others, 3 to 5 players, 0 to 150 ms,\n0 to 5% loss, also with a crash or a join; 3,024 matches | the victim\nhalts (3 players: frames 666, **120**, 668) | none stops, none ends\nwrong |\n| Longest freeze by the lie | for good | 0.2 s; next to a join 0.8 s,\nagainst 0.5 s without a lie |\n| The player that joins lies (288 matches), or a lie begins while\nsomebody joins (2,592) | - | none stops |\n| A liar names too low a last frame for a removed player, and another\nplayer rejoins; 4 and 5 players | the rejoined player stops, or never\ngets in | it plays on like in the honest match |\n| Honest matches, also with crashes: 324 | - | frames, events, freezes,\nbytes and packets are identical, so real removals are not slower |\n| 16 players, debug build, one long test | 12.8 s | 13.4 s |\n| Packed crate | 549,599 bytes | 552,225 bytes (+2,626) |\n\n**Review:** a fresh reviewer tried to break the first version. In five\nrounds they found five holes in or near this change. All are fixed, and\nall but the one in the docs have a test:\n\n- A player that had just joined could still stop the others on a slow\nlink.\n- One place in the safety argument of the docs was wrong.\n- One of my fixes could take an aborted join for a committed one.\n- One wrong last frame could stop a player that joined later. Main has\nthis hole too.\n- One wrong last frame right before an aborted join could move the\nagreed cut.\n\nA sixth one is older and needs a model first: #1294.\n\nTwo older tests staged such a wrong frame and pinned the halt. They now\nstage it for a slot without an agreed cut, where the halt is still\nright.\n\n**What still stops a match:** two liars together. An explicit\n`remove_player` of one player is still carried out by the others without\na check of their own (#1290).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: <spec/proof>` — the mapped test\n`simulation::false_removal::a_real_removal_after_a_false_report_of_it_works`\nis new and covers the removal protocol next to a lie. No TLA+ model\ncovers false reports.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: the simulation tests fail on main, without the frame\ncorrection, and with the first version's rule for new players\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run`: all but one passed. That one timed\nout on the busy machine, and passes alone in 15 s.\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/simulation/false_removal.rs`: lies to one and to all, a real\nremoval after a lie, a join in the slot, a new player that lies, and a\nwrong last frame.\n- `src/sessions/p2p_session/removal_reports/tests.rs`: each rule alone.\n- `npeer_post_capture_freeze_readjust_aborts_serve_fail_closed` and\n`npeer_quad_committed_joiner_fold_below_snapshot_baseline_fails_closed_for_rejoin`\nstage a slot without an agreed cut.\n- `an_aborted_join_is_not_taken_for_a_committed_one` and\n`a_wrong_frame_before_an_aborted_join_does_not_move_the_agreed_cut`.\n\n**Manual testing performed:**\n\n- The sweeps and the comparison with main in the table.\n\n## Related Issues\n\nFixes #1283. Relates to #1245, #1261.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T19:36:27Z",
          "tree_id": "29bff231b538f487652447fb35738881bfb58af4",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e64bfe3b04592a93c61b51c6f4535c2c186a3e91"
        },
        "date": 1798401026223,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 71,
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
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 91,
            "range": "± 7",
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 34,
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
            "value": 53,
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
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 227,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 56,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 81,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 74,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 131,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 169,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 213,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 254,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 308,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 190,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 270,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 366,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 61,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 369,
            "range": "± 56",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 615,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 923,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 477,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 472,
            "range": "± 6",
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
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 210,
            "range": "± 41",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33432,
            "range": "± 123",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 185280,
            "range": "± 509",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28280,
            "range": "± 1954",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25041,
            "range": "± 106",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 171085,
            "range": "± 384",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 160607,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 58181,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 356753,
            "range": "± 3304",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 340030,
            "range": "± 10462",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1583260,
            "range": "± 112478",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 57193,
            "range": "± 590",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 59166,
            "range": "± 453",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 100535,
            "range": "± 2360",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 183426,
            "range": "± 22980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 69293,
            "range": "± 4889",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 214520,
            "range": "± 8505",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 337004,
            "range": "± 1359",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 342775,
            "range": "± 1013",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 581556,
            "range": "± 3941",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1041487,
            "range": "± 7396",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 377157,
            "range": "± 1140",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1217524,
            "range": "± 51946",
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
          "id": "bb17f427d2401895da22c17d3b33d7e6966cfc67",
          "message": "feat(sessions): pace the game smoothly instead of freezing it (#1247) (#1295)\n\n## Description\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nCloses #1247. When one player runs ahead, `WaitRecommendation` asks the\ngame to skip 3 or more frames at once. That is a visible freeze of 50 ms\nor more. And a lead below 3 frames is never corrected, so the player\nahead does most of the rollback work.\n\n**New:** `P2PSession::paced_frame_time(frame_time)` returns the time\nthat the next frame should take. It is up to 5% longer while this player\nruns ahead of the middle of the others, and never shorter. The event\nstays, so nothing changes for a game that does not use the new method.\n\n**Measured** in the simulation, 60 frames per second, 30 ms one way:\n\n| Match | Pacing | Longest freeze (frames) | Rollbacks/min |\nRe-simulated frames/s, most and fewest |\n| --- | --- | ---: | ---: | ---: |\n| 2 players, 60 and 59.94 Hz | event | 3 | 200 | 12.1 and 3.1 |\n| | paced | 1 | 252 | 7.6 and 6.9 |\n| 2 players, 60 and 59 Hz | event | 3 | 165 | 14.9 and 1.4 |\n| | paced | 1 | 216 | 11.1 and 3.2 |\n| 3 players, 20 ms one way round and 50 ms the other | event | 3 | 475 |\n17.8 and 15.9 |\n| | paced | 1 | 497 | 16.9 and 16.5 |\n| 4 players, clocks up to 0.2% apart | event | 3 | 573 | 28.5 and 10.5 |\n| | paced | 1 | 693 | 21.9 and 17.2 |\n\nHow often it happens with the event: 1.5 waits per minute at a clock\ndifference of 0.1%, 30 per minute at 1.7%. All 13 cases are in\n`docs/tuning.md`.\n\n**The price:** up to 40% more rollbacks in total, because no player runs\nso far behind any more that it never has to predict. The busiest player\nhas less work in every row. With 8 players and one that is 5% too slow,\nthe event does better; the docs say so.\n\n**Packed crate:** 552,225 bytes before, 553,359 after.\n\n**Review:** a fresh reviewer found that the first version made three or\nmore players slow down for each other for good (63 waits per minute).\nThe pace now follows the middle of the leads, and a test holds that.\nThey also found a rounding error and several wrong sentences in the\ndocs, all fixed.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: with the largest lead instead of the middle,\n`players_do_not_slow_down_for_each_other_for_good` fails with 63 waits\nper minute\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/simulation/pacing.rs`: paced games never freeze for more than\none frame and share the rollbacks, equal players do not wait for each\nother, and the full table (ignored; the command is in the docs).\n- Unit tests for the pace, its limits, the middle of the leads and the\nrounding.\n\n**Manual testing performed:**\n\n- The table in the docs is the output of the committed code.\n\n## Related Issues\n\nCloses #1247.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T20:12:43Z",
          "tree_id": "9db1380c5b6c3d60837e19fb1e2edea8ee88ff9b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/bb17f427d2401895da22c17d3b33d7e6966cfc67"
        },
        "date": 1798403282295,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 105,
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 39,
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
            "value": 96,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 3",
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
            "value": 285,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 363,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 559,
            "range": "± 11",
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
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 208,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 273,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 329,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 427,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 472,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 581,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 782,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 320,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 478,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 667,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 820,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 110,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 157,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 446,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 723,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1067,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 8,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 850,
            "range": "± 58",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 884,
            "range": "± 43",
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
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 113,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 349,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 64329,
            "range": "± 333",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 351865,
            "range": "± 1798",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 54176,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 47274,
            "range": "± 197",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 322309,
            "range": "± 1209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 302642,
            "range": "± 3009",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 113703,
            "range": "± 721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 509577,
            "range": "± 5014",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 654811,
            "range": "± 13663",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2329037,
            "range": "± 56545",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 110172,
            "range": "± 722",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 114505,
            "range": "± 892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 190453,
            "range": "± 818",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 347995,
            "range": "± 1335",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 130900,
            "range": "± 2034",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 421942,
            "range": "± 2008",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 641722,
            "range": "± 2964",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 644982,
            "range": "± 3552",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1082679,
            "range": "± 6587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1941125,
            "range": "± 11709",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 722431,
            "range": "± 5890",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2333632,
            "range": "± 16970",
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
          "id": "79788609b767b05d6af922f6a92fd04a4ea3001a",
          "message": "fix(sessions): fewer needless relay requests, a limit for floods, and three CI fixes (#1284, #1254, #1273, #1281) (#1296)\n\n## Description\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nPerformance and issue debt: #1284, the untested relay code of #1285 and\n#1287, and #1254, #1273 and #1281.\n\n### #1284: needless requests, and floods\n\n- **Useless requests.** Copies of inputs help nothing if they arrive\nlater than the inputs. A player now remembers that across short gaps,\nand asks only every 200 ms. It asks at full speed again when an author\nhas just fallen silent, so a liar gains little by making the others slow\nfirst.\n- **Floods.** Each player answers another one at most 160 times per\nsecond and author at 60 frames per second, and 8 times at once after a\npause. An honest player asks at most half as often.\n\n| Simulated, 11 seconds | main | this PR |\n| --- | ---: | ---: |\n| 3 players, one link 250 ms, the others 10 ms: requests | 392 | 270 |\n| The same: traffic of all | 140 KiB | 135 KiB |\n| 5 players, 250 ms and 60 ms, 5% loss: requests | 457 | 457 |\n| 1,728 matches with withheld inputs: confirmed frames | 605.9 | 606.0 |\n| The same: refused frames | 33.4 | 33.4 |\n| The same: longest freeze | 40 steps | 40 steps |\n| Answers to a flood, polled 1,000 times per second for 10 s | 10,000 |\n1,607 |\n\nWith four or five players and one slow link the requests are not\nneedless: the copies arrive first, and twice as many frames get\nconfirmed. So nothing changes there. The other cases of #1284 stay open\nin the issue.\n\n### Tests for the relay\n\nThe mutation lane of #1285 and #1287 left 2 missed and 42 timed-out\nmutants in this code. The task for this PR named 14 missed ones, but the\nreports of the two runs list only these. I put them and those of the new\nrules behind a switch in one build, 55 in total, and ran the tests\nagainst each. At first 19 of 49 survived, and later 3 in the new rules.\nNew tests catch all but 3. Those change nothing that can be seen: a\nlimit that applies one instant later (twice), and a timer that starts\nand resets itself.\n\n### CI\n\n- #1254: quiet greps no longer lose a match at random under `pipefail`,\nwith a test that finds new ones.\n- #1273: CI and the dev container install one fixed, checked release of\nactionlint.\n- #1281: the marker that skips loom-only code in the mutation lane works\nnow. The lane has 7,048 mutants instead of 7,109.\n\n- The benchmark smoke test failed at random since #1287, last in the\nmerge group of #1289: its setup polled two sessions 64 times without\nwaiting, and a repeated ready message needs time to pass. It uses a\nmanual clock now. 3 of 30 runs failed before, 0 of 30 after.\n\n**Packed crate:** 553,359 bytes before, 553,664 after.\n\n**Review:** a fresh reviewer showed that my first limit, 64 KiB per\nsecond, slowed honest players with large inputs, and that a liar could\nuse the memory of useless requests. Both rules are replaced.\n\nAlso removes the finished queue #580 from `PLAN.md`.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: see \"Tests for the relay\"\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `src/sessions/p2p_session/input_relay/tests.rs`,\n`src/network/protocol/tests.rs`, `tests/simulation/withheld_input.rs`,\nand script tests for the three CI fixes.\n\n**Manual testing performed:**\n\n- The measurements in the table. Not run here: the build of the dev\ncontainer image and the actionlint archive for arm64.\n\n## Related Issues\n\nFixes #1254, fixes #1273, fixes #1281. Relates to #1284, #1256, #1252.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-27T20:49:09Z",
          "tree_id": "3f883cefbae41537be6a9e35678669667f5bcd84",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/79788609b767b05d6af922f6a92fd04a4ea3001a"
        },
        "date": 1798405603581,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 87,
            "range": "± 4",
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
            "value": 26,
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
            "value": 110,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 34,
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
            "value": 74,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 103,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 89,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 132,
            "range": "± 2",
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
            "value": 168,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 252,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 389,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 120,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 147,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 207,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 270,
            "range": "± 3",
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
            "value": 371,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 501,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 251,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 333,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 472,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 603,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 100,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 145,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 630,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 881,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 6,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 685,
            "range": "± 38",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 724,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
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
            "value": 98,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 304,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49258,
            "range": "± 592",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 284637,
            "range": "± 7345",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 40422,
            "range": "± 640",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 36531,
            "range": "± 547",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 252042,
            "range": "± 3814",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 240797,
            "range": "± 2658",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 83409,
            "range": "± 1773",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 413752,
            "range": "± 6998",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 509579,
            "range": "± 23046",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1960592,
            "range": "± 85869",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 84084,
            "range": "± 873",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 86731,
            "range": "± 891",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 152036,
            "range": "± 2181",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 279945,
            "range": "± 5120",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 97937,
            "range": "± 1199",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 325410,
            "range": "± 4158",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 515262,
            "range": "± 9913",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 518264,
            "range": "± 5058",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 880162,
            "range": "± 15173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1586537,
            "range": "± 17752",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 570765,
            "range": "± 7384",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1820723,
            "range": "± 19349",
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
          "id": "86f8fa7a93e13f0770016ed2542476a6e05857f1",
          "message": "fix(sessions): spectators play on when a connected player is removed (#1304) (#1315)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1304, which turns `CI - Network Tests (Nightly)` red. When a\nplayer who was still connected was removed, spectators often lost the\nstream (`SpectatorDivergence`) or stood still. Now they play on with the\nplayers who are left.\n\nThe cause in the issue was only suspected. It is right, and there are\ntwo ways into it. A spectator cannot take a frame back, so a host may\nsend only frames that no later agreement can change. That was broken\nbecause:\n\n1. **Survivors promised one thing and reported another.** After a\nsurvivor sent its inventory for the removal, it went on reporting newer\ninputs of the leaving player. That player took them as held by everybody\nand sent them to its spectators. The agreed cut came from the\ninventories, and was earlier.\n2. **A session counts its own inputs as final when it makes them.** It\nsent them to spectators before any other player had them.\n\nThe changes:\n\n- During a removal, a survivor reports no receipt past its inventory\n(`ReportedStatus`).\n- A host sends spectators only frames for which every connected player\nreports the host's own inputs.\n- A halted host says goodbye to its spectators, so they stop waiting for\nit, but first delivers the frames already sent to them.\n\n### Cost: more delay for some spectators\n\nMean frames that a spectator is behind the live player, two players:\n\n| One-way delay | main | this PR |\n| ---: | ---: | ---: |\n| 4 ms | 4.3 | 5.7 |\n| 25 ms | 7.0 | 9.9 |\n| 50 ms | 10.5 | 14.3 |\n| 100 ms | 15.0 | 22.6 |\n| 200 ms | 15.0 | 22.9 |\n\nWith 3 and 4 players on equal links nothing changes (within about 0.3\nframes). A host that is farther from the others than they are from each\nother also trails more: from 5 to 8 frames at 60 ms, and from 9 to 16 at\n120 ms. Players are not affected.\n\nIn a match of two, spectators also miss the last few frames when the\nhost halts (1 at 4 ms, 3 at 40 ms, 7 at 100 ms). I tried to send them,\nand review showed that this brings the bug back: after a timeout, a host\ncannot tell \"the other one crashed\" from \"the others removed me\".\n\n## Root cause\n\n- **Class:** something was told as final that a later agreement could\nstill change.\n- **Other places:** `confirmed_frame()` and the replay of the *removed*\nplayer's own session still contain its inputs after the cut. They\ndescribe what that session simulated, and the spec now says so. When the\nlast two players remove each other, there is no single match to follow;\nthat is also in the spec.\n- **Guard:** endpoints accept only the type `ReportedStatus`, so a new\nplace that reports receipts cannot forget the limit. Sweeps over many\nmoments and seeds, and a soak with rejoins on 8 seeds, replace the one\nlucky seed.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `updated:\nspectator_plays_on_when_one_of_3_connected_players_is_removed` is\nregistered for the six affected components. `set_input_delay` is mapped.\n`drive_frame` is on the list of explained exceptions, because existing\ntests forbid mapping it.\n\n## Checklist\n\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\nEach part of the fix switched off, one at a time, makes tests fail: the\nlimit on reports, the rule for own inputs, the goodbye, and the final\nframes before it.\n\n- Full suite with `tokio,json` on all targets passes. Clippy is clean in\nthree feature sets.\n- The unchanged 4,000,000-frame nightly soak passes in release mode.\n- A separate fuzz test by a reviewer (2 to 5 machines, overlapping\nremovals, one-way cuts, loss): 360 of 600 seeds were flagged before the\nfix (a few may be false alarms), 7 of 7,000 after it. Six of the seven\nwere read, and in all six the last two players removed each other.\n\nExisting expectations that changed, with the reason in each place:\n\n- `fleet.rs`: an isolated host that halts now says goodbye, so its\nspectator follows the majority. The hot-join trace digest moved; the\nsame frames confirm.\n- `spectator.rs`: one host gets a longer timeout, because a halted host\nnow leaves its spectators.\n- `oracle.rs`: the limit on repeated failures is now per observer, so it\nreports more, not less.\n\nPacked size: 553,662 → 555,559 bytes (+1,897).\n\n**Rollback:** revert this PR. No wire format changed.\n\n## Related Issues\n\nFixes #1304. Relates to #1313.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-29T22:57:27Z",
          "tree_id": "01837647e861787a77aa7ff8748c3a7ce99c7b82",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/86f8fa7a93e13f0770016ed2542476a6e05857f1"
        },
        "date": 1798585880852,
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
            "range": "± 1",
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
            "value": 100,
            "range": "± 8",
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
            "value": 15,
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
            "value": 14,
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 57,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 118,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 113,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 157,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 222,
            "range": "± 3",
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
            "value": 81,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 73,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 153,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 180,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 209,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 253,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 311,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 160,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 205,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 298,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 361,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 81,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 380,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 615,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 963,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 468,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 483,
            "range": "± 14",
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
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 66,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 211,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33607,
            "range": "± 116",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190529,
            "range": "± 1307",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28203,
            "range": "± 328",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24798,
            "range": "± 67",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 174534,
            "range": "± 1984",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 163458,
            "range": "± 11694",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 58407,
            "range": "± 370",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 355127,
            "range": "± 2474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 350360,
            "range": "± 2056",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1625403,
            "range": "± 44597",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 56919,
            "range": "± 151",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 58525,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 100246,
            "range": "± 368",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 187590,
            "range": "± 643",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 66449,
            "range": "± 412",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 213987,
            "range": "± 1480",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 344428,
            "range": "± 2302",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 350349,
            "range": "± 4632",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 590111,
            "range": "± 1705",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1066411,
            "range": "± 4389",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 385227,
            "range": "± 17350",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1227372,
            "range": "± 8302",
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
          "id": "4bdf42c0324f649190d49d725325c93775a4c2a3",
          "message": "fix(sessions): one false message no longer stops or splits a removal (#1305) (#1318)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nWhile a crashed player is removed, one false message of one player could\nstop the others, and in a few cases split the match. This PR closes that\nfor every message of a removal, not only for `DropCommit`.\n\n**Before the fix, in full matches with a real crash:** on main, one\nfalse message stopped honest players with 3, 4 and 5 players. The review\nof the first version then found lies that split a match of 4. Those are\nclosed too.\n\n**The rules now** (`docs/specs/coordinated-removal.md`, \"A dishonest\nsurvivor\"):\n\n- Each player speaks only for itself. What somebody passes on counts\nonly if its author is not heard.\n- A certificate needs the word of two players, or of a leader.\n- Inputs need a witness. A second player must confirm a digest of *all*\ninputs that somebody hands over, not only of the last one.\n- A vote that nobody can check counts for 1 s, or if its voter shows the\ninputs.\n- Nobody waits long: who claims something and does not show it within\nabout 0.5 s is left out.\n- If two survivors lose each other and each removes the other, only one\ncan win. The review found honest matches of 5 that split there; fixed in\nthis PR.\n\n**What one liar can still do:**\n\n| Players | One liar |\n| ---: | --- |\n| 3 | can stop the match, but not split it. The TLA+ model shows that no\nsafe rule exists |\n| 4 | can stop it if it leads and names two possible cuts, or if it\nhands false inputs to a player that lacks some, or if the two others do\nnot hear each other for about 0.7 s, or, if a *connected* player is\nremoved, by a second removal that it invents. It can **split** it if\nthey do not hear each other for 1.2 s or more |\n| 5 or more | can stop it if a player also cannot hear another one for\nabout 0.7 s, or, if a *connected* player is removed, by a second removal\nthat it invents while it leads (30 of 120 attacks, on main 120 of 120).\nOne of 576 attacks with an outage of 1.8 s split the match |\n\n**Not fixed, with 4 or more players:** if the liar alone has the last\ninputs, it can give different ones to different players, and the match\nsplits. A vote covers only the last input, so nobody notices an earlier\none. Main has the same bug. The fix is the first step in #1317.\n\nThese are filed in #1317. On main, the same false inputs split a match\nwithout any outage.\n\n**A choice I made:** with 4 players, a survivor that lacks inputs and\nhears only one other player cannot tell whether that one lies. Waiting\nuntil the third player times out would end honest matches with a cut\nlink. So it waits 1.5 s, and then believes what it has. Only signed\ninputs would remove this choice (#1261).\n\n**Honest matches**, 500 seeds for each kind, against main:\n\n| | Froze more than 20 frames longer | More than 20 frames shorter |\nMean |\n| --- | ---: | ---: | ---: |\n| A crash | 0 | 0 | +0.3 frames |\n| A crash, and some miss the last inputs | 0 | 0 | +0.6 |\n| A connected player is removed | 0 | 0 | −0.2 |\n| The same, and two survivors do not hear each other for a while (1,000\nseeds) | | | −3.9 |\n| Two crashes | 3 | 3 | +0.2 |\n| Crash and outage: towards one player | 10 | 52 | −6.3 |\n| Crash and outage: from one player | 11 | 13 | −0.7 |\n| Crash and outage: one-way link | 2 | 3 | +0.1 |\n| Crash and outage: partition | 10 | 18 | −1.8 |\n| Crash, missed inputs, and two survivors lose each other **for a\nwhile** | **26** | 2 | +3.1 |\n| The same **for good** | 26 | 28 | +0.1 |\n\n- **A normal removal is as fast as before:** at most 17 frames longer in\n1,500 matches.\n- **One case gets slower:** a crash and a lost link between two\nsurvivors within the same 2 seconds, mostly with 4 players. In 5% of\nthese matches the freeze is about a second longer. The reason is the\nwait of 1.5 s above.\n- No match split between living players. A longer run of the last two\nkinds and of missed inputs (2,500 seeds each) found none either.\n\n**Size:** packed 555,562 → 571,438 bytes (+2.8%).\n\nThe wire layout is unchanged: the new digest uses an existing message in\na way that older players ignore.\n\n## Root cause\n\n- **Class:** one player's word was acted on without a second source\n(#1307).\n- **Other places:** every field of `DropPrepare`, `DropReport`,\n`DropCommit`, `DropBackfill` and `DropAbort` is now tested. The other\nmessages (`ReactivateSlot`, `QualityReport`, …) are listed in #1307,\nwhich stays open.\n- **Guard:** `src/network/removal_lies.rs` changes each field of each\nremoval message. It names every field without `..`, so a new field does\nnot compile until it has a lie. This is the start of #1307.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `updated: specs/tla/RemovalCertificateAgreement` — the model\ncovers a lying coordinator, a lying voter, and two votes of three; the\nmanifest maps the new functions\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: the configurations with one vote of two, and with two votes of\nthree plus a liar, must find a split. The model leaves out votes that a\nliar passes on in the name of others; the simulations cover them\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n- `tests/simulation/removal_lie.rs`: each lie, each liar and victim, 3\nto 5 players, with a real crash. Every second match also has a player\nthat misses the last inputs.\n- Nightly: the same with more seeds, and a liar that tells two players\ntwo different cuts.\n- Each new rule was broken by hand; a unit test or simulation fails for\neach.\n- Attacks that are not in the repository (3 seeds for each liar and\nvictim, 4 to 6 players): no split without an outage, or with outages of\n0.5 and 1 s. With 1.6 s and 4 players, false inputs split 5 to 7 of 18\nmatches; 5 and 6 players never split.\n\n## Related Issues\n\nFixes #1305\nRelates to #1307, #1245, #1279\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-30T19:16:41Z",
          "tree_id": "333824bf4edfd2eae208fb8e4862e80e923f5484",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4bdf42c0324f649190d49d725325c93775a4c2a3"
        },
        "date": 1798659105821,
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
            "range": "± 2",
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
            "value": 105,
            "range": "± 8",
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
            "value": 27,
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
            "value": 49,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 56,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 61,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 80,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 124,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 187,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 252,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 85,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 96,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 135,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 194,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 223,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 265,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 331,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 173,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 221,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 303,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 389,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 86,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 392,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 649,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 974,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 506,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 532,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 223,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35494,
            "range": "± 1930",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 198710,
            "range": "± 11695",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30062,
            "range": "± 281",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 26355,
            "range": "± 213",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 182794,
            "range": "± 7323",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 174495,
            "range": "± 2952",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 61358,
            "range": "± 591",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 379082,
            "range": "± 70467",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 363405,
            "range": "± 5459",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1697527,
            "range": "± 159257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 60683,
            "range": "± 742",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 61172,
            "range": "± 2369",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 105881,
            "range": "± 1563",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 195367,
            "range": "± 8728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 69765,
            "range": "± 4521",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 220031,
            "range": "± 3153",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 351598,
            "range": "± 4864",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 352535,
            "range": "± 4528",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 603693,
            "range": "± 18382",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1088919,
            "range": "± 15173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 387993,
            "range": "± 6253",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1246685,
            "range": "± 23220",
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
          "id": "40d4953814f1f2b8f493267938ea042914d9a839",
          "message": "test(simulation): build on Rust 1.86 again (#1305) (#1323)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n`main` is red: `MSRV Check` fails since #1318 ([run\n52822590371](https://github.com/Ambiguous-Interactive/fortress-rollback/actions/runs/52822590371)).\nOne test keeps a reference to a temporary value inside\n`Some((&[pair][..], …))`. New Rust versions keep that value alive for\nlong enough, Rust 1.86 does not. Now the value has its own `let`.\n\nOnly a test is affected. The library itself builds on 1.86.\n\n## Root cause\n\n- **Class:** a check that runs only after the merge (#1311). The PR\nchecks of #1318 were green, because none of them builds with the oldest\nsupported Rust.\n- **Other places:** all targets build on 1.86 now, with the default\nfeatures and with `--workspace --features tokio,json`.\n- **Guard:** the existing `MSRV Check`. Whether it should block a merge\nis the open question in #1311. It took 56 s here.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Testing\n\n- Red on main: `RUSTUP_TOOLCHAIN=1.86 cargo check --all-targets` fails\nwith E0716. Green here.\n- The changed test passes, and Clippy has no warnings.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-30T19:53:23Z",
          "tree_id": "0b90602b6206e2896513fec78ef1a1593520c3d1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/40d4953814f1f2b8f493267938ea042914d9a839"
        },
        "date": 1798661488661,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 103,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 2",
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
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 112,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 218,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 189,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 275,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 427,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 136,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 188,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 227,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 295,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 326,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 405,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 548,
            "range": "± 39",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 245,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 343,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 512,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 652,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 100,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 574,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 950,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1398,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 46,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 6,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 730,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 814,
            "range": "± 28",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 101,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 317,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 57781,
            "range": "± 541",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 358777,
            "range": "± 1529",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 48114,
            "range": "± 253",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 43111,
            "range": "± 489",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 327541,
            "range": "± 2639",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 307173,
            "range": "± 6986",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 101444,
            "range": "± 292",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 301252,
            "range": "± 1754",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 663926,
            "range": "± 12485",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1576761,
            "range": "± 30750",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 98960,
            "range": "± 264",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 101060,
            "range": "± 622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 171920,
            "range": "± 6863",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 319405,
            "range": "± 1517",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 115433,
            "range": "± 632",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 368323,
            "range": "± 721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 655674,
            "range": "± 4683",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 696857,
            "range": "± 4323",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1148974,
            "range": "± 20394",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 2053945,
            "range": "± 10991",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 730038,
            "range": "± 3617",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2369828,
            "range": "± 13781",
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
          "id": "cdae44a0b6b8435516aa52652af08323397a9fd7",
          "message": "fix(protocol): long links lose no frames (#1306) (#1324)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nGames on long links lost up to more than half of their frames. A\nreceiver kept only as many received inputs as the prediction window is\nlong. But the sender writes each packet as a difference to an input that\nwas confirmed about one round trip ago. If the receiver had thrown that\ninput away already, it could not read the packet, and waited for a new\none.\n\nNow a receiver keeps received inputs for as long as the sender can still\nrefer to them: down to the oldest input that it has confirmed to the\nsender.\n\n**Why lockstep (window 0) was slow too:** it is the same bug. With a\nwindow of 0 the receiver kept one input, so nearly every packet on a\nlonger link was unreadable. With 3 or more players lockstep also needs\nan input delay of one round trip plus 2 frames; the docs now say so.\n\n### Frames played, in % of 700 steps, no loss (before → after)\n\n| Players | Window | 50 ms | 100 ms | 200 ms | 300 ms | 400 ms |\n| ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n| 2 | 0 | 84 → **97** | 64 → **93** | 56 → **92** | 51 → **89** | 47 →\n**85** |\n| 2 | 2 | 97 | 93 → **94** | 61 → **92** | 53 → **89** | 48 → **86** |\n| 2 | 4 | 97 | 94 | 84 → **93** | 59 → **89** | 54 → **86** |\n| 2 | 8 | 97 | 94 | 93 | 89 → **90** | 75 → **86** |\n| 4 | 0 | 76 → **95** | 37 → **91** | 42 → **89** | 43 → **86** | 42 →\n**81** |\n| 4 | 2 | 97 | 53 → **93** | 41 → **74** | 35 → **63** | 32 → **56** |\n| 4 | 4 | 97 | 93 | 54 → **91** | 43 → **79** | 38 → **69** |\n| 4 | 8 | 97 | 93 | 92 | 88 | 55 → **84** |\n| 8 | 0 | 76 → **95** | 37 → **91** | 42 → **89** | 43 → **86** | 42 →\n**81** |\n| 8 | 2 | 97 | 53 → **93** | 41 → **74** | 35 → **63** | 32 → **56** |\n| 8 | 4 | 97 | 93 | 54 → **91** | 43 → **79** | 38 → **69** |\n| 8 | 8 | 97 | 93 | 92 | 88 | 55 → **84** |\n\n### The same with 2% loss\n\n| Players | Window | 50 ms | 100 ms | 200 ms | 300 ms | 400 ms |\n| ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n| 2 | 0 | 77 → **97** | 52 → **93** | 49 → **92** | 49 → **89** | 47 →\n**85** |\n| 2 | 2 | 97 | 57 → **94** | 48 → **92** | 53 → **89** | 48 → **86** |\n| 2 | 4 | 97 | 94 | 56 → **93** | 59 → **89** | 54 → **86** |\n| 2 | 8 | 97 | 94 | 93 | 90 | 75 → **86** |\n| 4 | 0 | 48 → **93** | 33 → **84** | 37 → **85** | 36 → **82** | 39 →\n**78** |\n| 4 | 2 | 94 | 50 → **86** | 39 → **70** | 33 → **59** | 30 → **52** |\n| 4 | 4 | 95 | 89 | 52 → **89** | 41 → **75** | 36 → **65** |\n| 4 | 8 | 95 | 89 | 90 | 82 → **86** | 55 → **82** |\n| 8 | 0 | 49 → **91** | 32 → **76** | 35 → **74** | 35 → **77** | 33 →\n**73** |\n| 8 | 2 | 94 | 45 → **79** | 37 → **65** | 33 → **57** | 27 → **49** |\n| 8 | 4 | 95 | 87 | 49 → **86** | 40 → **73** | 34 → **62** |\n| 8 | 8 | 95 | 88 | 88 | 75 → **86** | 52 → **80** |\n\nIn 3 of all 288 cells one frame fewer is played (of about 620), in none\nmore than one. The rows for a window of 0 with 4 and 8 players use an\ninput delay of one round trip + 2 frames, the others half a round trip +\n2.\n\n### Longest freeze in frames, 2% loss\n\n| Players | Window | 100 ms | 200 ms | 300 ms | 400 ms |\n| ---: | ---: | ---: | ---: | ---: | ---: |\n| 2 | 0 | 14 → 0 | 11 → 0 | 11 → 0 | 14 → 0 |\n| 2 | 2 | 6 → 0 | 11 → 0 | 16 → 0 | 14 → 0 |\n| 2 | 4 | 0 | 7 → 0 | 8 → 0 | 14 → 0 |\n| 2 | 8 | 0 | 0 | 0 | 6 → 0 |\n| 4 | 0 | 27 → 2 | 26 → 2 | 41 → 3 | 34 → 3 |\n| 4 | 2 | 7 → 2 | 8 → 4 | 19 → 6 | 18 → 9 |\n| 4 | 4 | 0 | 5 → 1 | 9 → 3 | 13 → 5 |\n| 4 | 8 | 0 | 0 | 4 → 0 | 8 → 0 |\n| 8 | 0 | 26 → 2 | 35 → 12 | 41 → 11 | 43 → 6 |\n| 8 | 2 | 5 → 3 | 8 → 4 | 19 → 6 | 21 → 9 |\n| 8 | 4 | 0 | 6 → 1 | 9 → 4 | 11 → 6 |\n| 8 | 8 | 0 | 0 | 8 → 0 | 8 → 0 |\n\n### Cost\n\nProcessor instructions of the simulated match (Callgrind, no loss), per\nplayer and played frame. This does not depend on how busy the machine\nis:\n\n| Players | Window | Round trip | Frames played | Instructions per\nplayer and played frame |\n| ---: | ---: | ---: | ---: | ---: |\n| 2 | 8 | 100 ms | 656 → 656 | 35.8k → 35.8k (+0.0%) |\n| 2 | 8 | 200 ms | 651 → 651 | 39.2k → 39.2k (+0.0%) |\n| 2 | 8 | 300 ms | 625 → 628 | 44.1k → 42.9k (-2.8%) |\n| 2 | 0 | 100 ms | 405 → 652 | 46.5k → 35.4k (-23.9%) |\n| 2 | 0 | 300 ms | 341 → 620 | 55.4k → 42.8k (-22.8%) |\n| 4 | 8 | 100 ms | 652 → 652 | 88.5k → 88.5k (+0.0%) |\n| 4 | 8 | 200 ms | 644 → 644 | 98.8k → 98.8k (+0.0%) |\n| 4 | 8 | 300 ms | 612 → 615 | 115.9k → 109.8k (-5.3%) |\n| 4 | 0 | 100 ms | 262 → 639 | 144.9k → 87.6k (-39.5%) |\n| 4 | 0 | 300 ms | 300 → 599 | 141.4k → 109.0k (-22.9%) |\n| 8 | 8 | 100 ms | 652 → 652 | 228.7k → 228.7k (+0.0%) |\n| 8 | 8 | 200 ms | 644 → 644 | 253.6k → 253.6k (+0.0%) |\n| 8 | 8 | 300 ms | 612 → 615 | 303.6k → 279.7k (-7.9%) |\n| 8 | 0 | 100 ms | 262 → 639 | 391.7k → 226.6k (-42.1%) |\n| 8 | 0 | 300 ms | 300 → 599 | 361.9k → 278.0k (-23.2%) |\n\n- **A normal match (window 8, up to 200 ms) costs the same.** Longer\nlinks and lockstep cost less per played frame, because fewer packets are\nthrown away.\n- **Memory per link:** inputs kept for a window of 8: 17 up to 200 ms as\nbefore, 23 at 300 ms, 29 at 400 ms. For a window of 0: 1 before, 7 at 50\nms, 29 at 400 ms. The upper limit is `pending_output_limit` (256), which\nis also what a sender may have open, unless the configured history is\nlarger. **A spectator now always keeps that many** from its host: 257\ninputs instead of 17, because one send can hold several batches.\n- **Size:** packed +854 bytes (571,444 → 572,298).\n\n## Root cause\n\n- **Class:** one number was used for two limits: how far a game may\npredict, and how long received inputs are needed.\n- **Other places:** all uses of `max_prediction` were read. The relay,\nthe hot-join and the sync-test limits follow the rollback, so they were\nright.\n- **Guard:** two types, `PredictionWindow` and `RollbackWindow`\n(`src/sessions/window.rs`). Storing or passing one for the other does\nnot compile. The check that lets the game advance compares plain\nnumbers, so there only tests notice a swap (at least 17 fail).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed in its\nmeaning\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n- `tests/simulation/long_links.rs`: matches on long links play nearly\nall frames. It fails on main.\n- Unit tests in `src/network/protocol/tests.rs` for what is kept and\nwhat is dropped.\n- `pacing_cliff.rs`: the pinned numbers got better (532 → 475 stalls).\n- `withheld_input.rs`: in one of the 10 cases (lockstep, input delay 2,\nwithheld reports) a cheated player must now play half of an honest\nmatch, before 70%. In all 10 that player plays as many frames as on main\nor more (89 → 109 in that one), but honest matches got better still (84\n→ 181).\n\nAn independent review tried 14 hand-made errors. The tests missed three:\ntwo of them are caught now. The third is older than this change: in the\n1,428 tests that the review ran for it, none fails if a player asks\nothers for missing inputs at half the distance.\n\n## Related Issues\n\nFixes #1306\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-30T20:10:55Z",
          "tree_id": "3134f68935e8b4c28546a3fcdcdc4dcbe4907067",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cdae44a0b6b8435516aa52652af08323397a9fd7"
        },
        "date": 1798662571822,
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
            "value": 24,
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
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 133,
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 120,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 248,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 211,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 304,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 463,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 104,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 159,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 183,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 228,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 318,
            "range": "± 38",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 353,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 438,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 615,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 272,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 361,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 532,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 672,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 127,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 613,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1022,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1543,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 9,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 810,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 851,
            "range": "± 17",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 310,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 55621,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 332202,
            "range": "± 6141",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 46155,
            "range": "± 253",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 41371,
            "range": "± 392",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 301262,
            "range": "± 2166",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 274179,
            "range": "± 912",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 97291,
            "range": "± 432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 285055,
            "range": "± 1696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 601492,
            "range": "± 5614",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1501173,
            "range": "± 35814",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 95020,
            "range": "± 518",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 97227,
            "range": "± 433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 167189,
            "range": "± 1004",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 309355,
            "range": "± 2685",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 111425,
            "range": "± 465",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 355435,
            "range": "± 2259",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 589929,
            "range": "± 3613",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 626392,
            "range": "± 9854",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1074166,
            "range": "± 10108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1960261,
            "range": "± 16827",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 688223,
            "range": "± 5874",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2253991,
            "range": "± 10990",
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
          "id": "be658cf9ccbc5dcff7c08e2663610735988629ad",
          "message": "ci: planned breaks are green, Rust is pinned, releases wait for the nightly lanes (#1302, #1303) (#1322)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nThree reasons why main turned red, or a release shipped untested code,\nalthough nobody made a mistake in a pull request:\n\n1. **The Semver check stayed red until the next release (#1302).** It\nwas red on 58 of 70 pushes, and in 7 of them it hid another failure. Now\na break is green if the same change adds or rewrites a `**Breaking:**`\nentry (or one under `Removed`). If a change adds no such entry, its API\nis compared with its own base, so an earlier planned break does not make\nit red. A break without any entry stays red, and so does a release whose\nversion does not allow its breaks.\n2. **A new Rust release changed CI without a pull request (#1303).**\n`rust-toolchain.toml` now names an exact version, 1.101.0, and every job\ninstalls that one. Dependabot proposes new versions, all lanes including\nthe nightly ones run on that pull request, and a person merges it. `CI -\nNewest Rust` tests the newest stable version once a week. It only gives\nadvice.\n3. **A release did not wait for the nightly lanes (part of #1311).** Now\nthe newest finished run of the network, simulation and fuzz lanes must\nbe green on the same code: `src/`, dependencies and Rust version. The\nweekly release starts missing lanes and waits up to 80 minutes. If they\nare not green by then, it does not release and the run is red. The next\nweekly run tries again.\n\nThe next three belong to #1311: they made a lane red, or its result\nuseless, without a mistake in the change.\n\n`Hot Join Feature` ran one test at a time because of `--no-capture`, and\nhit its limit of 20 minutes once here, after 13 to 19 minutes on other\nruns. It runs in parallel now (89 s on 8 cores), and a test keeps\n`ci-rust.yml` free of that option.\n\nThe mutation lane could not name a surviving mutant. All tests take from\n196 s to about 330 s there, depending on the runner, but each mutant got\n180 s, so a survivor was reported as a timeout. In the run of #1318, 135\nof 136 timeouts show no failed test. A mutant now gets 1,200 s, and the\nlane fails if the tests without a mutant take more than 600 s.\n\nThe benchmark gate failed here with 1.5 times the time for\n`input_deserialize`, although no library code changes. It built the base\nwith the preinstalled Rust 1.100.1 of the runner, and this change with\n1.101.0. Both sides now use the version of the change. So the gate does\nnot measure what a new Rust version does to the speed.\n\n## Known limits\n\n- One new `**Breaking:**` entry covers all breaks in the same\ncomparison. A second, unplanned one next to it is not found.\n- If something merges while the weekly release waits, that run can end\nred. The next one tries again.\n- Nothing checks the lanes again between preparing and publishing\n(#1311).\n- Not tried for real: starting the nightly lanes from the release\nworkflow, a Dependabot pull request for Rust, and `CI - Newest Rust`,\nwhich can start only from main.\n\n## Root cause\n\n- **Class:** the result of a check depended on something outside the\nchange: the last release, the newest Rust, or the hour of a nightly run.\n- **Other places:** Miri, Kani, fuzzing and the oldest supported Rust\nversion choose their own versions, as before. #1311 lists the checks\nthat run only after a merge.\n- **Guard:** a script test fails if a workflow installs `stable` in a\njob other than the advice job, or if a job that needs cargo does not\ninstall Rust first. The first CI run here found one: the script tests\nran without it, and several processes installed the version at the same\ntime. The install action now also installs the components that\n`rust-toolchain.toml` lists, for the same reason. Tests cover the rules\nfor planned breaks and for the nightly lanes.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Testing\n\n- New: `test_semver_plan.py`, `test_nightly_gate.py`, and more cases in\n`test_ci_toolchains.py` and `test_release_workflows.py`.\n- `actionlint`, the script tests, and the full preflight.\n- The nightly network and simulation lanes ran green on this pull\nrequest. The nightly gate, asked about two real commits, gave the right\nanswer for both.\n- No Rust code changed.\n\n## Related Issues\n\nFixes #1302\nFixes #1303\nRelates to #1311\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-30T22:53:41Z",
          "tree_id": "e24935f0aafa75d88340fd5669709196d4f865f9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/be658cf9ccbc5dcff7c08e2663610735988629ad"
        },
        "date": 1798672481029,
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
            "value": 24,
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
            "value": 105,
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
            "range": "± 2",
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
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 1",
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
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 372,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 559,
            "range": "± 16",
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
            "value": 153,
            "range": "± 2",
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
            "value": 272,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 329,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 423,
            "range": "± 69",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 474,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 582,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 788,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 320,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 439,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 635,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 806,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 153,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 447,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 761,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1060,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 7,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 853,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 906,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 352,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 64910,
            "range": "± 515",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 353755,
            "range": "± 3033",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 53828,
            "range": "± 247",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 47127,
            "range": "± 250",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 323955,
            "range": "± 2631",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 307551,
            "range": "± 2091",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 113797,
            "range": "± 846",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 511250,
            "range": "± 5909",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 642368,
            "range": "± 2465",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2325014,
            "range": "± 57768",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 109848,
            "range": "± 751",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 115021,
            "range": "± 830",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 192369,
            "range": "± 1059",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 352965,
            "range": "± 2037",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 132710,
            "range": "± 1176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 424228,
            "range": "± 1909",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 637821,
            "range": "± 6856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 648924,
            "range": "± 4483",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1061379,
            "range": "± 7806",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1907778,
            "range": "± 12871",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 715111,
            "range": "± 6810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2294986,
            "range": "± 12924",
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
          "id": "16f4f2fcb8b02ac796094923e60fef02c30a4109",
          "message": "fix(sessions): a false claim no longer stops a removal at the start, and every removal rule has a test (#1334) (#1336)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nCloses #1334. The mutation run\n[52840597691](https://github.com/Ambiguous-Interactive/fortress-rollback/actions/runs/52840597691)\nleft 69 surviving mutants in `removal_trust.rs`, the rules for whom to\nbelieve while a player is removed. Before #1322 the lane listed most of\nthem as timeouts.\n\n- 62 survivors are caught by new unit tests (48 tests, injected clock,\nno real waiting).\n- 7 are gone with their condition: four checks of\n`removal_follow_fallback` that other checks imply, and one that was a\nbug.\n- None is equivalent, so `.cargo/mutants.toml` does not change.\n\n### The bug\n\nThe removed player never sent an input, and one player falsely claims to\nhave its first one and sends nothing. The match ended for all honest\nplayers after about 2 s.\n\n- \"Nothing confirmed\" is reported as frame 0.\n`removal_drop_empty_claims` took that for a claim, so the coordinator\ndistrusted every honest player too and could not choose a cut again. Now\nonly a receipt is a claim.\n- The false claim still counted afterwards, so nobody wrote the default\ninput. Now the coordinator writes it and hands it over, if nobody it\nbelieves claims an input or voted (`removal_only_liars_hold`).\n\n## Root cause\n\n- **Class:** a rule that only simulations reach, so no test notices when\none of its conditions is wrong.\n- **Other places:** the other files of #1318 get their own mutation\nruns, and an issue if mutants survive.\n- **Guard:** the mutation lane shows survivors as missed since #1322.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `updated` — mapped symbols changed; the manifest lists the new\ntests, and the scope of `coordinated-barrier` names the default input\nthat the coordinator writes. The TLA+ model leaves the frame-0 default\nout, as before; Rust tests cover it.\n\n## Testing\n\n- `who_holds_no_input_claims_none_at_a_cut_of_0` failed before the fix:\ndistrusted `[1, 2, 3]` instead of `[1]`.\n`a_false_claim_at_the_start_of_a_match_does_not_stop_the_removal` also\nfails if either half of the fix is missing.\n- The mutation lane on the last commit (run 52870915727) shows 303\nmutants of the file: 238 caught, 65 that do not compile there, 0 missed\nand 0 timeouts. A local tool that accepts more of them (295 compile)\nalso finds none that survives.\n- Library tests with all features (2,908) and none (2,481), the removal\nand lie simulations, and the three nightly lie sweeps pass.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-31T01:32:44Z",
          "tree_id": "d2b01bb6b2c031816d942394e04b982c501dacbd",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/16f4f2fcb8b02ac796094923e60fef02c30a4109"
        },
        "date": 1798681696563,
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
            "value": 15,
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
            "value": 17,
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
            "value": 98,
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
            "range": "± 1",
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
            "value": 25,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 57,
            "range": "± 1",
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
            "value": 121,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 116,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 172,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 234,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 74,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 65,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 75,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 108,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 133,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 175,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 225,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 269,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 325,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 295,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 460,
            "range": "± 85",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 64,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 87,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 387,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 643,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 963,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 13,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 502,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 498,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 225,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35311,
            "range": "± 282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 198886,
            "range": "± 1599",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29641,
            "range": "± 184",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 26140,
            "range": "± 97",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 184313,
            "range": "± 665",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 172436,
            "range": "± 1558",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 61784,
            "range": "± 5308",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 374290,
            "range": "± 1981",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 361836,
            "range": "± 54433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1639908,
            "range": "± 50352",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 58293,
            "range": "± 4114",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 59432,
            "range": "± 812",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 100939,
            "range": "± 1634",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 189461,
            "range": "± 2487",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 69594,
            "range": "± 476",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 218089,
            "range": "± 28689",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 342630,
            "range": "± 4557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 363495,
            "range": "± 7694",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 609899,
            "range": "± 10431",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1113071,
            "range": "± 5247",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 403454,
            "range": "± 2261",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1280521,
            "range": "± 10058",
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
          "id": "8bdb2fd31d0b9fd7580531ce9d5bf356d3eae9ac",
          "message": "fix(sessions)!: one player with the last inputs cannot split a match (#1317) (#1339)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nPart of #1317. A player that alone has the last inputs of a crashed\nplayer could hand each of the others different ones. A vote covered only\nthe input at the cut, so nobody noticed an earlier false one, and the\nmatch split.\n\nOne liar, full matches with a real crash and no outage:\n\n| Players | Split before | Split now | Stopped now, only if the liar\nleads |\n| ---: | ---: | ---: | ---: |\n| 4 | 26 of 30 | 0 | 10 of 30 |\n| 5 | 43 of 60 | 0 | 12 of 60 |\n| 6 | 74 of 100 | 0 | 19 of 100 |\n\n### The rules\n\n1. **A vote stands for all inputs.** `Ready` and `Committed` also carry\na first frame and one digest of all inputs from there to the cut. A vote\ncounts only for a session that has the same inputs, and only if it\nstarts no later than the first frame that another survivor handed over.\nA certificate also needs the matching inputs of two others.\n2. **The cut is the last frame that two survivors claim**, if all\nreports are here and there are at least three. One alone may lie.\nOtherwise it is the highest claim, as before.\n3. **Inputs from another survivor stay foreign.** If an attempt fails\nafter a hand-over, the next inventory does not claim them. An inventory\nfrom the participant itself replaces a relayed one.\n4. **Two votes of three** (4 players) do not decide if the third player\nvoted for other inputs, also under another number of the same removal or\nfor the next generation of the removed player, unless its vote\ncontradicts itself. Who voted for another cut is shown the input there,\nso that it can check the vote.\n5. **Two votes of three need players that never left.** After a leave or\na join, another session can count other participants for a while, and\nneither recognizes the vote of the other. Then all three must vote.\n\nWith 3 players nothing changes: both survivors must vote.\n\n**Breaking:** the wire protocol is v7, because the two reports have new\nfields.\n\n### What stays (in #1317)\n\n- A liar that leads can stop the match. Each player that it reached has\nvoted, and nobody votes twice.\n- A liar that does not lead can stop 4 players with one vote for an\nearlier cut, as on main. In random matches with 5 to 8 players and no\noutage it stopped 21 of 552, on main 49.\n- If only 3 participants are left and somebody left or joined before, a\nliar that does not vote stops the match. Before, two votes were enough\nthere, but they could split it.\n- If one session missed two joins, two majorities can share only the\nliar, and the match can split. The liar must have coordinated both joins\nand hidden them. Main has this too.\n- A connected player that was removed and does not know it yet can play\non alone with the liar, if another player crashes right after that. Main\nhas this too.\n- During an outage a liar can vote in the name of a player that is not\nheard. The model finds that split (`_Forged`). Signed inputs would close\nit (#1261).\n- The digest is not cryptographic.\n\n### Honest matches\n\nThe same seeds on main and with this change:\n\n| Test | Matches | More players play on | Fewer | Time |\n| --- | ---: | ---: | ---: | --- |\n| Real sessions, random delays, outages, late packets, 4 to 8 players |\n5,000 | 4 | 1 | the removal ends 6 ms earlier on average |\n| Full simulation, 13 kinds of outages and crashes, 3 to 10 players |\n2,492 | 8 | 1 | the freeze is 0.2 ms longer on average |\n| Two leaders at the same time, 4 to 6 players | 1,125 | 0 | 0 | the\nsame 222 matches stop |\n| 3 participants after an earlier leave or join, compared without rule 5\n| 4,500 | 0 | 0 | the removal ends 1 ms later on average, up to 290 ms\nin 107 matches |\n\n## Root cause\n\n- **Class:** a proof that covers less than what it is taken for. The\ndigest of one frame stood for a whole range.\n- **Other places:** the vouchers of #1318 already cover the whole range\nthat is handed over. The certificate itself still names the last frame\nonly; whoever acts on it now compares the votes. A *removed* player that\nsent different inputs is found by the checksum exchange, as before\n(SAFE-12c).\n- **Guard:** `RemovalHistoryAgreement.tla` in CI, with the old rule as\nan enforced counterexample; scripted and random liars against real\nsessions (`removal_trust/tests/liar.rs`); the lie simulations with 4, 5\nand 6 players.\n\nAn independent review of the first version found six splits, mostly\nthrough second attempts and forged copies, and that its cut rule stopped\nhonest matches more often. Later rounds found four: a request for the\nnext generation of the removed player, and three cases of sessions that\ncount different participants after a leave or join, one of them with a\nforged join. All led to the rules above, and the attacks are now tests.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (the wire protocol is v7)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation\n\n## Verification Impact\n\n- [x] `updated` — new model `RemovalHistoryAgreement.tla` (four\nconfigurations that pass, four that must fail), and the manifest maps\nthe new code and tests. Relayed copies of a vote and all waiting times\nare left to Rust tests.\n\n## Testing\n\n- The simulations with the new lies split matches on main and pass now:\n`one_that_alone_has_the_last_inputs_splits_no_match_of_four`, `_five`,\n`_six`, and `…misleads_one_first_splits_no_match_of_six`. Scripted liars\nagainst real sessions: 9 of 13 tests in `liar.rs` failed on the first\nversion of this change.\n- 10,400 random liars with 4, 5 and 7 players on the final rules, also\nwith the next generation and with different participants: no split. On\nmain 983 of 5,721 split.\n- All eight configurations of the new model give the expected result.\n- Mutants of the two rule files: all 393 were caught before the last\nrule was added, and after it all 34 in the functions that it touched.\n- 16 players under loss: the removal traffic stays within the tested\nlimit.\n\n### Miri\n\nMiri runs only on main. After #1336 its job \"Windows - sessions B\" was\ncancelled at the limit of 30 minutes. A third sessions job now takes the\ntwo slowest modules, on all three platforms. A script test checks that\nno test is left out or runs twice. The tests in `liar.rs` play up to\nhundreds of matches, so Miri skips them. The new job passes locally on\nLinux in 9 minutes with one seed (86 tests).\n\nFound on the way, also on main: #1338 (a join fails if another player\nwithholds its inputs). One existing test hit it with its only seed,\nbecause one more packet shifted the simulated noise. It now uses five\nother seeds. Without the rule that it guards, they freeze for 299 steps\ninstead of 39.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-31T06:31:31Z",
          "tree_id": "c7eaad70b33e1979e540294aa4079c2e4c31aa62",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/8bdb2fd31d0b9fd7580531ce9d5bf356d3eae9ac"
        },
        "date": 1798699837402,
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
            "value": 22,
            "range": "± 1",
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
            "value": 84,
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 112,
            "range": "± 3",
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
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
            "value": 34,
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
            "value": 72,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 96,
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
            "value": 129,
            "range": "± 2",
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
            "value": 165,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 246,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 382,
            "range": "± 14",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 273,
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
            "value": 350,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 494,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 238,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 321,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 459,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 608,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 126,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 375,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 601,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 876,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 657,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 703,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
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
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47413,
            "range": "± 361",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 270616,
            "range": "± 12034",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 39059,
            "range": "± 198",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 34873,
            "range": "± 246",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 248347,
            "range": "± 1229",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 235794,
            "range": "± 735",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 81856,
            "range": "± 152",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 416119,
            "range": "± 4536",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 495114,
            "range": "± 3314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1927867,
            "range": "± 89810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 80222,
            "range": "± 408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 83234,
            "range": "± 354",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 141824,
            "range": "± 475",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 264220,
            "range": "± 1626",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 93517,
            "range": "± 470",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 308090,
            "range": "± 1836",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 488207,
            "range": "± 1418",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 505308,
            "range": "± 2380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 853883,
            "range": "± 6027",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1543829,
            "range": "± 17150",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 550983,
            "range": "± 1500",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1775987,
            "range": "± 7722",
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
          "id": "88381bea5b1f332039a7f7d656def56c9da8eeb4",
          "message": "test(simulation): no lie simulation near the limit of 60 s (#1340)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n\"CI - Mutation Testing\" is red on main at 8bdb2fd3 (run 52917564065).\nIts baseline stopped at `five_players_play_on_whatever_one_says`, which\ntook more than 60 s. Nothing else failed.\n\n#1339 did not slow that test down. In the merge queue it took 36.5 s,\nand 39.3 s before. The runner was 1.8 times slower than usual (median\nover 124 tests). On another slow runner the test had already taken 58.5\ns.\n\nThree tests now share their matches with a second test, and both run at\nthe same time. The limit and the matches stay the same.\n\n| Test | On the slow runner | Share that the larger half keeps |\n| --- | ---: | --- |\n| `five_players_play_on_whatever_one_says` | over 60 s | half: nobody\nmisses inputs, or one player does |\n| `one_that_alone_has_the_last_inputs_splits_no_match_of_five` | 42.6 s\n| two of three lies |\n| `four_players_play_on_whatever_one_says` | 39.7 s | half, as with five\nplayers |\n\n## Root cause\n\n- **Class:** a simulation that needs more than half of the default limit\non a usual runner fails on a slow one. Pull requests do not show it,\nbecause their limit is 180 s.\n- **Other places:** on two slow runners (52917564065 and 52858469952) no\nother test with the 60 s limit took more than 47.2 s\n(`checked_in_extended_ring_schedule_recycles_rings_and_replays_identically`,\none single match). The red run stopped after 4,241 of 4,597 tests, but\nthe other 356 all ran in the earlier slow run. The three slower tests\nhave a limit of 180 s.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `updated` — the manifest names the new tests next to the old ones.\nNo model changes.\n\n## Testing\n\n- The 15 simulations in `removal_lie.rs` pass locally, each in at most\n12 s.\n- Clippy with `--all-targets --features tokio,json,hot-join`: no\nwarnings.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-31T07:06:23Z",
          "tree_id": "7575bb9026196410dc25e790bae161579d402f38",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/88381bea5b1f332039a7f7d656def56c9da8eeb4"
        },
        "date": 1798701990711,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 6",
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
            "value": 41,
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
            "value": 123,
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
            "value": 199,
            "range": "± 4",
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
            "value": 248,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 356,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 519,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 208,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 253,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 306,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 393,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 498,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 579,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 761,
            "range": "± 8",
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
            "value": 451,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 669,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 808,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 160,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 482,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 744,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1066,
            "range": "± 46",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 7,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 858,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 902,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 350,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 65194,
            "range": "± 1586",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 353193,
            "range": "± 5216",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 54549,
            "range": "± 486",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 48664,
            "range": "± 363",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 329677,
            "range": "± 7860",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 310574,
            "range": "± 5614",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 114648,
            "range": "± 1145",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 511259,
            "range": "± 5522",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 654193,
            "range": "± 8959",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2365646,
            "range": "± 77752",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 110507,
            "range": "± 735",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 114876,
            "range": "± 1972",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 194095,
            "range": "± 754",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 353972,
            "range": "± 2080",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 131958,
            "range": "± 587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 424610,
            "range": "± 4249",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 650118,
            "range": "± 15046",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 656604,
            "range": "± 13844",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 1070192,
            "range": "± 9660",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1974693,
            "range": "± 26081",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 718794,
            "range": "± 8906",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 2335543,
            "range": "± 22810",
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
          "id": "d72104be37b19f60637e61e6b5e54e3ff46aa954",
          "message": "chore(deps): bump tokio from 1.55.0 to 1.55.1 in the cargo-workspace group across 1 directory (#1343)\n\nBumps the cargo-workspace group with 1 update in the / directory:\n[tokio](https://github.com/tokio-rs/tokio).\n\nUpdates `tokio` from 1.55.0 to 1.55.1\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/tokio-rs/tokio/releases\">tokio's\nreleases</a>.</em></p>\n<blockquote>\n<h2>Tokio v1.55.1</h2>\n<h3>Fixed</h3>\n<ul>\n<li>fs: reset <code>ReadDir</code> state after <code>JoinError</code>\n(<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8956\">#8956</a>)</li>\n<li>io: don't read again after EOF in <code>copy_buf</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8948\">#8948</a>)</li>\n<li>rt: avoid sharing <code>CURRENT_PARKER</code> while in use (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8961\">#8961</a>)</li>\n<li>sync: drop broadcast values outside mutexes (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8979\">#8979</a>)</li>\n</ul>\n<h3>Fixed (unstable)</h3>\n<ul>\n<li>io-uring: catch panics in finished operations (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8779\">#8779</a>)</li>\n<li>metrics: avoid <code>LogHistogram</code> truncation underflow (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8974\">#8974</a>)</li>\n</ul>\n<p><a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8779\">#8779</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8779\">tokio-rs/tokio#8779</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8948\">#8948</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8948\">tokio-rs/tokio#8948</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8956\">#8956</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8956\">tokio-rs/tokio#8956</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8961\">#8961</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8961\">tokio-rs/tokio#8961</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8974\">#8974</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8974\">tokio-rs/tokio#8974</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8979\">#8979</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8979\">tokio-rs/tokio#8979</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/72d242f2e21b021a3a2abeac0d60b11acc009e1d\"><code>72d242f</code></a>\nchore: prepare Tokio v1.55.1 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8994\">#8994</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/dc861966c28f5aac084ddf5e395e220c36dcdff1\"><code>dc86196</code></a>\nMerge 'tokio-1.53.5' into 'tokio-1.55.x' (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8993\">#8993</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/cfc452f7fbd421011634cc564eb6da3c1601b8c7\"><code>cfc452f</code></a>\nchore: prepare Tokio v1.53.5 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8992\">#8992</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/b2b67cceb10e8e762795d98e0a178361883ec140\"><code>b2b67cc</code></a>\nMerge 'tokio-1.51.8' into 'tokio-1.53.x' (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8991\">#8991</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/2f1bf5ecdb49d66b967a8588c43d40fcdbfcc4eb\"><code>2f1bf5e</code></a>\nchore: prepare Tokio v1.51.8 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8990\">#8990</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/23129b1da08ad1b7ff947ff0b8833698a8858b2d\"><code>23129b1</code></a>\nci: update check-fuzzing nightly and pass --locked to cargo install (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8968\">#8968</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/6b17131e068c2e15417c54f0341182e871833771\"><code>6b17131</code></a>\nsync: drop broadcast values outside mutexes (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8979\">#8979</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/340bbc3b8452441dcbde3b284a30cc55497760e7\"><code>340bbc3</code></a>\nmetrics: avoid LogHistogram truncation underflow (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8974\">#8974</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/30ef888e9148c8c617eb9c5374c0b1689c77520a\"><code>30ef888</code></a>\nio: don't read again after EOF in <code>copy_buf</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8948\">#8948</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/56870c47f9a64d43f12a95ec7b8c873c4427107d\"><code>56870c4</code></a>\nfs: reset ReadDir state after JoinError (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8956\">#8956</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/tokio-rs/tokio/compare/tokio-1.55.0...tokio-1.55.1\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\n[![Dependabot compatibility\nscore](https://dependabot-badges.githubapp.com/badges/compatibility_score?dependency-name=tokio&package-manager=cargo&previous-version=1.55.0&new-version=1.55.1)](https://docs.github.com/en/github/managing-security-vulnerabilities/about-dependabot-security-updates#about-compatibility-scores)\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-31T19:03:07Z",
          "tree_id": "7bc0350c9f9bdd3baa11ff6d3ac8c5ddcc2afde6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d72104be37b19f60637e61e6b5e54e3ff46aa954"
        },
        "date": 1798745011282,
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
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 75,
            "range": "± 2",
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
            "value": 15,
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
            "value": 101,
            "range": "± 9",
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
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 56,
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 141,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 179,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 252,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 67,
            "range": "± 2",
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
            "value": 134,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 153,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 177,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 220,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 264,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 337,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 170,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 210,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 306,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 381,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 64,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 405,
            "range": "± 36",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 676,
            "range": "± 48",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 983,
            "range": "± 25",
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
            "value": 4,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 488,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 525,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 219,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35514,
            "range": "± 3330",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 199046,
            "range": "± 2687",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28966,
            "range": "± 548",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 26267,
            "range": "± 307",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 177403,
            "range": "± 3022",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 170521,
            "range": "± 9413",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 61608,
            "range": "± 1056",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 367162,
            "range": "± 10435",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 369197,
            "range": "± 5419",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1703297,
            "range": "± 53251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 60685,
            "range": "± 955",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 63365,
            "range": "± 727",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 108596,
            "range": "± 3779",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 199726,
            "range": "± 1341",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 71185,
            "range": "± 931",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 229866,
            "range": "± 10631",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 367471,
            "range": "± 7119",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 378217,
            "range": "± 7448",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 630080,
            "range": "± 206462",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1153532,
            "range": "± 51017",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 413277,
            "range": "± 4792",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1326353,
            "range": "± 129081",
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
          "id": "7e8a458a0a5849a91203b4e7a8e4d1c6bae50216",
          "message": "fix(hot-join): a join works while another player withholds its inputs (#1338, #1282) (#1349)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1338 and #1282. When a player leaves and another one joins the\nslot, every survivor reopened the slot and forgot the inputs of the\nplayer who had left. A survivor that still missed an input of a third\nplayer, because that one withholds it, needed the forgotten inputs to\nsimulate those frames again. Then its session ended with an error, or\nthe match stood still until the serve timed out.\n\nThe same seeds on main (88381bea) and with this change. One player\nwithholds its inputs in all rows but the last:\n\n| Matches | Main: fail | Now: fail | Now: joined |\n| --- | ---: | ---: | ---: |\n| 960 of #1338 (4 and 5 players) | 405 | **0** | 960 |\n| 480 of #1282 (3 to 5 players), ended by `SynchronizedInputsFailed` |\n26 | **0** | see below |\n| 1,920 joins without a liar | 0 | 0 | 1,920 |\n\n- The 405 failures were 144 ended sessions, 207 inputs that the game\ncould not read (`ConfirmedInputUnavailable`) and 54 joins that did not\nfinish. They share one cause.\n- Of the 480 matches of #1282, 123 still stop. All have 3 players: once\none has left, only the liar has the withheld inputs, and no rule can\nbring them back.\n- Joins without a liar take as long as before: the mean differs by less\nthan 0.1 step.\n\n### The rule\n\n1. **A reopen forgets nothing.** The session keeps how the slot looked\nin each earlier frame that its queue still held, and which of these\nframes still have to be corrected.\n2. **A reopen waits for no input.** Waiting until the cut is confirmed\nwas the first idea. It is not enough: in 51 of the 405 failures the cut\nwas confirmed in the same poll, before the game had read it.\n3. **A host serves no frame before a cut.**\n4. **A serve that can no longer get its snapshot ends at once** instead\nof after 5 seconds.\n5. **A machine in a join keeps reporting the removal.** The host stands\nstill during a serve, so its inputs do not carry the report, and a\nsurvivor that missed it refused to reopen.\n6. **A waiting host asks the others for the inputs it misses,** although\nit is not far behind.\n\nA host of two machines now serves the newest frame that is already\nright. Before, a game that paused right after a removal could hand over\na state that the host itself corrected later, and the match then\ndiffered. If no saved frame after the cut is right yet, it serves nobody\nuntil it has advanced (one frame, or with sparse saving up to the\nprediction window). The docs of `with_hot_join` say so.\n\n### What stays\n\n- **A player that never answers the host still blocks every join while\nit plays (#1346).** This is the same on main. An honest survivor that\nthe joiner cannot reach looks the same to the host, and with today's\nmessages neither choice is safe: the model has a counterexample for\nboth. So \"a liar cannot block joins forever\" holds for withheld inputs,\nnot for this lie.\n- A joiner ends its own session if the others remove another player\nbefore it is in (#1347), also on main.\n- A two-machine host stops if it removes a joiner before its first input\nhas arrived (#1348), also on main. After a pause that can now last\nlonger by the number of frames that the host was ahead.\n\n## Root cause\n\n- **Class:** a reset that also throws away what somebody still needs.\nThe reopen treated the slot as new, while frames before it were still\nopen.\n- **Other places:** all four callers of the reopen (two-machine host,\nN-peer host, survivor, late commit) now go through one function,\n`reopen_slot`, which also passes on the due correction.\n- **Guard:** `ReopenHistory.tla` in CI, 15 configurations, with each\npart of the rule taken away as an enforced counterexample; six\nsimulations in each pull request and all matches each night; unit tests\nfor each rule.\n\nAn independent review went through six rounds. It found that a due\ncorrection was lost in a second reopen, that a waiting host neither\nreported nor asked, and that my first fix for two machines let a paused\nhost wait forever. All are fixed and tested. On its last look it found\nnothing new. Its random two-machine test ran 4,500 matches with 17,493\njoins without a wrong state; on main 1,335 of the first 3,000 matches\nwent wrong.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation\n- [x] 🔧 CI\n\n## Verification Impact\n\n- [x] `updated` — new model `ReopenHistory.tla` (4 configurations that\npass, 11 that must fail), component `slot-reopen` in the manifest. Not\nmodeled: input values, sparse saving, a host of two machines. Rust tests\ncover these.\n\n`verify-tla.sh` now also accepts a named temporal property as the\nexpected violation. The TLA+ step already took 25 to 32 of its 35\nminutes on main, so its limit is now 50 minutes and that of the job 60.\n\n## Testing\n\n- All six new pull request simulations fail on main. Each takes 1 to 4\nseconds here and plays at most 40 matches.\n- With each rule switched off, at least one test fails.\n- 4,537 tests with the multi-process network tests, 155 doc tests,\nclippy in four feature sets, and Miri on the new unit tests.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-31T22:12:41Z",
          "tree_id": "af376945805b3ef2fde28276e8bf82b1537e7519",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7e8a458a0a5849a91203b4e7a8e4d1c6bae50216"
        },
        "date": 1798756124611,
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
            "range": "± 0",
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
            "value": 22,
            "range": "± 2",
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
            "value": 114,
            "range": "± 3",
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
            "value": 20,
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
            "value": 21,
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
            "value": 54,
            "range": "± 0",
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
            "value": 96,
            "range": "± 1",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 194,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 234,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 126,
            "range": "± 0",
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
            "value": 189,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 252,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 348,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 496,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 233,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 328,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 460,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 583,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 396,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 704,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 879,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 5,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 664,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 720,
            "range": "± 20",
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
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 290,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47458,
            "range": "± 1187",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 271728,
            "range": "± 1283",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 39309,
            "range": "± 180",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 34714,
            "range": "± 135",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 249564,
            "range": "± 1251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 233799,
            "range": "± 819",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 81626,
            "range": "± 1522",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 406880,
            "range": "± 5002",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 494414,
            "range": "± 3142",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1903269,
            "range": "± 46652",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 79493,
            "range": "± 377",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 83248,
            "range": "± 233",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 142028,
            "range": "± 20248",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 263208,
            "range": "± 6441",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 94332,
            "range": "± 353",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 307902,
            "range": "± 1313",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 489617,
            "range": "± 2035",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 501420,
            "range": "± 2026",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 865478,
            "range": "± 9614",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1525673,
            "range": "± 5777",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 545937,
            "range": "± 5380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1769104,
            "range": "± 27274",
            "unit": "ns/iter"
          }
        ]
      }
    ]
  }
}