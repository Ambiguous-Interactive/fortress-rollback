# Coordinated Removal

These notes describe the protocol behind `P2PSession::remove_player` and the automatic removals of
`DisconnectBehavior::ContinueWithout`: how the survivors agree on a dropped peer's last input, what
happens when removals run at the same time or the coordinator is unreachable, and when a removal
fails closed. They were moved out of the method's rustdoc, which keeps what a caller needs (#593).

In the text, "this method" and "this call" mean `remove_player`. The cut is the target's last input
frame that every survivor keeps.

## Protocol

Source: `P2PSession::remove_player` in `src/sessions/p2p_session.rs`.

The call starts (or joins) an asynchronous coordinated-drop operation;
success means the intent was accepted, not that removal has committed.
Every reachable survivor holds its confirmed frontier, inventories the
target's retained input history, and agrees on a non-retracting cut.
Missing suffixes are backfilled before every survivor reports ready. A
donor is either a participant whose start-of-attempt inventory already
covers the whole range, or a participant that became able afterwards and
announces its **current** retained range (the announcement carries the
operation, the earliest servable frame, and the digest it computes for
the certified cut). Receivers re-derive the canonical chunk count for
that range, require one agreed chunk grid for the operation, and reject
conflicting announcements or chunks without mixing donors. Announcements
and chunks are retransmitted every poll, and a no-donor attempt waits
until the operation timeout for a late announcement before failing
closed. The value installed at the cut is still verified against the certified
cut digest before any participant reports ready. A Ready report observed before
that digest is established is provisional: it does not count toward the
quorum until the operation authority or the receiver's independently
verified local history locks the digest, after which only matching
transcripts count.

A Ready report also shows the inputs before the cut: a first frame, and one
digest of all inputs from there to the cut. It counts only for a session that has
the same ones, and only if it starts no later than the first frame that another
survivor handed over to this session (#1317). Earlier inputs came from the target
itself. If it sent different ones to different players, survivors can find
that out through the checksum exchange. That needs `DesyncDetection::On` and an
application that saves checksums (SAFE-12c in the [formal spec](formal-spec.md)).

The operation commits only on matching Ready transcripts from a strict
majority of the pre-removal membership, target included (three of
four, four of six; #980), so neither half of an even split can remove
the other. A two-player session keeps its one-survivor certificate.
Participant loss, missing/conflicting history, resource refusal, or the
operation timeout fails closed by returning the session to
`SessionState::Synchronizing` without emitting a drop event. The
timeout is two seconds. While the participants still heard from form
the quorum and include the coordinator or its fallback, a participant
that has gone silent extends it to that participant's
`disconnect_timeout` verdict plus one second (never past
`disconnect_timeout` plus one second after the operation started), and
the verdict excuses it (#984). Call `P2PSession::poll_remote_clients`
regularly to drive the operation.

At commit, the input queue is atomically frozen at the certified cut for
**every** non-spectator player handle owned by the dropped endpoint — not
just the targeted handle. A single remote address can host more than one
player handle (e.g. couch co-op behind one socket); the graceful-drop
contract applies to all of them. Each affected handle is marked
disconnected, the corresponding endpoint is disconnected, and one
`FortressEvent::PeerDropped` event per non-spectator handle is queued,
followed by exactly one address-level `FortressEvent::Disconnected`
event in the same batch. A one-survivor certificate may commit during
this call because it needs no network round trip.

The cut can be later than the last input that a survivor received (see "The cut"),
so that one may already have simulated
that frame from a prediction. The commit therefore arms a rollback of the
cut frame itself; the next `P2PSession::advance_frame` returns the
load/re-simulation requests that apply the certified value. Callers must
keep advancing and processing requests after draining the drop events.

## The cut

Source: `removal_shared_cut` in `src/sessions/p2p_session/removal_history.rs`.

With three or more survivors, the leader takes the last frame that two of them claim to have (#1317).
One of the two is honest, so everybody can get true inputs up to there. A frame that only one claims is
left out: it may lie, and nobody could tell.

If a report is missing, one claim is enough. The missing player may have the frame too, and may have
confirmed it. Confirmed frames never change. All others had reported them as received, so such a frame
has two claims as soon as all reports are here. One liar cannot hide it by reporting less than it has.

With two survivors, the leader takes the last frame that one of them has.

The coordinator and its fallback can choose at the same time, and two cuts would split the votes. With the
same reports they choose the same cut. With different ones they may not. That was so before, and honest
matches end no more often than then.

## Concurrent removals

Source: `P2PSession::remove_player` in `src/sessions/p2p_session.rs`.

Each operation has its own coordinator: the lowest participant handle
among that operation's participants, which exclude its targets. A
non-coordinator requester broadcasts its `Prepare` to the other
participants; a non-coordinator participant forwards it to the
coordinator without admitting it, and relays that operation's
inventory/ready/committed reports to the coordinator as well. Only the
coordinator's admission opens an attempt. That keeps reachability
through a relay when the requester's direct link to the coordinator is
lost while preventing a second, conflicting attempt from opening.

If the deterministic coordinator is partitioned away from a reachable
strict majority, the fixed fallback candidate (the deterministic
second-lowest participant, which is the lowest participant after the
coordinator) takes over as acting coordinator after a one-second grace
(half the two-second operation deadline). It admits the retained
prepare and drives the same quorum, cut, ready, backfill, and commit
path. The grace is a silence window: a prepare, report or staged commit
from the real coordinator for the operation restarts it, while a
coordinator that speaks once and then disappears releases the fallback
after a full silent second. The real coordinator never yields, a later
conflicting cut still fails closed, and the takeover never lowers the
quorum or commits without a strict-majority ready transcript. Candidate
selection does not consider reachability: if the fallback candidate is
also unreachable, no takeover occurs and the operation fails closed at
the two-second deadline. A takeover can complete only from five players
up: at four, the quorum is every survivor (#980), so a removal whose
coordinator is unreachable fails closed at the deadline.

Operations that share a coordinator are serialized there; operations
with different coordinators are ordered by operation identity at each
participant.

An incoming prepare that sorts **after** the coordinator's active
attempt loses: the coordinator broadcasts a `Superseded` abort and keeps
its active attempt. It does not queue the arriving target; a sender that
had opened its own attempt queues the target locally when it receives
the matching abort, so the losing operation retries after the winner
clears. An incoming prepare that sorts **before** an active `Inventory`
attempt wins: the coordinator aborts the previous attempt with
`Superseded` and queues that attempt's target. While the active attempt is
in `Backfill` or `Ready`, a prepare that sorts **before** it fails the
session closed (`Synchronizing`) only if it comes from that prepare's own
coordinator. From any other peer, that coordinator rejects it (other
participants only relay it), and the attempt goes on (#505): one peer must
not be able to halt a removal. While an attempt is `Committed`, an incoming
prepare is held and re-evaluated after the committed certificate clears.

One prepare wins without regard to this order: one from the coordinator
itself for the same target handles, coordinator, and coordinator
generation, with a newer terminal epoch. The coordinator admits one
operation at a time, so this proves that the active attempt is closed.

Rejected and superseded operations are retained in a bounded journal.
While an entry is retained, any retransmitted prepare or report for it
is answered with another `Superseded` abort, so a participant that
missed the first abort under lossy delivery can still close the losing
attempt before its bounded `Inventory` timeout. A losing-certificate
participant that misses even the repeated abort fails closed at that
timeout unless a lower-sorting winning prepare reaches it while the
losing attempt is still in `Inventory`; it then abandons the losing
attempt and accepts the winner. Once the abort arrives, the removed
target keeps polling and authoring inputs until it observes its own
commit. Certificate delivery is best effort but retransmitted: every
survivor keeps re-sending the commit to the removed endpoint's bounded
shutdown window for one second after it applies the certificate, or
until the target acknowledges it, whichever comes first. A target that
receives the commit acknowledges it (a `TargetAck` report from its own
local handle) and fails closed; an acknowledgement is advisory, ends
only the retransmission, and never extends any survivor's confirmed
frontier. Retransmission stops as soon as the endpoint leaves its
`Disconnected` shutdown window: a hot-join serving host re-arms the slot
immediately, and that address now belongs to the next generation, which
must never receive the departed generation's certificate. If every copy
is lost — or the target never polls — it stops when its peer links time
out, and it cannot contribute to the survivors' post-certificate history
either way.

Applications that need a strict local ordering can serialize their own
calls: issue one removal, wait for its `PeerDropped`/`Disconnected`
events, then issue the next. If `P2PSession::current_state` changes from
`SessionState::Running` to `SessionState::Synchronizing` and no
`PeerDropped` event arrives, the removal failed closed; report or
rebuild the session instead of waiting indefinitely. A removal accepted
while the session is still in initial synchronization has no `Running`
baseline for that transition. Bound its wait from acceptance: allow up
to the operation timeout for each earlier operation queued ahead of it,
plus its own, plus one poll interval, where each timeout is at most the
larger of two seconds and `disconnect_timeout` plus one second; then report
or rebuild the session if neither the drop events nor
`SessionState::Running` arrive.

## Removal before a joiner's snapshot

Source: `P2PSession::remove_player` in `src/sessions/p2p_session.rs`.

A hot-join joiner that has not yet applied its initial state snapshot
cannot derive the survivors' epoch: the snapshot's certified-dropped
list is imported with that apply. A removal requested in that window is
accepted and queued, then starts once the import makes the epoch
canonical, so its participant set matches the survivors instead of
being discarded until the operation deadline. No `PeerDropped` is
emitted before the import. The import is the only release: if the join
terminates or is abandoned first, the intent is dropped with the
session, so bound the wait with the join's own timeout and rebuild. If
the imported snapshot already certifies the target dropped, the intent
is satisfied by the snapshot's authority without a new operation or
`PeerDropped`; the target's disconnected status is visible in the
joiner's connection status.

## Membership epochs during a reactivation

Source: `P2PSession::coordinated_drop_membership_epoch` in
`src/sessions/p2p_session/coordinated_drop.rs`.

Peers derive the same epoch from shared facts, except during an N-peer reactivation (#1006), where
each peer changes its epoch when it applies a step itself. The coordinator counts a rejoined slot
once it commits; a survivor counts it once it receives that commit or closes an unheard reopened
attempt as committed. That also holds for a build-time reservation, which a survivor lifts at its
own reopen: until the commit, the reopened slot is no voter (#1238). Two peers can therefore derive
different epochs, normally for a few round trips. A survivor that finds no commit evidence keeps the
smaller epoch even if the coordinator committed.

When both views have at least three members and differ by one slot, that window cannot split the
membership. A prepare's participant set must equal the receiver's own derivation
(`coordinated_drop_prepare_matches_current_membership`), so a peer on the other side discards it. A
certificate also needs a strict majority of its pre-removal epoch (`removal_certificate_quorum`).
The removed player does not vote. So if the two epochs differ by one slot, two such majorities for the same
removal share two participants, and one of them is honest. Two votes of three are no strict majority. They count only for a session that has been here
since the start and knows of no player that left or joined ("Two votes of three"). If a session missed two joins, the majorities may share only a liar, which
can then split the match (#1317). The coordinator of both joins would have to hide them from that session.
The same can happen to a connected player that was removed and does not know it yet, if another one crashes
right after that. It then plays on alone with the liar.

A two-member epoch is different: its one-survivor certificate is not a majority, and no receiver
checks it. So a peer that may be in the window does not certify alone until the attempt closes
(`coordinated_drop_rejoin_may_widen_epoch`, #1022). That wait is bounded. A survivor's reopened
attempt closes on `JoinCommitted`, `JoinAborted`, a newer directive, or the loss of the joiner or the
coordinator. A serve commits, or aborts at its timeout. An automatic timeout on a two-member view
fails closed before it starts, because one reachable member of two is no strict majority.

An attempt that has not reopened does not count. The coordinator commits only after every survivor
that it counts as live has reopened, so it can commit without this one only after it pruned it as
dead. Waiting could also last forever, because such an attempt may never close once its coordinator is
gone.

If the coordinator is lost while a survivor has a reopened attempt, the survivor closes it by the
commit evidence that it has. Missing evidence does not prove an abort: the coordinator may have
committed and left before this survivor confirmed the activation frame. The joiner then counts three
members, ignores the survivor's lone certificate, and fails closed. That loses the joiner, but does
not split the membership.

Two thresholds that a prepare does not carry can also differ in the window:
`coordinated_drop_unseen_commit_corroborated` and `automatic_drop_survivor_quorum_met`.

## A target without inputs

Source: `P2PSession::coordinated_drop_inventory` in
`src/sessions/p2p_session/coordinated_drop.rs`.

A participant may hold no input of the target. If it has confirmed nothing, it reports an empty
receipt, and the backfill installs the real history from frame 0. Only when nobody holds an input does
everyone write a default frame 0 after the cut (#947). If only participants that are not believed claim
one, and nobody else voted, the coordinator writes the default and sends it to the others as backfill, or
one false claim would stop the removal (#1334). If it has confirmed frame 0, it writes that
default at once. Under a later cut, frame 0 is sent again, so the overlap check fails the attempt closed
if the two differ (#945).

For a slot that was reactivated at frame `F` and has no input yet, it reports `F - 1` as held. Otherwise a slot that died before its
input at `F` arrived would leave only empty receipts above frame 0, which the inventory rejects, and the
drop would fail closed (#964). Every participant that reopened the slot armed the same floor, so the cut
never falls below `F - 1`, and the backfill asks only for frames that somebody holds. A cut at `F - 1`
simulates that frame again and freezes at the floor's value: the frozen value, or, if the slot had no
frozen frames in between, its last live frame (#968).

## Who is cut off

Source: `P2PSession::timeouts_must_wait` in `src/sessions/p2p_session/lifecycle.rs` and
`UdpProtocol::silence_timed_out` in `src/network/protocol/mod.rs`.

A player whose network fails hears nobody, but its timeouts do not fire at the same moment. When the
first one fires, the others still count as reachable, so the player believed that it was in the
majority and asked for the removal of a healthy one. If its network came back just then, that request
replaced the right one, and the match ended for everybody (#1255).

So a timeout must wait while both of these hold:

- The members heard steadily, this session included, are no strict majority of the epoch.
- The members that have not timed out are one.

If the others speak again, the timeout counts. If they time out as well, this session is the one that
is cut off, and it fails closed as before. A member is heard steadily if its last packet is recent and
no longer silence ended just before. Recent means a quarter of the disconnect timeout, but at least
two and a half keepalive intervals, because a stalled member sends only keepalives. The wait ends
after twice that time, so a member heard only now and then cannot keep a dead one in the match.

During the wait, the session asks silent members for a reply on every frame. A member that lost its
network for a shorter time is then noticed at once, and does not look timed out because it had little
to send.

Nothing waits while a removal runs. There a timeout excuses a missing vote, and the deadline of the
removal counts on it (see the next sections).

This only delays a request. The votes and the certificate are unchanged.

## False reports of a removal

Source: `P2PSession::judge_removal_reports` in `src/sessions/p2p_session/removal_reports.rs`.

Every input packet says which players its sender counts as removed. A session that heard of a removal
only this way used to halt at once, because it held no certificate. So one player could stop another
one with a false report, and the others then removed the victim (#1283).

Under `ContinueWithout`, each report now stays out of the peer's view until the session has judged it:

1. **Accepted at once** if this session removed the player itself, if a second peer reports the same,
   or if the slot is reserved or reopens for a joiner. Then everything goes on as before. A session
   that took no part in a removal which two peers report still fails closed.
2. **Doubted** otherwise. The peer's last report about that player stays as it was, so the frame that
   it confirms cannot rise for a moment. The certificate takes the same way as the report, and is
   sent again on every poll.
3. **Refuted** once the named player is heard 200 ms after the report arrived. From then on the peer
   says nothing about that player, and holds no frame back. If the player is not heard, nothing is
   refuted, and the usual timeout decides.

A report about this session itself is refuted at once.

**Why one report cannot be a real removal.** A certificate needs a strict majority of the members
before the removal, and the removed player cannot vote.

| Members | Votes needed | Who else must have voted |
| ---: | ---: | --- |
| 3 | 2 | This session |
| 4 | 3 | This session, and the third player |
| 5 | 3 | This session, or two others |

If this session voted, it has the attempt and gets the certificate. If it did not, two others know of
the removal, and each of them reports it: then rule 1 applies. The same holds with more members.
Three things cover the time until both reports are here:

- The coordinator waits for the vote of every member that it still hears, except for that of a
  coordinator from which it took over. So usually a removal without this session's vote means that the
  coordinator has not heard this session for a while.
- The removed player halts when it learns of the removal, and is not heard any more. Then nothing is
  refuted.
- The members send the certificate again on every poll while the removal goes on.

The confirmed frame stays at the last honest report until then. A voter goes on receiving inputs from
the removed player after its vote, so its reports alone do not stop a session at the cut.

**If the proof still comes too late,** this session has refuted a true report, and may have confirmed
frames past the cut. Then it halts as soon as a second member reports the removal, or the certificate
arrives. It would have halted on the first report before, so it never plays on with inputs that the
others do not have. Waiting for the proof instead would let a liar stop the match.

**An accepted report takes nothing back.** The frame that the peer stands for does not fall below what
it reported before. While a slot reopens for a joiner, it may: a join that was given up brings the old
last frame back, and a higher one would look like a join that succeeded.

A player that joined can count one member more than a survivor whose certificate needs no second vote
("Membership epochs during a reactivation"). There the removed player halts as soon as it learns of the
removal. The word of a player that has just joined counts like that of any other.

**An agreed cut is final.** A report that names an earlier last frame for a player that was removed is
corrected to the cut. Otherwise it would block the next join in that slot. The same holds for a player
that joined later, which gets the cut with the game state. Before, one wrong frame stopped it.

The simulations let one of 3 to 5 players lie to one or to all others, with 0 to 150 ms RTT and 0 to 5%
loss, alone, with a crash, or with a join: 3,024 matches with a lie. Before, the victim halted. Now all
go on. The lie costs a freeze of 0.2 s at most, and next to a join 0.8 s instead of 0.5 s. Matches
without a lie send the same bytes at the same time as before.

Two liars can still halt a session. An explicit `remove_player` of one player is still carried out by
the others without a check of their own.

## A dishonest survivor

Source: `src/sessions/p2p_session/removal_trust.rs`.

A removal used to believe each message, and to halt when two of them did not fit together. So one
wrong word of one survivor could stop the others (#1305). Now one participant cannot decide alone, and
a word that does not fit is ignored:

1. **Each speaks only for itself.** A report that somebody passes on counts only if its author is not
   heard. An inventory report also counts if the author does not send it here within 0.5 s. A copy of the
   certificate never counts that way, because one liar could sign it for two.
2. **A certificate needs two.** One from a participant that does not lead the removal counts once a
   second member holds the same, or if the leader is silent. If two hold it, it is final.
3. **The leader may change its mind** about the cut until this session has voted. After that, another
   word is ignored. Nobody votes twice. A new leader takes the cut that all other votes needed are for,
   because no other cut can win any more. A certified cut stays, whoever leads.
4. **Nobody waits long.** A participant that is heard, but does not do its part within 0.5 s, is left
   out of the decision.
5. **Claimed inputs must come.** After 0.5 s plus one round trip, and 1 s at most, one that claimed
   inputs and did not send them is not believed. The leader then chooses the cut without it, unless
   somebody else voted for this cut and so has the inputs. One whose inputs contradict those that this
   session has from the player itself is not believed either. If two vote for the same inputs, these
   exist and were only late, so both are believed again. After 0.5 s every session that has the
   inputs sends them, also after its commit. The 0.5 s count only while the claimant is heard.
6. **A leader that does not decide is replaced** after 1 s, also if it is heard. It gets no more time by
   starting again. Its number for the attempt does not matter: the certificate names the removal.
7. **Inputs need a witness.** Everyone that has the inputs also sends each player that lacks some a digest
   of all that it lacks. A player installs inputs only if a second participant vouches for them, or if nobody else
   claims to have them, or if such a claim brings no digest within 0.5 s. It waits for a claimant that it
   does not hear, until that one was silent for three quarters of the disconnect timeout (1.5 s). Who
   passes inputs on is no witness for them. If one word stands against another, both must show their
   inputs, and who cannot is not believed.
8. **A vote stands for all inputs.** It counts only for a session that has the same ones (see Protocol).
   So two honest players that got different inputs never count each other's vote. `Committed` is such a
   vote too. A certificate also needs the matching inputs of two others.
9. **Handed-over inputs stay foreign.** If an attempt fails after a hand-over, the next inventory does not
   claim these inputs. An inventory that comes from the participant itself replaces a relayed one.
10. **Two votes of three look at the third.** They are not enough if it voted for other inputs. Only if
    it contradicts itself does its vote not matter: both sides say that they got all inputs from the
    removed player, but its vote shows others. Who voted for another cut is shown the input there, so
    that it can check the vote. A session that has already committed shows its input too.
11. **The number of a removal does not hide a vote.** A leader can start the removal again under another
    number, or name the next generation of the removed players. A vote still counts as one against
    another under rule 10 if the players and the participants are the same. A request that names the
    next generation of only some players of a machine is refused.

What one liar can still do depends on the number of players in the match, counted before the removal:

| Players | Votes needed | One liar |
| ---: | ---: | --- |
| 3 | both survivors | can always stop the match, but not split it |
| 4 | 3, or 2 (see below) | can stop it if it votes for an earlier cut with the true input; or if it leads and names two possible cuts, or alone claims inputs before all reports are here; or if one player lacks inputs, and it hands over false ones and vouches for them; or if the two others do not hear each other for about 0.7 s; or, if a connected player is removed, by a second removal that it invents. It could only split it if they do not hear each other and it votes in their names. The tests no longer find such a match |
| 5 or more | a strict majority | can stop it if it leads and alone claims inputs; or if a player also cannot hear another one for about 1.8 s; or, if a connected player is removed, by a second removal that it invents while it leads |

In 3,672 matches one liar gave two others different cuts or different inputs while two honest players did
not hear each other for 0.7 to 1.8 s. In 1,296 of them it also voted in the names of others. None split.
Before #1317, 6 of 216 matches with 4 players and votes in other names did.

**Why nothing helps with 3 players.** Two survivors are left. If both must vote, one can refuse. If one
vote were enough, two honest players could each decide for another cut. The model finds that match
(`RemovalCertificateAgreement_TwoSurvivorsOneVote.cfg`).

**Two votes of three.** With 4 players, 3 survivors are left, and all must vote. If one refuses, two are
enough only if all of this is true: the third is heard, so the match did not split; 0.5 s passed; and it
did not vote for another possible cut. All three must vote if a player left or joined since the start, if this
session joined itself, or if a slot is still open. Then a liar that does not vote stops the match. Another session may not know of that
change yet and count other participants, so neither recognizes the vote of the other, and the two
certificates could name different inputs (#1317). If two survivors lose each other, each may remove the other and
find a helper, and both would succeed. So who sees both removals, and still hears the one to be removed,
votes only after all three have reported. A cut is possible if this session has the inputs there, and they
fit the vote. If it lacks them, the voter has 1 s to hand them over. A new leader takes over such a cut.
Without a liar, two votes are always safe (`_ThreeSurvivorsTwoVotes.cfg`). With one they are not
(`_ThreeSurvivorsTwoVotesLiar.cfg`): a leader can give each of the other two a different cut. The third
condition stops that, because each of the two then sees the vote of the other. The model has no time, so it does not check this condition; the simulations
do. With 5 players, 3 of 4 votes are safe whoever lies (`_Liar.cfg`, `_LyingCoordinator.cfg`).

The simulations change every field of every removal message, one at a time, while a player crashes. They
also invent messages in the name of others, and of everybody at once. In every second match one player
misses the last inputs, so the others must hand them over. No two honest players got different matches
there. Honest removals take as long as before, unless two survivors lose each other meanwhile. Then the
freeze is 2 frames longer on average, and in rare cases more than a second.

**Why a wait of 1.5 s, and not longer.** Take 4 players: one crashed, one lacks inputs, and it hears only
one of the two that have them. It cannot tell whether that one lies. If it waits until the other one times
out, both have given each other up, no vote succeeds, and an honest match ends. So it believes what it
has after 1.5 s of silence. A liar can use that, but it needs an outage at the right moment. While two
players do not hear each other, the third can also pass on votes in their name. Only signed
inputs would remove this choice (#1261).

**One that alone has the last inputs** (#1317). Nobody can tell its false inputs from true ones, and it can
give each player something else. An honest leader that has all reports leaves these frames out, so nobody
needs them. If the liar leads and chooses them, or a report is missing, the others vote for what they got,
and nobody counts a vote for other inputs (rule 8). Before, this split 26 of 30 matches with 4 players,
43 of 60 with 5, and 74 of 100 with 6. Now it splits none. If it leads, it can still stop the match:
whoever it reached has voted, and nobody votes twice. That happened in 10 of 30, 12 of 60 and 19 of 100
matches, always with the liar as leader. A liar that does not lead can stop some matches in other ways, but
fewer than before: 21 instead of 49 of 552 random ones with 5 to 8 players, 20 ms RTT and no outage.

`RemovalHistoryAgreement.tla` checks rules 8 to 10 and the cut: with 3 and 4 survivors, one liar, votes that
arrive late, missing reports, and a second attempt. With the old rule it finds the split
(`_LastInput.cfg`), and also if a second attempt claims inputs that were handed over
(`_HeldInventory.cfg`).

**What is not covered.** During an outage a liar can also vote in the name of a player that is not heard
(`_Forged.cfg`). The digest of the inputs is not cryptographic: a liar with enough time could look for
other inputs with the same digest. With two survivors nothing changes.

## A halted player

Source: `P2PSession::prepare_timeouts` in `src/sessions/p2p_session/lifecycle.rs` and
`UdpProtocol::halt_goodbye_due` in `src/network/protocol/mod.rs`.

A session that failed closed under `ContinueWithout` never plays again, but it still answered
keepalives. Nobody timed it out, and the others waited for its inputs forever. It now says `Goodbye`,
so the others remove it by the ordinary vote. Its network is often down at that moment, so it repeats
the goodbye on every keepalive interval. It does so even if it hears nobody: its own packets may still
arrive, and then nobody times it out. A joiner does not get it before it is told of its
commit: until then the hot-join path refuses it or owes it that news.

With two players the goodbye is enough for the other one to go on alone, as after any goodbye. That
cannot split the match, because the halted player never plays again. Which of the two goes on, or
whether both halt, depends on the timing of the outage.

It also says goodbye to its spectators, for every `DisconnectBehavior`, once they have acknowledged the
frames it sent them. A spectator with several hosts then follows another one. Before, it waited for the
halted host for as long as that host answered (#1304).

## Spectators during a removal

Source: `ReportedStatus` in `src/network/protocol/reported_status.rs` and
`P2PSession::own_inputs_held_by_every_player` in `src/sessions/p2p_session/lifecycle.rs`.

A spectator cannot take a frame back, so a host may send it only frames that no later cut can remove.
Two things broke this rule when a player was removed who was still connected (#1304):

- A survivor went on reporting newer inputs of the target after it had sent its inventory. The target
  took them as held by all, and sent them to the spectators, but the cut came from the inventories. Now a
  survivor reports no receipt of the target beyond its inventory until the removal commits.
- A session counts its own inputs as final when it makes them. Now it sends spectators only the frames
  for which every connected player reports its inputs.

The second rule makes the spectators of a two-player match trail by about one more one-way trip. So do
those of a host that is farther from the other players than they are from each other. Otherwise the
reports of the others already took that long.

When a host halts, its last own inputs that no player reported stay back, for every `DisconnectBehavior`.
In a match of two, its spectators miss about one one-way trip of frames at the end. The host cannot send
them: after a timeout it does not know whether the others crashed, or removed it and play on. While the
others are paused, they report nothing new, and the spectators wait at the same place.

The rules do not cover these cases:

- `confirmed_frame()` and the replay of the removed player's own session still contain its inputs after
  the cut. They describe what that session simulated.
- When two players lose each other, each may go on alone. There is then no single match to follow.
- A host that lies to its spectators.

## Waiting for a silent participant

Source: `P2PSession::coordinated_drop_deadline` in
`src/sessions/p2p_session/coordinated_drop.rs`.

A silent participant can extend the two-second deadline (see Protocol). The extension is computed
from the last receive time, so it is the same before and after the verdict fires. It is capped at
`disconnect_timeout` plus the grace after the attempt started, so a participant that goes silent
later still fails the attempt in bounded time. One that is heard again stops extending, but
`CoordinatedDropState::latch_deadline` keeps the largest deadline, so a wait never collapses below
the elapsed time.
