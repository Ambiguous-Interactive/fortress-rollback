
# Network Tuning Guide

Tune from measurements, not labels such as “Wi-Fi” or “mobile.” Input delay trades local response
latency for fewer/deeper rollbacks; the prediction window trades short outage tolerance for more
speculative work. Increasing either does not repair nondeterministic game logic.

## Consistency and availability contract

**Consistency** means that peers in one session agree on the ordered inputs and deterministic game
state for every frame in their shared confirmed prefix. Speculative frames may differ and roll back;
that responsiveness is a separate property, measured by visible frame progress, rollback frequency,
and correction depth. **Confirmed availability** is also separate: measure confirmed-frame progress,
confirmation lag, and stall duration rather than inferring them from speculative rendering.

These guarantees assume a deterministic game, fixed-width network inputs, matching session and
lifecycle configuration, and an application that polls the network and drains events even while
obeying `WaitRecommendation`. The simulation harness supplies one poll opportunity per 16 ms virtual
step. Recovery measurements also require delivery to resume after the injected fault heals; a
permanent partition has no recovery-time bound.

The CAP boundary is explicit: a permanent partition cannot both advance confirmed play in every
component and preserve one history. Fortress must preserve the held confirmed prefix and stop or fail
closed until healing or a valid coordinated drop establishes one successor history. Speculative
progress during a partition is not evidence of confirmed availability. See the
[disconnect and rejoin playbook](reconnect-playbook.md) for the application-facing lifecycle.

## Measured baseline

The rows below use schema v3. At commit `8c8660b`, all ten PR-gate cells matched
`tests/simulation/baselines/sweep-v3.json` bit-for-bit (1,000 steps, seed 1), and the release-mode
full matrix passed all 136 cells (5,000 steps, seed 1) with zero desyncs and no oracle failures. The 16-player row comes
from that current full matrix. Sessions are configured for 60 FPS; the harness advances once every
16 ms, providing 62.5 update opportunities per virtual second. Runs use input delay 1, max prediction
8, and deterministic virtual time. Encoded payload demand is measured when Fortress enqueues
messages and excludes IP/UDP headers; it is not observed transport throughput. Schema v3 also records
protocol messages enqueued for eventual socket submission per player per second. The clean
two-player row is 135.8125, including one-time synchronization traffic.

The checked-in gate covers constant loss, RTT, and jitter for the listed two- and four-player cells;
the full matrix adds the 3-, 8-, 12-, and 16-player regional rows. The partition, directed-fault,
repeated-flap, and poll-stall evidence below is separate.

| Players / path | Loss / RTT / jitter | Input | Rollbacks / 100 frames | Rollback p99 | Encoded KiB/s/player | Mean / max confirmation lag | Stalls/min |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| 2 / LAN | 0% / 10 ms / 0 ms | 4 B | 0.10 | 1 | 4.73 | 1.00 / 2 | 0 |
| 2 / Wi-Fi | 1% / 50 ms / 20 ms | 4 B | 66.65 | 4 | 5.24 | 2.62 / 8 | 0 |
| 2 / mobile | 5% / 100 ms / 20 ms | 4 B | 71.06 | 7 | 5.86 | 4.33 / 8 | 15 |
| 4 / Wi-Fi | 1% / 50 ms / 20 ms | 4 B | 97.23 | 4 | 17.78 | 6.12 / 8 | 69.38 |
| 4 / severe | 15% / 200 ms / 20 ms | 4 B | 119.51 | 6 | 6.95 | 6.69 / 8 | 2,064.38 |
| 16 / regional | 1% / 100 ms / 20 ms | 4 B | 144.91 | 4 | 117.09 | 7.39 / 8 | 1,218.42 |

This table predates the session-start decode fix (#1040). In the 1,000-step gate
(`tests/simulation/baselines/sweep-v3.json`, which holds the current values) the fix cut stalls per
minute on the mobile row from 15 to 0, on four-player Wi-Fi from 66.6 to 47.8, and on the severe row
from 2,053 to 2,023. The second limit (#1244, below) then cut the four-player rows to 15 and 630.
It also removed the LAN row's one rollback and cut the two-player Wi-Fi row's
rollback p99 and max depth and max confirmation lag from 4 / 7 / 8 to 3 / 4 / 5.

The table's byte rates also predate the smaller packets (#1248), which cut the gate's 4-byte rows by a
third to a half and its 32-byte rows by 8% to 25%.

The 32-byte input rows preserve the same rollback and lag results but cost 8.05, 13.45, 19.73,
41.90, 17.79, and 220.10 KiB/s/player respectively. The N=16 row remained at zero desyncs and
confirmed through frame 3,292, but its stalls and encoded demand are a capacity warning, not a general
endorsement of 16-player full mesh. Keep network inputs fixed-width and as small as the game
permits.

## Feel scorecard

What a player notices, with realistic inputs (#1246). Each simulated player holds an input for 48 to
384 ms, and each row pools ten runs of 16 seconds with different seeds. The other settings are the
defaults: input delay 1, max prediction 8, 20 ms of jitter, and a game that waits when the session
recommends it. Rates are per player. Local input latency is 16 ms (the input delay) in every row.

- **Stalls** and **longest freeze** leave out the first second. **Start freeze** is the longest one
  that begins in that second. All players start together (#1252). Before, the first ones ran into their
  window and stood still until the last one started, for up to 800 ms in this table.
- **Corrections** are rollbacks. Depth and re-simulated frames say how large and how costly they are.

Reproduce the table:

```bash
cargo test --release --test simulation feel_scorecard_full -- --ignored --nocapture
```

| Inputs | Players | RTT | Loss | Stalls/min | Waits/min | Longest freeze | Start freeze | Corrections/min | Depth p50 / p99 | Re-simulated frames/s | KiB/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| held | 2 | 50 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 227 | 2 / 4 | 7.4 | 1.9 |
| held | 2 | 50 ms | 1% | 0.0 | 0.0 | 0 ms | 0 ms | 230 | 2 / 3 | 7.4 | 2.0 |
| held | 2 | 50 ms | 5% | 0.0 | 0.6 | 48 ms | 0 ms | 222 | 2 / 4 | 7.5 | 2.0 |
| held | 2 | 100 ms | 0% | 0.0 | 0.6 | 0 ms | 48 ms | 267 | 3 / 6 | 14.7 | 2.2 |
| held | 2 | 100 ms | 1% | 0.0 | 1.1 | 48 ms | 48 ms | 265 | 3 / 6 | 14.8 | 2.2 |
| held | 2 | 100 ms | 5% | 0.6 | 1.7 | 48 ms | 48 ms | 261 | 3 / 6 | 14.7 | 2.2 |
| held | 2 | 150 ms | 0% | 0.0 | 0.0 | 0 ms | 32 ms | 262 | 5 / 7 | 20.5 | 2.5 |
| held | 2 | 150 ms | 1% | 0.0 | 0.0 | 0 ms | 48 ms | 261 | 5 / 6 | 20.5 | 2.5 |
| held | 2 | 150 ms | 5% | 2.1 | 0.0 | 32 ms | 64 ms | 258 | 5 / 7 | 20.4 | 2.5 |
| held | 3 | 50 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 457 | 2 / 4 | 14.2 | 4.5 |
| held | 3 | 50 ms | 1% | 0.0 | 0.0 | 0 ms | 0 ms | 415 | 2 / 4 | 14.5 | 4.5 |
| held | 3 | 50 ms | 5% | 0.0 | 0.0 | 0 ms | 0 ms | 427 | 2 / 4 | 14.5 | 4.5 |
| held | 3 | 100 ms | 0% | 0.0 | 0.4 | 0 ms | 48 ms | 509 | 3 / 6 | 27.9 | 5.0 |
| held | 3 | 100 ms | 1% | 0.0 | 1.5 | 0 ms | 48 ms | 503 | 3 / 6 | 27.8 | 5.0 |
| held | 3 | 100 ms | 5% | 0.2 | 1.1 | 16 ms | 48 ms | 493 | 3 / 6 | 27.6 | 5.0 |
| held | 3 | 150 ms | 0% | 0.0 | 0.0 | 0 ms | 16 ms | 501 | 5 / 7 | 39.6 | 5.6 |
| held | 3 | 150 ms | 1% | 0.4 | 0.4 | 16 ms | 48 ms | 497 | 5 / 6 | 39.2 | 5.6 |
| held | 3 | 150 ms | 5% | 2.9 | 0.0 | 32 ms | 48 ms | 490 | 5 / 7 | 38.9 | 5.6 |
| held | 4 | 50 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 681 | 2 / 4 | 20.8 | 6.9 |
| held | 4 | 50 ms | 1% | 0.0 | 0.0 | 0 ms | 0 ms | 658 | 2 / 4 | 21.0 | 6.9 |
| held | 4 | 50 ms | 5% | 0.0 | 0.3 | 48 ms | 0 ms | 610 | 2 / 4 | 21.3 | 6.9 |
| held | 4 | 100 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 738 | 3 / 6 | 40.7 | 7.7 |
| held | 4 | 100 ms | 1% | 0.0 | 1.1 | 0 ms | 48 ms | 728 | 3 / 6 | 40.4 | 7.7 |
| held | 4 | 100 ms | 5% | 0.7 | 0.3 | 16 ms | 48 ms | 720 | 3 / 6 | 40.5 | 7.7 |
| held | 4 | 150 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 729 | 5 / 7 | 57.7 | 8.6 |
| held | 4 | 150 ms | 1% | 0.4 | 0.0 | 16 ms | 48 ms | 717 | 5 / 6 | 56.8 | 8.6 |
| held | 4 | 150 ms | 5% | 4.0 | 0.0 | 32 ms | 64 ms | 702 | 5 / 6 | 56.0 | 8.5 |
| held | 8 | 50 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 1411 | 2 / 3 | 42.3 | 17.8 |
| held | 8 | 50 ms | 1% | 0.0 | 0.0 | 0 ms | 0 ms | 1328 | 2 / 4 | 43.0 | 17.7 |
| held | 8 | 50 ms | 5% | 0.0 | 1.0 | 0 ms | 224 ms | 1311 | 2 / 4 | 42.6 | 17.7 |
| held | 8 | 100 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 1474 | 3 / 5 | 82.5 | 19.7 |
| held | 8 | 100 ms | 1% | 0.0 | 0.3 | 16 ms | 48 ms | 1446 | 3 / 5 | 81.4 | 19.6 |
| held | 8 | 100 ms | 5% | 0.8 | 0.7 | 48 ms | 48 ms | 1417 | 3 / 6 | 81.0 | 19.6 |
| held | 8 | 150 ms | 0% | 0.0 | 0.0 | 0 ms | 0 ms | 1451 | 5 / 6 | 115.4 | 21.7 |
| held | 8 | 150 ms | 1% | 0.3 | 0.0 | 16 ms | 64 ms | 1419 | 5 / 6 | 113.2 | 21.5 |
| held | 8 | 150 ms | 5% | 9.5 | 0.0 | 32 ms | 80 ms | 1386 | 5 / 6 | 111.3 | 21.4 |
| every frame | 2 | 100 ms | 1% | 0.0 | 1.1 | 48 ms | 48 ms | 2799 | 3 / 6 | 157.6 | 3.4 |
| every frame | 3 | 100 ms | 1% | 0.0 | 1.5 | 0 ms | 48 ms | 3371 | 4 / 6 | 204.7 | 7.4 |
| every frame | 4 | 100 ms | 1% | 0.0 | 1.1 | 0 ms | 48 ms | 3467 | 4 / 6 | 224.3 | 11.2 |
| every frame | 8 | 100 ms | 1% | 0.0 | 0.3 | 16 ms | 48 ms | 3485 | 4 / 5 | 244.1 | 27.7 |

The last four rows change every input on every frame, the worst case for prediction. The command
prints that case for every path.

With three or more machines a frame is confirmed only after every machine's report, which costs an
extra network trip. The game may therefore run twice `max_prediction` frames past the confirmed
frame, but never more than `max_prediction` past the inputs it received (#1244). Before that, these
rows stalled 11 to 26 times a second at 100 ms or more. What it costs with three or more machines:

- **Work:** 1.4 to 2 times as many re-simulated frames at 100 ms, and 2 to 2.8 times at 150 ms.
  Before, the game stood still instead.
- **Memory:** 17 saved states instead of 9 at the default window. For a 256 KiB state that is 2 MiB
  more. Sparse saving keeps as many, and one of its corrections can re-simulate 16 frames.
- **Bandwidth:** up to 85% more packets, because the game sends one for each frame it no longer skips.
  Smaller packets (#1248) more than pay for it: at 100 ms with 1% loss, 4 players sent 7.0 KiB/s each
  (11.2 before both changes) and 8 players 18.0 KiB/s (32.5 before).

### Targets

These are the goals for held inputs.

| Column | Target for every row | Rows that miss it today |
| --- | --- | --- |
| Stalls | at most 5 a minute | 8 players at 150 ms with 5% loss (9.5) |
| Longest freeze | at most 50 ms | none |
| Start freeze | at most 250 ms | none |
| Correction depth p99 | at most 8 frames | none |
| Re-simulated frames | at most 60 a second for up to 4 players | none |
| Local input latency | at most 16 ms | none |

`gate_rows_reach_the_feel_targets` holds the four rows of the PR gate to every target. The PR gate `feel_pr_gate` also holds these rows to `tests/simulation/baselines/feel-v1.json`: 2, 3 and 4
players at 100 ms, and 4 players at 50 ms, all with 1% loss and four seeds. It fails when a column
gets worse by more than 5% and a small margin. If a change trades one column for another, refresh the
baseline with `FORTRESS_FEEL_BLESS=1` and explain the trade in the PR.

## Pacing and liveness cliffs (measured)

The severe 4-player baseline row fills both windows; the mobile 2-player row fits the default
window. A deterministic ablation (`tests/simulation/pacing_cliff.rs`, the same gate cells, seed 1, 1,000
steps, input delay 1 unless noted) separates the mechanisms. Advance stalls count every
`advance_frame` refused because a window was full; resimulated frames measure the
rollback work that a wider window exposes.

| Cell | Max prediction | Input delay | Advance stalls / 16 s | Resimulated frames | Mean confirmation lag | Final confirmed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 / mobile | 8 | 1 | 1 | 4,956 | 4.32 | 947 |
| 2 / mobile | 12 | 1 | 0 | 4,961 | 4.33 | 947 |
| 2 / mobile | 16 | 1 | 0 | 4,961 | 4.33 | 947 |
| 4 / severe | 8 | 1 | 532 | 18,868 | 14.05 | 723 |
| 4 / severe | 12 | 1 | 6 | 24,121 | 16.33 | 854 |
| 4 / severe | 16 | 1 | 1 | 26,209 | 17.20 | 854 |
| 4 / severe | 24 | 1 | 0 | 26,849 | 17.38 | 854 |
| 4 / severe | 8 | 3 | 159 | 15,739 | 13.72 | 818 |
| 4 / lossless 200 ms RTT | 8 | 1 | 26 | 24,837 | 15.33 | 923 |
| 4 / lossless 200 ms RTT | 4 | 1 | 1,886 | 6,236 | 7.27 | 466 |
| 4 / 10 ms RTT, 15% loss | 8 | 1 | 0 | 4,306 | 4.50 | 900 |
| 4 / 10 ms RTT, 15% loss | 4 | 1 | 71 | 4,055 | 4.46 | 880 |
| 4 / 10 ms RTT, lossless | 8 | 1 | 0 | 3,186 | 3.62 | 978 |

The dominant mechanism is confirmation headroom: the confirmed prefix trails by roughly the
slowest one-way path (plus loss and jitter recovery), and no controller can confirm a frame whose
inputs have not arrived. The isolation rows separate the terms. The default window covers a
**lossless** 200 ms path. At half that window the same path cost 1,886 stalls, while 15% loss on a
10 ms path cost 71. Latency fills the window; loss adds recovery time on top.

The mobile row's confirmation tail fits the default window: it records one stall, and widening the
window changes neither resimulation nor confirmation lag. On the severe row 12 frames remove nearly
all stalls for 28% more resimulation, and more than 16 frames add only work. Before all
players started together (#1252), that row still stalled 138 times at 24 frames.

`WaitRecommendation` does not substitute for window sizing under uniform high RTT. An application
that obeys every recommendation (`AppModel::Obey`) saw no recommendation on the severe row, and
no fewer advance stalls; at a 24-frame window, which does not stall, it saw two and waited 6 frames. The symmetric `RTT/2` frame-age estimate removes most
of the transport offset from the *frame-advantage* signal, so the advisory stays near zero even
while confirmation is a one-way trip behind. Continue polling and draining while obeying it, but
size the prediction window from the measured path.

Raising input delay is a separate lever. At a fixed eight-frame window, delay 3 cut severe stalls
by 70% and resimulation by 17% while adding 33 ms of local input latency; it does not remove the
window boundary. This ablation retains no session-controller change: transport headroom explains
the measured effects, and the input-latency and simulation-cost tradeoffs stay with the
application.

The clock-skew correction sawtooth and H-BLOAT drain behavior have their own deterministic probes.
The H-SKEW phase experiment pins every obeyed wait to the three-frame dead band, repeats the lag
range without creep across quarters, and tracks correction duty to the injected drift; the H-BLOAT
treatment reduces work without changing the sampled queue. Neither is a stall mechanism, so this
ablation retains no controller change for them either.

The PR gate also records `stalls_per_min` and `confirmation_lag_mean`; regressions beyond 25% plus
two stalls per minute, and 10% plus 0.25 frames respectively, fail the sweep so this cliff cannot
move silently.

## Representative-state qualification

`tests/representative_perf.rs` runs real `P2PSession` meshes over an in-memory fabric with
configurable snapshot payloads, a small deterministic 2D reference game, per-frame simulation work,
latency/jitter/loss through the adapter, input delay, prediction window, and player count. It
records frame-service percentiles, rollback and presentation-replay work, adapter queue depth/age,
allocations, bandwidth, and confirmation progress. The normal suite runs a small smoke row; the full
ledger is a release-mode manual/nightly run:

```bash
FORTRESS_PERF_ENFORCE=1 FORTRESS_PERF_OUT=/tmp/representative-perf.jsonl \
cargo nextest run --release --features tokio,json --run-ignored ignored-only \
  -E 'test(representative_tier_ledger)' --test representative_perf --no-capture
```

Reference release measurements on the development host (state bytes / per-frame work bytes,
configured adapter latency/jitter/loss, input delay, and prediction window as shown):

| Tier | Players | State | Work | Net latency/jitter/loss | Delay/predict | p50 | p95 | p99 | p99.9 | Rollbacks | Visible/duplicated | Queue max/age | Net bytes |
| --- | ---: | ---: | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2p-mobile | 2 | 64 KiB | 1 MiB | 50/10 ms / 3% | 3/12 | 0.038 ms | 0.055 ms | 0.063 ms | 0.186 ms | 347 | 347/374 | 11/48 ms | 1.64 MiB |
| 4p-wifi | 4 | 256 KiB | 4 MiB | 25/10 ms / 1% | 2/8 | 0.101 ms | 0.235 ms | 0.514 ms | 0.628 ms | 353 | 353/385 | 22/32 ms | 9.05 MiB |
| 4p-severe | 4 | 256 KiB | 4 MiB | 100/10 ms / 7% | 3/12 | 0.164 ms | 0.713 ms | 1.011 ms | 3.303 ms | 346 | 346/1,398 | 39/96 ms | 13.09 MiB |
| 16p-regional | 16 | 64 KiB | 2 MiB | 50/10 ms / 1% | 2/8 | 0.086 ms | 0.238 ms | 0.294 ms | 0.309 ms | 981 | 981/2,687 | 137/48 ms | 10.21 MiB |

Reference budgets for these workloads are **p99 ≤ 2 ms for 2/4 players and ≤ 6 ms for 16
players**, plus an adapter queue-age ceiling of configured latency + 2× jitter + 3 frames + 100 ms.
They are enforced only with `FORTRESS_PERF_ENFORCE=1` and are qualification thresholds for the
recorded workload, not portable latency guarantees; re-run on deployment hardware and state cost.
Visible corrections count rollback loads; duplicated frames count already-presented frames
re-simulated, so the audio/presentation replay budget is bounded by resimulated work. A performance
change is retained only when the same correctness smoke stays green and its improvement exceeds
measured run variance on the target workload.

## Transport bound evidence

Built-in adapters cap each receive poll at 256 raw attempts and 256 decoded messages, and
`SessionMetrics::socket` reports the actual adapter accepted sends, failures, raw receives,
decode rejects, cap saturation, queue depth, and oldest queue wait. Deterministic and real-path
tests pin the bound:

- The receive-cap test offers 256 malformed datagrams followed by one valid datagram. The first
  poll reports 256 raw receives, 256 rejects, no decoded messages, and exactly one cap saturation;
  the valid datagram decodes on the next poll.
- A real loopback sampler offers 100 datagrams through a seeded 25% `ChaosSocket` send loss. The
  sender's accepted sends plus adapter drops equal 100, and the receiver's decoded count never
  exceeds accepted sends. `SessionMetrics::socket` therefore separates offered, adapter-accepted,
  and delivered traffic instead of inferring all three from enqueue demand.
- A 200 ms queued adapter path reports one held packet with a 0 ms oldest wait immediately, a 75 ms
  oldest wait after 75 ms of virtual time, and a zero-depth/zero-age queue after delivery.
- A 150-step (2.4 s) peer suspension under an explicit five-second disconnect timeout resumes; both
  peers confirm more than 500 frames, stay within the prediction window of each other, and replay
  exactly. This is the deterministic acceptance side of the browser-suspension checklist item.

The bandwidth, MTU/fragmentation, and NAT-rebinding rows remain in the partition and census
evidence below; unsupported rebinding still follows the fail-closed replacement flow in the
[reconnect playbook](reconnect-playbook.md).

### Acknowledgement-bounded confirmation experiment (#388)

The #386 one-way row and the deterministic 250 ms / 15% `ChaosConfig::terrible_network` arm now
record each peer's current frame, receipt-based confirmed frame, and every remote endpoint's newest
acknowledged local input. Measured results:

- #386: shared cut 95, receipt-based confirmed 104 (a 9-frame bounded tail), isolated peer's last
  acknowledged input 95. Always-ack and half-window-gated exposure would both stop at the cut, so
  they meet the tail goal. Since #1138 the peer reports 95 again once the majority's removal
  certificate reaches it; the tail remains visible only until then.
- Terrible network (2 peers, virtual clock, seeds 42/43): the peak distance from current frame to
  the always-ack floor is 16 and 17 frames. The default prediction window is 8, and the half-window
  gate is active throughout. Both candidates therefore stall survivor progress; the rejected
  prototype's 38/100 frames is the expected consequence.

Decision: retain the documented bounded terminal-tail contract. Removing the tail without that
liveness cost needs a bounded input archive and a pacing-aware exposure policy, which remains
future work rather than a configuration switch. Exact replay and mutated-ack controls pin both
arms of the experiment; see `tests/simulation/partition_sweep.rs` and
`tests/network/resilience.rs`.

## Partition and directed-fault consistency evidence

At commit `ba28701`, a separate, expectation-aware schema-v6 ledger records 66 fixed-budget rows using
900 virtual steps, 4-byte inputs, and a materialized schedule at N=2/3/4/8/16. The 50 rows without
state/checksum corruption contain 35 bounded recoveries and 15 safe failures: long-heal terminal `Halt`,
permanent `Halt`, and permanent uncertified `ContinueWithout`. Every intended partition link dropped
traffic. Each directed fault window affected only link 0→1, with nonzero per-link counters matching the
mesh-global total. Reordering uses deterministic jitter and counts a copy only when it arrives after a
later-scheduled copy on the same link. Burst loss uses a seeded 0.05 per-send start probability and
length three; every row observed eight starts and an actual three-input loss run.

Asymmetric delay applies 200 ms only to 0→1 from step 100 through step 180; the reverse direction stays
clean. The matrix counted 170 delayed copies at N=2 and 132 at each larger size. At healing, new clean
sends legitimately overtake old delayed traffic, producing 26 directed reorder observations at N=2 and
22 at each larger size. Independent timing, receiver-order, payload-loss, and delayed-duplication tests
validate direction, virtual-time boundaries, and per-copy instrumentation.

Repeated flaps block every cross-component link for 20 steps (320 ms) at steps 100, 200, and 300, with
heals at 120, 220, and 320. Each heal has its own all-running and all-confirmed-progress observation.
Confirmed progress occurred seven steps after every heal except the latter two N=4 heals, which took 21
steps; every recovery preceded the next cut. Poll stalls freeze peer 1 over the half-open windows
100..120, 140..160, and 180..200. Each row observed all three 20-step freezes with unchanged current and
confirmed frames, followed by resume at the exact exclusive boundary. Longest contiguous confirmation
stalls were 20 or 21 steps (320 or 336 ms).

Sixteen matched corruption controls classify as defects with typed state/checksum, peer, and frame
evidence. Controls at N=2 and N=16 inject state corruption at frame 120 and bound detection by the
confirmed prefix at healing. Poll-stall controls corrupt a surviving peer while the oracle names the
observing peer. The 15 safe-failure rows each retain a 64-step (1.024-second) terminal plateau after a
useful pre-partition confirmed prefix. This finite observation is not a proof of permanent liveness. Odd
permanent-`ContinueWithout` rows isolate every peer. The component-scoped CAP rows add the
majority/minority shapes: an even 2/2 or 4/4 split fails closed on both sides, while a 2/1 or 6/2
split lets the strict-majority component certify the isolated drop and continue as an explicit
split match.

All 66 rows match their complete deterministic replay evidence, not only their trace hashes. Reproduce
the artifact with:

```bash
FORTRESS_SWEEP_GIT_SHA=ba287019533c01734b8f3a96430812db918a633a \
FORTRESS_PARTITION_SWEEP_OUT=/tmp/partition-matrix.jsonl \
cargo nextest run --profile ci-network-nightly --release \
  --run-ignored ignored-only -E 'test(partition_sweep_full)' \
  --test simulation --no-capture
```

The nightly `deterministic-sweep-nightly-results` artifact includes this ledger as
`partition-matrix.jsonl`. It records first divergence, sync steps, per-heal recovery timestamps,
confirmation lag, longest contiguous confirmation-stall steps, rollback work, wire bytes/packets, queue
high-water marks, and per-link injection evidence. Nondeterministic host measurements are separate from
replay identity. The exact-SHA Linux run recorded elapsed time and current/peak RSS for every row;
observed executions took 2.16–1,105.74 ms and process-wide peak RSS reached 39,542,784 bytes. These
resource figures are host-specific measurements, not portable budgets.

## Starting configurations

These are operational starting points from the
[user-guide presets](user-guide.md#network-scenario-configuration-guide),
not claims measured by the baseline above. Re-run the sweep with your input width and game-state
cost before shipping them.

| Measured condition | Input delay | Max prediction | Starting preset | Expected baseline behavior |
| --- | ---: | ---: | --- | --- |
| Stable LAN, RTT under 20 ms | 0–1 | 4–6 | `SyncConfig::lan()` | Near-zero rollback load; confirmation about 1–2 frames behind |
| Typical Wi-Fi, RTT around 50 ms and ~1% loss | 2 | 8 | defaults / `TimeSyncConfig::smooth()` | Rollback p99 around 4 in the zero-delay baseline |
| Mobile, RTT around 100 ms and ~5% loss | 3 | 12–15 | `SyncConfig::lossy()` | Baseline reaches the prediction limit and begins stalling |
| Four-player mixed Wi-Fi | 3 | 12 | defaults / `TimeSyncConfig::smooth()` | Slowest link dominates; watch per-peer queues and lag |
| Transparent relay fallback, +20–80 ms additional RTT | Re-measure | Re-measure | Start from the direct-path preset, then tune against total RTT | Research-derived sensitivity range, not a measured Fortress baseline; include relayed sessions in qualification |
| Sustained 15% loss / 200 ms RTT | Do not silently accept | N/A | matchmaking warning or alternate topology | Default baseline stalls about ten times a second |

The relay fallback row models a transport transparently relaying the same peer-to-peer datagrams;
it is not the future server-star input topology. Its latency range is a research-derived
sensitivity assumption. Measure the direct and relayed populations separately and select input
delay and prediction windows from the relayed path's observed total RTT and receipt-gap tail.

## Frame-advantage measurement limits

Each endpoint estimates the remote frame by aging the last received frame with `RTT/2`. That
assumes symmetric one-way delay: a ping-pong exchange cannot identify how the RTT divides between
directions. Smoothing reduces short-term jitter, but it cannot remove a persistent asymmetric-path
bias. This `RTT/2` packet-age estimate is separate from the controller's later division by two,
which damps the two-sided frame-advantage signal.

The bounded H-ASYM experiment compared constant 10 ms / 200 ms one-way delays against a matched
105 ms / 105 ms control at equal 210 ms RTT (`N=2`, 900 steps). The asymmetric run ended five
visual frames apart and recorded stalls of 5 versus 0, but produced zero `WaitRecommendation`
events or obeyed skips; endpoint gauges stayed in `[-1, +1]`, below the three-frame dead band.
That row demonstrates transport/prediction asymmetry without the hypothesized chronic pacing
correction. Jitter, `N>2`, and other asymmetry ratios remain outside that result, so qualify them
separately instead of treating timestamp-based one-way estimation as implemented.

## Smooth pacing, measured

`paced_frame_time` makes each frame up to 5% longer while this player runs ahead (#1247).
`WaitRecommendation` waits for a lead of 3 frames and then asks for all of them at once. The table
compares them: one minute, 6 seeds, 60 ms RTT, 1% loss, 10 ms of jitter, and held inputs.

| Match | Pacing | Waits/min | Stalls/min | Longest freeze (frames) | Rollbacks/min | Re-simulated frames/s, most and fewest |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 2 players, equal clocks | event | 0.0 | 0.0 | 0 | 234 | 10.2 and 4.5 |
| 2 players, equal clocks | paced | 0.5 | 0.0 | 1 | 262 | 7.4 and 7.3 |
| 2 players, 60 and 59.94 Hz | event | 1.5 | 0.0 | 3 | 200 | 12.1 and 3.1 |
| 2 players, 60 and 59.94 Hz | paced | 4.3 | 0.0 | 1 | 251 | 7.5 and 6.9 |
| 2 players, 60 and 59.7 Hz | event | 8.8 | 0.0 | 3 | 182 | 13.4 and 2.2 |
| 2 players, 60 and 59.7 Hz | paced | 9.2 | 0.0 | 1 | 248 | 8.9 and 5.7 |
| 2 players, 60 and 59 Hz | event | 30.0 | 0.0 | 3 | 165 | 14.9 and 1.4 |
| 2 players, 60 and 59 Hz | paced | 30.4 | 0.0 | 1 | 216 | 10.9 and 3.2 |
| 2 players, 10 ms there and 90 ms back | event | 0.8 | 0.0 | 3 | 263 | 12.9 and 11.5 |
| 2 players, 10 ms there and 90 ms back | paced | 8.8 | 0.0 | 1 | 263 | 12.4 and 11.7 |
| 2 players, a 0.1 s hang every 10 s | event | 7.5 | 0.4 | 3 | 191 | 9.0 and 6.6 |
| 2 players, a 0.1 s hang every 10 s | paced | 12.3 | 2.6 | 1 | 244 | 7.9 and 7.4 |
| 3 players, 20 ms one way round and 50 ms the other | event | 2.2 | 0.0 | 3 | 475 | 17.8 and 15.9 |
| 3 players, 20 ms one way round and 50 ms the other | paced | 0.3 | 0.0 | 1 | 497 | 16.9 and 16.5 |
| 4 players, equal clocks | event | 0.1 | 0.0 | 3 | 644 | 22.9 and 17.6 |
| 4 players, equal clocks | paced | 0.5 | 0.0 | 1 | 724 | 20.6 and 20.5 |
| 4 players, clocks up to 0.2% apart | event | 3.0 | 0.0 | 3 | 573 | 28.5 and 10.5 |
| 4 players, clocks up to 0.2% apart | paced | 4.2 | 0.0 | 1 | 693 | 22.3 and 17.0 |
| 4 players, the last one far away and 0.1% faster | event | 0.0 | 0.8 | 2 | 698 | 60.0 and 24.7 |
| 4 players, the last one far away and 0.1% faster | paced | 1.7 | 0.0 | 1 | 727 | 52.3 and 31.7 |
| 4 players, a 0.1 s hang every 10 s | event | 11.2 | 1.8 | 4 | 580 | 23.0 and 18.9 |
| 4 players, a 0.1 s hang every 10 s | paced | 18.4 | 3.9 | 1 | 667 | 21.9 and 19.8 |
| 8 players, equal clocks | event | 0.0 | 0.0 | 0 | 1320 | 54.4 and 31.9 |
| 8 players, equal clocks | paced | 0.6 | 0.0 | 1 | 1447 | 42.7 and 41.2 |
| 8 players, one 0.5% slower | event | 14.2 | 0.0 | 3 | 1233 | 50.3 and 15.4 |
| 8 players, one 0.5% slower | paced | 14.6 | 0.0 | 1 | 1357 | 46.6 and 16.1 |

- **Freezes:** a correction with the event stops the game for 50 ms. A correction with the pace is one
  frame that shows twice, or nothing at all in a game that can draw at any rate.
- **Rollbacks:** the event never corrects a lead below 3 frames, so the player ahead re-simulates up
  to 11 times as much as the other. The pace shares the work better, and the busiest player has less in
  every row.
- **The price:** up to 40% more rollbacks in total, because fewer players run so far behind that they
  never have to predict. Most rows have more waits, each one frame long.
- **After a hang:** the table drops the time that a hang cost. The loop in the
  [user guide](user-guide.md#the-game-loop) catches up instead, so its players stall less than here.
- **Three or more players:** unequal delays can make each player look ahead of some other one. So the
  pace follows the middle between the first and the last of the others. With the largest lead, as in
  `frames_ahead`, three equal players waited 63 times per minute for each other.
- **Many players and one that is far too slow:** the others see only half of their lead over it. With 8
  players and one that is 5% slower, the others stalled 27 times per minute, against 1 with the event.
  With 3% there were no stalls.
- **A lying player** can slow another one down by 5% at most through the pace, or make it run unpaced.

`cargo test --release --test simulation pacing_table -- --ignored --nocapture` prints the table.

## Measurement loop

1. Record RTT, loss bursts, jitter, player count, serialized input width, and simulation cost.
2. Start with the smallest input delay users tolerate and a prediction window covering the p99
   receipt gap.
3. Compare `rollback_count`, the depth histogram, `resimulated_frames`, `stall_count`,
   confirmation lag, `pending_output_len`, exact bytes and packets per second, plus the adapter's
   downstream service rate, queue depth, and oldest-message age.
4. Raise input delay when rollback work is the problem. Raise max prediction only when short
   gaps stall an otherwise healthy session and the game can afford the extra speculative work.
5. Test the same configuration at N=2 and the max supported player count. Full-mesh traffic
   and confirmation work grow with peer count.
6. Bless a new ledger only after explaining every material change.

`paced_frame_time` and `WaitRecommendation` correct a lead at runtime. They do not replace
tuning. Continue network polling while obeying them, so slowing simulation does not also delay packet
processing.
