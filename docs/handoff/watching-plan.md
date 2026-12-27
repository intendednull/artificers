# Watching a match: plan

Steps 1–4 shipped in v0.43.0. Step 5 uses room protocol 9 and party protocol 3.
See [replay timing and the reason for an early offer](../perf/2026-12-27-live-watch.md).

**Goal.** A party member who arrives late or sits out can watch the party's match, and the players always see who is watching.

**Settled:** party members only; visible to the players; no time limit of its own while the match runs and the page is visible; watchers of a Live Trial see it 5 s late.
It ships with `SIM_VERSION` 43 if both are ready at the same time, since either makes every page reload. Neither waits for the other.

## 1. Rules

1. Only a current member of the party whose match it is gets in. The room code alone is never enough.
2. Every accepted watcher is shown to every player by the name the party knows. There is no hidden watcher.
3. A watcher cannot change the match: no input, vote, seat, seat token, admin role, lobby change, upload, chat or snapshot for others.
4. Watchers never cost a player anything: no seat, no place in a queue, no delay, no refused reconnect.
5. A room with only watchers left counts as empty.
6. Somebody kicked from the party is out within 2 minutes.

**What can't be hidden.** Every page simulates the match, so a watcher's page receives all spellbooks and inputs, as every player's page does today. Our page
does not show them; a modified one can read them. In a turn match only the active seat can act, so it gives little away. In a Live Trial the delay takes the value out of it.
Do not describe this as secret anywhere.

## 2. Gaps in today's code that this closes

- `RoomCore::hello` admits `Role::Spectator` with the room code alone. `LobbyState` lists only seats, so players don't learn of it.
- Such a connection may send `Ephemeral`, which goes to everybody, and `pick_donor` may choose it to supply the state in a live room.
- A player who removes the own seat in a lobby becomes a `Spectator` and stays connected (`LobbyOp::Kick` in `room.rs`), unseen, also after the start.
- `hello` pushes a turn match's whole log at once, but a relay socket queues 256 frames (`QUEUE` in `relay/src/chan.rs`) and a failed `send` closes it. Three recorded matches of 100 s
  hold about 620 to 770 batches. **Suspected, not proven:** a player who reloads late in a turn match may be thrown out the same way.

## 3. How a watcher gets in

```text
creator's page     room's server                 party's server                     watcher's page
     |-- WantWatchTicket ->|                            |                               |
     |<-- WatchTicket T ---|                            |                               |
     |-- OfferWatch{room, T} -------------------------->|  makes K                      |
     |                     |<- POST /internal/watch-key-|  T, K                         |
     |                     |-- 200 -------------------->|-- State{watchable: true} ---->|
     |                     |<------------------------------- Watch{proto, sim_id, room} -|
     |                     |-------------------------------- WatchChallenge{nonce} ----->|
     |                     |                            |<-- SignWatch{room, nonce} -----|
     |                     |                            |--- WatchProof{...} ----------->|
     |                     |<------------------------------- WatchProof{member,name,mac}-|
     |<-- Watchers[names] -|-------------------------------- Welcome, blobs, log ------->|
```

**No page ever holds a key that can sign.** The room's creator gets a ticket that works once; the party's server makes the key and sets it in the room, server to server.

- **The ticket T** is 16 random bytes, made by the room from the `fresh` bytes of the first `WantWatchTicket`. Only the connection holding the room creator's seat token may ask (remember that token at the first player
  `Hello`). Asking again returns the same T, also after K is set. A type of its own, with redacted `Debug` and constant-time comparison.
- **The key K** is made by the party's server: the first 16 bytes of `blake3::derive_key("artificers 2026 watch key v1", S || room code)`. S is 16 random bytes of the party's own, from the `fresh` bytes of its first valid `OfferWatch`,
  and stays the same for as long as the party lives, also after a kick. It is not the `PartySecret`, which members know. So one room always gets the same K, and an offer can be repeated. No message to or from a page contains S or K:
  redacted `Debug`, never logged, never in `LobbyState` or `PartyState`. S travels only in the party's handoff, K only in the room's and on the private route.
- **`OfferWatch`** may come from any connected member, for the party's current `game`: T proves who made the room. A member may offer once per 5 s, anything faster is `RateLimited`. The party keeps one waiting offer per member, the newest,
  until it is answered or the member leaves or is kicked. So a wrong ticket never stands in the way of the right one. If the creator is gone before any call got through, that match has no watching.
- **`watchable`** becomes true, and signing starts, only after the room's 200, which also clears the waiting offers. The party remembers the last room that answered 200.
- **Setting the key,** `POST /internal/watch-key?room=<code>`, on the private listener only, beside `/internal/adopt`. The body is exactly 32 bytes, T then K; any other length is 400. `RoomCore` has a function for it, and no `ClientMsg` can. The room checks in this order:

| Situation | Result | Answer |
| :--- | :--- | :--- |
| no ticket given out, or a wrong one | nothing changes | 403 |
| right ticket, no key yet | key set | 200 |
| right ticket, the same key again | nothing changes | 200 |
| right ticket, another key | nothing changes | 409 |
| the room isn't on this machine | | 404 |
| the room is just moving or closing | | 503 |

- **The call:** on the same machine the same function, without HTTP. Otherwise ask `Owners` for the owner and send to that machine only. It goes through the room task's own queue. At most 1.5 s, and
  beside the party's task, which never waits for it. One at a time per party and at most one a second, the waiting offers in turn. After 404, 503 or no answer an offer is tried again after 1, 2, 5 and 10 s, then every 10 s, for 2 minutes
  at most. 403 and 409 end that offer, another room in the slot ends all. A 200 counts whenever its room is still the current `game`, whatever has become of the offer: the room has K then, and K is the same for every offer. `PartyCore` stays pure: it emits the instruction and gets the result through a function. Logs show the outcome and the machine, nothing else.
- **Clearing `game`** or announcing another room stops signing at once. When the last room that answered 200 is announced again, by whomever, it is watchable at once. If another room has answered since, the creator's page offers again and gets 200;
  if the creator is gone by then, there is no watching for the rest of that match.
- **The proof:** `key = blake3::derive_key("artificers 2026 watch proof v1", K || room code)`, then
  `mac = blake3::keyed_hash(key, nonce[16] || member as u16 LE || name length as u8 || name)`. Compare in constant time (`subtle`). `proto` has both crates already.
- **A nonce works once**, on the connection that got it. Room and party share no clock and compare no times.
- **Again every 60 s:** when a watcher's `Ping` arrives and its last proof is 60 s old, the room uses that message's `fresh` bytes for a new challenge (`tick` has no entropy). No valid answer within
  60 s closes the connection. The party signs only for connected members, so a kick ends it.

**Accepted:** the room's creator decides which party the room belongs to, until the key is set. A modified page can tie it to another party of its own; `Watch` is then missing for the first party. Every watcher is
still shown to all players.

**When a server moves or goes away**

| Case | What happens |
| :--- | :--- |
| Room moves while the party is waiting | 404 or 503; the next try finds the new machine. T and K are in the room's handoff |
| Room moves after K is set | K goes with it. Watchers come back with `Watch` and a new proof |
| Party moves while waiting | S and the waiting offers are in its handoff. The new machine sends the same K again; if the first call had worked, the answer is 200 |
| Party moves after the 200 | S and the room that answered go with it |
| Both at once | both of the above, in either order |
| Handoff refused, versions differ | both stay where they are until `kill_timeout` (section 8) |
| Party's server is gone without a handoff | S is gone, so nobody can sign and watchers are out within 2 minutes. A revived party has a new S and gets 409 for this room; watching returns with the next match |
| Room's server is gone | the match is gone. The party stops trying after 2 minutes |

## 4. Messages (append only; the order is the wire tag)

`PROTO_VERSION` 9, `HANDOFF_VERSION` 2:

| Direction | Message | Notes |
| :--- | :--- | :--- |
| page → room | `WantWatchTicket` | creator only, otherwise `CannotWatch` |
| page → room | `Watch { proto, sim_id, room, resume_seq }` | first message, instead of `Hello` |
| page → room | `WatchProof { member, name, mac }` | answers the latest challenge |
| room → page | `WatchTicket(WatchTicket)` | to the asking connection only |
| room → page | `WatchChallenge { nonce }` | |
| room → all | `Watchers(Vec<String>)` | on every change, and after each `Welcome` |
| room → page | `Welcome { …, log_end }` | new last field, for players and watchers: see below |
| room → page | `ErrorCode::CannotWatch` | same answer for every refused proof. `RoomFull` only after a valid one |

**`log_end`: where the history ends.** The history of a turn match comes in portions. Between two of them a page has played all it received and may take an old turn for now: it shows "your turn" and sends input.
Input for an old turn is ignored, but input for the current one costs that turn some ticks. So `Welcome` says how far the history goes. A small commit of its own.

- **Room:** `log_end: Seq` is the number of the next entry the room will write, read at the moment of the `Welcome`: `log.len()` in a turn match, `next_seq` in a live room. `log_from == log_end` means nothing is missing, as in a lobby (0 and 0).
- **Page:** each `Welcome` of a turn match sets the mark anew, and a new `Lockstep` takes it over. While `next_seq() < log_end`, or received entries are still to be played, the page is behind: `local_turn()` gives
  nothing, so neither the player nor a bot this page drives acts; `caught_up()` is false; the page shows "Catching up…". Turn hashes for the replayed turns go out as today.
- **Not in `wanted()`:** a rollback uses that to put back input already sent, which must still work after a reconnect.
- **Live matches and open sessions** ignore the mark. They have their own catch-up, and holding input there would change play.
- What is written after the `Welcome` follows in order right behind the history. The short moment in between is accepted.
- The relay is trusted here as elsewhere. If the rest never comes, the usual 10 s of silence and the reconnect apply.
- **Tests:** `a_page_between_two_portions_does_not_play` (own current turn, own old turn, a bot's turn; no `Input` leaves until `log_end`, and play starts right after it); `a_reconnect_puts_back_input_already_sent`;
  `welcome_names_the_end_of_the_history` (fresh, resumed, level, lobby, Live); a reload over a real socket during the own turn, with over 256 entries.

`PARTY_PROTO_VERSION` 3, `PARTY_HANDOFF_VERSION` 3 with `PartyState::live_watch` and `Presence::ReadingSummary`. From version 2: `OfferWatch { room, ticket }`, `SignWatch { room, nonce }`, `WatchProof { room, nonce, member, name, mac }`, `PartyState::watchable`,
`Presence::Watching`, `PartyErrorCode::CannotWatch`. `SignWatch` has its own limit: burst 4, then one per 5 s.

The room's handoff carries T, K and the creator's token; the party's carries S, the waiting offers, the last room that answered 200, and per member the allowance, the time since joining and the room last signed for. Both go over the private listener only, as tokens do today. Watchers themselves are not handed over; they
come back with `Watch` and a new proof.

## 5. The room (`crates/proto/src/room.rs`)

| State | Until | Then |
| :--- | :--- | :--- |
| asked | valid proof | watching |
| asked | 10 s, a wrong proof, or anything but `WatchProof` and `Ping` | closed |
| watching | challenge unanswered for 60 s, 10 s of silence, or a forbidden message | closed |
| watching | 10 s after `Over` or `Desynced` | closed |

- **Asked connections live in their own short list**, not in `conns`: at most 16.
- **Who makes room** (`RoomHost::accept`). Unproven connections are sockets before their first message and asked connections, both together. When all 32 sockets of a room are taken, or 16 connections are being asked, a new one
  gets in, and the oldest unproven connection of the address that has the most of them in this room goes; on a tie the oldest of all. At 32 sockets all unproven
  connections are counted and can go; at 16 asked ones only those being asked, because closing a silent socket frees no place there. The new connection itself is neither counted nor closed. An asked one is closed with `RateLimited`. Players and watchers never make room. So a flood pushes out only itself.
  `RoomHost` gets an opaque origin with each connection for this (IPv6 by its /56), the same function as for the other socket limits; it is never sent or logged.
- **A watcher is a `Conn` with a new internal role `Watcher`.** At most `MAX_SPECTATORS` (8), counted apart from players. One per member: a new valid proof closes the older connection.
- **An allowlist at the top of `handle`:** for a `Watcher` only `Ping` and `WatchProof`. Everything else closes it. Do not rely on checks in the single handlers.
- **Watching needs a running match:** `Playing`, or `Live` without an open session. The room checks that after the proof and answers `InProgress` for a lobby or an open session, where the
  member joins as a player instead, and `CannotWatch` for a match that is over. During the delayed ending, only those already watching can reconnect with fresh proof.
- **`Hello` with `Role::Spectator` is refused** unless the room is `RoomKind::Local`. A player who removes the own last seat in a lobby is disconnected, not kept.
- Send watchers no `Ephemeral` and no `ClaimToken`. Never count them in quorum, admin choice, `level_ack` or donor choice.
- In a live room, `MAX_ROOM_CONNS` must not let watchers push out a returning player.

**Relay** (`relay/src/rooms.rs`): the loop keeps a room while `host.connections() > 0`. Count connections that aren't watchers instead, so that `ROOM_IDLE_TTL_MS` (150 s) starts when the
last player is gone. Sockets that haven't sent their first message yet delay the end by at most 10 s; watchers and unanswered proofs don't. The server's sleep then needs no change: rooms, parties and sockets decide it (`idle.rs`).

## 6. The page

- **`net::Session`:** a watching session sends `Watch`, passes a challenge up as an event, sends the proof it is given, and afterwards only pings. It drops everything `Lockstep` queues, turn hashes included.
  It reconnects with `resume_seq`. `CannotWatch` is final.
- **The creator's page** asks for the ticket once the room is announced as the party's `game`, and keeps it. It passes it on with `OfferWatch` when the
  match has started. A lobby can still change its mode, and before the start a member joins instead of watching. While its room is the `game`, the match runs and `watchable` is false, it offers again every
  10 s, also after a reconnect. If the creator leaves before the start, that match has no watching.
- **Ways in:** `Watch` on the line "Mara is in a match · You join the next one" (`view_party_follow`), and in the party panel. Shown only when `watchable` is true.
- **"Keep watching"** after a forfeit or last life stays on the player's own connection. No new message. List such players among the watchers in the page.
- **Picture:** free camera that follows whoever acts; a drag or key frees it, `Follow again` returns. **Hide** the spell row, Swift, Pass, aim dots and guides, and cooldowns. `HudFacts` follows the active
  Artificer when there is no local seat, so the spell row would show a rival's spells: that has to go for watchers.
- **For players:** "2 watching" near the top; names on hover, focus or tap. Names are untrusted: plain text, checked with `valid_party_name`, cut as in `hub/names.rs`.
- **End:** the summary, then `Join Room` or the usual countdown for the party's next room.
- **Idle:** the party's rule of 5 minutes without input pauses while a visible page watches a running match, and no longer. A page hidden for 5 minutes lets go as today.
- **In the Lab:** a watching member is a ghost with "Watching". `hub/names.rs` already uses that word for members without a free place; change that one to "Waiting".

```text
Desktop                                Phone
┌───────────────────────────────┐     ┌──────────────────────────┐
│ Watching · Mara's turn [Leave]│     │ Watching · Mara  [Leave] │
│ Mara 80  Tom 55   2 watching  │     │ 80 / 55        2 watching│
│              [Follow again]   │     │           [Follow again] │
└───────────────────────────────┘     └──────────────────────────┘
```

Touch targets are at least 44 px. New ids go through `ui/src/ids/registry.rs`.

## 7. When somebody can't watch

The room tells a stranger nothing about the match: before a valid proof there is only `RoomNotFound`, `VersionMismatch`, `RateLimited` or `CannotWatch`. Every text below appears once, as a notice, and the page stays in the Lab or
goes back there. The words are proposals.

| Case | How the page knows | What the member sees |
| :--- | :--- | :--- |
| 8 are watching already | `RoomFull`, sent only after a valid proof | "8 friends are watching already. You join the next match." The button stays, for another try |
| Too many connections are being asked, and this one had to make room | `RateLimited` from the room | "Joining…"; the page tries again after 2, 4 and 8 s, then "Couldn't join. Try again." |
| Many new friends at once: the party's shared allowance is used up | `RateLimited` from the party | "Joining…"; the page asks the party again every 5 s for up to 90 s, then the same words. These waits don't count as tries above |
| Kicked while watching | the party's `Kicked` | "You were removed from the party", as today. The page leaves the match at once; the room closes the connection within 2 minutes |
| Kicked, party message missed | `CannotWatch` on the next proof | the same words once the party connection says so, otherwise "You can't watch this match" |
| Old page or desktop build | `VersionMismatch` from room or party | the existing request to reload; on desktop, to update. No `Watch` button before that |
| Match just ended, or its room is gone; or the next room is still a lobby | `RoomNotFound` or `CannotWatch`, with the party's slot empty or changed; `InProgress` | "That match is over", or `Join Room` if the next one is open |
| The party has no key in the room: the creator left early, the match didn't start from the party, or the room hasn't confirmed yet | `watchable` is false | the line as today, without the button |
| Party connection lost while watching | no answer to `SignWatch` | nothing at first: both sides retry. After 60 s the match closes with "Connection lost" and `Watch` appears again |

## 8. Old and new versions

Versions must match exactly, as today: an old page is asked to reload, an old desktop build has to update. A handoff between the two versions is refused, so matches running during that one deploy have up to
`kill_timeout` (300 s) to finish. Tag the deploy (rule 5).

## 9. Order of work and what proves each step

1. **History in portions** is a change of its own by somebody else, without a version bump. Build on it: a watcher joins a turn match through the same portions (`replay_next_seq`).
2. **Protocol, room, party, relay,** with every test in section 10.
3. **The page**, with a walk of two players and one watcher, desktop and phone: watch from the Lab, names on both sides, no spell row or aim, reload while watching, result, next room, leaving. Both players' hashes agree throughout.
   Add it to `PARTS` in `scripts/full-suites.mjs`.
4. **Critical security review** by somebody who built none of it, with the code and sections 1 to 5, before shipping. Fix, then review the fixes.
5. **Live Trial.** The room releases bundles from its existing ring at least five seconds after closure.
   A new viewer starts from Start. A viewer never requests, supplies or receives a checkpoint.
   The private key confirmation gives the party the age of the match. Stop offering Watch after
   90 seconds on phones or 100 seconds on desktop. An existing button stays up for another second and a press can finish in the same room. Keep accepting renewals. A new page without
   Start or a stalled viewer whose next entry is gone must leave. Hold automatic clearing of the
   party game and transitions away from In Match for five seconds. An explicit replacement can
   proceed immediately. Reading the summary carries no match data. After the result has aged
   five seconds and the last bundle has gone to this viewer, send the same public setup as in
   Welcome in a single LobbyState. The viewer can finish locally, playing the last three seconds
   at normal speed. A disconnect before this message still needs a reconnect.

**Where the review should push:** forged, replayed and borrowed proofs; the ticket, before and after it is used, and with a creator who has been kicked; the private route; `SignWatch` as a signing service; crowding out players or watchers with half-open connections; the two handoffs; names;
what a watcher learns in a Live Trial despite the delay; `log_end` with a page that reconnects at any moment.

Update with the code: tech architecture §4.3, §4.4 and §4.7, hub-spec §4.1 and §4.4, UI spec, coverage map.

## 10. Each "never", and the test that proves it

Names are suggestions. "Untouched" means: the same log, lobby, admin, deadline and agreed hashes as in a twin room that never had the watcher.

| Never | Test | Where |
| :--- | :--- | :--- |
| gets in without a valid proof | `a_wrong_proof_is_refused_with_one_answer`: wrong key, room, member, name, nonce; a used nonce; another connection's nonce | `proto/tests/watching.rs` (new) |
| gets in with the code alone | `a_spectator_hello_is_refused_outside_local_rooms` | same |
| moves, votes, chats, uploads or changes the lobby | `every_message_of_a_watcher_leaves_the_match_untouched`: each `ClientMsg` variant, as watcher and while asked. An exhaustive `match` builds the list, so a new variant doesn't compile until it is added | same |
| keeps a seat or gets a token | `a_watcher_is_welcomed_without_seat_or_token`, also after reconnecting | same |
| becomes admin or counts for a quorum | `the_last_player_leaving_makes_no_watcher_admin`, `watchers_never_complete_a_quorum` | same |
| supplies the state of a live room | `a_watcher_is_never_a_donor` (step 5) | `proto/tests/watching.rs` |
| stays unseen | `players_hear_of_every_watcher_that_comes_and_goes`; `a_player_who_gives_up_the_seat_does_not_stay` | same |
| crowds out a player | `a_player_returns_with_eight_watchers_and_sixteen_asked` | same, and over sockets in `relay/tests/watching.rs` (new) |
| stays after a kick | `a_kicked_member_is_out_within_two_minutes`, room and party on two Machines | `relay/tests/watching.rs` |
| watches twice | `a_second_connection_of_a_member_replaces_the_first` | `proto/tests/watching.rs` |
| keeps a room or the server awake | `a_room_with_only_watchers_closes`; the idle count starts afterwards | `relay/tests/watching.rs`, `relay/tests/idle.rs` |
| gets the key | `no_page_ever_receives_the_key`: every frame to every connection of room and party, and no `Debug` or log line; `the_key_route_is_private`: not on the public listener, bodies of 0, 31 and 33 bytes refused | `proto` and `relay` |
| signs or admits anybody after a kick | `a_kicked_creator_cannot_admit_anyone`: with everything that page ever received, no proof is accepted, for a stranger or in a friend's name, and the friend stays | `relay/tests/watching.rs` |
| uses a ticket twice | `a_ticket_sets_one_key`: every row of the table in section 3 | `proto/tests/watching.rs` |
| is offered `Watch` too early | `a_party_waits_for_the_room`: no signature before the 200; 403 and 409 end it | `proto/src/party.rs` tests |
| makes the party sign for something else | `the_party_signs_only_for_its_own_running_match`: other room, cleared slot, not a member, over the limit | `proto/src/party.rs` tests |
| sees a rival's spell row or aim on our page | `a_watcher_has_no_spell_row_no_aim_and_no_cooldowns` over the whole `UiSnapshot` | `ui/src/model/hud.rs`, and the walk |
| starts without a complete Live Trial history | `a_fresh_view_requires_start_even_if_the_delayed_tail_would_fit` | `proto/tests/watching.rs` |
| sees a Live Trial in time | `a_live_watcher_is_five_seconds_behind` (step 5) | `proto/tests/watching.rs` |

Also, for the ticket: `a_repeated_offer_after_a_lost_answer_is_ready`; `the_same_room_is_watchable_again`, announced by another member too, and after another room was announced and answered in between; `a_wrong_ticket_does_not_block_the_right_one`; `one_room_always_gets_one_key`; `a_silent_room_server_does_not_delay_the_party`; `watchers_leave_when_the_party_is_gone`; and over
sockets with two and three relays: the room moves while the party waits, the party moves while waiting with and without the first call having worked, and both at once. For the limits: `a_friend_gets_a_place_in_the_end`,
`four_friends_who_start_at_once_are_still_there_after_five_minutes` (all four new, watching within 2 s of joining, asked again every 60 s, room and party on two machines with the clock moved by the test),
`a_returning_player_gets_in_whatever_else_connects` (all 32 sockets taken, 8 watchers, new sockets and new `Watch` from one address as fast as the test can open and close them, the player's `Hello` 300 ms after connecting from another),
`a_friend_gets_in_whatever_else_connects` (the same with 7 watchers and a friend's proof after 300 ms), both again with the flood spread over several addresses, fewer than there are places; `the_fullest_address_makes_room`, with a tie,
`one_guest_takes_at_most_six_places`, `one_guest_gets_four_signatures_at_once`, `an_open_socket_at_the_end_of_the_empty_time`, and silent sockets one after the other, with the room closed by 160 s.

Also: a handoff in mid-match with a watcher who comes back; old handoff versions refused; the new frames in the existing fuzz tests; limits on both sides of each number in section 11.

## 11. Limits and files

| Limit | Value | Limit | Value |
| :--- | ---: | :--- | ---: |
| Watchers per room | 8 | Proof asked for again | every 60 s |
| Asked connections per room | 16 | Time to answer that | 60 s |
| Time for the first proof | 10 s | Silence before closing | 10 s |
| Connections per member | 1 | Closing after the result | 10 s |
| `SignWatch` per member | burst 4, 1 per 5 s | Empty room, watchers or not | 150 s, 10 s more for an opening socket |
| First signatures for a room, of all who joined less than 2 minutes ago together | 4, then 1 per 60 s | Setting the key | 1.5 s a call, 2 minutes in all |
| `OfferWatch` per member | 1 per 5 s | Calls to set a key, per party | 1 at a time, 1 a second |
| Sockets per room | 32 | Who makes room at 16 and at 32 | section 5 |
| Name | 16 characters, 64 bytes | Delay in a Live Trial | 5 s |

**Signatures.** Every signature uses the member's own allowance. A member's FIRST signature for a room also uses the shared one, if that member joined less than 2 minutes ago. Renewals and reconnects never touch the shared allowance,
so friends who are watching stay. A refused `SignWatch` costs neither. One guest who keeps leaving and joining, with one membership at a time, gets at most 6 places in 2 minutes.
Accepted: somebody who joins several times at once can hold more, up to all 8. The party sees them as that many members, and a kick frees the places within 2 minutes. A fifth new friend may wait up to 60 s for the first signature; the page says "Joining…", asks the party again every 5 s and connects
anew when the room's 10 s are over.

| File | What changes |
| :--- | :--- |
| `crates/proto/src/lib.rs` | messages, error code, `PROTO_VERSION`, size checks |
| `crates/proto/src/watch.rs` (new) | `WatchTicket`, `WatchKey` and the proof: making and checking it, used by room and party |
| `crates/proto/src/lockstep.rs` | the mark from `log_end` |
| `crates/proto/src/room.rs` | `log_end`, asked list, role, allowlist, ticket and key, list of watchers, closing, handoff |
| `crates/proto/src/room_live.rs` | `Role::Spectator` and `pick_donor`; the delay in step 5 |
| `crates/proto/src/party.rs` | `OfferWatch`, S and K, waiting offers, `SignWatch` and its allowances, `watchable`, `Presence::Watching`, handoff |
| `crates/net/src/{session,party,room_host}.rs` | watching session, party calls, counting connections that aren't watchers, who makes room at 32 sockets |
| `crates/relay/src/{rooms,parties,siblings,lib,chan}.rs` | the private route, the call and its retries; closing rules; `run_with_hook` logs `Welcome` and errors; no names or keys in logs |
| `crates/ui/src/model/{party,hud,lobby,mod}.rs`, `ids/registry.rs`, `shell.rs` | button, statuses, notices, list of watchers, HUD without a seat |
| `crates/client/src/{play,party,camera,juice,relay_link}.rs`, `party.js`, `hub/names.rs`, `ui_view/` | entry, bridge between party and room, camera, idle rule, drawing |
| `scripts/` | the walk (`watching-e2e.mjs`), `ui-walk.mjs`, `full-suites.mjs` with its test and the workflow |
| Existing tests that join as `Role::Spectator` | `net/tests/session.rs`, `relay/tests/e2e.rs`, `proto/tests/live2_lab2.rs`: move them to `Watch`, or to a local room where they only need a silent client |

`Cargo.toml` stays as it is. If something here turns out not to fit the code, ask before changing a rule in section 1 or anything in section 3.

## 12. Not in this unit

Watching strangers' matches, watching with the room code, chat or emotes from watchers, P2P rooms, replays of a running match.
