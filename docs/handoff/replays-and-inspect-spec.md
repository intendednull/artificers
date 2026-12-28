# Player replays, build inspection and the cast log: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) UX, copy and
caps. Status: **approved by the operator, nothing built.**

**Live Trial rules.** Format 3 adds `MatchConfig::live_rules`. Formats 1 and 2 still open, as standard Live Trials.

**SIM 34 update.** The file writer now emits ARRP format 2 for spell titles. The format 1 reader decodes the original unnamed seat layout wherever a book was embedded, including joins in bundles. The `arrp1.` text envelope still transports either file version. The turn viewer inspects historical turn matches and reports unsupported live recordings. See [the migration review](../playtest/known-issues.md#workshop-review-sim-34).

## 0. Decisions

| Decision | By |
| :--- | :--- |
| Replays are a core player feature: a local library, a viewer with scrubbing, sharing | operator |
| A replay plays only on the sim that recorded it. Now: exact-version playback, with the match summary, cast log and builds viewable forever. Once replays ship, sim changes are batched into releases. An archive of old client builds on a separate origin is deferred to 1.0 | lead |
| A replay file is its own type, `.artreplay` with magic `ARRP`, not a flag on the profile container | lead |
| Highlights are timestamp links first (`#r=<id>&t=<tick>`); desktop video clips are an optional second version; no trimmed replay snippets | lead |
| Any Artificer's build can be inspected in a match, and saved with a "Saved from <name>" credit | operator, Neon |
| Per-cast numbers on sim events ride the Lives track (`SIM_VERSION` 14) | PM |
| Library caps: the last 5 matches automatically, plus starred replays up to 100 or 64 MiB | Neon |

Nothing here changes the sim beyond the cast numbers of `docs/handoff/lives-spec.md` §2, and
nothing adds to the profile format beyond `Provenance::Player` (profiles-spec §2.2).

## 1. Build inspection

- **No netcode.** Every client already holds every seat's spellbook (`MatchStart`) and skin blob,
  and cooldowns are in the sim view. `panel.hud.inspect` reads those.
- **Save Spellbook / Save Artificer** (`btn.inspect.save_book`, `btn.inspect.save_skin`): the
  client builds a one-item share bundle from the bytes it holds and calls `import_bundle`
  (profiles-spec §10.1). The ordinary validators run again; there is one code path and no trusted
  shortcut. The item gets `Provenance::Player { name }` with that seat's display name.

## 2. Cast log

- Each line keeps its caster, slot, tick, round, damage, chain count and knockouts. The recorder
  uses damage events attributed to the pending caster’s seat. A new cast or turn closes the entry.
  The events carry no cast ID, so overlapping effects in Live cannot always be assigned to a
  particular spell. The log does not assign ownerless damage by the scorecard’s indirect rules.
- The UI records how much of that damage struck the casting Artificer. A mixed hit shows that
  amount separately from damage to others. Older summaries without victim data keep their total.
- Both amounts are split into direct and indirect by cause, with the scorecard’s own function
  (`play::direct_hit`). An entry without that breakdown shows its total as “24 dmg”.
- **Bounded:** 4 096 lines (about 64 bytes each). When full, the oldest ordinary lines are
  dropped and highlights are always kept. A highlight is a knockout, an Ultimate cast or a chain
  of 3 or more.
- It lives in the `ui` model, survives into Post-Match (`panel.post.cast_log`) and is cleared
  when the next match starts. Filters `All | Highlights | Me` (Neon).

## 3. Input safety in a match

These hold in every mode and are tested in the headless model:

- The hover card never captures the pointer; clicks pass through to aim and cast.
- The cast-log drawer and a pinned card are non-modal. They take clicks only inside their own
  rectangle and never take keyboard focus.
- Their toggle keys are bindings that cannot collide with a match action
  (`docs/handoff/seats-and-keys-spec.md` §2).
- Test: with the log open and a card pinned in a Live Trial match, a held move and a cast still
  reach the sim.

## 4. Replay data

A replay is today's `proto::Replay`: the sim id, `MatchStart`, the blobs it references, the
canonical log and the state hashes. The log is an enum from the start (Turn-Based entries now;
`Bundle` for Live Trial and `Round` for Simultaneous later).

**File and link form:**

| Offset | Size | Field |
| :--- | :--- | :--- |
| 0 | 4 | magic `ARRP` |
| 4 | 2 | `format: u16` = 1 |
| 6 | 2 | `flags: u16` = 0 |
| 8 | 4 | `body_len: u32` |
| 12 | `body_len` | `postcard(ReplayFile)` |
| end | 8 | `xxh3_64` of every byte before it |

```rust
pub struct ReplayFile {
    pub sim_version: u32,
    pub content_hash: u64,
    pub summary: ReplaySummary,   // advisory display data, §6
    pub replay: Replay,
}
```

- The map is embedded, also one that ships with the game (0.7 to 11 KB), because a shipped map can change within one `sim_id`. Replays from before
  2026-12-26 name a shipped map only by its hash; `content::builtin::former_levels` brings back the versions they were recorded on.
- A replay holds every player's display name, spellbook and skin. They were public in the match;
  the share dialog says so. It must hold no seat token and no network data.
- Size: the log is run-length encoded already. The golden replays are 130–145 KB as JSON; the
  binary form is not measured and is expected to be a few tens of KB plus the map.

## 5. Untrusted validation

One function in `content`, used on import, on opening a link and by the relay on upload:

1. Total size at most 4 MiB; magic, format, `flags == 0`, length, checksum.
2. Bounded `postcard` decode with no trailing bytes.
3. Every embedded blob through its `content` validator (map at most 1 MiB with bounded inflate,
   skins, spellbooks).
4. **The match configuration through the same range checks the lobby applies.** Phase lengths and
   caps come from the file; an unlimited or enormous value would otherwise make playback run
   without end.
5. At most 432 000 ticks (two hours) and a capped number of log entries; seats within the room
   ceiling.
6. The summary within its caps (§6).

The relay cannot check that a replay plays, because it never simulates. A well-formed fake fails
its hash check in the viewer and is reported as not matching, which is harmless. A mutation fuzz
of the same kind as the profile's (profiles-spec §3) covers this decoder.

## 6. Moment index and summary

- The **moment index** (knockouts, Ultimate casts, chains of 3 or more, match end, each with a
  tick) is derived: the viewer's indexing pass rebuilds it from the sim's events, so it cannot
  disagree with playback. The scrubber and the cast log share it; a jump lands 120 ticks before
  the moment (Neon).
- `ReplaySummary` is a stored copy of the result, the cast-log highlights and the moments, at
  most 64 KiB and 512 moments. It is **advisory**: shown, never fed to the sim, and replaced by
  the recomputed index whenever the replay is playable. It exists so that a replay whose sim
  version no longer matches can still show its summary, cast log and builds.

## 7. Viewer

- **Forward:** the viewer drives a `Sim` from the log with the live reading rule. Speeds
  0.25× / 0.5× / 1× / 2× / 4× are ticks per frame.
- **Backward and jumps: in-memory keyframes.** A keyframe is a clone of the sim, essentially the
  cell grid: 0.6 MB (S), 1.3 MB (M), 2.4 MB (L). A seek restores the nearest keyframe before the
  target and simulates forward.
- **The interval follows a RAM budget** (48 MB desktop, 16 MB phone; never shorter than 300
  ticks). For a 10-minute match (36 000 ticks):

| Map, device | Keyframes | Interval | Worst seek |
| :--- | :--- | :--- | :--- |
| S, desktop | 80 | 7.5 s | 450 ticks |
| L, desktop | 20 | 30 s | 1 800 ticks |
| S, phone | 26 | 23 s | 1 400 ticks |
| L, phone | 6 | 100 s | 6 000 ticks |

- **Indexing pass on open:** the whole replay is fast-forwarded once, a few milliseconds per
  frame, to build keyframes and the moment index and to check the stored hashes. Playback can
  start at once; the scrub bar fills as indexing advances.
- During a seek, sounds and effects are suppressed and the world texture is uploaded once at the
  end. Director, Follow and Free Cam are client camera modes. Build inspection works in the
  viewer as in a match.

## 8. Library

- **Device-local and outside the profile:** an object store `replays` in the IndexedDB database
  `artificers`. Replays are not creations; keeping them out preserves the 4 MiB profile cap.
  There is no cloud sync of the library.
- Each client records its own copy at match end, in relay, P2P and local matches alike.
- **Caps (Neon):** a ring of the last 5 matches, plus starred replays up to 100 or 64 MiB,
  whichever comes first. When full: "Replay library full (64 MiB / 100 saved) — unstar an older
  replay to save a new one."

## 9. Sharing

- **Never inline:** a replay does not fit the 2 000-character `#share=` link.
- **Short link:** `https://<origin>/#r=<id>&t=<tick>`. Same id scheme, storage, limits, expiry and
  security review as `#s=` (profiles-spec §10.3); `POST /api/share` accepts a replay container
  beside a bundle and applies §5. The `t` stays in the fragment.
- **File:** `.artreplay`, through the share sheet or a download.

## 10. Sim version

A replay is tied to `sim_id` (sim version and content hash).

- **Now:** every replay carries its version. A match plays; a mismatch opens
  `modal.replay_incompatible` with the summary, cast log and builds. Copy (Neon):
  - library footer: "Replays play until the next game update. Match summaries, cast logs, and
    builds stay viewable forever."
  - modal: "This replay was recorded on an earlier version (Sim v12; current is v14) and can't
    play back live. You can still view its Match Summary, Cast Log, and save any Spellbooks or
    Artificers used."
- **Once replays ship:** sim changes are batched into releases, so `SIM_VERSION` moves about once
  per release. The known sim-shape work lands first: 5+2, lives and cast numbers, uncapped seats,
  and the Live Trial and Simultaneous machines where possible.
- **At or after 1.0, if wanted:** archive the whole client build for each released sim version as
  static files and send an old link to its build. It must be served from a **different origin**:
  an old build on the game's origin could reach the player's stored profile, and old code cannot
  be fixed. Not specified further here.
- **Rejected:** a stable interface for driving old sims from the current client. The client links
  the sim statically; the archive gives the same result more simply.

## 11. Video

- **First version:** timestamp links only.
- **Second version, optional, desktop:** `canvas.captureStream()` with `MediaRecorder`, the
  game's WebAudio routed into the stream. It records in real time and formats differ by browser.
  Unverified on Safari.
- **Not built:** trimmed snippets. A replay must start at tick 0 unless it carries a full sim
  snapshot, and loading a stranger's snapshot is a large new untrusted-input surface in the sim.

## 12. Units

| Unit | Content | Rough size |
| :--- | :--- | :--- |
| **Inspect-1** | inspect card, cast log (model, HUD, Post-Match), save hooks, §3 tests | 1 week |
| **Replay-1** | record to the library ring, viewer, indexing pass, keyframe seek, moment index, version fallback | 2 weeks |
| **Replay-2** | `.artreplay` export and import, §5 validation, fuzz | 1 week |
| **Replay-3** | short links through `/api/share`, with `Share-3` and its review | 3 days |
| **Replay-4** | desktop video clips | 1 week, optional |

Placement: `Inspect-1` after `Lives-1` (cast numbers) and `SB-3`. `Replay-1` after `Prof-1` (the
IndexedDB adapter), `Lives`, `Seats-1` and `SB-5` (artificer-spec §14), so the first saved
replays are not wiped by sim changes already planned.

## 13. Unverified

- Seek and indexing times on phones; the binary replay size; `MediaRecorder` on Safari.
- All sizes are rough estimates.
