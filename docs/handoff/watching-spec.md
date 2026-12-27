# Watching a match: specification

Status: planned, not built, 2026-12-26. Written for whoever builds it. Read from the code at `5b64a2b2`; what was only read and not tested says so.
Turn-based first (steps 1 to 4), Live Trial after that (step 5).

**Goal.** A party member who arrives late or sits out can watch the party's match, and the players always see who is watching.

**Settled:** party members only; visible to the players; no time limit of its own while the match runs and the page is visible.
**Assumed until the lead confirms:** 5 s delay in Live Trials; shipping together with the next `SIM_VERSION`, because `PROTO_VERSION` 9 makes every page reload anyway.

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
creator's page      room (relay)          party (relay, maybe another Machine)     watcher's page
     |-- WantWatchKey -->|                               |                               |
     |<-- WatchKey K ----|                               |                               |
     |-- OfferWatch{room, K} --------------------------->|-- State{watchable: true} ---->|
     |                   |<------------------------------- Watch{proto, sim_id, room} ---|
     |                   |-------------------------------- WatchChallenge{nonce} ------->|
     |                   |                               |<-- SignWatch{room, nonce} ----|
     |                   |                               |--- WatchProof{...} ---------->|
     |                   |<------------------------------- WatchProof{member,name,mac} --|
     |<- Watchers[names]-|-------------------------------- Welcome, blobs, log --------->|
```

- **K** is 16 random bytes, made by the room on the first `WantWatchKey` from the `fresh` bytes of that message. Only the connection holding the room creator's seat token may ask (remember
  that token at the first player `Hello`). Asking again returns the same K. It is a secret: redacted `Debug`, never logged, never in `LobbyState` or `PartyState`.
- **`OfferWatch`** is accepted only if `room` is the party's current `game` and the sender announced it (store the announcer). The party drops K whenever the `game` slot changes or clears.
- **The proof:** `key = blake3::derive_key("artificers 2026 watch proof v1", K || room code)`, then
  `mac = blake3::keyed_hash(key, nonce[16] || member as u16 LE || name length as u8 || name)`. Compare in constant time (`subtle`). `proto` has both crates already.
- **A nonce works once**, on the connection that got it. Room and party share no clock and compare no times.
- **Again every 60 s:** when a watcher's `Ping` arrives and its last proof is 60 s old, the room uses that message's `fresh` bytes for a new challenge (`tick` has no entropy). No valid answer within
  60 s closes the connection. The party signs only for connected members, so a kick ends it.

The creator's page knows K and could sign for an outsider. That is accepted: the same player could share their screen. The outsider would still be listed.

## 4. Messages (append only; the order is the wire tag)

`PROTO_VERSION` 9, `HANDOFF_VERSION` 2:

| Direction | Message | Notes |
| :--- | :--- | :--- |
| page → room | `WantWatchKey` | creator only, otherwise `CannotWatch` |
| page → room | `Watch { proto, sim_id, room, resume_seq }` | first message, instead of `Hello` |
| page → room | `WatchProof { member, name, mac }` | answers the latest challenge |
| room → page | `WatchKey(WatchKey)` | to the asking connection only |
| room → page | `WatchChallenge { nonce }` | |
| room → all | `Watchers(Vec<String>)` | on every change, and after each `Welcome` |
| room → page | `ErrorCode::CannotWatch` | same answer for every refused proof |

`PARTY_PROTO_VERSION` 2, `PARTY_HANDOFF_VERSION` 2: `OfferWatch { room, key }`, `SignWatch { room, nonce }`, `WatchProof { room, nonce, member, name, mac }`, `PartyState::watchable`,
`Presence::Watching`, `PartyErrorCode::CannotWatch`. `SignWatch` has its own limit: burst 4, then one per 5 s.

The room's handoff carries K and the creator's token, the party's carries K and the announcer. Both go over the private listener only, as tokens do today. Watchers themselves are not handed over; they
come back with `Watch` and a new proof.

## 5. The room (`crates/proto/src/room.rs`)

| State | Until | Then |
| :--- | :--- | :--- |
| asked | valid proof | watching |
| asked | 10 s, a wrong proof, or anything but `WatchProof` and `Ping` | closed |
| watching | challenge unanswered for 60 s, 10 s of silence, or a forbidden message | closed |
| watching | 10 s after `Over` or `Desynced` | closed |

- **Asked connections live in their own short list**, not in `conns`: at most 4. A fifth is refused.
- **A watcher is a `Conn` with a new internal role `Watcher`.** At most `MAX_SPECTATORS` (8), counted apart from players. One per member: a new valid proof closes the older connection.
- **An allowlist at the top of `handle`:** for a `Watcher` only `Ping`, `WatchProof` and, in a live room, `SnapshotReject`. Everything else closes it. Do not rely on checks in the single handlers.
- **`Watch` needs a running match** (`Playing`, or `Live` without an open session). In a lobby the member joins as a player instead.
- **`Hello` with `Role::Spectator` is refused** unless the room is `RoomKind::Local`. A player who removes the own last seat in a lobby is disconnected, not kept.
- Send watchers no `Ephemeral` and no `ClaimToken`. Never count them in quorum, admin choice, `level_ack` or donor choice.
- In a live room, `MAX_ROOM_CONNS` must not let watchers push out a returning player.

**Relay** (`relay/src/rooms.rs`): the loop keeps a room while `host.connections() > 0`. Count connections that aren't watchers instead, so that `ROOM_IDLE_TTL_MS` (150 s) starts when the
last player is gone. The server's sleep then needs no change: rooms, parties and sockets decide it (`idle.rs`).

## 6. The page

- **`net::Session`:** a watching session sends `Watch`, passes a challenge up as an event, sends the proof it is given, and afterwards only pings. It drops everything `Lockstep` queues, turn hashes included.
  It reconnects with `resume_seq`. `CannotWatch` is final.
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

## 7. Old and new versions

Versions must match exactly, as today: an old page is asked to reload, an old desktop build has to update. A handoff between the two versions is refused, so matches running during that one deploy have up to
`kill_timeout` (300 s) to finish. Tag the deploy (rule 5).

## 8. Order of work and what proves each step

1. **History in portions** (own change, no version bump). First a relay test with a real socket and a turn log of over 1,000 entries that joins fresh. If it passes as it is, record that and skip the rest. Otherwise use
   `replay_next_seq` for turn rooms too, and hold back new `Log` entries from a connection until it is level.
2. **Protocol, room, party, relay.** Tests:
   - every `ClientMsg` variant sent by a watcher and by an asked connection: closed, and the match's log, lobby, admin and hashes are unchanged. Make the test fail to compile when a variant is added;
   - proofs with a wrong key, room, member, name or nonce, a used nonce, another connection's nonce: all refused with the same answer;
   - a kicked member is out within 120 s; a member who connects twice keeps one connection;
   - 8 watchers and 4 asked connections while a player reconnects: the player gets in;
   - players gone, watchers left: the room closes after its 150 s; the relay's idle count starts;
   - handoff with K, and a watcher coming back; room and party on different Machines; frames fuzzed; no secret in `Debug` or logs.
3. **The page**, with a walk of two players and one watcher, desktop and phone: watch from the Lab, names on both sides, no spell row or aim, reload while watching, result, next room, leaving. Both players' hashes agree throughout.
   Add it to `PARTS` in `scripts/full-suites.mjs`.
4. **Critical security review** by somebody who built none of it, with the code and sections 1 to 5, before shipping. Fix, then review the fixes.
5. **Live Trial.** The room sends watchers bundles that are 5 s old, from its log ring. A watcher who needs a snapshot shares one with other watchers, waits behind returning players, and is never served by a page that is behind or
   hidden. Same tests, and measure that players' delay does not change.

**Where the review should push:** forged, replayed and borrowed proofs; the creator as holder of K; `SignWatch` as a signing service; crowding out players or watchers with half-open connections; the two handoffs; names;
what a watcher learns in a Live Trial despite the delay.

Update with the code: tech architecture §4.3, §4.4 and §4.7, hub-spec §4.1 and §4.4, UI spec, coverage map.

## 9. Not in this unit

Watching strangers' matches, watching with the room code, chat or emotes from watchers, P2P rooms, replays of a running match.
