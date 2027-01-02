# Artificer Lab hub, parties and drop-in Practice: contract spec

Authors: Neon (creative lead, `ae3cb452`): research, layout, stations, UX and copy. Fable
(technical designer, `b08eb958`): party layer, netcode, sim and units. 2026-12-13. Status:
**Shared Lab, Practice and the first visit implemented.**
See the [rollout and verification plan](lab-rollout.md). The local implementation
retains `screen.title` as the bridge name for the Lab and keeps the existing
launch IDs in the Simulator. The four station targets are separate controls.

## 0. Decisions

| Decision | By |
| :--- | :--- |
| The main menu becomes a walkable 2D **Artificer Lab** with in-world stations; existing screens stay as the panels the stations open; no forced walking | operator |
| **Practice is a mode inside the Simulator station**, real-time, and players in a party come and go as they please | operator |
| **The party is a global layer**, not tied to a room or match; it needs no account | operator |
| **The Lab is shared and walkable for a party in v1.** A solo player still boots into a local Lab with no server round trip | operator |
| The shared Lab and shared Practice run on **one engine**: an open-session live Sandbox room with snapshot join and dynamic seats (§5) | operator, Fable |
| A party socket is dropped after about 5 minutes with the tab hidden and rejoined silently on return; no storage of parties across days | operator |
| `Party-1` gets the critical security review; `Sim::restore` gets full validation and a mutation fuzzer | lead |
| Party cap 8; Practice on S (default) or M with 6 seats until `Seats-1`; crafting in Practice steps the Artificer out | Neon |
| The room lobby controls move into the Simulator's Match Setup tab unchanged | Neon |
| Rooms do not know about parties; the party only announces room codes (§4.4) | Fable |

## First visit

On the first interactive visit the player can enter a display name or keep the proposed guest name.
Choosing either saves just the display name to the local profile when storage is available.
The name is visible to other people in play and in their replays. It can be edited under Profile.
A returning named player opens the Lab directly. A rejected saved seat must return a still-unnamed
guest to the same choice. A real match reconnect takes precedence until the player gets home.

A new party invitation explains who can see the name, equipped book and saved outfit. The player
may join or play solo. An existing trusted party membership can resume silently. Room and direct
invitations stay prefilled until the player submits them. A spell link opens a local comparison.

## 1. Reference: the *Deadlock* Hideout (Neon)

Valve replaced a flat dashboard with a walkable hub where solo players and parties hang out
while changing builds, warming up on dummies and queuing. Players spawn beside the Play
terminal, and `Esc` still opens a flat overlay. The lesson taken: walking with friends is the
appeal, and forcing a repeat player to walk to Play or Settings is friction. Our Lab is one
512 × 288 screen, so every station is visible from the first frame and reachable in one click.

Sources consulted: Valve's forums and patch notes, and public write-ups of the Hideout terminals
(mobalytics, lockbuilds, IGN, Steam Community and Reddit discussions).

## 2. The Lab (Neon)

### 2.1 Layout and stations (`screen.title`)

Look: `docs/handoff/world-direction.md` (basalt arches, twilight sky, salvaged bronze, rune
cyan `#3EEAD8`). One screen, floor along the bottom, the Artificer spawns beside the Simulator.

```text
 [title and name recede when you walk]
 ┌──────────────────────────────────────────────────────────────────────────────────────────┐
 │  ARCANE MIRROR    RUNIC ANVIL     ╔ RUNIC SIMULATOR ╗    WORLD TABLE      EAST ARCH      │
 │  customise        crafting        ║ play · practice ║    maps, library,   walk into      │
 │  x ≈ 64           x ≈ 140         ╚═══ x ≈ 256 ═════╝            x ≈ 372  Practice       │
 │ ═══════════════════════════════════ ▲ spawn x ≈ 232 ═══════════════════════════════════ │
 └──────────────────────────────────────────────────────────────────────────────────────────┘
```

| Station | Id | Opens |
| :--- | :--- | :--- |
| Runic Simulator | `station.hub.simulator` | Quick Duel, Practice, Create Room, Join Room, Party, Replays and Lab options |
| Runic Anvil | `station.hub.crafting` | Spellcraft and the icon painter |
| Arcane Mirror | `station.hub.customize` | Wardrobe |
| World Table | `station.hub.worlds` | World Canvas and saved maps |
| Doorway on the right | `station.hub.practice` | Practice |

The Lab has no persistent menu buttons or floating station labels. Its only permanent
targets are the four objects and the doorway above. The player name and save status are readouts.
A party launch may temporarily offer Follow and Cancel.

For somebody new two small signs hang there as well: **Practice** with a dummy over the doorway
(`btn.hub.practice`) and **Try combos** with paired runes over the Anvil (`btn.hub.combos`, straight to
the examples). Pressing one, or getting there any other way, leaves only its picture for good. A sign
that was never used goes after five matches on this device. Whoever played before there were signs sees
none. They give way to the "E" prompt of a station.

### 2.2 Ways to interact

1. Approach an object. Within 32 cells its light strengthens and E opens it.
2. Tap or click the object directly from anywhere in the room.
3. Use Tab and Enter to choose a station. Enter from an unfocused Lab opens the
   Simulator. Only the Simulator offers Quick Duel.

Escape opens Lab options. The same panel is available inside the Simulator on phones.
It includes Profile, Settings, mute, Reset Lab and station shortcuts. Landscape phones
keep station targets at least 56 × 56 CSS pixels. Touch painting in the World Canvas
and Wardrobe still starts with a preview.

### The reclaimed observatory

An old tree has grown around an exposed gear in the left pillar. Amber sap runs
through the surviving pipe fittings to the Simulator. Keep its center open against
the sky. One bracket fungus and two small olive buttons grow on the trunk. A pair
of pale caps grows on the opposite pillar. Fine, dim gold mycelium follows the
cracks below both patches and the roots of the instruments. Keep the player and
active objects distinct from the architecture. The rooted stations animate at
their original anchors. The right bay has an open arch with brass chevrons.
The gallery is sheltered from the rain. Arena weather settings still apply in
Practice and matches.

### 2.3 Audio

The Lab plays `menu`; opening Crafting, Customize or Worlds crossfades (1.2 s) to `crafting`;
entering Practice crossfades to `exploration`; a match plays `match`, `sudden_death`, then
`victory` or `defeat`.

### 2.4 The lobby moves into the Simulator

Every existing lobby control (map, size, mode, lives, rules, bots, ready, seat colours) is shown
in the Simulator's **Match Setup** tab. The Lab replaces the static waiting room. The room lobby
state machine and its protocol do not change (§4.4).

## 3. The Lab, technically

- **Solo: a local Sandbox `Sim` on a bundled 512 × 288 map**, drawn by the existing world
  renderer. No session, no relay, nothing fetched before the first frame. The client already
  runs a sim behind the title (the attract scene), so start-up cost does not grow. A quiet tick
  measured 0.12 ms on desktop wasm. The client lead owns the
  [automated phone comparison](../playtest/coverage-map.md#measurement-owners).
- **Stations are rectangles in the Lab level's metadata** and exist only in the client.
  The four station actions work in the headless model without any positions.
  The plinths use indestructible terrain.
- **Fallback** uses the same four station illustrations and input targets even
  when the world renderer is unavailable. The Escape overlay also remains usable.
- **In a party the Lab is shared** (§5.5): the same map as an open-session room. Members who are
  elsewhere are drawn as holograms at the Simulator portal from party presence (client only).
- **Everyone in the party is somewhere** (`hub/names.rs`, client only). A friend's body has its name
  overhead in the seat's colour, and the party panel's word underneath while they are in an editor
  or a lobby. Whoever has no body in the room is a named ghost by the portal: in Practice or a
  match, offline, with a hidden tab, or as member seven or eight. Names are cut after 14
  Latin letters or 7 wide ones and drawn as plain text on a dark plate, lightened to a contrast of 7:1. The room and the party share
  only the name, so for members with the same name a status shows only where it is certain.
- **Workshop input (15 December 2026).** Only movement and station actions operate in
  the Lab. Suppress casts and Swift before sending local or shared input. A player
  walking right through the east arch enters Practice. Walking out of Practice's left edge puts you
  back inside that arch, or at the nearest free spot in a crowded shared Lab; other ways back use the
  usual start. The arch shows Practice's waterwheel. Reset Lab restores the workshop.

## 4. The party layer (`Party-1`, `Party-2`)

### 4.1 Shape

Party protocol 3 adds `ReadingSummary` and a Live Trial admission window. The summary presence
carries no score, time, health or outcome. The party holds the transition from InMatch and
automatic clearing of a Live Trial for five seconds, preserving the first deadline and the
latest presence. An explicit replacement room can be announced immediately. A watching member
appears as a ghost in the Lab. A member waiting for a free place is labelled Waiting. The
visible inactivity timer pauses during a running match watched on screen. Hidden tabs still
disconnect after five minutes.

- **`PartyCore`**: a pure state machine in `proto`, beside `RoomCore`, hosted by the relay under
  a **party code**. It reuses the room machinery unchanged: Crockford codes, owner discovery
  (`/internal/owns`), `fly-replay` to the owning Machine, export and import on drain
  (`/internal/adopt`), 16-byte tokens from the host's entropy, the 100 ms pump.
- **A second WebSocket.** The party socket opens on `/ws/party?party=<code>` with `PartyHello`
  and stays open across the Lab, crafting, Practice and matches. The room socket is as today.
  The two may land on different Machines. A party is created with `POST /api/parties` and
  revived with `POST /api/parties/revive` or by the first `PartyHello` that carries the secret.
- **Its own wire version.** Party frames carry `PARTY_PROTO_VERSION` (and the drain export
  `PARTY_HANDOFF_VERSION`), checked in `PartyHello`. The room `PROTO_VERSION` does not move for
  party changes: the room wire is untouched, so room clients are unaffected and party units do
  not collide with other units' protocol bumps.
- **No account.** A member is a token and a display name. The client keeps the party code, its
  token and the party secret (§4.5) in device-local storage; they are never part of the profile
  file or a share bundle.

```rust
pub struct PartyState {
    pub code: String,                    // 13 Crockford characters (65 bits)
    pub leader: MemberId,
    pub members: Vec<Member>,            // at most 8
    pub open: bool,                      // false: only token holders may come back
    pub lab: Option<RoomCode>,           // the shared Lab session, if one is running
    pub practice: Option<RoomCode>,      // the shared Practice session
    pub game: Option<RoomCode>,          // a match room being set up or played
}
pub struct Member { pub id: MemberId, pub name: String, pub presence: Presence, pub online: bool }
pub enum Presence { InLab, AtStation(u8), InPractice, InMatch, Away }
```

Working names; the PM lands the types.

### 4.2 Rules

- **Join:** `PartyHello { code, token, name }`. A known token takes its member slot back. An
  unknown or absent token joins as a new member when the party is `open` and has room. When the
  party is full, a join evicts the member slot that has been away longest (never the leader's),
  so abandoned slots cannot fill a party for good.
- **Presence** is reported by the client and fanned out; `online` and `Away` come from the
  connection. It is cosmetic: at most 2 updates a second per member.
- **Leader:** the creator. When the leader has been offline for the **leader grace of
  10 minutes**, leadership moves to the longest-present online member. This is deliberately far
  longer than the 10 s connection grace: a hidden tab goes silent within seconds, and a leader
  who switches tabs must not hand the power to kick to the next member. The leader may kick,
  close the party to new members and allow or forbid members launching matches.
- **Kick** removes the member, invalidates the token and **rotates the code and secret**.
  Without rotation a kicked member rejoins by link. Connected members get the new code and
  secret at once. **The old code is retired, not freed:** the party keeps its last 8 retired
  codes (also across a drain handoff) and the relay keeps answering for them, so nothing can
  revive one while the party lives. A `PartyHello` on a retired code with a valid member token
  takes the slot back and is told the new code and secret; without a valid token it is refused,
  even with the old secret. So a member who was offline during the kick comes back to the real
  party, and the kicked member cannot collect them on the old code. Residual: once the whole
  party has died, the old code can be revived by anyone who held its secret.
- **Lifetime:** a party lives while a member is connected, then for the room idle time (150 s).
  A member whose tab is hidden for about 5 minutes is disconnected and shown `Away`; the client
  rejoins silently when the tab is visible.
- Every message fits `MAX_MSG` (4 KiB). Names use the existing display-name limits and also
  refuse invisible characters.
- **Relay limits** (from the `Party-1` security review): per-address limits key IPv6 on its /64
  and fail closed when their table is full; a revival that creates a party is charged as a
  creation; a party nobody joins within 30 s is dropped; a socket that has not completed
  `PartyHello` within 10 s is closed, and a party holds at most 16 such sockets.

### 4.3 Invites

`https://<origin>/#p=<code>` and the typed code. The link opens the Lab and joins the party.

### 4.4 Activities: the party announces rooms, it does not own them

- A member creates a room the ordinary way and tells the party: `Announce { kind, room }` with
  `kind` one of `Lab`, `Practice`, `Game`. `PartyCore` stores the first announcement of each
  kind and fans it out; a later one of the same kind is answered with the stored code, and that
  client abandons its own room and joins the stored one.
- **Lab and Practice** are entered by whoever wants to, when they want to. A client that finds
  the stored room gone creates a new one and announces it.
- **A match:** opening Match Setup creates the game room and announces it. Online members'
  clients join its lobby in the background and mark themselves ready; the Lab stays on screen.
  A member may sit out. When the admin starts the match, each seated client shows
  `3-2-1 Entering Match…`, leaves Practice or the Lab, and plays. After Post-Match everyone
  returns to the Lab; the party socket was never closed.
- **The next match.** When the match in the party's room has a result, its members clear it as the
  party's game. `New Room` in the summary then opens the party's next room: members in the Lab
  follow with the usual countdown, and members still reading the summary get `Join Room`. If two
  press `New Room` at once, whoever sits alone in the other room moves over. A room entered by an
  outside code is never announced, and neither is the room that follows it. While friends play, a
  member in the Lab sees that they are in a match and is not sent to it. The last one out of a
  room clears it; while someone is still there, it stays the party's.
- A member who misses the start can watch an announced match from the Lab or party panel.
  The room challenges the page. The party signs for the connected member under their party name.
  The creator offers a one-use ticket. Only the party and room servers hold the key.
  Viewers receive enough inputs and books to simulate the entire match.
  Players see every viewer. The page hides rival casting controls. See [Watching](watching-plan.md).
  In a Live Trial the room holds the history five seconds behind. Watch is offered early
  enough for a fresh page to replay from Start. Peer-hosted rooms do not offer this option.
- Rooms, their lobby, their protocol and their tokens are untouched. A room can still be joined
  by code from outside any party.

### 4.5 A party that outlives its connections

There is no storage. If every member disconnects for longer than the idle time, or the Machine
stops, the state is gone. The first member back **revives** the party under the same code, so
old links and the other members' auto-rejoin still meet.

- **Proof of membership:** the code is derived from a 16-byte party secret by a cryptographic
  hash. A relay with no memory of the party can check that a reviver holds the secret. A revived
  party has fresh tokens; members holding the secret are admitted as returning members.
- **Code length: 13 Crockford characters, 65 bits.** Anyone who finds *some* secret deriving a
  dead party's code could revive and squat it. At 50 bits (10 characters) that search is a few
  GPU-days; at 65 bits it is out of reach. Fixed before any link ships.
- **Two Machines reviving at once:** each probes its siblings before creating. If two copies
  still exist, the Machine with the higher id closes its copy and its members reconnect. The
  check repeats periodically while the party lives, not only once after revival.
- Needs a hash crate in `proto` (a dependency decision for the PM) and a spike on Fly.

### 4.6 `Share-2` on the party

The Party shelf (profiles-spec §10.4) moves from `RoomCore` to `PartyCore`: the same frames,
caps, validators and "Save to Mine" rule. The shelf is then available in the Lab and while
crafting, where it is wanted. "Lobby only, inert in a match" no longer applies, because the
shelf does not share the match socket; its rate and size caps stay. profiles-spec §10.4 and
review item 31 are rewritten when `Share-2` is scheduled.

### 4.7 Security review (critical, before `Party-1` ships)

Tokens and the secret: generated from host entropy, compared in constant time, never logged,
sent only to their member, present in an export only on the private network. Code rotation on
kick. The revival proof. Limits on members, message size and message rate. Name handling. No
PII: a party holds display names and nothing else. Party codes cannot be enumerated at a useful
rate (rate limit on `PartyHello` failures).

## 5. Open sessions: the shared Lab and shared Practice (`Lab-1`, `Lab-2`)

### 5.1 What an open session is

A live Sandbox room on the Live sequencer (live-and-wego-spec §2.1): the sequencer owns a 60 Hz
clock, closes a bundle every 2 ticks, never waits for anyone and never simulates. An open
session has **no lobby and no ready check**; its `Start` entry is logged when the room is
created. Friendly fire is on, nothing is scored, a knocked-out Artificer respawns at once.

Solo Practice and the solo Lab run the same room core in-process (`net::Loopback`) once `Lab-2`
lands, so there is one engine and no network.

### 5.2 Joining a running session

1. The joiner sends `Hello` and is a spectator. If the log is short (under 1 800 ticks) it gets
   the whole log and fast-forwards, which is today's late-join path.
2. Otherwise the sequencer picks the next hash tick `T` (hashes are every 120 ticks) and sends
   `SnapshotWanted { tick: T }` to a donor: the admin first.
3. The donor clones its sim at `T`, then serialises (`Sim::snapshot`) and compresses the clone
   off the hot path and uploads it in 64 KiB chunks on the blob channel. The relay forwards the
   chunks without storing them. Joiners arriving within 5 s share one snapshot.
4. The joiner inflates (bounded), restores, and checks `state_hash` against the room's hash for
   `T`. It then applies the bundles after `T` and catches up.
5. Only then it sends `EnterSeat { start, at }`. The sequencer logs
   **`Ctl::SeatJoined { seat, start, at }`** and every client adds the seat on the same tick.

- **Nobody waits.** The session runs throughout; the joiner has no body in the world until it
  is caught up.
- **Fallbacks:** a donor that has not begun in 3 s or finished in 15 s is replaced by the next
  client. If none can serve (every tab hidden), the room starts a new epoch: `Start` again with
  the current seats. `Reset Arena` and `Reset Lab` are the same epoch restart. A joiner that
  rejects every donor is closed; its rejects never restart the epoch. Every epoch restart,
  automatic or requested, obeys the limit of one per 10 s (§5.3); a joiner that would need one
  sooner is closed and retries.
- **Hash:** with two or more clients the hash for `T` is the agreed one. With a single donor the
  joiner trusts it. Nothing of value is at stake in a session; the threat is a crash, which
  §5.4 covers.
- **Hash split:** a client that disagrees with the majority is ejected, as in a match. If the
  seated clients split with no majority (two disagree), an open session does not end as
  `Desynced`: it restarts the epoch, under the same limit. Only seated clients create hash
  votes; anyone else is only checked against the agreed hash.

### 5.3 Leaving, and changing a book

- **Leave:** `LeaveSeat`, or a closed connection, logs `Ctl::SeatLeft(seat)` at the next bundle.
  No grace. The seat's bodies are removed with it and the slot is free for the next joiner. A
  tab hidden for 30 s leaves its seat. The session lives while anyone is in it and survives the
  admin leaving.
- **There is no spellbook-swap primitive.** A join carries the book and the skin, so:
  - *Crafting in Practice:* opening Spellcraft steps the Artificer out; closing it re-enters at
    the same spot (`at`). The client keeps simulating, so the return is immediate. A client-only
    "Crafting…" sigil marks the spot.
  - *Crafting in the Lab:* the Artificer stays at the station; on closing the panel with a
    changed book or skin, the client sends `LeaveSeat` and `EnterSeat` together.
- `at` is a request. The sim uses the lives-spec placement validator and its fallback; `Lab-1`
  brings that function if the lives track has not landed.
- Cooldowns are per seat. In Practice any seated player can switch walking on or off for
  all training dummies, including new ones. The setting starts off and resets with the
  arena. The dummies use the usual left and right buttons and turn back at walls and
  unsafe drops. They take no seats. A late joiner sees the same walkers and switch.
  `Control` is refused in an open session. An epoch restart is
  limited to one per 10 s.

### 5.4 Sim (`Lab-1`)

- **Dynamic seats.** Seats are fixed at `MatchInit` today (at most 6; removed seats are a `u8`
  mask). The Sandbox live machine gains `add_seat(seat, start, at)` and immediate removal, with
  slot reuse. Six seats until `Seats-1`.
- It runs on `tick_multi` (`Live-1`), with the live cell budget and projectile share rule.
- **`Sim::restore` on bytes from another player.** Today it checks sizes, counts and cells. It
  must validate every field: Artificers (bounds, HP, ids, seats), bodies (position, the book,
  slot and stage they refer to), the effect queue (length, each effect's indices and
  coordinates), books through `validate_spellbook`, the turn and mode machines, and any later
  state such as painted strokes. Rule: a restored sim passes INV-4, INV-5 and INV-8, or restore
  fails. **Mutation fuzzer:** restore never panics, and a sim that restores runs 600 ticks of
  random input without panicking. Every later sim unit extends both.

### 5.5 Sizes and limits

| Map | Raw snapshot | Use |
| :--- | :--- | :--- |
| S 512 × 288 | 0.6 MB | the Lab; Practice default |
| M 768 × 432 | 1.3 MB | Practice |
| L 1024 × 576 | 2.4 MB | not offered for sessions |

- Compressed size and serialise time are unmeasured; measuring them is the first task of
  `Lab-2`. The inflate is bounded by the largest raw snapshot. Compression lives in `content`
  (it has `miniz_oxide`); the relay forwards opaque bytes.
- The relay holds only in-flight chunks and a **log ring of 10 800 ticks** (3 minutes) per
  session. A client reconnecting from further back takes the snapshot path.
- **One live sim per client.** Entering Practice or a match leaves the Lab session; returning
  joins it again.
- **Party hand-off.** A solo player's Lab is local. On creating, joining or rejoining a party
  the client joins the party's Lab session in the background while the local Lab stays
  playable, then enters at the Artificer's current position. Leaving the party returns to a
  local Lab.
- P2P: the host is sequencer and donor and cannot migrate. Party sessions are relay only.
- Cost: a party with someone in the Lab holds one live room and its party sockets, which keeps
  a Machine running. The hidden-tab rules above bound it.

## 6. Practice in the Sleeping Sluice

Walk right through the east arch or select Practice inside the Simulator.
The player enters the same room through either route. Walk left at the entry landing
or use the return control to leave. Only that player changes rooms. Party members can
join independently and continue when the first player leaves.

A dry backdrop supplies the wheel, tree, arches, pipes and masonry. The permanent
floor follows the illustrated ledges on the 512 × 288 grid. The inlet starts with
a finite column of Water over the reservoir. Every grain of Sand and drop of Water
is a simulation cell. The moving dial belongs to the target. A reset restores the
original materials. Both room types support movement. Practice also supports spells,
Swift, cooldown controls, painting, spawning targets and resetting the arena.

## 7. Units, order and tests

| Unit | Content | Needs | Versions | Rough size |
| :--- | :--- | :--- | :--- | :--- |
| **`Party-1`** | `PartyCore`, party socket, tokens, presence, leader, kick and rotation, announcements, handoff, revival | nothing | `PARTY_PROTO_VERSION` 1 (its own; room `PROTO_VERSION` unchanged) | 2 weeks, then the critical review |
| **`Party-2`** | Party pill and panel, `#p=` links, auto-rejoin, hidden-tab rule, match launch and countdown | `Party-1` | | 1 week |
| **`Hub-1`** | `screen.hub`, the solo Lab on today's Sandbox, station art, `Esc` overlay, Match Setup tab, solo Practice entry; walk suites updated | rendering fixes (P0) | none | 2 weeks |
| **`Lab-1`** | sim: Sandbox live machine, dynamic seats, instant respawn, restore validation and fuzzer | `Live-1` | `SIM_VERSION` +1 | 2 weeks |
| **`Lab-2`** | open-session rooms, `SeatJoined`, snapshot join, fallbacks, log ring, loopback | `Live-2`, `Lab-1` | `PROTO_VERSION` +1 | 2 weeks |
| **`Hub-2`** | party hand-off into the shared Lab, shared Practice, crafting step-out, holograms; solo moves onto the loopback session | `Lab-2`, `Party-2`, `Hub-1` | | 1–2 weeks |
| **`Share-2`** | the shelf on the party | `Party-1`, `Prof-1` | per profiles-spec | as planned |

**Order:**

1. Rendering fixes first. Then in parallel: `Party-1`; `Live-1` then `Lab-1`; `Hub-1`.
2. `Live-2` then `Lab-2`; `Party-2`.
3. `Hub-2`, which joins the three tracks; then `Share-2`.

- Until `Hub-2`, the solo Lab and solo Practice apply a changed book by restarting the local
  sim. No interim swap primitive is built.
- Terrain-Flux (`TF-1`, `TF-2`) is independent, except that it adds sim state the restore
  checks must cover. Version numbers are assigned by the PM when each unit lands.
- `Hub-1` supersedes the title half of `UX-3` (Neon).

**Tests (done when these run):**

- `Party-1`: a headless suite over `PartyCore` (join, rejoin by token, leader migration, kick
  with rotation, announcement races, limits); two relay processes for owner discovery, drain
  handoff and revival; a fuzz of party frames.
- `Hub-1`: walk suites A–F with the new ids, headless and in the browser; every station
  reachable by click, touch and keyboard. Stations also work with the world pass disabled.
- `Lab-1`: add and remove seats at arbitrary ticks keep INV-1 and INV-2; the restore fuzzer.
- `Lab-2`: a join by log and a join by snapshot end on the same hash as the room; donor
  timeout, donor loss and the epoch fallback; leave under load never delays a bundle; the log
  ring; a reconnect older than the ring.
- `Hub-2`: a browser run with three clients: solo boot, party hand-off, a member entering and
  leaving Practice twice, a book change in each place, a match launched from the Lab and the
  return.

## 8. Unverified

- Compressed snapshot size, serialise time and join time on any device.
- Tick cost of a shared Lab or Practice on phones.
- Fly behaviour for revival (two Machines) and for a party socket and room on different
  Machines.
- Whether one client can hold a party socket and a room socket comfortably on mobile networks.
- All sizes are rough estimates.
