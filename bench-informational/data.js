window.BENCHMARK_DATA = {
  "lastUpdate": 1797186679594,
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
          "id": "99f0dd26fb86667f6acba854fd632042c88f4d82",
          "message": "fix(sessions): keep desync detection comparing under Sparse saving (#892) (#906)\n\n## Description\n\nFixes a P0 in desync detection. Under `SaveMode::Sparse` with\n`DesyncDetection::On`, one peer's checksum cursor could stall for the\nrest of the session. That peer never sent another checksum, so\n**neither** peer compared, and a real divergence was never reported.\n`sync_health` also kept reporting `InSync`.\n\n**Root cause.** Sparse saving keeps only its rollback anchor, the\nminimum confirmed frame. `check_checksum_send_interval` needs the saved\ncell for the exact scheduled frame, and Sparse almost never saved those\nframes. Once the ring slot was reused, the cell was gone for good, and\nthe cursor waited on it forever. A temporary trace showed one peer at\n`send=1 confirmed=98 saved=98` for the entire run.\n\n**Fix:**\n- **A separate checksum ring for Sparse + desync.** These sessions keep\n`sparse_checksum_cells`, indexed per scheduled frame. It holds\n`max_prediction / interval + 2` cells: 2 at the default interval of 60,\nnot 61 full states.\n- The forward advance saves a scheduled frame the first time it reaches\nit, and each re-simulated step of a rollback saves it again. So each\ncell holds the latest simulation of its frame, the same guarantee\n`EveryFrame` cells give.\n- A cell that already holds its frame is not re-saved on stalled or\nnon-advancing calls.\n- Rollback never loads these cells. A state saved while still predicted\ncan never become a Sparse anchor, and `newest_saved_frame_in_range`, the\nwindow-floor scan, and `load_frame` only see the sync layer's ring.\n- **A cursor never waits on a lost cell, in any save mode.** When the\ncell for the scheduled frame is gone, the cursor resumes at the oldest\nscheduled frame the ring can still hold (`checksum_skip_resume_frame`,\nsaturating arithmetic). Peers may skip different early frames, but they\nshare every later scheduled frame.\n- **User-visible change.** Sparse + desync sessions, including the\ndefault `DesyncDetection::On { interval: 60 }`, now issue an extra\n`SaveGameState` per scheduled frame per simulation pass. These saves are\nused only for their checksum, and applications must restore from the\ncell a `LoadGameState` names.\n- Documented in the changelog (Changed and Fixed), on\n`SaveMode::Sparse`, and in the user guide, `api-contracts.md`, and\n`architecture.md`.\n\nAlso included:\n- The production `report_violation!` site baseline is regenerated: one\nrenamed message and one new site.\n- bug-hunt lens 4 records #892 as known clean, and a new checklist item\npoints to #905.\n- PLAN.md drops the finished item.\n- The P2 speed band becomes \"5% to under 20%\". I promised this on the\n#904 review thread.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `updated:\np2p_session_modules_keep_mapped_entry_points_test_visible` — the model,\nproof, or mapped test is updated in this PR\n\n`model-impact.py affected` flags six components. Five coordinated-drop\nones (provisional-ready, terminal-epoch, coordinated-barrier,\ncoordinator-failover, participant-split-view) map all of\n`src/sessions/p2p_session.rs` as a path, with no symbol list. The sixth\nis double-failure-relay, which also maps `lifecycle.rs`.\n- This change touches none of their symbols. It changes the checksum\nsend and Sparse save paths only. The checksum-basis and checksum-latch\ncomponents, which map `p2p_session.rs` by symbol, are not hit.\n- The mapped entry-points test now also pins the new child-module method\n`push_sparse_checksum_save` and the reworked\n`check_checksum_send_interval`, which tests call directly.\n- All six components' mapped nextest tests ran in the full tier and\npassed.\n- Their Kani and TLA artifacts cover `ready_transcripts.rs`,\n`terminal_epoch.rs`, and coordinated-drop code. This diff leaves those\nuntouched, so they were not rerun.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/indexing in production code; all frame math saturates\nor uses `checked_rem`)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/sessions/p2p.rs::sparse_save_mode_still_detects_desync`\n- Setup: two Sparse peers, intervals 1 and 10, inputs changing every\nframe (constant rollbacks), and `CorruptibleGameStub` corrupting\nchecksums from frame 100.\n- Red on main @ 96ea6f43: `compared [0, 0]`, 191 \"Cell not found\"\nmisses. Green with the fix.\n-\n`tests/sessions/p2p.rs::sparse_save_mode_compares_checksums_without_false_desync`:\nsame setup with no corruption. Both peers must compare\n(`checksums_compared > 0`) with 0 `DesyncDetected`. Red on main (`[0,\n0]`), green with the fix.\n- `src/sessions/p2p_session/tests.rs`:\n- `checksum_skip_resume_frame_lands_on_the_grid_inside_the_ring` (table,\nincluding saturation).\n  - `checksum_schedule_frames_are_positive_multiples_of_the_interval`.\n- `checksum_cursor_resumes_after_its_cell_is_overwritten` (EveryFrame).\n- `sparse_checksum_ring_is_sized_per_scheduled_frame`,\n`sparse_checksum_slot_is_the_grid_position`, and\n`sparse_checksum_save_is_skipped_when_the_cell_already_holds_the_frame`.\n- The steady-state test also asserts zero \"Cell not found\" misses, so a\nregression in the forward save cannot hide behind the skip path.\n- `checksum_harvest_sparse_exact_match_miss_skips_no_stale_read` pinned\nthe stall (\"cursor must not advance\"). It now asserts the resume. The\nstale wrapped cell is also planted in the new ring. A probe confirmed\nnon-vacuity: dropping the ring's exact-frame filter turns the test red.\n\n**Manual testing performed:**\n\n- `cargo nextest run --workspace --features tokio,json --no-fail-fast`:\n3868 passed, 78 skipped.\n- `cargo test --doc --features tokio,json` (168 passed);\n`RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps`; `cargo c`.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n- Cross-platform gate (\"Sessions\" row):\n- Ran: `cargo check --lib` for `wasm32-unknown-unknown`,\n`wasm32-unknown-emscripten`, and `wasm32-unknown-unknown --features\nhot-join`. All pass.\n- **Not run locally:** the wasm browser smoke and the Godot native and\nEmscripten lanes. This container has no Godot, `emcc`, or `wasm-pack`.\nThose lanes run in `ci-rust.yml` on `main`. The change has no\ntarget-specific code.\n- Fresh-context review, two local rounds:\n  - **Round 1:** no blocking findings.\n- M1: the ring kept up to `max_prediction + 1` stale full states. Fixed\nby per-scheduled-frame indexing.\n    - M2: no zero-miss assertion. Fixed.\n- M3: stale docs and an unflagged request-stream change. Fixed with the\nchangelog Changed entry, `api-contracts.md`, and `architecture.md`.\n- N1: the loaded frame was re-saved. Fixed, now skipped like\n`EveryFrame`.\n    - N2: duplicate saves on stalled calls. Fixed, see below.\n    - N3: \"checksum-only\" was misleading. Reworded.\n    - N4: lockstep never compares. Pre-existing, filed as #905.\n- **Round 2:** confirmed the M1 ring bound (a resumed frame is always\nstill held), and M2, M3, N1, and N3. It found that the first N2 fix\n(gating on `advancing`) missed stalled `advance_frame` calls and opened\na one-comparison skip window. Replaced by \"re-save only after a\nre-simulation or when the cell does not hold the frame\", pinned by a\nunit test.\n- CI rounds:\n- **Round 1** (52d40589): 48 passed. `Changelog Reminder` failed: one\n`[Unreleased]` entry was 518 characters, over the 280-character budget.\n- **Round 2** (f5a66af4): both #892 entries shortened (230 and 257\ncharacters). The `interval: 1` advice moved to the user guide.\n`check-changelog-release-ready.py` passes locally.\n  - The OpenAI review found 0 findings, and there are no review threads.\n\n## Related Issues\n\nFixes #892. Relates to #903 (production queue) and #905 (lockstep never\ncompares, found while fixing this).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T06:07:32Z",
          "tree_id": "b406df3a696d7cf641f1df58d929d6823630c95a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/99f0dd26fb86667f6acba854fd632042c88f4d82"
        },
        "date": 1796710867150,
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
            "value": 118,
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
            "value": 27,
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
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 205,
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
            "value": 63,
            "range": "± 3",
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
            "value": 74,
            "range": "± 2",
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
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 162,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 242,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 209,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 296,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 454,
            "range": "± 14",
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
            "value": 123,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 155,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 203,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 246,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 329,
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
            "value": 433,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 603,
            "range": "± 6",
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
            "value": 400,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 562,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 714,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 81,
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
            "value": 594,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 997,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1519,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 70,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 233,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 862,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43231,
            "range": "± 100",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 202371,
            "range": "± 962",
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
          "id": "6a838e708f9d17f6c39b23c10086d327fd6f72c4",
          "message": "fix(sessions): compare checksums in lockstep sessions (#905) (#909)\n\n## Description\n\nLockstep sessions (`with_max_prediction_window(0)`) never compared a\nchecksum, although desync detection is on by default. Two peers could\ndiverge for the whole session with no `DesyncDetected` event.\n\n**Cause:** lockstep forces `SaveMode::EveryFrame` but skips every save\nin `drive_frame`, so `last_saved_frame()` stays NULL. The checksum send\nguard in `check_checksum_send_interval` needs `frame_to_send <=\nlast_saved_frame()`, so it never passed.\n\n**Fix:**\n- Lockstep with desync detection on reuses the checksum-only ring #892\nadded for `SaveMode::Sparse`, renamed from `sparse_checksum_cells` to\n`checksum_cells`. It holds two cells in lockstep. `drive_frame` requests\na `SaveGameState` into it at each scheduled checksum frame, and rollback\nnever loads it.\n- In lockstep the send guard checks `frame_to_send < current_frame()`\ninstead of `last_saved_frame()`. A lockstep frame is simulated once,\nwith confirmed inputs, so its saved state is final. The report goes out\non the next drive, before the cell could be overwritten.\n- **After a drop:** `disconnect_frame` was cleared only after a\nrollback, which lockstep never runs, so the first drop deferred every\nlater checksum for the rest of the session. Lockstep now clears it on\neach drive, because no lockstep frame ever needs that re-simulation. The\nfresh-context review found this.\n- **If the application ignores the save:** each scheduled frame reports\na Warning that says how to fix it: save with a checksum, or set\n`DesyncDetection::Off`.\n\n**Breaking:** lockstep was documented as never requesting a save. With\ndesync detection on, it now requests one at each scheduled checksum\nframe, used only for its checksum. `LoadGameState` is still never\nrequested. With `DesyncDetection::Off`, nothing changes. The CHANGELOG\nhas a **Breaking:** entry, and `docs/migration.md` has an \"Upgrading\nfrom 0.14\" section with before and after handlers. I chose detection\nover keeping the contract because #905's acceptance needs comparisons.\nKeeping the contract could only have made the gap louder.\n\n**Docs updated:** the `handle_requests!` docs (`src/lib.rs`),\n`with_max_prediction_window` and the hot-join notes (`builder.rs`),\n`docs/user-guide.md`, `docs/specs/api-contracts.md`,\n`examples/request_handling.rs` (the lockstep handler now saves with a\nchecksum), and the `bug-hunt` skill's lens 4, which now lists lockstep\nas known clean.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `updated:\np2p_session_modules_keep_mapped_entry_points_test_visible`.\n`model-impact.py affected` maps `src/sessions/p2p_session.rs` to\nprovisional-ready, terminal-epoch, coordinated-barrier,\ncoordinator-failover, participant-split-view, and double-failure-relay.\nIt reports the verification update as present for all six: the mapped\nvisibility test lists the renamed checksum-cell entry points. No modeled\ntransition changes. The checksum path is outside every model.\n\n- [x] No new or changed proof.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**. The new code adds only\ncomparisons and existing checked helpers.\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n- `tests/sessions/p2p.rs`:\n- `lockstep_still_detects_desync`: intervals 1 and 10, with a divergence\nfrom frame 50.\n  - `lockstep_compares_checksums_without_false_desync`.\n- `lockstep_saves_only_scheduled_checksum_frames`: no saves with `Off`;\nwith `On { interval: 10 }`, saves at 10..190 in order.\n- `lockstep_ignoring_checksum_saves_is_reported`: no false desync, and\nevery miss carries the actionable Warning.\n- Each run asserts that both peers reach frame 200, so a stalled session\ncannot pass.\n- `tests/sessions/peer_drop.rs`:\n`lockstep_survivors_keep_comparing_checksums_after_a_drop` runs three\nlockstep peers. One goes silent, the survivors stall on it and then\nremove it, and the test asserts that both survivors keep comparing to\nframe 150 with no desync.\n- Unit tests: `checksum_ring_is_sized_per_scheduled_frame` gains three\nlockstep rows, and the remaining tests are renamed.\n\n**Red-first:**\n- Commit 62b17c03 adds the lockstep tests alone. On 99f0dd26 they fail:\n`compared == [0, 0]`, no saves, no desync reported. The evidence is\nrecorded on #905.\n- The drop test fails without the lockstep `disconnect_frame` clear:\ncomparisons stay at `[14, 14]`, then `[14, 15]`, after the drop.\n\n**Manual testing performed:**\n- `cargo nextest run --workspace --features tokio,json`: 3876 passed, 78\nskipped.\n- `cargo test --doc`: 168 passed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps`: clean.\n- `cargo build --examples` and `cargo clippy --all-targets -D warnings`:\nclean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` on the head\nrebased onto 37a3ebbc: all checks passed. An earlier run caught a\nredundant intra-doc link in the private rustdoc pass, fixed in f1f0aefc.\n- Violation-site baseline regenerated: the new lockstep Warning, plus\nthe reworded \"Sparse saving setting is ignored\" message.\n- **Cross-platform:** `cargo check --lib` for `wasm32-unknown-unknown`\nand `wasm32-unknown-emscripten`. The other platform lanes run in CI.\n\n**Fresh-context review** (one round): one blocking finding, the drop\ndeferral above, now fixed with its own red test. The remaining items,\nall fixed:\n- the example's lockstep handler;\n- the \"no saving will take place\" Warning;\n- stale \"never saves\" wording;\n- CHANGELOG order;\n- a test comment naming the wrong peer;\n- the last old test name.\n\n## Related Issues\n\nFixes #905. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T07:32:54Z",
          "tree_id": "0a52b8c75452659bd36c87e9ed61c351c2d57cd7",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6a838e708f9d17f6c39b23c10086d327fd6f72c4"
        },
        "date": 1796715977142,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 111,
            "range": "± 4",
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
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 196,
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
            "range": "± 1",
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
            "range": "± 4",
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
            "value": 143,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 191,
            "range": "± 7",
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
            "value": 252,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 348,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 503,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 166,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 186,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 216,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 254,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 302,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 422,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 475,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 570,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 755,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 327,
            "range": "± 5",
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
            "value": 606,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 773,
            "range": "± 18",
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
            "value": 131,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 443,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 715,
            "range": "± 45",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1023,
            "range": "± 31",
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
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 253,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1089,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48327,
            "range": "± 762",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 228493,
            "range": "± 1579",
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
          "id": "3ab0c54b9495e9c861eb27c715af3bf90235cbba",
          "message": "test(mutation): kill or justify the four checksum mutants missed on main (#913) (#914)\n\n## Description\n\n`main`'s Mutation Testing lane has been red since #906 and #909, the two\ndesync-detection checksum fixes. Their diff-scoped runs missed four\nmutants (runs 48000306651 and 48012266197). This PR kills the three that\na test can observe and excludes the one equivalent mutant, with the\nproof in the config. No production code changes. #913\n\n**Killed:**\n- **`lifecycle.rs:1028:22`, `i > 0` → `i >= 0` in `adjust_gamestate`\n(Sparse branch).** The mutant also re-saves the loaded frame's checksum\ncell. `sparse_rollback_does_not_resave_the_loaded_frame` counts\n`SaveGameState` requests between a Sparse rollback's `LoadGameState` and\nits first `AdvanceFrame`. The count is 0 on `main` and 197 over 198\nrollbacks under the mutant.\n- **`lifecycle.rs:2685:53`, `||` → `&&` in `push_checksum_cell_save`.**\nThe existing Sparse tests could not see this, because Sparse re-anchors\nby rolling back about every `max_prediction` frames, and each\nre-simulation refreshes every checksum cell.\n`sparse_save_mode_without_rollbacks_saves_over_stale_checksum_cells`\nruns both peers at input delay 4, so neither predicts and nothing rolls\nback. After the checksum ring wraps, the forward advance must save over\na cell that still holds an older frame's data. Under the mutant the\npeers compare 10 checksums instead of 190 and report 362 cell misses.\n\n- **`p2p_session.rs:4807:35`, lockstep `frame_to_send < current_frame` →\n`<=` in `check_checksum_send_interval`.** In steady play,\n`set_last_confirmed_frame` clamps to `current_frame`, so `frame_to_send\n<= last_confirmed_frame < current_frame` already holds.\n`recover_confirmed_inputs`, though, confirms the current frame without\nadvancing. The mutant then reports that frame's checksum before the\nsession has advanced past it.\n`lockstep_checksum_report_waits_until_the_frame_is_behind_the_session`\n(`src/sessions/p2p_session/tests.rs`) builds that state: frame 5 is\nconfirmed and its cell is saved. It asserts that no report goes out\nuntil the session advances, and that the report then carries frame 5's\nown checksum.\n\n**Excluded as equivalent** (`.cargo/mutants.toml`, matching exactly one\nmutant name):\n- **`p2p_session.rs:128:21`, `interval_frames > 0` → `>= 0` in\n`is_checksum_schedule_frame`.** With an interval of 0, `checked_rem(0)`\nis `None`, so the result is already false. A negative interval is false\neither way, and the only caller's interval is never negative. The\nbuilder also rejects interval 0. The guard stays in the code, because\nremoving it would edit `p2p_session.rs` and trip the #821 path mapping.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test code only)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not user-facing)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Mutation evidence** (CI configuration: nextest `--all-targets`,\nfeatures `tokio,json,hot-join,violation-census`):\n- `cargo mutants --file src/sessions/p2p_session/lifecycle.rs --re\n'lifecycle\\.rs:(1028:22|2685:53): '`: \"4 mutants tested in 6m: 4\ncaught\". That covers both target mutants, plus `>` → `==` and `>` → `<`\nat 1028.\n- `cargo mutants --file src/sessions/p2p_session.rs --re\n'p2p_session\\.rs:4807:35: '`: \"3 mutants tested in 5m: 3 caught\" (`<` →\n`<=`, `==`, and `>`).\n- `cargo mutants --list` with the new config excludes only the\n`is_checksum_schedule_frame` name.\n\n**Red-first:** each new test passes on `main`'s code and fails with its\nmutant applied by hand (counts above).\n\n**Manual testing performed:**\n- `cargo nextest run --workspace` on f0a12739: 3879 passed with\n`tokio,json`, and 3880 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` on f0a12739:\nall checks passed.\n- `python3 -m pytest scripts/tests/test_ci_mutation_workflow.py`: 13\npassed.\n- **Cross-platform:** test-only and mutation-config change; no wire,\nfloat, or session behavior changes.\n\n**Fresh-context review** (a subagent, given the diff and asked to break\nthe equivalence claims): 1 should-fix and 3 nits, all addressed.\n- **Should fix:** the lockstep mutant is not equivalent, because a\nlockstep `recover_confirmed_inputs` path reaches it. Round 1\nre-justified the exclusion as benign timing. CodeRabbit then pointed out\nthat #913 asks for a boundary test when the site is reachable, and so\ndoes the mutation-testing skill for an observable `<` vs `<=`. Round 2\nreplaces the exclusion with the test above.\n- **Nits:** a stale function name, the comment on the legitimate anchor\nsave after a load, and which peer the rollback count covers.\n- **Confirmed:** the interval guard's equivalence; that each regex\nmatches exactly one mutant name; and that both tests are deterministic\nand assert real behaviour.\n\n## Related Issues\n\nFixes #913. Follows #906 and #909 (#892, #905).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T10:31:16Z",
          "tree_id": "27db908f2b9ed762bb9699f99201996951497fd3",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3ab0c54b9495e9c861eb27c715af3bf90235cbba"
        },
        "date": 1796726549991,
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
            "range": "± 2",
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
            "value": 20,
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
            "value": 103,
            "range": "± 6",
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
            "value": 43,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 52,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 59,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 76,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 115,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 160,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 226,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 132,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 167,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 211,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 263,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 316,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 166,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 216,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 297,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 376,
            "range": "± 17",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 366,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 593,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 909,
            "range": "± 57",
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
            "value": 469,
            "range": "± 144",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27127,
            "range": "± 648",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 125971,
            "range": "± 2452",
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
          "id": "a391e8c1768f79a51f5c20221bbadbbff6277bd1",
          "message": "fix(rng): mix restart-varying entropy into the protocol RNG seed (#897) (#915)\n\n## Description\n\nWithout `protocol_rng_seed`, connection IDs and handshake nonces come\nfrom the thread-local `Pcg32` that `random()` uses. Its seed,\n`timing_entropy_seed`, mixed only the thread ID with\n`Instant::now().elapsed()`, which is about 0 and coarse on WASM. 1000\ndraws produced about 38 distinct seeds, so a restarted peer could reuse\nits previous `conn_id` and nonce sequence. That weakens the era fence.\n#897\n\n**Change:**\n- `timing_entropy_seed` now hashes these sources into one seed through a\npure `EntropySources::seed`:\n  - wall-clock time since the Unix epoch;\n  - a process-global draw counter;\n- that counter's address, which ASLR varies per process on most native\ntargets;\n- the process ID, on native targets only, since `std::process::id`\npanics on wasm;\n  - the thread ID;\n  - the elapsed time between two clock reads.\n- Docs on `from_entropy`, `timing_entropy_seed`, and `EntropySources`\nsay which sources differ across restarts. In browsers only the\nmillisecond wall clock does, so two pages started in the same\nmillisecond can still draw the same seed. That case is filed as #911\n(`getrandom` with `wasm_js` is an operator trade-off).\n- `protocol_rng_seed` stays deterministic.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**. A clock before the Unix\nepoch is skipped (`None`), and `std::process::id` is compiled out on\nwasm.\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added:**\n- `entropy_seeds_are_distinct_across_draws`: 1000 draws must give at\nleast 999 distinct seeds.\n- `entropy_seed_changes_with_each_restart_source`: a restarted process's\nfirst draw has the same counter and thread, and in a browser no pid.\nWall-clock time 1 ms apart, the pid, and the counter address must each\nchange the seed on their own.\n\n**Red-first:** b48ccb6d adds only the distinctness test. On `main` it\ngives 38 distinct seeds per 1000 draws. A mutation probe that drops\n`wall_nanos` from the hash turns the restart test red (\"wall-clock time\nalone must change the seed\").\n\n**Manual testing performed:**\n- `cargo nextest run --workspace --features tokio,json`: 3878 passed.\n- `cargo test --doc --features tokio,json`: 168 passed.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `scripts/docs/check-rustdoc-links.py`: exit 0.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n- **Cross-platform:** `cargo check --lib` is clean on\nwasm32-unknown-unknown, wasm32-unknown-emscripten, and wasm32-wasip1.\nThe s390x and wasm runtime lanes run in the merge queue.\n\n**Fresh-context review** (a subagent, given the diff and not my\nconclusions): no blockers, 2 should-fix, and 5 nits, all addressed in\n39dfb2ca.\n- **Should fix:** the distinctness test alone passed from the draw\ncounter even with the restart sources removed. The pure mixing step and\nthe restart test fix that. The browser limit is now documented, and #911\ntracks it.\n- **Nits:** stale `from_entropy` and seed docs, the ASLR wording (\"most\nnative targets\"), a constant that added no entropy (removed), and the\nCHANGELOG wording.\n\n## Related Issues\n\nFixes #897. Part of #903. Follow-up: #911.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T10:53:31Z",
          "tree_id": "8048c4a5eb57855b306ff6ba14d3af1159785de7",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a391e8c1768f79a51f5c20221bbadbbff6277bd1"
        },
        "date": 1796727948528,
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
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 1",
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
            "range": "± 1",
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
            "value": 123,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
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
            "value": 271,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 250,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 344,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 528,
            "range": "± 8",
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
            "value": 171,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 202,
            "range": "± 5",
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
            "value": 326,
            "range": "± 5",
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
            "value": 474,
            "range": "± 10",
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
            "value": 747,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 319,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 448,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 605,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 797,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 96,
            "range": "± 3",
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
            "value": 427,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 716,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 979,
            "range": "± 32",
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
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 244,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1132,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47349,
            "range": "± 764",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 229787,
            "range": "± 5030",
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
          "id": "ad4ba6ed38d80a308cc2673de848ce8b2e63ef69",
          "message": "perf(protocol): skip stale frames in the redundant input batch (#898) (#916)\n\n## Description\n\nA received Input packet carries every frame the peer has not yet seen\nacked. On a link whose RTT spans k frames, that means k frames the\nreceiver already holds, ahead of the new one. `UdpProtocol::on_input`\ndecoded every frame of the batch into its own `Vec<u8>` and only then\nskipped the stale ones. Its staging `SmallVec` also reserved room for\nthe whole batch, so it spilled to the heap above 4 frames. #898\n\n**Change:**\n- `compression::decode_with_max_len_from` RLE-decodes and validates the\nwhole batch exactly as `decode_with_max_len` does, but materializes only\nthe frames from `first_frame` on. A malformed packet therefore fails the\nsame way at any offset.\n- Every frame XORs against the same reference, so the stale prefix is\nskipped by offset.\n- `on_input` passes `stale_frames = last_recv_frame - start_frame + 1`;\nwith a NULL `last_recv_frame` it passes 0. The existing `inp_frame <=\nlast_recv_frame` skip stays as a guard.\n- Wire bytes, the public `decode`, `decode_with_max_len`, and\n`delta_decode` functions, and every staged frame, ack, and violation are\nunchanged. The review traced the gap, NULL, all-stale, and overflow\npaths.\n\n**Speed verdict, stated plainly:** this is an allocator-pressure gain,\nnot a latency gain.\n- At k=5 a receive poll goes from 11 allocations to 5, the same as a\nsingle-frame packet.\n- Criterion shows the stale frames cost under 1% of an ~800 ns poll,\nboth before and after the fix. That is inside run-to-run noise.\n- By the `bug-hunt` rubric this is below the 5% speed bar. It still\nremoves per-packet allocator traffic on every networked session with\nnonzero RTT, and the allocation contract pins it.\n\nPLAN.md drops the finished #897 (merged as #915) and #898 items.\n\n## Type of Change\n\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed.\n`model-impact.py affected --base origin/main` reports none: `on_input`\nand `compression.rs` are not mapped, and `protocol/mod.rs` maps only\nhandshake and floor-relay symbols.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no panics or unchecked\narithmetic in `src/`; the offset math saturates and `try_from` falls\nback to the existing fail-closed path\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Allocation contract** (`tests/allocation_contract.rs`,\n`warmed_networked_p2p_receive_batch_stats`):\n- The fixture drops A's acks while B advances k frames, so B's next\npacket carries k stale frames and one new one. Every compared run drops\nthe acks, the k=0 baseline included.\n- For k = 1, 3, 5, and 7 the receive costs the same allocations as k=0.\nIts bytes grow only by the shared RLE buffer: one encoded `u32` per\nframe. That byte growth doubles as the witness that the stale frames are\nreally in the packet.\n- Before the fix the costs were 6/1056 at k=1, 8/1120 at k=3, and\n14/2768 at k=6.\n- k=6 is skipped: there the measured insert is the 12th `recv_inputs`\nentry, which splits the B-tree leaf. That one-time growth is unrelated\nto the batch. k=8 would stall B at its prediction window.\n\n**Red-first:**\n- 4463bf21 pins the pre-fix baseline.\n- The final contract fails against the pre-fix source: \"stale frames\nmust not allocate\", 6 vs 5.\n- With the ack drop removed, the byte witness fails.\n\n**Unit tests:**\n- `decode_from_returns_the_suffix_and_validates_the_whole_batch`: suffix\nequality at every offset, including past the end. A length mismatch is\nrejected even when every frame would be skipped, and the decoded-length\nlimit still covers the whole batch.\n- `on_input_mixed_stale_and_new_batch_stages_only_new_frames`: frames\n0..=5 arrive, then a resend of 3..=8 whose stale prefix carries other\nbytes. Only 6..=8 are staged, each with its own bytes. The test fails\nwhen `stale_frames` is one too high.\n\n**Benchmark** (`P2PSession/receive_input_with_stale_frames/{0,5}`, setup\nexcluded):\n- Environment: 8-core x86_64 devcontainer, 60 samples, mean.\n- Before the fix: 841.4 ns at k=0 and 845.1 ns at k=5. After: 768.7 ns\nand 765.8 ns.\n- The k=0 path is unchanged by the fix, so its shift is drift between\nruns.\n- A counting-allocator probe of this exact fixture showed 5/6/8/11\nallocations at k = 0/1/3/5 before the fix, and 5 at every k after.\n\n**Mutation:** `cargo mutants --in-diff` on the source diff found 18\nmutants: 1 caught, 17 unviable, 0 missed.\n\n**Manual testing performed:**\n- On 955ef68a, rebased onto a391e8c1:\n- `cargo nextest run --workspace`: 3883 passed with `tokio,json`, and\n3884 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `cargo test --doc` passes 168. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--document-private-items` is clean, and so is `cargo fmt --check`.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed. `check-plan-hygiene.py` passes.\n- **Cross-platform:** receive-path logic only, with no floats, wire\nchanges, or platform-dependent widths. `usize` offsets are bounded by\n`MAX_DELTA_DECODED_FRAMES`. The s390x and wasm lanes run in the merge\nqueue.\n\n**Fresh-context review** (a subagent, given the issue and diff, asked to\nfind any behavior difference): found none, and no blocker. 2 should-fix\nand 4 nits, all addressed in dc087adb.\n- **Should fix:** the k=0 baseline sent an ack the other runs dropped,\nso a channel-block boundary could land in only one of them. Every run\nnow drops acks.\n- **Should fix:** no test of a mixed batch with distinct bytes. Added\nabove.\n- **Nits:** `size_of::<u32>()`; the k=6 dependency comment; comments on\nthe redundant skip and the `try_from` bound; CHANGELOG wording.\n\n## Related Issues\n\nFixes #898. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T11:16:45Z",
          "tree_id": "7afc6c10ca06f119631d08ba950d00c7bde2ed6f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ad4ba6ed38d80a308cc2673de848ce8b2e63ef69"
        },
        "date": 1796729363355,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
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
            "value": 74,
            "range": "± 0",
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
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 130,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 195,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 228,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 368,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 90,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 103,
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
            "value": 147,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 248,
            "range": "± 1",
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
            "value": 352,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 490,
            "range": "± 3",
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
            "value": 313,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 478,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 595,
            "range": "± 10",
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
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 365,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 592,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 857,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 50,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 738,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 714,
            "range": "± 13",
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
            "value": 53,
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
            "value": 817,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36230,
            "range": "± 1195",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182981,
            "range": "± 2351",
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
          "id": "7ae08d5ff17ac63441ad0ad3a594f38ce49575c2",
          "message": "perf(protocol): build input connect-status snapshots only for spectators (#899) (#917)\n\n## Description\n\nEach `Event::Input` carried an `Arc<[ConnectionStatus]>` snapshot of the\npacket's connect-status gossip. `UdpProtocol::on_input` reused the\nprevious snapshot only when the gossip was byte-identical. On a live\nlink, `last_frame` advances every frame, so every received input packet\nallocated a fresh snapshot of N statuses. Only the spectator session\nreads it. `P2PSession` matches `Event::Input { input, player, .. }` and\nreads connect status from the endpoint, which\n`merge_peer_connect_status` keeps updating on every packet. #899\n\n**Change:**\n- `Event::Input.peer_connect_status` is now\n`Option<Arc<[ConnectionStatus]>>`. It is built only after\n`UdpProtocol::enable_input_connect_status_snapshots()`.\n- `SessionBuilder` opts in on every spectator host endpoint, and that is\nthe only place spectator hosts are created.\n- P2P endpoints emit `None` and never build a snapshot.\n- `rearm_for_rejoin` carries the opt-in across the rebuild.\n- If a spectator ever saw `None`, it drops that host with one\n`InternalError` and a `Disconnected` event. Silently skipping inputs it\nhas already acked would stall the stream.\n- The fuzz helper opts in, so the snapshot cache stays fuzzed.\n- No wire change. Nothing P2P-side read the event's snapshot.\n\n**Result:** the warmed networked P2P receive poll costs 4 allocations\nand 992 bytes at N = 2, 4, and 16, where it was 5/1024 at N=2. Its cost\nno longer grows with the player count. This removes allocator traffic on\nevery received input packet in every P2P session. It is an\nallocator-pressure gain, like #898, and has no separate latency\nbenchmark.\n\nPLAN.md drops the finished #899 item. The violation-site baseline\nregisters the one new `InternalError` site, regenerated with\n`violation_sites.py --write`.\n\n## Type of Change\n\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed.\n`model-impact.py affected --base origin/main` reports none: `on_input`,\nthe event, and the builder are not mapped, and the spectator change is\nin `handle_event`, not the mapped `merge_connection_status`.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Allocation contract** (`tests/allocation_contract.rs`): the warmed\nnetworked P2P receive tightens from a 6/1280 ceiling to exactly 4/992,\nand N=4 and N=16 must equal N=2.\n\n**Red-first:** applied to the #898 head, the tightened ceiling fails:\n\"warmed 2-player networked P2P receive used 5 allocation operations\n(ceiling 4)\".\n\n**Tests added:**\n- `on_input_without_opt_in_builds_no_status_snapshot`: a P2P endpoint\nemits `None` and its cache stays empty while the gossip changes.\n- `spectator_drops_a_host_whose_input_carries_no_status_snapshot`: one\nError, `Some(host_index)`, and a `Disconnected` event.\n- Tests that check snapshot sharing now opt in explicitly: the reuse\nunit test and the property test. Both still assert event counts, so a\nmissing snapshot fails them rather than being filtered out.\n\n**Probes:**\n- An empty `enable_input_connect_status_snapshots` fails 12 of 46\nspectator tests.\n- Deleting the builder's call fails to compile, because the setter\nbecomes dead code.\n\n**Manual testing performed:**\n- On 7c4f379b; the rebase onto ad4ba6ed left the tree byte-identical:\n- `cargo nextest run --workspace`: 3885 passed with `tokio,json`, and\n3886 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `cargo test --doc` passes 168. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--document-private-items` and `cargo fmt --check` are clean.\n- On 76be3346 (adds only the baseline TSV and PLAN.md):\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n- The violation-site baseline gains exactly one line, for the new\n`InternalError` site.\n  - `check-plan-hygiene.py` passes.\n- **Cross-platform:** no wire, float, or width change; `Option<Arc<_>>`\nis the same on every target. The s390x and wasm lanes run in the merge\nqueue.\n\n**Fresh-context review** (a subagent, asked to find spectator paths\nwithout the opt-in and P2P readers of the snapshot): found neither, and\nno blocker. 1 should-fix and 5 nits, all addressed in 7c4f379b.\n- **Should fix:** a misplaced rustdoc.\n- **Nits:**\n  - `rearm_for_rejoin` now carries the flag.\n  - The `None` arm drops the host visibly, and a test pins it.\n  - Stale snapshot comments are reworded.\n  - The contract asserts equality across N.\n  - The fuzz helper opts in.\n\n## Related Issues\n\nFixes #899. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T11:33:58Z",
          "tree_id": "185204e569048c966c9580a883221209ae274090",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7ae08d5ff17ac63441ad0ad3a594f38ce49575c2"
        },
        "date": 1796730444703,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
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
            "value": 21,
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
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 55,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 178,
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
            "value": 22,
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
            "value": 26,
            "range": "± 6",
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
            "value": 81,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 107,
            "range": "± 1",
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
            "value": 142,
            "range": "± 0",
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
            "value": 189,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 301,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 448,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 111,
            "range": "± 0",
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
            "value": 192,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 231,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 298,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 327,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 395,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 539,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 248,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 339,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 510,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 707,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 87,
            "range": "± 0",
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
            "value": 553,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 939,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1375,
            "range": "± 8",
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
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 752,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 721,
            "range": "± 27",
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
            "value": 67,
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
            "value": 939,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43109,
            "range": "± 142",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 206209,
            "range": "± 1083",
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
          "id": "786738c0ad714cf485cfb48b6a187299f289d97b",
          "message": "fix(sessions): restore session state when a rollback's replay fails (#900) (#919)\n\n## Description\n\n**Problem:** `P2PSession::adjust_gamestate` mutates the session before\nits replay can fail:\n- `load_frame` moves `current_frame` and `last_saved_frame` back.\n- `reset_prediction` clears each input queue's prediction,\n`first_incorrect_frame`, and `last_requested_frame`.\n- The replay then calls `synchronized_inputs` (which mutates queue\nprediction state), `save_current_state`, and `advance_frame`.\n\nIf `synchronized_inputs` failed mid-replay, the call returned\n`Err(SynchronizedInputsFailed)` and the caller dropped the requests. The\napplication never loaded or advanced, but the session was left partly\nrewound and had forgotten the misprediction that caused the rollback.\n#900\n\n**Change:**\n- The load and replay move into `load_and_replay`. Before it runs, the\nsession captures a `RollbackCheckpoint` via\n`SyncLayer::rollback_checkpoint`: the current and last-saved frames,\nplus each queue's `PredictionCheckpoint`\n(`InputQueue::prediction_checkpoint`).\n- The checkpoint is a `SmallVec<[_; 4]>`, so there is no heap allocation\nfor up to 4 players.\n  - If that reservation fails, it errors before anything is mutated.\n- On `Err`, the session:\n  - restores the checkpoint;\n  - restores `pending_replay_checksum_refresh`;\n  - truncates the requests it pushed.\n- The `on_rollback` telemetry now fires next to\n`metrics.record_rollback`, after the replay succeeds. A failed rollback\nis not reported as completed.\n\n**Behavior after a failed replay:** the session stays at its starting\nframe and the misprediction stays flagged. The next `advance_frame`\nretries the rollback and returns the same error until the inputs it\nneeds exist. `adjust_gamestate`'s `# Errors` doc and the CHANGELOG say\nso. Successful rollbacks are unchanged.\n\n**Not in this PR:** `drive_frame` can still return `Err` after a\nrollback that *succeeded*, and `SyncTestSession::adjust_gamestate` keeps\nthe old pattern (practically unreachable). Both are #918, a P3\nfollow-up; the `drive_frame` half edits the whole-file-mapped\n`p2p_session.rs`.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed.\n`model-impact.py affected --base origin/main` reports none.\n`adjust_gamestate` and `load_and_replay` are not mapped symbols in\n`lifecycle.rs`, the sync-layer and `input_queue/query.rs` additions are\nunmapped, and `hot_join.rs` changes only comments.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red-first on `main` (ad4ba6ed):**\n- `incomplete_resimulation_does_not_record_completed_rollback` gains\nassertions on the frame, the saved-frame cursor, and the requests. On\nmain it failed: `left: Frame(0)`, `right: Frame(4)`.\n- New `failed_rollback_restores_frame_and_prediction_state` sets up 2\nplayers with recording on and a flagged misprediction at frame 2, then\ndrops the local queue. On main it failed: `left: Frame(2)`, `right:\nFrame(4)`. It now checks:\n  - whole-queue state, via the `Debug` of every `InputQueue` field;\n  - that the misprediction is still flagged;\n  - that no requests were added and no replay refresh is pending.\n\n**Added in review round 1:**\n- `advance_frame_retries_a_failed_rollback_without_moving` calls\n`advance_frame` twice. Both return the same `SynchronizedInputsFailed`,\nthe frame is unchanged, the misprediction stays flagged, and\n`rollback_count` is 0.\n- `rollback_checkpoint_restores_a_partial_replay` (sync layer) restores\nafter a load, a reset, and two saved and advanced replay frames.\n\n**Probes:**\n- Skipping the replay-refresh restore fails 1 test; skipping the request\ntruncation fails 2.\n- An empty `restore_rollback_checkpoint` is `main`'s behavior, which the\nred tests fail on. An empty `restore_prediction_checkpoint` fails the\nmisprediction and `Debug` assertions.\n\n**Manual testing performed:**\n- On 5356da9a (rebased onto 7ae08d5f):\n- `cargo nextest run --workspace`: 3888 passed with `tokio,json`, and\n3889 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `cargo test --doc` passes 168. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--document-private-items` and `cargo fmt --check` are clean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n- `check-plan-hygiene.py` passes, and the CHANGELOG entry is 270\ncharacters, within the 280 budget.\n- The violation-site baseline gains one line, for the\n`rollback_checkpoint` reserve failure (`InternalError`).\n- PLAN.md drops the finished #900 item.\n- **Cross-platform:** no wire, float, or width change.\n\n**Fresh-context review** (a subagent, asked to find unrestored state and\njudge the restore semantics): no blocker, and it confirmed every\nmutation in `load_and_replay` is restored. Addressed in round 1:\n- **Should fix 1:** `on_rollback` now fires after success.\n- **Should fix 2:** the retry behavior is documented.\n- **Nits:** a retry test through `advance_frame`, a partial-replay\nsync-layer test, and stale comments in `lifecycle.rs`, `hot_join.rs`,\nand `tests.rs`.\n- **Moved to #918:** the remaining `drive_frame` and SyncTest atomicity.\n\n## Related Issues\n\nFixes #900. Follow-up: #918. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T12:01:19Z",
          "tree_id": "3306140462b0b5d2fcd8b819a3f4e5a68ce4f98d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/786738c0ad714cf485cfb48b6a187299f289d97b"
        },
        "date": 1796732095361,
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
            "range": "± 3",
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
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 198,
            "range": "± 1",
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
            "value": 127,
            "range": "± 1",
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
            "value": 198,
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
            "value": 250,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 346,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 503,
            "range": "± 7",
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
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 184,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 275,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 327,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 408,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 566,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 768,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 321,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 444,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 610,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 794,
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
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 458,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 732,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1040,
            "range": "± 21",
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
            "value": 857,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 808,
            "range": "± 17",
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
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 220,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1029,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47369,
            "range": "± 663",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 226815,
            "range": "± 1588",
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
          "id": "4a8c478a471c56333f6837b276386289c7013a8b",
          "message": "test(alloc): run stats_alloc contracts on the process's only thread (#823, #826) (#920)\n\n## Description\n\n**Root cause of the #823 and #826 allocation-contract flakes, and the\nfix.**\n\nThe `stats_alloc` contracts count the **process-global** allocator.\nUnder the default libtest harness, the test runs on a spawned thread.\nRight after the spawn, libtest's main thread allocates its own\nbookkeeping. When that thread is scheduled late, its allocations land\ninside an early measured region, and the exact-equality repetition\nassertions fail. The cause is the harness, not `src/`.\n\n**Evidence:**\n- **CI logs** (jobs 145584429832, 145771016742, 145919250699): the\nfailing test takes 5–8 ms. That rules out libtest's 60-second \"running\nfor over\" warning. Each job ran the command once.\n- **Throwaway probe:** the test thread opens a `Region` and only sleeps\nfor 30 ms. A recording allocator, used only in the probe, flagged which\nthread made each allocation. Results from 300 direct runs of each\nbinary:\n\n| Harness | Runs with foreign allocations | Burst |\n| --- | --- | --- |\n| libtest (default) | **17 / 300** | `[148, 608, 48, 96]` bytes, all\nfrom another thread |\n| `harness = false` | **0 / 300** | none |\n\n- **The burst matches every recorded failure:**\n- #823's first failure: +4 allocations and +900 bytes (5/1028 vs 1/128)\n= 148 + 608 + 48 + 96.\n  - #826: +1 allocation of 148 bytes, the burst's first.\n- #823 on i686: +2 allocations and +404 bytes, which fits a partial\nburst with 32-bit sizes.\n- The macOS note at the top of\n`warmed_hot_paths_obey_allocation_contracts` (\"six one-time allocations\n… before the control ran\") is consistent with the same mechanism.\n\n**Fix (test-only):**\n- New `tests/common/single_thread_harness.rs`:\n- `single_thread_main!(test_fn)` defines `main`, which runs the one test\non the main thread of a `harness = false` binary. It speaks the libtest\nCLI subset that `cargo test` and `cargo nextest` use: `--list` (with\n`--format terse` and `--ignored`), name filters, `--exact`, `--skip`,\n`--flag=value` forms, and flags it ignores such as `--nocapture` and\n`--test-threads N`. Output is plain text only. A failing test panics on\nmain, so the exit code is 101, as with libtest.\n- **Tripwire:** the macro also emits a `#[test]` that always fails.\nrustc compiles `#[test]` only for libtest, so it is absent from the\n`harness = false` build. If the `Cargo.toml` entry is lost, libtest\nwould otherwise find no test and pass. Verified: dropping the entry for\n`stats_alloc_contract` fails it with \"must be built with `harness =\nfalse`\".\n- `assert_single_threaded()` runs before every `Region::new`. It fails\nif the test is not on the `main` thread, which is red under libtest.\nWhere the platform exposes the count, it also fails if the thread count\ngrew since start-up. Verified: a fixture that left a parked thread\nrunning failed with \"thread count grew from 1 at start-up to 2\". The\ncheck compares with the start-up count rather than 1, because under\n`qemu-user` `/proc/self/task` also lists the emulator's thread, which\nnever allocates on the guest heap.\n- `Cargo.toml` gives `allocation_contract`,\n`periodic_allocation_contract`, and `stats_alloc_contract` explicit\n`[[test]] harness = false` entries. Each binary already holds exactly\none test.\n- The sync-test repetition message now names the absolute frame, like\nthe all-local P2P row (#826 acceptance).\n- Stale comments in the three binaries now name the #823 mechanism; the\nmacOS warm-up note was most likely the same burst.\n- The testing skill gets a subsection, \"Allocation Contracts Run Alone\",\nand PLAN.md drops the finished item.\n\n`#![forbid(unsafe_code)]` stays on every contract file. No ceiling,\nrepetition, or warm-up changes.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build changes\n\n## Verification Impact\n\n- [x] `none`: test, build, and docs only; `model-impact.py affected\n--base origin/main` reports none.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test code; failures are\nassertions)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red-first:** `assert_single_threaded` called from a libtest `#[test]`\n(a scratch binary) fails with `left:\nSome(\"guard_rejects_the_libtest_harness\")`, `right: Some(\"main\")`. An\nearlier Linux-only version of the guard, run inside the\nlibtest-harnessed `allocation_contract`, failed `left: 2, right: 1` (2\nthreads).\n\n**Manual testing performed:**\n- On a38a8c14 (rebased onto 786738c0):\n- `cargo nextest run --workspace`: 3888 passed with `tokio,json`, and\n3889 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n- `cargo test --doc` passes 168. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--document-private-items` and `cargo fmt --check` are clean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed. `validate-agent-skills.py` and `check-plan-hygiene.py` pass.\n- **aarch64 under `qemu-aarch64`,** with the CI lane's GCC linker\noverride: all 3 binaries pass. Before the guard compared with the\nstart-up count, all 3 failed with 2 threads, which is how the emulator's\nthread was found.\n- **`cargo test --test allocation_contract`** with no args, `-- --list`,\na non-matching filter, `-- --exact NAME`, `-- --ignored`, and `-- --skip\nwarmed --test-threads 4`: each prints libtest-shaped output and runs or\nskips correctly. Also checked on the binary directly: `--list\n--format=terse`, `--skip=X`, `--help`, and `--format=terse\n--test-threads=2 FILTER`.\n- **`cargo nextest list`** shows each binary's single test, and `cargo\nnextest run` passes them.\n\n**Fresh-context review** (a subagent, asked to find CLI gaps across\nevery CI runner, threads the guard misses, and weaknesses in the\ndiagnosis): no blocker. It traced nextest, tarpaulin (`--skip\nmulti_process` as two tokens), the aarch64-QEMU lane, and the s390x,\nMiri, and sanitizer lanes (which never run these binaries), and found no\nother thread-spawning code in the fixtures. It also inferred that\nlibtest's 4-bucket HashMap insert is 148 bytes, matching the burst's\nfirst allocation. Addressed in a38a8c14:\n- **Should fix 1:** the libtest tripwire. The suggested `#[cfg(test)]\ncompile_error!` could not work, because Cargo sets `cfg(test)` for test\ntargets even with `harness = false`.\n- **Should fix 2:** the per-region thread guard.\n- **Nits:** the CLI `=` forms, pluralization, and `--help`; one test\nname per binary via `stringify!`; stale comments; and the skill\nsubsection.\n\n## Related Issues\n\nFixes #823. Fixes #826. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T12:35:59Z",
          "tree_id": "d030c2efa1ef9fba2440a18e538873b63382cdf6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4a8c478a471c56333f6837b276386289c7013a8b"
        },
        "date": 1796734196384,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 1",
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
            "value": 55,
            "range": "± 0",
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
            "range": "± 1",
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
            "value": 130,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 201,
            "range": "± 3",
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
            "value": 231,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 383,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 95,
            "range": "± 3",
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
            "value": 128,
            "range": "± 9",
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
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 262,
            "range": "± 2",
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
            "value": 365,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 492,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 229,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 318,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 474,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 599,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 387,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 630,
            "range": "± 50",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 887,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 32,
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
            "value": 690,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 665,
            "range": "± 34",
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
            "value": 49,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 183,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 757,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35469,
            "range": "± 390",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 176053,
            "range": "± 782",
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
          "id": "6505c2b1858bd4703aa7d564234df113089f4a2f",
          "message": "test(simulation): N=16 lossy coordinated removal with a per-poll journal bound (#813) (#921)\n\n## Description\n\n**#813: an end-to-end N=16 lossy coordinated removal, with the per-poll\ndrop-control journal bound asserted and proven to bite.** Test-only.\nEvery other lossy removal row runs at N≤5, while the relay budget at\nN=16 is `128 / 15 = 8` journal entries per poll.\n\n**The row** (`n16_lossy_partitioned_removal_commits_on_every_survivor`,\nfirst commit 6ca6b251):\n- N=16 graceful removal of peer 15 under Rough and Swarm background\nloss.\n- The target's packets to peers 1–8 are cut from step 500, and the\nremoval is started by peer 1, which has only relayed history. Heal at\nstep 750.\n- It asserts that:\n  - the loss and the cut are live, and the target was in steady state;\n- the oracle passes, and every survivor commits the drop, keeps Running,\nand confirms past the target;\n  - the trace reproduces.\n- **New:** a redundant spectator on peer 0 (still hears the target) and\npeer 2 (cut from it). The oracle checks the spectator's display against\nthe survivors' confirmed history. The row also asserts that it keeps\nboth hosts and displays past the target: 497 and 653 frames, against the\ntarget's 142 and 276.\n\n**The journal-bound assertion (7c7878df, sharpened in 64fb8ac3):**\n- `RunOptions::drop_journal_poll_probe`, opt-in and observational, reads\n`peer_metrics` before and after each `poll_remote_clients`. It records,\nper directed edge, a histogram of the `DropReport` + `DropBackfill`\nmessages one poll queued to that endpoint. The row's probe-off rerun\nreproduces the exact trace.\n- A steady poll in `drive_coordinated_drop`'s bounded branch queues to\neach endpoint at most **3 local reports + one 8-entry relay slice =\n11**. The 3 are Inventory and Ready, plus Committed once committed; a\nBackfill-phase coordinator's cut announcement takes the Committed slot.\nOther traffic rides on top:\n- once per entry: the first relay of each newly learned report or chunk,\n`mark_ready`, and the committed report;\n- every poll while it lasts: the donor's chunks, and the re-relay of a\ndirectly received cut or donor announcement.\n- So the row bounds **each edge's total above 11 per poll by 64**. That\ncovers about 3 × 14 first-sight entries plus 3 transitions, with room\nfor this row's one backfill chunk and the announcements, however many\npolls the attempt takes. The literals are independent of\n`COORDINATED_DROP_RELAY_BUDGET`, as in the unit census\n`n16_removal_bounds_relayed_drop_control_journal_per_poll`.\n\n| Relay budget | Per-edge excess over 11 (worst to best edge) | Per-poll\nmax | Row |\n| --- | --- | --- | --- |\n| 128 (current) | 24–25 to 12–14 | 16–17 | ✅ green |\n| 256 (a slice of 17) | 185–201 to 146–165 | 23–25 | ❌ red: \"peer 0\nqueued 201 journal messages to peer 1 above the steady 11 per poll, more\nthan the 64 one-off allowance\" |\n| `usize::MAX` (whole journal) | 487–522 to 406–444 | 34–36 | ❌ red:\n\"... queued 458 ...\" on the first edge reached |\n\nThe whole-journal mutation still commits the removal at N=16 under this\nloss, so without the new assertion the row stayed green. Both mutations\nwere local and uncommitted. #813's acceptance accepts \"changes or fails\nthe row\"; this row now fails.\n\n**Rejected statistics, measured first:**\n- The per-poll **maximum** is not a sound bound: one poll can carry\nfirst-sight relays of up to 14 newly learned entries.\n- **Sends minus inbound** showed an excess of at most 3 both ways,\nbecause under the mutation every peer re-broadcasts, so inbound grows\ntoo.\n- **Quiet polls** sent at most 1 both ways.\n- A **majority of pairs within 11** (62–64% against 12%) worked, but the\nreview showed it is fragile in the false-red direction: an attempt that\ncommits in fewer polls lowers the share.\n\nNo production change. No mapped verification impact: a committed\nmutation hook in `coordinated_drop.rs` would have tripped the whole-file\nmapping (#821), so the mutation proof is recorded here instead.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: test-only; `model-impact.py affected --base origin/main`\nreports no mapped verification impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test code; failures are\nassertions)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red-first:** see the table above. Both mutations fail on the per-edge\nexcess assertion, while the removal itself still commits. On the current\ncode the row passes in 20–23 s, with and without `hot-join`.\n\n**Manual testing performed:**\n- On 64fb8ac3 (rebased onto 4a8c478a):\n- `cargo nextest run --workspace`: 3889 passed with `tokio,json`, and\n3890 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`:\nclean.\n  - `cargo test --doc` passes 168, and `cargo fmt --check` is clean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed. `check-plan-hygiene.py` passes, and `model-impact.py affected\n--base origin/main` reports no mapped impact.\n- The row with and without `hot-join`, plus the two local mutations of\n`COORDINATED_DROP_RELAY_BUDGET` (256 and `usize::MAX`), each reverted\nafterwards.\n\n**Fresh-context review** (a subagent, asked to check the 3 + 8 reading\nagainst `drive_coordinated_drop`, whether the probe is observational,\nthe harness edge cases, and the spectator): no blocker.\n- It counted the local artifacts per phase and confirmed that 11 is the\ntrue steady maximum, reached only in Committed.\n- It confirmed that `peer_metrics` is `&self` with no RNG use, that the\nserde attributes keep old artifacts loading, that the harness has a\nsingle `poll_remote_clients` site, and that spectator endpoints never\nreceive drop-control traffic.\n\nAddressed in 64fb8ac3:\n- **Should fix:** the doc called the per-poll re-sends \"one-off\". Also,\nthe majority statistic was fragile; it is replaced by the per-edge\nexcess bound above.\n- **Nits:**\n  - The `after < before` comment now names the hot-join rearm.\n- The spectator assertion uses a 100-frame margin. The suggested\n`HEAL_AT` is a step, not a frame.\n- The comments say the spectator links are clean, and the measured\nnumbers are reconciled.\n\n## Related Issues\n\nFixes #813. Part of #903. Relates to #543, #812.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T13:24:58Z",
          "tree_id": "abff1a11bcca5128bc76e7e8cc25988f351df3a8",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6505c2b1858bd4703aa7d564234df113089f4a2f"
        },
        "date": 1796737103276,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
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
            "value": 21,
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
            "value": 23,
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
            "value": 71,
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
            "value": 87,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 194,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 228,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 369,
            "range": "± 15",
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
            "value": 117,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 157,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 206,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 273,
            "range": "± 2",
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
            "value": 359,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 493,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 227,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 313,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 470,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 585,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 116,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 370,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 597,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 846,
            "range": "± 21",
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
            "value": 714,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 692,
            "range": "± 16",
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
            "value": 49,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 183,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 756,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35348,
            "range": "± 158",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 175013,
            "range": "± 289",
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
          "id": "08b741601df129e672f63a7737f7217cea073b80",
          "message": "fix(sessions): restore SyncTest state when a rollback's replay fails (#918) (#922)\n\n## Description\n\n**The SyncTest half of #918: a rollback whose re-simulation fails now\nleaves `SyncTestSession` at the frame it started from.** This is the\nSyncTest twin of #900, which fixed `P2PSession` in #919.\n\n**The defect.** `SyncTestSession::adjust_gamestate` calls `load_frame`\nand `reset_prediction` before a replay that can return\n`SynchronizedInputsFailed`. On that error, the session was left at the\nrollback target, or partly rewound for a failure past the first step.\nMeanwhile the application, which never receives the requests, stayed at\nthe start frame.\n\n**Red-first:** `failed_rollback_replay_restores_frame_cursors` truncates\nan input queue so the replay cannot assemble inputs, then advances. On\n`main` it fails:\n\n```text\nassertion `left == right` failed: a failed replay must leave the session at the frame it started from\n  left: Frame(4)\n right: Frame(6)\n```\n\n**The fix:**\n- `adjust_gamestate` captures the #900 rollback checkpoint first: the\nframe cursors and every queue's prediction state. If the replay fails,\nit restores the checkpoint and drops this call's requests. The old body\nis now `load_and_replay`.\n- SyncTest rolls back on every advance past `check_distance`, so it\nkeeps one checkpoint per session and refills it in place with the new\n`SyncLayer::rollback_checkpoint_into`, which reuses the buffer. A fresh\ncheckpoint per frame would spill past its inline four above four\nplayers. `rollback_checkpoint()` is now built on `_into`.\n- `restore_rollback_checkpoint` now borrows the checkpoint, so the P2P\ncall site changes by one `&`.\n\n**Why a capacity test, not a pointer test:**\n- `rollback_checkpoint_into_reuses_its_buffer` fills a checkpoint from a\n32-queue layer, then refills it from a 16-queue layer, and asserts the\ncapacity is unchanged.\n- I first compared buffer pointers. A drop-and-reallocate mutation\npassed that test vacuously, because the allocator handed back the freed\nblock. The capacity version fails under the same mutation.\n- `tests/allocation_contract.rs` runs SyncTest with `check_distance(0)`,\nso it never takes this path.\n\n**Scope:**\n- Dropping a *successful* SyncTest rollback's requests, as the later\n`MissingLocalInput` return does, is harmless. `save_current_state` and\n`load_frame` never modify cell contents, and the cursors end where they\nstarted; the review confirmed this.\n- The `drive_frame` half of #918 edits `p2p_session.rs`, so it waits on\nthe #821 gate decision.\n- A pre-existing, internal-only tail path (a failing\n`synchronized_inputs` after inputs are pushed) is recorded on #918.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change which fixes an issue)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact. `sync_test_session.rs` and `src/sync_layer/`\nare unmapped, and the `lifecycle.rs` edit (one `&`) is outside every\nmapped symbol.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no\n`unwrap`/`expect`/`panic!` in production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have updated `CHANGELOG.md` (Unreleased, Fixed)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] My changes generate no new compiler warnings\n- [x] I have updated the documentation accordingly (the `# Errors`\nsection of `SyncTestSession::advance_frame`)\n\n## Testing\n\n**Manual testing performed:**\n- On e909fdb7 (from 4a8c478a):\n- `cargo nextest run --workspace`: 3890 passed with `tokio,json`, and\n3891 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo clippy --workspace --all-targets -- -D warnings` with the\nmerge-queue feature set: clean.\n- `cargo test --doc`: 168 passed. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--document-private-items`: clean.\n  - The full `agent-preflight.py --full --auto-fix` passed.\n- Round 1 (b7440b3a) changes only docs and the CHANGELOG. I re-ran\nrustdoc `-D warnings`, `cargo fmt --check`, the changelog budget check\n(max entry 270 characters), the 5 rollback-checkpoint tests (#900's P2P\ntests included), and the full `agent-preflight.py --full --auto-fix`,\nwhich passed again.\n- After rebasing onto 6505c2b1 (#921 touched only `tests/simulation` and\nPLAN.md): `cargo check --tests`, the 5 rollback-checkpoint tests, and\nthe gate (no mapped impact) all pass.\n\n**Fresh-context review** (a subagent, asked what the SyncTest replay\nmutates beyond the checkpoint, about stale-checkpoint reuse, the red\ntest's validity, and performance): no blocker.\n- It traced every field the replay touches against what the checkpoint\ncaptures.\n- It confirmed that a failed capture returns before any restore, and\nthat the red test fails on both the frame and the queue assertions\nwithout the fix.\n\nAddressed in b7440b3a:\n- The CHANGELOG wording.\n- The `rollback_checkpoint_into` failure doc.\n- The `# Errors` section.\n- A test-doc note on part-way failures.\n\nNot taken:\n- Checking `MissingLocalInput` before the rollback: it changes error\nprecedence for no correctness gain.\n- A `debug_assert` in restore: `zip` over queues is the established #900\nbehavior, and the test fixtures deliberately truncate.\n\n## Related Issues\n\nPart of #918 (the SyncTest half; the `drive_frame` half waits on #821).\nPart of #903. Follows #900 / #919.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-08T13:42:02Z",
          "tree_id": "8e550bb4fbd7d9371db0db647ef6dfebf6959e4d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/08b741601df129e672f63a7737f7217cea073b80"
        },
        "date": 1796738051988,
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
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 115,
            "range": "± 0",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 200,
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
            "range": "± 1",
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
            "value": 26,
            "range": "± 1",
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
            "value": 89,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 120,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 114,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 160,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 236,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 202,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 296,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 445,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 101,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 152,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 197,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 244,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 319,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 343,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 432,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 592,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 276,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 374,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 541,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 656,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 81,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 112,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 585,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 971,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1479,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 788,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 760,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 70,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 230,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 890,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 40843,
            "range": "± 159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193449,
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
          "distinct": false,
          "id": "4f2ea673aaa1665b7fbbc245e89e7a62fe56c471",
          "message": "perf(sessions): encode local input once per frame for every endpoint (#893) (#910)\n\n## Description\n\n`drive_frame` serialized the same local inputs once for each remote\nendpoint, and each endpoint allocated a fresh buffer for its queued\ncopy. The spectator fan-out did the same for every spectator. #893 is\nqueue item 2 in #903.\n\n**Change:**\n- `InputBytes::encode_inputs_into` encodes one frame into a caller's\nbuffer and reuses its capacity. `try_from_inputs` now wraps it, so both\nproduce the same bytes. The protocol module exposes it to sessions as\n`encode_shared_input`, which reports a failed encode as the same\nviolation `send_input` did.\n- The session encodes the local inputs once per frame into\n`shared_input_bytes`, then passes the bytes to every remote endpoint's\nnew `UdpProtocol::send_encoded_input`. Spectators share one encoding per\nconfirmed frame, through the same buffer.\n- The encode is lazy. It runs at the first endpoint that passes its\nreadiness check (`ready_to_send_input`: Running, then the pending-output\nlimit). So every endpoint is checked before anything is encoded, as on\n`main`, and a peer at its limit is still disconnected even when the\ninputs cannot be encoded. A failed encode is reported once per frame\nrather than once per endpoint.\n- `send_encoded_input` copies the bytes into the buffer that the\nendpoint's last ack freed. `apply_classified_ack_frame` keeps the\nreplaced reference's `Vec` as a single `spare_input_bytes`. A warmed\nsend therefore allocates only its own delta/RLE output and its\nconnect-status copy. Both have to stay per endpoint, because each delta\nis taken against that peer's last acked input.\n- `send_input` keeps its order of checks: Running, then the\npending-output limit, then the reference length. It is now\n`#[cfg(test)]`, since production uses the shared path. Comments that\nnamed `send_input` as the production send now name `send_encoded_input`.\n- Wire bytes are unchanged.\n\n**Measured:**\n- Allocations on peer 0 of a warmed full mesh, per frame:\n\n  | Peers (N) | Before | After |\n  | --- | --- | --- |\n  | 2 | 3 ops / 58 B | 2 ops / 54 B |\n  | 4 | 9 ops / 174 B | 6 ops / 162 B |\n  | 8 | 22 ops / 694 B | 15 ops / 666 B |\n  | 16 | 46 ops / 2438 B | 31 ops / 2378 B |\n\n- The two-peer send contract tightens from 3/64, 3/84, and 4/440 to\n2/54, 2/66, and 3/362.\n- `cargo bench --bench h16p_mesh -- advance_frame`, \"H-16P\nadvance_frame/warmed_mesh\". Run on an 8-vCPU devcontainer with criterion\ndefaults, in the same worktree and target directory: first\n`--save-baseline pre893` with `src/` at 6a838e70, then `--baseline\npre893` on this head.\n\n  | Mesh | Before | After (final head) | Change |\n  | --- | --- | --- | --- |\n  | N=8 | 40.37 µs | 39.32 µs | −4.0% (CI −4.9% to −3.1%) |\n  | N=16 | 195.1 µs | 186.3 µs | −4.9% (CI −5.4% to −4.4%) |\n\nBoth have p = 0.00. An earlier run on the first commit, before the\nreview fix added the lazy encode, measured −7.4% and −5.4%. The gap at\nN=8 is mostly run-to-run noise on a shared devcontainer. The benchmark\ntimes every peer's whole advance, and the send is only part of that. By\nthe #903 rubric this is a P2/P3 speed gain, not the P1 (≥20%) that the\nissue estimated from reading the code. The firm result is the allocation\nreduction above.\n\n**Docs:**\n- A CHANGELOG `Changed` entry.\n- In the `bug-hunt` skill, lens 5 lists the encode-once send as known\nclean and narrows its coverage gap: R>1 meshes are now covered on the\nsend path.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature). A performance change with identical behavior.\n\n## Verification Impact\n\n- [x] `none`: the Model-Impact Gate passes, and `model-impact.py\naffected --base origin/main` reports no mapped verification impact, with\nno waivers in the manifest.\n\nEarlier revisions of this PR tripped the gate because five\ncoordinated-drop components and double-failure-relay mapped all of\n`src/sessions/p2p_session.rs`. #923 and #925 scoped those components to\ntheir symbols, and #924 made comment-only edits non-impacts (#821,\n#879). This diff changes the `drive_frame` send loop, one new struct\nfield and its initializer in `P2PSession::new`, and comment renames\n(`send_input` → `send_encoded_input`). None of these is a mapped symbol.\n\n**Rebased onto `main` 2dd19c07 (153cb63c).** `git range-diff` shows the\nproduction patch unchanged; only CHANGELOG context and the\nallocation-contract harness context (`main`'s single-thread assertion in\n`measure()`) differ. Full tier on 153cb63c:\n- fmt, and clippy with `-D warnings`;\n- `cargo tfull`, 3894 passed;\n- doctests, 168;\n- `--features hot-join --lib`, 2420;\n- the release allocation contract;\n- rustdoc with `-D warnings`;\n- `agent-preflight.py --full --auto-fix`, passed.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**. A failed reserve\nreports a violation and skips the send, as an encode failure does.\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n- In `tests/allocation_contract.rs`:\n- A new full-mesh send contract, `warmed_mesh_p2p_send_stats`. It covers\none local player and N−1 remote endpoints at N=4, 8, and 16. Before\nmeasuring, it asserts that every warm-up input is acknowledged and that\npeer 0's inbox is empty. It then asserts one packet to every endpoint,\none application advance, and repeatable stats.\n  - Tightened two-peer send and settled-send ceilings.\n- In `src/network/protocol/tests.rs`:\n- `send_encoded_input_matches_send_input_across_acks`: two endpoints,\none fed by `send_input` and one by the shared encoding, over 8 frames\nwith a one-frame ack and a five-frame ack. They queue identical pending\noutput and identical wire bodies. After each ack the shared endpoint\nreuses the freed buffer, checked by pointer. Mutation probe: with the\nack dropping the replaced buffer, the test fails with \"an ack must keep\nthe replaced reference's buffer\".\n-\n`send_encoded_input_disconnects_without_mutating_when_pending_output_full`:\nthe readiness check alone queues the disconnect, and a send at the limit\nchanges nothing.\n- `send_encoded_input_when_not_running_does_nothing`: a refused send\nkeeps the spare buffer.\n- `scripts/simulation/violation-site-baseline.tsv`: adds the\nreserve-failure site in `send_encoded_input`.\n\n**Red-first:** commit 5641f34a adds only the contract. On 6a838e70 it\nfails: \"warmed 2-player networked P2P send used 3 allocation operations\n(ceiling 2)\".\n\n**Manual testing performed:**\n- `cargo nextest run --workspace --features tokio,json`: 3879 passed.\nWith `hot-join,tokio,json,sync-send,paranoid`: 3880 passed.\n- `cargo test --doc --features tokio,json`: 168 passed.\n- `cargo clippy --workspace --all-targets -- -D warnings`, clean with\n`tokio,json` and with the merge-queue set\n`hot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census`.\n- `scripts/docs/check-rustdoc-links.py`, the private rustdoc pass: exit\n0.\n- `scripts/simulation/violation_sites.py --check`: 304 entries match.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed. Its model-impact step runs `check` (manifest validity), not\n`affected`, so it does not catch the gate trip above.\n- **Cross-platform:** native wire golden and codec tests run in nextest.\nThe s390x big-endian runtime lane and the wasm runtime lanes are in\n`ci-rust.yml`, which runs in the merge queue (`merge_group`), so they\ngate this merge. Locally I ran `cargo check --lib` for\n`wasm32-unknown-unknown` and `wasm32-unknown-emscripten`. No wasm size\nor benchmark run: no local harness exists.\n\n**Fresh-context review** (a subagent, given the diff and not my\nconclusions): 3 CI blockers, 1 behaviour difference, and 4 nits. All are\nfixed in 3116ad80:\n- **CI blockers:** a stale violation baseline, rustdoc links to the now\ntest-only `send_input`, and a clippy redundant closure.\n- **Behaviour difference:** with the first commit's eager encode, a\nfailed encode skipped the pending-output-limit disconnect. It is fixed\nby the lazy encode above.\n- **Nits:** no unit test for `send_encoded_input`, the mesh fixture's\ninbox check, stale `send_input` comments, and helper placement.\n\nThe review confirmed the spare-buffer ownership, the shared-buffer\nordering, and that `num_players` is identical for every endpoint.\n\n## Related Issues\n\nFixes #893. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T01:18:53Z",
          "tree_id": "bd8a2c92a3cf0729d2e0cac3a6e9b8f1fa281743",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4f2ea673aaa1665b7fbbc245e89e7a62fe56c471"
        },
        "date": 1796779937371,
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
            "value": 34,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 55,
            "range": "± 0",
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
            "value": 100,
            "range": "± 0",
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
            "value": 133,
            "range": "± 2",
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
            "value": 152,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 383,
            "range": "± 4",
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
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 141,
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
            "value": 274,
            "range": "± 7",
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
            "value": 356,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 508,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 233,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 316,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 460,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 593,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 115,
            "range": "± 0",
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
            "value": 581,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 859,
            "range": "± 20",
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
            "value": 713,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 645,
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
            "value": 50,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 184,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 757,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32734,
            "range": "± 1282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 159511,
            "range": "± 603",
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
          "id": "7b7a3cf3e901285243982c0e35e86c98942f7aaf",
          "message": "fix(replay): record only simulated frames so recordings keep checksums (#895) (#928)\n\n## Description\n\nWith input delay 1 or more, a replay recording stored no checksum for\nalmost every frame: 1 of 122 at delay 3, and 1 of 120 at delay 1.\n`record_confirmed_inputs` ran inside `advance_frame` and read the\nchecksums of confirmed frames at or past `current_frame`. Those cells\nonly get a checksum after the app handles `SaveGameState`, which happens\nafter the call returns, and nothing refreshed them later. #895\n\n**Change:**\n- Advances record only confirmed frames below `current_frame`, whose\nchecksums exist (`record_confirmed_inputs` →\n`record_confirmed_inputs_through`).\n- `replay_confirmed_bound` keeps the highest confirmed frame an advance\noffered. `take_replay` and `into_replay` first record the deferred\nframes up to that bound, capped by the fresh confirmed fold, then\nfinalize pending checksums. So an export keeps full coverage without\nfinalizing a row the session never offered.\n- Lockstep (`max_prediction == 0`) is unchanged.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact, and the manifest has no waivers. Since #923,\n#924, and #925, the five coordinated-drop components and\ndouble-failure-relay map `p2p_session.rs` by symbol, and the replay\nrecorder is none of those symbols.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n- `recording_with_input_delay_keeps_frame_checksums`\n(`tests/sessions/replay_recording.rs`), delays 0, 1, and 3. It asserts\nthat every frame through `total - delay - 1` is recorded, that none are\nskipped, and that `replay_desync_frames` is empty.\n- `record_confirmed_inputs_advances_past_failed_frame` first checks that\na fresh session records nothing above its current frame, then drives\n`record_confirmed_inputs_through`.\n\n**Red-first:** 28d4ab61 (ece72363 before the rebase) adds only the test.\nOn `main`, delay 3 records 1 checksum of 122 frames.\n\n**Manual testing performed (5917f101, before the rebase):**\n- `cargo nextest run --workspace`: 3877 passed with `tokio,json`, and\n3878 with `hot-join,tokio,json,sync-send,paranoid`.\n- `cargo test --doc --features tokio,json`: 168 passed.\n- Merge-queue clippy set: clean.\n- `scripts/docs/check-rustdoc-links.py`: exit 0.\n- `violation_sites.py --check`: 303 entries match.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` on 5917f101\n(current with `main` 6a838e70): all checks passed.\n\n**Rebased onto `main` 4f2ea673 (e85681e3), which includes #910's change\nto `p2p_session.rs`:** `git range-diff` shows the `src/` and `tests/`\npatches unchanged; only CHANGELOG and bug-hunt skill context differ.\nFull tier on e85681e3:\n- fmt, and clippy with `-D warnings`;\n- `cargo tfull`: 3894 of 3895 passed. The one timeout,\n`n16_lossy_partitioned_removal_commits_on_every_survivor`, is a load\nflake against the local 60 s budget: alone it passes in about 20 s on\nboth this head and `main`. Filed as #927; CI's profile allows 180 s.\n- doctests, `--features hot-join --lib`, and `agent-preflight.py --full\n--auto-fix`: 168, 2420, and passed.\n- rustdoc with `-D warnings` (on 22fb0fec).\n\n**Fresh-context review:** 1 blocker (a stale unit test), 2 should-fix\n(export coverage; a fold dip producing placeholders), 2 low (the\nlockstep ring margin; violation-observer scope), and 5 nits. All are\nfixed in 5917f101. The first attempt at export coverage, recording\nthrough the fresh fold, broke the\n`advance_frame_does_not_finalize_without_the_recovery_call` contract.\nThe bound field fixes that.\n\n## Related Issues\n\nFixes #895. Part of #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T02:52:22Z",
          "tree_id": "319ece39271c87555560e0406407a52f2a7da147",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7b7a3cf3e901285243982c0e35e86c98942f7aaf"
        },
        "date": 1796785503421,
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
            "range": "± 1",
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
            "value": 30,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 117,
            "range": "± 10",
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
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 3",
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
            "range": "± 1",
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
            "value": 43,
            "range": "± 8",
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
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 117,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 120,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 162,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 229,
            "range": "± 18",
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
            "value": 65,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 77,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 113,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 135,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 174,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 226,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 253,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 332,
            "range": "± 9",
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
            "value": 210,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 303,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 391,
            "range": "± 12",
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
            "value": 84,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 388,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 614,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 968,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 18,
            "range": "± 3",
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
            "value": 560,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 505,
            "range": "± 44",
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
            "value": 117,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 438,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24948,
            "range": "± 279",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 113483,
            "range": "± 2696",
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
          "id": "00ccaba628f4ca9535c4032eddc970a3657ab581",
          "message": "fix(sync): size P2P input rings so legal asymmetric delays never fail closed (#894) (#930)\n\n## Description\n\n> [!IMPORTANT]\n> **Maintainer decisions recorded (wallstop, 2026-12-09, on #894):**\n> 1. **H-RING census row (code-review rule 1G): approved.**\n`full_ring_receipt_stagger_fails_closed_at_retained_boundary` is\nre-pinned as `full_window_receipt_stagger_stays_retained`. The capacity\nfail-closed path then has no simulation witness; #929 tracks a\nmismatched-`queue_length` row (#912) to restore one.\n> 2. **Sometimes-state position 4: a `.v2` ID plus a physical-capacity\nbit**, as the reviewer recommended.\n\n**The bug (#894).** Each builder validates input delay only against its\nown queue (`max_prediction + delay <= queue_length - 1`), and the\nhandshake carries neither delay nor queue length. A peer stalled at its\nprediction cap must still hold every input the other peer sends: a span\nof up to `(P_A + d_A) + (max(P_B, 1) + d_B) <= 2L - 1` frames, and\nretained occupancy can exceed the span by one input. A ring of\n`queue_length` frames overflows, and the session fails closed\nmid-session (\"Input queue capacity … exhausted\"), although both\nconfigurations are legal. Red on `main`:\n- 2 peers at queue 32 and prediction 8, with delays (0, 23), (13, 23),\n(23, 23), and (23, 0);\n- the lockstep case, prediction 0 with both delays 31;\n- a 3-peer partition.\n\n**The fix.**\n- `SyncLayer::try_for_p2p` builds P2P input rings at `2 * queue_length`\nframes. Delay limits stay at the configured `queue_length - 1`.\n`InputQueue::try_with_ring_capacity` takes both lengths, so the delay\nlimit has a single source of truth.\n- Ring memory doubles for P2P sessions. SyncTest and spectator sessions\nare unchanged.\n- The tightest legal case (lockstep, both delays `queue_length - 1`)\nfills all `2L` slots exactly; the stalled-peer test pins it.\n- Only peers with the same `InputQueueConfig` are covered. Different\n`queue_length` values are #912.\n\n**Sometimes-state position 4 (decision 2).**\n- The doc-hidden `diagnostic_sometimes_state_vector() -> [bool; 5]`\nkeeps its length and its position-4 latch, the configured boundary. It\nis a keep-compatibility surface in the public API snapshot.\n- A new monotonic bit records the physical boundary (`queue_length - 1`\nof the doubled ring). The new doc-hidden\n`P2PSession::diagnostic_input_ring_physical_capacity_seen` reports it;\nthe snapshot gains 3 rows.\n- Census registry:\n  - Position 4 becomes `input_ring.within_one_slot_of_capacity.v2`.\n- New position 5 is\n`input_ring.within_one_slot_of_physical_capacity.v1`. It is\norganic-eligible, because the nightly rare-state rows (`queue_length` 2,\na 4-slot ring) retain 3 inputs; the coverage-cell test now asserts this.\nIt is not ratchet-retained until seven schema-2 windows show it. The\nlockstep maximum-delay case is its targeted witness at the default size.\n  - `CENSUS_SCHEMA_VERSION` becomes 2.\n- `RATCHET_RETAINED_IDS` keeps `.v2` on the `.v1` evidence. `.v1`\nlatched at `length == queue_length - 1` and `.v2` at `length >=\nconfigured_length - 1`; occupancy grows one input at a time, so both\nlatch at the same count. The only organic row uses `queue_length` 2,\nwhere both latch on the first retained input.\n- Schema-20 final trace identity keeps exactly the five v1 positions.\nFailure artifacts record `trace_hash`, and corpus promotion rejects a\nreproduction whose hash differs.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact. The `p2p_session.rs` edits (the constructor\ncall and the new sometimes-state mask) are outside every mapped symbol.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n- [x] The public API snapshot is regenerated\n(`scripts/api/public_api_census.py --write`)\n\n## Testing\n\n**Red-first:** ec80a6d9, 2ce21647, and 3adfbe6e add only tests, and each\nfails on `main` with a capacity-exhausted fail-closed. The lockstep case\nfails alone: \"capacity 32 exhausted: oldest frame 20 … floor 19\".\n\n**Tests added or changed:**\n- `asymmetric_legal_input_delays_survive_a_stalled_peer`: five delay\npairs. A must not raise a Critical violation or fail closed, and must\npass the configured boundary. Only lockstep 31/31 reaches the physical\nboundary; the other four pairs are the adjacent negatives.\n-\n`asymmetric_legal_input_delays_survive_a_stalled_three_peer_partition`.\n- `physical_capacity_observation_latches_one_slot_below_the_ring` and\n`configured_length_ring_latches_both_observations_together`: the exact\nlatch points.\n- `schema_v20_final_trace_identity_excludes_census_only_positions`:\nposition 5 leaves the hash unchanged; position 4 does not.\n-\n`nightly_rare_state_coverage_cell_is_present_and_exercises_ring_and_prediction_states`\nnow also asserts position 5.\n- `seven_window_ratchet_never_retains_targeted_only_evidence`: full\npresence retains exactly the organic-eligible IDs, never sparse-earlier,\nand keeps every checked-in retained ID.\n- The H-RING row is re-pinned (decision 1).\n`remote_capacity_refusal_does_not_advance_receipt_state` and the\nconstruction delay guard move with the ring.\n\n**Mutations, each caught by at least one test:**\n- the physical latch removed;\n- `>=` → `>`;\n- the latch at the configured length;\n- the trace-identity prefix widened to six.\n\n**Full tier on 339ff8d9** (rebased onto `main` 7b7a3cf3):\n- fmt, and clippy with `-D warnings`;\n- `cargo tfull`, 3900 passed;\n- doctests, 168;\n- `--features hot-join --lib`, 2422;\n- `public_api_census.py --check`;\n- `agent-preflight.py --full --auto-fix`, passed;\n- rustdoc with `-D warnings`.\n\n**Fresh-context review** of the position-4 commits found no code bug:\n- every path that grows occupancy goes through the latch;\n- monotonicity holds;\n- the first nightly after merge passes (the census schema is checked\nwithin one run).\n\nIt found that the physical bit is reached organically, contrary to the\n\"targeted-only\" label, and that two stated reasons for the `.v2`\nevidence transfer were imprecise. Both are fixed in 339ff8d9, along with\nstale comment wording.\n\n## Related Issues\n\nFixes #894. Relates to #912, #929, #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T04:45:38Z",
          "tree_id": "f75a9f4ae8a0e15401461512402815f3eed43acf",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/00ccaba628f4ca9535c4032eddc970a3657ab581"
        },
        "date": 1796792289481,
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
            "range": "± 1",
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
            "value": 29,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
            "range": "± 3",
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
            "value": 37,
            "range": "± 0",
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
            "value": 55,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 61,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 78,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 141,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 121,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 177,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 240,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 87,
            "range": "± 4",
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
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 204,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 236,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 266,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 336,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 175,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 312,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 415,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 59,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 387,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 640,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 981,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 24,
            "range": "± 5",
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
            "value": 569,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 517,
            "range": "± 55",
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
            "value": 126,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 465,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 25401,
            "range": "± 836",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 117185,
            "range": "± 2155",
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
          "id": "3021cee80fb2721e79fe516652be7c0b88e98d4d",
          "message": "fix(sessions): fail closed when an advance errs after a completed rollback (#918) (#934)\n\n## Description\n\n#900 made `adjust_gamestate` atomic, but `drive_frame` could still\nreturn `Err` after a rollback that **succeeded** earlier in the same\nadvance. That `Err` dropped the rollback's `LoadGameState`,\n`AdvanceFrame`, and `SaveGameState` requests. The sync layer, though,\nalready treated the replay as done: predictions were reset and\n`disconnect_frame` was cleared. The application never loaded the\ncorrected state, and the next advance continued out of step with it.\nThis is the same class of mismatch as #900. #918 tracks it as P3\nhardening; no realistic trigger is known.\n\n**Fix.** An `advance_frame` that returns `Err` now either leaves the\nsession as it found it or fails closed explicitly.\n\n- **Checked before the rollback.** The local-input step records each\nlocal input in its status row. A missing row\n(`ConnectionStatusIndexOutOfBounds`) is now checked with\n`MissingLocalInput`, before any mutation, so that error leaves the\nsession as it found it. It is an internal-invariant break with no known\ntrigger.\n- **Fails closed after a completed rollback.** Every `Err` after the\nrollback point goes through a new `fail_closed_if_rollback_dropped`.\nThat covers:\n- the `SaveMode::Sparse` `check_last_saved_state`, which can start a\nsecond rollback;\n  - the local-input loop's defensive errors;\n  - the frame's final `synchronized_inputs`.\n\nIf the advance's requests already hold a `LoadGameState`, the helper\nreports a violation and calls\n`enter_fail_closed_disconnect_state_at(confirmed_frame)`. The session\nleaves `Running` for good and refuses later advances; rebuilding it is\nthe recovery boundary, as for the other fail-closed paths. Without a\ncompleted rollback, the error is returned unchanged and the next advance\nretries, as before.\n\nThe successful path is unchanged: the helper runs only on error paths,\nand the hoisted check is one bounds check per local player.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped impact. `drive_frame` is not a mapped symbol, and the new helper\ncalls no relay or confirmation-fold function. `test_model_impact.py`\npasses, including the `drive_frame` order pin.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no `unwrap`, `expect`, or panics in production\ncode\n- [x] I have added tests that prove the change is effective\n- [x] `cargo fmt`, `cargo clippy --all-targets --all-features -- -D\nwarnings`, and the test tier pass (see Testing)\n\n### If Applicable\n\n- [x] CHANGELOG updated (Unreleased → Fixed)\n- [x] Rustdoc on the new helper\n\n## Testing\n\n**Red-first.** Each site has a test that fails on `main` for the stated\nreason:\n\n| Test | Site | On `main` |\n| --- | --- | --- |\n| `failed_input_assembly_after_a_completed_rollback_fails_closed` |\nfinal `synchronized_inputs` after the rollback | returns\n`SynchronizedInputsFailed@4`, but the session stays `Running` |\n| `failed_sparse_save_rollback_after_a_completed_rollback_fails_closed`\n| Sparse `check_last_saved_state` second rollback | returns\n`SynchronizedInputsFailed@0`, but the session stays `Running` |\n| `missing_local_status_row_is_rejected_before_the_rollback` | the local\nstatus row | the rollback already ran: the misprediction is consumed\n(`NULL`, not frame 2) |\n\nThe two fail-closed tests use a new `#[cfg(test)]`\n`SyncLayer::fail_synchronized_inputs_after_for_test(n)`, which lets the\nnext `n` input assemblies succeed and fails the rest. That way the\nrollback's replay completes and a later step of the same advance fails.\n\n**Regression pin (passes on `main`):**\n`disconnect_frame_rollback_is_retried_after_a_failed_replay`. The #918\nthread asked for it from the #919 review. A rollback triggered only by\n`disconnect_frame` is retried after a failed replay: across two advances\nit returns `SynchronizedInputsFailed@2`, the frame stays at 4, and\n`disconnect_frame` stays at 2.\n\nThe #900 tests `advance_frame_retries_a_failed_rollback_without_moving`\nand `failed_rollback_restores_frame_and_prediction_state` still pass.\nWith no completed rollback, the old retry behavior is unchanged.\n\n**Tier** (run on `main` da7c7862 in an 8-core devcontainer, then rebased\nonto 2447295b, which adds only #932's Python pin assertion; the\n`drive_frame` pin passes on the rebased head):\n- `cargo fmt --check` passes.\n- `cargo clippy --all-targets --all-features -- -D warnings` and `cargo\nclippy --all-targets -- -D warnings` are clean.\n- `cargo nextest run --workspace --features tokio,json --profile ci`:\n3904 passed, 78 skipped.\n- `cargo nextest run --features hot-join --lib`: 2426 passed.\n- `cargo test --doc --features tokio,json` passes, and\n`RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features` builds\nclean.\n- `model-impact.py check` passes, and `test_model_impact.py` passes 210\ntests.\n- `violation_sites.py --check` passes. The new violation site is in the\nregenerated baseline.\n- `agent-preflight.py --full --auto-fix` passes.\n\n**Fresh-context review** (one round, before opening). It found one\nMajor: the violation-site baseline was stale, so CI would have failed.\nIt is regenerated. Its Minor findings:\n- Fixed here: a misplaced doc comment on the test hook; the fail-closed\ncause lists in the `halt_confirmed_ceiling` and `confirmed_frame()`\nrustdoc; helper rustdoc that overpromised on the no-rollback case; the\nviolation wording, since `recover_confirmed_inputs` also reaches it; the\nCHANGELOG's recovery note; and a `halt_confirmed_ceiling.is_none()`\nassertion in the retry pin.\n- Filed as #933: two pre-existing paths it found, a dropped Sparse save\nwith no rollback and replay checksums after the halt.\n\n## Related Issues\n\nFixes #918 (the `drive_frame` half; PR #922 fixed the SyncTest half).\n#933 carries the SyncTest tail path noted on #918 and the two\npre-existing paths the review found. Relates to #900, #919, #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T05:55:38Z",
          "tree_id": "0c51060a81f61d60b67c33166c13b852f695bdae",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3021cee80fb2721e79fe516652be7c0b88e98d4d"
        },
        "date": 1796796496695,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 55,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 71,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 95,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 192,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 384,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 139,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 3",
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
            "value": 258,
            "range": "± 1",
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
            "value": 354,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 491,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 226,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 323,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 466,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 585,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 374,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 583,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 845,
            "range": "± 16",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 714,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 685,
            "range": "± 25",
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
            "value": 51,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 188,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 769,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33230,
            "range": "± 834",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 162365,
            "range": "± 774",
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
          "id": "f08b037702a3b6aa13b273ed0a2e4b3492ef6c09",
          "message": "fix(hot-join): fail the N-peer apply when a seed input is not stored at S (#935) (#936)\n\n## Description\n\n`apply_npeer_snapshot` (`src/sessions/hot_join.rs`) seeds each input\nqueue at the snapshot frame `S`. The seed positions the queue so the\njoiner's first real input lands at exactly the activation frame `F`. It\ndiscarded the `bool` from `add_remote_input`, so a seed that was not\nstored at `S` still let the apply return `Ok`. The joiner then went live\nwith a mispositioned queue, and its later inputs were dropped or out of\nsequence.\n\n**Fix.** Check the result. On failure, report an Error violation and\nreturn `Err(InternalErrorStructured { kind: Custom(..) })`. The caller\n(`P2PSession`'s N-peer apply) already fails closed on `Err`: it stays\n`HotJoining` until it is torn down, matching the existing\n`refreeze_player_with_value(...)?` in the same loop. `Custom` reuses an\nexisting variant. `InternalErrorKind` is not `#[non_exhaustive]`, so a\nnew variant would be a breaking API change.\n\nWhen a seed is not stored at `S`:\n- **A missing queue:** an internal invariant break.\n- **An input delay raised on the joining slot before the apply:**\nreachable through the public `set_input_delay`, which the docs already\nwarn against. The seed then lands at `S + delay`. The `set_input_delay`\nrustdoc and the `# Errors` section of `apply_npeer_snapshot` now\ndescribe this outcome.\n\nAlso re-labels PLAN.md's #896 line from P2 to P3, matching the issue (no\nmeasurable gain from a prototype on a loaded runner; the reopen bar is\non #896).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no `unwrap`, `expect`, or panics in production\ncode\n- [x] I have added tests that prove the change is effective\n- [x] fmt, clippy `-D warnings`, the test tier, and the preflight pass\n(see Testing)\n\n### If Applicable\n\n- [x] CHANGELOG updated (Unreleased → Fixed)\n- [x] Rustdoc updated (`apply_npeer_snapshot` errors, `set_input_delay`)\n\n## Testing\n\n**Red-first.** Both tests fail with the fix removed (the apply returns\n`Ok`) and pass with it:\n- `apply_npeer_snapshot_fails_when_a_seed_input_is_rejected`: the\njoining slot's queue is dropped with\n`truncate_input_queues_for_test(1)`.\n-\n`apply_npeer_snapshot_fails_when_a_seed_lands_above_the_snapshot_frame`:\n`set_frame_delay(joining slot, 1)` before the apply, so the seed is\nstored at `S + 1`.\n\nThe existing `apply_npeer_snapshot_*` tests pass unchanged. All 126\nhot-join unit tests pass.\n\n**Tier** (on `main` 3021cee8, 8-core devcontainer):\n- `cargo fmt --check` passes.\n- `cargo clippy --all-targets --all-features -- -D warnings` and `cargo\nclippy --all-targets -- -D warnings` are clean.\n- `cargo nextest run --workspace --features tokio,json --profile ci`:\n3905 passed.\n- `cargo nextest run --features hot-join --lib`: 2427 passed.\n- `cargo test --doc --features tokio,json,hot-join` passes, and\n`RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features` builds\nclean.\n- `violation_sites.py --check` passes; the new site is in the baseline.\n- `check-changelog-release-ready.py` passes (longest entry 275\ncharacters).\n- `agent-preflight.py --full --auto-fix` passes.\n\nAfter the review fixes I reran the two seed tests, the 126 hot-join\ntests, fmt, all-features clippy, rustdoc, the violation baseline, and\nthe preflight, and they all pass.\n\n**Fresh-context review** (one round, before opening). No Critical or\nMajor findings. It confirmed:\n- a valid apply always stores the seed at `S`, because `reset_to_frame`\nleaves every queue empty and the joiner is built with delay 0;\n- no other seeding site ignores the result;\n- `Custom` is the right choice.\n\nIts Minor findings are fixed here: the delay path (second test and\ndocs), the violation wording (\"not stored at\", not \"rejected\"), the `#\nErrors` doc, and the CHANGELOG's \"silently\".\n\n## Related Issues\n\nFixes #935. Part of #901 (the bundle's hot-join seed line). Relates to\n#903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T06:20:20Z",
          "tree_id": "44ccf411ae5cf80028e2ec024b66ce435f203e97",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f08b037702a3b6aa13b273ed0a2e4b3492ef6c09"
        },
        "date": 1796798076837,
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
            "value": 41,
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
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 67,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 196,
            "range": "± 5",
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
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 97,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 197,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 274,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 345,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 527,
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
            "value": 151,
            "range": "± 2",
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
            "value": 255,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 308,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 395,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 473,
            "range": "± 7",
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
            "value": 748,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 317,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 446,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 619,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 796,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 106,
            "range": "± 2",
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
            "value": 432,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 708,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1004,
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
            "value": 868,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 797,
            "range": "± 31",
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
            "value": 231,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1103,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43775,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 210382,
            "range": "± 1369",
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
          "id": "1e00d3539fed7cea4e5bdd0e240a02b41c31cb5c",
          "message": "perf(replay): stop re-running the confirmation fold for each recorded frame (#937) (#938)\n\n## Description\n\nWith replay recording on, `record_confirmed_inputs_through` called the\npublic `confirmed_inputs_for_frame` for every recorded frame. Each call\nre-runs `confirmed_frame()`, the O(N·R) mesh fold (740 ns at N=16 on the\n#896 baseline), and runs it twice on the error path. It also staged\nframes in a per-advance `Vec` before recording them.\n\nEvery caller already bounds the range by that fold:\n- `drive_frame` passes its own fold;\n- the paused hot-join path passes a fresh `confirmed_frame()`;\n- `record_deferred_replay_frames` passes `min(replay_confirmed_bound,\nconfirmed_frame())`.\n\n**Change.** Read `sync_layer.confirmed_inputs` directly and record each\nframe inline. The recorder, sync layer, and status rows are disjoint\nfields, so the staging `Vec` is gone. Unchanged: the recorded inputs (in\norder), the checksums (the same `saved_state_by_frame` read),\nskipped-frame handling, and the `last_recorded_frame` update. The public\n`confirmed_inputs_for_frame` is unchanged.\n\n## Type of Change\n\n- [x] ⚡ Performance improvement\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped impact. `record_confirmed_inputs_through` is not a mapped symbol.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no `unwrap`, `expect`, or panics in production\ncode\n- [x] I have added tests that prove the change is effective\n- [x] fmt, clippy `-D warnings`, the test tier, and the preflight pass\n(see Testing)\n\n### If Applicable\n\n- [x] CHANGELOG updated (Unreleased → Changed)\n\n## Testing\n\n**Red-first.** `recording_does_not_rerun_the_confirmation_fold` advances\ntwo identical one-player sessions, one recording and one not, six frames\neach, and compares their `confirmed_frame` fold counts. On `main` the\nrecording session ran **11 folds against 6**: one extra per recorded\nframe. After the change both run 6. The recording session records frames\n0 to 4, so the test is not vacuous.\n\n**Why a fold count rather than a benchmark.** On this machine,\nwall-clock `h16p_mesh` cannot resolve changes below about 15%; #896\nrecords the noise run. A recording-session allocation contract doesn't\nfit either: the recorder's own frame storage grows by doubling, so\nallocations differ between repetitions. The fold count is deterministic.\nEach recorded frame saves one full fold, about 740 ns at N=16, against a\nper-session advance of about 12.7 µs. The per-advance staging `Vec`\nallocation is also gone.\n\nAll 83 recording and replay unit tests pass, along with\n`record_confirmed_inputs_advances_past_failed_frame`, whose comment now\nnames the real failure mechanism (the empty queue).\n\n**Tier** (run on `main` 3021cee8 in an 8-core devcontainer, then rebased\nonto f08b0377 (#936); after the rebase, fmt, all-features clippy, 92\nrecording, replay, and hot-join apply tests, the changelog and\nviolation-site checks, and PLAN.md hygiene pass):\n- `cargo fmt --check` passes.\n- `cargo clippy --all-targets --all-features -- -D warnings` and `cargo\nclippy --all-targets -- -D warnings` are clean.\n- `cargo nextest run --workspace --features tokio,json --profile ci`:\n3905 passed.\n- `cargo nextest run --features hot-join --lib`: 2427 passed.\n- `cargo test --doc --features tokio,json,hot-join` passes, and\n`RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features` builds\nclean.\n- `violation_sites.py --check` passes with no change to the baseline.\n- `check-changelog-release-ready.py` passes.\n- `agent-preflight.py --full --auto-fix` passes.\n\n**Fresh-context review** (one round, before opening). No material\nfindings. It checked by reading that, between each caller's fold and the\nrecording, nothing writes any fold input. That covers the\n`last_confirmed_frame` cap, the halt ceiling, coordinated-drop state,\nand cache invalidation. So the old `NotConfirmed` skip branch could not\nfire, and the output is identical. It also confirmed there is no borrow\nor `report_violation!` hazard. Its one Minor finding, the stale test\ncomment, is fixed.\n\n## Related Issues\n\nFixes #937. Part of #901 (the bundle's recording line). Relates to #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T06:37:13Z",
          "tree_id": "a93856ea0667fb43d71e3739d0f41466dffebaef",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1e00d3539fed7cea4e5bdd0e240a02b41c31cb5c"
        },
        "date": 1796798925105,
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
            "value": 75,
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
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 108,
            "range": "± 2",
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
            "value": 16,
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
            "value": 42,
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
            "value": 60,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 76,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 115,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 165,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 217,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 63,
            "range": "± 1",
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
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 129,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 169,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 214,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 249,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 308,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 189,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 213,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 310,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 377,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 61,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 382,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 626,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 931,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 20,
            "range": "± 5",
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
            "value": 529,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 507,
            "range": "± 10",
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
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 487,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24316,
            "range": "± 316",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 116709,
            "range": "± 1831",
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
          "id": "1519705900cb38b05272715c19e268b395c5577d",
          "message": "fix(network): anchor checksum retention at the sent-input horizon (#939) (#940)\n\n## Description\n\n`UdpProtocol::on_checksum_report` keeps a bounded map of peer checksum\nreports until desync detection can compare them. When the map was full:\n- it ran `retain(frame >= body.frame - span)`, keyed off the\npeer-controlled report frame;\n- the count cap then popped the **lowest** frames.\n\nSo one report at `i32::MAX` evicted every comparable entry and stayed in\nthe map. `max_checksum_history` such reports leave the map full of\nentries that can't be compared, and every legitimate report is popped as\nit arrives, blinding detection against that peer.\n\n**Fix.** While our slot is connected at a peer, it cannot confirm, and\nso cannot checksum, a frame past our own input for it. Once this\nendpoint has sent an input, the newest one (the back of\n`pending_output`, else `last_acked_input`) is a horizon for the reports\nwe can compare now:\n- retention is anchored at `min(report frame, horizon)`;\n- under the count cap, entries above the horizon are evicted before the\nlowest frames.\n\n**What does not change:**\n- **Acceptance.** No report is rejected.\n- **Normal operation.** When the report frame is at or below the horizon\nthe anchor equals it, and the eviction reordering fires only at the cap\nwith an above-horizon entry present.\n- **Endpoints with a NULL horizon.** Before we send any input, and on\nspectator endpoints, retention is the old logic.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped impact.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no `unwrap`, `expect`, or panics in production\ncode\n- [x] I have added tests that prove the change is effective\n- [x] fmt, clippy `-D warnings`, the test tier, and the preflight pass\n(see Testing)\n\n### If Applicable\n\n- [x] CHANGELOG updated (Unreleased → Fixed)\n\n## Testing\n\n**Red-first.**\n`far_future_checksum_report_does_not_evict_comparable_reports`: with a\nhorizon of 90 and history 4 holding the comparable reports 60, 70, 80,\nand 90, one report arrives at `i32::MAX`.\n- With only the fix stashed, `main` leaves `[i32::MAX]`.\n- After the fix the four comparable reports stay, and the far-future one\nis the entry evicted, in both the checksum and basis-token maps.\n\nThe test covers both horizon sources: the newest unacked input, and the\nlast acked input. All 95 checksum tests pass, including the existing\n`checksum_history_*` tests and the INV-PROTO-7 property tests, which run\nwith a NULL horizon and so are unchanged.\n\n**Tier** (on `main` 1e00d353, 8-core devcontainer):\n- `cargo fmt --check` passes.\n- `cargo clippy --all-targets --all-features -- -D warnings` and `cargo\nclippy --all-targets -- -D warnings` are clean.\n- `cargo nextest run --workspace --features tokio,json --profile ci`:\n3908 passed.\n- `cargo nextest run --features hot-join --lib`: 2430 passed.\n- `cargo test --doc --features tokio,json,hot-join` passes, and\n`RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps --all-features` builds\nclean.\n- `violation_sites.py --check` passes with no change to the baseline.\n- `check-changelog-release-ready.py` passes.\n- `agent-preflight.py --full --auto-fix` passes.\n\nAfter the review fixes I reran the checksum tests, the red check,\nall-features clippy, the changelog check, and the preflight, and they\nall pass.\n\n**Fresh-context review** (one round, before opening). No Critical or\nMajor findings. It verified by reading:\n- the horizon claim, for input delay, lockstep, spectators, and\nhot-join;\n- that `last_acked_input` is never above `pending_output.back()` and is\nreset only when the whole endpoint is rebuilt;\n- that INV-PROTO-7 still holds structurally;\n- that the two maps evict identically.\n\nOne honest above-horizon case exists: a peer that has already\nmesh-dropped our slot, before our side processes its Goodbye. It matters\nonly at the cap, on an endpoint that is being dropped. Fixed from its\nMinors: the comments now say \"while our slot is connected\" and \"cannot\nbe compared yet\"; the test uses `seed_last_acked_input_frame_for_tests`\nand covers the `pending_output` source; and the CHANGELOG line scopes\nitself to after the first input is sent.\n\n## Related Issues\n\nFixes #939. Part of #901 (the bundle's far-future checksum line).\nRelates to #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T07:03:31Z",
          "tree_id": "23b2d39162d15818f1df29b42987bd1775498612",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1519705900cb38b05272715c19e268b395c5577d"
        },
        "date": 1796800651890,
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
            "value": 33,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 23,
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
            "value": 72,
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
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 129,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 193,
            "range": "± 4",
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
            "value": 228,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 369,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 139,
            "range": "± 1",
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
            "value": 188,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 250,
            "range": "± 1",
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
            "value": 354,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 477,
            "range": "± 45",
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
            "value": 315,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 463,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 576,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 85,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 364,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 571,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 828,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 50,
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
            "value": 690,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 670,
            "range": "± 12",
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 759,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32757,
            "range": "± 369",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 162776,
            "range": "± 1905",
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
          "id": "fdeb935b25e43622b1cf8e810efd3f6979b4ad5d",
          "message": "test(alloc): pin the default-distance SyncTest frame allocation contract (#901) (#941)\n\n## Description\n\nThe #901 bundle's last code line: \"SyncTest default allocates every\nframe\". The allocation contract measured `SyncTestSession` only at\n`with_check_distance(0)`. The default is 2, where every frame rolls\nback.\n\n**Measured** (warmed steady state, counting allocator, single-threaded\nharness):\n\n| Players | Allocations per frame | Bytes | Source |\n| --- | --- | --- | --- |\n| 2, 4 | 1 | 384 | `RequestVec` spill |\n| 16 | 4 | 768 | the same spill, plus three 128-byte `InputVec` spills,\none per `AdvanceFrame` |\n\nA frame returns six requests: the load; the replay's advance, save, and\nadvance; and the frame's own save and advance. Six requests overflow\n`RequestVec`'s four inline slots (`SmallVec<[FortressRequest<T>; 4]>`,\n48-byte elements, growing to 8). The audit's other suspects, the\n`BTreeMap` checksum-history prune and the per-check cell locks, allocate\nnothing.\n\n**Change (test-only).** Add a default-distance row with these exact\nceilings, so the default SyncTest path can't regress unnoticed.\n- `warmed_synctest_frame_stats` delegates to a new\n`warmed_synctest_frame_stats_at(players, check_distance)`. Distance 0 is\nunchanged: one warm-up frame, and the handler that panics on an\nunexpected load.\n- A checking session warms 6 extra frames past its one-time growth.\n- A load-tolerant handler is used only for a checking session.\n- The request count is asserted outside the measured region.\n\n**Not changed: the spill itself.** Removing it needs a larger inline\ncapacity on the public `RequestVec` type alias. That changes a public\ntype and the size of every session's returned request vector, so it's an\nAPI decision left on #901, not a P3 fix.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: a test file only.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] Zero-panic policy: no production code changed\n- [x] I have added tests that prove the change is effective\n- [x] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,\n`cargo test --test allocation_contract`, and `agent-preflight.py --full\n--auto-fix` pass\n\n### If Applicable\n\n- [ ] CHANGELOG: test-only, not user-facing\n\n## Testing\n\n- `cargo test --test allocation_contract` passes with the new row, and\nthe existing rows are unchanged.\n- The N=16 ceiling was set from a run that measured 4 allocations and\n768 bytes, against an initial guess of 1 allocation.\n\n**Fresh-context review** (one round, before opening). Nothing material.\nIt confirmed:\n- the request list and byte math (48-byte `FortressRequest`, 4 to 8\nslots);\n- that accepting loads is sound (every save writes `Some(0)`, so the\nSyncTest comparison cannot mismatch);\n- that the steady state comes after the one-time growth at frame 3.\n\nFixed from its findings:\n- distance 0 keeps the panic-on-load handler;\n- clearer request-list wording;\n- an assertion of the request count.\n\n## Related Issues\n\nPart of #901: it closes the bundle's SyncTest line with the measured\nresult and a guard. Relates to #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-09T07:19:46Z",
          "tree_id": "dfeae7e9f7c142843798f2a2b5f78f7681875bbd",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/fdeb935b25e43622b1cf8e810efd3f6979b4ad5d"
        },
        "date": 1796801581647,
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 88,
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
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 140,
            "range": "± 9",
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
            "range": "± 1",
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
            "value": 20,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 144,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 194,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 275,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 155,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 162,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 202,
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
            "value": 313,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 364,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 198,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 250,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 363,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 469,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 474,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 790,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1178,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 18,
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
            "value": 663,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 610,
            "range": "± 12",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 146,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 507,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 29227,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 138852,
            "range": "± 1342",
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
          "id": "dd3cfb6af1f3fea603508477ee73d304e71c0dfe",
          "message": "fix(drop): compare a pristine frame-0 stand-in with the real input (#945) (#946)\n\n## Description\n\nFixes #945, a P0 silent split of confirmed history in `ContinueWithout`\ncoordinated drops. It was found while confirming bug-hunt digest #943.\n\n**The bug.**\n- A coordinated-drop participant that received none of the target's\ninputs writes the target's frame 0 as `Input::default()`, so a pristine\nremoval can certify (`coordinated_drop_inventory`). Its receipt reads\n`(0, 0)`.\n- When another survivor received real inputs, the cut lands above frame\n0. The backfill then started at `contiguous_through + 1`, which is frame\n1, and the Ready digest covers only the cut frame.\n- So nothing compared the stand-in with the real frame 0. If the\ntarget's real frame-0 input was not the default, both survivors\ncommitted the drop with different frame-0 inputs. From then on their\nconfirmed states differ, and only the optional checksum exchange reports\nit.\n\n**The fix** (`coordinated_drop_required_start`): when the cut is above\n0, a receipt ending at frame 0 starts the backfill at frame 0. The donor\nre-sends its real frame 0, and the receiver's existing overlap check\n(`validate_missing_backfill`) compares it with the stand-in:\n- **Equal:** the range installs and the drop commits, as before.\n- **Different:** `ConflictingOverlap` → `ConflictingHistory`, and the\ndrop fails closed.\n\nNo wire format changes. Every participant derives the start from the\nsame reports, so the chunk grid stays shared.\n\n**Liveness change, toward fail-closed only.** A donor must now hold\nframe 0 to cover such a receiver. A donor that has already discarded\nframe 0 used to let the drop commit; that attempt now fails closed. In a\nlive mesh this needs the frame-0-only peer's view to be excluded from\nthe confirmed minimum, because that view otherwise keeps every holder\nfrom discarding frame 0.\n\n**Not fixed here.** A survivor that holds no target input is still\nforced into the frame-0 comparison. It could recover only with an honest\n\"no history\" receipt, which report validation rejects today. That is a\nprotocol change, recorded on #945.\n\n**Other changes.**\n- **Test fixtures:** four grid fixtures staged a `(0, 0)` receipt to\nmodel a `[1, 127]` backfill. They now stage `(0, 1)` with a `[2, 127]`\ngrid, so they keep testing the same chunk logic.\n- **Docs:** the user guide's drop section describes the frame-0 check.\nThe inventory comment no longer claims every peer's frame 0 is the\ndefault.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n`model-impact.py affected --base origin/main`: only\n`coordinated-barrier` is affected, via\n`coordinated_drop_required_start`. Its verification update is present.\n\n- [x] `updated: coordinated-barrier` (`CoordinatedPeerDrop.tla`).\n- `coordinated_drop_required_start` and the two new unit tests are\nmapped to the component.\n- Its scope now records that the model writes no pristine stand-in:\nevery modeled receipt is real history, so the frame-0 comparison is\ncovered by Rust tests.\n  - `verify-tla.sh CoordinatedPeerDrop` passes.\n- [x] Non-vacuity:\n`backfill_resends_frame_zero_to_a_receipt_that_ends_there` and the\nreal-frame-0 end-to-end test are both red before the fix.\n\n**Mapping narrowed (#821).** `coordinator-failover` and\n`participant-split-view` mapped all of `coordinated_drop_transfer.rs`,\nbut neither has its main logic there.\n- `coordinator-failover` keeps the file in `paths` and adds its one\nsymbol there, `coordinated_drop_accept_commit`. That function refreshes\nthe coordinator-heard window and reads `effective_coordinator`. A file\nwith a component symbol is symbol-mapped, so only that function's\nchanges count for failover now.\n- `participant-split-view` drops the file; the module only uses the\nparticipant digest as a key.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: the new frame\narithmetic keeps `checked_add` with a `ResourceLimit` abort\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**New end-to-end tests** (`tests/sessions/peer_drop.rs`). Three peers;\nP3's link to P1 is blocked from the first frame, so P1 receives nothing\nfrom P3 before P3 goes silent.\n- `…_fails_closed_on_a_real_frame_zero`: P3's frame 0 is 3001. Before\nthe fix, both survivors committed with cut 1, their confirmed states\ndiffered on all 81 compared frames, and `DesyncDetected` fired at frame\n60. After the fix, both survivors fail closed with `ConflictingHistory`.\nNo drop commits, nothing diverges, and no desync fires.\n- `…_commits_when_frame_zero_is_default`: P3's frame 0 is the default.\nBoth survivors commit and keep confirming. This pins liveness; it passes\nbefore and after the fix.\n\n**New unit tests** (`src/sessions/p2p_session/tests.rs`):\n- A `(0, 0)` receipt under cut 5 requires start 0. This is red before\nthe fix.\n- A receipt ending at 2 or at 1 starts after it.\n\n**Tier:**\n- `cargo nextest run --workspace` with `tokio,json,hot-join` and with\n`tokio,json`\n- `cargo test --doc`\n- rustdoc with `-D warnings`\n- `model-impact.py check`\n- `agent-preflight.py --full --auto-fix`\n\n\n`simulation::fleet::lossy_crash_retirement_rows_keep_one_history_and_recover`\nstill passes. Its seed-2 row commits with a stand-in that equals the\nreal frame 0, because input delay makes the first frames default. A\nfirst attempt that refused every stand-in above cut 0 broke it, which is\nwhy this fix compares the stand-in instead.\n\n**Fresh-context review** (one round). It confirmed:\n- every path derives the same start;\n- the overlap comparison is reached for frame 0 on the stand-in holder,\nand a mismatch maps to a fail-closed abort;\n- a cut of exactly 0, hot-join, and reserved slots are unaffected.\n\nFixed from its findings:\n- the four stale fixtures;\n- comments that overclaimed;\n- `coordinator-failover` keeps the file, now mapped through\n`coordinated_drop_accept_commit` (and, after the OpenAI review, kept in\nits `paths` too);\n- the end-to-end test asserts the abort reason.\n\n## Related Issues\n\nFixes #945. Found while confirming #943; see the comment there on why\nits suspected mechanism was not the cause.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-10T08:24:35Z",
          "tree_id": "66d28b6be2e8dd487984d4265e7281b12a757dd6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/dd3cfb6af1f3fea603508477ee73d304e71c0dfe"
        },
        "date": 1796891787970,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 31,
            "range": "± 1",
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
            "value": 22,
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
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 172,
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
            "range": "± 1",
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
            "value": 61,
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
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 133,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 207,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 174,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 245,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 382,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 104,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 151,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 211,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 274,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 296,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 364,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 498,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 243,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 332,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 463,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 589,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 101,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 503,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 857,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1278,
            "range": "± 7",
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
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 663,
            "range": "± 130",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 645,
            "range": "± 18",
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
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 199,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 753,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32813,
            "range": "± 214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 152618,
            "range": "± 902",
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
          "id": "58471b448f344c9e8b2afafa8cc12b12ccf73ccc",
          "message": "perf(sessions): collect the fold endpoints once per confirmation fold (#896) (#950)\n\n## Description\n\n**#896, production queue item 6.** `P2PSession::confirmed_frame` takes a\nper-slot minimum over the mesh. On `main`, each remote slot's bound\nwalked the whole remote-endpoint `BTreeMap` and retested two filters\nthat don't depend on the slot: whether the endpoint is running and, with\n`hot-join`, whether it is reserved. At 16 players that is 16 map walks\nover 15 large `UdpProtocol` values on every fold. A session folds about\n3.75 times per frame in the bench (once per poll, plus once in\n`drive_frame`).\n\n**The change.** The relay-topology walk already passes over every\nnon-reserved remote once per fold, and it uses the same definition of\n\"running\". That walk now also collects the fold endpoints into a\n`SmallVec` with an inline capacity of 16, and every slot reads that\nlist.\n- Pushes stop at the capacity, so the fold never allocates.\n- A mesh with more than 16 running remotes walks the map per slot, as\nbefore.\n\n**Unchanged:** the fold logic, the endpoint set, the census bit, and\nevery other caller. The bodies moved into `fold_endpoints`,\n`relay_topology_visiting_fold_endpoints`, and\n`remote_slot_confirmed_bound_observation_over`. The old entry points now\nwrap them.\n\n### Measurement\n\n#896 set its reopen bar after wall-clock criterion couldn't resolve\nchanges below about 15% on this loaded 8-core machine (load ≈ 7). That\nbar: an instruction-count benchmark showing at least 5% on\n`advance_frame warmed_mesh`.\n\n**Method.**\n- The bench's own `synchronized_mesh` fixture runs fixed iteration\ncounts under `valgrind --tool=cachegrind`.\n- Each figure is the difference of two run lengths, which cancels setup.\n- \"Frame\" is two polls plus one advance per session, as in the bench.\n- Baseline: `main` 32257262. Both builds use the bench profile.\n\n| N | One fold (Ir) | `advance_frame`, per session | Frame, per session\n|\n| --- | --- | --- | --- |\n| 2 | 277 → 263 (−5.1%) | −0.2% | −0.3% |\n| 3 | 540 → 406 (−24.9%) | −1.2% | −1.9% |\n| 4 | 906 → 605 (−33.2%) | −2.8% | −3.5% |\n| 8 | 3,399 → 1,759 (−48.2%) | −4.6% | −6.9% |\n| 16 | 13,569 → 5,710 (−57.9%) | −10.0% | −14.0% |\n\n**Callgrind on `main`, N=16 live frame:**\n- The fold is about 19% of a frame's instructions.\n- About 41% of the fold is `BTreeMap` navigation (`btree/node.rs`,\n`navigate.rs`).\n\n**Two discarded variants:**\n- Collecting in a separate pass for 2..=16 remotes: N=2 got 15% slower\nper fold.\n- One generic helper per fold, cloning the iterator per slot: worse at\nevery N.\n\nFolding the collection into the existing walk is the only version that\nimproves every size.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- **double-failure-relay** now maps the functions its logic moved into:\nthe gate in `relay_topology_visiting_fold_endpoints`, the fold body in\n`remote_slot_confirmed_bound_observation_over`, plus `fold_endpoints`\nand `remote_slot_confirmed_bound_with_topology`. On `main` the body's\nold home, `remote_slot_confirmed_bound_observation`, was unmapped.\n- **double-failure-relay** and **coordinated-barrier**, the two\ncomponents that map `confirmed_frame`, both list the two new tests.\n- `model-impact.py affected` reports \"verification update: present\" for\nboth, and `spec-divergences.md` is re-rendered.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n  - Every mutant below fails a new test:\n    - the walk visiting pruned endpoints;\n- the overflow folding a truncated list (it confirms 10 instead of 3);\n- `collected.len() < FOLD_ENDPOINTS_INLINE` mutated to `==`, `>`, or\n`<=`;\n    - the test switch's `&&` mutated to `||`, or its `!` deleted.\n- The path-choice mutants don't change the fold's result, so the tests\ncount which path ran. Without that, the merge-queue mutation lane would\nmiss them.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`fold_endpoint_list_differential::collected_endpoint_list_folds_like_the_per_slot_walk`\nruns 512 random meshes with failure persistence on.\n- Mesh shape: 2–8 players, a random local slot, pruned relays,\ndisconnected and stale reports, fresh round floors, and the relay\ntopology both on and off.\n- Slot by slot, it checks that the collected list and `fold_endpoints()`\ngive equal bounds and census bits.\n- It then builds two identical sessions, one forced onto the per-slot\nmap walk by a `cfg(test)` switch. Their confirmed frame and census\nvector must match, and each session must take the path it was set to.\n- `live_fold_count::a_live_advance_with_arriving_inputs_folds_twice`\npins the fold count of a live advance at exactly two, as #896's\nacceptance requires. It uses a synchronized three-peer mesh on an\nin-memory fabric, with the other peers' inputs queued.\n- The first fold is in `drive_frame`'s poll, for the nudge decision. The\narriving `Input` events invalidate it, so `drive_frame` folds again.\n  - The idle advance stays pinned at one fold by the existing test.\n- Cutting the count to one means moving the nudge decision, which #896\nputs out of scope. This change makes each fold cheaper instead.\n- `confirmed_frame_folds_the_endpoint_past_the_inline_capacity` runs at\n17 and 18 players.\n  - The last endpoint in map order holds the mesh minimum.\n  - 17 players must read the list; 18 must fall back to the map walk.\n\n**Manual testing performed:**\n\n- Full tier: fmt, clippy with default and `hot-join` features, `cargo\ntfull`, `p2p_session` tests under `hot-join`, doc tests, rustdoc `-D\nwarnings`, `agent-preflight.py --full`.\n- Instruction-count A/B as above.\n\n**Fresh-context review** (one round, before opening): the change is\nequivalent and allocation-free. It found no Critical findings and one\nMajor:\n- **Major:** path-choice mutants would survive the merge-queue mutation\nlane. Fixed with the `cfg(test)` path counter, and all five are killed.\n\nMinors fixed:\n- the differential used -1 too often and had no per-slot check;\n- proptest persistence was off;\n- `fold_endpoints` had an unused `Clone` bound;\n- `remote_slot_confirmed_bound_with_topology` was unmapped;\n- the CHANGELOG line now says \"for up to 16 remotes\".\n\nMinors left, with reasons:\n- The running/reserved filter is spelled out in both the relay walk and\n`fold_endpoints`. The differential pins that they agree, and doc\ncomments link the two.\n- `slot_round_incomplete` still walks the map per slot. It does so only\nin the post-prune relay topology, which is off in a steady mesh. It is\nmodeled code, so it should change in its own PR.\n\n**PLAN.md:** removes #896 and records the operator's 2026-12-10\ndecisions:\n- #947 approved behind a version gate;\n- #912's handshake check approved;\n- #908 approved;\n- #871's crate size goes ahead by excluding test and proof modules from\nthe package.\n\n## Related Issues\n\nCloses #896. Part of #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-10T17:47:12Z",
          "tree_id": "93849c6f53454ef7f59cbd9b58dcec12ed8ace4b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/58471b448f344c9e8b2afafa8cc12b12ccf73ccc"
        },
        "date": 1796925696027,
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
            "value": 31,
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 111,
            "range": "± 0",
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 70,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 210,
            "range": "± 0",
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
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 129,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 112,
            "range": "± 0",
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
            "value": 260,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 196,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 303,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 495,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 132,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 167,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 203,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 266,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 349,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 349,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 463,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 652,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 300,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 407,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 617,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 767,
            "range": "± 17",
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
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 502,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 767,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1102,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 40,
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
            "value": 858,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 832,
            "range": "± 23",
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
            "value": 42,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 118,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 379,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 40642,
            "range": "± 95",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190642,
            "range": "± 490",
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
          "id": "df2f45c838e7a83ed68dd39fdd013b38270b907f",
          "message": "fix(protocol): reject mismatched input-queue lengths at the handshake (#912) (#954)\n\n## Description\n\nFixes #912. P2P input rings hold `2 * queue_length` inputs (#894). That\ncovers every legal input-delay pair only when both peers use the same\n`InputQueueConfig::queue_length`. Before this change the handshake did\nnot carry the queue length. A peer with a longer queue could therefore\nlegally run a delay that overflows the other peer's rings and fails it\nclosed mid-session.\n\n**Protocol v4.** The sync handshake's `SessionConfigBlock` gains the\nplayer link's `queue_length` (u32). It is part of the canonical config\ndigest and is compared after the checksum interval and before the\nfeature bits. A mismatch fails the handshake with the new\n`IncompatibleSessionReason::QueueLength { ours, theirs }`, so neither\nsession ever runs. Spectator links send `0` on both ends, so a host and\nspectator on different queue lengths still synchronize. Released v3\npeers are rejected at the header check. Design approved by the operator\non 2026-12-10 (\"Handshake check\").\n\n**Golden suites.** The released `wire_golden_v1..v3.rs` files build the\ncurrent message structs. After the `SessionConfigBlock` change they no\nlonger compile, and `check-wire-golden-immutable.py` forbids editing\nthem. They stay byte-identical to v0.14.0. They are no longer compiled\nas Rust: the new `released_wire_goldens.rs` reads them as text and\nchecks every frozen packet. Each of the 23 packets per suite must carry\nits release header and be rejected with \"unsupported protocol version\nN\". The legacy 0.9 suite reads its v1 packets from the same corpus.\n`wire_golden_v4.rs` is the active suite, and the s390x lane runs it.\n\n**Verification gate.** `model-impact.py` mapped all of\n`src/network/messages.rs` to `checksum-basis` and\n`double-failure-relay`, so this handshake-only change was flagged for\nboth. Symbols could only be functions, and that file is mostly type\ndefinitions. The operator chose to extend the gate (2026-12-10). A\nsymbol now resolves to a function, or else to a struct, enum, union,\ntrait, type, const, or static item. A type symbol covers its definition\nwith its outer attributes, so a changed `derive` counts. It also covers\nevery `impl` block for it in the file, so a changed `Default` or method\ncounts too. `messages.rs` is now scoped by type:\n\n- `checksum-basis`: `ChecksumReport`, `ChecksumBasis` (and its\nvalidators), `MAX_CHECKSUM_BASIS_EVENTS`, and `StateSnapshot`, which\ncarries the basis. It also covers `ConnectionStatus`, which gossips the\nfreeze frames that basis tokens derive from.\n- `double-failure-relay`: `ConnectionStatus`, `Input` (connect-status\ngossip), `FloorRequest`, and `FloorReply`.\n\n`MessageBody` and its `encoded_len` are left out of both components.\nTheir variant tags and byte lengths are pinned by the exact-byte golden\nsuites, and neither model reasons about them. Value items (`const`,\n`static`, `type`) end at their terminating `;`, so a block in an\ninitializer stays in the span. `impl` headers are read across lines,\nthrough generics and `where` clauses. Mapping them would flag both\ncomponents for any new message kind or length change, as this PR's\nsync-length change shows.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\nBreaking: protocol v4 does not interoperate with v3, and the new\n`IncompatibleSessionReason::QueueLength` variant needs an arm in\nexhaustive matches.\n\n**Semver Check (advisory) will be red** on the merge group and on `main`\nuntil the release train bumps to 0.15.0. `Cargo.toml` already equals the\npublished 0.14.0, and the version-sync rule allows a bump only with a\ndated release header. The `**Breaking:**` CHANGELOG entry forces that\nminor bump at release. The merge queue requires only \"CI Gate\" and\n\"Verify prepared release state\". Follow-up for the operator: whether to\nmark `IncompatibleSessionReason` `#[non_exhaustive]` in the same\nrelease, so future handshake fields add reasons without another break.\n\n## Verification Impact\n\n- [ ] `none`: no mapped production path or symbol changed\n- [x] `updated: sync-handshake`. `HandshakeTraceConfig` (in\n`handshake_trace.rs`, mapped whole) gains `queue_length`. The mapped\ntest `handshake_mismatch_reports_each_field_in_locked_precedence_order`\nnow pins `QueueLength` between `DesyncInterval` and `Features`. The TLA\nprojection keeps omitting the reason, like `Fps`, and\n`specs/tla/README.md` lists it among the reasons the Rust tests must\ncover. With the type scoping above, the `messages.rs` edits\n(`SessionConfigBlock` and the sync arm of `encoded_len`) are outside\n`checksum-basis` and `double-failure-relay`; before the scoping, both\nwere flagged.\n- [ ] `waived: <reason + approver>`: a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: no proof changed. Under the new scoping, each of these\ntemporary edits is flagged: a field on `ChecksumReport`\n(checksum-basis), a `FloorReply` derive (double-failure-relay),\n`ConnectionStatus::default`'s `last_frame` (both), and a\n`ChecksumBasis::is_valid` branch (checksum-basis).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::compat::mismatched_queue_lengths_fail_the_handshake_before_running`:\nqueue 32 against 128, with the second peer at delay 119. Both sides\nreport exactly one `QueueLength { ours, theirs }`, neither reports\n`Synchronized`, and both stay `Synchronizing`. **Red on `main`:** the\npair reported `Synchronized`.\n- `sessions::compat::spectator_link_ignores_the_input_queue_length`:\nhost at 32, spectator at 256; both synchronize. It fails if the\nspectator side sends its own queue length (checked by mutation).\n- `handshake_mismatch_reports_each_field_in_locked_precedence_order`:\n`QueueLength` sits after `DesyncInterval` and before `Features`.\n- `endpoint_rejects_nonrepresentable_handshake_config`: a queue length\npast `u32::MAX` is rejected, and a valid one reaches the handshake.\n- `config_digest_uses_exact_canonical_bytes`: re-pinned, and the queue\nlength changes the digest.\n- `released_wire_goldens`: every released v1-v3 packet rejects at the\nversion gate.\n- The codec byte, length, and digest pins are updated for v4.\n- `rearm_keeps_the_advertised_queue_length` (hot-join): a rejoin rebuild\nkeeps advertising the endpoint's own queue length. It fails if the\nrebuild used the default (checked by mutation).\n- The `fortress-replay-fixture` wire-codec digest pins are updated with\nthe codec unit pins.\n- The `npeer_mesh` hot-join helpers give spectator links queue length\n`0`, as a real spectator session does.\n- `scripts/tests/test_model_impact.py`: type, attribute, tuple-struct,\nconst, trait-`impl`, and inherent-`impl` spans. Changes beside a mapped\nitem do not count: an unmapped struct or its `impl`, a preceding array\nliteral, or a doc comment.\n\n**Commands:**\n\n- `cargo tfull` (`--workspace --features tokio,json`): 3918 passed.\n- `cargo nextest run --features hot-join`: 3868 passed.\n- `cargo nextest run --features trace-validation -E\n'test(/trace|handshake/)'`: 54 passed.\n- `cargo clippy --workspace --all-targets --features tokio,json -- -D\nwarnings`, and `--features hot-join,trace-validation`: clean.\n- `cargo test --doc`, `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps\n--all-features`, and `public_api_census.py --check`: pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npass. That includes `wire-golden-immutable` (v1-v3 and legacy 0.9 are\nbyte-identical to v0.14.0), `model-impact`, `model-impact-affected`,\n`doc-claims`, `ruff`, and `mypy`.\n- `pytest scripts/tests/test_model_impact.py\nscripts/tests/test_ci_rust_workflow.py\nscripts/tests/test_check_protocol_version_claims.py\nscripts/tests/test_check_wire_golden_immutable.py`: pass.\n- A fresh-context review found five issues, all fixed in the second\ncommit. They were the replay-fixture pins, the API snapshot, the gate's\n`impl` coverage, stale docs, and a missing rearm test. The semver note\nabove records the remaining advisory check.\n\n## Related Issues\n\nFixes #912. Part of the production queue tracked in #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T07:20:29Z",
          "tree_id": "9b8661c1f4b92668bc8661333e71f2397d79593b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/df2f45c838e7a83ed68dd39fdd013b38270b907f"
        },
        "date": 1797060712325,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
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
            "value": 32,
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
            "value": 130,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 193,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 227,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 369,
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
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 123,
            "range": "± 8",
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
            "value": 200,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 263,
            "range": "± 1",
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
            "value": 352,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 491,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 236,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 314,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 465,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 608,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 361,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 570,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 847,
            "range": "± 15",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 676,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 652,
            "range": "± 30",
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
            "value": 31,
            "range": "± 1",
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
            "value": 295,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 31221,
            "range": "± 76",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 146716,
            "range": "± 309",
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
          "id": "84f614f3593974749638a8ae412349fa7ce33579",
          "message": "fix(sessions): allow unused self without hot-join on the fold-bound helper (#955)\n\n## Description\n\n`main` has been red on its push lanes since #950 (58471b44): No Panics\nCheck, the three WASM build checks, ARM64, and the Safety Summary that\naggregates them. All of them fail on one lint:\n\n```text\nerror: unused `self` argument\n    --> src/sessions/p2p_session/lifecycle.rs:1779:9\n```\n\n`remote_slot_confirmed_bound_observation_over` reads `self` only inside\nthe hot-join reactivation shield, so a build without `hot-join` trips\n`clippy::unused_self` under `deny(warnings)`. The PR lanes missed it\nbecause they build with `--workspace`, where the replay-fixture crate\nturns `hot-join` on through feature unification. Only `main`'s push\nlanes build the library without it.\n\nThe fix applies the same `#[cfg_attr(not(feature = \"hot-join\"),\nallow(clippy::unused_self))]` that the coordinated-drop helpers already\nuse (`src/sessions/p2p_session/coordinated_drop.rs:89`, `:108`), with a\none-line comment. No behavior changes.\n\nBookkeeping in the same PR: `PLAN.md` drops #912, which #954 completed,\nand notes that #947 extends the still-unreleased protocol v4 instead of\nneeding another version bump.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main` reports \"No mapped\nverification impact\")\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks: the red/green check is the no-default-features clippy run below\n(no runtime behavior changes)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [ ] I have run `cargo nextest run` and all tests pass: not run\nlocally, because the change is a lint attribute only; the PR lanes run\nit\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (not needed)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not user-facing: the lint applies only to this crate's own clippy runs)\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\nRed on `main` (df2f45c8), green on this branch:\n\n```bash\ncargo clippy --lib --no-default-features -- -D warnings   # red on main: unused `self` at lifecycle.rs:1779\n```\n\nClean on this branch:\n\n- `cargo clippy --lib --no-default-features -- -D warnings`\n- `cargo clippy --lib -- -D warnings`\n- `cargo clippy --lib --features hot-join -- -D warnings`\n- `cargo clippy --all-targets --no-default-features -- -D warnings`\n- `cargo clippy --workspace --all-targets --features tokio,json -- -D\nwarnings`\n- `cargo fmt --check`\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed\n\nThe failing job log from `main` (No Panics Check, job 149377552547)\nshows the same single error.\n\n**Tests added/modified:**\n\n- (None; the lint lanes are the regression check)\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T07:36:23Z",
          "tree_id": "710c1b8af6b3155ea54bc7cc3989ec0ed13321be",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/84f614f3593974749638a8ae412349fa7ce33579"
        },
        "date": 1797061608497,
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
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 1",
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
            "value": 28,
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
            "value": 14,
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
            "value": 21,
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
            "range": "± 3",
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
            "value": 59,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 131,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 176,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 236,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 129,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 148,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 187,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 212,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 252,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 322,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 171,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 300,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 374,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 57,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 80,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 373,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 654,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 965,
            "range": "± 20",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 552,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 512,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 10,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 224,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 23280,
            "range": "± 506",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 106114,
            "range": "± 2313",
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
          "id": "fdf5d4fe6b8988c1a99d3c2b94bf67cdb3d01624",
          "message": "fix(ci): restore main's mutation and TLA+ lanes after #954 (#956)\n\n## Description\n\nTwo `main` lanes went red on the #954 merge (`df2f45c8`). Neither was\nvisible on the PR.\n\n**1. Mutation Testing: \"diff scope has 1 missed mutants\".**\n\n```text\nsrc/network/protocol/handshake_trace.rs:37:9: replace <impl From<HandshakeConfig> for HandshakeTraceConfig>::from -> Self with Default::default()\n```\n\n- #954 added `queue_length` to that projection, so the diff-scoped run\nselected it.\n- The module compiles only under the opt-in `trace-validation` feature,\nwhich the mutation build (`tokio,json,hot-join,violation-census`) does\nnot enable. Any mutant there is therefore a guaranteed false \"missed\".\n`HandshakeTraceConfig` doesn't even implement `Default`, so the mutant\ncould never have compiled.\n- The fix excludes the file in `.cargo/mutants.toml`, following the\nexisting `src/proof_vec.rs` (`cfg(kani)`) precedent. With the config,\n`cargo mutants --list --file src/network/protocol/handshake_trace.rs`\nlists 0 mutants; with `--no-config`, it lists 10.\n\nExcluding the file means its tests have to be the oracle, and they had\ntwo gaps, both fixed here:\n\n- `handshake_trace_config_copies_every_field` (new) pins every projected\nfield to a distinct source value. The recorder tests compare against\n`.into()` of the same config, so they could not see a dropped or swapped\nfield. Mutation-checked: with `queue_length: 0` in the projection, only\nthis test fails.\n- No CI lane ran the 11 `handshake_trace` unit tests with\n`trace-validation` on; the hot-join job ran only\n`coordinated_drop_trace`. A sibling step, \"Run handshake trace recorder\ntests\", now runs them with the same exact-count guard (`expected=11`).\n`test_hot_join_runs_handshake_trace_recorder_tests` pins the step's\nshape.\n\n**2. Verification / TLA+ Model Checking: \"TLA+ tools digest mismatch for\nv1.8.0\".**\n\nThis is the documented rolling rebuild (#665, #729, #775): upstream\nrepublished `tla2tools.jar` for the v1.8.0 tag on 2026-12-11. It is\nunrelated to #954, which only happened to be the first merge after it.\nThe new pin was checked three ways:\n\n- `check-tla-tools-digest.py` against the live release metadata reports\n\"sha256 f2f243b0… matches tlaplus/tlaplus release asset tla2tools.jar\".\n- An independent `sha256sum` of the downloaded jar matches: 4,515,705\nbytes, manifest `Implementation-Version: 2.0 2026-12-11`, asset\n`updated_at` 2026-12-11T04:50:47Z.\n- `./scripts/verification/verify-tla.sh` with the new jar: 31 passed, 0\nfailed, including both runtime trace contracts.\n\nThe remaining `main` push failures on `df2f45c8` (No Panics, WASM,\nARM64) were the `unused_self` lint that #955 fixed. Semver Check is the\nexpected advisory red until the 0.15.0 bump (see #954).\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed (test, CI, and\ntool-pin only; `.tla-tools-digest` is checked by its own gate above)\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: no proof changed; the new unit test is mutation-checked as\ndescribed above\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test and CI changes\nonly)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also clippy `--lib --tests`\nwith `trace-validation` and the full hot-join feature set)\n- [ ] I have run `cargo nextest run` and all tests pass: ran the 11\n`handshake_trace` tests with `trace-validation` (11 passed); the full\nsuite runs in the PR lanes, and no production code changed\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (not needed)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not user-facing)\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo nextest run -p fortress-rollback --lib --features\nhot-join,tokio,json,sync-send,paranoid,trace-validation,violation-census\nhandshake_trace`: 11 passed (10 passed and 1 failed with the projection\nmutated)\n- `python3 -m pytest scripts/tests`: 3363 passed, 2 skipped\n- `./scripts/verification/verify-tla.sh`: 31 passed, 0 failed\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed. The run unset a stale local `GITHUB_PERSONAL_ACCESS_TOKEN` that\nreturned 401; unauthenticated, the digest check passes.\n\n**Tests added/modified:**\n\n- `src/network/protocol/tests.rs`:\n`handshake_trace_config_copies_every_field`\n- `scripts/tests/test_ci_rust_workflow.py`:\n`test_hot_join_runs_handshake_trace_recorder_tests`\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T08:00:29Z",
          "tree_id": "672509823a2da64112c66fece6c04ce76c49ae71",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/fdf5d4fe6b8988c1a99d3c2b94bf67cdb3d01624"
        },
        "date": 1797063070968,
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
            "value": 15,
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
            "value": 102,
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
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 3",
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
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 132,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 170,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 226,
            "range": "± 1",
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
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 134,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 178,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 214,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 246,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 306,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 158,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 201,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 286,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 372,
            "range": "± 2",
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
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 364,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 609,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 911,
            "range": "± 6",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 537,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 491,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 10,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 216,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 22688,
            "range": "± 76",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 103377,
            "range": "± 518",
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
          "id": "9de3bb5de66682017a097ecbdff80e50675d99ab",
          "message": "fix(sessions): install a dropped peer's real frame 0 from an empty receipt (#947) (#957)\n\n## Description\n\nFixes #947 (operator-approved 2026-12-10).\n\nA `ContinueWithout` survivor that received none of the dropped peer's\ninputs could not say so. Its inventory wrote `Input::default()` as the\ntarget's frame 0 and reported a `(0, 0)` receipt. Since #946, under a\ncut above frame 0, the donor re-sent frame 0. If the real input was not\nthe default, the overlap check failed the drop closed with\n`ConflictingHistory`, although a donor held the real frame 0.\n\n**What changes**\n\n- **Empty receipt.** With nothing confirmed and no retained target\nhistory, the inventory reports `Frame::NULL` on both ends of the receipt\ninstead of writing a stand-in. Report validation accepts an empty\nreceipt only while `exposed_confirmed` is 0. Half-empty receipts, and\nempty receipts beside an exposed frame, are still rejected.\n- **Backfill from frame 0.** `coordinated_drop_required_start` backfills\nan empty receipt from frame 0, with no overlap to compare, so the\ndonor's real frame 0 installs.\n- **Stand-in only when nobody holds the target.** Under a cut of frame\n0, when no participant holds any target history, each participant writes\nthe default frame 0 after the cut\n(`coordinated_drop_install_pristine_stand_ins`). A stand-in cannot be\nundone, so it is written only from a view that cannot miss a holder:\n  - the effective coordinator's, which certified the cut;\n  - a view that holds every participant's report; or\n- a view whose stand-in digest equals the locked authority digest. At a\ncut of 0, that digest covers exactly the targets' frame 0.\n  Otherwise the node waits for a holder's report or chunk.\n- **#945 check kept where it still applies.** A frame 0 confirmed\nwithout target history keeps the old checked stand-in.\n`exposed_confirmed` clamps \"nothing confirmed\" to 0, so the inventory\nreads the unclamped high-water. A receipt ending at frame 0 is still\nre-sent frame 0 under a cut above 0.\n\n**Wire compatibility.** The codec already accepts NULL receipt frames,\nso the encoding and the v4 goldens are unchanged. Protocol v4 is\nunreleased, and v3 peers are rejected at the v4 handshake (#954), so\nmixed versions still fail closed before any drop runs.\n\n**Model.** `CoordinatedPeerDrop.tla` adds `EMPTY_RECEIPT == -1` (now\n`EXTENDS Integers`). The `ReceiptWitness` init lets the coordinator\nstart with frame 0 only or with no target history, so the base, fair,\nand faults configs all check the #947 path: backfill frames 0..1 from\nthe donor and commit.\n\n- The positive configs allow two backfilled frames (`MAX_BACKFILL` 1→2)\nand three in-flight messages (`MAX_NETWORK` 2→3) for that start.\n- Non-vacuity: with `MAX_BACKFILL = 1`, the fair config fails from the\nempty-receipt start (over budget). With `MAX_NETWORK = 2`, a duplicate\nbackfill that the Ready coordinator can never consume fills the bounded\nnetwork.\n- The model doesn't write the pristine stand-in or model partial report\nviews; the manifest scope records that Rust tests cover them.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `updated: specs/tla/CoordinatedPeerDrop.tla` (+ its four configs,\nREADME, and manifest scope): `coordinated-barrier` is the only affected\ncomponent, and its verification update is present\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: see Model above. Each new Rust branch has a test that fails\nwhen the branch is removed (below).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no `unwrap`, `expect`,\nindexing, or allocation in the new production paths)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also `--no-default-features`,\ndefault, and the full hot-join/trace-validation set)\n- [x] I have run `cargo nextest run` and all tests pass (default and\n`--features hot-join`)\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (user guide,\n`DropReceipt` docs, TLA README, verification manifest)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\nRed first, on `main`:\n\n-\n`p2p_continue_without_drop_unheard_by_one_survivor_installs_the_real_frame_zero`\n(renamed from `..._fails_closed_on_a_real_frame_zero`, whose expectation\nit flips): `dropped` was `[false, false]`; expected `[true, true]`, one\nshared confirmed history, no fail-closed violations. The default-frame-0\ncompanion still commits.\n- `inventory_accepts_an_empty_receipt_only_while_nothing_is_exposed`,\n`an_unheld_target_takes_the_stand_in_only_under_a_cut_of_frame_zero`,\nand `retried_removal_after_supersede_collects_reports_and_commits` (its\npeers now send empty receipts, as real peers do) fail on `main`.\n\nGate tests, each mutation-checked by disabling the branch it covers:\n\n- `a_partial_view_does_not_write_the_stand_in`: no stand-in from a\npartial view, or when the authority digest is over a different frame 0.\n- `a_partial_view_writes_the_stand_in_the_authority_certified`\n- `a_complete_view_or_the_coordinator_writes_the_stand_in`\n- `inventory_reports_an_empty_receipt_only_when_nothing_is_confirmed`: a\nconfirmed frame 0 keeps the checked stand-in.\n- `backfill_starts_at_frame_zero_for_an_empty_receipt`\n\nSuites: `cargo nextest run --features hot-join` (3871+ passed), `cargo\nnextest run`, `cargo test --doc`, clippy across four feature sets, and\n`./scripts/verification/verify-tla.sh` (31 passed, 0 failed, including\n`CoordinatedDropTraceContract`).\n\n**Residual risk** (fails closed, never splits):\n\n- The effective coordinator decides from the reports it certified the\ncut with. If it excused an unresponsive participant that in fact held a\nnon-default frame 0, and that participant's report arrives late, the\nattempt fails closed. The old code let the majority commit with the\ndefault and halted that participant.\n- On an endpoint with several handles, where one target is held by\nnobody and another is held, the holder donates through the\nannounced-donor path one poll later. Traced to converge; no test covers\nit.\n\nA fresh-context review found no safety issue. It found one Major\nliveness gap (the partial-view stand-in) and one Minor gap (confirmed\nframe 0); both are fixed above.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T08:30:40Z",
          "tree_id": "48f0500b8b775f02732924f8c6be4e84bd9b0a76",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/9de3bb5de66682017a097ecbdff80e50675d99ab"
        },
        "date": 1797065017956,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 29,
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
            "value": 74,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 88,
            "range": "± 5",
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
            "value": 193,
            "range": "± 0",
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
            "value": 235,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 371,
            "range": "± 3",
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
            "value": 101,
            "range": "± 5",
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
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 249,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 273,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 363,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 512,
            "range": "± 7",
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
            "value": 313,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 470,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 622,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 394,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 581,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 870,
            "range": "± 13",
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
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 693,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 656,
            "range": "± 12",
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
            "value": 32,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 90,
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
            "value": 31249,
            "range": "± 94",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 146901,
            "range": "± 824",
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
          "id": "e5726c1d13968fe569b461e0132e6b3cba02798a",
          "message": "test(sessions): skip the fold-endpoint differential proptest under Miri (#958)\n\n## Description\n\nSince #950 (`58471b44`), every `main` push has had three Miri jobs\ncancelled at their 30-minute timeout: `Miri (Linux - sessions)`, `Miri\n(Windows - sessions)`, and `Miri (macOS - core)`. They were green\nthrough `dd3cfb6a`, and they are not required checks.\n\n**Cause.** #950 added\n`fold_endpoint_list_differential::collected_endpoint_list_folds_like_the_per_slot_walk`,\na 512-case proptest that builds two sessions per case. Its module name\ndoesn't match the lanes' `--skip property_tests`, so the three lanes\nthat run `sessions::` execute it under Miri.\n\n**Measured locally under Miri**, with the CI `MIRIFLAGS`:\n\n| Test | Result |\n| --- | --- |\n| the proptest | had not finished after 5 minutes (killed by `timeout\n300`) |\n| `live_fold_count::a_live_advance_with_arriving_inputs_folds_twice`\n(also #950) | 7.8 s |\n| `confirmed_frame_folds_the_endpoint_past_the_inline_capacity` (also\n#950) | finished in CI in a few seconds |\n\nOn a timed-out run (job 150555568707), the log goes silent at the\nproptest's position in the test order, until the cancel.\n\n**Fix.** `#[cfg_attr(miri, ignore)]` on that one proptest, with the\nreason, matching the codec proptests (`src/network/codec/tests.rs:1281`,\n`:1296`, `:1323`). It still runs in every non-Miri lane, and the\ndeterministic fold tests still run under Miri.\n\nBookkeeping: `PLAN.md` drops #947, which #957 completed.\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed (test\nattribute and PLAN.md only)\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change)\n- [x] I have added tests that prove my fix is effective or my feature\nworks: the local Miri run below is the evidence\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (via the full preflight)\n- [x] I have run `cargo nextest run` and all tests pass: the affected\ntest still passes under nextest\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (not needed)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not user-facing)\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo +nightly miri test --lib -- fold_endpoint_list_differential`:\n`1 ignored`, finished in 0.05 s.\n- `cargo nextest run --features hot-join -E\n'test(fold_endpoint_list_differential)'`: passes.\n- Full `Miri (Linux - sessions)` lane locally (`-Zmiri-many-seeds=0..2`,\n`sessions:: --skip property_tests --skip concurrent`): 831 passed and 1\nignored (this test) for each of the two seeds, in 438 s and 451 s; 474 s\ntotal wall clock. The last green CI run (`dd3cfb6a`) took about 700 s\nfor 822 tests.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T08:57:15Z",
          "tree_id": "c10de69d38e4e463c0142a108fea38db6c2da44c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e5726c1d13968fe569b461e0132e6b3cba02798a"
        },
        "date": 1797066642009,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 195,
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
            "value": 122,
            "range": "± 1",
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
            "value": 186,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 268,
            "range": "± 4",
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
            "value": 340,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 494,
            "range": "± 6",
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
            "value": 152,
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
            "value": 387,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 564,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 751,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 322,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 449,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 608,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 771,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 99,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 435,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 719,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1026,
            "range": "± 25",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 866,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 798,
            "range": "± 47",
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 111,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 358,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41379,
            "range": "± 197",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 189612,
            "range": "± 1665",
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
          "id": "2c76d52c3b0c60fd82ec16e835def7eee48fa4f2",
          "message": "chore(package): ship the library only, without test and proof modules (#871) (#959)\n\n## Description\n\nCloses #871. Closes #901.\n\nThe crates.io archive shipped every file under `src/`, including about\n2.7 MB of unit-test, golden-fixture, and Kani proof modules that compile\nonly under `cfg(test)` or `cfg(kani)`. On 2026-12-10 the operator\ndecided to leave them out (#871). The packaged crate is therefore no\nlonger self-testable.\n\n**Change.** The `Cargo.toml` allowlist negates those modules. The\nexternal `tests/network/wire_golden_legacy_0_9.rs` fixture goes too:\nonly a `cfg(test)` module read it.\n\n| | Files | Size | Compressed |\n| --- | --- | --- | --- |\n| `main` | 104 | 5.7 MiB | 1.1 MiB |\n| this PR | 72 | 3.1 MiB | 722 KiB |\n\n**What the packaged sources match.** The packaged `src/` set is exactly\nthe 65 files that a library build compiles, according to its dep-info,\nwith every feature except z3 and `loom`. The features are `sync-send`,\n`graphical-examples`, `trace-validation`, `hot-join`,\n`violation-census`, `test-probes`, `paranoid`, `tokio`, and `json`. No\nmodule is gated by `loom` or `z3`, and nothing is gated by `docsrs`.\n`src/proof_vec.rs` stays because it is compiled unconditionally.\n\n**Guard.** CI's Package Dry Run now also runs `cargo package` with every\nfeature except z3. If a feature-gated module's file name matches an\nexclusion pattern, that build fails. A contract test keeps the step's\nfeature list equal to `Cargo.toml`'s features minus `z3-*`, so a new\nfeature must join the build.\n\n`PLAN.md` drops #901. Every other line of that bundle was already fixed\nor measured by #936, #938, #940, and #941. The optional `RequestVec`\ninline-capacity change from #941 stays an operator decision: it would\nchange a public type.\n\n## Type of Change\n\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed (packaging\nallowlist, CI, and tests only)\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no Rust source changed)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (via the full preflight)\n- [x] I have run `cargo nextest run` and all tests pass (no Rust source\nchanged; the full preflight passed)\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (no doc described the\nself-testable package)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `scripts/tests/test_package_payload.py`:\n  - Pins the new allowlist.\n- Asserts that no packaged `src/` path is a test, golden, Kani, or\n`test_config` module, and that `src/lib.rs` and `src/proof_vec.rs` still\nship.\n- Against `main`'s `Cargo.toml`, both manifest tests fail. With this\nchange, all 3 pass.\n-\n`scripts/tests/test_ci_rust_workflow.py::test_package_dry_run_builds_the_package_with_every_feature`:\npasses.\n- `cargo package --allow-dirty` (default features, verified build) and\n`cargo package --allow-dirty --features <every feature but z3>`: both\nbuild the packaged crate.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n\n## Review\n\n- **Fresh-context review:** no Critical or Major findings. It confirmed:\n- each of the 31 dropped files is declared only under `cfg(test)`,\n`cfg(kani)`, or `cfg(all(test, feature = \"hot-join\"))`;\n  - the only `include_str!` sites are inside a dropped test module;\n  - the globs match whole filenames;\n  - the CHANGELOG sizes are accurate.\n- **Minor findings, recorded and not fixed:**\n- The payload test's regex matches `test_config.rs` at any depth, but\nCargo drops only `/src/test_config.rs`. A future nested production file\nwith that name would fail the test in the strict direction.\n- The new package build runs on Linux only. A future module gated only\non a target or on `cfg(loom)`, whose file matches a dropped pattern,\nwould not be caught there. No such module exists.\n- **OpenAI review:** its one finding said `!` is not negation in Cargo's\n`include`. That is a false positive: Cargo uses gitignore semantics, and\nthe package listing and payload test show the files are gone. I replied\nwith the evidence and resolved the thread.\n- **CI - Rust** runs only in the merge queue and on `main`. The new\nstep's exact command passes locally on this head: 72 files, verified\nbuild.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T09:17:39Z",
          "tree_id": "84b1e3678a17eeb665d59cc2e07c22143044ec6f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2c76d52c3b0c60fd82ec16e835def7eee48fa4f2"
        },
        "date": 1797067866114,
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
            "value": 118,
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
            "value": 27,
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
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 207,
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
            "value": 26,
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
            "value": 92,
            "range": "± 1",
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
            "value": 118,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 159,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 263,
            "range": "± 2",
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
            "value": 295,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 462,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 104,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 146,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 183,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 223,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 310,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 355,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 431,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 596,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 285,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 385,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 552,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 715,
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
            "value": 117,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 596,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1000,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1522,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 27,
            "range": "± 8",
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
            "value": 837,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 794,
            "range": "± 29",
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
            "value": 101,
            "range": "± 3",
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
            "value": 37224,
            "range": "± 180",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 165585,
            "range": "± 10237",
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
          "id": "243b104fa3f0e8a7caef63f799467c3f2b75b488",
          "message": "fix(hot-join): commit a 2-peer join on the joiner's input; fail closed after an abort (#961) (#962)\n\n## Description\n\nCloses #961, the P0 from bug-hunt digest #953 (finding 1), which a red\ntest confirmed.\n\nA 2-peer hot-join joiner applies the snapshot and goes `Running` before\nthe host sees its `StateSnapshotAck`. If every ack was lost through the\nserve timeout, the host aborted the serve and resumed with the slot\nreserved and frozen, while the joiner kept playing its real input. The\npeers stayed connected and diverged at every confirmed frame. Desync\ndetection reported it, but the session never resolved it.\n\nWhile the serve was open, the host's endpoint discarded the joiner's\ninputs (`defer_input_processing`), so they could not rescue the join.\n\n### Fix\n\n1. **Implicit ack** (`UdpProtocol::on_input`, Phase 3 of\n`poll_hot_join_host`). The joiner sends input only after it applies the\nsnapshot. Its unacked stream starts at the activation frame `F`:\nhot-join requires input delay 0, and the apply aligns the queue at `F`.\n- A deferring endpoint now records the `start_frame` of the newest\ndeferred `Input` that carries data.\n- Phase 3 commits when that frame equals `F`, exactly as it does on the\nack.\n- Inputs cross the same link as the ack and are sent every frame, so ack\nloss alone no longer aborts a join whose joiner is running.\n2. **Fail closed on a split** (`abort_hot_join_serve`,\n`fail_closed_on_abandoned_joiners`, `fail_close_abandoned_joiner`).\n- The endpoint keeps deferring after an abort. A joiner that never\napplied sends no input, so input on a reserved slot with no open serve\nproves a split. The scan runs before Phase 1, so a late `JoinRequest`\nfrom that joiner cannot reopen a serve for it.\n- In Phase 3, an ack for another frame, or input that starts anywhere\nbut `F`, also proves a split: a joiner applies at most once. That serve\naborts at once instead of pausing the host until the timeout. This\nretires the old \"Ignoring hot-join ack\" branch, which this rule makes\nunreachable.\n- On a split, the host reports an Error violation, sends the joiner a\nGoodbye (`send_goodbye_now`), re-arms the endpoint (`rearm_for_rejoin`:\na fresh connection ID), and clears the retry backoff. That is the same\nrecovery as when a reserved slot's peer dies.\n- The joiner sees `Disconnected` instead of running a slot the host\nkeeps frozen. A rebuilt joiner session can join the slot again.\n\n**Scope:** only 2-peer serves defer a reserved slot's input; a 2-peer\nserve opens only when `remotes.len() <= 1`. N-peer joins already buffer\nthe snapshot until commit and are unchanged.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none`: `model-impact.py affected --base origin/main` reports no\nmapped verification impact. No TLA spec models hot-join.\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (no doc describes the\nabort's input handling)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(**Pre-existing:**, since hot-join shipped in 0.10.0)\n- [ ] I have updated relevant examples in the `examples/` directory (not\nneeded)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\nRed first. Both integration tests fail on `main` with the `src/` change\nstashed:\n\n- `two_peer_lost_snapshot_acks_still_complete_the_join`: only the\njoiner's acks are lost, through a full 600-poll serve timeout.\n- On `main`: `peer_joined=false`, both peers `Running`, no disconnects.\nAn earlier draft of this test measured divergence at 695 of 696 common\nconfirmed frames, with 22 `DesyncDetected`.\n- Now: the join commits and the states match at every common confirmed\nframe from `F`.\n- `two_peer_serve_abort_after_apply_fails_closed`: every joiner packet\nis lost from the serve's opening for 30 polls. A 20-poll serve timeout\nfires, while the 2-second (40-poll) disconnect timeout does not.\n  - On `main`: diverged at 515 of 516 frames, both `Running`.\n- Now: the host's serve times out, the host resumes solo, and the peers\ntear down.\n- `two_peer_fail_closed_slot_rejoins_with_a_fresh_session`: after the\nfail-close, the joiner rebuilds its session at the same address and\njoins the slot. It fails on the first commit, where the joiner stayed\n`HotJoining`.\n- `two_peer_late_join_request_after_apply_fails_closed_at_once`: the\njoiner's last `JoinRequest` reaches the host only after the serve timed\nout, and its ack and input arrive two polls later. The host must resume\nwithin 2 polls of their release. With this change it resumes in 1 poll;\non the first commit it stayed paused for 6.\n-\n`staged_legacy_serve_reports_stale_ack_invalid_handle_and_missing_status`\n(unit): a mismatched ack now aborts the serve and reports the split,\ninstead of being ignored.\n- `deferred_input_records_only_framed_input_and_clears_on_toggle`\n(protocol unit test): empty and unframed packets are not evidence, the\nnewest framed one is, taking it drains it, and toggling deferral clears\nit.\n\nFull runs:\n\n- `cargo nextest run`: 3544 passed. With\n`tokio,json,hot-join,violation-census`: 3919 passed.\n- `cargo test --doc --features tokio,json,hot-join`: 169 passed.\n- `cargo clippy --workspace --all-targets -D warnings` with\n`tokio,json`, `+hot-join`, and `+violation-census,trace-validation`:\nclean.\n- `violation-site-baseline.tsv` regenerated: adds the split\n`NetworkProtocol` site and its re-arm `InternalError` site, and removes\nthe unreachable stale-ack site.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all checks\npassed.\n\n## Review\n\n- **Fresh-context review, round 1.** Both findings are fixed in\n02fcb368.\n- Major: the first commit's `UdpProtocol::disconnect` raised no event,\nso the dead-endpoint re-arm never ran and the slot could not be joined\nagain.\n- Minor: a late `JoinRequest` reopened a serve that wiped the split\nevidence.\n- It checked and found sound: the implicit ack cannot be forged; no\nfail-close can fire falsely on N-peer meshes or on a joiner that never\napplied; and the joiner re-sends input from `F` after the implicit\ncommit.\n- **CI round 1:** Changelog Reminder failed because `[Unreleased]` had\n25 entries against a budget of 24. The #945 and #947 `ContinueWithout`\nentries, which describe the same case, are now one final-state entry.\n- **CodeRabbit:** its first review was on 1cbaef8c.\n  - The changelog-budget and re-join findings were fixed in 02fcb368.\n- The input-delay finding cannot happen in a working join. The builder\nrejects any non-zero delay, and a runtime delay set while `HotJoining`\nalready breaks the joiner's own first advance. That joiner-side gap is\nfiled as #963.\n  - It approved 02fcb368. OpenAI review: 0 findings on both commits.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T10:27:54Z",
          "tree_id": "552e6e7d8f4c6c14640572e5481ec5382d2d2ffb",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/243b104fa3f0e8a7caef63f799467c3f2b75b488"
        },
        "date": 1797072103998,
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 196,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 1",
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
            "value": 123,
            "range": "± 1",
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
            "value": 187,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 270,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 269,
            "range": "± 4",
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
            "value": 524,
            "range": "± 7",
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
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 202,
            "range": "± 5",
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
            "value": 325,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 413,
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
            "value": 570,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 746,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 325,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 427,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 602,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 794,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 99,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 444,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 691,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1014,
            "range": "± 23",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 845,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 789,
            "range": "± 41",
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 111,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 358,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42089,
            "range": "± 176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 188243,
            "range": "± 1627",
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
          "id": "f50ea508ca5df3295f0f3b2879ce1babe8941f5f",
          "message": "fix(hot-join): reject a raised delay while joining; tear down a failed post-commit apply (#965, #963) (#966)\n\n## Description\n\nCloses #965 and #963. Finding 2 from bug-hunt digest #953.\n\n**Defect.** The builder rejects a non-zero input delay for hot-join, but\n`P2PSession::set_input_delay` accepted one while the joiner was still\n`HotJoining`, for example from an app that adapts delay to its own\nlatency estimate. (The library itself never emits\n`InputDelayRecommendation`.) The snapshot apply positions every input\nqueue for delay 0, so a raised delay broke the join:\n\n- **N-peer (#965, P1):** the seed lands at `S + delay` and the apply\nfails. The failure happens on `JoinCommitted`, after the coordinator has\nalready committed the slot. The joiner reported a violation, stayed\n`HotJoining` and kept polling, so every link to the committed slot\nstayed alive. Over the wire with a 20 s disconnect timeout, A emitted\n`PeerJoined` at round 12. A, B and E then stayed at frame 22 from round\n29 to round 1599, 78 s in all, and the joiner stayed `HotJoining`.\n- **2-peer (#963, P3):** the joiner's first `advance_frame` after the\nload failed with `SynchronizedInputsFailed { frame: F }`.\n\n**Fix.**\n\n1. `set_input_delay` returns `NotSupported` for a non-zero delay while\nthe session is `HotJoining`, matching the builder. Delay 0 stays a\nno-op. Once the joiner runs, increases take the ordinary gap-fill path.\n2. Every error after the commit in `apply_buffered_npeer_snapshot` now\ncalls `teardown_npeer_joiner_terminal`. That covers the seed failure and\nthe two basis checks, which `apply_npeer_snapshot` already validates\nbefore mutating anything. The teardown disconnects the joiner's\nendpoints, raises the coordinator `Disconnected` cue, and stops the\njoiner from keeping the slot alive.\n3. The `set_input_delay` hot-join docs, the `apply_npeer_snapshot` docs,\nand the teardown's caller list are updated.\n\n**Out of scope: #964.** Verifying the survivors' recovery exposed a\nseparate survivor-side defect. A slot that dies within a few frames of\nits commit cannot be dropped: every survivor's coordinated drop times\nout in Inventory on `MissingHistory` and fails closed to\n`Synchronizing`. That happens even when an app drops a healthy joiner\nright after `PeerJoined`. With this PR the joiner side is correct, and\n#964 is the next item.\n\n**Scope:** `src/sessions/p2p_session.rs` (setter check and docs),\n`src/sessions/p2p_session/hot_join.rs` (teardown on post-commit apply\nfailure), `src/sessions/hot_join.rs` (docs), tests, and CHANGELOG.\n\n## Type of Change\n\n- [x] Bug fix (non-breaking change that fixes an issue)\n\n## Testing\n\nRed first; each test failed on `main` for its stated reason:\n\n- `hot_join_joiner_rejects_a_raised_input_delay_until_it_runs` (2-peer):\n`set_input_delay(1, 2)` returned `Ok` while `HotJoining`. The test then\nchecks that delay 0 is accepted, that the join completes, and that a\nraise to 2 once `Running` is accepted while the joiner advances 20\nframes.\n- `npeer_hot_join_joiner_rejects_a_raised_input_delay_and_the_mesh_runs`\n(5-peer over the wire): same rejection; then the join completes, the\nrunning joiner raises its delay to 2 with no `DesyncDetected`, and the\nmesh advances more than 20 frames past `S`.\n- `npeer_apply_failure_after_commit_tears_the_joiner_down` (unit):\nraises the frame delay on the sync layer directly, the only trigger\nleft, then delivers the matching commit. On `main` the apply failure was\nreported, but `torn_down` stayed unset. The test also asserts that every\nendpoint disconnects and that `Disconnected { addr: host }` is raised.\n\nValidation:\n\n- `cargo nextest run`: 3544 passed. With\n`tokio,json,hot-join,violation-census`: 3922 passed.\n- `cargo test --doc --features tokio,json,hot-join`: 169 passed.\n- `cargo clippy --workspace --all-targets -D warnings` with\n`tokio,json`, `tokio,json,hot-join`, and\n`tokio,json,hot-join,violation-census,trace-validation`: clean.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\ntokio,json,hot-join`: clean.\n- `agent-preflight.py --full --auto-fix`: passed.\n\n## Checklist\n\n- [x] Red test first; full tier run locally\n- [x] CHANGELOG: the #935 entry is rewritten as one final-state entry\nfor #935, #963 and #965, so `[Unreleased]` stays at 24 entries\n- [x] No new violation sites\n\n## Review\n\n- **Fresh-context review, round 1:** no Critical or Major findings. Its\nthree Minor findings are fixed in 1c75ebe0:\n  - three doc comments listed only the older teardown callers;\n- no test checked that a raise is accepted again once the joiner runs,\nso a guard covering the joiner's whole life would have passed;\n  - the apply-error comment named only one cause.\n  \n  It checked and found sound:\n  - only a joiner is ever `HotJoining`;\n  - the guard runs before any mutation;\n- the torn-down latch keeps the joiner from sending `JoinRequest`,\nacking, buffering or applying again;\n  - `advance_frame` never reads the partly reset layer;\n  - each new test fails with its fix removed.\n  \nIt also confirmed, in a scratch copy, that a raise right after `Running`\nworks for 2-peer (checksums verified, states byte-equal) and for N-peer\n(no desync over 120 rounds).\n- **CI round 1:** green. CodeRabbit approved 68026fdf. OpenAI review: 0\nfindings.\n- **Correction:** the library never emits `InputDelayRecommendation`, so\nthe reach is app code that changes delay during a join; #965's body is\nupdated to say so.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T11:08:07Z",
          "tree_id": "7351f69e8298ab1b6d9302b6cfcb024fe05ba966",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f50ea508ca5df3295f0f3b2879ce1babe8941f5f"
        },
        "date": 1797074535844,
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
            "value": 117,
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
            "value": 27,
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
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 205,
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
            "value": 27,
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
            "value": 91,
            "range": "± 5",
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
            "value": 121,
            "range": "± 2",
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
            "value": 242,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 303,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 453,
            "range": "± 7",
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
            "value": 125,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 155,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 178,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 224,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 304,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 348,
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
            "value": 594,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 283,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 385,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 549,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 660,
            "range": "± 8",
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
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 583,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 997,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1512,
            "range": "± 16",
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
            "value": 812,
            "range": "± 100",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 791,
            "range": "± 30",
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
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 100,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 307,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36790,
            "range": "± 557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 160963,
            "range": "± 2974",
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
          "id": "5479793b7c4632d23c42dc4137682546f3a70c20",
          "message": "fix(hot-join): certify the drop of a slot that died before its input at F spread (#964) (#967)\n\n## Description\n\nCloses #964.\n\n**Defect.** In an N-peer `ContinueWithout` mesh, a reactivated\n(hot-joined) slot that died before any of its input at or above the\nactivation frame `F` reached the survivors could not be dropped. The\nreopen blanks the slot's input ring below `F`, so every participant's\ninventory receipt for it was empty, while every participant had already\nexposed confirmed frames (`S = F - 1`). The #947 rule accepts an empty\nreceipt only when nothing is exposed (frame 0). Every report was\ntherefore discarded for `MissingHistory`, the Inventory phase timed out,\nand every survivor failed closed to `Synchronizing` for good.\n\nA joiner that crashes right after `PeerJoined`, or a committed joiner\nthat never applies, wedged the whole mesh. Over the wire (5 peers, 20 s\ntimeout), survivors went to `Synchronizing` about 20 s after the joiner\nwent silent when it was killed 0, 1 or 3 frames into `Running`. Killed\n40 frames in, it dropped cleanly.\n\n**Fix.** Every participant that reopened the slot armed the same\nreactivation floor, coordinator included. The floor serves `(f0, F)`\nwith the agreed frozen value (`SyncLayer::confirmed_inputs` already uses\nit for rollbacks and spectator flushes), so that window is history every\nparticipant holds identically.\n\n1. **Receipt** (`coordinated_drop.rs`, local inventory): when a slot\nwith a non-empty floor window retains nothing in its ring, its receipt\nreports the reset-seeded `F - 1` entry as held, `(F - 1, F - 1)`. Every\nparticipant then reports through at least `F - 1`, so the cut never\nfalls below it, backfill only asks for frames at or above `F`, and a\ndonor serves exactly what it advertises. A slot with a retained ring, or\nwithout a floor, reports exactly as before.\n2. **Freeze** (`SyncLayer::freeze_players_at_cuts`): a cut inside the\nfloor window freezes the queue with the floor's value. The freeze stays\nall-or-nothing: every handle validates before any queue mutates.\n3. **Cut digest and history check:** unchanged. At a cut of exactly `F -\n1` they read the reset's seeded `F - 1` entry, which holds the same\npreserved value the floor captured. The `reset_to_frame` comment, which\nsaid the entry is never read, now records the dependency, and a unit\ntest pins the equality. Keeping the digest untouched leaves the mapped\n`coordinated_drop_cut_digest` (TLA+ `CoordinatedPeerDrop`) as it is. A\nversion that also made the digest and history reads floor-aware passed\nthe same tests and was dropped as redundant; receipts alone, without the\nfreeze, do not fix the wedge.\n\n**Out of scope: #968.** At the idle-mesh boundary `f0 == S`, the floor\nwindow is empty, and frame `F - 1` was the slot's last live frame. A cut\nthere would re-simulate a frame that neither the floor nor the seeded\nentry can present as it was first simulated, so that shape still fails\nclosed. It is filed as #968, found by the fresh-context review.\n\n**Changed oracle tests (D14).** Three tests pinned the old fail-closed\noutcome for exactly these shapes, on the premise that the drop\ncertificate \"cannot be completed\". With the floor-window receipt it can,\nand recovery still goes only through the exact certificate, never\ngossip. The tests are renamed and now assert the certified recovery:\n\n- `npeer_buffered_joiner_commit_starvation_survivors_certify_the_drop`:\nthe joiner is torn down after the commit is lost. Both survivors emit\n`PeerDropped`, stay `Running`, confirm past their held prefix, and raise\nno `DesyncDetected`. They also freeze the slot at the same cut and\nbyte-agree on every frame both saved, including frames past the cut.\n- `npeer_commit_loss_past_output_bound_survivors_certify_the_drop`:\nsame, with the joiner still buffered and alive. It never reaches\n`Running`. As the drop's target, it halts in `Synchronizing` on the\nsurvivors' certified commit (`coordinated_drop_accept_commit`), with its\nsnapshot still buffered and never applied.\n- `npeer_starved_survivor_certifies_the_drop_through_backfill`: survivor\nB missed `JoinCommitted` and every joiner input. B's floor receipt lets\nthe coordinator backfill the joiner's real suffix (the coordinator holds\ninput at or above `F` only because the join committed). Both certify the\nsame cut at or above `F`; B emits `PeerDropped`, stays `Running`, and\nits saved states match the coordinator's byte for byte on all 93 common\nframes.\n\n**Scope:** `src/sessions/p2p_session/coordinated_drop.rs` (receipt),\n`src/sync_layer/{freeze,mod}.rs` (floor window and input, floor-aware\ncut freeze), `src/input_queue/mod.rs` (comment only), tests, and\nCHANGELOG.\n\n## Type of Change\n\n- [x] Bug fix (non-breaking change that fixes an issue)\n\n## Testing\n\nRed first (3713c0df):\n\n- `npeer_joiner_dying_right_after_commit_is_dropped_by_every_survivor`\n(5 peers over the wire): kills the joiner after it has advanced 0, 3 and\n40 frames past its first `Running` poll and asserts that every survivor\nemits `PeerDropped`, stays `Running`, advances more than 100 frames past\nthe kill, and raises no `DesyncDetected`. On `main` it fails at the\n0-frame kill: A ends in `Synchronizing`.\n- `a_cut_in_the_reactivation_floor_window_freezes_through_the_floor`\n(sync-layer unit test): checks the window bounds, the floor input inside\nand outside the window, that the seeded `F - 1` entry equals the floor\nvalue, the rejection of a cut at `f0`, the all-or-nothing rejection when\nanother handle's cut is missing, and the freeze at `F - 1` with the\nfloor value.\n- The three D14 tests above fail on `main`, where the survivors end in\n`Synchronizing`.\n\nValidation:\n\n- `cargo nextest run`: 3544 passed. With\n`tokio,json,hot-join,violation-census`: 3924 passed.\n- `cargo test --doc --features tokio,json,hot-join`: 169 passed.\n- `cargo clippy --workspace --all-targets -D warnings` with\n`tokio,json`, `tokio,json,hot-join`, and\n`tokio,json,hot-join,violation-census,trace-validation`: clean.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\ntokio,json,hot-join`: clean.\n- `agent-preflight.py --full --auto-fix`: passed, including\n`model-impact-affected`.\n\n## Checklist\n\n- [x] Red test first; full tier run locally\n- [x] CHANGELOG: new Fixed entry, which names #968 as still open. Two\ntooling entries in Changed (rumdl/lychee, cargo-spellcheck) are merged\ninto one, so `[Unreleased]` stays at 24\n- [x] No new violation sites; no mapped verification symbol changed\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T12:05:49Z",
          "tree_id": "14d06489cfdd0d0edb414f74b8202e1d423f04ae",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5479793b7c4632d23c42dc4137682546f3a70c20"
        },
        "date": 1797077892973,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 6",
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 74,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 100,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 201,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 166,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 250,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 12",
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
            "value": 115,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 128,
            "range": "± 0",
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
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 272,
            "range": "± 2",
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
            "value": 353,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 489,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 227,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 314,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 475,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 583,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 88,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 118,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 380,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 578,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 851,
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
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 679,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 660,
            "range": "± 19",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 90,
            "range": "± 4",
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
            "value": 31442,
            "range": "± 164",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 144958,
            "range": "± 711",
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
          "id": "4337c97c6622ea164aaf0eed484ffa73206a4ba5",
          "message": "fix(hot-join): never ack a reactivation whose activation window cannot be queued (#953) (#970)\n\n## Description\n\nCloses #969 (bug-hunt #953, finding 3).\n\n**Defect.** A survivor that advanced under the pause cap before its link\nto the joiner came up owes the joiner its inputs from the activation\nframe `F`. When that window did not fit the endpoint's pending-output\ncapacity, `backfill_joiner_pending_inputs` skipped it and returned\nnothing. That happens with a valid `pending_output_limit` below the\nprediction window. The survivor reopened and acked anyway, so the\ncoordinator committed while the joiner could never receive this\nsurvivor's inputs from `F`. The whole mesh stopped confirming at `F - 1`\nfor good. Ordinary traffic kept every link alive, so nothing timed out.\n\nThe joiner's late-sync backfill had the same hole: after a failed\nbackfill it marked the survivor done, with the same wedge.\n\n**Fix** (`src/sessions/p2p_session/hot_join.rs`):\n\n1. The backfill is split into a read-only `plan_joiner_backfill` and an\n`apply_joiner_backfill`. `backfill_joiner_pending_inputs` now returns a\n`#[must_use]` bool: `true` when the window is queued, already covered,\nor empty.\n2. **Survivor reopen.** The survivor plans the backfill after the\nactivation-frame sanity check and before it mutates the slot. If the\nwindow cannot be queued, it refuses the attempt: no reopen and no ack. A\n`backfill_refused` latch on `PendingReactivation` keeps later polls from\nretrying. The re-ack loop and the duplicate-directive re-ack only run\nfor reopened attempts, so a refused attempt never acks. Without that ack\nthe serve can't commit, and it aborts on its own timeout. A pre-reopen\nabort keeps the slot in its reserved shape. The plan is applied after\nthe reopen, where the old call was, so the flush still carries the\nreopened slot's status.\n3. **Joiner late-sync.** A running joiner that cannot backfill a late\nsurvivor halts and tears down, the same way as the committed joiner's\nbaseline-violation fail-close. Every survivor then times it out and\ncertifies the drop, which #967 made possible. The exception is #968's\nshape.\n4. **2-peer host** (review round 1). A 2-peer host may run with input\ndelay `d`, so it owes the joiner `[F, F + d]`. It now plans that window\nbefore reactivating the slot. If the window cannot be queued, the host\nends the join the way it ends a split join: it aborts the serve, sends\nthe applied joiner a Goodbye so it reports `Disconnected`, and re-arms\nthe slot.\n5. **Defensive commit-time reopen.** Its behavior is unchanged, and a\ncomment records why: it only runs in the documented commit-after-prune\ncorner, where refusing would add a second divergence.\n6. The `ProtocolConfig::pending_output_limit` docs now explain the\ninteraction: with hot-join, keep the limit above the prediction window\nplus the input delay.\n\n**Known limitation, unchanged in kind.** With a limit below the window,\na join through a survivor that ran ahead can't succeed. The attempt\naborts instead of wedging. If the joiner keeps retrying, each retry hits\nthe same wall, and the coordinator pauses for every serve.\n\n## Type of Change\n\n- [x] Bug fix (non-breaking change that fixes an issue)\n\n## Testing\n\n- `npeer_backfill_capacity_failure_must_not_ack` (3-peer mesh,\n`pending_output_limit = 6`). The joiner's `SyncReply`s to B are held\nwhile B advances 8 frames under the cap, then the handshake heals. The\ntest asserts B never reopens or acks while it latches the refusal, the\njoiner never reaches `Running`, and A never emits `PeerJoined`. Once the\njoiner gives up, A and B confirm more than 60 frames past `F` with no\ndesync. It is red with the old ack-anyway behavior: \"B reopened (and\nacked) an attempt ... whose window it cannot queue\". On `main` the probe\nshowed the joiner `Running` within one round and A pinned at `S` for 900\nrounds.\n- `npeer_backfill_within_capacity_acks_and_the_join_confirms`: the\npositive control, the same staging with a limit of 32. B never refuses,\nthe join commits, all three confirm past `F + 20`, and A, B and the\njoiner byte-agree on `[F, F + 20]`.\n-\n`npeer_joiner_late_backfill_capacity_failure_tears_down_and_the_mesh_drops_it`\n(joiner limit 6). B's `SyncReply`s to the joiner are held through the\ncommit while the joiner advances 12 frames. The test asserts the joiner\ntears down and emits `Disconnected` for its coordinator. Both survivors\nemit `PeerDropped`, stay `Running`, confirm past `F + 20`, raise no\ndesync, and byte-agree. It is red without the teardown, where the mesh\nsits at `F - 1` forever.\n- `two_peer_host_window_beyond_the_output_limit_ends_the_join`\n(`tests/sessions/hot_join.rs`; the host runs at delay 4 with a limit of\n4). It asserts that no `PeerJoined` fires, the joiner reports\n`Disconnected`, and the host runs on solo. It is red on round 0, where\nthe host committed and both peers sat `Running` at `F - 1`.\n- The late-backfill test also asserts that the torn-down joiner halts\n(`Synchronizing`) and that `advance_frame` errs. The refusal test's tail\nasserts that B concludes the attempt and keeps the slot reserved and\nfrozen.\n- The staged reopen unit test now covers the refusal (latched, never\nreopened, with the new violation). It still covers the reactivate\nfailure by truncating only the slot's ring.\n- The backfill unit test asserts `false` for each failure branch.\n\nValidation:\n\n- `cargo nextest run`: 3544 passed. With\n`tokio,json,hot-join,violation-census`: 3928 passed.\n- `cargo test --doc --features tokio,json,hot-join`: 169 passed.\n- Clippy with `-D warnings` on 3 feature sets: clean.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc`: clean.\n- `agent-preflight.py --full --auto-fix`: passed.\n- Violation baseline regenerated: 3 new sites and 1 reworded capacity\nmessage.\n\n## Checklist\n\n- [x] Red tests; full tier run locally\n- [x] CHANGELOG: folded into the existing N-peer hot-join wedge entry\n(#964), since `[Unreleased]` is at its 24-entry budget. 268 characters.\n- [x] PLAN.md: #968 is the open queue item\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T13:02:54Z",
          "tree_id": "0158eac915efab96ffda34bfc82cb6293d01eaa5",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4337c97c6622ea164aaf0eed484ffa73206a4ba5"
        },
        "date": 1797081320933,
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
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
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
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 165,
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
            "value": 61,
            "range": "± 0",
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
            "range": "± 1",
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
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 182,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 361,
            "range": "± 5",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 130,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 257,
            "range": "± 2",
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
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 507,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 230,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 318,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 457,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 579,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 119,
            "range": "± 1",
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
            "value": 603,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 868,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 39,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 693,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 658,
            "range": "± 33",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 90,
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
            "value": 31781,
            "range": "± 309",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 147266,
            "range": "± 471",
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
          "id": "63a3284072425075dcbba6fe7bf0857dd0a3a9a1",
          "message": "fix(hot-join): certify a dead joiner's drop from a snapshot at the freeze frame (#968) (#971)\n\n## Summary\n\nFixes the last open case of #964. The joiner of an N-peer hot-join dies\nright after the commit, before its input at the activation frame `F`\nspreads, and the serve's snapshot frame `S` equals the slot's freeze\nframe `f0`. The survivors must certify the slot's drop at `F - 1`.\n\nWhen the mesh is idle between a drop and the rejoin serve, `S == f0`, so\nthe reactivation floor's window `(f0, F)` is empty. Three things failed\nin that shape:\n\n- The inventory receipt reported nothing for the slot, so every\ninventory was discarded for `MissingHistory`.\n- The freeze at cut `F - 1` had no retained input to freeze with.\n- A certified cut re-simulates frame `cut` itself, and the floor failed\nclosed at frame `f0`, the slot's last live frame.\n\nBoth survivors timed out in Inventory and failed closed to\n`Synchronizing`.\n\nCloses #968.\n\n## Fix\n\n`ReactivationFloor` now records how frame `frozen_bound` was presented,\nbut only when the window is empty (`frozen_bound == F - 1`). It serves\nexactly that presentation for that frame.\n\n- **What is recorded.** If an earlier floor served the frame (a drop cut\ninside an earlier window, #964), its presentation is kept. Otherwise the\nframe was the slot's last live frame, which every survivor simulated\nwith the agreed frozen value as a real, `Confirmed` input. With no\ncaptured value, the frame stays unservable.\n- **One helper for all readers.**\n`ReactivationFloor::presentation(frame)` covers both the window and the\nbound. `synchronized_inputs`, `confirmed_inputs`,\n`reactivation_floor_input` (the drop's freeze fallback), the receipt\n(through the new `reactivation_floor_last_served`, which replaces\n`reactivation_floor_window`) and the rollback clamp\n`oldest_servable_input_frame` all use it.\n- **Frame stamps.** `confirmed_inputs` stamps a live bound with its\nframe, as the queue does, and a frozen one with `Frame::NULL`, as the\nfrozen branch does.\n- **What stays the same.** Frames below `f0` still fail closed. A\nnon-empty window records no bound, so #964's path is unchanged.\n\nThe joiner needs no change: at `f0 == S` it arms no floor and serves\nframe `S` from its seeded ring as `Confirmed`, which matches the\nsurvivors.\n\n## Tests\n\n- `npeer_idle_boundary_joiner_death_survivors_certify_the_drop`\n(`src/sessions/p2p_session/tests.rs`). It stages the idle boundary `S ==\nf0`, kills the joiner right after `Running`, and asserts:\n- both survivors emit `PeerDropped`, stay `Running` and confirm past\nwhat they held;\n  - neither raises `DesyncDetected`;\n- both freeze at the same cut `F - 1`, and A and B agree byte for byte;\n- each survivor's state@`F` after the drop's re-simulation of frame `f0`\nequals its first simulation. The shadows fold the disconnect bit into\nthe state, so this checks input and status.\n\nIt is red on `main` (\"survivor A must certify the dead slot's drop\"). It\nalso fails if the recorded status is mutated to `Disconnected`\n(\"re-simulating frame f0 reproduces its first simulation on A\").\n-\n`an_empty_reactivation_window_serves_its_bound_frame_as_first_presented`\nchecks the sync layer for this shape:\n  - `synchronized_inputs` and `confirmed_inputs` at `f0`;\n  - frames below `f0` still fail closed;\n  - the rollback clamp is not raised to `F`;\n  - the freeze at the bound cut.\n-\n`an_empty_reactivation_window_inherits_or_withholds_its_bound_presentation`\ncovers an earlier floor's `Disconnected` presentation carried over, and\na slot with no captured value staying unservable.\n- The idle-boundary staging moved into `stage_idle_boundary_join`,\nshared with\n`npeer_real_joiner_bridge_agrees_at_freeze_frame_equal_snapshot_frame_boundary`,\nwhich is otherwise unchanged.\n\n## Verification\n\n- `cargo nextest run`:\n  - with `tokio,json,hot-join,violation-census`: 3931 passed;\n  - with default features: 3544 passed.\n- Clippy with `-D warnings` on three feature sets.\n- Rustdoc with `-D warnings`; doc tests: 169 passed.\n- The violation-site baseline is unchanged (312).\n- `agent-preflight.py --full`.\n\n## Review\n\nThe fresh-context review found no Critical or Major issues. Its Minor\nfindings:\n\n- **Fixed:** stale \"frames at or below `f0` fail closed\" docs; the\ninherited-presentation branch is now documented as defense in depth,\nsince survivors reject a reopen at or below a committed activation\nframe; the `Confirmed` comment now notes that a survivor which predicted\nframe `f0` correctly ran it as `Predicted`, which differs only in a\nstatus the peers need not agree on; a line was reflowed; CHANGELOG\nwording.\n- **Recorded, not changed (pre-existing):**\n`oldest_servable_input_frame` lowers a floored queue's contribution\nunconditionally, even once the live ring has discarded frames neither it\nnor the floor can serve. The maximum over the other live queues hides\nthis in practice. A guard on `range.first <= activation_frame` would\nmake it exact.\n- **Noted:** within this fixture's horizon the \"no `DesyncDetected`\"\nassertion is likely vacuous (interval 60). The state@`F` and A/B byte\ncomparisons are the real checks.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T13:45:49Z",
          "tree_id": "9d20ff5d9e0facb7f8b904acda12352fce509f7c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/63a3284072425075dcbba6fe7bf0857dd0a3a9a1"
        },
        "date": 1797083943545,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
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
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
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
            "value": 36,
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
            "value": 187,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 269,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 348,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 528,
            "range": "± 10",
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
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 190,
            "range": "± 5",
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
            "value": 305,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 388,
            "range": "± 6",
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
            "value": 573,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 770,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 319,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 440,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 618,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 790,
            "range": "± 9",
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
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 455,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 722,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1028,
            "range": "± 65",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 868,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 799,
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 111,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41569,
            "range": "± 156",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190029,
            "range": "± 867",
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
          "id": "07ca04807586b728548d78d7a55cc881d3e601d0",
          "message": "test(hot-join): catch the mutants the recent hot-join merges left on main (#973)\n\n## Summary\n\nAfter #962, #967, #970 and #971 merged, CI's diff-scoped mutation\ntesting on `main` (`CI - Mutation Testing`, runs only on push) reported\nmutants that no test caught. #967's two were in code #971 has since\nreplaced. This PR catches the three still live, plus one more found in\nreview, and removes one equivalent mutant.\n\n| Mutant | From | Now caught by |\n| --- | --- | --- |\n| `src/sync_layer/mod.rs:305` `<` → `<=` in\n`ReactivationFloor::presentation` | #971 | Both floor unit tests assert\n`reactivation_floor_input(slot, F) == None`: `F` belongs to the reopened\nring, not the floor. |\n| `hot_join.rs` `delete !` in `clear: !oldest_pending.is_null()`\n(`plan_joiner_backfill`) | #970 | New\n`joiner_backfill_replaces_organic_output_that_starts_after_f`, which\ncovers the gap case: the joiner endpoint already holds organic output\nstarting after `F`. The queue must restart at `F` and hold exactly the\nwindow. |\n| `hot_join.rs` `>` → `>=` in `needed > capacity` (found by review) |\n#970 | The same test sets the session's `pending_output_limit` to the\nwindow size. That pins the exact-fit boundary and the whole-limit\ncapacity used when clearing. |\n| `hot_join.rs` `fail_closed_on_abandoned_joiners` → `()` | #962, #970 |\n`SplitScenario` records whether the host itself reported the fail-close,\nand how many serves it opened.\n`two_peer_serve_abort_after_apply_fails_closed` asserts one serve and\nthe host's fail-close. Before, it asserted only that something tore\ndown, and with the function gone a much later, unrelated teardown\nsatisfied it (127 diverged frames instead of 25).\n`two_peer_lost_snapshot_acks_still_complete_the_join` asserts a\ncommitted join is never failed closed. |\n\n**Production change, no behavior change:** `plan_joiner_backfill`'s\nceiling is now an `Option<Frame>` minimum. `Frame::NULL` sorts below\nevery frame, so a local queue with nothing recorded still makes the\nwindow \"covered\". This removes a match arm whose guard mutation\n(`!frame.is_null()` → `true`) was equivalent.\n\nNo CHANGELOG entry: nothing a user can observe changes.\n\n## Verification\n\n- `cargo mutants --file src/sync_layer/mod.rs --file\nsrc/sessions/p2p_session/hot_join.rs`, run over every mutant in\n`presentation`, `plan_joiner_backfill`, `apply_joiner_backfill` and\n`fail_closed_on_abandoned_joiners`: 31 mutants, 22 caught, 9 unviable\n(whole-body replacements that don't compile), 0 missed.\n- `cargo nextest run`:\n  - with `tokio,json,hot-join,violation-census`: 3932 passed;\n  - with default features: 3544 passed.\n- Clippy with `-D warnings` on three feature sets.\n- Rustdoc with `-D warnings`; doc tests: 169 passed.\n- The violation-site baseline is unchanged (312).\n- `agent-preflight.py --full`.\n\n## Review\n\nThe fresh-context review found no Critical or Major issues. Its Minor\nfindings are applied: the exact-fit mutant, the equivalent guard mutant,\nand a serve-count check so that only the abandoned-joiner path can\nsatisfy the fail-close assertion. Its low-confidence suggestion of a\nbehavior-level `freeze_players_at_cuts` check at `F` is not included;\nthe floor-level assertion already catches the mutant.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-12T23:44:04Z",
          "tree_id": "6953c967d4648dee7f1d0396f203909b3c09b56c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/07ca04807586b728548d78d7a55cc881d3e601d0"
        },
        "date": 1797119810836,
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
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 95,
            "range": "± 2",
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
            "value": 20,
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
            "value": 48,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 102,
            "range": "± 1",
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
            "value": 66,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 75,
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
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 118,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 174,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 157,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 206,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 326,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 120,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 144,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 188,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 237,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 371,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 446,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 216,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 277,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 418,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 534,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 100,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 493,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 827,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1247,
            "range": "± 8",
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
            "value": 2,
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
            "value": 580,
            "range": "± 18",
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
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 81,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 253,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28823,
            "range": "± 282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 130862,
            "range": "± 1417",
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
          "id": "4b5524bac3fba3ade5992536e493962e29dc6ef5",
          "message": "chore(ci): bump the github-actions-all group across 1 directory with 4 updates (#952)\n\nBumps the github-actions-all group with 4 updates in the / directory:\n[actions/setup-python](https://github.com/actions/setup-python),\n[dtolnay/rust-toolchain](https://github.com/dtolnay/rust-toolchain),\n[obi1kenobi/cargo-semver-checks-action](https://github.com/obi1kenobi/cargo-semver-checks-action)\nand [taiki-e/install-action](https://github.com/taiki-e/install-action).\n\nUpdates `actions/setup-python` from 7.0.0 to 7.1.0\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/actions/setup-python/releases\">actions/setup-python's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v7.1.0</h2>\n<h2>What's Changed</h2>\n<h3>Enhancements</h3>\n<ul>\n<li>Add <code>mirror</code> and <code>mirror-token</code> inputs for\ncustom Python distribution sources by <a\nhref=\"https://github.com/luhenry\"><code>@​luhenry</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1302\">actions/setup-python#1302</a></li>\n<li>Improve error message clarity by <a\nhref=\"https://github.com/v-lmvysakh\"><code>@​v-lmvysakh</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1351\">actions/setup-python#1351</a></li>\n</ul>\n<h3>Dependency Upgrade</h3>\n<ul>\n<li>Upgrade browserslist from 4.28.2 to 4.28.9 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1353\">actions/setup-python#1353</a></li>\n<li>Upgrade <code>@​typescript-eslint/parser</code> from 8.62.0 to\n8.70.0 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1343\">actions/setup-python#1343</a></li>\n<li>Upgrade eslint-plugin-jest from 29.15.2 to 29.16.6 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1342\">actions/setup-python#1342</a></li>\n<li>Upgrade <code>@​vercel/ncc</code> from 0.44.0 to 0.45.0 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1357\">actions/setup-python#1357</a></li>\n<li>Upgrade <code>@​types/semver</code> from 7.7.1 to 7.8.0 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1359\">actions/setup-python#1359</a></li>\n<li>Upgrade undici from 6.28.0 to 6.29.0 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1364\">actions/setup-python#1364</a></li>\n<li>Upgrade ts-jest from 29.4.11 to 29.4.14 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1361\">actions/setup-python#1361</a></li>\n<li>Upgrade brace-expansion from 5.0.9 to 5.0.12 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1365\">actions/setup-python#1365</a></li>\n<li>Upgrade prettier from 3.8.4 to 3.9.9 and package.json from 7.0.0 to\n7.1.0 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1363\">actions/setup-python#1363</a></li>\n<li>Upgrade <code>@​typescript-eslint/eslint-plugin</code> from 8.62.0\nto 8.71.1 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1369\">actions/setup-python#1369</a></li>\n<li>Upgrade actions/checkout from 7.0.0 to 7.0.1 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a> in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1345\">actions/setup-python#1345</a></li>\n<li>Upgrade cache to 6.3.0 by <a\nhref=\"https://github.com/v-HarithaVattikuti\"><code>@​v-HarithaVattikuti</code></a>\nin <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1370\">actions/setup-python#1370</a></li>\n<li>Resolve Basic Validation audit failures by <a\nhref=\"https://github.com/v-HarithaVattikuti\"><code>@​v-HarithaVattikuti</code></a>\nin <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1347\">actions/setup-python#1347</a></li>\n<li>Resolve npm audit failures by <a\nhref=\"https://github.com/v-HarithaVattikuti\"><code>@​v-HarithaVattikuti</code></a>\nin <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1350\">actions/setup-python#1350</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a href=\"https://github.com/luhenry\"><code>@​luhenry</code></a> made\ntheir first contribution in <a\nhref=\"https://redirect.github.com/actions/setup-python/pull/1302\">actions/setup-python#1302</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/actions/setup-python/compare/v7.0.0...v7.1.0\">https://github.com/actions/setup-python/compare/v7.0.0...v7.1.0</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li>See full diff in <a\nhref=\"https://github.com/actions/setup-python/compare/v7...v7.1.0\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `dtolnay/rust-toolchain` from\n683b588c487a69d01f6c6ddf40f036ff682cc2c8 to\nd915a31d3cb64096b97269d1c7dd6373c82e7d31\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/dtolnay/rust-toolchain/commit/d915a31d3cb64096b97269d1c7dd6373c82e7d31\"><code>d915a31</code></a>\nAdd 1.100.1 patch release</li>\n<li><a\nhref=\"https://github.com/dtolnay/rust-toolchain/commit/df2a88e9fe4098bad09cb42c3dec7187f15861fc\"><code>df2a88e</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/dtolnay/rust-toolchain/issues/190\">#190</a>\nfrom dtolnay/nonhost</li>\n<li><a\nhref=\"https://github.com/dtolnay/rust-toolchain/commit/245fd7ab067fa10d00f4c3c5fb238e6ec0874e77\"><code>245fd7a</code></a>\nDelete test of non-host toolchain on Windows</li>\n<li>See full diff in <a\nhref=\"https://github.com/dtolnay/rust-toolchain/compare/683b588c487a69d01f6c6ddf40f036ff682cc2c8...d915a31d3cb64096b97269d1c7dd6373c82e7d31\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `obi1kenobi/cargo-semver-checks-action` from 2.9 to 2.10\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/releases\">obi1kenobi/cargo-semver-checks-action's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v2.10</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>Fix flaky cache-based test. Remove nightly from test matrix. by <a\nhref=\"https://github.com/obi1kenobi\"><code>@​obi1kenobi</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/130\">obi1kenobi/cargo-semver-checks-action#130</a></li>\n<li>Create a GitHub release entry as part of publishing new versions. by\n<a href=\"https://github.com/obi1kenobi\"><code>@​obi1kenobi</code></a> in\n<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/129\">obi1kenobi/cargo-semver-checks-action#129</a></li>\n<li>Bump actions/cache from 5 to 6 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a>[bot]\nin <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/127\">obi1kenobi/cargo-semver-checks-action#127</a></li>\n<li>Bump actions/checkout from 6 to 7 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a>[bot]\nin <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/126\">obi1kenobi/cargo-semver-checks-action#126</a></li>\n<li>Bump actions/setup-node from 6 to 7 by <a\nhref=\"https://github.com/dependabot\"><code>@​dependabot</code></a>[bot]\nin <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/133\">obi1kenobi/cargo-semver-checks-action#133</a></li>\n<li>Indicate that <code>features</code> is comma-separated by <a\nhref=\"https://github.com/djmitche\"><code>@​djmitche</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/135\">obi1kenobi/cargo-semver-checks-action#135</a></li>\n<li>Remove settings.yml to reduce security blast radius. by <a\nhref=\"https://github.com/obi1kenobi\"><code>@​obi1kenobi</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/134\">obi1kenobi/cargo-semver-checks-action#134</a></li>\n<li>Add semver-checks' version input by <a\nhref=\"https://github.com/titouanj\"><code>@​titouanj</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/137\">obi1kenobi/cargo-semver-checks-action#137</a></li>\n<li>Use native <code>cargo-semver-checks</code> binaries on ARM64\nrunners. by <a\nhref=\"https://github.com/obi1kenobi\"><code>@​obi1kenobi</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/138\">obi1kenobi/cargo-semver-checks-action#138</a></li>\n<li>Bump version to 2.10.0. by <a\nhref=\"https://github.com/obi1kenobi\"><code>@​obi1kenobi</code></a> in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/139\">obi1kenobi/cargo-semver-checks-action#139</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a href=\"https://github.com/djmitche\"><code>@​djmitche</code></a>\nmade their first contribution in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/135\">obi1kenobi/cargo-semver-checks-action#135</a></li>\n<li><a href=\"https://github.com/titouanj\"><code>@​titouanj</code></a>\nmade their first contribution in <a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/pull/137\">obi1kenobi/cargo-semver-checks-action#137</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/compare/v2.9...v2.10\">https://github.com/obi1kenobi/cargo-semver-checks-action/compare/v2.9...v2.10</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/ca1782ea2c032f531b2c3fc696c447fa4962536d\"><code>ca1782e</code></a>\nBump version to 2.10.0. (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/139\">#139</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/31fed9bf8b0ea1538d92bd4ba8c9b0679e3929d2\"><code>31fed9b</code></a>\nUse native <code>cargo-semver-checks</code> binaries on ARM64 runners.\n(<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/138\">#138</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/1d489daf1b1fb58adf120d6fc1a2e3111a75bb79\"><code>1d489da</code></a>\nAdd semver-checks' version input (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/137\">#137</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/996e23c102e6c7d5b64fe6cd50ad605e50eae408\"><code>996e23c</code></a>\nRemove settings.yml to reduce security blast radius. (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/134\">#134</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/d0d2ead47af8cdbff29c1391d1037e8535d994a4\"><code>d0d2ead</code></a>\nIndicate that <code>features</code> is comma-separated (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/135\">#135</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/eac29787462b0f1957d618a21f458305db73b36c\"><code>eac2978</code></a>\nBump actions/setup-node from 6 to 7 (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/133\">#133</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/73a21aa32de62e23edb8ef5c9767884d6fd511a6\"><code>73a21aa</code></a>\nBump actions/checkout from 6 to 7 (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/126\">#126</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/d86ef43dc5c0a4bdb803f0e3091a974c38e68274\"><code>d86ef43</code></a>\nBump actions/cache from 5 to 6 (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/127\">#127</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/8630fa9be643ea4edba97e6d5d3c1b797a2379b8\"><code>8630fa9</code></a>\nCreate a GitHub release entry as part of publishing new versions. (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/129\">#129</a>)</li>\n<li><a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/commit/032b89f1e3e8e713a41fbb99a3090a04ea91d1d9\"><code>032b89f</code></a>\nFix flaky cache-based test. Remove nightly from test matrix. (<a\nhref=\"https://redirect.github.com/obi1kenobi/cargo-semver-checks-action/issues/130\">#130</a>)</li>\n<li>See full diff in <a\nhref=\"https://github.com/obi1kenobi/cargo-semver-checks-action/compare/6b69fcf40e9b5fb17adeb57e4b6ecd020649a239...ca1782ea2c032f531b2c3fc696c447fa4962536d\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `taiki-e/install-action` from 2.90.11 to 2.90.18\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/taiki-e/install-action/releases\">taiki-e/install-action's\nreleases</a>.</em></p>\n<blockquote>\n<h2>2.90.18</h2>\n<ul>\n<li>\n<p>Update <code>kingfisher@latest</code> to 2.22.0.</p>\n</li>\n<li>\n<p>Update <code>dprint@latest</code> to 0.66.3.</p>\n</li>\n</ul>\n<h2>2.90.17</h2>\n<ul>\n<li>\n<p>Update <code>prek@latest</code> to 0.6.1.</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.5.</p>\n</li>\n<li>\n<p>Update <code>martin@latest</code> to 2.1.0.</p>\n</li>\n<li>\n<p>Update <code>kingfisher@latest</code> to 2.21.0.</p>\n</li>\n<li>\n<p>Update <code>kache@latest</code> to 2.5.1.</p>\n</li>\n<li>\n<p>Update <code>dprint@latest</code> to 0.66.2.</p>\n</li>\n<li>\n<p>Update <code>cargo-vet@latest</code> to 0.10.4.</p>\n</li>\n<li>\n<p>Update <code>cargo-tarpaulin@latest</code> to 0.38.1.</p>\n</li>\n<li>\n<p>Update <code>cargo-llvm-cov@latest</code> to 0.9.4.</p>\n</li>\n</ul>\n<h2>2.90.16</h2>\n<ul>\n<li>Update <code>cargo-crap@latest</code> to 0.11.0.</li>\n</ul>\n<h2>2.90.15</h2>\n<ul>\n<li>\n<p>Update <code>uv@latest</code> to 0.13.13.</p>\n</li>\n<li>\n<p>Update <code>sccache@latest</code> to 0.21.0.</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.3.</p>\n</li>\n<li>\n<p>Update <code>iai-callgrind-runner@latest</code> to 0.16.2.</p>\n</li>\n<li>\n<p>Update <code>wasmtime@latest</code> to 51.0.1.</p>\n</li>\n</ul>\n<h2>2.90.14</h2>\n<ul>\n<li>\n<p>Update <code>tombi@latest</code> to 1.11.4.</p>\n</li>\n<li>\n<p>Update <code>shellcheck@latest</code> to 0.12.0.</p>\n</li>\n<li>\n<p>Update <code>release-plz@latest</code> to 0.5.0.</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.2.</p>\n</li>\n<li>\n<p>Update <code>kache@latest</code> to 2.5.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-minimal-versions@latest</code> to 0.1.40.</p>\n</li>\n</ul>\n<!-- raw HTML omitted -->\n</blockquote>\n<p>... (truncated)</p>\n</details>\n<details>\n<summary>Changelog</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md\">taiki-e/install-action's\nchangelog</a>.</em></p>\n<blockquote>\n<h1>Changelog</h1>\n<p>All notable changes to this project will be documented in this\nfile.</p>\n<p>This project adheres to <a href=\"https://semver.org\">Semantic\nVersioning</a>.</p>\n<!-- raw HTML omitted -->\n<h2>[Unreleased]</h2>\n<h2>[2.91.1] - 2026-12-12</h2>\n<ul>\n<li>\n<p>Update <code>uv@latest</code> to 0.13.14.</p>\n</li>\n<li>\n<p>Update <code>mdbook-d2@latest</code> to 0.3.11.</p>\n</li>\n</ul>\n<h2>[2.91.0] - 2026-12-11</h2>\n<ul>\n<li>\n<p>Fix an issue where the <code>oxfmt</code> version was referenced with\nthe <code>oxlint</code> version instead of the <code>oxfmt</code>\nversion. (<a\nhref=\"https://redirect.github.com/taiki-e/install-action/pull/2081\">#2081</a>,\nthanks <a\nhref=\"https://github.com/rami3l\"><code>@​rami3l</code></a>)</p>\n</li>\n<li>\n<p>Update <code>oxfmt@latest</code> to 0.82.0.</p>\n</li>\n<li>\n<p>Update <code>tombi@latest</code> to 1.12.0.</p>\n</li>\n<li>\n<p>Update <code>rclone@latest</code> to 1.76.1.</p>\n</li>\n<li>\n<p>Update <code>protoc@latest</code> to 3.37.0.</p>\n</li>\n<li>\n<p>Update <code>d2@latest</code> to 0.11.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-hack@latest</code> to 0.6.48.</p>\n</li>\n</ul>\n<h2>[2.90.19] - 2026-12-10</h2>\n<ul>\n<li>\n<p>Work around <a\nhref=\"https://redirect.github.com/actions/runner-images/issues/15504\">GitHub\nActions runner issue that <code>unzip</code> command sometimes\nunavailable</a> by using <code>7z</code>. (<a\nhref=\"https://redirect.github.com/taiki-e/install-action/pull/2080\">#2080</a>)</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.6.</p>\n</li>\n</ul>\n<h2>[2.90.18] - 2026-12-09</h2>\n<ul>\n<li>\n<p>Update <code>kingfisher@latest</code> to 2.22.0.</p>\n</li>\n<li>\n<p>Update <code>dprint@latest</code> to 0.66.3.</p>\n</li>\n</ul>\n<h2>[2.90.17] - 2026-12-08</h2>\n<ul>\n<li>Update <code>prek@latest</code> to 0.6.1.</li>\n</ul>\n<!-- raw HTML omitted -->\n</blockquote>\n<p>... (truncated)</p>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/ddbdb3c12fbe943b2930a6348dda5ca57d70454f\"><code>ddbdb3c</code></a>\nRelease 2.90.18</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/e76abbddd7a807fe1236a4548abc1d6073accb98\"><code>e76abbd</code></a>\nUpdate tombi manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/fb34edb2c0f9e536054a929db6c27416be2c65d1\"><code>fb34edb</code></a>\nUpdate protoc manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/85e28cc2fae0eacf8afc5369b280f1e8c37ab9ce\"><code>85e28cc</code></a>\nUpdate mise manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/f38daf70dff3d7c15e41dad80265055abc637145\"><code>f38daf7</code></a>\nUpdate <code>kingfisher@latest</code> to 2.22.0</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/2b83c4fff5700b7ac217ce93f2a89bd9581cfac0\"><code>2b83c4f</code></a>\nUpdate <code>dprint@latest</code> to 0.66.3</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/3f623b1272fed247d4dd5a07c2f9c32ecfc51014\"><code>3f623b1</code></a>\nUpdate d2 manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/b854c61811ac7264c57d0da2e12ae62dd81cefcf\"><code>b854c61</code></a>\nUpdate cargo-hack manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/9f78f439ff4ba5688fff80825994fe9316579347\"><code>9f78f43</code></a>\nRelease 2.90.17</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/f87d0bf164f2f3ed1ed979c1bf0306ed541e1891\"><code>f87d0bf</code></a>\nUpdate <code>prek@latest</code> to 0.6.1</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/taiki-e/install-action/compare/073e1fd0bc889c9aee68dbaaa927cde1b5653a83...ddbdb3c12fbe943b2930a6348dda5ca57d70454f\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-13T00:35:23Z",
          "tree_id": "70e9ebd1fb64a03195a8be65a715a3aa54f908f1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4b5524bac3fba3ade5992536e493962e29dc6ef5"
        },
        "date": 1797122898671,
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
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 27,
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
            "value": 74,
            "range": "± 6",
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
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 133,
            "range": "± 0",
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
            "value": 166,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 242,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 383,
            "range": "± 9",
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
            "value": 101,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 129,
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
            "value": 203,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 272,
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
            "value": 350,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 504,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 244,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 321,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 481,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 601,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 88,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 118,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 381,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 592,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 850,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 32,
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
            "value": 687,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 658,
            "range": "± 11",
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 90,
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
            "value": 31130,
            "range": "± 102",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 144788,
            "range": "± 506",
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
          "id": "3271c193b9fc49038ac62ff48a08d085e4f42235",
          "message": "fix(rng): mix OS randomness into the protocol RNG seed (#911) (#978)\n\n## Description\n\n**Goal:** without `protocol_rng_seed`, two browser pages that start in\nthe same millisecond must not draw the same protocol RNG seed, and so\nmust not share connection IDs and handshake nonces (#911).\n\n**Cause:** on `wasm32-unknown-unknown` every seed source except the\nmillisecond wall clock is constant across page loads: no process ID,\nthread 1, the same static counter address, draw 0, and about zero\nelapsed time.\n\n**Fix:**\n- The seed hashes 64 bits of OS randomness (`getrandom::u64()`) with the\nexisting clock and identity sources, on every target.\n- On `wasm32-unknown-unknown` getrandom uses its `wasm_js` backend\n(`crypto.getRandomValues`). `web-time` already links `wasm-bindgen` and\n`js-sys` there unconditionally, which getrandom's README names as the\ncase where a library may enable `wasm_js`.\n- If the OS source fails, the seed falls back to the clock sources\n(`os_entropy: None`), so there is no new panic or error path.\n- `seed_from_clock(ClockSample)` splits the clock sample from the\nprocess sources, so tests can pin the clock. A doc-hidden `test-probes`\nhook, `rng::diagnostic_seed_from_pinned_clock`, lets the browser lane\ncheck the same property.\n\n**Dependency cost, measured:**\n- Native targets add `getrandom` 0.4.3 and `cfg-if`. `libc` already\ncomes through `parking_lot_core`, and Windows links `ProcessPrng`\ndirectly.\n- getrandom's MSRV is 1.85, at or below ours (1.86). It was already in\n`Cargo.lock` as a dev dependency.\n- The lockfile diff adds the crate edge plus getrandom's already-locked\noptional `js-sys`/`wasm-bindgen` edges.\n\n**Approval:** the operator's session prompt (2026-12-13) directs solving\nthe open production issues. The dependency decision this issue left to\nthe operator is recorded in [this\ncomment](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/911#issuecomment-7666978446).\n\n**CAP posture:** the operation is protocol identity (connection IDs and\nnonces) and is not part of the simulation. `protocol_rng_seed: Some(_)`\nstays fully deterministic.\n\n**Risks:**\n- A non-browser host on `wasm32-unknown-unknown` that has no `crypto`\nglobal. `web-time` already requires a JS host there, and a getrandom\nerror falls back to the clock seed.\n- Lockfile churn in the three other workspace locks, synced with\n`workspace_locks.py sync`.\n\n**Rollback:** revert this commit; no wire or replay format changes.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed (`python3\nscripts/verification/model-impact.py affected --base origin/main`: \"No\nmapped verification impact\")\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (`from_entropy`\nrustdoc; seed-source docs)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(folded into the unreleased #897 entry, per the unreleased-code rule)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `rng::tests::identical_clock_samples_draw_distinct_seeds` (native): 64\ndraws from one pinned clock sample must be distinct.\n- **Red** (refactor applied, fix not yet applied): `64 draws from one\nclock sample gave 1 distinct seeds`.\n- **Mutation:** with `os_entropy: None` substituted for\n`getrandom::u64().ok()`, it fails the same way.\n- `wasm-browser-smoke::tests::pinned_clock_seeds_differ_in_browser`\n(headless Chromium, `--features hot-join`, which enables `test-probes`).\n- **Red:** `16 browser seeds from one clock sample gave 1 distinct\nvalues`.\n  - **Green:** the whole browser smoke suite passes, 13/13.\n- `rng::tests::entropy_seed_changes_with_each_restart_source` now also\nrequires OS entropy alone to change the seed.\n\n**Manual testing performed:**\n\n- `cargo nextest run --lib -E 'test(/rng::tests::/)'`: 33/33.\n- `CHROMEDRIVER=/usr/bin/chromedriver\nCARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner\nWASM_BINDGEN_TEST_ONLY_WEB=1 cargo test -p wasm-browser-smoke --features\nhot-join --target wasm32-unknown-unknown --lib`: 13 passed.\n- `cargo check --lib --features hot-join --target` on each of\n{wasm32-unknown-unknown, wasm32-wasip1, wasm32-unknown-emscripten, i686,\naarch64, s390x}-linux: all OK. The `--no-default-features` wasm check\nand the smoke `--tests` check also pass.\n- Full tier:\n  - `cargo fmt --all -- --check`, `cargo c`: clean.\n  - `cargo tfull`: 3944 passed, 78 skipped.\n  - `cargo test --doc`: 160 passed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: OK.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: all passed.\n- Public API census: one new hidden `all-features` row\n(`rng::diagnostic_seed_from_pinned_clock`, `hidden-semver-surface`).\n- Not run locally: the wasip1 wasmtime probe (wasmtime is not installed\nhere; CI runs it).\n\n## Related Issues\n\nCloses #911. Relates to #897 and #903.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T06:18:12Z",
          "tree_id": "87379ba42a3612a3115b57cb65d28d26d3efe552",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3271c193b9fc49038ac62ff48a08d085e4f42235"
        },
        "date": 1797143435048,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 4",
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
            "value": 48,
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
            "value": 25,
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
            "range": "± 1",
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
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 201,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 280,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 250,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 361,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 526,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 161,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 174,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 207,
            "range": "± 1",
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
            "value": 313,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 395,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 478,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 580,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 778,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 323,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 442,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 626,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 796,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 104,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 143,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 472,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 766,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1039,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 37,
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 861,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 826,
            "range": "± 72",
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
            "value": 40,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 111,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41891,
            "range": "± 382",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 187878,
            "range": "± 1807",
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
          "id": "14c4f1dd5949fa772e71435707ed3feaef07a940",
          "message": "fix(sessions): pipeline floor rounds so survivors keep full rate after a drop (#979) (#988)\n\n## Description\n\n**Goal:** after a peer drops from a session of four or more players, the\nsurvivors keep running at the rate the mesh had before the drop (#979).\n\n**Cause:**\n- After any drop at N≥4, the session stays in the double-failure-relay\ntopology for the rest of the session: the dropped endpoint never runs\nagain and two or more remotes still run.\n- Each live slot then confirms through `min(last_frame, round_floor)`.\n- `poll` re-issued a `FloorRequest` only once per `keepalive_interval`\n(200 ms by default), so confirmation trailed past the default 8-frame\nprediction window at 60 Hz. Every survivor stalled once per round.\n\n**Fix:**\n- While an endpoint is a folded relay, a `FloorRequest` goes out every\n`floor_request_interval`, whether or not earlier ones have been\nanswered.\n- The interval is three quarters of a frame, so a once-per-frame poll\nloop issues one round per poll despite jitter. Its floor is 1 ms, so the\nrate is at most 1,000 rounds per second per relay whatever `fps` is.\n- The keepalive-interval re-issue is gone: the next frame's request\ncovers a lost request or reply.\n- A live slot's floor now trails by about one RTT plus a frame, instead\nof up to `keepalive_interval + RTT`.\n\n**Results** (frames advanced out of 600 measured ticks per survivor, 4\npeers at 60 Hz, default config; SimNet probe from the review):\n\n| RTT | `main`, after drop | round 1 (reply-gated) | this PR, after drop\n| same 4-peer mesh, no drop | 3-peer control |\n|---|---|---|---|---|---|\n| 0–32 ms | 368–370 | 600 | **600** | — | 600 |\n| 50 ms | 339 | 540 | **600** | 600 | 600 |\n| 70 ms | 293 | 400 | **600** | 600 | 600 |\n| 100 ms | 244 | 300 | **480** | 480 | 600 |\n| 150 ms | 231 | 240 | **400** | 400 | 600 |\n\nAfter the drop, survivors run exactly as fast as the same mesh with no\ndrop. At 100 ms RTT and above, the remaining gap to the 3-peer control\nis the 4-peer mesh's own one-hop lag, which a drop does not change.\n\n**Why it stays sound (CAP: confirmation is PC/EC):**\n- Only the request timing changes. A reply still carries the relay's\ncurrent pessimistic floor, accepted through the same serial checks\n(`on_floor_reply`: newer than the last accepted, solicited, complete).\n- A relay answers only its newest pending request (`on_floor_request`,\nnewest-serial-wins). Overlapping requests therefore never let an older\nfloor replace a newer one.\n- Overlapping requests were already reachable before this PR, whenever a\nkeepalive re-issue overtook a slow reply.\n- Post-prune freshness is unchanged. A prune snapshots `floor_prune_seq\n= floor_request_seq`, so replies to requests in flight at the prune are\nnever fresh.\n- In `specs/tla/DoubleFailureRelay.tla` (mode `AsyncAckSoundRoundSeq`),\n`SendAck` is an untimed action, so any request timing is inside the\nverified behaviours.\n\n**Cost (bounded; reduction tracked on\n[#986](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/986#issuecomment-7667665836)):**\n- While the relay topology is engaged, each survivor sends about 2·R·fps\nextra small datagrams: R requests and R replies.\n- At N=16 after one drop, a survivor sends 3,649 datagrams/s in total,\nagainst 1,356 on `main`, which was running at about 62% speed.\n- Allocations: about 2R+1 per frame per survivor (reply `to_vec`,\ndecoded `Vec`, one `pessimistic_floors` per poll).\n- Outside the relay topology nothing changes, so 2- and 3-player\nsessions and meshes without a drop are unaffected.\n\n**Follow-ups filed from review:**\n- #989: freshness is a u32 serial window. Faster rounds reach its 2^31\nlimit after about 414 days of continuous post-drop play at 60 fps; the\nfix is to track it as a boolean, like the spec.\n- #990: the PCT lagging-survivor row is a change detector only (this\nvacuity predates this PR).\n\n**Approval:** P1 under the `bug-hunt` rule, with red evidence on\n[#979](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/979#issuecomment-7667111923).\nThe operator's session prompt (2026-12-13) also directs this queue.\n\n**Also in this PR:**\n- `PLAN.md` gets the ranked queue from the [#903\nrefresh](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/903#issuecomment-7667080449),\nled by the confirmed P0 #980.\n- Two receive-allocation CHANGELOG entries (#898, #899) are merged into\none to keep `[Unreleased]` within its 24-entry budget.\n- The #897/#911 seed entry now says \"far less likely … (unless OS\nrandomness is unavailable)\" instead of \"no longer\". This is CodeRabbit's\nwording note on #978, deferred here so #978 stayed within its CI-round\ncap\n([thread](https://github.com/Ambiguous-Interactive/fortress-rollback/pull/978#discussion_r4902754383)).\n\n**Risks:** the higher post-drop floor traffic above. Rollback: revert;\nthe wire format is unchanged, so peers on either side interoperate.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed (`python3\nscripts/verification/model-impact.py affected --base origin/main`: \"No\nmapped verification impact\"). Only request timing changes, and `SendAck`\nin `DoubleFailureRelay.tla` is untimed.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n(`floor_request_interval` uses `checked_div`/`saturating_mul` with a\nconstant floor)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (floor-round cadence\nrustdoc in `protocol/mod.rs`, `transport.rs`, `lifecycle.rs`)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(`**Pre-existing:**`; the floor round shipped in released versions)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `sessions::peer_drop::four_peer_survivors_keep_full_rate_after_a_drop`\n(new): 4 in-process peers at 60 Hz with links delivered on the next\npoll. After `remove_player(D)` and a 600-tick settle, each survivor must\nadvance at least 95% of 600 ticks.\n- **Red** on `main`: `survivor 0 advanced 370 of 600 ticks after the\ndrop settled (230 prediction stalls)`.\n  - **Green:** 600/600, 0 stalls.\n-\n`sessions::peer_drop::four_peer_survivors_keep_full_rate_after_a_drop_at_70ms_rtt`\n(new): SimNet at 35 ms one-way. A 3-peer control must advance 600/600,\nand 4-peer survivors at least 95%.\n- **Red** under the round-1 reply-gated design: `[400, 400, 400]` of\n600. On `main`: 293.\n  - **Green:** 600/600.\n- `network::protocol::tests`:\n- `floor_request_interval_is_three_quarters_of_a_frame_with_a_floor` (60\nfps → 12.499999 ms; extreme or zero `fps` → 1 ms);\n  - `poll_floor_request_fires_at_the_spacing_boundary_not_before`;\n-\n`poll_floor_request_issues_one_round_per_frame_while_replies_are_in_flight`:\nno request under busy polling inside the spacing; requests 2 and 3 go\nout while 1 is unanswered; a late reply to an older request is rejected\nafter a newer one;\n  - `poll_floor_request_idle_outside_the_relay_topology`.\n- These replace\n`poll_floor_request_waits_until_strictly_after_interval`, which pinned\nthe removed keepalive cadence.\n- **Re-pinned artifacts** (all moved because extra floor rounds change\nthe simulated wire statistics and interleavings):\n  - `tests/simulation/baselines/sweep-v3.json`:\n- In `4p-wifi` (seed 1) stalls/min goes 69.4 → 66.6 and min confirmed\n939 → 940. These cells engage the relay topology briefly at startup,\nwhile one endpoint is still `Synchronizing`.\n- The re-bless also picks up `main`'s existing `bytes_sent` drift on the\n2-player cells (+18.5 B/s, reproduced by blessing clean `main`).\n- In round 1 the same cell moved to 89.1 on seed 1. A 24-seed mean\nshowed that was noise: 91.25 on the branch vs 93.40 on `main`.\n-\n`simulation::fleet::hot_join_trace_matches_checked_in_cross_architecture_digest`:\n- Digest `0x5032_9e65_34ec_cab7` → `0x4deb_c9e3_6415_1793`; confirmed\nframes `[859, 860, 860, 860]` → `[861, 862, 862, 862]`.\n- Checked per the test's contract with the merge-queue lane's command,\nnatively on `i686-unknown-linux-gnu` and under `qemu-aarch64` (3/3 each,\nwith the smoke digests and `partition_sweep_pr_gate`).\n- The 3-peer smoke digests are unchanged: 3 peers can never enter the\nrelay topology.\n-\n`simulation::pacing_cliff::pacing_ablation_baseline_matches_gate_ledger`:\n- In `4p-severe` (seed 1) stalls go 2,202 → 2,190 and min confirmed 309\n→ 316, consistent with the re-blessed ledger (2,064.375 → 2,053.125\nstalls/min).\n- The seed-1 ablation table in `docs/tuning.md` and the prose quoting it\nare updated to the new rows.\n- Some seed-1 rows moved the other way (severe mp12 stalls 1,436 →\n1,520; clean 10 ms cell resim 3,721 → 4,861). A 24-seed mean on both\nbuilds shows the branch equal or better on every cell:\n      - clean 10 ms: resim 5,851 → 5,577, lag 4.31 → 4.24;\n      - 10 ms 15%: resim 4,499 → 4,347;\n      - severe: stalls 2,223 → 2,192, final 314 → 321;\n      - lossless 200 ms: equal.\n-\n`simulation::census::partition_lands_during_open_floor_round_and_hot_join_then_recovers`:\nthe staging assertion \"no older floor request outstanding / exactly one\nnew request\" encoded the old one-in-flight cadence. It now requires what\nthe scenario needs: a request opened just before the partition and still\nunanswered when the partition lands. The rest of the row (partition,\nrecovery, censused warning, replay identity) is unchanged and passes.\n-\n`simulation::fleet::pct_lagging_survivor_does_not_fake_a_freeze_divergence`:\n    - `[386, 379, 379, 379, 316]` → `[431, 430, 430, 431, 319]`.\n- Turning its oracle arm into an unconditional failure leaves it green\non `main` as well as here (pre-existing vacuity, #990). The arm is\npinned by `oracle_ignores_lagging_survivor_before_the_freeze_frame`,\nwhich goes red under that change. The docstring now says so.\n\n**Manual testing performed:**\n\n- `cargo tfull` (3949/3949), `cargo test --doc`, rustdoc with `-D\nwarnings`, `agent-preflight.py --full --auto-fix`.\n- The review's RTT and N=16 probes, rerun on the final design; the\ntables above come from those runs.\n\n## Related Issues\n\nFixes #979\nRelates to #903, #980, #986, #989, #990\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T06:57:06Z",
          "tree_id": "e031755e6f6476ed1c88c4b55a8f0987cb994e85",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/14c4f1dd5949fa772e71435707ed3feaef07a940"
        },
        "date": 1797145747421,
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
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 1",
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
            "value": 106,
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
            "value": 34,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 5",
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
            "value": 59,
            "range": "± 1",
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
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 111,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 159,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 220,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 64,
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
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 129,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 167,
            "range": "± 1",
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
            "value": 247,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 295,
            "range": "± 6",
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
            "value": 215,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 296,
            "range": "± 36",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 386,
            "range": "± 7",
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
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 396,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 652,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 970,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 18,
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
            "value": 556,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 514,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 67,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 233,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24835,
            "range": "± 303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 114455,
            "range": "± 2499",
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
          "id": "6be416291836b8c5060e4010dbc0cb68689abbf8",
          "message": "fix(sessions): require a pre-removal-epoch majority for removal certificates (#980) (#991)\n\n## Description\n\nFixes #980 (P0): a split brain in `ContinueWithout` removal.\n\nAt four players, a staggered 2|2 partition let **both** halves certify\nthe other half dropped and keep running, each on its own confirmed\nhistory.\n\n**Cause.** A removal certificate needed a strict majority of the\n**survivors** only (`participants / 2 + 1` = 2 of 3). Two excuses then\nwaived the missing third:\n- the fallback-coordinator excuse;\n- the unresponsive-reporter excuse.\n\nSo {A,B} certified removing C and D, while {C,D} certified removing A\nand B.\n\nThe automatic-timeout path already required a whole-epoch majority. The\nexplicit `remove_player` path did not.\n\n**Why the old argument failed.** `consensus-posture.md` borrowed Raft's\nsingle-server-change overlap. That overlap suffices only because Raft\nserializes every change through one elected leader. Here each operation\nhas its own deterministic coordinator, so two removals over one epoch\ncan race. Nothing but the certificate quorum keeps them from both\ncompleting.\n\n**Fix.** A removal certificate needs Ready witnesses from a strict\nmajority of the **pre-removal epoch**, target included:\n\n| Epoch | Quorum (before) | Quorum (now) |\n| --- | --- | --- |\n| 3 | 2 | 2 |\n| 4 | 2 | **3** |\n| 5 | 3 | 3 |\n| 6 | 3 | **4** |\n| 16 | 8 | **9** |\n\n- Any two certificates over one epoch then share a witness. A Ready is\ndurable: it is released only by applying the commit or by failing\nclosed, which is permanent. So at most one removal per epoch can\ncertify.\n- The quorum never exceeds the survivor count, so a removal with every\nsurvivor reachable still completes.\n- A two-member epoch keeps its documented one-survivor certificate.\n\n**Change.** New pure kernel `removal_certificate_quorum` in\n`src/sessions/coordinated_drop.rs`. `coordinated_drop_quorum` now\ndelegates to it. Every gate inherits it through `active.quorum`:\n- cut selection;\n- the per-node commit apply;\n- participant loss;\n- closure;\n- fallback promotion.\n\nThe excuse predicates, fallback guards, apply path and wire format are\nunchanged.\n\n**Mixed versions.** Released peers cannot join a mesh with this build at\nall: Unreleased already bumps the wire protocol to v4, and\n`src/network/codec.rs:336` requires an exact version match.\nIndependently, a participant applies a commit only if its own Ready\ncount reaches its own quorum\n(`src/sessions/p2p_session/coordinated_drop.rs:3149`).\n\n## CAP / liveness cost (accepted: membership is CP)\n\nThe change only removes certificates that needed an excuse at an even\npre-removal epoch. An even epoch of 2k now tolerates k − 2 other\nsurvivors down instead of k − 1. These cases now fail closed:\n- At N=4, removing a peer while a second survivor is down or\npartitioned. Two of four is half the epoch. In practice, two players\nlost at once (within the 2 s operation window) now halt the other two,\nwho previously kept playing. A serialized second removal still works (2\nof 3).\n- At N=4, an unreachable coordinator. The quorum is every survivor, so a\nfallback takeover can complete only from five players up. Promotion\n(`quorum < participants.len()`) is off at four. The retained-candidate\nand adoption paths can still install an acting coordinator there; it is\ninert, because the quorum blocks it. Gating them too is a follow-up.\n- A 3|3 split at N=6.\n\n**Review round 1 (relay liveness).** The early participant-loss abort\ncounted only directly running endpoints. At N=4, where the quorum is\nevery participant, one direct-link timeout would have failed a removal\nclosed even though the journal relay could still carry the missing\nReady. A participant whose report or Ready for this attempt reached us,\ndirectly or by relay, now counts as live. This only delays the early\nabort until the operation deadline; certification still needs `quorum`\nReady transcripts, so it cannot mint a certificate. No pin moved.\n\nOdd epochs are unaffected, as is every removal whose survivors can all\nreach the coordinator.\n\n## Red evidence\n\nRed evidence was recorded on #980 before the fix.\n\n-\n`peer_drop::p2p_four_player_staggered_two_two_partition_certifies_neither_half`:\n- Four schedules: staggered, staggered with a timeout-driven removal,\nexplicit-only, and simultaneous.\n  - On `main`, both halves certify each other (split brain).\n- It now asserts that no peer emits any `PeerDropped`, and that every\npeer fails closed. That also proves each removal opened and ran, not\nmerely that `remove_player` returned `Ok`. It previously asserted \"not\nboth halves\".\n- Under the old rule, schedules 1 and 1b split brain, and schedules 2\nand 3 certify C/D only. All four schedules fail the new assertions.\n- `MembershipEpochChain_ParticipantQuorum.cfg` (model-level red): TLC\nfinds two certificates over the epoch {p1..p4} that remove different\nmembers, voted by disjoint pairs.\n-\n`census::same_step_multi_drop_after_asymmetric_block_fails_closed_without_an_epoch_majority`\n(restated):\n- #445 (#458) turned this row from fail-closed into \"commits majority\":\ntwo of four peers removed the other two. That is exactly the certificate\n#980 forbids.\n  - It now pins the outcome its own docstring always described:\n    - both removers fail closed;\n    - no peer emits `PeerDropped` for either target;\n- only liveness failures (`EndProgress`, `PostHealLiveness`) occur, with\nno divergence or fork class;\n    - no target confirms past the removers;\n    - the trace replays exactly.\n- On `main` it fails, because both removers emit the drops and keep\nrunning.\n\n## Verification\n\n- **TLA+:** `specs/tla/MembershipEpochChain.tla` (new).\n- Five peers and four chained removals (down to one member, so the\ntwo-member exception is exercised), adversarial delivery, durable votes,\nsymmetry reduction.\n- `NoForkedEpoch` and `SuccessorsChain` hold (28,646 distinct states, 6\ns).\n- The expected-fail `_ParticipantQuorum` config is registered in\n`verify-tla.sh`.\n- `_Witness` must reach a two-member epoch (enforced in `verify-tla.sh`\nas an expected `NeverReachesMinEpoch` violation), so a guard that stops\nchained removals early cannot pass both checks.\n- **Kani:**\n`proof_removal_certificate_quorum_is_pre_removal_epoch_majority`,\ncovering 2q > E (so two witness sets over one epoch overlap), q ≤ E − 1\nand q(1) = 1. Verified locally in 0.13 s.\n- The local Kani is 0.68.0, while CI pins 0.67.0. Under 0.68 an\nunchanged `const _: () = assert!(..)` in `src/sync_layer/mod.rs:1228`\ntrips `#![deny(warnings)]`, so I ran it with `--cap-lints=warn`.\nFollow-up below.\n- **Manifest:** new component `removal-witness-quorum` maps both symbols\nto the spec, proof and tests. `model-impact.py check` passes and the\nalignment table is re-rendered.\n\n## Tests\n\n- **New:**\n- `removal_certificate_quorum_is_a_majority_of_the_pre_removal_epoch`:\nthe kernel table, plus strict-majority and reachability checks.\n- `four_player_removal_fails_closed_when_a_second_participant_is_down`:\nat N=4, with one more participant down and nothing heard from it, the\noperation fails closed immediately with `ParticipantLost`.\n-\n`four_player_removal_keeps_a_participant_whose_report_arrived_by_relay`:\nthe same, except the down participant's report arrived, so the attempt\nstays open.\n- **Updated:**\n  - `coordinated_drop_quorum_is_strict_majority`: 3→3, 5→4.\n-\n`drive_coordinated_drop_fails_closed_when_only_unresponsive_reports_are_missing`:\nmoved to N=5. At N=4 an unresponsive participant now ends the operation\nearly, before the scenario under test is reached.\n- Three fixtures (two donor tests and the kernel's attempt fixture)\nderive their quorum from production instead of hard-coding 2.\n- **Re-pinned:** the hot-join cross-arch digest\n(`0xb146_7b98_feae_8207`). The N=4 removal waits for one more Ready.\nConfirmed frames are unchanged at `[861, 862, 862, 862]`. Re-verified\nnatively on i686 and under qemu-aarch64.\n\n## Docs\n\n- `consensus-posture.md`: the Raft analogy, the \"serialized\" claim, the\ndecision-matrix rows, and the workload and CAP sections corrected.\n- `formal-spec.md`: SAFE-12b (its chain claim scoped to eras between\nhot-join activations) and v1.13.\n- `specs/tla/README.md` and the trace README: the old formula and a dead\nline reference replaced.\n- `reconnect-playbook.md` and `user-guide.md`: the quorum with worked\nnumbers, and the two-player exception stated explicitly.\n- The `remove_player` rustdoc: replaced the stale \"all-survivor\ncertificate\" wording.\n- The module and field docs.\n- CHANGELOG: one new entry. To stay inside the 24-entry budget, the two\nre-simulation entries (#900, #918) are folded into one.\n\n## Follow-ups\n\n- Gate the retained-candidate and adoption fallback paths on `quorum <\nparticipants.len()`, so an inert acting coordinator is never installed\nat N=4.\n- `CoordinatedReadyDigest.tla` and `CoordinatorSplitView.tla` still use\na survivor-majority `Quorum`. That is sound there, as an\nover-approximation, but stale.\n- #992: Kani 0.68 rejects `src/sync_layer/mod.rs:1228` under\n`#![deny(warnings)]`. CI breaks on the next `.kani-version` bump unless\nthe `const` assertion is rewritten.\n\n## Validation\n\n- fmt, clippy, `cargo tfull` (3952/3952), doctests, rustdoc with `-D\nwarnings`, and `agent-preflight.py --full --auto-fix`.\n- `verify-tla.sh MembershipEpochChain`: the spec and its mutation.\n- `CoordinatedDropTraceContract`: passes under the new quorum.\n- Cross-arch digests on i686 and aarch64.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `modeled` — new component `removal-witness-quorum`\n(`removal_certificate_quorum`, `coordinated_drop_quorum`).\n`model-impact.py affected` reports the verification update present:\n`verify-tla.sh MembershipEpochChain`, the Kani harness, and four mapped\ntests.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n(`removal_certificate_quorum` is a `const fn` using `saturating_add`;\nKani-proved for every `participants ≤ 4096`)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (consensus posture,\nformal spec SAFE-12b, reconnect playbook, user guide, rustdoc)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(`**Pre-existing:**`; explicit removal shipped in released versions)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Related Issues\n\nFixes #980\nRelates to #903, #445\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T08:05:48Z",
          "tree_id": "0978047c5e6d4b2e0f6f01a1e181da5cd233d665",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6be416291836b8c5060e4010dbc0cb68689abbf8"
        },
        "date": 1797149903876,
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
            "value": 40,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 112,
            "range": "± 5",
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
            "value": 29,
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
            "range": "± 1",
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
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 192,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 229,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 377,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 103,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 124,
            "range": "± 1",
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
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 250,
            "range": "± 2",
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
            "value": 355,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 487,
            "range": "± 21",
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
            "value": 320,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 473,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 606,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 117,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 384,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 596,
            "range": "± 45",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 865,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 40,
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
            "value": 696,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 672,
            "range": "± 8",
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 301,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 31719,
            "range": "± 1266",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 146785,
            "range": "± 688",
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
          "id": "980739cbb2eaa6129e0ebb300d5da9045ab9eac5",
          "message": "fix(protocol): latch floor-round freshness at accept time (#989) (#994)\n\n## Description\n\nFixes #989: floor-round freshness flips stale after 2^31 rounds.\n\nAfter a prune, the double-failure-relay floor round trusts a relay's\n`round_floor` only once it is **post-prune fresh**, meaning the relay\nanswered a request issued after the prune (the spec's `ackFresh`). The\nruntime recomputed this on every poll as:\n\n```rust\nfloor_round_seq_is_newer(self.floor_reply_seq, self.floor_prune_seq)\n```\n\n`floor_prune_seq` stays fixed until the next prune, while requests keep\nadvancing. Since #988, requests go out about once per frame. An\nanswering relay therefore passes half of the u32 serial space after a\nprune in about 414 days at 60 fps. At that point:\n- The serial comparison reads the prune as newer than the latest reply,\nso the round flips **stale** on a healthy relay.\n- The slot holds (`slot_round_incomplete`), and confirmation for it\nstops.\n- The debug/paranoid invariant checker reports a Critical \"floor prune\nseq exceeds request seq\".\n\nFor an answering relay this fails closed: it holds confirmation. The\nrecomputed rule could also fail **open** (found in review). A relay that\nwent silent for more than half the serial space and was then pruned read\nas fresh, because its last, pre-prune reply serial compared as newer\nthan the wrapped prune baseline. The slot hold then released on a\npre-prune floor. Before #988 both needed about 13.6 years of\nkeepalive-paced rounds, so they are reachable only through the\nunreleased per-frame cadence.\n\n**Fix.** Latch freshness the way the spec models it, as a boolean:\n- `on_floor_reply` sets `floor_round_fresh` when it accepts a reply\nwhose seq is serial-newer than `floor_prune_seq`. Replies are accepted\nin serial order, so this is decided at the first accepted post-prune\nreply, while the gap since the prune is small and the comparison is\nunambiguous.\n- `reset_floor_freshness` (every prune) clears it.\n- `floor_round_is_fresh` returns the latch.\n- Invariant 2 (prune serial not newer than request serial) is checked\nonly while the latch is open. Once a fresh reply is latched, the prune\nserial is spent, and requests may legitimately run more than half the\nserial space past it.\n\n- New invariant: a fresh round must have an accepted reply\n(`floor_reply_seq != 0`). The latch is stored state, so this catches a\nfuture partial reset that zeroes the serials but leaves the latch set.\n\nWhat does not change: wire format, request cadence, and reply acceptance\n(serial order, solicitation, completeness). Within half the serial space\nof the prune, freshness is gained and lost exactly as before. Beyond it,\nthe latch removes both the false-stale expiry and the false-fresh read.\n`DoubleFailureRelay.tla` (`AsyncAckSoundRoundSeq`) already models\n`ackFresh` as a boolean, so the runtime now matches the spec directly.\n\n**Residual.**\n- A relay that answers nothing for more than half the serial space after\nits last accepted reply is still cut off. The reorder guard in\n`on_floor_reply` drops its late reply as stale against that last reply,\nand invariants 1 and 2 report Critical. Such a slot has held the whole\ntime.\n- How long that takes: rounds outpace frames only with more than one\npoll per frame (up to 4/3×, about 310 days at 60 fps), during stalls, or\nat 1,334 fps and above. At those rates the 1 ms spacing floor gives\n1,000 rounds/s, so the wrap comes after about 25 days. For an answering\nrelay, the latch makes that harmless.\n\n## Red evidence\n\n\n`network::protocol::tests::floor_round_stays_fresh_past_half_the_serial_space_after_a_prune`\n(commit 9c7e890f, before the fix):\n- The test prunes, takes a fresh reply, then models a relay that keeps\nanswering for three quarters of the serial space, in steps of 2^30\nissued and answered rounds. Each step's reply is accepted in serial\norder.\n- On `main` it fails: `an answering relay must stay fresh 2147483648\nrounds after the prune`.\n- It also asserts that no invariant violation is reported. The next\nprune must still reset freshness, and only a reply to a later request\nmay restore it.\n\nReview round 1 added:\n- `prune_after_a_long_silent_relay_is_never_fresh`: the fail-open case.\nIt fails with the old recomputed rule and passes with the latch.\n- `floor_round_invariant_checker_reports_fresh_without_a_reply`: the new\ninvariant.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`. `model-impact.py affected --base origin/main` reports \"No\nmapped verification impact\". The freshness symbols are unmapped, and the\nchange aligns the runtime with the existing `ackFresh` boolean in\n`DoubleFailureRelay.tla`.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new fallible paths;\none boolean field)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (field,\n`on_floor_reply`, `floor_round_is_fresh`, and invariant rustdoc; PLAN.md\nqueue refreshed: #980 and #989 removed, #984 flagged for a re-check\nagainst #991, P3 follow-ups listed)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(folded into the unreleased #979 entry, since the wraparound is\nreachable only through #988's per-frame cadence)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull` (3956/3956), all 58 floor-round unit tests, doctests,\nrustdoc with `-D warnings`, and `agent-preflight.py --full --auto-fix`.\n- Existing serial-wrap tests\n(`floor_round_serial_wrap_accepts_post_wrap_reply_and_rejects_stale_pre_wrap_reply`,\n`floor_round_invariant_checker_reports_prune_and_length_drift`) pass\nunchanged.\n\n## Related Issues\n\nFixes #989\nRelates to #979, #988, #903\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T08:26:29Z",
          "tree_id": "c2daad59b385d92816a7f626d615c6d476fa07ad",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/980739cbb2eaa6129e0ebb300d5da9045ab9eac5"
        },
        "date": 1797151176158,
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 78,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 2",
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
            "value": 16,
            "range": "± 1",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 19,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 37,
            "range": "± 2",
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
            "value": 59,
            "range": "± 2",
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
            "value": 117,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 116,
            "range": "± 3",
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
            "value": 226,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 66,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 92,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 132,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 146,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 182,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 210,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 247,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 298,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 171,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 216,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 308,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 382,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 59,
            "range": "± 3",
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
            "value": 383,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 635,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 931,
            "range": "± 22",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 548,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 493,
            "range": "± 12",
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
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 214,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24230,
            "range": "± 408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 114484,
            "range": "± 14667",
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
          "id": "ef388a7993faed3f570a298d9d0218391898c0bb",
          "message": "perf(sessions): skip the per-slot floor-round walk once every relay is fresh (#986) (#996)\n\n## Description\n\nPart of #986: after a drop, each confirmation fold walked every remote\nendpoint once per slot.\n\n**Mechanism.** A dropped endpoint stays in `remotes`, so the\ndouble-failure relay topology (`pessimistic_floor_relay_topology`) stays\nengaged for the rest of the session. Inside the topology,\n`confirmed_frame` called `slot_round_incomplete` for every remote slot.\nEach call walked the endpoint map to ask whether some fold endpoint\nreports the slot connected while its floor round is unfresh. That is the\nO(N × R) per-slot walk #950 removed from the healthy fold, and after a\ndrop it came back on every fold for the rest of the session.\n\n**Fix.** `confirmed_frame` already walks the fold endpoints once\n(`relay_topology_visiting_fold_endpoints`). That walk now also notes\nwhether any of them has an unfresh round.\n- `slot_round_incomplete(handle, topo)` is true only if some fold\nendpoint is unfresh and reports `handle` connected. The visitor sees\nexactly the walk's endpoint set: running and not hot-join-reserved. So\nwhen none is unfresh, the hold check is false for every slot, and the\nfold passes `relay_topology && any_round_unfresh` as the gate.\n- With every round fresh, which is the steady state between prunes, the\nper-slot walks are skipped. After a prune, freshness resets, so the\nwalks run exactly as before until the round completes.\n- `confirmed_frame` takes `&self` and the fields it reads have no\ninterior mutability, so nothing can change between the shared walk and\nthe per-slot checks.\n\n**Defense.** Under `debug_assertions` or `paranoid`, every slot\ncross-checks the shortcut against the full walk (`slot_round_walk`,\nsplit out of `slot_round_incomplete` unchanged). A disagreement is\nreported as a Critical invariant violation, so every test that reaches\nthe relay topology also checks the equivalence.\n\n**What does not change:** holds, confirmation values, wire traffic, and\nthe `update_player_disconnects` fold. The issue's second suggestion was\ngating that fold on a status-change counter. An ablation that skips the\nfold entirely saves only 0.5% of a post-drop frame, and a counter would\nhave to instrument every status write, where one missed site would\nsilently delay disconnect propagation. It is dropped.\n\n## Measurements\n\nCachegrind Ir per survivor session per frame (two polls plus one\nadvance), bench profile, the method #950 used. \"Healthy\" is a mesh of\nthe same survivor count.\n\n| Row | `main` 980739cb | This PR | Healthy |\n| --- | --- | --- | --- |\n| N=16 post-drop, full frame | 341,094 (+90%) | 316,838 (+76%) | 179,611\n(N=15) |\n| N=8 post-drop, full frame | 126,284 (+72%) | 121,623 (+66%) | 73,353\n(N=7) |\n| N=16 post-drop, `advance_frame` only | 178,033 | 166,139 | 98,374 |\n| N=16 post-drop, `confirmed_frame` inclusive | 28,116 | 16,132 | 9,775\n|\n\n**Why this does not meet #986's 5% exit.**\n- An ablation that forces the relay topology off brings the N=16 frame\nto 203,881 Ir (+13.5%).\n- So about 83% of the remaining gap is the floor round itself: per-frame\n`FloorRequest`/`FloorReply` traffic, `pessimistic_floors`, and the\nround-floor fold. All of it runs forever because the topology never\ndisengages.\n- Letting it disengage changes the double-failure consensus gate. The\ncurrent spec models one contested slot, so that needs a multi-failure\nTLA+ model first.\n- That work is #995, with these numbers. #986 stays open until then, or\nre-ranks.\n\n**Bench rows.** `benches/h16p_mesh.rs` gains a `H-16P post-drop\nadvance_frame` group with `post_drop_mesh/N=8|16` and healthy\n`survivor_mesh/N=7|15` baselines.\n- They are the issue's requested reproduction and are informational: no\nbudget is enforced. The group name keeps them out of the CI budget job,\nwhich filters on `H-16P advance_frame`. Each fixture is built on the\nroutine's first call, which Criterion makes only for a selected id, so\nthe gated run builds none of them; it selects only the two `warmed_mesh`\nrows.\n- Local criterion medians with this PR: post-drop N=16 about 178 µs vs\nN=15 healthy about 119 µs; N=8 about 41 µs vs N=7 about 21 µs. Wall time\nvaried about ±5% between runs on this machine, so the Ir table above is\nthe evidence.\n- The fixture removes the last player, discards traffic sent to it, and\ndrives the survivors until every one has seen `PeerDropped`, tolerating\nonly `PredictionThreshold` while the removal commits. It asserts that\nevery survivor saw the drop, then settles 64 frames with no error\ntolerated and asserts every survivor is still running. The existing rows\nnow pass `DisconnectBehavior::default()` explicitly and are otherwise\nunchanged.\n\n## Red evidence\n\n`confirmed_frame_skips_the_round_walk_once_every_relay_is_fresh`:\n- It pins zero per-slot walks once every relay is fresh, and that one\nrelay reset unfresh brings the walk back.\n- With the shortcut disabled (`main`'s gate) it fails: 3 walks where 0\nwere expected.\n\n`confirmed_frame_post_prune_holds_when_no_relay_has_replied`:\n- Every relay is unfresh and reports the slots connected, so\nconfirmation must hold at the last confirmed frame.\n- It catches an inverted freshness test in the visitor. That mutant\npasses the existing mixed fresh/unfresh test\n(`confirmed_frame_post_prune_unreplied_relay_holds_at_last_confirmed`)\nand was verified to fail here.\n\n## Type of Change\n\n- [x] ⚡ Performance improvement\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` (model unchanged). `confirmed_frame` maps to\n`coordinated-barrier` and `double-failure-relay`. The change is an exact\nrewrite of the hold check `DoubleFailureRelay.tla` models\n(`AsyncAckSoundRoundSeq`'s `ackFresh` hold), so no spec changes. Both\nnew tests are registered on both components, as #950 did for its fold\nchange, and `model-impact.py affected` reports a verification update\npresent for each.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new fallible paths)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (`confirmed_frame`\ncomments, `slot_round_walk` rustdoc, bench rustdoc)\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(folded into the unreleased #979 post-drop speed entry; the changelog is\nat its 24-entry budget)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull` (3958/3958), doctests, rustdoc with `-D warnings`,\nclippy, and `agent-preflight.py --full --auto-fix`.\n- All 79 `confirmed_frame`, `slot_round_incomplete`, fold-endpoint, and\nfloor-round unit tests. The debug cross-check ran through every\nrelay-topology test in the suite and reported no disagreement.\n- CI round 2 (fc04185d) addresses CodeRabbit's round-1 finding: the\npost-drop fixtures were still built under the gated filter.\n- Fresh-context review: 0 Critical/Major. Its two Minors are addressed:\nthe bench group is renamed out of the gated job, and the remainder is\nfiled as #995, with #986 referenced rather than closed. The\nchangelog-wording and TLA+ README nits are fixed.\n\n## Related Issues\n\nRefs #986 (the per-slot fold walk; the floor-round remainder is #995)\nRelates to #950, #979, #988, #903\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T09:11:02Z",
          "tree_id": "efaa85a8242236777568d2901fdfce1a17db7f1e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ef388a7993faed3f570a298d9d0218391898c0bb"
        },
        "date": 1797153832498,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 1",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 122,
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
            "value": 200,
            "range": "± 17",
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
            "value": 252,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 358,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 504,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 144,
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
            "value": 185,
            "range": "± 5",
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
            "value": 304,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 390,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 479,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 583,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 753,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 326,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 445,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 676,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 839,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 144,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 431,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 697,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1006,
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
            "value": 864,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 807,
            "range": "± 18",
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
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 363,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41235,
            "range": "± 184",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 186715,
            "range": "± 570",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 47985,
            "range": "± 350",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 30916,
            "range": "± 164",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 253349,
            "range": "± 1064",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 163252,
            "range": "± 5225",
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
          "id": "0e51e3c3f696905af0bab0cac3bc1587adda8f0c",
          "message": "fix(hot-join): refuse replay recording on a joiner (#981) (#997)\n\n## Description\n\nFixes #981: a hot-join joiner built with `with_recording(true)` recorded\na replay whose pre-join frames were all placeholders.\n\n**Reproduced on `main`.** A 2-peer joiner with recording on joined a\nhost at about frame 43 and advanced 5 frames. `take_replay()` then\nreturned `total_frames = 48`, `skipped_frames = 44`.\n- The joiner's input queues start at its activation frame `F`, but\n`last_recorded_frame` stays `NULL`.\n- So its first recording pass walks from frame 0. Every frame below `F`\nfails `confirmed_inputs` and is recorded as default inputs, with one\nWarning violation and one `record_skipped_frame` each.\n- Playback of such a replay diverges at once, and the first advance does\n`F` violation reports in one call.\n\n**Fix.** Both joiner roles refuse recording at build time with\n`InvalidRequestKind::NotSupported`, which is the issue's \"smallest\"\noption.\n- The guard lives in `finish_hot_join_session`, the shared tail that\n`start_hot_join_session` and the test-only bypass both run. It covers\nthe 2-peer and N-peer joiners, as the N-peer `SaveMode::EveryFrame`\nguard does.\n- The issue's \"fuller\" option, rebasing the recorder at activation, does\nnot give a usable replay. A `Replay` plays from frame 0 state, which a\njoiner never had, so it would also need a snapshot start frame in the\nreplay format. Nothing in the queue asks for that.\n- Hosts and survivors ran from frame 0 and still record. The error text\ntells the user to record on such a peer.\n\n**Docs:** the `start_hot_join_session` `# Errors` list (in check order),\n`with_recording` rustdoc, the `docs/replay.md` builder table, and the\nrejoin step in `docs/reconnect-playbook.md` (leave recording off; record\non a survivor).\n\n**PLAN.md:** #981 is removed. #986's per-slot fold walk landed in #996\n(merged before this PR opened), and its remainder is #995, now item 1.\n\n## Red evidence\n\n\n`sessions::hot_join::recording_hot_join_joiner_is_rejected_at_build_time`:\n- It builds a recording 2-peer joiner and a recording N-peer joiner (two\ndistinct remote machines) and expects `NotSupported` from the recording\nguard for each.\n- With the builder change reverted it fails: `a recording 2-peer joiner\nmust be rejected with NotSupported; got Ok(session)`.\n\n\n`sessions::hot_join::recording_host_keeps_every_frame_across_a_hot_join`\nis a companion pin, green on `main` too:\n- A recording 2-peer host runs 40 frames, then serves a join and keeps\nrunning while the joiner runs 10 frames.\n- Its replay reaches past the join with `skipped_frames == 0`. Until now\nno test recorded on a host through a real join.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (a joiner built with `with_recording(true)` now\nfails to build)\n- [x] 📚 Documentation update\n- [x] 🧪 Test (adding or updating tests)\n\nThis configuration now errors where it used to build. That shipped in\n0.14.0, and an app that shares one builder config between its first\nsession and its rejoins must now build the joiner without recording. So\nthe changelog gets its own **Breaking:** entry with that migration,\nfollowing the #905 lockstep precedent. A minor bump is already pending\nfor `IncompatibleSessionReason::QueueLength`. To stay within the\n24-entry budget, the two documentation-tooling entries (Pages-only\npublishing; `rumdl`/`lychee`/`cargo-spellcheck`) are folded into one.\n\n## Verification Impact\n\n- [x] `none`. `model-impact.py affected --base origin/main` reports \"No\nmapped verification impact\": the builder guard is unmapped.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (a new structured error\non an already-fallible builder)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n(its own `**Breaking:**` entry with the migration; two tooling entries\nfolded to stay within the 24-entry budget)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull` (3960/3960 on the rebased branch), doctests, rustdoc\nwith `-D warnings`, clippy, and `agent-preflight.py --full --auto-fix`.\n- Fresh-context review: 0 Critical/Major. Its Minors are addressed: the\nBreaking classification with migration and playbook line, a real\nhost-recording test replacing a vacuous check, and the PLAN.md ordering\n(this PR opens only after #996 merged). The N-peer wording nit is fixed:\n\"no history from frame 0\".\n\n## Related Issues\n\nFixes #981\nRelates to #903, #986, #995\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T09:21:30Z",
          "tree_id": "579f641f93a878bb023567bd24486c41986dd833",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0e51e3c3f696905af0bab0cac3bc1587adda8f0c"
        },
        "date": 1797154351859,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 74,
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
            "value": 25,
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
            "value": 15,
            "range": "± 1",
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
            "value": 16,
            "range": "± 1",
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
            "range": "± 1",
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
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 113,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 132,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 157,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 245,
            "range": "± 12",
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
            "value": 62,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 129,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 146,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 185,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 213,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 251,
            "range": "± 42",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 294,
            "range": "± 6",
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
            "value": 216,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 333,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 407,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 58,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 379,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 649,
            "range": "± 45",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 954,
            "range": "± 15",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 557,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 498,
            "range": "± 19",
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
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24264,
            "range": "± 274",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 111438,
            "range": "± 1434",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28346,
            "range": "± 576",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18561,
            "range": "± 790",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 152562,
            "range": "± 1480",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 97747,
            "range": "± 1136",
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
          "distinct": true,
          "id": "d3f6bdcffcae5fa99bbf4363fcb6ebd2972bd66a",
          "message": "Prepare v0.15.0 release (#998)\n\nAutomated preparation for Fortress Rollback v0.15.0.\n\nCloses #227\n\nThe weekly release workflow waits for CI, merges this PR, and dispatches\npublication.\n\nCo-authored-by: github-actions[bot] <github-actions[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-13T09:33:11Z",
          "tree_id": "28b5f1d285eab9f505989078043a76f3888177fc",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d3f6bdcffcae5fa99bbf4363fcb6ebd2972bd66a"
        },
        "date": 1797155221991,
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
            "range": "± 3",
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
            "value": 40,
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
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 1",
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
            "range": "± 5",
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
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 138,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 197,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 280,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 345,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 529,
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
            "value": 153,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 188,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 11",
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
            "value": 396,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 477,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 572,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 322,
            "range": "± 4",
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
            "value": 655,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 769,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 144,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 426,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 710,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1014,
            "range": "± 68",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 41,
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
            "value": 875,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 832,
            "range": "± 17",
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
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 351,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41704,
            "range": "± 170",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 187626,
            "range": "± 2129",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 49293,
            "range": "± 304",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31566,
            "range": "± 205",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 257362,
            "range": "± 3146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 166059,
            "range": "± 600",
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
          "id": "4b4143f9febe84112dbd077d817d77f06c275297",
          "message": "fix(codec): grow FrameDecoder payload with delivered bytes (#982) (#999)\n\n## Description\n\nFixes #982: `FrameDecoder::push` reserved a frame's full declared\npayload as soon as the 4-byte length prefix completed.\n\n**Reproduced on `main`.** A peer that sends 4 bytes declaring 64 MiB and\nthen stalls makes the decoder reserve 67,108,864 bytes per connection,\nbefore a single payload byte arrives. Each TCP connection an adapter\naccepts can therefore be made to hold up to `max_frame_len` (64 MiB by\ndefault) for free.\n\n**Fix.** The prefix no longer reserves anything. Before each copy, the\nnew `reserve_payload(take, expected)` makes room only for the `take`\nbytes that actually arrived in this `push`. When it must grow, it\nreserves to `max(min(2 * capacity, expected), len + take)`, through\n`try_reserve_exact`:\n- **Bounded by delivered bytes.** Since `take <= expected - len`,\ncapacity never exceeds the declared length, and within one frame it\nstays at most twice the buffered payload. A stalled peer holds at most\nabout twice what it sent.\n- **Linear copying.** Doubling keeps a frame fed in small pieces to\namortized linear copying. A frame that arrives in one `push` is reserved\nonce, at its exact size.\n- **Fail-closed.** A failed reservation poisons the decoder as before,\nand every other error path is unchanged.\n- **Unchanged across frames.** The buffer still keeps its capacity after\na frame (`clear()`), up to the largest frame decoded since `reset()`.\n\n**Docs:** `docs/threat-model.md`, `docs/user-guide.md` and the\n`FrameDecoder::push` contract in `docs/specs/api-contracts.md` now\ndescribe growth with delivered bytes and the capacity kept across\nframes.\n\n**PLAN.md:** #982 is removed and the items after it are renumbered. #983\nis next.\n\n## Red evidence\n\nEach of these fails on `main` and passes here:\n-\n`network::codec::tests::frame_decoder_prefix_alone_reserves_no_payload`:\non `main`, \"a 64 MiB declaration reserved 67108864 bytes before any\npayload arrived\".\n-\n`network::codec::tests::frame_decoder_grows_payload_with_delivered_bytes`:\na 1 MiB `Input` message is fed in 1 KiB pieces. At every step, capacity\nis at most the declared length and at most twice the buffered bytes, and\nthe message decodes exactly. On `main`: \"capacity 1048626 more than\ntwice the 1020 buffered bytes\".\n- It also bounds the number of growths at 16. The mutant that grows to\nexactly what each chunk needs fails it with \"payload grew 1025 times\",\nwhich is quadratic copying.\n- `tests/allocation_contract.rs`,\n`warmed_hot_paths_obey_allocation_contracts`: a prefix-only push must\nmake zero allocations. On `main` it makes 1 allocation of 67,108,864\nbytes.\n\n`frame_decoder_reserves_a_whole_frame_exactly` pins the one-shot path:\none reservation of exactly the payload length, which is kept for the\nnext frame.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 📚 Documentation update\n- [x] 🧪 Test (adding or updating tests)\n\n`FrameDecoder` has shipped since 0.10.0, so the fix gets its own\n`**Pre-existing:**` entry under `### Fixed`. It is the first entry under\n`[Unreleased]` after the v0.15.0 release (#998), which this branch is\nrebased onto.\n\n## Verification Impact\n\n- [x] `none`. `model-impact.py affected --base origin/main` reports \"No\nmapped verification impact\": the stream codec is unmapped.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (fallible reservation;\nfailure poisons the decoder)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes (a\n`**Pre-existing:**` Fixed entry)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull` (3963/3963), doctests, rustdoc with `-D warnings`,\nclippy, and `agent-preflight.py --full --auto-fix`.\n- Fresh-context review: 0 Critical or Major. It verified the capacity\narithmetic: no saturating operation can saturate, and\n`extend_from_slice` never reallocates. It also confirmed that every\nerror path still poisons and that the tests are not vacuous. Its Minors\nand Nits are addressed:\n- the docs scope the 2× bound to one frame and mention the capacity kept\nacross frames;\n  - the doc comment covers growing straight to a larger chunk;\n  - the doubling is now pinned by the growth-count bound;\n  - the release version is corrected (0.10.0).\n\n## Related Issues\n\nFixes #982\nRelates to #903, #983\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T09:49:49Z",
          "tree_id": "ce1c4280fabc793f12ba6eac6d04b4859fa189bd",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4b4143f9febe84112dbd077d817d77f06c275297"
        },
        "date": 1797156076095,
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
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 110,
            "range": "± 2",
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
            "range": "± 2",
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
            "value": 54,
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
            "value": 75,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 112,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 118,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 166,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 224,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 1",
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
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 137,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 154,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 183,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 223,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 263,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 316,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 168,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 215,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 299,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 402,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 60,
            "range": "± 2",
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
            "value": 386,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 640,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 973,
            "range": "± 21",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 556,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 499,
            "range": "± 16",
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
            "value": 68,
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
            "value": 24282,
            "range": "± 760",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 111494,
            "range": "± 2972",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 28793,
            "range": "± 544",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18271,
            "range": "± 319",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 152911,
            "range": "± 1693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 95814,
            "range": "± 6397",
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
          "id": "ad86e0edefb7f976b8c4a3b1fb7c01aeb19a6826",
          "message": "fix(codec): bound bounded-decode allocation by the bytes present (#983) (#1001)\n\n## Description\n\nFixes #983. `codec::decode_bounded*` relied on bincode's 64 MiB `Limit`\nto bound allocation from peer bytes, but two allocations escape it.\nThese are the decodes behind a hot-join `Config::State` snapshot, and\nevery bounded peer input and replay decode.\n\n**Reproduced on `main`, through the bounded decode a joiner uses for a\nsnapshot:**\n- **Owned strings and byte buffers.** Through serde, bincode decodes an\nowned `String` or byte buffer by claiming the declared length and\nrunning `vec![0u8; len]`, and only then reading. An 8-byte `String`\nprefix declaring 64 MiB − 8 (the most the limit admits after the prefix\nitself) allocated **67,108,947 bytes** before failing with\n`UnexpectedEnd`.\n- **Sequence and map size hints.** bincode never charges these lengths\nagainst the limit and reports them as size hints, which serde's visitors\npreallocate from (up to 1 MiB per container). A hand-written visitor may\npreallocate with no cap at all. A 720-byte `enum HostileNest { Leaf,\nNode(Vec<HostileNest>) }` blob, 60 levels each declaring 2^40 elements,\nallocated **62,913,691 bytes**.\n\nThe issue's own 8-byte example (`0x0400_0000`) is rejected by the limit,\nbecause the prefix's own 8 bytes push it over. The red test uses the\nlargest admitted length.\n\n**Fix, all in the depth-limiting serde wrapper\n(`src/network/codec_depth.rs`):**\n- **Strings and byte buffers.**\n- `deserialize_string` and `deserialize_byte_buf` now ask bincode for\nthe borrowed form (`deserialize_str`/`deserialize_bytes`). That form\nclaims the same length against the limit, then checks it against the\nbytes present without allocating.\n- Small adapters answer the visitor with the owned call it asked for:\n`visit_string(v.to_owned())` and `visit_byte_buf(v.to_vec())`. That is\nexactly the call bincode made before, so values, errors\n(`UnexpectedEnd`, UTF-8) and limit accounting are unchanged.\n- A deserializer that cannot borrow answers `deserialize_str` with\n`visit_string`, which passes through. Both callers decode from a slice.\n- **Size hints.**\n- One per-decode budget, the input's length capped at the limit, is\nshared by every sequence and map whose length comes from the input\n(`deserialize_seq`/`deserialize_map`).\n- The first `size_hint` call on such a container grants `min(declared,\nremaining)` and spends it. Later calls return bincode's live count of\nthe elements left, capped by that grant.\n- Tuple and struct field counts come from the type and pass through\nunbudgeted.\n- Every element with a non-empty encoding costs at least one input byte,\nso a valid value's hints are exact. A hint is advisory, so a smaller one\nchanges only preallocation.\n\n**Measured after the fix:**\n- The string prefix allocates 91 bytes (the error message).\n- The nested blob allocates 17,371 bytes: 720 granted elements of 24\nbytes, plus the error.\n\n**Hot path.** `decode_bounded_with_consumed` runs on every received\ninput. A release probe that warms an 8-peer mesh, driving the receive\ndecode of a serde-derived newtype input, links to a **byte-identical\nbinary** on `main` and on this branch, while the library rlibs differ.\nFor inputs that hold no sequence, string or byte buffer, the budget is a\ndead store and compiles away.\n\n**Docs.** Comments in `codec.rs` and `hot_join.rs` claimed every\ncontainer is charged `len * size_of` against the limit before\nallocating. They are corrected, along with the new\n`docs/threat-model.md` bullet and the CHANGELOG entry.\n\n**Not fixed here, filed as #1000 (pre-existing).** A sequence of\nempty-encoded elements still decodes once per declared entry. Examples\nare `()`, unit structs, and structs whose fields are all skipped. That\nis unbounded work from 8 bytes, but only for a `Config::State` holding\nsuch a sequence. The docs name the gap.\n\n**PLAN.md:** #983 is removed and the later items renumbered; #1000 is\nadded to the P3 follow-ups.\n\n## Red evidence\n\nEach of these fails on `main` and passes here:\n- `tests/allocation_contract.rs`,\n`hostile_snapshot_decodes_allocate_in_proportion_to_their_bytes`. It\nruns through the new `#[doc(hidden)] __internal::decode_bounded_state`,\nwhich forwards to the joiner's snapshot decode.\n- `hot_join_snapshot_string_prefix_allocation_ceiling`: on `main`,\n67,108,947 bytes against a ceiling of 512.\n- `hot_join_snapshot_nested_sequence_allocation_ceiling`: on `main`,\n62,913,691 bytes against `len × size_of + 512`.\n-\n`network::codec_depth::tests::size_hint_never_exceeds_the_input_length`:\non `main` a visitor saw `Some(1099511627776)` from 8 bytes; now\n`Some(8)`.\n-\n`network::codec_depth::tests::size_hints_share_one_budget_across_a_decode`:\non `main` both nested probes saw 2^40; now 22 and 0 of a 24-byte budget.\n\nRegression pins, which also pass on `main` and each catch a mutant of\nthis fix:\n- `repeated_size_hints_count_down_as_elements_are_read`: a visitor that\nasks again sees `[3, 2, 1, 0]`. It fails if the first grant is frozen\n(`[3, 3, 3, 3]`).\n- `type_sized_hints_pass_through_an_exhausted_budget`: a 3-field tuple's\nhint stays `Some(3)` after a sequence spent the budget. It fails if\ntuples are budgeted.\n- `owned_strings_and_byte_buffers_decode_exactly`:\n- visitors that implement only `visit_string`/`visit_byte_buf` still\nwork;\n  - invalid UTF-8 errors;\n  - a prefix past the input fails with `UnexpectedEnd`.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 📚 Documentation update\n- [x] 🧪 Test (adding or updating tests)\n\nThe bounded snapshot decode has shipped with hot-join, so this gets its\nown `**Pre-existing:**` entry under `### Fixed`. Wire bytes are\nunchanged, and no golden fixture moves.\n\n## Verification Impact\n\n- [x] `none`. `model-impact.py affected --base origin/main` reports \"No\nmapped verification impact\": the codec is unmapped.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new panics;\nmalformed input stays a recoverable `Err`)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes (a\n`**Pre-existing:**` Fixed entry)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n- `cargo tfull` (3968/3968), doctests, rustdoc with `-D warnings`,\nclippy, `agent-preflight.py --full --auto-fix`, and the allocation\ncontract with `--features hot-join`.\n- **Fresh-context review: 1 Major, fixed.** The first version froze the\nfirst size hint for the life of each container, while bincode's hint\ncounts down as elements are read. A visitor that asks again would have\nseen a stale count. The fix:\n  - type-sized tuples and structs are exempt;\n  - later calls return the live count capped by the grant;\n  - both behaviours are pinned by mutant-checked tests.\n- **Its Minors, also addressed:**\n- the truncated-prefix test now exercises the bytes-present check (not\nthe limit);\n  - the docs and changelog no longer overclaim, and they name #1000;\n  - the budget is capped at the limit for long replay slices;\n  - the comments record operation counts.\n- The reviewer verified that `String`, `Box<str>`, `Cow<str>`,\n`PathBuf`, `CString`, `serde_bytes::ByteBuf` and `bytes::Bytes` make\nidentical visitor calls. It also verified that the `&Cell` borrow is\nsound.\n\n## Related Issues\n\nFixes #983\nRelates to #903, #1000\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T10:16:00Z",
          "tree_id": "40721c5138a36e58d02cee861457a1a228ee143e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ad86e0edefb7f976b8c4a3b1fb7c01aeb19a6826"
        },
        "date": 1797157841430,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 3",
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
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 198,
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
            "range": "± 1",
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
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 137,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 281,
            "range": "± 4",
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
            "value": 343,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 529,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 160,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 175,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 203,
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
            "value": 331,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 416,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 474,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 572,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 749,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 392,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 439,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 618,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 790,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 144,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 440,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 757,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1039,
            "range": "± 31",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 853,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 820,
            "range": "± 18",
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
            "value": 39,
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
            "value": 350,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41168,
            "range": "± 225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 186142,
            "range": "± 839",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 47780,
            "range": "± 346",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31538,
            "range": "± 781",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 252610,
            "range": "± 1846",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 163569,
            "range": "± 709",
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
          "id": "e45821e86591510a71c82d55b8cc5d5f288cf777",
          "message": "fix(sessions): wait for a silent participant's verdict before failing a drop closed (#984) (#1005)\n\nFixes #984.\n\n## Problem\n\nA coordinated drop excuses a missing report or Ready only once its\nparticipant is locally unresponsive. For a silent peer, that means its\n`disconnect_timeout` verdict. The uncommitted deadline was a fixed two\nseconds, so a participant that went silent shortly before a removal\nbegan reached its verdict after the deadline. The whole reachable\nmajority then failed closed (`Synchronizing`, no `PeerDropped`) instead\nof removing the first peer and then the second.\n\n**Red on `main`**\n(`p2p_second_silent_participant_within_disconnect_timeout_does_not_halt_majority`,\nN=5, 5 s timeout, D isolated at 0 s, E at 3 s): A, B and C stay\n`Synchronizing`, with no `PeerDropped` for D or E and confirmed frame 4.\nOn this branch, all three certify D and then E and keep advancing.\n\n## Fix\n\n`coordinated_drop_deadline` keeps the two-second deadline (now\n`COORDINATED_DROP_OPERATION_DEADLINE`). It extends only when both of\nthese hold:\n\n1. the participants that can still answer form the quorum on their own.\nThose are this session, participants whose Ready already counts, and\nparticipants heard within the one-second grace;\n2. the coordinator or its fallback is among them, so someone can still\npick the cut.\n\nFor each remote participant that is running but silent for the grace,\nthe deadline extends to that participant's verdict plus one second. The\nextension is computed from its last receive time, so it is the same\nbefore and after the verdict fires. It is capped at `disconnect_timeout`\nplus one second after the attempt started.\n\n`drive_coordinated_drop` **latches** the latest extension granted to the\noperation (`CoordinatedDropState::latch_deadline`), as an absolute\ninstant. A fallback admission that moves `started_at` earlier still\npulls the base two-second deadline back to the first copy of the\nprepare, as before, but cannot shorten an extension already granted. A\nparticipant heard again, a reached verdict, or a quorum member's hiccup\ntherefore cannot pull the deadline back below the elapsed time. A late\ncommit keeps its attempt object, and so its commit rebroadcast, until\nthe latched deadline.\n\nAttempts that cannot commit keep the two-second deadline, such as either\nhalf of an even split, or an attempt whose coordinator and fallback are\nboth silent.\n\nWhile an attempt waits, the confirmed frontier stays held, as it did\nbefore. A long `disconnect_timeout` therefore lengthens that stall, up\nto `disconnect_timeout` plus one second; the user guide says so.\n\n## Safety\n\nThe deadline never creates a certificate or lowers the quorum. Commit\nstill needs `quorum` matching Ready transcripts.\n`CoordinatedPeerDrop.tla` models the timeout as nondeterministic ticks,\nso safety is unaffected and no spec change is needed. `model-impact.py\naffected` reports no mapped verification impact.\n\nA first draft extended unconditionally. It broke\n`p2p_n4_double_failure_certificate_partition_fails_closed` and\n`p2p_four_player_staggered_two_two_partition_certifies_neither_half`,\nbecause hopeless attempts waited out a 20 s timeout. The\nanswering-quorum gate restores both tests.\n\n## Tests\n\n| Test | Pins | Mutant that fails it |\n| --- | --- | --- |\n| `coordinated_drop_deadline_waits_for_a_silent_participants_verdict` |\n2 s when all are audible; 5 s for a participant silent 1 s before start\n| removing the cap |\n| `coordinated_drop_deadline_extension_is_capped` | silence after start\nis capped at 6 s | `min` → `max` |\n|\n`coordinated_drop_deadline_does_not_extend_without_an_answering_quorum`\n| two silent participants keep 2 s, and the drive fails closed |\ndropping the quorum gate |\n| `coordinated_drop_deadline_does_not_extend_without_a_driver` | N=7: a\nsilent fallback is waited for; a silent coordinator and fallback keep 2\ns | dropping the driver gate |\n|\n`drive_coordinated_drop_waits_past_two_seconds_for_a_silent_participant`\n| the attempt stays open at 2.5 s | removing the extension |\n|\n`drive_coordinated_drop_keeps_its_extension_when_the_silent_participant_is_heard_again`\n| the attempt stays open after everyone is heard again at 2.5 s, then\nfails closed at 5.1 s | removing the latch |\n|\n`drive_coordinated_drop_keeps_a_granted_extension_when_the_start_moves_earlier`\n| a backdated `started_at` keeps the granted end: open at 4.5 s, then\nclosed at 5.1 s | the round-1 duration latch |\n\nThe unit tests run on a manual clock, so a stalled runner cannot flip\nthem; the #781 flake class doesn't apply.\n\nThe integration test above is red on `main` and green here. It also\nasserts that D is certified at or after 7 s, past the old deadline, and\nbefore E.\n\n## Docs\n\nThe user guide, `remove_player` rustdoc, `docs/specs/api-contracts.md`\nand `docs/specs/consensus-posture.md` now describe the bounded\nextension. They also update the documented wait bound for a removal\naccepted before `Running`. There is a CHANGELOG `### Fixed`\n**Pre-existing:** entry. `PLAN.md` drops #984 and queues #1003 and #1002\nfrom this session's findings.\n\n## Review rounds\n\n- **Fresh-context review, before opening:** no Critical findings. The\nreviewer confirmed the deadline is read only to decide when to fail\nclosed, is never below 2 s, and leaves quorum and digest logic\nuntouched.\n- **1 Major, fixed in fd6bf24b:** the deadline was not monotone and\ncould collapse mid-wait. Fixed with the per-operation latch and pinned\nby the heard-again test.\n- **Minors fixed:** late commits closed immediately, now covered by the\nlatched committed close; stale no-donor and changelog wording; the\nwall-clock test fixture; the misplaced #781 doc comment; the integration\ntest's ordering and timing assertions.\n- **Minor filed as #1004:** the fallback's `Timeout` abort is\nauthoritative at the coordinator itself. Before this change that was\nharmless; now it can cap the coordinator's extension, which is liveness\nonly and no worse than `main`.\n- **OpenAI review, round 2 (CI round 1 green, 43 passed):** 1 finding,\nlabelled major. Backdating `started_at` shortened a latched duration.\nValid; fixed in 0734d63f by latching the extension as an instant; thread\nresolved. This push is CI round 2.\n- **Minor kept, and why:** the answering count ignores relayed reports.\nThat is conservative: a participant reachable only through the relay\ndoesn't enable an extension.\n\n## Validation (final tree, 0734d63f)\n\n| Check | Result |\n| --- | --- |\n| `cargo fmt --all -- --check` | OK |\n| `cargo c` (clippy, workspace) | OK |\n| `cargo tfull --no-fail-fast` | 3976 passed |\n| `cargo test --doc` | OK |\n| `cargo doc` (`-D warnings`, private items) | OK |\n| `agent-preflight.py --full` | passed |\n| `model-impact.py affected` | no mapped verification impact |\n| Changelog release-ready check | longest entry 267 chars |\n| `check-plan-hygiene.py` | OK |\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T11:23:18Z",
          "tree_id": "28c3bf97111f002a67d51dcf0af590335b7ec9bf",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e45821e86591510a71c82d55b8cc5d5f288cf777"
        },
        "date": 1797161697364,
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
            "value": 79,
            "range": "± 4",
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
            "value": 29,
            "range": "± 0",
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
            "value": 42,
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
            "value": 37,
            "range": "± 1",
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
            "value": 56,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 62,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 117,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 119,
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
            "value": 224,
            "range": "± 6",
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
            "value": 72,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 114,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 133,
            "range": "± 11",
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
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 265,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 310,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 172,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 226,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 299,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 401,
            "range": "± 9",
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
            "value": 81,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 382,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 623,
            "range": "± 61",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 957,
            "range": "± 12",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 580,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 541,
            "range": "± 16",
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
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24875,
            "range": "± 345",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 112001,
            "range": "± 2506",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29641,
            "range": "± 164",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18690,
            "range": "± 167",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 156751,
            "range": "± 4895",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 97049,
            "range": "± 1168",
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
          "id": "948ae6ac0d9a4d07fed0f7841bdce9f586032f58",
          "message": "fix(sessions): corroborate an unseen drop commit against epoch members (#985) (#1007)\n\nFixes #985.\n\n## Problem\n\nPrepares and reports skip removal targets. A still-running target\ntherefore never sees its own removal operation and handles the\ncertificate as an *unseen* commit.\n`coordinated_drop_unseen_commit_corroborated` required `if\nself.num_players <= 2 { 1 } else { 2 }` distinct sources, which counts\nconfigured roster slots, not voters.\n\nWith a three-slot roster whose epoch has two members, the target hears\nthe commit from only one survivor. That happens after a certified drop,\nor with a reserved hot-join slot. The target ignored every copy and kept\nrunning on a history that had already dropped it until its own\n`disconnect_timeout`, and the survivor never got a `TargetAck`.\n\n**Red on `main`**\n(`p2p_removed_target_learns_its_removal_when_one_survivor_remains`): A\nand B certify C's removal, then A alone removes B. A drops B within 50\nms, while B stays `Running` for the whole 3 s window. On this branch B\nfails closed within one poll of A's commit.\n\n## Fix\n\nThe threshold now counts the other members of the current membership\nepoch (`coordinated_drop_membership_epoch`: one representative per\nendpoint, minus certified-dropped and reserved slots):\n- at most one other member: one source is enough;\n- otherwise: two sources, as before.\n\nThe fresh review found that a lowered threshold must not accept *any*\nsource. A source now counts only if it is another epoch member, at both\ncall sites. Otherwise a reserved hot-join joiner whose link is already\nrunning could halt a member alone with a forged commit; on `main` that\ntook two sources. Certified-dropped endpoints are already limited to\n`TargetAck` by the protocol state filter, but the membership check\ncovers them too. Recorded sources are recounted against the current\nepoch on every copy, so a source certified dropped after it was recorded\nstops counting.\n\n## Tests\n\n| Test | Pins | Red when |\n| --- | --- | --- |\n| `p2p_removed_target_learns_its_removal_when_one_survivor_remains`\n(integration) | B fails closed within 1 s of A's sole certificate | on\n`main` |\n| `unseen_commit_needs_one_source_when_one_other_member_remains` | one\nmember source removes the target, and it sends `TargetAck` | on `main` |\n| `unseen_commit_still_needs_two_sources_with_two_other_members` |\ncontrol: a 3-member epoch still needs two | (passes on `main`) |\n| `unseen_commit_ignores_a_certified_dropped_source` | a non-member\nalone cannot halt | membership check removed |\n| `unseen_commit_ignores_a_reserved_joiner_source` (`hot-join`) | a\nreserved joiner alone cannot halt; the member alone can | membership\ncheck removed |\n| `unseen_commit_drops_a_source_that_left_the_epoch` | a recorded source\nlater certified dropped no longer corroborates | recount removed |\n\n## Review\n\n- **Fresh-context review, before opening:** 1 Major, fixed as above (a\nnon-member single source). The reviewer confirmed the call site fails\nclosed and acks both with and without another active attempt. The extra\n`Vec` per unseen commit is bounded by the 256-message per-endpoint poll\ncap and the `num_players` journal.\n- **OpenAI review, round 2 (CI round 1 green, 43 passed):** 1 finding,\nlabelled major. Recorded sources could outlive their epoch membership.\nValid; fixed in 0e7b9685 with a recount and a red-first test; thread\nresolved. This push is CI round 2.\n- **Minor filed as #1006:** reserved-slot timing during N-peer\nreactivation makes the epoch helper's \"configuration fact\" comment\ninaccurate. That predates this change.\n\n## Validation\n\nFinal tree 0e7b9685, rebased on #1005:\n\n| Check | Result |\n| --- | --- |\n| `cargo fmt --all -- --check` | OK |\n| `cargo c` (clippy, workspace) | OK |\n| `cargo tfull --no-fail-fast` | 3982 passed |\n| `cargo test --doc` | OK |\n| `cargo doc` (`-D warnings`, private items) | OK |\n| `agent-preflight.py --full` | passed |\n| `model-impact.py affected` | no mapped verification impact |\n| Changelog release-ready check | longest entry 267 chars |\n| `check-plan-hygiene.py` | OK |\n\n`PLAN.md` drops #985 and lists #1004 and #1006 under the P3 follow-ups.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T11:42:58Z",
          "tree_id": "542091c4b10aa79480cc78749effc310a38b8e8e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/948ae6ac0d9a4d07fed0f7841bdce9f586032f58"
        },
        "date": 1797162971937,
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
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 124,
            "range": "± 19",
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
            "value": 187,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 271,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 351,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 503,
            "range": "± 12",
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
            "value": 171,
            "range": "± 2",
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
            "value": 272,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 330,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 407,
            "range": "± 7",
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
            "value": 572,
            "range": "± 10",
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
            "value": 324,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 426,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 608,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 798,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 144,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 429,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 708,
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
            "value": 864,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 815,
            "range": "± 79",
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
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 351,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41371,
            "range": "± 296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 185336,
            "range": "± 700",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 47944,
            "range": "± 202",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31603,
            "range": "± 764",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 251281,
            "range": "± 1922",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 162540,
            "range": "± 688",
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
          "id": "c4e5e535286ceed6fbbea79e293e2485db005c73",
          "message": "test: fix the red main from #1001 (i686 hint tests, missed mutants) (#1008) (#1009)\n\nFixes #1008.\n\nMain has been red since ad86e0ed (#1001). This is a test-only change; no\nproduction code changes.\n\n## 1. i686 cross-arch lane (CI - Rust, runs 49097763764 and e45821e8's)\n\nThree #983 size-hint tests declared a sequence length of 2^40. A 32-bit\n`usize` cannot hold that, so bincode returned `OutsideUsizeRange` before\nany hint was offered. Rejecting the length is correct behaviour; the\ntests just weren't portable.\n\nThey now declare `u32::MAX` elements, which is still far above the input\nlength on every target, so each test still shows the hint being clamped\nrather than rejected. The expected values are unchanged.\n\nThe nested row in `tests/allocation_contract.rs` used the same literal.\nOn 32-bit it would have passed without testing anything, so it is\nchanged too. CI runs that row on 64-bit hosts only.\n\nReproduced locally with `--target i686-unknown-linux-gnu`: the three\ntests failed before this change and pass after it.\n\n## 2. Mutation lane: missed mutants in main's diff scopes\n\n| Source run | Missed mutant | New test that kills it |\n| --- | --- | --- |\n| ad86e0ed push (#1001) | `depth + 1` → `- 1` / `* 1` in `visit_some`; →\n`* 1` in `visit_newtype_struct`, `visit_seq`, `visit_map` (5) |\n`each_nesting_path_charges_one_level` |\n| #1005 merge group | `==` → `!=` in `latch_deadline`'s per-operation\nguard | `latch_deadline_keeps_the_latest_grant_per_operation` |\n| #1005 merge group | `<` → `<=` in `silence_verdict_due` |\n`silence_verdict_due_counts_exactly_min_silence_as_silent` |\n| #1007 merge group, 948ae6ac push | `\\|\\|` → `&&` in the early\nnon-member return of `coordinated_drop_unseen_commit_corroborated` |\njournal-empty assertions in\n`unseen_commit_ignores_a_certified_dropped_source` and\n`unseen_commit_ignores_a_reserved_joiner_source` |\n\n- **Depth increments:** these are older lines next to #1001's edits. The\ndecode-depth limit is the decoder's stack-overflow guard, but the\nexisting recursive fixtures mostly cross two serde paths per level and\nnest well past the limit. If one path stopped counting, the other still\ntripped the guard. The new fixtures are transparent option, sequence and\nmap chains plus a named newtype chain, so each one exercises a single\npath. An `assert_depth_boundary` helper checks that the deepest accepted\nvalue decodes, that one level more is rejected, and that the rejected\nblob is well formed without the guard. The measured boundaries at limit\n6 are option 6, sequence 5, map 5 and newtype 2, and comments explain\neach.\n- **Latch:** the existing tests only let an extension fall back to the\nbase, which skips the latch's max. The new test shrinks an extension\nfrom 5 s to 3 s, which stays above the base, then switches operation.\n- **Early return:** the #1007 recount already refuses non-member sources\nas corroboration. The early return also keeps their copies out of the\nunseen-commit journal, which is capped at `num_players` and evicts its\noldest entry. The tests now assert that the journal stays empty.\n\nAll eight mutants were applied locally, and each fails its test.\n\n## Review\n\nFresh-context review: no Critical or Major findings. The reviewer re-ran\nthe five depth mutants, which were all killed. It also confirmed that\nthe `visit_enum` increment is already pinned exactly by `Nest`, that\n`u32::MAX` reaches the hint on i686 under bincode's fixint length path,\nthat the allocation-contract ceiling comments still hold, and that\nlittle-endian blobs are consistent with the codec config on s390x. Three\ncomment Minors were fixed. The review predates the last two commits,\nwhich only add tests.\n\n## Validation (final tree 4f634af2)\n\n| Check | Result |\n| --- | --- |\n| `cargo fmt --all -- --check` | OK |\n| `cargo c` | OK |\n| `cargo tfull --no-fail-fast` | 3985 passed |\n| `cargo test --doc` / `cargo doc` (`-D warnings`) | OK |\n| `agent-preflight.py --full` | passed |\n| i686: `codec_depth`, `latch_deadline`, `silence_verdict`,\n`unseen_commit` | 18 passed |\n| i686 + `hot-join`: `allocation_contract` | passed |\n\nNo CHANGELOG entry, since nothing user-facing changes.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T12:15:40Z",
          "tree_id": "80d6428fef061d1b40a1aaded1bfc3d05bd06f04",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c4e5e535286ceed6fbbea79e293e2485db005c73"
        },
        "date": 1797164957060,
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
            "value": 17,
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
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 115,
            "range": "± 3",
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
            "value": 21,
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
            "value": 23,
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
            "range": "± 0",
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
            "value": 61,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 79,
            "range": "± 1",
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
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 163,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 239,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 59,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 140,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 163,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 181,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 225,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 264,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 324,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 177,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 230,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 331,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 414,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 85,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 405,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 660,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 981,
            "range": "± 37",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 549,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 503,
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
            "range": "± 3",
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
            "value": 25097,
            "range": "± 282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 113170,
            "range": "± 675",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29074,
            "range": "± 188",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 19417,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 158283,
            "range": "± 885",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 101393,
            "range": "± 989",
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
          "id": "683c9d658adb91297053a2d1ccd38870350576dc",
          "message": "fix(sessions): fail closed on uncertified disconnect gossip (#1003) (#1010)\n\nFixes #1003. **P0: running peers could confirm divergent inputs.**\n\n## Problem\n\n`update_player_disconnects` folds every running endpoint's gossiped\nconnect-status. A running endpoint can report a slot disconnected while\nno coordinated-drop state covers that slot, meaning there is no live\nattempt, deferred prepare, queued or halted target, or committed fence.\nA `ContinueWithout` session then adopted the drop. It froze the slot at\nits own queue-min with **no certificate**, emitted `PeerDropped`, and\nkept running.\n\nA peer that calls the public legacy `disconnect_player` halts, but it\nkeeps polling and gossiping its status. With ordinary packet loss (its\nGoodbyes lost), that gossip alone drove the adoption. The repro uses\nonly the public API and blocked links:\n\n| Test | Before (on `main`) |\n| --- | --- |\n| `p2p_uncertified_gossip_adoption_fails_closed_instead_of_diverging`\n(N=3) | Kicked owner Y and adopter Z both `Running`. Slot Y for frames\n6–10 reads `1100..1104` on Y and `1005` (frozen) on Z. |\n| `p2p_n4_uncertified_relay_adoption_does_not_diverge_survivors` (the\n`DoubleFailureRelay` trace shape) | Survivors B and C confirm slot D as\n`3005` (frozen) on B and as D's real `3100..` on C, for frames 6–13. |\n| `p2p_uncertified_gossip_adoption_control_with_goodbye_delivered` |\nControl: the delivered Goodbye makes Y certify a removal of X first, and\nnothing diverges. |\n\nThe relay-topology gate (`>= 2` running remotes) is not the cause.\n- The N=3 case has no relay.\n- In an N=4 variant where B→C passes only `FloorRequest`s, the\ndivergence persists even with the floor round engaged at a single\nrunning remote, because C's floor for D is its own receipt.\n\n## Fix\n\nA first-time propagated adoption (`DisconnectEventPolicy::Emit`) now\nuses `DisconnectBehavior::Halt`. The adopter fails closed, emits\n`Disconnected` rather than `PeerDropped`, and skips the hot-join rearm,\nexactly as the legacy caller that produced the gossip does.\n- **Certified drops are unaffected.** They are skipped before the fold\nthrough their live attempt or committed fence.\n- **`Suppress` is unchanged.** It lowers a freeze the session already\nholds and keeps the configured behaviour.\n\nThis follows the membership posture, which is CP and fail-closed: a slot\nnever freezes from gossip alone. Routing gossip into a coordinated drop\nwould be the higher-availability alternative. It would need its own\nwitness and quorum, which is not available to a peer that only hears the\nclaim second-hand.\n\n**Behaviour change for `ContinueWithout` users of the legacy\n`disconnect_player`:** peers that learn of such a kick only from gossip\nnow halt instead of continuing. `remove_player` remains the way to drop\na peer and keep the mesh running. Both points are now stated in the\n`disconnect_player` and `DisconnectBehavior::ContinueWithout` docs.\n\n`same_advance_propagated_prune_resets_the_floor_round_before_the_fold`\nexercised exactly this uncertified prune. It now asserts that the\nadvance fails closed, that B is pruned, and that confirmation does not\nmove.\n\n## Model\n\n`pessimistic_floor_relay_topology`'s soundness note cited\n`DoubleFailureRelay.tla`. That model freezes locally without\ncertificates, and with the gate added it fails at N=4, as recorded on\n#1003. The note now says so: production no longer freezes a slot from\ngossip alone, but the model does not describe that certificate-only\nregime yet. That model is #995's prerequisite, and PLAN is updated.\n\n## Tests and review\n\n- **Red first:**\n`p2p_uncertified_gossip_adoption_fails_closed_instead_of_diverging` and\n`p2p_n4_uncertified_relay_adoption_does_not_diverge_survivors` fail on\n`main`. With the fix they also assert that the adopters fail closed and\nemit no `PeerDropped`. The control asserts that Z stays `Running` and\ndrops X through the certificate.\n- **Telemetry:** the new halt reports a `Warning` `NetworkProtocol`\nviolation that names uncertified gossip, so an application can tell why\nit halted. The violation-site baseline is updated.\n- **Fresh-context review: 0 Critical, 0 Major.**\n- The reviewer instrumented the propagated path across the full suite\nand the nightly removal and census simulations. `Emit` fired only in\ntests that kick with the legacy API or plant uncertified state, never in\ncertified removals.\n- The reviewer traced the race where gossip arrives before a commit. A\nparticipant's status flips only inside `coordinated_drop_apply_commit`,\nwhich sets the fence in the same call. A participant that never saw the\noperation already fails closed once the commit is corroborated, so the\nnew halt only arrives earlier.\n- **Fixed Minors:** outcome assertions in both multi-peer tests; the\nadapted test renamed to\n`same_advance_uncertified_propagated_prune_fails_closed_before_confirming`,\nwith the verification-manifest entry updated; docs scoped to \"newly\nfreezes a live slot\" and to remote players; the stale reactivation-floor\ncomment; the telemetry above.\n  - **Noted, not changed here:**\n- If the certified prepare reaches a third peer only after the legacy\ncaller's gossip, that peer fails closed too. A legacy kick under\n`ContinueWithout` may therefore halt the whole mesh, which is the CP\noutcome.\n- Two documented residuals still adjust an existing freeze from gossip\nwithout a certificate: `Suppress` lowering an unfenced freeze, and\n`converge_reserved_slot_freeze` after an aborted reactivation. Both are\noutside this change.\n\n## Validation (final tree, rebased on c4e5e535)\n\n| Check | Result |\n| --- | --- |\n| `cargo fmt --all -- --check` | OK |\n| `cargo c` | OK |\n| `cargo tfull --no-fail-fast` | 3988 passed |\n| `--workspace --features tokio,json,hot-join` | 3989 passed |\n| `cargo test --doc` / `cargo doc` (`-D warnings`) | OK |\n| `agent-preflight.py --full` | passed (after the manifest rename and\nviolation baseline) |\n| `model-impact.py affected` | no mapped verification impact |\n| Changelog release-ready check / `check-plan-hygiene.py` | OK |\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T13:02:05Z",
          "tree_id": "58c01f7b4295bc70c2367688c4281003d2aec34a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/683c9d658adb91297053a2d1ccd38870350576dc"
        },
        "date": 1797167652437,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 1",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 109,
            "range": "± 2",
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
            "value": 37,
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
            "value": 51,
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
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 116,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 116,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 170,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 231,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 76,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 62,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 90,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 130,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 151,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 183,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 210,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 248,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 307,
            "range": "± 5",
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
            "value": 203,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 295,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 378,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 58,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 374,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 607,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 912,
            "range": "± 16",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 532,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 495,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 10,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 64,
            "range": "± 0",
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
            "value": 23672,
            "range": "± 701",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 106109,
            "range": "± 2494",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29108,
            "range": "± 440",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18156,
            "range": "± 340",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 156437,
            "range": "± 1856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 95354,
            "range": "± 2272",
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
          "id": "8b47d363abf98925aaea218f871e6763373399aa",
          "message": "fix(codec): offer no size hint for input-sized sequences and maps (#1002) (#1012)\n\nFixes #1002.\n\n## Problem\n\n#983 capped each input-sized sequence or map's `size_hint()` at a\nper-decode budget of `bytes.len()` *elements*. A serde visitor reserves\n`count * size_of::<T>()` bytes, so one granted element of a large type\nreserves its whole in-memory size before any of it arrives.\n\nThe new red row `hot_join_snapshot_wide_element_allocation_ceiling`\ndecodes a 48-byte snapshot: four nested `Vec`s whose elements are 32\nKiB. On main it reserves **1,540,563 bytes**.\n\n## Fix\n\n- **No hint for input-sized containers.** `deserialize_seq` and\n`deserialize_map`, whose length comes from the input, now offer **no**\nsize hint. Visitors grow as elements actually decode, with amortized\nlinear copying.\n- **Type-sized hints unchanged.** Tuple, tuple-struct, struct and\nenum-variant field counts come from the type and pass through exactly as\nbefore.\n- **Budget removed.** The per-decode budget and its plumbing are gone:\n`Limits.hints`, the `Hint` memo, the `hint_budget` parameter and the\nwrapper lifetime.\n\n| Row | main (#983) | this PR |\n| --- | ---: | ---: |\n| nested sequences (60 levels) | 17,371 B | 91 B (the error message) |\n| wide 32 KiB elements (4 levels) | 1,540,563 B | 91 B |\n\nBoth ceilings are tightened to 4 ops / 512 bytes.\n\n## Performance\n\n- **Timing.** An 8.7 MB snapshot (a 1M-element `Vec<u64>`, a 64 KiB\n`Vec<u8>` and 50k tuples) decodes in **1.03 ms vs 0.95 ms** on main\n(best of 15, release).\n- **Why it is small.** serde already capped preallocation at 1 MiB per\ncontainer, so large containers were doubling on main as well. Only\ncontainers under 1 MiB lose their exact preallocation.\n- **Memory.** Those containers can now keep up to about 2× their length\nin capacity in the decoded state, plus a short regrowth peak.\n- **Scope.** This is a one-time hot-join decode. No hot path is\naffected: per-frame input, replay and hot-join input decodes all decode\n`Config::Input`, which is `Copy` and so holds no heap containers.\n\n## Scope and residuals\n\n- **#1000 still applies.** A sequence of empty-encoded elements decodes\nonce per declared entry.\n- **Element size comes from the type.** A decoded element's in-memory\nsize comes from its type, whatever its encoded size. A `Vec<Option<[u8;\n65536]>>` of `None`s still costs 64 KiB per input byte. That is the\nuser's type choice, not a hint.\n- **Hand-written visitors.** A hand-written `Deserialize` that allocates\nfrom its own reading of the bytes is out of scope, as the docs already\nsaid.\n\n## Validation\n\n- **Full tier:** fmt, clippy, `cargo tfull` (3987 passed), doctest, doc,\n`agent-preflight --full`.\n- **hot-join workspace:** 3988 passed.\n- **i686:** the `codec_depth` tests pass.\n- **Mutants:** an \"always `None`\" mutant and an \"always pass-through\"\nmutant of `container_size_hint` are killed.\n- **No mapped model impact.**\n- **Fresh-context review (round 1):** 0 Critical, 0 Major.\n- It checked `sized_by_input` on every deserializer path, including\ntuple-in-seq and seq-in-tuple.\n- It confirmed serde's no-hint growth is geometric for `Vec`,\n`VecDeque`, `HashMap` and `BTreeMap`.\n- It instrumented both rows at 91 bytes, and confirmed that any\nnon-`None` hint breaks them.\n- Its doc Minors (stale #983 budget wording, and an overclaim about\nreservations being backed by bytes) are fixed in 31e22fe1.\n  - Not changed: `Limits` now wraps only `depth` (nit).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T13:41:27Z",
          "tree_id": "80e234a633c99ee8f4d5122da8383fede7b9c0cf",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/8b47d363abf98925aaea218f871e6763373399aa"
        },
        "date": 1797170130355,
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
            "value": 105,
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
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 179,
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
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 2",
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
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 81,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 108,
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
            "value": 174,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 219,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 189,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 270,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 432,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 94,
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
            "value": 137,
            "range": "± 1",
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
            "value": 230,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 293,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 331,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 401,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 536,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 248,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 341,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 511,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 664,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 556,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 945,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1386,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 22,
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
            "value": 763,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 760,
            "range": "± 15",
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
            "value": 99,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 325,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37829,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 173090,
            "range": "± 736",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 44999,
            "range": "± 195",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 29169,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 243343,
            "range": "± 725",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 148986,
            "range": "± 1185",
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
          "id": "286903337d181667904282bb6a5a4289c9100aab",
          "message": "test(codec): size the frame-decoder growth test for Miri (#1011) (#1013)\n\nFixes #1011.\n\n## Problem\n\nSince #999, every `CI - Rust` run on main, and every merge-group run,\nends `cancelled`.\n- **Which shards:** `Miri (Linux - network)` and `Miri (Windows -\nnetwork)` hit their 30-minute job timeout.\n- **Which test:** `frame_decoder_grows_payload_with_delivered_bytes`\nfeeds a 1 MiB frame in 1 KiB chunks.\n- **Why:** under Miri its cost grows faster than linearly, while the\nnative run is linear (58 ms at 1 MiB).\n\n| payload | Miri time per seed |\n| ---: | ---: |\n| 1 KiB | 1.4 s |\n| 4 KiB | 4.5 s |\n| 16 KiB | 21 s |\n| 64 KiB | 114 s |\n\nExtrapolated, 1 MiB takes about 55 minutes per seed. The Linux shard\nruns two seeds.\n\n## Fix\n\n- **Payload size:** under `cfg!(miri)` the frame is 16 KiB; native runs\nkeep 1 MiB.\n- **Growth bound:** derived from the chunk count as `ilog2(chunks) + 4`.\nDoubling takes `log2 + 2` growths.\n  - Natively at 1 MiB: 12 growths against a bound of 14.\n  - Under Miri at 16 KiB: 6 against 8.\n- Per-chunk exact growth takes 17 at 16 KiB, so the test still fails it.\n- **Why 16 KiB, not the issue's 32 KiB:** 16 KiB still tells doubling\nfrom per-chunk growth, at half the Miri time.\n- **Coverage kept:** unlike `#[cfg_attr(miri, ignore)]`, Miri still\nexercises the growth path.\n\n## Scope\n\n- **macOS core is a separate case.** `Miri (macOS - core)` also runs\n`network::`. It timed out intermittently before #999, and this change\nwill not make it reliable alone; #1011 tracks it.\n- **Proof is post-merge.** The Miri shards are not required checks and\ndo not run on pull requests, so this PR's merge-group run is the proof.\nI'll check the Linux and Windows network shard times after merging.\n\n## Validation\n\n- **Full tier:** fmt, CI's all-features clippy, `cargo tfull` (3988\npassed), doctest, doc, `agent-preflight --full`. No mapped model impact.\n- **Under Miri** (`-Zmiri-many-seeds=0..2\n-Zmiri-symbolic-alignment-check`): the test passes in 40 s and 38 s per\nseed. Every `frame_decoder_*` test finishes in 53 s for one seed.\n- **Fresh-context review:** 0 Critical, 0 Major.\n- It checked mutants of `reserve_payload`. Exact-`needed` growth and\nadd-2 growth both fail at 16 KiB, with 17 growths.\n- 1.5x growth passes at 16 KiB, but the native 1 MiB run rejects it with\n18 growths. Mutation testing runs natively.\n- Capacity is deterministic: `grow_exact` stores the requested capacity,\nnot the allocator's.\n  - It passes natively and on i686.\n  - Its comment Minors are fixed.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T13:53:59Z",
          "tree_id": "334cd8fe41e3620ede0d0c9eeee2022bef0aa3f6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/286903337d181667904282bb6a5a4289c9100aab"
        },
        "date": 1797170741468,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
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
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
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
            "value": 72,
            "range": "± 0",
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
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 191,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 230,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 391,
            "range": "± 3",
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
            "value": 101,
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
            "value": 147,
            "range": "± 2",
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
            "value": 248,
            "range": "± 0",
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
            "value": 354,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 491,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 316,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 458,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 584,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 87,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 117,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 365,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 593,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 847,
            "range": "± 18",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 693,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 668,
            "range": "± 9",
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
            "value": 33,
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
            "value": 291,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 31766,
            "range": "± 162",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 147460,
            "range": "± 957",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 37684,
            "range": "± 254",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24100,
            "range": "± 202",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 203914,
            "range": "± 928",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 127443,
            "range": "± 671",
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
          "id": "89592018478a6e00f1ea7da64cbb0e9e714577d8",
          "message": "fix(sessions): settle the advance error paths that drop a save or export stale checksums (#933) (#1014)\n\nFixes #933.\n\n#918 made a P2P advance fail closed when it returns `Err` after a\n**completed rollback**. This PR closes the three related error paths\n#933 lists. Each is reachable only through an internal-invariant break\nor a transient assembly failure, so this is P3 hardening, red test\nfirst.\n\n## 1. P2P Sparse: a dropped save was never requested again\n\n- **Bug:** `save_current_state` moves `last_saved_frame` as it builds\nthe `SaveGameState` request. When the advance then failed without a\nrollback, the `Err` dropped that request, yet `last_saved_frame` still\nnamed the frame.\n- The Sparse retry saw `current - last_saved == 0` and never\nre-requested the save.\n- A later misprediction rolled back to a cell the application never\nwrote, returning `WrongSavedFrame` on every advance while the session\nstayed `Running`.\n- **Fix:** `last_saved_at_entry` is captured before the request vector\nis built. The non-rollback branch of `fail_closed_if_rollback_dropped`\nrestores it through `SyncLayer::forget_dropped_saves`.\n- Every request is dropped on that path, so no save the application\nnever performed counts.\n  - `current_frame` did not move, so INV-8 holds.\n- **Test:**\n`failed_input_assembly_after_a_sparse_save_requests_the_save_again`. It\nuses a one-local-player Sparse session with input delay 1, so the save\nbranch runs without a rollback.\n\n## 2. P2P: mispredicted replay checksums after a #918 halt\n\n- **Bug:** the advance records confirmed frames after its rollback, and\nrefreshes their checksums only once the application has executed the\nrollback's saves. After a fail-closed halt those saves never run, yet\n`take_replay` and `into_replay` still re-read the cells, which hold the\nmispredicted states.\n- **Fix:** the fail-closed branch now clears the recorder's checksums\nfrom the pending refresh frame through the last recorded frame, floored\nat the re-simulation window (`replay_refresh_window_floor`, factored out\nof `finalize_pending_replay_checksums`). Playback does not validate a\nframe without a checksum.\n- **Test:**\n`halted_rollback_does_not_export_speculative_replay_checksums`. Frames 0\nand 1 keep their checksums; frames 2 and 3 carry none.\n\n## 3. SyncTest tail: a failed final assembly left the frame partly\napplied\n\n- **Bug:** the frame's inputs were queued, the staged inputs cleared and\nits save pushed before the final assembly.\n- **Fix:** a failed assembly now restores `last_saved_frame`, and the\nstaged inputs are cleared only after the assembly succeeds.\n- A retry re-adds them. The queue keeps the values already added for the\nframe, as a P2P retry must after sending them to peers.\n- The check-distance rollback that the `Err` drops is harmless here: the\napplication never loaded, and its cells already hold those frames.\n- **Test:** `failed_tail_input_assembly_keeps_the_frame_retryable`.\n\n## Validation\n\n- **Red first:** each test failed before its fix. For item 1 there were\ntwo independent failures: `last_saved_frame` was 4 for the dropped save,\nand the retry requested no save. For item 3, the exported checksums were\n`[Some(0), Some(0)]` instead of `None`. For the SyncTest tail,\n`last_saved_frame` was 6 instead of 5.\n- **Full tier:** fmt, CI's all-features clippy, `cargo tfull` (3991),\ndoctest, doc, `agent-preflight --full`.\n- **hot-join workspace:** 3991 passed.\n- **Model impact:** no mapped verification impact.\n- **Changelog and PLAN:** CHANGELOG entry added; PLAN drops #933.\n- **In-diff mutants (cargo-mutants, targeted):** 4 caught; 1 unviable\n(`forget_dropped_saves -> ()` leaves its parameter unused). The one\nmissed mutant, `replay_refresh_window_floor -> Default`, is killed by\n`replay_checksum_settling_stops_at_the_resimulation_window`, which\ncovers a pending frame below the window for both the refresh and the\ndiscard.\n- **Fresh-context review (round 1):** 0 Critical, 0 Major.\n- Reverting each fix makes its test fail. Reverting only the\n`fill(None)` move also fails.\n- INV-8 holds, the halt is terminal, and EveryFrame and checksum cells\nare unaffected.\n  - Its Minors are fixed in the docs:\n    - the checksum discard is conservative from the load target;\n- in Sparse mode the restore can leave `last_confirmed_frame` above\n`last_saved_frame` until the retry saves again, and a gossip-lowered\nretry behaves as before;\n- the spectator flush can drop only the frame-0 save, which re-pushes\nitself;\n- SyncTest's public `add_local_input` docs now state that the retry\nsimulates the queued values;\n    - the CHANGELOG and PLAN wording.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T14:37:16Z",
          "tree_id": "123cd1bef06e2d396a732b669252506bb3dc9a72",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/89592018478a6e00f1ea7da64cbb0e9e714577d8"
        },
        "date": 1797173444880,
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
            "value": 23,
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
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 72,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 92,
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
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 201,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 251,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 396,
            "range": "± 11",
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
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 129,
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
            "value": 206,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 275,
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
            "value": 356,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 506,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 280,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 328,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 457,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 582,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 0",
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
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 644,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 858,
            "range": "± 48",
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
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 668,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 638,
            "range": "± 24",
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 291,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 31919,
            "range": "± 125",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 147106,
            "range": "± 582",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 38834,
            "range": "± 297",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 23810,
            "range": "± 103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 209123,
            "range": "± 10457",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 128707,
            "range": "± 872",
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
          "id": "2b5aa5fd95ced9f0556776271a3c9234b5d14e92",
          "message": "fix(sessions): stop the double-failure floor round once a drop settles (#995) (#1017)\n\n## Summary\n\nCloses #995. After any drop, a pruned endpoint stays in `remotes`, so\nthe double-failure floor round ran for the rest of the session: one\n`FloorRequest`/`FloorReply` per relay per frame plus the round fold. The\nrelay gate (`relay_topology_visiting_fold_endpoints`) now also requires\nthat some drop is unsettled. A pruned endpoint stops counting once its\nslots are committed under a quorum certificate and mesh-agreed. Any\nrunning relay that reports a disconnect not settled here keeps the round\non, and a later prune re-engages it exactly as a first prune does.\n\n## Model first\n\n- `specs/tla/RelayDisengage.tla` models the certified regime (#1010):\nstrict-majority certificates, the cut at the quorum's maximum receipt,\n`held_at`, timeout quorum, fail-closed halts. `GateOnlyLowersTarget`\nshows every gate only lowers the target below `Off`, and\n`RelayDisengage_Off.cfg` passes, so the floor round is not needed for\nsafety once every running freeze is certified. `_UncertifiedFreeze`\ndiverges whatever the gate.\n- `DoubleFailureRelay.tla` gains three modes for the uncertified regime:\nthe rule, plus the two mutations from the issue (mesh agreement alone;\nno commit conjunct). Both mutations are enforced expected violations of\n`NoConfirmedDivergence`.\n- All are registered in `scripts/verification/verify-tla.sh` and the\nverification manifest.\n\n## Production\n\n- `every_drop_settled`: let S be the committed, locally disconnected\nslots. The drops are settled when every pruned endpoint's slots are in S\nand every running, non-reserved relay reports exactly S disconnected.\nThis is slightly stricter than the modeled rule.\n- `UdpProtocol::peer_disconnected_count` is an exact count kept at every\nwrite to the cached view. Checked builds (debug or `paranoid`) recount\nit, report any drift through `report_violation!`, and use the recount.\nWith it the check is one walk, `O(R * |S|)`, with no allocation.\n- The round also stays engaged while a hot-join reactivation or serve is\nin flight (`HotJoinState::reactivation_in_flight`). That includes the\nN-peer serve's own poll, which holds the serve outside `npeer` while its\ncapture gate folds `confirmed_frame` (`serve_polling`; CodeRabbit round\n1). Those paths can reopen, restore or reseed a slot's freeze without a\ncertificate, and neither model covers them; the manifest records this as\nresidual `relay-disengage-hot-join`.\n- When the gate turns off, `drive_floor_round` resets every relay's\nfloor freshness once. If the gate later re-engages without a prune, it\nwaits for a new round instead of trusting a reply from before the gate\nwent off. No request is sent while the gate is off, so a single reset at\nthe transition is enough.\n- `connect_status_nudge_needed` no longer evaluates the gate, because it\nreads only `is_some()`, which the gate never changes.\n`remote_slot_confirmed_bound` is now test-only, and its rustdoc moved to\nthe production `remote_slot_confirmed_bound_with_topology`.\n\n## Measurements (cachegrind Ir per survivor session per frame, bench\nprofile)\n\n| | post-drop N=16 | healthy N=15 | gap |\n| --- | --- | --- | --- |\n| full frame, `main` 89592018 | 306,802 | 173,164 | +77% |\n| full frame, this PR | 197,681 | 173,026 | **+14.2%** (bar: 20%) |\n| `advance_frame` only, this PR | 109,318 | 94,689 | +15.5% (bar: 5%,\n**not met**) |\n| full frame N=8, this PR | 79,276 | 70,448 (N=7) | +12.5% (main +66%) |\n\n#995's own ablation, with the gate forced off (unsound), measured +13.5%\nfull frame, so this PR captures the whole gate cost. The advance-only\nresidual is the `update_player_disconnects` walk and the gate's own\nwalk. #986 already tracks that work (measurements posted there; PLAN\nitem 1 now points at it). It is below the 20% P1 bar.\n\n## Test changes to review\n\n- `hostile_floor_reply_lie_has_bounded_wedge_and_release_effects`\nbecomes `hostile_floor_reply_lie_is_inert_after_the_drop_settles`. The\nschedule's round is now engaged for only about one step at the observer,\nbecause the commit prunes the endpoint and mesh-agrees at once. The row\nnow checks two things: the lied floor stays cached but unconsumed, so\nconfirmation equals the control; and the observer sends no floor request\nafter the drop settles. The fold gates for the live-round case stay\npinned by `diagnostic_hostile_gossip_applies_every_fold_gate`.\n- `partition_lands_during_open_floor_round_and_hot_join_then_recovers`\nbecomes\n`partition_lands_during_hot_join_after_a_settled_drop_then_recovers`. No\nfloor request is open in that window any more; the partition and\nrecovery assertions are unchanged.\n- The PCT seed-9 pin moves to `[434, 433, 433, 433, 319]` (survivors no\nlonger hold on the round), and its oracle still passes. The hot-join\ntrace digest moves to `0xae69_2536_59f9_3428`; its confirmed frames are\nunchanged. The cross-arch lanes re-verify it.\n\n## Validation\n\n- Red first: 27fa904e for the gate. The freshness reset's test,\n`relay_gate_reengaging_without_a_prune_requires_a_fresh_round`, fails\nwith the reset disabled.\n- Local runs:\n  - `cargo tfull`: 4000/4000.\n  - hot-join workspace suite: 4001/4001.\n  - clippy (CI command).\n  - doc with `-D warnings`.\n- `agent-preflight --full`. `tla-tools-digest` fails locally only on a\nGitHub API 401 and passes with a valid token.\n- `verify-tla.sh RelayDisengage`: 6 PASS; `verify-tla.sh\nDoubleFailureRelay`: pass, plus the two expected counterexamples.\n- A full local nightly organic census (8 shards, 1,000 schedules,\n`--features hot-join`): `floor_round.lower_floor_consumable.v1` still\nappears in 679 of 1,000 schedules, and every retained ratchet ID is\npresent.\n- Known scope, recorded as manifest residual `relay-disengage-hot-join`:\na hot-joined session keeps the round on, and the aborted-reopen gossip\nwindow is argued in Rust rather than modeled.\n- Fresh-context review of the full change found no Critical issues. Its\ntwo Major findings, the debug-only assertion and the hot-join coverage\nclaim, are fixed in b22c22d6. Its Minor finding, about coverage lost in\nthe two restaged simulation rows, is #1016.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-13T18:18:51Z",
          "tree_id": "eab7f30efc452e97eb9cbfc7da8f920a96ad75f9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2b5aa5fd95ced9f0556776271a3c9234b5d14e92"
        },
        "date": 1797186679451,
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
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 12",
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
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 196,
            "range": "± 1",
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
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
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
            "value": 197,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 267,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 248,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 351,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 503,
            "range": "± 10",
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
            "value": 184,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 253,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 303,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 390,
            "range": "± 5",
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
            "value": 575,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 357,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 454,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 618,
            "range": "± 30",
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
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 434,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 705,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1019,
            "range": "± 35",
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
            "value": 869,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 816,
            "range": "± 22",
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
            "value": 39,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 356,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 41189,
            "range": "± 226",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 187842,
            "range": "± 1318",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35972,
            "range": "± 317",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31874,
            "range": "± 298",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 186205,
            "range": "± 1726",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 166613,
            "range": "± 1618",
            "unit": "ns/iter"
          }
        ]
      }
    ]
  }
}