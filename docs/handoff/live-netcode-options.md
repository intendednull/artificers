# Live Trial netcode: options for snappy real-time play

Author: Claude Opus 5.5 (netcode researcher), 2026-12-21, briefed by the Spellcraft advisor. This is research and a
recommendation, not shipped code. The Live Trial builder owns implementation.
Contract today: [live-and-wego-spec.md §2](live-and-wego-spec.md) (Fable), built in [live2-lab2.md](live2-lab2.md)
and [live-trial.md](live-trial.md).
Parts of §1, §4.1, §5 (P3) and §10 are out of date: see [tick-stamped-inputs.md](tick-stamped-inputs.md) §7.

The operator's goal (2026-12-21) was **"let's try to get the live play to be snappy."** The operator's own idea is
for the client to run slightly ahead: apply its own actions locally at once, send them, and show a small glitch if
something disagrees. The advisor asked for that idea to be evaluated rigorously, under the operator's two priorities:
**scale to many players** (relay rooms are planned up to 32 seats) and **stay stable**.

Where this doc estimates rather than measures, it says so. Every claim about another game carries a link. Ideas
are described in my own words, and no code from other projects is copied.

## 0. Recommendation in one screen

1. **Fix the plumbing first (days, no sim change).** Three fixes are cheap and large:
   - **Drain the sequencer's input backlog.** The per-seat queue fills and drains at the same 60 Hz, so a backlog
     never shrinks. The builder has already taken this on.
   - **Set `TCP_NODELAY` on relay sockets.** Nothing sets it today.
   - **Make the client's jitter buffer shrink again.** Today it only ratchets up.

   These remove a standing 0–500 ms on the seat that hiccupped, and 0–67 ms of ratcheted buffer, at near-zero
   risk. They most likely explain the playtest's one-sided lag.
2. **Stamp each live input with the tick it is for, and keep each client a measured lead ahead of the sequencer.**
   This is the operator's "client runs slightly ahead", done the way Overwatch and Photon Quantum do it. Each seat
   then has an explicit, adaptive input delay, and per-seat delay metrics come almost for free. It is also the
   prerequisite for any prediction: the client must know which tick each of its inputs lands on. The sequencer
   keeps its one essential scaling property: it never waits for anyone.
3. **Give instant local feedback on casts, and predict the local Artificer's movement**, rebuilt from the
   confirmed state every bundle, as Factorio's "latency state" does. Its cost and glitch rate stay flat as player
   count grows. It never feeds the hashed sim, so hash parity cannot break. Own movement and cast start drop to
   about one frame of felt delay.
4. **Move inputs to an unreliable channel with redundancy** (WebRTC unordered or WebTransport datagrams). Do it on
   P2P now. On the relay, do it after measuring how often TCP stalls. Relay UDP on Fly needs a dedicated IPv4 and
   has load-balancing caveats, so it is a decision for the lead and the Concierge.
5. **Partial rollback**, which moves projectiles and other actors into present time, comes only if 1–4 miss the
   targets in §6.
6. **Full rollback** is not the default and is not viable today. It costs a clone plus R full ticks on every
   bundle: 2.0–4.1 ms p50 and up to 8.5 ms p99 for R = 6–8, native, on S. That is roughly 4–7× today's sim CPU.
   Glitches grow linearly with remote seats. It could become an opt-in for 2–4 seat rooms on desktop once the sim
   is about 4–6× faster at p99 (§4.5).

## 1. Where the time goes today

Read from the code on `main` e55c25fc (`PROTO_VERSION` 6):

| Stage | Code | Cost |
| :--- | :--- | :--- |
| Sample on the next frame | `play/live.rs` `step_live` → `sample_live` | 0–17 ms, ~8 avg |
| Client batching | `push_live_input` flushes at 2 ticks and `flush_live_inputs` runs **every frame** | ≤ 1 frame (not 33 ms) |
| Uplink | WebSocket over TLS to the Fly edge, then the Fly proxy to the Machine (relay); one reliable ordered data channel (P2P, `rtc_web.rs:206`) | RTT/2, plus a TCP stall per lost packet |
| Sequencer queue | `SeatInputQueue` (`room_live.rs:63–117`): FIFO, 2 ticks pulled per bundle | bundle wait 0–33 ms (~17 avg) **plus a standing backlog of Q ticks × 16.7 ms, Q ≤ 30** |
| Downlink | same transport | RTT/2, plus stalls |
| Client jitter buffer | `recommended_live_step` (`lockstep.rs:856`): plays 1 tick a frame whenever anything is buffered, and 2 only above `target + 1` = 4 ticks | 0–67 ms, **ratchets up to the worst recent jitter and does not drain back below ~4 ticks** |
| Present | render and compositor | ~1 frame (common to offline play) |

**Steady state at 40 ms RTT on a clean link:** about 8 + 20 + 17 + 20 + 17 + 8 ≈ **90 ms** of netcode-added delay
for your own movement and casts. After one Wi-Fi hiccup it becomes **150–600 ms and stays there**: the hiccupping
seat's server backlog plus the client buffer's high-water mark.

The standing backlog has a precise mechanism:
- During a delivery stall of D ms, the sequencer pulls nothing and repeat-holds for up to 15 ticks.
- Then D ms of inputs arrive at once.
- From then on the queue receives and releases exactly 2 ticks per 33 ms, so it stays D/16.7 ticks deep (capped at
  30) forever.

A client clock running slightly fast has the same effect, slowly. The P2P host's inputs reach its in-process
sequencer without ever stalling. This fits the playtest: the guest was laggy and the host felt fine.

Two more facts matter for everything below:
- **Remote aim cannot mispredict.** In Live, `TickInput.aim` is read only on the tick an action fires
  (`sim/live.rs:632–636`), so mouse movement between casts is not state. Only the movement buttons
  (`LEFT`/`RIGHT`/`HOVER`/`DOWN`) and actions change the sim. Compare inputs under that mask when deciding whether
  a prediction was wrong.
- **`MAX_SEATS` is 6 in code** (`proto/src/lib.rs:103`, `sim.rs:58`). Figures at 8 and 16 seats below are
  extrapolations.

## 2. Measurements from this codebase

**Method.** A throwaway probe, not committed, drove Live Trials with Tactical `LiveBot`s through
`Sim::tick_multi`, using the real content, for 3,600 ticks each. It timed:
- the tick alone, without bot decisions;
- `Sim::clone`;
- `state_hash`;
- a **rollback burst**: clone the current sim, then resimulate 6 or 8 ticks;
- the same burst with the clone's live CA budget dropped to its 1,024-cell minimum (`Sim::set_live_cell_budget`).

**Setup.** Native release build, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, built with the flake (`nix develop .#headless`).
The shared host was at a load of 6–13 from other agents, so treat the figures as ±20 %.

All times are per operation in ms; "resim" means clone plus that many ticks.

| Map (S, 512×288) | Seats | Tick p50 / p99 | Clone p50 | Hash p50 | Resim 6 p50 / p99 | Resim 8 p50 / p99 | Low-CA resim 6 p50 / p99 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| crystal_conduit | 2 | 0.38–0.45 / 0.62–0.91 | 0.043–0.045 | 0.14–0.20 | 2.4–2.9 / 3.4–5.2 | 3.2–3.8 / 4.5–6.8 | 2.2 / 3.8 |
| crystal_conduit | 6 | 0.52–0.55 / 0.79–1.19 | 0.057–0.060 | 0.18–0.19 | 3.1–3.2 / 4.4–6.0 | 4.0–4.5 / 5.7–8.5 | 2.4 / 4.0 |
| volcanic_forge | 2 | 0.37–0.39 / 0.61–0.85 | 0.042–0.046 | 0.14–0.15 | 2.3–2.5 / 3.3–4.8 | 3.0–3.3 / 4.5–6.5 | 2.0 / 3.2 |
| volcanic_forge | 6 | 0.59–0.67 / 0.89–1.15 | 0.066–0.077 | 0.18–0.19 | 3.7–4.1 / 4.5–6.3 | 4.9–5.5 / 6.0–8.2 | 2.4 / 3.5 |
| skyforge_aqueducts | 6 | 0.57 / 0.93 | 0.069 | 0.18 | 3.4 / 4.8 | 4.4 / 7.9 | (not run) |

Snapshot size is 637–660 KB.

What this settles:
- **Snapshotting is cheap and resimulation is the cost.** A `Sim::clone` is a plain memory copy: 43–77 µs on S. M
  and L have 2.25× and 4× the cells, so they should clone in about 0.1–0.3 ms. That is an estimate from the cell
  count; it was not measured, because the live budget keeps tick cost roughly flat across sizes. There is no need
  for snapshot rings, copy-on-write chunks or the serialised `Sim::snapshot`, which takes 1–4 ms
  ([live1-lab1.md](live1-lab1.md) §2.2).
  - A rollback needs one extra `Sim`: +0.6 MB on S and about +2.4 MB on L. GGRS calls this "sparse saving": keep
    only the last confirmed frame.
- **Shrinking the CA budget does not make resimulation cheap.** With the CA nearly off, a live tick still costs
  about 0.33–0.40 ms. Gas, bodies, effects, contact, the live machine and per-chunk bookkeeping dominate it.
  - Turn-Based scenes, profiled in [docs/perf/breakdown.md](../perf/breakdown.md), are 62–99 % CA. A busy Live tick
    is not.
  - So the Sim performance optimizer's CA gains alone will not make rollback viable. The non-CA third of a live
    tick has to shrink too. A profile build (`--features profile`) of a 6-seat live match is the next measurement.
- **Wasm and phones.**
  - Desktop wasm32 ran 1.3–2.1× native on live ticks ([live1-lab1.md](live1-lab1.md) §2.1). Use 1.5×.
  - The client lead owns [automated hardware timing](../playtest/coverage-map.md#measurement-owners).
    This doc assumes a mid-range phone is 3–5× slower than desktop wasm, which is about
    5–8× native. That is an **assumption**; the measurement plan in §7 replaces it.
- The advisor quoted a live tick of about 2.5 ms p50. That fits an in-browser number on a slower device better than
  the native 0.4–0.7 ms above. Both are used below as bounds.

## 3. What other games do

### 3.1 Rollback (GGPO lineage)

- **How it works.** When a remote input is missing, each client predicts it and runs ahead on local input. When
  the real input differs, it restores a saved state and resimulates to the present. This needs a fully
  deterministic simulation that can save, load and step without rendering ([GGPO](https://www.ggpo.net/)).
  - GGPO's guide asks for:
    - all game state in one blob, with RNG state inside and wall-clock time outside;
    - input delay set by the app and adjustable mid-match;
    - a "sync test" mode that rolls back every frame to catch nondeterminism.

    It notes that fighting-game players notice even one frame of delay, while slower genres hide 4–5
    ([developer guide](https://github.com/pond3r/ggpo/blob/master/doc/DeveloperGuide.md)).
- **Why prediction works in fighting games.** "Repeat the last input" is right most of the time. Infil puts human
  input changes at about 5 per second, so only about 8 % of frames carry new input
  ([Infil, netcode explained p4](https://words.infil.net/w02-netcode-p4.html)).
- **Cost at scale.** NetherRealm's Mortal Kombat X / Injustice 2 retrofit ran up to 7 resimulated frames in one
  16 ms frame, with 3 frames of input delay.
  - A naive port tripled frame time, from about 10 ms to about 30 ms.
  - Particles were simulated only on confirmed and rendered frames, not on every resimulated one.
  - "Recreatables" stopped sounds and particles from replaying after a rollback.

  Sources: [GDC Vault](https://gdcvault.com/play/1025471/8-Frames-in-16ms-Rollback), with figures from a secondary
  write-up ([Edgegap](https://edgegap.com/blog/game-backend-deep-dive-mortal-kombat-x-injustice-2-rollback)) and
  [Infil p5](https://words.infil.net/w02-netcode-p5.html), which reports about 8 person-years of work.
- **GGRS** (Rust): the default prediction window is 8 frames. Its "sparse saving" mode keeps only the last
  confirmed state, for games where saving is expensive relative to stepping
  ([GGRS](https://github.com/gschup/ggrs), [SessionBuilder docs](https://docs.rs/ggrs/latest/ggrs/struct.SessionBuilder.html)).
- **Large-state precedents all go partial**:
  - Photon Quantum predicts and resimulates only entities near the local player, and runs the rest on verified
    frames only ([prediction culling](https://doc.photonengine.com/quantum/v3/manual/prediction-culling)).
  - Unity Netcode for Entities predicts only what the player interacts with and interpolates the rest. At 300 ms it
    resimulates about 22 ticks a frame
    ([Unity prediction](https://docs.unity3d.com/Packages/com.unity.netcode@1.0/manual/prediction.html)).
- **2XKO** uses 3 frames of fixed delay and about 50 KB snapshots. With 4 players, client–server traffic is about a
  third of P2P. A late player's input is repeated after a grace period
  ([Riot](https://2xko.riotgames.com/en-us/news/dev/how-2xko-handles-online-play/)).

### 3.2 Client prediction with reconciliation

- **Gambetta.** Inputs carry sequence numbers, and the server acknowledges the last one it applied. The client
  rebuilds from the server state and replays its unacknowledged inputs. Irreversible outcomes such as death wait
  for the server ([prediction](https://www.gabrielgambetta.com/client-side-prediction-server-reconciliation.html)).
  Other entities are drawn about 100 ms in the past, between two real updates
  ([interpolation](https://www.gabrielgambetta.com/entity-interpolation.html)).
- **Overwatch** (Tim Ford, GDC 2017; via a secondary write-up).
  - It runs fixed command frames, and the client runs ahead of the server by about half the RTT plus a buffered
    frame.
  - Every packet resends all unacknowledged inputs.
  - When the server runs short of input, it tells the client to tick slightly faster until the buffer refills.
  - Only movement, weapons and the scripted-state systems are netcode-aware.

  Sources: [GDC Vault](https://gdcvault.com/play/1024001),
  [Edgegap summary](https://edgegap.com/blog/game-backend-deep-dive-overwatch-2016-netcode-architecture-rollback).
- **Smoothing corrections (Fiedler).** The simulation snaps to the corrected state immediately. The render keeps a
  visual error offset that decays each frame: by about 5 % per frame for small errors and 15 % for large ones. The
  player never sees a pop
  ([state synchronization](https://gafferongames.com/post/state_synchronization/)).
- **Photon Quantum.** The server only relays inputs and keeps the clock; it never simulates and never waits for the
  slowest client. An input that misses the tolerance window is replaced. Views read the predicted frame and
  interpolate corrections, and creating entities is gated on verified frames
  ([server role](https://doc.photonengine.com/quantum/v3/concepts-and-patterns/server-client-role),
  [mispredictions](https://doc.photonengine.com/quantum/current/concepts-and-patterns/mispredictions-and-entity-views)).
  **This is structurally the same sequencer Artificers already has.**

### 3.3 Delay-based lockstep done well

- **Factorio: the closest analogue.** It is deterministic lockstep with a huge world and no rollback.
  - It keeps a separate "latency state". Every tick that state is thrown away and rebuilt from the real game state,
    and the player's unconfirmed actions are replayed on top. The screen draws from it. The post calls this
    self-correcting, with no separate correction logic.
  - Predicted: walking, selection, opening GUIs, building and mining.
  - Not predicted: combat and most entity interaction, which are too hard. When another player's action conflicts,
    the predicted player snaps ([FFF #83](https://factorio.com/blog/post/fff-83)).
  - The later server rewrite gave every player their own server-tuned latency, and a lagging player no longer
    stalls the others ([FFF #147](https://factorio.com/blog/post/fff-147)).
  - The server delays a late player's actions rather than dropping them, and renegotiates each client's latency
    about every 5 s ([FFF #302](https://factorio.com/blog/post/fff-302)).
  - The same post records a bug worth learning from: a catch-up burst of about 400 queued actions, relayed to about
    200 clients, overloaded the server.
- **Age of Empires.** Turn length adapted to measured ping and to the slowest machine. It rose quickly and fell
  slowly. A steady 500 ms felt better than latency jumping between 80 and 500 ms
  ([1500 Archers](https://www.gamedeveloper.com/programming/1500-archers-on-a-28-8-network-programming-in-age-of-empires-and-beyond)).
  **Consistency beats a low average.**
- **GGPO time sync.** Each side averages frame advantage over 40 frames. The side that is ahead sleeps for half the
  gap, and gaps under 3 frames are ignored ([timesync.cpp](https://github.com/pond3r/ggpo/blob/master/src/lib/ggpo/timesync.cpp)).
- **Delay netcode that swings feels worst.** Mortal Kombat X's delay ranged from 5 to 20 frames and stayed inflated
  after spikes ([Infil p3](https://words.infil.net/w02-netcode-p3.html)). That is the same ratchet this game's
  client buffer has.

### 3.4 Falling-sand and destructible terrain

- **Noita Entangled Worlds** is not lockstep. The world is split into 128×128-pixel chunks; the host grants each
  chunk to the nearest peer, which streams per-tick deltas to listeners. Authority handoff is a multi-message
  protocol ([README](https://github.com/IntQuant/noita_entangled_worlds),
  [world.rs](https://github.com/IntQuant/noita_entangled_worlds/blob/master/noita_proxy/src/net/world.rs)). It gives
  up determinism for bandwidth locality, and that does not fit a hash-checked integer sim.
- **Noita Together** does not share worlds at all; players are "in different dimensions"
  ([README](https://github.com/Noita-Together/noita-together/blob/main/README.md)).
- **Terraria** (tModLoader wiki): world data changes only on the server, and the server owns NPCs. A player's own
  client owns its projectiles and its position, so the server relays them
  ([basic netcode](https://github.com/tModLoader/tModLoader/wiki/basic-netcode)).
- **DDNet / Teeworlds.** The server ticks at 50 Hz
  ([protocol.h](https://github.com/ddnet/ddnet/blob/master/src/engine/shared/protocol.h)).
  - The client predicts its own tee by default.
  - An optional "antiping" setting also predicts other players, weapons and grenades.
  - A small prediction margin (10 ms by default) absorbs ping jumps.

  Source: [DDNet settings](https://ddnet.org/settingscommands).
- **Spelunky 2.** Its developer called online play hard because of four players plus destructible terrain and
  liquids ([PC Gamer](https://pcgamer.com/spelunky-2-multiplayer-is-expected-to-arrive-in-early-december)).
- **Not found:** primary sources on Worms (Armageddon, W.M.D., Rumble), Soldat, Liero/OpenLieroX, Powder Toy or
  Sandspiel multiplayer.

**Pattern:** no shipped falling-sand or destructible-terrain game I found rolls back its terrain. Terrain is
authoritative and arrives late. What gets predicted is the player's own body and weapon feel. Factorio and
Terraria are the clearest cases.

### 3.5 Transport

- **TCP head-of-line blocking.** One lost segment holds back everything behind it for about an RTT or more.
  Fiedler's lockstep demo over TCP hitched every few seconds at 100 ms RTT and 1 % loss.
  - The fix is to send every unacknowledged input in every UDP packet. That is 2–15 inputs and about 15 bytes of
    overhead after delta encoding.
  - His demo stayed smooth at 2 s latency and 25 % loss.

  Sources: [UDP vs TCP](https://gafferongames.com/post/udp_vs_tcp/),
  [Deterministic Lockstep](https://gafferongames.com/post/deterministic_lockstep/).
  - `TCP_NODELAY` removes Nagle's delay but not the blocking.
- **WebRTC data channels.** `{ordered: false, maxRetransmits: 0}` gives unreliable, unordered delivery
  ([MDN createDataChannel](https://developer.mozilla.org/en-US/docs/Web/API/RTCPeerConnection/createDataChannel)).
  - Large messages can still block small ones in SCTP unless message interleaving is on
    ([Pion on SCTP interleaving](https://pion.ly/blog/sctp-interleaving)). Keep snapshot chunks on their own
    channel.
  - About 20 % of WebRTC sessions needed TURN in 2016 data ([webrtcHacks](https://webrtchacks.com/usage-stats/)).
    This repo has no TURN.
- **WebTransport.** MDN marks it "Baseline 2026", with datagrams and streams over HTTP/3
  ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/WebTransport_API)).
  - caniuse lists Chrome 97+, Firefox 114+ and Safari 26.4+ on macOS and iOS
    ([caniuse](https://caniuse.com/webtransport)).
  - Rust has `wtransport`.
- **Fly.io UDP** ([UDP and TCP docs](https://docs.fly.io/networking/udp-and-tcp)):
  - bind to `fly-global-services`;
  - **a dedicated IPv4 is required**;
  - ports are not rewritten;
  - **UDP is not load-balanced per flow**: one Machine per nearby region receives the packets;
  - path MTU must be discovered;
  - QUIC "may work", HTTP/3 on a UDP service is not expected to.

  A community thread reports a WebTransport server on Fly working with Chrome and Safari in April 2026
  ([community](https://community.fly.io/t/configuring-webtransport-server-via-a-gateway-setting-up-certs/27518));
  there is no staff confirmation. Fly lists 17 regions ([regions](https://docs.fly.io/reference/regions/)).
- **Server-side WebRTC in Rust.** `str0m` is a sans-IO WebRTC library under MIT OR Apache-2.0
  ([docs.rs](https://docs.rs/crate/str0m/latest)). Confirm the license and data-channel API at adoption time.

### 3.6 Felt-latency UX

- **Show your own action instantly, and keep it from playing twice.**
  - Source-engine weapons create their own effects on the client, and the server suppresses the copy for that
    player. A first-time-predicted flag stops re-prediction from replaying effects
    ([Valve weapon prediction](https://developer.valvesoftware.com/wiki/Weapon_Prediction), search snippet only;
    the site refuses fetches).
  - NetherRealm's Recreatables do the same for rollbacks.
- **Let long animations hide corrections.** A rolled-back remote move appears a few frames into its startup. That
  is hard to notice, and long animations mask it further ([Infil p4](https://words.infil.net/w02-netcode-p4.html)).
- **Predict cheap reversible things; confirm irreversible ones.** Gambetta waits for the server on death, and
  Factorio does not predict combat.

## 4. The operator's idea, evaluated

"Run slightly ahead, apply my own actions at once, and let a glitch show if something disagrees" is exactly
speculative execution. It comes in four sizes. The sim is deterministic and inputs are the only source of
divergence, so **the only things that can mispredict are the remote seats' unseen inputs**. Because of the aim fact
in §1, those are their movement buttons and casts.

**Symbols:**
- **R**, the prediction window in ticks: how far the displayed present is ahead of the newest confirmed tick.
  - With tick-stamped inputs (§5, P3), R ≈ (RTT + bundle wait + one tick of margin) / 16.7.
  - R is about 5 at 40 ms RTT, 7 at 80 ms, 9 at 120 ms and 11 at 150 ms. Cap it at 8–12.
- **N**, the number of seats.

### 4.1 Prerequisite for every variant: tick-stamped inputs

Today the sequencer decides which tick an input lands on, by queue position, so the client cannot know it. Repeat
holds and overflow drops make the queue's echo ambiguous. Every prediction variant needs either a tick stamp or a
per-seat acknowledgement (§5, P3).

### 4.2 Variant 3: cosmetic local prediction of your own Artificer (the cheapest)

This is Factorio's latency state, built for this game:
- Every time a bundle arrives, take the newest confirmed Artificer state.
- Replay the local seat's own unconfirmed inputs (R ticks) through **an actor-only movement step**: walking,
  hover, gravity and collision against the **confirmed** cell grid, read-only.
- Draw your own Artificer, aim line, charge glyph and dock cooldowns from that result. Draw everything else from
  the confirmed sim, as today.

How it fares:
- **Cost.** R steps of one actor, microseconds. Flat in N and in world activity.
  - A dedicated step is needed. Running `tick_multi` on a clone with the CA budget at its minimum still costs
    2.0–2.4 ms (§2), because a live tick's non-CA work is heavy.
  - The new API is additive and read-only, for example
    `Sim::predict_local(&self, seat, pending: &[TickInput]) -> PredictedArtificer`. It changes no state, so
    `SIM_VERSION` does not change (Fable to confirm).
- **Determinism.** No risk. The prediction never writes into the hashed sim, never feeds a hash, and is rebuilt
  from confirmed state every bundle. Like Factorio's, it corrects itself, and its errors cannot accumulate. It may
  even be approximate, for example skipping statuses.
- **What mismatches.** Anything outside your own inputs that affects you inside the window:
  - knockback or damage from a remote cast;
  - terrain changing under or around you (a crater, falling sand, a wall another player built);
  - the tide, statuses and down/respawn transitions.

  These are loud events: an explosion, a hit flash. Knockback itself is a large, fast motion, so the correction
  hides inside it (Infil's point about long animations).
  - **Rule:** never predict your own knockout, respawn or status changes. Confirm them, as Gambetta and Factorio
    do.
- **Glitch rate** (estimate):
  - Each remote seat's casts are split among N−1 targets, so the hits *you* take per second stay roughly flat in
    N: about 0.1–0.5 corrections/s from hits.
  - Terrain changes near you rise with N on a fixed-size map: roughly +0.05/s per seat on S.
  - At 2 / 4 / 8 / 16 seats that is about 0.2 / 0.3 / 0.5 / 0.8 corrections/s.
  - A correction is about knockback speed × R/60. At 200 px/s and R = 6 that is 20 px, smoothed out over
    100–150 ms.
- **Chaotic ticks.** Unaffected in cost. The glitch rate rises with blast density, but those glitches coincide
  with screen shake and flashes.
- **Remaining issue: dodging.** Your own body is in predicted time, but remote projectiles are drawn in confirmed
  time, R ticks old. A shot you dodged on screen can still hit you. Variant 2 fixes this.

### 4.3 Variant 4: correction smoothing

This applies to every variant. The simulation snaps; the render does not. On each rebuild, the difference between
the old and new predicted pose goes into a visual offset that decays each frame (Fiedler):
- about 10 %/frame for under 8 px;
- about 25 %/frame for over 32 px;
- blended in between.

Further rules:
- **Teleport-class changes skip the offset:** respawns, ring-outs, and errors over about 64 px.
- **The camera follows the smoothed pose**, so the view never pops.
- **The local player is never popped.** If the error exceeds the smoothing range, the offset decays over at most
  about 200 ms.
- **Effects play once.** Every cosmetic event raised by prediction (cast flash, sound, cooldown start) is keyed by
  (seat, input sequence). When the confirmed `Cast` event arrives with the same key, it is not played again.
- **Mispredicted effects fade.** A predicted cast the sim rejects (the client mispredicted a cooldown, or the caster
  was down) plays a 150 ms "fizzle". Rejections should be rare, because your own cooldowns are deterministic from
  confirmed state plus your own inputs.

### 4.4 Variant 2: partial rollback (actors in present time, CA in confirmed time)

Variant 3 handles only your own Artificer. Variant 2 extends it to actors in general:
- Run the actor-only step over **all bodies and all Artificers** for R ticks.
- Predict remote movement buttons as a repeat of the last ones, and predict no remote casts.
- Treat the cell grid as read-only at its confirmed tick.

What this gets right:
- Projectiles already in flight are fully deterministic, so remote projectiles are drawn in present time
  correctly. That fixes dodging consistency.
- Your own new projectiles appear at once.

What visibly mismatches:
- A **new remote cast** appears R ticks into its flight: 30 px at 300 px/s and R = 6. This is the fighting-game
  "startup skipped" effect; mask it with the cast flash.
- **A remote Artificer starts or stops moving**, and its predicted pose is corrected by a few pixels, smoothed.
- **A projectile hits terrain** in predicted time, but the crater (cell writes) lands R ticks later, in confirmed
  time. Draw a cosmetic impact flash at the predicted point. Valve's client-side effects work the same way.
- **Terrain changes inside the window are not seen by the prediction.** A projectile passes through a wall that was
  just built, then explodes back at the wall: the ghost vanishes and the real explosion appears behind it.
  - This is the worst-looking case. Its rate is proportional to building and terrain spells.

Cost and scaling:
- **Cost.** R × (bodies + Artificers + contact). Bodies are capped at 256, and in Live at `max(16, 256/N)` per
  seat. The estimate is 0.05–0.25 ms per predicted tick, so 0.3–1.5 ms native per bundle at R = 6 (about 0.5–2.3 ms
  in wasm). It rises with N up to the 256-body cap and then plateaus. This is not measured: it needs the actor-only
  step to exist.
- **Glitch rate.**
  - New remote casts: (N−1) × 0.5–1 per second, so about 0.5–1 / 1.5–3 / 3.5–7 / 7.5–15 per second at
    2 / 4 / 8 / 16 seats.
  - Remote movement changes: (N−1) × about 3–5 per second, each a few pixels and smoothed.

  At 16 seats this is a constant drizzle of small pops; most are off-camera on L maps.
- **Determinism.** As for Variant 3: it never touches the hashed sim.

### 4.5 Variant 1: full rollback

Mechanics:
- Keep the confirmed sim, advancing it on bundles, plus a predicted sim.
- On every bundle, clone the confirmed sim (sparse saving) and resimulate R full ticks with local inputs and
  repeat-last remote inputs.
- Draw everything from the predicted sim.

Per-bundle cost, which is paid on every bundle, mispredicted or not:

| R | Native S p50 / p99 (measured) | Desktop wasm (×1.5) p50 / p99 | Phone (×5–8 native, assumed) p50 |
| :---: | :---: | :---: | :---: |
| 6 | 2.3–4.1 / 3.3–6.3 ms | 3.5–6 / 5–9.5 ms | 12–33 ms |
| 8 | 3.0–5.5 / 4.5–8.5 ms | 4.5–8 / 7–13 ms | 15–44 ms |

How it fares:
- **CPU.** Bundles arrive at 30 Hz. Each second costs about 60 confirmed ticks + 30 × R + 30, so with R = 6
  it is about 270 ticks/s: **about 4.5× today's sim CPU**. With 60 Hz bundles (P2b) it is about 7×.
  - A frame in which a bundle lands spends 3–6 ms (desktop wasm) to 12–44 ms (phone) on the sim before rendering.
    That is feasible on a desktop on S/M; **it is not feasible on a phone at 60 fps.**
- **Scaling with seats.** Tick cost rose from about 0.38 to about 0.6 ms going from 2 to 6 seats, about
  +0.05 ms/seat. Extrapolating, which is not measured because `MAX_SEATS` is 6, 8 and 16 seats come to about 0.7
  and 1.1 ms. Native per-bundle cost at R = 6 is then about 2.4 / 3 / 4.2 / 6.6 ms at 2 / 4 / 8 / 16 seats.
- **Chaotic ticks.** p99 is 1.5–2× p50, so chaos produces the frame spikes.
- **Window and hash checks.**
  - Clamp R at 8–12 ticks. Beyond that, show remote actors in the past, which degrades to Variant 2 or 3.
  - Hashes are computed only on the confirmed sim, so the 120-tick `LiveHash` quorum does not change.
  - The predicted sim must never donate a snapshot or report a hash.
- **Memory.** One extra `Sim`: 0.6–2.5 MB. No ring is needed.
- **Glitches.**
  - Variant 2's rate, plus **terrain pops**: a remote cast that was not predicted rewrites the world inside the
    window when it is confirmed, with craters appearing and sand jumping.
  - The probability that a 30 Hz bundle carries at least one remote movement or cast change is
    1 − e^(−(N−1)·λ/30). With λ ≈ 5 changes/s per seat, that is about **15 % / 39 % / 69 % / 92 %** at
    2 / 4 / 8 / 16 seats.
  - So at 8+ seats essentially every bundle corrects something. Its value over Variant 2 is showing remote
    terrain effects R ticks earlier, at the price of terrain pops.
- **What would make it viable on phones.**
  - Clone plus 7 ticks must fit in about 8 ms of a 16.7 ms frame on the target phone. That means a p99 live tick
    of about 1.1 ms on the phone, or about 0.15–0.2 ms native: **4–6× faster than today's 0.9–1.2 ms native p99.**
  - CA work alone cannot get there. §2 shows about 0.35 ms per live tick outside the CA.
  - Speedups that would count from the optimizer:
    - non-CA live-tick work, meaning gas, bodies, effects, contact and chunk bookkeeping (a profile is needed to
      split it);
    - CA per-cell throughput at the 24,576 budget;
    - p99 tightening on chaotic ticks.
  - Snapshot speed does not matter; clone is already 2 % of the cost.
- **Possible opt-in.** "Instant mode" for 2–4 seat rooms, offered when every client reports a desktop-class tick
  budget. It is not a default.

### 4.6 Which to build first

**Variant 3 with Variant 4's smoothing, on top of tick-stamped inputs.** It is the only variant whose cost and
glitch rate stay flat in N, it cannot break hash parity, and it is what every large-world precedent ships: Factorio,
Terraria, DDNet and Photon's culling. Build the client's view layer as follows, so Variant 2 is an extension and not
a rewrite:
- your own Artificer drawn from prediction and the rest from confirmed state;
- an error offset per entity;
- effects keyed by (seat, input sequence).

## 5. Ranked options

The latency column gives the expected reduction in felt delay, assuming 40 ms RTT unless stated otherwise.

| # | Option | Felt-latency gain | Engineering cost / risk | Determinism, hash | Phone / wasm | Contract change |
| :---: | :--- | :--- | :--- | :--- | :--- | :--- |
| **P0** | **Drain the sequencer backlog.** Bound each seat's queue to its target depth. Collapse excess movement-only ticks, keeping every action with its aim and the charge/release edges. Never let a standing queue persist | **0–500 ms** on the seat that hiccupped (typically 100–300 ms) | Hours to a day; low risk. Builder has it | Sequencer-side only; the log is still canonical | None | Documented sequencer semantics; no wire change |
| **P1** | **`TCP_NODELAY` on relay sockets** (axum 0.8.9 leaves Nagle on; `crates/relay` never sets it). The browser side controls its own socket | 0–40 ms on bursty writes; possibly 0 behind Fly's proxy. Measure | Minutes; none | None | None | None |
| **P2a** | **A client jitter buffer that drains.** Target = p95 bundle inter-arrival jitter + 1 tick, re-estimated every few seconds. Above target, run 2 ticks on 1 frame in 8 (≈ 12 % faster, like Overwatch's slight speed-up), not 2 every frame | 17–50 ms on jittery links; and **consistency** (AoE, MKX) | 1–2 days; low | Client pacing only | Slightly fewer catch-up bursts | None |
| **P2b** | **`BUNDLE_TICKS` 2 → 1** (60 Hz bundles) | ~8 ms sequencer wait plus finer buffer granularity: **~10–17 ms** | Days; the relay sends 2× the messages (≤ 60 × N per room per second), and per-client egress rises by about 1–2 KB/s of headers | None | +1 small message per frame | `PROTO_VERSION` bump |
| **P3** | **Tick-stamped inputs plus a per-seat lead (time sync).** Details below the table | Confirmed delay ≈ RTT + 1–2 ticks + downlink buffer: **~10–20 ms better than P0–P2**. It removes queue semantics entirely and **enables P5/P6** | ~1 week; medium. A new lateness path in the sequencer must keep "never wait" | The sequencer still writes the canonical log; no sim change | None | `PROTO_VERSION` bump: `LiveInput` gains `first_tick`, plus a new timing message |
| **P4** | **Unreliable, redundant input transport.** Details below the table | On lossy links (Wi-Fi, mobile; 0.5–2 % loss), p95 improves by **50–200+ ms**. On clean wired links it is 0 | P2P: 2–3 days, low. Relay: 2–4 weeks, medium–high, plus infrastructure (a dedicated IPv4 means money; ports; one Machine per region receives UDP, so rooms need pinning or forwarding) | None | None | `PROTO_VERSION` bump; new endpoint; Fly config (Concierge) |
| **P5** | **Instant local cast feedback:** flash, sound, recoil and the dock cooldown starting at click, deduplicated against the confirmed `Cast`, with a fizzle on reject | Perceived cast start: **~90 ms → ≤ 17 ms** | 2–4 days, client only; low | None | Negligible | None |
| **P6** | **Local Artificer prediction (Variant 3) with smoothing (Variant 4)** | Own movement, hover and turning: **~90 ms → ≤ 17 ms** | 1.5–2.5 weeks: actor-only predict API (Fable), view layer, smoothing; medium | Never hashed | Microseconds; flat in N | Additive sim API, no `SIM_VERSION` change; needs P3 |
| **P7** | **Regional relays**: start a room in the Fly region that minimises the maximum RTT across its lobby | For a group far from sjc (Europe, Asia): **RTT 100–250 → 20–60 ms** | 1–2 weeks plus operations; medium (machines in more regions, scale-to-zero) | None | None | Room placement only; Concierge for regions |
| **P8** | **Partial rollback (Variant 2)** | Remote projectiles in present time (dodging is consistent); own projectiles instant | 3–5 weeks; medium–high | Never hashed | +0.5–2.3 ms per bundle in wasm; grows with N to the body cap | Additive sim API; needs P6 |
| **P9** | **Full rollback (Variant 1)**, opt-in, 2–4 seats, desktop | Remote players and terrain shown R ticks earlier | 4–8 weeks plus tuning; high (CPU, effect re-firing, terrain pops) | Never hashed, if the two sims are kept strictly apart | **Not viable on phones today**; desktop S/M only | Additive; needs P6 and P8 plus the 4–6× sim speedup |

**P3 in detail.**
- The client sends input for an explicit tick T and keeps its own clock a lead L ahead of the sequencer.
- The sequencer places each input at its stamped tick if the tick is still open. Otherwise:
  - movement-only ticks are dropped;
  - actions go to the next open tick.
- The sequencer reports per-seat "early/late by k ticks" every 0.5–1 s, as `ServerMsg::LiveTiming`. The client
  adjusts L toward 1 tick of slack. This follows GGPO and Overwatch, and Factorio's per-player latency.
- The same numbers drive a per-seat delay HUD.

**P4 in detail.**
- Inputs go on an unordered, no-retransmit channel. Every packet carries all unacknowledged inputs: typically
  2–8 ticks, about 3 bytes each after run-length encoding.
- Bundles go down with the last 2–3 bundles repeated. That is about 18 KB/s per client at 16 seats.
- Control messages and snapshots stay on a reliable channel.

**Ranking rationale.**
- **P0–P2a are free latency and fix the reported symptom.** Unbounded standing delay is the only defect here that
  costs hundreds of milliseconds, and AoE's and MKX's experience says swinging delay feels worse than steady delay.
- **P3 comes before any prediction,** because prediction must know which tick each input lands on (§4.1). It is
  also the "adaptive input delay" and the per-seat metrics the advisor asked for.
- **P5 and P6 are the only options that change the *feel* of your own character.** That is what "snappy" means to
  a player, and they cost nothing that grows with N.
- **P4 matters for the stability priority.** Under TCP, loss becomes stalls and the client buffer ratchets.
  - It goes after P5/P6 on the relay because of the infrastructure cost and Fly's UDP caveats.
  - On P2P it is cheap: flip `ordered`/`maxRetransmits` on a second negotiated channel. Do it early.
- **P7 is the biggest win for anyone far from sjc** and is independent of the rest. Rank it by where real players
  are, once telemetry shows that.
- **P8 and P9 grow in cost and glitches with N and with chaos.** Build them only if §6's targets are missed.

### 5.1 Scaling summary (N = 2 / 4 / 8 / 16)

| Option | Client CPU per frame | Relay cost | Visible glitch rate | Chaotic tick |
| :--- | :--- | :--- | :--- | :--- |
| P0–P3 | unchanged | O(N) per bundle; trivial | none (removes stalls) | unaffected |
| P4 | unchanged | about 2–3× bytes of tiny messages: ≈ 3 / 6 / 10 / 18 KB/s per client down | none | unaffected |
| P5 | ≈ 0 | none | about 0 (rejections only) | unaffected |
| P6 | µs, flat | none | ≈ 0.2 / 0.3 / 0.5 / 0.8 per second, flat-ish, masked by hits | glitch rate rises with blasts near you; cost flat |
| P8 | +0.5–2.3 ms per bundle (wasm), rising to the body cap | none | new-cast pops ≈ 0.5–1 / 1.5–3 / 3.5–7 / 7.5–15 per second, plus small movement corrections | terrain-built-in-window pops; cost rises with bodies |
| P9 | +3.5–6 / 4.5–7 / 6–9 / 10+ ms per bundle (desktop wasm, R = 6, p50) | none | P8's rate + terrain rewrites; ≥ 1 correction in 15 / 39 / 69 / 92 % of bundles | p99 1.5–2× p50 → frame spikes; phones miss frames |

## 6. "Snappy" targets

Two latencies matter and are measured separately:
- **Local felt delay:** from input to your own Artificer or cast visibly responding.
- **Confirmed delay:** from input to its authoritative world effect, which is also how late everyone else's actions
  appear to you.

| Seats | Local felt delay (p95) | Confirmed delay p50 / p95 at RTT r | Standing backlog (p99) | Visible corrections on your own Artificer | Frame rate |
| :---: | :---: | :---: | :---: | :---: | :---: |
| 2–4 | ≤ 1 frame (17 ms) over offline | ≤ r + 45 / r + 80 ms | ≤ 2 ticks | ≤ 1 per 4 s over 8 px | 60 desktop and phone (S/M) |
| 8 | ≤ 17 ms | ≤ r + 50 / r + 90 ms | ≤ 2 ticks | ≤ 1 per 3 s | 60 desktop, ≥ 50 phone |
| 16 | ≤ 17 ms | ≤ r + 60 / r + 100 ms | ≤ 2 ticks | ≤ 1 per 2 s | 60 desktop, ≥ 45 phone (L warned) |

The brief's example, "felt delay under 80 ms at 40 ms RTT", is met for local felt delay once P5/P6 land. For
confirmed delay at 40 ms RTT it needs P0–P3: 40 + 8 (sample) + ~8 (bundle wait at P2b) + ~17–25 (buffer) ≈
75–80 ms. A single number that is not met today: **with P0–P2 alone, confirmed delay at 40 ms RTT should fall from
≈ 90 ms (150–600 ms after a hiccup) to ≈ 75–85 ms, with no hiccup memory.**

**Frame rate (measured 2026-12-21, SIM 34).** A slow device used to add up to a whole frame: the client read and
sent input only once per rendered frame. Early input (`crates/client/src/early_input.rs`) sends key presses and arena
clicks from the browser's input events between frames, through the same bindings, gates and pending act, and the
same per-seat `SentControls` as the frame (changes and acts at once, held controls refreshed every 50 ms), with a
60 Hz timer so a slow device's refresh is not late. It stays within the room's 60 messages a second per connection:
a press, a release or a cast is one message. Click until the room's bundle reaches the other player, loopback relay,
no network delay (`cargo nextest run -p client -E 'test(input_delay_against_frame_rate)' --run-ignored only
--no-capture`):

| Host frame | Frame-only p50 / p95 | Early input p50 / p95 |
| :--- | :---: | :---: |
| 17 ms (60 fps) | 22 / 40 ms | 19 / 33 ms |
| 55 ms (18 fps) | 32 / 73 ms | 17 / 31 ms |
| 100 ms (10 fps) | 59 / 114 ms | 22 / 32 ms |
| 147 ms (7 fps) | 69 / 164 ms | 15 / 31 ms |

## 7. Measurement plan

Instrument first (P-M, about 2 days, client and relay only). Ship it with P0–P2 so every change has a before and an
after.

1. **Per-seat sequencer stats**, every second: queue depth p50/max, repeat-hold ticks, dropped ticks, and (after
   P3) late/early ticks. Expose them in a debug overlay and in the browser walk's JSON.
2. **Client stats:**
   - bundle inter-arrival histogram (jitter p50/p95/p99);
   - jitter-buffer depth over time;
   - starved frames;
   - catch-up bursts;
   - sim ms per frame (p50/p99);
   - RTT from a 1 Hz ping echo.
3. **Input-to-confirm latency per seat.** Stamp each local input with `performance.now()` and a sequence number,
   and record the time when the bundle containing it is first simulated. That is the "confirmed delay" of §6,
   measured directly. After P5/P6, also record the time to the first predicted render.
4. **Remote input change rate λ**, per seat per second under the sim mask (§1). It replaces this doc's estimate of
   about 5/s and sets P8/P9 glitch rates.
5. **Prediction corrections** (after P6): count, size in pixels, and cause (hit, terrain, status).
6. **Device tick cost.** The client lead owns scripted measurements of live tick p50/p99 and clone time
   on phone and desktop hardware, S/M/L, 2/6 seats, with `rustc --version`. The Live Trial builder
   owns the Android emulator comparison. Hardware data replaces the assumed phone multiplier.
7. **Network-condition matrix**, scripted and muted:
   - relay and P2P;
   - RTT 20 / 40 / 80 / 150 ms;
   - loss 0 / 1 / 3 %;
   - jitter ±10 / ±30 ms.

   Run each cell for 2, 4 and 6 seats; then 8/16 once seats-and-keys lands. Apply impairment with Linux
   `tc netem` on a local relay, which needs privileges, so ask the Concierge, or in an in-process lossy transport
   in `net::testkit`, which needs no privileges and is deterministic. Record confirmed delay p50/p95, starved
   frames and backlog against §6.
8. **Regression tests that come out of it:**
   - a headless sequencer test: a seat stalls for 300 ms and then bursts; assert that its queue returns to
     ≤ 2 ticks within 1 s;
   - a client pacing test: after a jitter spike, the buffer returns to target;
   - a P4 test: at 3 % loss, no input is lost and there is no stall over 2 bundles.

   Record them in `docs/playtest/coverage-map.md`.

## 8. Contract changes at a glance

| Option | `SIM_VERSION` | `PROTO_VERSION` | Spec owner sign-off |
| :--- | :--- | :--- | :--- |
| P0, P1, P2a, P5 | no | no (P0 changes sequencer semantics, so document it in live-and-wego-spec §2.1) | Fable for the P0 semantics |
| P2b, P3, P4 | no | yes | Fable (netcode), PM (contract types) |
| P6, P8 | no: additive, read-only predict API | no | Fable (sim API) |
| P7 | no | no | Concierge (regions), lead (cost) |
| P9 | no, if the predicted sim is strictly separate | no | Fable, lead |

## 9. Open questions for the lead

- Relay UDP (P4 on the relay) needs a dedicated IPv4, which costs money, and has Fly's per-region UDP routing
  caveat. WebTransport is Baseline 2026, but Safari needs 26.4 or later. That makes it a one-way door plus spend:
  lead and Concierge.
- Should P2P "host delays its own inputs by the median" (spec §2.1, not built) still be built? After P3 and P6,
  every seat predicts its own Artificer and the host's advantage shrinks to remote-view staleness. I suggest
  measuring after P3 before building it.
- Seat counts above 6 need `MAX_SEATS` raised (seats-and-keys spec). Every 8/16-seat number here is an
  extrapolation until then.

## 10. Decisions and measurements (2026-12-21)

**Measured, not modelled.** Real kernel TCP via `scripts/netem-live.sh` (netem in an unprivileged network
namespace, one relay, `artificers-cli live-probe`, 2 seats, 40 ms RTT, 3 × 100 s per row). Confirmed delay =
sample → echo of an id-tagged probe action in the seat's own log.

| loss | echo p50 / p95 / p99 (ms) | gaps > 100 ms per 10 s per seat |
| :--- | :--- | :--- |
| 0 | 57 / 72 / 73 | 0 |
| 0.5 % | 60–62 / 108–112 / 123–134 | 1.2–1.8 |
| 0.75 % | 64–65 / 114–116 / 124–126 | 1.6–2.3 |
| 1 % | 68 / 117–122 / 128–146 | 2.7–3.5 |
| 2.5 % | 91–94 / 137–141 / 183–190 | 5.7–7.6 |

The same rig again later that day, at both round trips, with the probe sending as the client now does (changes and
actions at once, held controls every 50 ms; 21 messages a second per seat). **The sender changed, so do not compare
the two tables like for like:** the probe behind the rows above sent every tick. One run of 60 s per row, 2 seats,
about 350 probes per row, 1-minute load at most 8.6:

| RTT | loss | echo p50 / p95 / p99 (ms) | gaps > 100 ms per 10 s per seat |
| :--- | :--- | :--- | :--- |
| 40 ms | 0 | 57 / 72 / 73 | 0 |
| 40 ms | 1 % | 58 / 77 / 124 | 3.4 |
| 40 ms | 2.5 % | 60 / 122 / 170 | 6.5 |
| 100 ms | 0 | 117 / 133 / 134 | 0 |
| 100 ms | 1 % | 119 / 194 / 260 | 2.7 |
| 100 ms | 2.5 % | 124 / 260 / 301 | 7.2 |

The p95s on the rows with loss are rough. A run just before it, discarded because the load reached 9.3, agreed on
every median to 1 ms, but its lossy p95s differed by up to 20 ms (97 against 77 at 40 ms and 1 %). These rows cover
the network and the relay, not own-movement prediction. Command: `scripts/netem-live.sh --matrix --secs 60`.

The relay deployed as v0.32.0 measured worse on the same rig: no `TCP_NODELAY`, so its 33 ms bundles arrived every
51 ms and the echo p50 was 91 ms at 0 % loss (57 ms after); with loss its input queue ratcheted (p99 352 ms at
0.75 %, 410–444 ms at 2.5 %). The fixes: the sequencer drains a standing backlog and cuts a post-stall burst back
at once (never dropping an action or a button edge), the client buffer drains back to what jitter needs, and the
relay sets `TCP_NODELAY`.

**Relay UDP or WebTransport: deferred** (advisor, operator rule 14: no human in the measurement loop). The relay
logs privacy-minimal per-match aggregates and an evaluator decides after 20 relay Live Trial matches with at
least 40 qualifying seat-matches (one seat in one match, at least 60 s of window):

- *Window:* tab-visible match time, excluding the first 5 s, reconnect and catch-up periods, bot seats and P2P.
- *Uplink stall event:* an arrival gap over 100 ms followed, within 50 ms, by messages carrying at least 80 % of
  the ticks the gap should have produced. A gap without that backlog burst is a `client_hitch`, counted apart.
- *Stall rate:* events per 10 s of window; implied loss ≈ stall rate / 600 (an upper bound). *RTT:* median ping.
- *T1:* at least 25 % of seat-matches stall 3 or more times per 10 s (the threshold follows the first table above).
  *T2:* at least 25 % of seat-matches have median RTT ≥ 100 ms (report their Fly edge region).
- Build relay UDP if T1 or T2 holds; otherwise defer and re-evaluate after the next 20 matches. Always report the
  seat-match p50 / p75 / p90 of stall rate, RTT and hitch rate. Context fields: edge region and seat count only.
- After tick-stamped inputs land, T1 becomes T1′: at least 25 % of seat-matches with uplink jitter (slack p50 −
  p5) over 35 ms.

**Live input had been spending the general message budget (found 2026-12-21).** The room's per-connection limit
(60 messages a second, burst 120) also counted `LiveInput`. Before SIM 34 a client sent one per seat it drove on
every frame with a tick, so a host at 60 fps driving its seat and two bots sent about 180 a second. In 60 s
in-process at the real defaults the room dropped 3,403 of 3,529 and 3,474 of 3,529 bot input messages (501 bot
actions) and 29 of the host's own (2 casts): bots that barely acted and the occasional cast that never happened.
SIM 34's client sends only changes and refreshes held controls every 166 ms (a1844d22), which brought a six-seat
host under the limit. The room now also gives each active seat a connection drives in live play (a Live Trial or
an open session) its own `LiveInput` bucket, `RoomConfig::live_rate` (120 a second, burst 240; operator,
2026-12-21), so a busy host, a player's quick presses and early input never compete with each other. Everything
else, including `LiveInput` the room refuses anyway (another phase, a bad or unowned seat, a malformed batch),
still spends the general bucket. Tests: `crates/proto/tests/live_input_rate.rs` (a minute at 60 Hz with bots,
refusal over the limit and isolation from other seats and the general bucket, the uncovered cases, a host change,
a relay handoff, and an open session across an epoch reset).

**A sparse sender makes its own TCP stalls (measured 2026-12-21).** The in-process link used to charge every loss
a fixed `max(2 RTT, 200 ms)`, whatever was sent next. `scripts/netem-sparse-tcp.sh` times the kernel instead (Linux
6.18, `tc netem`, 2.5 % loss, 24-byte messages up, 30 a second down, 40 connections for 50 s; about a minute):

| RTT | Sent every | Extra delay of late messages p50 / p90 / p99 | Interval + RTT |
| :--- | :--- | :---: | :---: |
| 40 ms | 166 ms | 205 / 207 / 462 ms | 206 ms |
| 40 ms | 50 ms | 40 / 91 / 304 ms | 90 ms |
| 100 ms | 166 ms | 100 / 267 / 433 ms | 266 ms |
| 100 ms | 50 ms | 54 / 150 / 250 ms | 150 ms |

A lost message waits for the acknowledgement of the *next* one, and messages behind it wait too. `Recovery::Tcp` in
the client's netem tests models this (`netem_tcp_stall_is_the_send_interval_plus_a_round_trip`); the older `Rto` and
`Fast` models are unchanged, though every netem session now starts losing messages only once play begins, so their
reruns differ slightly from earlier figures. It leaves out lost acknowledgements, tail-loss probes and
the congestion window. The consequence: sending held controls every 50 ms instead of 166 ms shortens the stall below
the room's 250 ms hold. Results: [live-trial.md](live-trial.md#held-controls-under-packet-loss).

### Privacy review of the relay link metrics (lead, 2026-12-21)

**Verdict: do not ship the draft (`feat/relay-metrics`, `d13bc151`) as written.** It leaves out names, room codes, books
and addresses, and it accepts only plain region codes. The gap is grouping. It prints one line per match with a row for
each player: edge region, time counted, delay, input count and longest pause. The host adds a timestamp to every log
line, so on a quiet server a row can be matched to a person who is known to have played then.
[AGENTS.md](../../AGENTS.md) rule 14 asks for anonymous aggregates.

Required before it ships:

1. Add finished seats to in-memory histograms and print one summary an hour. Never print per match or per seat.
2. Report a region only when it has at least 20 seat-matches in that summary. Fold the rest into `other`, and print
   nothing when the whole summary has fewer than 20.
3. Drop `match_ms` and `seats`. Report delay, spikes and input gaps as bucket counts.
4. Forget a connection's region when it disconnects. The draft keeps it until the room closes.
5. Test that no summary appears below the minimum and that the line has no per-match fields.
6. Tell players in plain words, in the README and the game's settings, what is counted.

Counts below the minimum carry over to the next hour and are lost on a restart. That is acceptable for this purpose.
**Collecting it at all is an operator decision,** because it changes what the server records about players.
