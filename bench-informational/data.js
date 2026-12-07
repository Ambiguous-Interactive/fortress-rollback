window.BENCHMARK_DATA = {
  "lastUpdate": 1796626073812,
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
          "id": "e4079956a4aa7d40be89809c9dbc0f33ea79c15c",
          "message": "refactor(sync-layer): split tests and freeze logic into child modules (#593) (#836)\n\n## Description\n\nFifth bounded slice of #593 / #830.\n\n`src/sync_layer/mod.rs` (4,971 lines) is now 1,718 lines:\n\n- `sync_layer_tests` moved to `src/sync_layer/sync_layer_tests.rs`;\n- `kani_sync_layer_proofs` moved to\n  `src/sync_layer/kani_sync_layer_proofs.rs`;\n- `hot_join_sync_layer_tests` moved to\n  `src/sync_layer/hot_join_sync_layer_tests.rs`;\n- the contiguous freeze/reactivation production block (`freeze_player`\nthrough\n  `reactivate_player_at_frame`, 310 lines) moved to\n  `src/sync_layer/freeze.rs`.\n\nAll module paths are unchanged, so every test/proof FQN is unchanged.\nThe freeze\nblock is identical to the original apart from a trailing blank line. The\nparent\nkeeps the same `#[cfg]`/`#[allow]` attributes on each module\ndeclaration.\n\nNo production logic, wire format, allocation behavior, or public API\nchanged.\nRemaining #593 slices are tracked in #830. `sync_layer` is not a\nmodel-impact-mapped path, so there is no proof/model update requirement.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests/proofs moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count before/after: 85 / 85; `#[kani::proof]`: 18 / 18.\n- Freeze block: original 310 lines vs moved 309 (trailing blank only).\n- Module paths/FQNs unchanged.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Targeted sync_layer filter with hot-join → 155/155 pass.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sync_layer/mod.rs` by moving its test/proof modules and the\nfreeze\nresponsibility to child files, without changing any behavior or API, as\nthe next\nbounded slice of #593.\n\n## Evidence\n\n- File-size table above and identical test/proof counts.\n- Unchanged public API and no model-impact mapping.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or attribute mistakes are the main risk; the same module\nnames,\ncfg/allow attributes, test counts, Kani proof counts, and full suite are\nthe\n  controls.\n- Moving tests does not shrink the crate payload; remaining work is\ntracked in\n  #830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T23:26:08Z",
          "tree_id": "2de5f1301caf8cb8976973c4d98e314cc0d2bd4b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e4079956a4aa7d40be89809c9dbc0f33ea79c15c"
        },
        "date": 1796513934894,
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
            "value": 31,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 109,
            "range": "± 1",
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
            "value": 30,
            "range": "± 2",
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
            "value": 132,
            "range": "± 5",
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 73,
            "range": "± 5",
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
            "value": 133,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 114,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 172,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 266,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 198,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 308,
            "range": "± 4",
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 136,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 168,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 188,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 269,
            "range": "± 4",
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
            "value": 343,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 475,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 662,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 313,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 428,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 620,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 789,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 104,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 139,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 459,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 699,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1010,
            "range": "± 22",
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
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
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
            "value": 265,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1053,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 47837,
            "range": "± 170",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 235812,
            "range": "± 802",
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
          "id": "4d44688cfe16481da2be1d15f847794bd21110a3",
          "message": "refactor(input-queue): move test and proof modules to child files (#593) (#837)\n\n## Description\n\nSixth bounded slice of #593 / #830.\n\n`src/input_queue/mod.rs` drops from 6,490 to 2,159 lines by moving its\nfour\ninline test/proof modules to same-named child files:\n\n- `input_queue_tests` → `src/input_queue/input_queue_tests.rs`\n- `property_tests` → `src/input_queue/property_tests.rs`\n- `kani_input_queue_proofs` →\n`src/input_queue/kani_input_queue_proofs.rs`\n- `hot_join_input_queue_tests` →\n`src/input_queue/hot_join_input_queue_tests.rs`\n\nModule paths and `#[cfg]`/`#[allow]` attributes are unchanged. No\nproduction\ncode moved or changed. Counts remain `#[test]` 130, `#[kani::proof]` 19,\nand\n`proptest!` 1.\n\nNo public API or behavior change. `input_queue` production symbols are\nunchanged, so `model-impact.py affected` reports no mapped impact.\nRemaining\n#593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests/proofs only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests/proofs moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` 130/130; `#[kani::proof]` 19/19; `proptest!` 1/1.\n- Module paths/FQNs unchanged; same cfg/allow attributes.\n- Targeted `input_queue` filter with hot-join → 150/150 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/input_queue/mod.rs` to production code by moving its\ntest/proof\nmodules to child files, without changing behavior or API, as the next\nbounded\nslice of #593.\n\n## Evidence\n\n- File-size table above and identical test/proof counts.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or attribute mistakes are the main risk; identical module\nnames,\ncfg/allow attributes, counts, full suite, and public API are the\ncontrols.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-05T23:47:17Z",
          "tree_id": "8dc3f980d3d1503d7933dfef8df4080cd800bf50",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/4d44688cfe16481da2be1d15f847794bd21110a3"
        },
        "date": 1796515212598,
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
            "range": "± 3",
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 76,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 99,
            "range": "± 2",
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
            "value": 130,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 218,
            "range": "± 5",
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
            "value": 239,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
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
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 140,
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
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 253,
            "range": "± 0",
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
            "value": 352,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 496,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 344,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 468,
            "range": "± 6",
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
            "value": 355,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 576,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 803,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 49,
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
            "value": 821,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36852,
            "range": "± 631",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182337,
            "range": "± 2385",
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
          "id": "3c64402badfd5cd7761a34aef5d70ba59f805579",
          "message": "refactor(sessions): move spectator tests to a child module (#593) (#838)\n\n## Description\n\nSeventh bounded slice of #593 / #830.\n\n`src/sessions/p2p_spectator_session.rs` drops from 7,538 to 2,547 lines\nby\nmoving its entire inline `#[cfg(test)] mod tests` body (4,990 lines, 116\ntests)\nto `src/sessions/p2p_spectator_session/tests.rs`.\n\nThe parent keeps the same `#[cfg(test)]`, lint allowances, and `mod\ntests;`\ndeclaration, so the module path remains\n`sessions::p2p_spectator_session::tests` and every FQN is unchanged. The\nonly\nchange inside the moved body is one `// alloc-bound:` comment on a\ntest-only\n`vec![...; session.num_players]` reconstruction so the structural\nallocation\nchecker does not treat the standalone child test file as production\ncode. No\ntest logic changed.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 116/116; test list still resolves under\n  `sessions::p2p_spectator_session::tests`.\n- Targeted spectator filter with hot-join → 174/174 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nMake `p2p_spectator_session.rs` production-only by moving its inline\ntests to a\nchild file, without changing behavior or API, as the next bounded slice\nof #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath,\n  test count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T00:10:23Z",
          "tree_id": "7eee519219e6b5891e37177c91f6ee7499239aff",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3c64402badfd5cd7761a34aef5d70ba59f805579"
        },
        "date": 1796516468433,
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
            "value": 26,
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
            "value": 34,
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
            "range": "± 2",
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
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 119,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 113,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 174,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 232,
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
            "value": 64,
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
            "value": 108,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 131,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 173,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 204,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 254,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 321,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 152,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 301,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 382,
            "range": "± 8",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 382,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 630,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 941,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 25,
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
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 130,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 497,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28015,
            "range": "± 280",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 136908,
            "range": "± 2095",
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
          "id": "045f1e142632aa3810ef56f53c55b3c2c0bf3204",
          "message": "refactor(protocol): move test and proof modules to child files (#593) (#839)\n\n## Description\n\nEighth bounded slice of #593 / #830.\n\n`src/network/protocol/mod.rs` drops from 13,297 to 4,015 lines by moving\nits\nthree inline test/proof modules to same-named child files:\n\n- `tests` → `src/network/protocol/tests.rs`\n- `property_tests` → `src/network/protocol/property_tests.rs`\n- `kani_proofs` → `src/network/protocol/kani_proofs.rs`\n\nModule paths and `#[cfg]`/`#[allow]` attributes are unchanged. Counts\nremain\n`#[test]` 237, `proptest!` 12, and `#[kani::proof]` 14. Twelve test-only\nallocations gained `// alloc-bound:` justifications because the\nstandalone child\nfiles are scanned as production source; no test logic changed.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests/proofs only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests/proofs moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` 237/237; `proptest!` 12/12; `#[kani::proof]` 14/14.\n- Module paths/FQNs unchanged; same cfg/allow attributes.\n- Targeted `network::protocol` filter with hot-join → 307/307 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/network/protocol/mod.rs` to production code by moving its\ntest/proof modules to child files, without changing behavior or API, as\nthe next\nbounded slice of #593.\n\n## Evidence\n\n- File-size table above and identical test/proof counts.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or attribute mistakes are the main risk; identical module\nnames,\ncfg/allow attributes, counts, full suite, and public API are the\ncontrols.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T00:49:44Z",
          "tree_id": "f5475bf4280960d9c5b6fc5299248a15c513b5e9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/045f1e142632aa3810ef56f53c55b3c2c0bf3204"
        },
        "date": 1796518935698,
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
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 4",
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
            "value": 15,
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
            "value": 93,
            "range": "± 2",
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
            "value": 73,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 114,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 129,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 170,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 244,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 58,
            "range": "± 2",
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
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 146,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 178,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 199,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 241,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 293,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 159,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 291,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 363,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 55,
            "range": "± 0",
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
            "value": 366,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 609,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 907,
            "range": "± 95",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 475,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27076,
            "range": "± 258",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 128707,
            "range": "± 2163",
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
          "id": "69721a9976333fbdea726809f0f0f1f35291b343",
          "message": "refactor(network): move codec tests to child modules (#593) (#840)\n\n## Description\n\nNinth bounded slice of #593 / #830.\n\n`src/network/codec.rs` drops from 4,544 to 2,132 lines by moving its two\ninline\ntest modules to same-named child files:\n\n- `tests` → `src/network/codec/tests.rs`\n- `hot_join_tests` → `src/network/codec/hot_join_tests.rs`\n\nModule paths and `#[cfg]`/`#[allow]` attributes are unchanged. The\nshared\n`cfg(test)` wire-golden helper stays in the parent because\n`wire_golden_v3.rs`\ncalls it from there. `#[test]` count remains 87/87.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 87/87; module paths/FQNs unchanged.\n- Targeted `network::codec` filter with hot-join → 98/98 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/network/codec.rs` to production code by moving its test\nmodules to\nchild files, without changing behavior or API, as the next bounded slice\nof\n#593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T01:07:11Z",
          "tree_id": "f15d3f9242ceba13366b279ad681590ece5faddb",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/69721a9976333fbdea726809f0f0f1f35291b343"
        },
        "date": 1796520017532,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 115,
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
            "value": 98,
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
            "value": 131,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 208,
            "range": "± 1",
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
            "value": 238,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 374,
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
            "value": 104,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 128,
            "range": "± 6",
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
            "value": 186,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 267,
            "range": "± 3",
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
            "value": 349,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 499,
            "range": "± 20",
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
            "value": 331,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 467,
            "range": "± 8",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 353,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 564,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 804,
            "range": "± 13",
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
            "value": 819,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36887,
            "range": "± 223",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 181356,
            "range": "± 823",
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
          "id": "6a774dae7633dd7fbb29c60cfdec5ab28a4701ce",
          "message": "refactor(sessions): move config test and proof modules to child files (#593) (#841)\n\n## Description\n\nTenth bounded slice of #593 / #830.\n\n`src/sessions/config.rs` drops from 3,075 to 1,592 lines by moving its\ntwo\ninline modules to same-named child files:\n\n- `tests` → `src/sessions/config/tests.rs`\n- `kani_config_proofs` → `src/sessions/config/kani_config_proofs.rs`\n\nModule paths and `#[cfg]`/`#[allow]` attributes are unchanged. Counts\nremain\n`#[test]` 92/92 and `#[kani::proof]` 7/7.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests/proofs only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`\n  → `No mapped verification impact (base origin/main).`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests/proofs moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` 92/92; `#[kani::proof]` 7/7; module paths/FQNs unchanged.\n- Targeted `sessions::config` filter with hot-join → 92/92 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sessions/config.rs` to production code by moving its\ntest/proof\nmodules to child files, without changing behavior or API, as the next\nbounded\nslice of #593.\n\n## Evidence\n\n- File-size table above and identical test/proof counts.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or cfg-attribute mistakes are the main risk; identical\nmodule\nnames, attributes, counts, full suite, and public API are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T01:27:42Z",
          "tree_id": "992615810dc5f4835a571dd7b223f104ff91d7a1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6a774dae7633dd7fbb29c60cfdec5ab28a4701ce"
        },
        "date": 1796521161728,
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
            "value": 30,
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
            "value": 34,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 105,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 19,
            "range": "± 1",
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
            "value": 85,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 111,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 149,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 225,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 197,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 280,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 435,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 85,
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
            "value": 152,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 171,
            "range": "± 2",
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
            "value": 288,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 295,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 365,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 507,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 243,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 312,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 449,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 567,
            "range": "± 18",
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
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 493,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 840,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1277,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 29,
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
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 222,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 879,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37810,
            "range": "± 211",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 176725,
            "range": "± 693",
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
          "id": "f54571ed92c1e2c3a89d997750c07b80b9b18034",
          "message": "refactor(telemetry): move tests to a child module (#593) (#842)\n\n## Description\n\nEleventh bounded slice of #593 / #830.\n\n`src/telemetry.rs` drops from 4,105 to 2,327 lines by moving its inline\ntests\nmodule to `src/telemetry/tests.rs`. The module path\n(`telemetry::tests`), lint\nattributes, and all FQNs are unchanged. `#[test]` count remains 83/83.\n\nThe moved tests contain test-only `report_violation!` calls. To keep the\nviolation-site inventory production-only, the child file has file-level\n`#![cfg(test)]`, and `scripts/simulation/violation_sites.py` now skips\nfile-level cfg(test) modules with a regression test. The baseline\nremains 301\nproduction entries.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged; checker regression test\nadded)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 83/83; targeted telemetry filter 70/70.\n- `cargo tf` → 3,040 passed / 515 skipped.\n- Full hot-join suite → 3,855 passed / 78 skipped.\n- Public API census → 2,940 symbols, unchanged.\n- Violation-site inventory → 301 baseline entries match production\nsource.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 -m pytest scripts/tests/test_violation_sites.py -q` → 18\npassed.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/telemetry.rs` to production code by moving its tests to a\nchild file,\nwithout changing behavior or API, as the next bounded slice of #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and production violation inventory.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T02:02:49Z",
          "tree_id": "8fd8e536e7e8f7cce4d23cbbdb996e08e7e53129",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f54571ed92c1e2c3a89d997750c07b80b9b18034"
        },
        "date": 1796523397607,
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
            "value": 39,
            "range": "± 1",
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
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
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
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 201,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 278,
            "range": "± 6",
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
            "value": 360,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 548,
            "range": "± 4",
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
            "value": 178,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 192,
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
            "value": 311,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 402,
            "range": "± 7",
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
            "value": 578,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 770,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 328,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 468,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 636,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 807,
            "range": "± 10",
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
            "value": 418,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 681,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 974,
            "range": "± 36",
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
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 246,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1120,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 49024,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 234582,
            "range": "± 1742",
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
          "id": "830f055b8f897e99c3c943ecd0edce44cd3e6dc2",
          "message": "refactor(sessions): move builder tests to a child module (#593) (#843)\n\n## Description\n\nTwelfth bounded slice of #593 / #830.\n\n`src/sessions/builder.rs` drops from 3,642 to 2,480 lines by moving its\ninline\n`tests` module to `src/sessions/builder/tests.rs`. The module path\n(`sessions::builder::tests`), cfg/allow attributes, and every FQN are\nunchanged.\n`#[test]` count remains 67/67.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 67/67; targeted builder filter 63/63.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sessions/builder.rs` to production code by moving its tests\nto a\nchild file, without changing behavior or API, as the next bounded slice\nof #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T02:19:05Z",
          "tree_id": "2a75ea9b747bcea2ab177c42a9e0e7b19ba57e52",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/830f055b8f897e99c3c943ecd0edce44cd3e6dc2"
        },
        "date": 1796524257459,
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
            "value": 21,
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
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 197,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 356,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 96,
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
            "value": 142,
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
            "value": 207,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 271,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 274,
            "range": "± 3",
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
            "value": 514,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 337,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 478,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 608,
            "range": "± 5",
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
            "value": 117,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 358,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 572,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 816,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 31,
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
            "value": 36318,
            "range": "± 133",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 181504,
            "range": "± 4386",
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
          "id": "baf1d7ccbec1a61c601726687679a51f9d191cb4",
          "message": "refactor(network): move chaos_socket tests to a child module (#593) (#844)\n\n## Description\n\nThirteenth bounded slice of #593 / #830.\n\n`src/network/chaos_socket.rs` drops from 2,774 to 1,021 lines by moving\nits\ninline `tests` module to `src/network/chaos_socket/tests.rs`. The module\npath,\ncfg/allow attributes, and all FQNs are unchanged. `#[test]` count\nremains 58/58.\nTwo test-only buffers gained `// alloc-bound:` justifications because\nthe\nstandalone child test file is scanned as production source.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 58/58; targeted chaos_socket filter 58/58.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/network/chaos_socket.rs` to production code by moving its\ntests to a\nchild file, without changing behavior or API, as the next bounded slice\nof #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T02:38:32Z",
          "tree_id": "9f07063971a3dd9954492f2104f805ad75821db9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/baf1d7ccbec1a61c601726687679a51f9d191cb4"
        },
        "date": 1796525420552,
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
            "value": 114,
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
            "value": 27,
            "range": "± 1",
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
            "value": 21,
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
            "value": 103,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 89,
            "range": "± 0",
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
            "value": 196,
            "range": "± 1",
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
            "value": 236,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 388,
            "range": "± 35",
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
            "value": 131,
            "range": "± 0",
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
            "value": 194,
            "range": "± 7",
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
            "value": 266,
            "range": "± 2",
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
            "value": 481,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 249,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 342,
            "range": "± 38",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 486,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 577,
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
            "value": 111,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 349,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 554,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 799,
            "range": "± 23",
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
            "value": 36289,
            "range": "± 257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 181841,
            "range": "± 985",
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
          "id": "87b1682b4bcc28eede91d86d71ff2c15f063ae81",
          "message": "refactor(error): move tests to a child module (#593) (#845)\n\n## Description\n\nFourteenth bounded slice of #593 / #830.\n\n`src/error.rs` drops from 2,867 to 1,665 lines by moving its inline\n`tests`\nmodule to `src/error/tests.rs`. The module path (`error::tests`),\ncfg/allow\nattributes, and every FQN are unchanged. `#[test]` count remains\n106/106.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 106/106; targeted error filter 170/170.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/error.rs` to production code by moving its tests to a child\nfile,\nwithout changing behavior or API, as the next bounded slice of #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T02:53:02Z",
          "tree_id": "822b98c0d529cf7d89d38008d1a0e90c8dbf9521",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/87b1682b4bcc28eede91d86d71ff2c15f063ae81"
        },
        "date": 1796526216292,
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
            "value": 92,
            "range": "± 7",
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
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 73,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 110,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 164,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 235,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 53,
            "range": "± 1",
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
            "value": 89,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 103,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 144,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 180,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 211,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 243,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 320,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 163,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 215,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 311,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 412,
            "range": "± 5",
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
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 374,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 624,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 942,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 19,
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
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 496,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28206,
            "range": "± 280",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 134399,
            "range": "± 3234",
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
          "id": "e0463d1836cd1db21167b38c24056ae562d70c81",
          "message": "refactor(sessions): move hot_join tests to a child module (#593) (#846)\n\n## Description\n\nFifteenth bounded slice of #593 / #830.\n\n`src/sessions/hot_join.rs` drops from 2,325 to 900 lines by moving its\ninline\n`#[cfg(all(test, feature = \"hot-join\"))] mod tests` body to\n`src/sessions/hot_join/tests.rs`. The module path\n(`sessions::hot_join::tests`),\ncfg/allow attributes, and every FQN are unchanged. `#[test]` count\nremains\n40/40.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 40/40; targeted hot_join filter 40/40.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sessions/hot_join.rs` to production code by moving its tests\nto a\nchild file, without changing behavior or API, as the next bounded slice\nof #593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830. The 830f055b\ni686\nfailure was the known #823 flake; rerun green and occurrence recorded.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T03:19:43Z",
          "tree_id": "700a83f88f8aa92809fc728f304fa8ad620eb7f6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e0463d1836cd1db21167b38c24056ae562d70c81"
        },
        "date": 1796527990677,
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
            "value": 23,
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
            "range": "± 0",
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
            "range": "± 4",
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
            "value": 27,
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
            "value": 97,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 4",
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
            "value": 202,
            "range": "± 5",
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
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 363,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 544,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 176,
            "range": "± 8",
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
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 334,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 419,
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
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 771,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 343,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 475,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 669,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 821,
            "range": "± 5",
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
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 659,
            "range": "± 19",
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
            "value": 33,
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
            "value": 63,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 245,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1120,
            "range": "± 61",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48327,
            "range": "± 271",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 231440,
            "range": "± 2016",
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
          "id": "a8bda58fbc71ca7d8025235705abcf96c706e961",
          "message": "refactor(sessions): move replay_session tests to a child module (#593) (#847)\n\n## Description\n\nSixteenth bounded slice of #593 / #830.\n\n`src/sessions/replay_session.rs` drops from 1,430 to 811 lines by moving\nits\ninline `tests` module to `src/sessions/replay_session/tests.rs`. The\nmodule path,\ncfg/allow attributes, and every FQN are unchanged. `#[test]` count\nremains\n30/30. Three test-only replay checksum buffers gained `// alloc-bound:`\njustifications because the standalone child test file is scanned as\nproduction\nsource.\n\nNo public API or behavior change. `model-impact.py affected` reports no\nmapped\nimpact. Remaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (moving tests only; no behavior change)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (all existing tests moved unchanged)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (internal module\nmove)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- `#[test]` count: 30/30; targeted replay_session filter 31/31.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sessions/replay_session.rs` to production code by moving its\ntests\nto a child file, without changing behavior or API, as the next bounded\nslice of\n#593.\n\n## Evidence\n\n- File-size table above and identical test count/FQNs.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Module-path or lint-scope mistakes are the main risk; same module\npath, test\n  count, full suite, public API, and preflight are the controls.\n- Moving tests does not shrink the crate payload; remaining work is in\n#830.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T03:36:58Z",
          "tree_id": "ce1c779897dec17bb55dcd15fa00a86e1d6a1834",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a8bda58fbc71ca7d8025235705abcf96c706e961"
        },
        "date": 1796528878311,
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
            "value": 21,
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
            "value": 107,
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
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 38,
            "range": "± 1",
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
            "value": 58,
            "range": "± 1",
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
            "value": 72,
            "range": "± 3",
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
            "value": 122,
            "range": "± 3",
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
            "value": 166,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 250,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 220,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 308,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 479,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 94,
            "range": "± 2",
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
            "value": 148,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 164,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 216,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 285,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 328,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 407,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 561,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 267,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 377,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 511,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 662,
            "range": "± 15",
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
            "value": 105,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 556,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 922,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1430,
            "range": "± 27",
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
            "value": 67,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 241,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 974,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42023,
            "range": "± 1042",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 194048,
            "range": "± 1226",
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
          "id": "6b6293c786484683ae55d75215c946b110a4e958",
          "message": "refactor(sync-layer): extract input ingestion and confirmation (#593) (#848)\n\n## Description\n\nSeventeenth bounded slice of #593 / #830 — a real production-block\nextraction,\nnot a test move.\n\nThe contiguous input ingestion/synchronization/confirmation block in\n`src/sync_layer/mod.rs` (`add_local_input` through\n`set_last_confirmed_frame`, 292 lines) now lives in\n`src/sync_layer/inputs.rs`. The moved text is identical to the original\napart\nfrom a trailing blank line; no visibility changes were needed because\nthe\nmethods were already `pub(crate)`/`pub`.\n\n`src/sync_layer/mod.rs` drops from 1,718 to 1,432 lines.\n\nNo public API or behavior change. `sync_layer` is not a mapped\nverification\npath, so `model-impact.py affected` reports no mapped impact. Remaining\n#593\nslices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing sync_layer suite is the characterization oracle)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 292 lines; moved block identical except the trailing\nblank line.\n- Targeted `sync_layer::` filter with hot-join → 132/132 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sync_layer/mod.rs` by extracting the input\ningestion/confirmation\nresponsibility into a child module without changing behavior or API, as\nthe next\nbounded production-library slice of #593.\n\n## Evidence\n\n- File-size and text-equivalence evidence above.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the targeted suite, full\nsuite,\n  public API census, and preflight are the controls.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T03:54:26Z",
          "tree_id": "a49d69cf625ef6518d68a63574181627ff204d36",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6b6293c786484683ae55d75215c946b110a4e958"
        },
        "date": 1796529975579,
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
            "range": "± 1",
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
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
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
            "value": 205,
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
            "value": 233,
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
            "value": 84,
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
            "value": 130,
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
            "value": 203,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 267,
            "range": "± 7",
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
            "value": 352,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 512,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 349,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 478,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 570,
            "range": "± 12",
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
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 348,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 572,
            "range": "± 49",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 793,
            "range": "± 59",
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
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 207,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 820,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36971,
            "range": "± 126",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182278,
            "range": "± 7874",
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
          "id": "6217864e1fb99cc045f0b1f7496430f7215b171a",
          "message": "refactor(sync-layer): extract seek and snapshot transfer (#593) (#849)\n\n## Description\n\nEighteenth bounded slice of #593 / #830 — another real production-block\nextraction.\n\nThe contiguous seek/snapshot block in `src/sync_layer/mod.rs`\n(`seek_to_frame` through `inject_snapshot_state`, 207 lines) now lives\nin\n`src/sync_layer/snapshot.rs`. The moved text is identical to the\noriginal apart\nfrom a trailing blank line; no visibility changes were needed.\n\n`src/sync_layer/mod.rs` drops from 1,432 to 1,231 lines.\n\nNo public API or behavior change. `sync_layer` is not a mapped\nverification\npath, so `model-impact.py affected` reports no mapped impact. Remaining\n#593\nslices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing sync_layer suite is the characterization oracle)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 207 lines; moved block identical except the trailing\nblank line.\n- Targeted `sync_layer::` filter with hot-join → 132/132 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, unchanged.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sync_layer/mod.rs` by extracting the seek/snapshot\nresponsibility\ninto a child module without changing behavior or API, as the next\nbounded\nproduction-library slice of #593.\n\n## Evidence\n\n- File-size and text-equivalence evidence above.\n- Unchanged public API and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the targeted suite, full\nsuite,\n  public API census, and preflight are the controls.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T04:08:54Z",
          "tree_id": "012fe60a8ea5423ccd2ea281986e87bfde45652e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6217864e1fb99cc045f0b1f7496430f7215b171a"
        },
        "date": 1796530881502,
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
            "value": 21,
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
            "range": "± 1",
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
            "value": 131,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 155,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 232,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 348,
            "range": "± 14",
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
            "value": 104,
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
            "value": 253,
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
            "value": 361,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 499,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 249,
            "range": "± 3",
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
            "value": 476,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 615,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
            "range": "± 6",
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
            "value": 349,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 565,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 796,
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
            "value": 817,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37064,
            "range": "± 240",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182986,
            "range": "± 1116",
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
          "id": "e3f63cf3d79a0e4b131f453a3781c68fc50c1ddc",
          "message": "refactor(input-queue): extract prediction and retained-history queries (#593) (#850)\n\n## Description\n\nNineteenth bounded slice of #593 / #830 — a real production-block\nextraction.\n\nThe contiguous prediction/query/backfill block in\n`src/input_queue/mod.rs`\n(`set_frame_delay` through `install_missing_backfill`, 476 lines) now\nlives in\n`src/input_queue/query.rs`. The moved text is identical apart from a\ntrailing\nblank line; one private helper became `pub(super)` because the parent\nfreeze\nmethods and tests still call it. The mapped freeze methods themselves\nstayed in\nthe parent.\n\n`src/input_queue/mod.rs` drops from 2,159 to 1,690 lines. The public API\ncensus\nsource paths were updated for the moved public methods; still 2,940\nsymbols.\n\nNo behavior change. `model-impact.py affected` reports no mapped impact.\nRemaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing input_queue suite is the characterization oracle)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 476 lines; moved block identical except the trailing\nblank line.\n- Targeted `input_queue` filter with hot-join → 150/150 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, matches after the path update.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/input_queue/mod.rs` by extracting the\nprediction/query/backfill\nresponsibility into a child module without changing behavior or API, as\nthe next\nbounded production-library slice of #593.\n\n## Evidence\n\n- File-size and text-equivalence evidence above.\n- Unchanged public symbol count and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the targeted suite, full\nsuite,\n  public API census, and preflight are the controls.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T04:35:57Z",
          "tree_id": "4e1ba9b89c4ce3fa0fb11f8ef975eb39a2068652",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e3f63cf3d79a0e4b131f453a3781c68fc50c1ddc"
        },
        "date": 1796532540012,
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
            "range": "± 2",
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
            "value": 99,
            "range": "± 3",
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
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 198,
            "range": "± 1",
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
            "value": 238,
            "range": "± 1",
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
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 130,
            "range": "± 3",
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
            "value": 204,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 275,
            "range": "± 11",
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
            "value": 361,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 511,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 236,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 336,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 478,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 606,
            "range": "± 10",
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
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 354,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 567,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 814,
            "range": "± 18",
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
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 205,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 819,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36481,
            "range": "± 314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179206,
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
          "distinct": true,
          "id": "29d874e0ed6f50a45ba3a7fb24c2f485c102968d",
          "message": "refactor(input-queue): extract admission and invariant checks (#593) (#851)\n\n## Description\n\nTwentieth bounded slice of #593 / #830 — another real production-block\nextraction.\n\nThe contiguous admission/advance/invariant block in\n`src/input_queue/mod.rs`\n(`add_input` through `check_invariants`, 548 lines) now lives in\n`src/input_queue/admission.rs`. Two private helpers used by the parent\ntest\nmodule became `pub(super)`. The public API census source paths were\nupdated;\nthe symbol count remains 2,940.\n\n`src/input_queue/mod.rs` drops from 1,690 to 1,148 lines.\n\nNo behavior change. `model-impact.py affected` reports no mapped impact.\nRemaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing input_queue suite is the characterization oracle)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 548 lines; only visibility and source-path metadata\nchanged.\n- Targeted `input_queue` filter with hot-join → 150/150 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, matches after the path update.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/input_queue/mod.rs` by extracting the\nadmission/advance/invariant\nresponsibility into a child module without changing behavior or API, as\nthe next\nbounded production-library slice of #593.\n\n## Evidence\n\n- File-size and visibility/source-path evidence above.\n- Unchanged public symbol count and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the targeted suite, full\nsuite,\n  public API census, and preflight are the controls.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T04:56:32Z",
          "tree_id": "7bcd81919fdab8f3f71e36e83c00902ab795e252",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/29d874e0ed6f50a45ba3a7fb24c2f485c102968d"
        },
        "date": 1796533782791,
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
            "value": 24,
            "range": "± 1",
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
            "range": "± 6",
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
            "value": 25,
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
            "range": "± 1",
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
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 209,
            "range": "± 2",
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
            "value": 233,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 376,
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
            "value": 118,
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
            "value": 145,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 192,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 253,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 274,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 367,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 513,
            "range": "± 8",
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
            "value": 341,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 482,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 606,
            "range": "± 6",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 353,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 562,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 820,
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
            "value": 53,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 205,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 817,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37004,
            "range": "± 117",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 181787,
            "range": "± 850",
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
          "id": "63211f839a28d45f01a80625c4e625cfd480d9b8",
          "message": "refactor(protocol): extract polling and outbound transport (#593) (#852)\n\n## Description\n\nTwenty-first bounded slice of #593 / #830 — a real production-block\nextraction.\n\nThe contiguous polling/outbound-transport block in\n`src/network/protocol/mod.rs`\n(`poll` through `queue_message`, 837 lines) now lives in\n`src/network/protocol/transport.rs`. Ten private helpers called by the\nparent or\nits test module became `pub(super)`; three helpers used only inside the\nchild\nmodule stayed private.\n\n`src/network/protocol/mod.rs` drops from 4,015 to 3,184 lines. The moved\ntext\ndiffers only by rustfmt wrapping caused by the `pub(super)` prefixes and\none\ntrailing blank line.\n\nThe one observable delta is a diagnostic source-location string: the\nsimulation\ncensus test now expects the \"Excessive sync retries\" warning at\n`src/network/protocol/transport.rs:` instead of `mod.rs:`, because the\nemission\nsite moved with `poll`. Message text, severity, kind, and count are\nunchanged.\nThe public API census remains 2,940 symbols and `model-impact.py\naffected`\nreports no mapped verification impact.\n\nRemaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`python3 scripts/verification/model-impact.py affected --base\norigin/main`)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing protocol/census suites are the characterization oracle)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 837 lines; moved text differs only by rustfmt wrapping\nfrom the\n  `pub(super)` prefixes and one trailing blank line.\n- Targeted `network::protocol` lib filter with hot-join → 235/235 pass.\n- Targeted census test → 1/1 pass after the source-location update.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, matches.\n- `model-impact.py affected` → no mapped impact.\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/network/protocol/mod.rs` by extracting the polling and\noutbound\ntransport responsibility into a child module without changing behavior\nor API,\nas the next bounded production-library slice of #593.\n\n## Evidence\n\n- File-size and text-equivalence evidence above.\n- Unchanged public symbol count and no mapped verification impact.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility/import mistakes are the main risk; the targeted suite, full\nsuite,\n  public API census, and preflight are the controls.\n- The diagnostic source-location string in one census assertion changed;\nthe\n  assertion was updated and the warning semantics are unchanged.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`",
          "timestamp": "2026-12-06T05:22:27Z",
          "tree_id": "1974143cbf3ab7371875c4819e2cceccf09904e6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/63211f839a28d45f01a80625c4e625cfd480d9b8"
        },
        "date": 1796535188180,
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
            "range": "± 4",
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 105,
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
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 84,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 112,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 108,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 147,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 226,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 197,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 281,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 444,
            "range": "± 6",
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
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 136,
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
            "value": 197,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 287,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 300,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 388,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 510,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 237,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 315,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 458,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 571,
            "range": "± 13",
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
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 495,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 854,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1278,
            "range": "± 10",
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
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 194,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 766,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37537,
            "range": "± 150",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 172430,
            "range": "± 1080",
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
          "id": "590c6c3a65aa77642c2ae56954bc90fa0a59d42f",
          "message": "refactor(sessions): extract hidden diagnostics probes (#593) (#853)\n\n## Description\n\nTwenty-second bounded slice of #593 / #830 — a real production-block\nextraction.\n\nThe contiguous hidden-diagnostics block in `src/sessions/p2p_session.rs`\n(`diagnostic_connect_status` through\n`diagnostic_replay_drop_control_bytes`,\n387 lines) now lives in `src/sessions/p2p_session/diagnostics.rs`.\n`record_sometimes_state` became `pub(super)` because the parent and\nlifecycle\ncallers still use it; the moved text is identical apart from one\ntrailing blank\nline.\n\n`src/sessions/p2p_session.rs` drops from 5,610 to 5,229 lines.\n\n`src/sessions/p2p_session.rs` is a mapped path for six path-level\nverification\ncomponents. Following the #835 pattern, the mapped-entry-point guard\n`p2p_session_modules_keep_mapped_entry_points_test_visible` now\nreferences all\n14 moved diagnostics methods. The guard file is a mapped test for all\nsix\ncomponents, so `model-impact.py` reports `verification update: present`\nfor each\nand `model-impact.py check` passes. No model or proof semantics changed.\n\nThe public API census changed only the source paths of the moved hidden\ndiagnostics; the symbol count remains 2,940.\n\nRemaining #593 slices are tracked in #830.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: mapped guard test` —\n`p2p_session_modules_keep_mapped_entry_points_test_visible` now covers\nthe moved diagnostics methods, which registers the required verification\nupdate for the six path-level components\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production logic\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (existing p2p_session suite and the extended mapped-entry-point\nguard are the characterization oracles)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (module docs added)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Source block: 387 lines; moved text identical apart from one trailing\nblank\n  line.\n- Targeted `p2p_session` lib filter with hot-join → 494/494 pass.\n- Mapped-entry-point guard → 1/1 pass.\n- `cargo tf` → 3,040 passed / 515 skipped, identical to baseline.\n- Full hot-join suite → 3,855 passed / 78 skipped, identical to\nbaseline.\n- Public API census → 2,940 symbols, matches after the source-path\nupdate.\n- `model-impact.py affected` → six components, all `verification update:\npresent`.\n- `model-impact.py check` → OK (11 components, 43 symbols, 97\nartifacts).\n\n**Validation on the final head:**\n\n- `cargo fmt --all -- --check` → clean.\n- `cargo test --doc --features hot-join,tokio,json` → 169 passed, 56\nignored.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → pass.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed.\n\n## Goal\n\nReduce `src/sessions/p2p_session.rs` by extracting the hidden\ndiagnostics and\ndeterministic-simulation probes into a child module without changing\nbehavior\nor API, as the next bounded production-library slice of #593.\n\n## Evidence\n\n- File-size and text-equivalence evidence above.\n- Unchanged public symbol count and `model-impact.py check` OK.\n- Full suite, doctests, rustdoc, and preflight green.\n\n## Risks\n\n- Visibility and mapped-path verification metadata are the main risks;\nthe\nextended guard test, `model-impact.py`, targeted/full suites, public API\n  census, and preflight are the controls.\n- No production behavior or wire change.\n\n## Rollback\n\nRevert the single move commit. No state, wire, or public API migration\nis\ninvolved.\n\n## Related Issues\n\nRelates to #593. Follow-up modularization slices: #830.\n\n---\n\nSession: `ses_db85f0b8affeRG6sX4dDUMhVMj`\n\n## Post-merge CI fix-forward\n\nMain `CI - Verification` on `63211f83` failed in the TLA+ lane because\nupstream\nrebuilt the rolling `tla2tools.jar` for v1.8.0 and the published digest\nno\nlonger matched `.tla-tools-digest` (`05d74114...` pinned vs\n`d67fb9ba...` at\nthe 05:25Z run). The asset was rebuilt again at 05:34Z; a fresh download\nhashes\nto `28db9aef...`, matching the current release metadata, and\n`check-tla-tools-digest.py` now verifies the pin.\n\nThis one-line digest refresh is carried here because it is required for\nthe\nsame PR's verification gate and the session already has its two PR slots\nclaimed.",
          "timestamp": "2026-12-06T05:44:17Z",
          "tree_id": "a83246fa8c4c52db203013118a0c4f236a9cd53a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/590c6c3a65aa77642c2ae56954bc90fa0a59d42f"
        },
        "date": 1796536661293,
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
            "value": 49,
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
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 203,
            "range": "± 6",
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
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 365,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 546,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 161,
            "range": "± 3",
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
            "value": 190,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 276,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 334,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 422,
            "range": "± 4",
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
            "value": 581,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 791,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 333,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 472,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 651,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 834,
            "range": "± 11",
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
            "value": 415,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 681,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 973,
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
            "value": 60,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 220,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1037,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48311,
            "range": "± 267",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 229697,
            "range": "± 964",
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
          "id": "c71056caac6a627101da116f14e3cf9ff99cfefa",
          "message": "test(sessions): pin the extracted diagnostics probes (#854) (#855)\n\n## Description\n\n`CI - Mutation Testing` on `main` at `590c6c3a` is red: the diff scope\nends with **7 missed mutants** in\n`src/sessions/p2p_session/diagnostics.rs`, the module extracted by #853.\nThe PR lane never ran mutation testing (the workflow has no\n`pull_request` trigger) and the merge-group lane is not a required check\n(#616), so the freshly \"added\" file was admitted without a unit\nassertion that observes its output.\n\nThis PR adds exact unit coverage for the extracted hidden diagnostics\nprobes:\n\n- `diagnostic_connect_status` — local and remote slot rendering,\nincluding a disconnected slot and the `NULL` frame, asserted as one\nexact string (kills the `String::new()`/`\"xyzzy\"` replacements).\n- `diagnostic_hostile_gossip` — each gate of the relay fold\nindependently:\n- non-relay topology (fresh round, non-null floor) reports the raw\nframe;\n  - relay topology + fresh + non-null floor caps at the floor;\n  - a post-prune stale round does not cap;\n  - a fresh `NULL` floor does not cap;\n  - a disconnected status does not fold.\n- `hot-join` — the reopened-reactivation clamp applies only to the\npending handle (kills `&&` -> `||` and `==` -> `!=` at the filter).\n\nNo production code, no format change, no test deletion or oracle\nexclusion.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n<!-- Run `python3 scripts/verification/model-impact.py affected --base\norigin/main` and check one. -->\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::diagnostic_connect_status_renders_local_and_remote_slot_views`\n-\n`sessions::p2p_session::tests::diagnostic_hostile_gossip_applies_every_fold_gate`\n-\n`sessions::p2p_session::tests::diagnostic_hostile_gossip_clamps_a_reopened_reactivation_for_its_target_only`\n(`hot-join`)\n\nTargeted tests:\n\n```text\ncargo nextest run --lib --features tokio,json,hot-join,violation-census \\\n  -E 'test(...diagnostic...)'\nSummary [0.014s] 3 tests run: 3 passed, 2428 skipped\n```\n\nTargeted mutation control (narrow oracle = the new test names; proves\neach\nsurvivor is individually caught):\n\n```text\ncargo mutants --file src/sessions/p2p_session/diagnostics.rs \\\n  --re 'diagnostic_connect_status|diagnostic_hostile_gossip' \\\n  --features tokio,json,hot-join,violation-census --no-config \\\n  --test-tool cargo --baseline skip -- --lib diagnostic_\nFound 11 mutants to test\n11 mutants tested: 9 caught, 2 unviable\n```\n\n`missed.txt` is empty. The caught set includes all seven mutants that\nsurvived on `main`:\n`23:9` (both replacements), `119:13`, `120:13`, `121:13`, `132:52`,\n`132:70`.\nThe two unviable replacements (`-> None` / `->\nSome(Default::default())`) do not build because\n`HostileGossipDiagnostic` has no `Default`.\n\n**Full validation:**\n\n```text\ncargo fmt --all -- --check                                  pass\ncargo c                                                     pass\ncargo tf                                                    3042 passed, 515 skipped\ncargo tfull                                                 3857 passed, 78 skipped\ncargo test --doc                                            160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps ...          pass\npython3 scripts/ci/agent-preflight.py --full --auto-fix     all checks passed\npython3 scripts/verification/model-impact.py affected ...   none\n```\n\n**Manual testing performed:**\n\n- Read the post-merge mutation artifacts (`mutation-report-{0,1}-of-2`)\nand matched the seven\n  survivors to the three functions above.\n\n## Related Issues\n\nFixes #854. Relates to #593, #830, #616.\n\n- The missing `pull_request` trigger on `ci-mutation.yml` is a separate\nworkflow gap; filed as #856\n  so this test-only PR stays scoped.",
          "timestamp": "2026-12-06T06:54:14Z",
          "tree_id": "c480a54e291fec8338eaeb1faf30f47d65fc448e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c71056caac6a627101da116f14e3cf9ff99cfefa"
        },
        "date": 1796540803921,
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
            "value": 24,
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
            "value": 76,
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
            "value": 88,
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
            "value": 154,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 238,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 388,
            "range": "± 1",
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
            "value": 119,
            "range": "± 1",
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
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 193,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 263,
            "range": "± 0",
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
            "value": 362,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 512,
            "range": "± 11",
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
            "value": 327,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 505,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 628,
            "range": "± 3",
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
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 355,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 557,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 817,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 52,
            "range": "± 12",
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
            "value": 757,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36112,
            "range": "± 668",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 177415,
            "range": "± 943",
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
          "id": "d5e7f3f81614010ba4366f5ec9f3cf36eb0e793d",
          "message": "test(sessions): pin the remaining coordinated-drop drive fixtures (#829) (#857)\n\n## Description\n\nCloses #829. Two coordinated-drop fixtures constructed a wall-clock\nattempt and then drove it\nthrough the shared path without pinning the attempt clock:\n\n-\n`bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries`\npopulated\n  `started_at: now`, then called `drive_one_poll_and_capture_journal`.\n- `ready_rejects_a_cut_below_the_admitted_hold` staged the attempt, then\ncalled\n  `drive_coordinated_drop` after the local hold-gate refusal.\n\nThe drive path fails closed with a relayed `Timeout` after two\nwall-clock seconds (`#781`). A loaded\nrunner pausing between fixture setup and the drive could therefore add a\n`Timeout` abort to the\ncaptured journal / session state and break the exact-journal or no-relay\nassertions for a reason\nunrelated to the behavior under test.\n\nThe fix reuses `pin_active_drop_attempt_start` immediately before each\ndrive, matching the fixtures\nhardened by #827. No production behavior, no timeout change, no\nassertion weakening.\n\n## Red/green control\n\nTemporarily backdated both fixtures' `started_at` by 3 seconds and\nremoved the new pins:\n\n```text\nFAIL sessions::p2p_session::tests::ready_rejects_a_cut_below_the_admitted_hold\n  assertion `left == right` failed: a hold-gate refusal is participant-local and must not relay an authoritative abort\nFAIL sessions::p2p_session::tests::bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries\n  assertion `left == right` failed: the bounded slice must relay every journal entry exactly once per endpoint\nSummary [0.126s] 2 tests run: 0 passed, 2 failed\n```\n\nWith the same 3-second backdate and the pins restored:\n\n```text\nPASS both tests\nSummary [0.012s] 2 tests run: 2 passed, 2429 skipped\n```\n\nThe committed diff contains only the pins (the backdate was a local\ncontrol and is not committed).\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n<!-- Run `python3 scripts/verification/model-impact.py affected --base\norigin/main` and check one. -->\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries`\n-\n`sessions::p2p_session::tests::ready_rejects_a_cut_below_the_admitted_hold`\n\n**Manual testing performed:**\n\n- Red/green backdate control above (3 seconds, two configurations).\n- `cargo fmt --all -- --check && cargo c` — pass.\n- `cargo tfull` — 3857 passed, 78 skipped.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` — all checks\npassed.\n\n## Related Issues\n\nFixes #829. Relates to #781, #827, #779.",
          "timestamp": "2026-12-06T07:11:56Z",
          "tree_id": "8418c72641f8c2650639d0ff17aa7c7a28c65a4a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d5e7f3f81614010ba4366f5ec9f3cf36eb0e793d"
        },
        "date": 1796541917532,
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
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 1",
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
            "value": 113,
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
            "value": 57,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 75,
            "range": "± 4",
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
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 134,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 208,
            "range": "± 6",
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 401,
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
            "value": 106,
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
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 208,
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
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 366,
            "range": "± 9",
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
            "value": 249,
            "range": "± 3",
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
            "value": 500,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 627,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 89,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 351,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 558,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 800,
            "range": "± 58",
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
            "value": 49,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 184,
            "range": "± 2",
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
            "value": 36706,
            "range": "± 109",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 180936,
            "range": "± 715",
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
          "id": "2bd8ca8a316fa4f8620a5478dde6402d988d8259",
          "message": "fix(sessions): align hostile-gossip diagnostic with the production fold (#858) (#860)\n\n## Description\n\nFollow-up to the fresh-context review of #855/#857. This fixes the Major\ndiagnostic drift in #858 and the two test-hardening nits in #859.\n\n**#858 — diagnostic/production fold drift.** `diagnostic_hostile_gossip`\nstill skipped the fresh round floor for a disconnected relay (`&&\n!status.disconnected`), but production\n`remote_slot_confirmed_bound_observation` removed that gate in\n`d5370e1d`. A poll-only relay cannot mine a lowered peer view into its\nstatus until it advances, so its un-mined `last_frame` can sit above the\ntrue freeze. Production folds `min(status.last_frame, round_floor)` for\nexactly that reason (`#444`). The diagnostic now matches it; the test's\ndisconnected case expects `Frame::new(4)` and cross-checks\n`target_confirmed_bound == remote_slot_confirmed_bound(...) ==\nSome(Frame::new(4))`.\n\n**#859 — test hardening.**\n- The journal helper now pins the attempt after its setup flush and\nimmediately before `drive_coordinated_drop`, so the post-pin window no\nlonger includes the flush.\n- The hot-join clamp test now covers `pending.reopened == false` and\nasserts the target falls back to its raw `Frame::new(10)`.\n\nNo production session behavior changed; the only production-code edit is\nthe hidden diagnostics probe and its doc comment.\n\n## Red/green controls\n\nReintroducing the stale gate (`&& !status.disconnected`) makes the\ncorrected test fail for the intended reason:\n\n```text\nFAIL diagnostic_hostile_gossip_applies_every_fold_gate\nassertion `left == right` failed: a fresh floor below the un-mined disconnected status must be folded (#444)\n  left: Frame(10)\n right: Frame(4)\nSummary [0.123s] 1 test run: 0 passed, 1 failed\n```\n\nDeleting the `pending.reopened &&` conjunct makes the new reopened=false\nassertion fail:\n\n```text\nFAIL diagnostic_hostile_gossip_clamps_a_reopened_reactivation_for_its_target_only\nassertion `left == right` failed: a not-yet-reopened attempt must not clamp the diagnostic\nSummary [0.120s] 1 test run: 0 passed, 1 failed\n```\n\nBoth controls were reverted; the committed tree passes.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n<!-- Run `python3 scripts/verification/model-impact.py affected --base\norigin/main` and check one. -->\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**:\n  - No `unwrap()` in production code\n  - No `expect()` in production code\n  - No `panic!()` or `todo!()`\n  - All fallible operations return `Result`\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::diagnostic_hostile_gossip_applies_every_fold_gate`\n-\n`sessions::p2p_session::tests::diagnostic_hostile_gossip_clamps_a_reopened_reactivation_for_its_target_only`\n-\n`sessions::p2p_session::tests::bounded_relay_slice_rotates_from_the_cursor_and_excludes_local_entries`\n(pin now lives in the helper)\n- The existing production oracle\n`remote_slot_confirmed_bound_poll_only_disconnected_relay_consumes_fresh_floor`\nstays green.\n\n**Commands and counts:**\n\n```text\ncargo nextest run --lib --features tokio,json,hot-join,violation-census \\\n  -E 'test(diagnostic_hostile_gossip) | ...'\nSummary [0.015s] 5 tests run: 5 passed, 2426 skipped\n\ncargo mutants --file src/sessions/p2p_session/diagnostics.rs \\\n  --re 'diagnostic_connect_status|diagnostic_hostile_gossip' \\\n  --features tokio,json,hot-join,violation-census --no-config \\\n  --test-tool cargo --baseline skip -- --lib diagnostic_\n9 mutants tested: 7 caught, 2 unviable, 0 missed\n\ncargo fmt --all -- --check && cargo c     pass\ncargo tfull                               3857 passed, 78 skipped\ncargo test --doc                          160 passed, 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc ...   pass\npython3 scripts/ci/agent-preflight.py --full --auto-fix   all checks passed\npython3 scripts/verification/model-impact.py affected ... none\n```\n\nNo changelog entry: the touched method is a `#[doc(hidden)]`\ndiagnostics/testing surface that\ndocuments itself as not part of the stable public API; no user-facing\nbehavior changed.\n\n## Related Issues\n\nFixes #858. Fixes #859. Follow-up to #854, #855, #829, #857. Relates to\n#444.",
          "timestamp": "2026-12-06T08:21:09Z",
          "tree_id": "248505151ad8da7a9e13247d94f7931bb75da138",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2bd8ca8a316fa4f8620a5478dde6402d988d8259"
        },
        "date": 1796546102927,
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
            "value": 80,
            "range": "± 1",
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
            "value": 101,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 142,
            "range": "± 4",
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
            "value": 183,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 420,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 92,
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
            "value": 164,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 161,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 278,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 324,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 400,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 546,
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
            "value": 342,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 508,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 652,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 83,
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
            "value": 553,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 935,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1387,
            "range": "± 13",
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
            "value": 210,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 805,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 45070,
            "range": "± 74",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 218597,
            "range": "± 1682",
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
          "id": "8c5cf9e58879f0f5be8d2a3ed7d24b51857b9d01",
          "message": "test(alloc): contract the periodic keepalive path (#811) (#862)\n\n## Goal\n\nClose #811 by putting the periodic **keepalive** path under the same\nallocation contract as the\nquality-report path. #674/PR #810 deliberately suppressed keepalives so\nthe report reply was the\nonly valid send witness; that left a keepalive-only allocation\nregression unwatched.\n\n## Description\n\n- Extend the single test in `tests/periodic_allocation_contract.rs` with\na keepalive phase:\nrebuild the pair with `ProtocolConfig::quality_report_interval =\nDuration::MAX` and the default\n`SyncConfig::keepalive_interval`, advance only the peer clock, and\nmeasure the receiving\n  session's poll.\n- Witness non-vacuity with `MessageKind::KeepAlive` receives\n(`peer_metrics` →\n`messages_received_by_kind`), not a plain send count. Also assert the\nreceiver sends nothing\nduring the measured poll, so the region contains the peer's keepalive\ndelivery only.\n- Assert the same 1 operation / 1,024 byte ceiling (current tree: 1\nallocation / 960 bytes) and\nno growth across two measured cycles, then queue three keepalives into\none receiving poll at\n  the same bound.\n- Parameterize the pair builder by protocol config, sync config, and\ndisconnect timeout. The\nquality-report phase keeps its previous 2-second (builder-default)\ntimeout and report-only sync\nconfig; the keepalive phase uses 30 seconds because keepalives have no\nreply and the batch\nintentionally queues three without a receiver poll. No production code\nchanges.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change; no\nproduction code modified)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`tests/periodic_allocation_contract.rs::periodic_report_and_keepalive_allocations_are_bounded_and_do_not_accumulate`\n  (renamed from the report-only test; still one test in the binary).\n\n**Red / non-vacuity controls (both temporary and reverted):**\n\n- Production allocation mutation in `MessageBody::KeepAlive => ()`\n(temporary `vec![0_u8; 64]`):\ntargeted run failed with `cycle 0 keepalive used 2 allocation operations\n(ceiling 1):\n  Stats { allocations: 2, ..., bytes_allocated: 1024 }`.\n- Keepalive suppression (`keepalive_interval: Duration::MAX`): targeted\nrun failed at the\nwarm-up witness with `the keepalive warm-up peer sent nothing, so the\nphase never crossed the\n  keepalive interval`.\n\n**Commands and results:**\n\n```text\ncargo nextest run --test periodic_allocation_contract          1 passed (20/20 repeated)\ncargo test --test periodic_allocation_contract                 1 passed (10/10 repeated)\ncargo nextest run --release --test periodic_allocation_contract 1 passed\ncargo fmt --all -- --check && cargo c && cargo tf              3,042 passed / 515 skipped\ncargo tfull                                                    3,857 passed / 78 skipped\ncargo test --doc                                               160 passed / 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  clean\npython3 scripts/ci/agent-preflight.py --full --auto-fix        all checks passed\n```\n\n**Environment:** Linux x86_64 devcontainer, Rust stable, nextest default\nprofile; the release run\nuses the same fixture.\n\n## Related Issues\n\nCloses #811. Relates to #674, #527, #666, #676, #823, #826.\n\n## Risks and Rollback\n\n- Risk: the keepalive phase measures the *receiving* poll, matching the\nissue. A sender-only\nkeepalive allocation regression remains outside this contract, as it is\nfor the quality-report\n  sender.\n- Risk: process-global `stats_alloc` remains load-sensitive for other\nfixtures (#823/#826); this\nbinary stayed single-test and passed 31 repeated local runs plus a\nrelease run.\n- Rollback: revert this test-only commit; no production behavior, wire\nformat, or public API is\n  affected.",
          "timestamp": "2026-12-06T19:03:46Z",
          "tree_id": "4614c09a30865f6a4d176a3d49e49b6024e04ba3",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/8c5cf9e58879f0f5be8d2a3ed7d24b51857b9d01"
        },
        "date": 1796584620754,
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
            "value": 86,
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
            "value": 24,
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 105,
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
            "value": 98,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 2",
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
            "value": 204,
            "range": "± 3",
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
            "value": 237,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 386,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 5",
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
            "range": "± 0",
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
            "value": 209,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 267,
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
            "value": 368,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 514,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 1",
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
            "value": 479,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 604,
            "range": "± 7",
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
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 344,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 541,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 791,
            "range": "± 29",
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
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 758,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35921,
            "range": "± 379",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 177753,
            "range": "± 1734",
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
          "id": "069b5b0f4065f711ae0c757123a5abe4d3015413",
          "message": "test(sessions): pin relay content and the budget boundary (#816) (#863)\n\n## Goal\n\nClose #816 by pinning the two relay-test gaps found by the #814\nfresh-context review:\n\n1. the N=16 relay-journal comment arithmetic (39 vs 38 entries),\n2. relay content beyond the remote Ready entries, and\n3. the `full_journal_count == relay_budget` canonical-branch boundary.\n\nNo production behavior changes.\n\n## Description\n\n- Fix the N=16 comment: the relay journal is 38 entries (14 remote\ninventory + 14 remote Ready +\n  10 backfill), not 39.\n- Add `bounded_relay_slice_pins_inventory_ready_and_backfill_content`: a\n9-entry full journal\n(3 remote inventory + 3 remote Ready + 2 relayed backfill + local Ready)\nis above the N=16\nbudget of 8, so the rotating slice runs. Seeded cursor 2 crosses all\nthree artifact classes:\nlocal Ready, `inv3, ready4, ready5, ready6, backfill0, backfill1, inv1,\ninv2`; the exact\nper-endpoint `DropReport`/`DropBackfill` sequence is asserted and the\ncursor returns to 2.\n- Add `full_journal_at_the_relay_budget_keeps_canonical_order`: 3 remote\ninventory + 4 locked\nReady + 1 backfill = 8 == budget. The canonical branch emits inventory,\nReady, backfill and\n  resets the seeded cursor (3) to 0.\n- Both fixtures keep the quorum above the report count and pin the\nattempt start, so the drive\n  call cannot commit or time out during the measured poll.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change; no\nproduction code modified)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`src/sessions/p2p_session/tests.rs::bounded_relay_slice_pins_inventory_ready_and_backfill_content`\n-\n`src/sessions/p2p_session/tests.rs::full_journal_at_the_relay_budget_keeps_canonical_order`\n- Comment-only correction in\n`n16_removal_bounds_relayed_drop_control_journal_per_poll`.\n\n**Red controls (temporary, reverted):**\n\n- `full_journal_count <= relay_budget` → `<`: boundary test fails with\n  `endpoint batch 0 diverged from the canonical full-journal order`.\n- Removing the remote-inventory `relay_journal.extend` block:\nmixed-content test fails with\n`the bounded slice must relay every journal entry exactly once per\nendpoint` (`left: 84`,\n  `right: 126`).\n\n**Commands and results:**\n\n```text\ncargo nextest run --lib --features hot-join,tokio,json -E '<four relay tests>'  4 passed / 2,425 skipped\ncargo fmt --all -- --check && cargo c && cargo tf                              3,044 passed / 515 skipped\ncargo tfull (first run)                                                        FAILED on the pre-existing #826 4-player sync-test allocation row\ncargo tfull (rerun)                                                            3,859 passed / 78 skipped\ncargo test --doc                                                               160 passed / 52 ignored\nRUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features hot-join,tokio,json,sync-send --document-private-items  clean\npython3 scripts/ci/agent-preflight.py --full --auto-fix                        all checks passed\n```\n\nThe first `cargo tfull` failure is the open #826 load-sensitive row\n(`tests/allocation_contract.rs:871`, `warmed 4-player sync-test frame\nrepetition 1`, 4 allocations /\n900 bytes), the same shape PR #825 hit; the rerun passed. This PR does\nnot touch allocation\nproduction code or that fixture.\n\n## Related Issues\n\nCloses #816. Relates to #814, #815, #543, #826.\n\n## Risks and Rollback\n\n- Risk: the mixed-content fixture pins the current canonical order of\nthe three\n`relay_journal.extend` blocks. An intentional production reorder must\nupdate this oracle; that\n  is the intended signal.\n- Risk: the known #826 allocation flake can fail a full-suite run\nindependently of this PR; the\n  PR's own tests are deterministic and single-poll.\n- Rollback: revert this test-only commit; no production behavior, wire\nformat, or public API is\n  affected.",
          "timestamp": "2026-12-06T19:25:48Z",
          "tree_id": "c8916bcfd746a178a0f55caaed7190671acd69fe",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/069b5b0f4065f711ae0c757123a5abe4d3015413"
        },
        "date": 1796585821455,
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
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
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
            "value": 21,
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
            "value": 72,
            "range": "± 1",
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
            "value": 88,
            "range": "± 1",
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
            "value": 206,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 172,
            "range": "± 4",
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
            "value": 405,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 102,
            "range": "± 16",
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
            "value": 129,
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
            "value": 192,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 261,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 359,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 500,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 237,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 348,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 471,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 587,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 82,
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
            "value": 347,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 571,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 801,
            "range": "± 19",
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
            "value": 49,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 183,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 758,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36287,
            "range": "± 386",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 179346,
            "range": "± 516",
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
          "id": "2c8967302087ddd76172b5b078c576cc918ec6e2",
          "message": "test(verification): add non-vacuity controls to model-only Z3 rows (#609) (#873)\n\n## Description\n\nCloses the remaining half of #609: every `model_only` Z3 row now carries\na recorded control. The 28 tautologies were already retired in #833;\nthis PR adds a control to the 26 rows that had none (25 same-model\npositive reachability witnesses plus one guard-sensitivity mutation for\nthe frame-discard row), leaving the 3 already-controlled rows and the 9\n`witness_only` rows unchanged.\n\n**Goal:** an UNSAT model query cannot silently become vacuous when its\npremises drift inconsistent. Each row builds its premise ASTs **once**,\nand the `check_property` helper applies that same `premises` slice to\nboth the proof's UNSAT query and the control's SAT query. Because the\ncontrol cannot diverge from the proof's premises, a contradictory\npremise makes the control fail. The frame-discard control instead pins\nthe `distance < INPUT_QUEUE_LENGTH` boundary and shows the aliasing\ncollision the guard excludes.\n\nThe `[z3_proof_strength]` classification is unchanged (all 29 rows\nremain `model_only`); no test is deleted, skipped, renamed, or weakened.\nThe Z3 rows are still model artifacts, not production-code proofs — the\nRust tests and Kani harnesses remain the production controls.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main` reports no mapped impact;\ntests/docs only)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nAll 26 corrected rows have a control: 25 non-vacuity witnesses (the\nproof's exact premise slice plus the positive conclusion must be `Sat`)\nand one guard-sensitivity mutation for `z3_proof_frame_discard_safety`\n(at `distance == INPUT_QUEUE_LENGTH` the positions alias, so the guard\nis load-bearing).\n\nReview rounds 1-2 (automated review) correctly noted that a witness\nwhich re-creates the proof premises with fresh symbols can drift from\nthe proof. Fixed on head `8dfbdeae`: every control now shares the\nproof's actual premise ASTs through `check_property`, so adding a\ncontradictory premise to the proof also makes the control fail. Red\nevidence: temporarily adding `frame < 0` to\n`z3_proof_frame_addition_bounded`'s premise list left the proof\nvacuously UNSAT but failed the control (`assertion ... Z3 should find a\nreachable non-negative frame + delay result`, exit 100); reverted.\n\nReview round 3 (CodeRabbit) found two valid gaps, fixed on head\n`b72238de`: the frame-discard row now also asserts the collision is\nUNSAT under the guarded premises (weakening `distance <\nINPUT_QUEUE_LENGTH` to `<=` fails it; exit 100 recorded), and the\nmanifest/formal-spec coverage claim now distinguishes the 26\nshared-premise controls (25 positive witnesses + 1 boundary mutation)\nfrom the 3 pre-existing controls.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no production code\nchanged\n- [x] I have added tests that prove my fix is effective or my feature\nworks (the controls are the tests)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (manifest comment,\n`z3.rs` header, formal-spec v1.12 + wiki mirror)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot applicable: tests/docs only, no `pub` API or observable behavior\nchange\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/verification/z3.rs`: 26 controls (one per previously\nuncontrolled `model_only` row) built on a shared-premise\n`check_property` helper; the frame-discard row uses a boundary mutation.\nTest count/names unchanged: 38.\n\n**Manual testing performed:**\n\nZ3 lane (the exact CI command, local Z3 5.1.0 via the Python solver\npackage):\n\n```bash\nexport Z3_LIBRARY_PATH_OVERRIDE=/usr/local/lib/python3.13/dist-packages/z3/lib\nexport LD_LIBRARY_PATH=\"$Z3_LIBRARY_PATH_OVERRIDE${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}\"\nexport Z3_SYS_Z3_VERSION=5.1.0\ncargo nextest run --locked --profile ci --test verification --features z3-verification -E 'test(z3)'\n```\n\n- Baseline `main` @ `1dda5eac`: 38 passed, 226 skipped.\n- Final PR head `b72238de`: **38 passed, 226 skipped**.\n- Vacuity control: temporarily adding `frame < 0` to\n`z3_proof_frame_addition_bounded`'s premise list left the proof\nvacuously UNSAT but failed the shared-premise control (exit 100);\nreverted.\n- Guard mutation: changing `distance < INPUT_QUEUE_LENGTH` to `<=` in\n`z3_proof_frame_discard_safety` failed the new UNSAT collision query\n(exit 100); reverted.\n- Plan hygiene: the temporary `PLAN.md` claim was released, so the PR\nhas no net `PLAN.md` change; `check-plan-hygiene.py` passes.\n\nOther lanes:\n\n- `cargo clippy --locked --tests --features z3-verification -- -D\nwarnings` → clean\n- `cargo c` → clean\n- `cargo tf` → 3,044 passed / 515 skipped\n- `cargo tfull` → 3,859 passed, 78 skipped (1 slow)\n- `cargo test --doc` → 160 passed, 52 ignored\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → clean\n- `python3 scripts/verification/model-impact.py check` → OK (11\ncomponents, 43 symbols, 97 artifacts)\n- `python3 scripts/hooks/check-plan-hygiene.py` → clean\n- `python3 scripts/docs/check-links.py` (1,544 links, 0 errors),\n`check-wiki-sync.py` (30 files in sync), markdownlint, `typos`,\n`check-doc-claims.sh` → clean\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed\n\nNo WASM/endian lane is triggered: no production, wire, hash, float,\nschedule, or session behavior changed.\n\n## Risks and Rollback\n\n- **Risk:** a control could drift from the proof. Mitigated\nstructurally: `check_property` receives one `premises` slice and applies\nit to both the UNSAT and SAT queries, so the control cannot re-create\nthe premises independently. The frame-discard row is the only separate\npremise set and is explicitly a guard-sensitivity mutation.\n- **Residual risk:** the Z3 lane is not a required PR gate (it runs on\nnon-PR events); the exact CI command was run locally and is recorded\nhere.\n- **Rollback:** revert this squash commit. It removes only added test\ncontrols, comments, and docs; no production behavior depends on it.\n\n## Related Issues\n\nFixes #609.",
          "timestamp": "2026-12-07T02:21:18Z",
          "tree_id": "2991921946b35d9952e0058174470eae320e02cd",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2c8967302087ddd76172b5b078c576cc918ec6e2"
        },
        "date": 1796610832810,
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
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 109,
            "range": "± 18",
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
            "value": 23,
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
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 58,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 6",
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
            "value": 122,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 135,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 182,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 255,
            "range": "± 3",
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
            "value": 65,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 76,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 109,
            "range": "± 9",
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
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 206,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 250,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 324,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 168,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 220,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 301,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 384,
            "range": "± 9",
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
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 393,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 641,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 966,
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
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 444,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 27813,
            "range": "± 881",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 128086,
            "range": "± 2486",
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
          "id": "f84caf6028ba91537a893fb311ba403eabc6bc81",
          "message": "refactor(spectator): extract drop-witness convergence (#830) (#875)\n\n## Description\n\nContinues the #593/#830 modularization with a bounded\n**production-library** slice: extracts the spectator disconnect-witness\n/ freeze-frame-convergence block from\n`src/sessions/p2p_spectator_session.rs` into\n`src/sessions/p2p_spectator_session/convergence.rs`.\n\n**Goal:** give the spectator's per-host drop-witness table, epoch\nwatermark, freeze convergence, and canonical snapshot commit a single\nresponsibility boundary without changing behavior.\n\n- `p2p_spectator_session.rs`: 2,547 -> 1,929 lines.\n- `p2p_spectator_session/convergence.rs`: 631 lines (new inherent-method\nmodule, `use super::*;`).\n- Moved methods: `snapshot_freeze_frame`, `converged_drop_status`,\n`witness_host_status_reports`, `reactivation_provenance`,\n`consume_drop_witnesses`, `witness_adopted_drop`,\n`try_commit_ready_frames`, `try_commit_ready_frames_with_pending_host`,\n`detect_snapshot_disagreement`, `commit_canonical_snapshot`,\n`handle_host_input`, `converge_latched_drop_status`.\n- Only visibility changes: `try_commit_ready_frames`,\n`commit_canonical_snapshot`, `handle_host_input`,\n`witness_host_status_reports`, and `reactivation_provenance` are\n`pub(super)` because the parent and the sibling test module call them.\nNo public API item changed.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [x] `waived: behavior-preserving module split (#830), approver\nwallstop, expires 2026-12-21` — recorded in\n`docs/specs/verification-manifest.toml`; the moved text and the mapped\nspectator-reactivation tests are unchanged\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below) — not applicable: no proof changed; the\nmapped tests are unchanged.\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` now reports `verification update: waived by wallstop until\n2026-12-21`; `model-impact.py check` passes (11 components, 43 symbols,\n97 artifacts). The component's `paths`/`symbols` now name\n`convergence.rs` for the moved symbols and keep\n`merge_connection_status` on the parent.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no logic or\nerror-handling change\n- [x] I have added tests that prove my fix is effective or my feature\nworks — the existing 38+ spectator tests are unchanged and pass; the\nmoved block is identical after visibility normalization\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (module docs,\nmanifest paths/symbols, generated alignment doc + wiki mirror)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot applicable: internal refactor, no public API or observable behavior\nchange\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Extracted block is byte-identical to `HEAD` after removing the\n`pub(super) ` visibility prefixes: script output `blocks identical after\nvisibility normalization: True`.\n- No method remains duplicated in the parent; each moved method has\nexactly one definition in `convergence.rs`.\n- Public API census: `2940 symbols` — unchanged (`python3\nscripts/api/public_api_census.py --check`).\n- Mapped tests pass unchanged:\n-\n`sessions::p2p_spectator_session::tests::spectator_connection_status_merge_converges_freeze_and_follows_reactivation`\n-\n`sessions::p2p_spectator_session::tests::within_cycle_pre_drop_epoch_blocks_follow_post_drop_epoch_follows`\n\n**Full local validation:**\n\n- `cargo fmt --all -- --check` → clean\n- `cargo c` (`clippy --workspace --all-targets --features tokio,json`) →\nclean\n- `cargo tf` → **3,044 passed / 515 skipped**\n- `cargo tfull` → **3,859 passed, 78 skipped**\n- `cargo test --doc` → **160 passed, 52 ignored**\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` → clean\n- `python3 scripts/verification/model-impact.py check` → OK; `affected`\nreports the recorded waiver\n- `python3 scripts/hooks/check-plan-hygiene.py` → clean\n- `python3 scripts/docs/check-links.py`, `check-wiki-sync.py`,\nmarkdown/typo checks → clean\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` → all checks\npassed\n\nNo wire/hash/float/session logic changed, so no WASM/endian lane is\ntriggered beyond the normal PR gate.\n\n## Risks and Rollback\n\n- **Risk:** a visibility/import mistake could break a call site or a\nsibling test. Mitigated by the identical-block check, the unchanged API\ncensus, the unchanged mapped tests, and the full suite.\n- **Residual risk:** the component's TLA+ specs are unchanged and were\nnot rerun; the waiver records that the move is behavior-preserving.\n`merge_connection_status` stays in the parent.\n- **Rollback:** revert this squash commit. It restores the 619 lines to\n`p2p_spectator_session.rs` and removes the new module; no data or wire\nformat is involved.\n\n## Related Issues\n\nRelates to #593, #830.",
          "timestamp": "2026-12-07T02:53:57Z",
          "tree_id": "7ebff5b1e6b24e41734e1e5bad0a29cb28712724",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f84caf6028ba91537a893fb311ba403eabc6bc81"
        },
        "date": 1796612827484,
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
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 38,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 0",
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
            "range": "± 6",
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
            "range": "± 2",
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
            "range": "± 6",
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
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 142,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 194,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 288,
            "range": "± 2",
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
            "value": 362,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 523,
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
            "value": 177,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 206,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 258,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 313,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 401,
            "range": "± 6",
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
            "value": 586,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 774,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 325,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 444,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 622,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 794,
            "range": "± 4",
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
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 422,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 680,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 962,
            "range": "± 28",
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
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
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
            "value": 232,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 1039,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 48682,
            "range": "± 781",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 232298,
            "range": "± 1922",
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
          "id": "d48eede6420baa62f25bd5b0803de1f842034982",
          "message": "refactor(coordinated-drop): extract backfill and commit staging (#830) (#877)\n\n## Description\n\nContinues the #593/#830 modularization with a bounded\n**production-library** slice: extracts the\ncoordinated-drop donor-selection, backfill-transfer, and\ncommit-certificate staging block from\n`src/sessions/p2p_session/coordinated_drop.rs` into the new direct child\nmodule\n`src/sessions/p2p_session/coordinated_drop_transfer.rs`.\n\n**Goal:** give the donor/backfill handoff and the commit certificate\ncorroboration, staging, and\nacceptance path a single responsibility boundary without changing\nbehavior.\n\n- `src/sessions/p2p_session/coordinated_drop.rs`: 5,033 -> 4,114 lines.\n- `src/sessions/p2p_session/coordinated_drop_transfer.rs`: 930 lines\n(new inherent-method module,\n  `use super::*;`).\n- Moved methods (14): `coordinated_drop_selected_donor`,\n`coordinated_drop_local_can_donate`,\n`coordinated_drop_cut_digest`,\n`coordinated_drop_local_history_complete`,\n  `coordinated_drop_backfill_plan`, `coordinated_drop_send_backfill`,\n  `coordinated_drop_required_start`, `coordinated_drop_accept_backfill`,\n`coordinated_drop_unseen_commit_corroborated`,\n`coordinated_drop_record_closed_cut`,\n`coordinated_drop_record_closed_commit`,\n`coordinated_drop_commit_is_stale`,\n`coordinated_drop_stage_commit_locked`,\n`coordinated_drop_accept_commit`.\n- Declared as a direct child of `p2p_session`, next to\n`coordinated_drop`, so every moved\n`pub(super)` keeps its existing visibility (`p2p_session` and its test\nmodule). No visibility\n  change and no public API item changed.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: mapped entry-point guard` —\n`p2p_session_modules_keep_mapped_entry_points_test_visible`\nnow pins all 14 moved methods, so the compile-time guard covers the\nextracted module for\n`provisional-ready`, `terminal-epoch`, `coordinated-barrier`,\n`coordinator-failover`, and\n  `participant-split-view`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below) —\n  not applicable: no proof changed.\n\n`python3 scripts/verification/model-impact.py affected --base\norigin/main` reports\n`verification update: present` for the affected components; no new\nwaiver is needed, and the\nself-approved waiver draft from the first revision was removed after\nreview. `model-impact.py check`\npasses (11 components, 47 symbols, 97 artifacts). The manifest paths and\nsymbols now name\n`coordinated_drop_transfer.rs` for the moved symbols, and the generated\nalignment table plus its\nwiki mirror were regenerated.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no logic or\nerror-handling change\n- [x] I have added tests that prove my fix is effective or my feature\nworks — the mapped-entry-point\ncompile guard now covers all 14 moved methods, and the existing\ncoordinated-drop tests pass with\n  identical counts\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (module docs,\nmanifest paths/symbols, generated\n  alignment doc + wiki mirror)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot applicable: internal\n  refactor, no public API or observable behavior change\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Extracted block is byte-identical to `HEAD` after rustfmt\nnormalization: script output\n`identical: True` (the moved text is 918 lines; the new file adds only\nits module header,\n  `use super::*;`, and `impl` wrapper).\n- No method remains duplicated in the parent; each of the 14 moved\nmethods has exactly one\n  definition in the tree.\n- Public API census: `2940 symbols` — unchanged (`python3\nscripts/api/public_api_census.py --check`).\n- Mapped coordinated-drop tests pass unchanged (see the full-tier run\nbelow).\n\n**Full local validation:**\n\n- `cargo fmt --all -- --check` -> clean\n- `cargo c` (`clippy --workspace --all-targets --features tokio,json`)\n-> clean\n- `cargo tf` -> **3,044 passed / 515 skipped** (9.29s)\n- `cargo tfull` -> **3,859 passed, 78 skipped** (2 slow; 88.38s)\n- `cargo test --doc` -> **160 passed, 52 ignored**\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` -> clean\n- `python3 scripts/verification/model-impact.py check` -> OK; `affected`\nreports `verification update: present` for the affected components\n- `python3 scripts/hooks/check-plan-hygiene.py` -> clean\n- `python3 scripts/docs/check-links.py`, `check-wiki-sync.py`,\nmarkdown/typo checks -> clean\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed\n- `cargo check --lib --no-default-features` and `cargo check --lib\n--features hot-join,tokio,json,sync-send` -> clean\n- `cargo check --target wasm32-unknown-unknown --no-default-features`\nand `cargo check -p wasm-browser-smoke --features hot-join --target\nwasm32-unknown-unknown --lib --tests` -> clean\n\nNo wire/hash/float/session logic changed, so no WASM/endian lane is\ntriggered beyond the normal PR\ngate.\n\n## Risks and Rollback\n\n- **Risk:** a visibility or import mistake could break a call site or a\nsibling test. Mitigated by\nplacing the module directly under `p2p_session` (so `pub(super)` is\nunchanged), the identical-block\n  check, the unchanged public API census, and the full suite.\n- **Residual risk:** the component's TLA+/Kani artifacts are unchanged\nand were not rerun; the\nmapped-entry-point guard is the substantive mapped test update. The\nremaining #830 large-module\n  slices and comment audit stay open.\n- **Rollback:** revert this squash commit. It restores the 918 lines to\n`coordinated_drop.rs` and\n  removes the new module; no data or wire format is involved.\n\n## Related Issues\n\nRelates to #593, #830.",
          "timestamp": "2026-12-07T06:11:35Z",
          "tree_id": "fb242c6cf15cbe9731848741cd9d8406e94b01a1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d48eede6420baa62f25bd5b0803de1f842034982"
        },
        "date": 1796624601378,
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
            "value": 72,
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
            "value": 107,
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
            "value": 57,
            "range": "± 3",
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
            "value": 114,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 177,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 243,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 72,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 82,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 91,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 129,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 150,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 184,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 208,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 248,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 314,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 171,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 301,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 390,
            "range": "± 32",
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
            "value": 77,
            "range": "± 4",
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
            "value": 648,
            "range": "± 41",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 968,
            "range": "± 14",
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
            "value": 31,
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
            "value": 435,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 28629,
            "range": "± 210",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 134178,
            "range": "± 6209",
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
          "id": "6f8af24368c14ceeda33730f21c1ff1591672427",
          "message": "refactor(p2p-session): extract player-handle queries (#830) (#878)\n\n## Description\n\nContinues the #593/#830 modularization with a second bounded\n**production-library** slice:\nextracts the player-handle classification, iteration, and address-lookup\nsurface from\n`src/sessions/p2p_session.rs` into the new direct child module\n`src/sessions/p2p_session/handles.rs`.\n\n**Goal:** give the local/remote/spectator handle queries and address\nlookup a single responsibility\nboundary without changing behavior or the public API.\n\n- `src/sessions/p2p_session.rs`: 5,235 -> 4,894 lines.\n- `src/sessions/p2p_session/handles.rs`: 357 lines (new inherent-method\nmodule, `use super::*;`).\n- Moved methods (20): `local_player_handles_iter`,\n`local_player_handles`, `local_player_handle`,\n`local_player_handle_required`, `remote_player_handles_iter`,\n`remote_player_handle`,\n`remote_player_handle_required`, `is_local_player`, `is_remote_player`,\n`is_spectator_handle`,\n`player_type`, `num_local_players`, `num_remote_players`,\n`all_player_handles_iter`,\n`all_player_handles`, `remote_player_handles`, `spectator_handles_iter`,\n`spectator_handles`,\n  `handles_by_address_iter`, `handles_by_address`.\n- Declared as a direct child of `p2p_session`, so every moved `pub` item\nkeeps its path and\n  signature. The API snapshot changes only the recorded source path.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: mapped entry-point guard` —\n`p2p_session_modules_keep_mapped_entry_points_test_visible`\n  now pins the 20 moved methods, so `model-impact.py affected` reports\n  `verification update: present` for every affected component\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below) —\n  not applicable: no proof changed.\n\n`python3 scripts/verification/model-impact.py check` passes (11\ncomponents, 47 symbols, 97\nartifacts).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**: no logic or\nerror-handling change\n- [x] I have added tests that prove my fix is effective or my feature\nworks — the mapped-entry-point\ncompile guard now covers all 20 moved methods, and the full suite passes\nwith identical counts\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no\n  warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (module docs and the\npublic API snapshot's source\n  paths)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\nnot applicable: internal\n  refactor, public API paths/signatures unchanged\n- [ ] I have updated relevant examples in the `examples/` directory —\nnot applicable\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Characterization evidence:**\n\n- Extracted block is byte-identical to `HEAD` after rustfmt\nnormalization: script output\n  `identical: True`.\n- Public API census: **2,940 symbols**, same paths and signatures; the\nsnapshot diff is exactly the\n  60 source-path rows moving from `p2p_session.rs` to `handles.rs`.\n- No method remains duplicated in the parent.\n\n**Full local validation:**\n\n- `cargo fmt --all -- --check` -> clean\n- `cargo c` (`clippy --workspace --all-targets --features tokio,json`)\n-> clean\n- `cargo tf` -> **3,044 passed / 515 skipped** (8.97s)\n- `cargo tfull` -> **3,859 passed, 78 skipped** (76.19s)\n- `cargo test --doc` -> **160 passed, 52 ignored**\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items` -> clean\n- `python3 scripts/verification/model-impact.py check` -> OK; `affected`\nreports\n  `verification update: present`\n- `python3 scripts/api/public_api_census.py --check` -> 2,940 symbols\n(snapshot refreshed for source\n  paths only)\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix` -> all\nchecks passed\n\nNo wire/hash/float/session logic changed, so no WASM/endian lane is\ntriggered beyond the normal PR\ngate.\n\n## Risks and Rollback\n\n- **Risk:** a public method's source path moves, which the API snapshot\nrecords; method paths,\nsignatures, and behavior are unchanged. Mitigated by the identical-block\ncheck, the unchanged API\n  symbol paths, the extended compile-time guard, and the full suite.\n- **Residual risk:** the remaining #830 large-module slices and comment\naudit stay open.\n- **Rollback:** revert this squash commit. It restores the 346 lines to\n`p2p_session.rs` and removes\n  the new module; no data or wire format is involved.\n\n## Related Issues\n\nRelates to #593, #830.",
          "timestamp": "2026-12-07T06:35:18Z",
          "tree_id": "fc3bfe8bb4d28920751bef1292d525c7c911eb16",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6f8af24368c14ceeda33730f21c1ff1591672427"
        },
        "date": 1796626073695,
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
            "range": "± 2",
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
            "range": "± 7",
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
            "range": "± 2",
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
            "value": 102,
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
            "value": 129,
            "range": "± 2",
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
            "value": 153,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 238,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 391,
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
            "value": 131,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 197,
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
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 375,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 499,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 239,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 335,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 471,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 604,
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
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 350,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 567,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 802,
            "range": "± 14",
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
            "value": 757,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36258,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 182471,
            "range": "± 1632",
            "unit": "ns/iter"
          }
        ]
      }
    ]
  }
}