
<p align="center">
  <img src="../assets/logo-small.svg" alt="Fortress Rollback" width="64">
</p>

# Protocol Review

**Status:** A proposal, except for the parts marked as done.
**Issues:** #1249, #1244, #1245, #1260
**Measured:** 2026-12-26 with the feel scorecard of #1246 and throwaway prototypes

The goal is rollback networking that feels great. Inherited behavior must earn its place, in this
order: correct, feels great, survives a bad or lost player, cheap, simple.

## Summary

1. **Three or more players stall because confirmation takes one network trip more than the window
   allows for.** Two separate limits fix it without a wire change: 805 stalls a minute become 0.2
   with 4 players at 100 ms and 1% loss.
2. **A player who sends different inputs to different players is noticed within about one trip**
   (#1260, done): each input packet carries 4 bytes that sum up what its sender received from others.
3. **A rule for repairing that lie holds in a check of one input**, with four or more machines, one
   liar, and nobody crashing or leaving. Repeated lies can still stall the match. **With three machines
   no rule can work** unless inputs are signed (#1261); until then the match goes on. With two machines
   the lie does not exist.
4. **The longest freezes come from the start of a match and from crashed players**, not from play.

## Verdicts

| Part | Verdict | Why |
| --- | --- | --- |
| [Handshake and start](#handshake-and-start) | **Changed** | Players started at different times, which froze the first ones for up to 1.2 s. Now they start together (#1252) |
| [Input sending and loss recovery](#input-sending-acknowledgement-and-loss-recovery) | **Keep** | Resending more often doubles the traffic and removes few stalls |
| [Prediction window](#prediction-window-and-confirmation) | **Changed** | One number did two jobs; it is split now (#1244) |
| [Confirmation](#prediction-window-and-confirmation) | **Keep** the rule | Waiting for all reports keeps player drops safe (#1244). A comparison next to it notices lies (#1260) |
| [Clock pacing](#clock-pacing) | **Change**, after a measurement | Whole-frame waits of 3 or more frames (#1247) |
| [Input delay](#input-delay) | **Change** | A session cannot lower it, and cannot raise it with several local players (#1257) |
| [Checksums and desync detection](#checksums-and-desync-detection) | **Keep** | It is the only check of the game state itself |
| [Player removal](#player-removal) | **Keep** the votes, **change** the lie at the cut and the timeout | One lie halts everyone (#1245); a crash freezes everyone for over 2 s (#1255) |
| [Hot-join](#hot-join) | **Keep** | Complex, but it is a feature of its own, and off by default |
| [Spectators](#spectators) | **Keep** | They follow confirmed inputs and cannot slow the players |
| [Wire format](#wire-format) | **Changed** (#1248) | 80 to 90% of the bytes were not input |
| [Topology](#topology) | **Keep** the mesh | A relay adds a trip to every input; not measured |

Nothing is marked "remove". The parts that looked removable each protect a tested case: the reports
protect drops, and the floor rounds protect a double failure
([confirmed-frame fold](confirmed-frame-fold.md)).

## How the numbers were made

Each row pools ten seeds of 16 seconds, with 20 ms of jitter and inputs held for 48 to 384 ms.
[Tuning](../tuning.md) explains the columns and has the command. RTT is the round trip. Rates are per
player. The prototypes were switches in a private copy. The simulator checked after every run that
all players computed the same states; every measured run passed.

## Prediction window and confirmation

### What happened before #1244

A player confirms a frame when it has every input for it, **and** every other player has reported the
same. The second condition comes from GGPO
([p2p.cpp, lines 196 to 240](https://github.com/pond3r/ggpo/blob/7ddadef8546a7d99ff0b3530c6056bc8ee4b9c0a/src/lib/ggpo/backends/p2p.cpp#L196-L240)).
The game could run at most `max_prediction` (8) frames past the confirmed frame.

With two players there is nobody else to report, so the wait is one trip. With three or more it is
about two trips. At 100 ms RTT that already fills the window.

### Options, measured

| Players / RTT / loss | Variant | Stalls per min | Waits per min | Longest freeze | Corrections per min | Depth p50 / p99 | Re-simulated per s | KiB/s sent |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 / 100 ms / 1% | today | 0.0 | 1.7 | 48 ms | 266 | 3 / 6 | 14.7 | 4.0 |
| | window 16 | 0.0 | 3.2 | 128 ms | 265 | 3 / 6 | 14.8 | 4.0 |
| | two limits | 0.0 | 1.7 | 48 ms | 266 | 3 / 6 | 14.7 | 4.0 |
| 3 / 100 ms / 1% | today | 706.8 | 0.0 | 96 ms | 496 | 2 / 5 | 19.6 | 7.1 |
| | window 16 | 0.0 | 3.0 | 48 ms | 506 | 3 / 6 | 28.4 | 8.7 |
| | two limits | 0.0 | 4.1 | 48 ms | 506 | 3 / 6 | 28.1 | 8.7 |
| | resend every frame | 566.9 | 0.0 | 48 ms | 505 | 3 / 4 | 21.5 | 14.7 |
| 4 / 100 ms / 1% | today | 804.8 | 0.0 | 80 ms | 709 | 2 / 4 | 26.9 | 11.2 |
| | window 16 | 0.0 | 3.9 | 48 ms | 725 | 3 / 6 | 41.0 | 14.2 |
| | two limits | 0.2 | 5.6 | 48 ms | 729 | 3 / 6 | 40.7 | 14.2 |
| | resend every frame | 648.8 | 0.0 | 64 ms | 726 | 2 / 4 | 29.5 | 23.8 |
| 4 / 150 ms / 5% | today | 1,350.7 | 0.0 | 192 ms | 636 | 2 / 6 | 24.6 | 8.9 |
| | window 16 | 2.8 | 3.9 | 48 ms | 701 | 5 / 11 | 57.2 | 14.7 |
| | two limits | 5.7 | 4.5 | 48 ms | 708 | 5 / 7 | 56.4 | 14.8 |
| | resend every frame | 1,168.2 | 0.0 | 80 ms | 688 | 3 / 5 | 30.2 | 21.7 |
| 8 / 150 ms / 5% | today | 1,554.1 | 0.0 | 560 ms | 1,119 | 2 / 7 | 40.9 | 24.3 |
| | window 16 | 20.1 | 6.0 | 272 ms | 1,369 | 5 / 10 | 112.3 | 44.4 |
| | two limits | 15.3 | 6.9 | 48 ms | 1,398 | 5 / 7 | 112.3 | 44.9 |
| | resend every frame | 1,231.6 | 0.0 | 80 ms | 1,321 | 2 / 5 | 55.6 | 67.1 |

- **Two limits** (built in #1244). The game may run at most 8 frames past the inputs it has
  *received*, and at most 16 past the *confirmed* frame. The confirmation rule stays as it is.
- **Window 16.** The same stalls, but deeper corrections (p99 of 11 instead of 7 on a bad link), and
  longer freezes when one player waits for another.
- **Resend every frame.** Twice the traffic, and most stalls stay.
- **Confirm on receipt alone**, as GGRS does
  ([p2p_session.rs, lines 662 to 674](https://github.com/gschup/ggrs/blob/5ad0e634f98ddb7dd80aff9329a4b454e8945b45/src/sessions/p2p_session.rs#L662-L674)).
  Needs no larger window, and passed 1,080 crash runs. Rejected all the same: with five or more
  players a removal can commit without one survivor. If that survivor had confirmed an input that the
  voters never received, it could not go back. The runs did not reach that case.

**Waits** are frames that the game skips because the session asks it to. Two limits bring more of
them, 3.2 a minute on average instead of 0.3, usually three frames in a row. That is where the 48 ms
freezes come from, and it makes smooth pacing (#1247) more useful afterwards.

### Cost of two limits

- **Memory:** the session keeps 17 saved states instead of 9. For a 256 KiB state that is 2 MiB more.
  Sparse saving does not shrink the ring.
- **CPU:** 1.4 to 1.9 times as many re-simulated frames at 100 ms, and 2 to 2.8 times at 150 ms. Most
  of that is not new waste: today the game stands still instead. The most frames one update can
  re-simulate doubles from 8 to 16. The deepest correction measured with a save of every frame,
  crashes included, was 8. Sparse saving reaches 16.
- **Bandwidth:** up to 85% more in the worst row, because the game sends a packet for each frame that
  it no longer skips.
- **Wire:** none expected. `max_prediction` keeps its value in the handshake, and each player derives
  the second limit from it. Not tested: old and new versions in one match.
- **Smaller largest window:** the input queue must hold the second limit plus the input delay. With
  the default queue of 128, the largest `max_prediction` drops from 127 to 63.

### Player drops

A crash test removed one player without a goodbye, at two moments, over the 54 rows with 3, 4 and 8
players and ten seeds. All 1,080 runs went on and stayed equal, for today's rule and for each variant.
The confirmed frame does not change with two limits, so the argument for a safe cut in
[confirmed-frame fold](confirmed-frame-fold.md) still holds.

The finished change repeated the crash runs with the same result. The nightly test
`a_crash_never_stops_the_others` keeps them.

These follow the second limit, or a correction of 9 to 16 frames would end the match:

- the ring of saved states and the rollback floor (`nearest_rollback_start`);
- the trigger that resends reports to a stalled player, and the forced save of sparse saving;
- the checksum history and the point where checksums resume after a gap;
- the oldest frame that a refresh may replay, and the frames a hot-join host may serve;
- the check that the input queue holds the window and the input delay;
- the proof in [confirmed-frame fold](confirmed-frame-fold.md), which names the rollback window.

The history of received inputs in the protocol stays as it was. It only has to cover how far the two
ends of one link drift apart, and the first limit bounds that as before.

### Slow links (#388)

Issue #388 rejected a rule that waits for acknowledgements, because progress on slow links collapsed.
Two limits wait for nothing new.

| Players / RTT / loss | Today | Window 16 | Limits 8 and 16 | Limits 12 and 24 |
| --- | ---: | ---: | ---: | ---: |
| 2 / 250 ms / 15% | 575 | 1 | 545 | 6 |
| 4 / 200 ms / 5% | 1,783 | 257 | 293 | 0 |
| 4 / 250 ms / 15% | 2,057 | 829 | 810 | 17 |
| 4 / 300 ms / 1% | 2,248 | 1,032 | 977 | 5 |

Stalls per minute. Limits 8 and 16 more than halve the stalls, but a game that supports such links
must raise `max_prediction` to 12. It then pays for up to 113 re-simulated frames a second. The
one-way partition tail of #388 does not get longer, because it depends on received inputs.

## Lies about inputs

This is the combined design for #1244 and #1245. It builds on the two limits.

### Detecting the lie

Today a report says "I have every input up to frame 120". That proves that everyone has *an* input,
not the *same* input. SEA (2006) broke an earlier protocol, NEO, with this gap and closed it by
voting on a hash ([paper](https://www.comp.nus.edu.sg/~cs4344/0607s1/sea.pdf)).

**Done (#1260), detection only.** Each input packet between two machines carries a 4-byte keyed value.
It covers the inputs that its sender received from all *other* machines, up to the frames that the same
packet reports. The receiver works out the value from what it received itself. If the two differ, the
session sends `FortressEvent::InputMismatch`. Nothing waits for it, and nothing is decided by it.

- **Speed.** In the simulation the two deceived players know after one round trip: 4 steps of 16 ms at
  60 ms, 8 steps at 120 ms, at most 5 steps at 60 ms with 10% loss. The checksums need up to a second.
- **Off with two machines.** Nobody can send two versions there. Spectator links have none either.
- **Size.** 4 bytes in each input packet: 0.23 KiB/s for each other machine, so 0.7 KiB/s for each
  of 4 players.
- **Why 4 bytes are enough.** The two machines share a random secret that no other player receives.
  The liar chooses both versions, but without the secret it cannot work out which pair would give the
  same value. A blind try passes once in 4 billion. The hash is SipHash-2-4, written in this crate and
  checked against its published values. An earlier version of this review asked for 16 bytes without a
  secret; every player could then have searched for a pair.
- **A sum, not a chain.** The value adds one hash for each player and frame. So a removed player can be
  left out, and no frame must be agreed at which the value restarts.
- **After a join** the joiner has no older inputs than its first. On its links the two ends take the
  first difference of the sums as normal and compare from there. The old players go on without a gap.
- **When a slot is used again**, both ends begin a new sum for it. From then on a packet has 4 more
  bytes, which name the first frame of each such player. Without them, a packet that was sent before the
  change and arrived after it could cause a false report.

#### What it cannot catch

- **A player who can read the traffic** between the two others, for example as their relay or on their
  network. The secret travels in the handshake without encryption. Use an encrypted transport.
- **Two players who lie together**, if one of them is an end of the link: it knows the secret.
- **Who lied.** The peer that reports a difference may have invented it. So the game must not punish the
  peer in the event, which is often the other victim.
- **A peer that hides its value** or sends none. Only its own link goes blind.
- **The last inputs of a player who leaves**, because the players may hold different ones. The removal
  settles them.
- **Inputs before the first comparison on a joiner's link.** A lie there counts as normal. The links
  between the old players still show it, if the liar did not send both of them the same version.
- **A link without a secret**, when the system has no randomness (reported as a violation). With
  `ProtocolConfig::protocol_rng_seed` the secret follows from the seed, so whoever knows it can lie.
- **A player who can send packets under another player's address** and guess the open sync token. It
  could give an end a false secret, which blames an honest player. It could also end the handshake.

### Settling on one version

**Not built.** When the values differ, players would exchange their versions of the frames in question
and settle each input.
Votes are counted **by machine**, because a machine with two players would otherwise be the author and a
voter. The machine of the **author has no vote**; every other machine votes for the version it
received:

1. If more than half of the voters hold one version, it wins at once.
2. Otherwise, wait for all voters. The most votes win. In a tie, the voter with the lowest handle
   decides.

The votes decide which version to **use**. The frame is **confirmed** only when every machine has
switched and all values match again. So "confirmed" still means that everyone holds the same inputs,
and a removal can rely on it. **Equal values are not votes.** With 5 machines, a liar could send one
version to two players and another to the other two, with a matching value to each. Both sides would
then count 3 of 5 equal values.

An exhaustive check of one input with three possible versions, where every voter had received one,
found:

| Machines | One liar, the author | One liar, a voter | Author and one voter lie together |
| ---: | --- | --- | --- |
| 3 | holds | **breaks** | nobody honest is left to disagree |
| 4 to 6 | holds | holds | **breaks** |

"Holds" means that all honest players end with the same input, and with the author's own input if the
author is honest. This agrees with theory: no asynchronous protocol agrees with a third or more of
its members lying ([Bracha and Toueg 1985](https://users.dimi.uniud.it/~gabriele.puppis/teaching/Distributed%20Systems/Additional%20material/Reading%20notes/Bracha-Toueg%20asyncronous%201-crash%20consensus.pdf)).
More machines do not make this rule safe against two liars: it also breaks with 7.

### Where this design breaks

- **Three machines.** A player that sees two versions cannot know whether the author or the other voter
  lied. Any rule that repairs the input lets one player rewrite another player's inputs, or splits the
  honest two. **Ending the match is rejected**: one liar must not stop it for the others. So the match
  goes on, with a warning, until inputs are signed (#1261).
- **An author that crashed or left.** Some survivors never received its last inputs, so they have no
  vote, and the majority is gone. Then one lying survivor can split the others, or make all of them
  accept an input that the author never sent. This happens with 3, 4 and 5 survivors. **So this rule
  must not be used for a removal**; see [Player removal](#player-removal).
- **A voter that crashes while the players settle.** If it told only one survivor its version, the
  survivors can settle differently: 504 of 2,592 cases with 5 machines. If the removal carries every
  version that a survivor heard from it, all cases hold, but only while the survivors are honest.
- **Repeated lies.** Every dispute costs an exchange of about one round trip, for everyone, because
  nobody can confirm the frame before. On a link of 150 ms that can exceed the second limit. **A liar
  can then still make the match stutter or stall.**
- **Which frame differs.** The value only says that some input up to a frame differs. The rule must find
  the frame, and say who votes for it.
- **Only the rule is checked, not the protocol.** Before any code it needs a TLA+ model with loss,
  reordering, removals and hot-join.

### The seven questions of #1245

1. **Slow links:** no new wait while everyone is honest. A lie costs about one round trip.
2. **Comparing with the report:** done (#1260), without any wait.
3. **Who wins:** the majority without the author. Safe for one liar with four or more machines, while
   the author is still in the match. Three machines have no answer without signatures, and play on.
4. **Blame:** the rule blames nobody, so it removes nobody. Even with a majority, one player cannot
   prove to another who lied.
5. **Repairing state (option E):** load a state only if a majority reports the same checksum for it.
   With this design, E is needed only for bugs in the game, because the inputs agree. **Do not build
   it now.**
6. **Replays and final events:** a confirmed frame stays final, because a disputed frame is not
   confirmed. No counterexample was found with four or more machines, one liar and no removal; the
   model must prove it.
7. **Endless repairs:** yes, a liar can force them. Only the players with the losing version rewind, by
   at most 16 frames, but everyone waits for the exchange. Today a player can already force corrections
   of up to 8 frames by sending late.

### Signed inputs

A signature turns two versions into a proof: two different signed inputs for one frame show that the
author lied, and nobody can forge a third version. That solves three machines, blame, and the invented
last inputs of a player who left.
It costs about 64 bytes for each signature, signing and checking time on every platform (not
measured), a dependency, and keys that the matchmaker must hand out. If players exchanged the keys
themselves, a liar could give each player a different key. #1261 tracks this.

### What a liar can still do

| Attack | With the detection of #1260, and the repair above if it is built |
| --- | --- |
| Different inputs, four or more machines | Detected. A repair is not built; with it, repeated lies could slow or stall the match: **open** |
| Different inputs, three machines | Detected; the match goes on, with different states. **Open** until inputs are signed (#1261) |
| Different inputs, then leaving | The survivors cut back to the last frame they agree on; one lying survivor can stop the match until the model shows otherwise |
| A survivor invents last inputs of a player who left | **Open**, as today: the cut is the highest frame any voter claims |
| Withholding inputs from one player only | The others [pass them on](#withheld-inputs) (#1256): one short freeze, and nobody is removed |
| Withholding inputs from all, or from all but one of four or more machines | **Open:** everyone stalls. No other player can help |
| Reports that never advance, for some players | The same, because the others pass on the true reports |
| Reports that never advance, for all | **Open:** everyone stalls at 16 frames instead of 8 |
| Values that never match | A warning only. If a repair is built that waits for them: **open** |
| Slow or late packets on purpose | **Open:** the same as a bad link |
| False claim that another player left | Unchanged: a removal needs a majority of votes |
| False checksums | Unchanged: a warning only |
| False floor reports during a removal | **Open**, as in the [threat model](../threat-model.md) |
| A false snapshot for a joiner | **Open:** the joiner trusts its host |
| Two liars together | **Open** |

So the design makes a single lie about inputs visible, and repairable if the model confirms the rule. But
**one bad player can still stop a match**, by withholding inputs or reports from everybody.

### Withheld inputs

A player can keep its inputs from one other player on a link that stays alive (#1256). Then nobody can
confirm a frame and no timeout fires. The victim looks guilty, because its reports are the ones that
stop. No rule can remove the right player: a frozen report does not show which end of the link is at
fault. So nobody is blamed or removed. Instead, the others pass the inputs on:

1. A player is late with something if its packets arrive, but for 100 ms longer than a round trip they
   lack an input that others report, or a report about inputs that this session holds. It must also be
   half a prediction window behind, so a paused game asks for nothing. A host that waits for these inputs
   to serve a joiner asks without that.
2. The session then asks all other machines for a copy (`InputRequest`). They answer with the inputs and
   with the last reports of that player (`RelayedInput`). After about a second of requests that
   brought nothing new, it asks only every 200 ms. That holds until a copy helps, or until 10 seconds
   pass without a request. While the author has been silent for 100 ms to
   1 second, it asks at full speed, so a liar gains little by making the others slow first. Each
   machine answers another one up to twice as often as an honest one asks: once per 6.25 ms and author
   at 60 frames per second, and 8 times at once after a pause (#1284). Before, a game that polls 1,000
   times per second could be made to answer each time.
3. With four or more machines, a copy counts only if two machines send the same one. So one liar can
   never forge an input, whatever is lost or crashes.
4. With three machines, only one other can answer. Its copy counts after 250 ms on top of the round trip.
5. A copy about a removed player counts only if this session has agreed to the same removal. So copies
   can complete a removal, but never cause one.
6. One other player may lie about what the silent one has received. So on its word alone, a session
   keeps its newest inputs (two windows and 32 frames) for a resend.
7. For the next 10 seconds the session asks as soon as that player is silent for 50 ms.

| Machines | One withholds from one | One forges copies | One crashes as well |
| ---: | --- | --- | --- |
| 2 | Nobody can help: as a player who sends nothing | - | - |
| 3 | Goes on | Possible while an honest player is late: see below | As with 2 |
| 4 | Goes on | Impossible | Goes on, as with 3 |
| 5 or more | Goes on, also with several victims if two others have the inputs | Impossible | Goes on |

**Three machines cannot have both.** If the author withholds its input, the victim sees a silent author
and one copy. If the author is merely slow and the third player invents an input, it sees exactly the
same. A rule must take the copy in both cases or in none. The match goes on, as decided for lies with
three players. A forged copy then shows as different checksums. The third player can also claim that the
author's first input is a later one. The frames before it then count as empty. Only signed inputs solve
it (#1261).

The simulations hold back inputs, all input packets, all but one in 40, or only the reports, with 3 to 5
players, 0 to 150 ms RTT and 0 to 5% loss, from the start or in the middle: 2,304 matches. Before, the match
stopped for good. Now all go on, with a longest freeze of 0.67 s in play. They also go on if the liar
sends only a rare keepalive or hides a removal, and with windows of 0 to 12 frames
and input delays of 0 to 5. At 60 ms and 1% loss:

| Machines | Longest freeze | Traffic of all | Traffic to the victim |
| ---: | ---: | ---: | ---: |
| 3 | 0.43 s | +12 to 19% | -10 to +24% |
| 4 | 0.32 s | +11 to 16% | +12 to 35% |
| 5 | 0.34 s | +9 to 13% | +21 to 39% |

Without a liar, a match at 1% loss and equal links sends no request at all. One link that is much slower
than the way around it does cause requests. With three players and 250 ms against 10 ms one way, they
bring nothing, because a copy waits for as long as the slow link takes. There are now 270 in 11 seconds,
392 before. With four or five players the copies help: they arrive before the slow link delivers.

What still stops a match:

- Inputs that are withheld from everybody, or from all but one of four or more machines.
- An author that sends each helper different inputs, because then no two copies agree. The input
  fingerprints report that.
- Two liars that work together.
- With three machines, a player that leaves while the author withholds its inputs. Then only the author
  has them. With more machines, the match goes on and the player can join again, also right after the
  withholding began (#1338). For that, one other machine must have the inputs if three are left after the
  player has gone, and two if more are left. See [the rule for reopening a slot](hot-join-lifecycle.md#the-rule-for-reopening-a-slot).

While a machine is joining it cannot answer, so it does not count as another machine. With four machines
the three-machine rule then holds until the join ends. An answer holds at most 3 KB. Above about 300 bytes
of input per machine and frame, a long round trip makes the game slower while inputs are withheld.

## The other parts

### Handshake and start

Five round trips, as in GGPO. Until #1252 each player started as soon as its own connections were ready.
The first one ran into its window and stood still until the last one started. The freeze grew with the
gap between the starts (correlation 0.94 over 720 runs). Fewer round trips alone did not fix it.

Now all players start together:

1. A player that has connected to everybody says so on every frame (`Ready`), and waits.
2. It starts when everybody is ready. The last one to be ready knows that first, so it waits for half a
   round trip, until the others know it too.
3. `Ready` also says whether the sender knows that all are ready. So one such packet, or any input, from
   one player is enough, and a lost packet costs a frame.
4. After two seconds a player starts anyway, as it did before, and it does not wait for a player that
   fell silent. So a player that is connected to all others can only delay the start.

A player that never completes the handshake with one other player still keeps that one from playing, and
the others freeze at their windows. That was so before.

A joiner enters a running match and waits for nobody. Spectators are not asked.

The longest freeze of each match that begins in the first second (2, 3, 4 and 8 players at 50, 100 and
150 ms, 240 matches for each loss rate):

| Loss | Longest before | Now | 95% before | Now | Mean before | Now |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 48 ms | 48 ms | 48 ms | 16 ms | 10 ms | 1 ms |
| 1% | 544 ms | 64 ms | 320 ms | 48 ms | 101 ms | 7 ms |
| 5% | 800 ms | 224 ms | 592 ms | 48 ms | 264 ms | 13 ms |

The match begins about 4 frames later than the first player did before. Players that run level share the
corrections: at 50 ms there are up to 14% more of them, but they are shallower. If one direction of a link
is much slower (10 ms against 200 ms), nobody can see that, and the players end up
7 frames apart instead of 5.

### Input sending, acknowledgement and loss recovery

Every packet carries all inputs that the receiver has not acknowledged, as differences from the last
acknowledged one. So one lost packet costs one frame, not a round trip. GGPO and GGRS do the same.

**Keep.** The 200 ms resend timer only matters while a player stands still, and two limits remove
nearly all of those moments.

### Clock pacing

A player that runs ahead is told to skip at least 3 frames, at most once every 60 frames. GGPO and
GGRS give the same advice. The scorecard shows few waits, but it does not cover clock drift, so the
effect on feel is still unknown.

**Change, after a measurement (#1247).** Offer a small speed change instead of a skip.

### Input delay

All players on one machine share one delay. A session can raise it, but cannot lower it, and with
several local players it cannot raise it either. A game that starts with a cautious delay must keep it
for the whole match.

**Change:** let a session lower the delay, and allow both with several local players. Lowering it means
dropping or merging the inputs in between, so the game must say how. This is an API question and needs
no wire change. **Lowest risk, but not measured.**

### Checksums and desync detection

Players compare checksums of confirmed frames, once every 60 frames by default. It finds bugs in the
game, which no comparison of inputs can find.

**Keep.** With #1260, a checksum difference without an `InputMismatch` nearly always means that the
inputs agreed, so the game itself is not deterministic. That makes the report much more useful.

### Player removal

A removal needs votes from a majority of the players, and all agree on the last input of the player
who left. GGPO and GGRS let one player's claim decide, so one liar can remove anyone. GekkoNet also
carries the missing inputs and takes the highest frame, as this library does, and ends the session if
a claim arrives late
([backend.cpp, lines 1431 to 1436](https://github.com/HeatXD/GekkoNet/blob/daee0288953fb6e55d101b68ce53d3b8c0d8e42e/GekkoLib/src/backend.cpp#L1431-L1436)).

**Keep** the majority, the coordinator, the fallback and the floor rounds
([consensus posture](consensus-posture.md)).

**Change two things:**

- **The lie at the cut.** If survivors hold different last inputs, those without a majority halt, and all
  halt if the coordinator is one of them (#1255). They should **cut back to the
  last frame on which all of them agree**. A missing input is no disagreement: it is filled in, as today.
  Only two different versions of one input move the cut back, and never below a frame that a survivor
  has confirmed. The player who left loses a few last inputs. A survivor can still invent an input that no
  other voter received. This rule comes from the last review rounds: it is reasoned, not checked, and
  belongs in the same TLA+ model.
- **The timeout.** A player that crashes freezes the others until the 2 s timeout. With two limits the
  mean freeze was 2.2 s; with a timeout of 1 s it was 1.2 s, and with 0.7 s it was 0.9 s (540 runs each,
  no failures). A shorter timeout removes players who only had a short outage.
  In 3,360 runs with outages of 0.3 to 2.5 s, an outage shorter than the timeout removed nobody (one
  exception in the shortest cells) and froze the others for about as long as it lasted. A longer one
  always removed the player. The runs also showed that an outage about as long as the timeout often
  ended the match for everybody, which is fixed (#1255).

  | Timeout | Mean / longest freeze of the others when one player is gone |
  | --- | --- |
  | 0.7 s | 0.9 / 1.2 s |
  | 1.0 s | 1.2 / 1.6 s |
  | 1.5 s | 1.7 / 2.0 s |
  | 2.0 s (default) | 2.2 / 2.5 s |

### Hot-join

GGPO and GGRS have none. It is the most complex part after removal, and it is behind a feature flag.

**Keep.** #1238 removed the case where a lost host stopped the match for good, and #1250
the one where a slot that every player reserved could not be joined with three or more machines.

### Spectators

A spectator receives confirmed inputs from one player and never affects the others. It trails the
players by the confirmation time.

**Keep.** Two limits do not change what it receives.

### Wire format

**Done (#1248).** Only 10 to 20% of the bytes were inputs; the rest was fixed-width fields. Now the tag
takes one byte, the two lengths of an input packet one or two, and most players' statuses one instead of
seven: the disconnected bit and the distance to the packet's own acknowledged frame, or to its start
frame on a spectator link, which acknowledges nothing. A status that does not fit is sent in full. Every packet still holds every player's status, so a lost packet cannot hide a
change. With 2, 4, 8 and 16 players a packet shrinks from 62, 74, 98 and 145 bytes to 37, 39, 43 and 49.

The fingerprint (#1260) added 4 bytes with three or more machines. A "ready" signal needs another change.
No game has shipped version 6 yet, so it can still join it.

### Topology

Each player sends to every other player. With 8 players at 100 ms that is 18 KiB/s
(44 KiB/s before the smaller packets).

Server-based engines solve slow players and lies more simply. Photon Quantum replaces an input that
comes too late ([documentation](https://doc-api.photonengine.com/en/quantum/current/class_photon_1_1_deterministic_1_1_deterministic_session_config.html)),
and Factorio's server leaves out a player who lags ([FFF-147](https://factorio.com/blog/post/fff-147)).
The price is a trip through the server for every input, and somebody must run it.

**Keep** the mesh for the core library. **Not measured:** a relay for 8 or more players.

## Ranked list

| Rank | Change | Wire change | Evidence | Main risk |
| ---: | --- | --- | --- | --- |
| 1 | Two limits (#1244), done | No | 805 → 0.2 stalls a minute | Up to 2.8 times the re-simulation; every use of the old limit must be found |
| 2 | Agree on a start (#1252), done | Yes | Longest start freeze at 5% loss 800 → 224 ms | A player who is never ready delays the start by 2 s |
| 3 | Compare received inputs, detection only (#1260), done | Yes | Noticed after one round trip; no false report in the simulations | A game that blames the wrong player |
| 4 | Settle a lie with 4 or more machines, and cut back at a removal (#1245) | Yes, same version as 2 | Exhaustive check of one input; none for the cut | Needs a TLA+ model first |
| 5 | Smaller wire format (#1248), done | Yes | 40 to 66% fewer bytes | New decoder bounds |
| 6 | Shorter timeout after a crash (#1255) | No | 2.2 → 1.2 s freeze | Removes players after short outages |
| 7 | Smooth clock pacing (#1247) | No | None yet | Measure first |
| 8 | Lower the input delay in a session (#1257) | No | None | What happens to the inputs in between |

Not recommended now: signed inputs, repairing state from the majority, a relay, waiting for
acknowledgements (#388), commit and reveal (threat model).

## What was read, and what is missing

Read in the source: GGPO (`7ddadef`), GGRS (`5ad0e63`), GekkoNet (`daee028`) and Backroll (`f75b9cc`).
Read as documentation: Photon Quantum and the Factorio blog posts 76, 147 and 302. Papers: Baughman and
Levine (2001), NEO (2004), SEA (2006), Bracha and Toueg (1985), and
a [2001 paper on asynchronous broadcast](https://www.shoup.net/papers/ckps.pdf).

Missing:

- No measurement of clock drift, unequal links, a relay, signatures or the hash itself.
- No simulation of a lying player with the new rule, and no failing test yet for a lie away from a
  removal. The lie at the cut has one: `survivors_with_different_inputs_never_commit_both`.
- Memory is computed, not measured.
