# Layered battle music: design

Date: 2026-12-21. Status: approved by the operator.

## 1. Purpose

The battle music must follow the state of the match. One track has three layers that play in
synchronization. The game changes the volume of each layer. The first layered track is
Whispering Lake Canopy (`BAT_01`), an original Artificers composition.

## 2. Terms

- **Layer:** one audio file of a layered track. The roles are `calm`, `active` and `critical`.
- **Layer set:** the three layers of one track.
- **Intensity:** the state that selects the layers. The values are `Calm`, `Active` and `Critical`.

## 3. Intensity rules

Apply the first rule that matches.

| Order | Condition | Intensity |
| :-: | :--- | :--- |
| 1 | Sudden death started | `Critical` |
| 2 | The client replays missed ticks after a reconnection | Keep the last value |
| 3 | A living Artificer of the local seat has 25% health or less | `Critical` |
| 4 | The match is a Live Trial | `Active` |
| 5 | It is the turn of the local player | `Active` |
| 6 | All other conditions | `Calm` |

- Rule 3 applies in all modes and in all turns. It uses the formula of the red health bar:
  `hp > 0 && hp * 4 <= max_hp`.
- In Squad mode, a seat can own two Artificers. One Artificer with low health is sufficient.
- An Artificer with zero health does not start rule 3.
- Rule 1 applies to all players and to spectators.
- With a shared keyboard, `hud_seat()` selects the local player. The music follows that seat.
- An eliminated player or a spectator gets `Calm` in turn-based play and `Active` in a Live Trial.
- The replay viewer uses `Active`, and `Critical` during sudden death.
- A new match starts from the rules above. It does not keep the value of the previous match.

## 4. Layer volumes

| Intensity | `additive` mode: calm, active, critical | `exclusive` mode: calm, active, critical |
| :--- | :-: | :-: |
| `Calm` | 1, 0, 0 | 1, 0, 0 |
| `Active` | 1, 1, 0 | 0, 1, 0 |
| `Critical` | 1, 1, 1 | 0, 0, 1 |

- `additive` mode adds layers. `BAT_01` uses this mode.
- `exclusive` mode changes between full mixes. The files must have equal lengths.
- A volume increase takes 1.5 s. A volume decrease takes 2.5 s. In `exclusive` mode, the two
  changes take 1.5 s, so that the total level stays constant.
- A change that starts during a different change continues from the current volume.
- `Calm` also sends the track through a low-pass filter at 1270 Hz, which muffles it. The filter opens in
  1.5 s for `Active` and `Critical`, and closes in 2.5 s. All players in `Calm` hear it, also spectators.
- These times are start values. The operator adjusts them by ear.

## 5. Components

### 5.1 Audio assets (`web/music/`)

- Encode the three WAV files to Ogg Opus: 48 kHz, stereo, 144 kb/s VBR, libopus.
- Apply the same static gain of +1.1 dB to each file. This keeps the balance of the composer.
  The calm and active layers together then have a loudness of -18 LUFS.
- Do not change the length. Each decoded file must have 4,937,143 frames.
- Put a content hash in each file name, as the lobby track does.
- Keep the three ACE `match` tracks and the two ACE `sudden_death` tracks as reserve tracks (section 5.2).
- Keep the two ACE `exploration` tracks. Practice mode uses them.

### 5.2 Manifest (`web/music/manifest.json`)

A layered track has `layer_mode` and `layers` as alternatives to `audio`:

```json
{
  "clip_id": "BAT_01_Whispering_Lake_Canopy",
  "label": "Whispering Lake Canopy",
  "source": "Original Artificers score",
  "duration_s": 102.857146,
  "lufs": -18.00,
  "saved": true,
  "loop": true,
  "layer_mode": "additive",
  "layers": [
    { "role": "calm", "audio": "<file>.opus" },
    { "role": "active", "audio": "<file>.opus" },
    { "role": "critical", "audio": "<file>.opus" }
  ]
}
```

Tracks with one `audio` file do not change.

The `match` slot contains only the layered track, and it is the default for all maps. The three ACE battle
tracks move to the slot `match_reserve`. The slot `sudden_death` gets the name
`sudden_death_reserve`. The game does not select a reserve slot, so players do not download these
tracks. The license audit continues to include them.
The manifest address changes from `?score=2` to `?score=3`, so that no browser uses an old copy.

The object `match_by_map` gives a map its own battle music. The key is the id of a built-in map. The
value is one `clip_id` or a list, from any slot. All other maps use the `match` slot. `BAT_01` has an
entry for its intended map, `sunken_orchard`. `Cue::MatchStarted` contains the map id, and the director
sends `AudioCommand::MusicMap` before the music command. `docs/music-guide.md` tells how to add music.

If a map has more than one battle track, each new match gets the next track of the shuffled list. The
track does not change during the match if it loops.

### 5.3 Intensity selection (`crates/client/src/ui_view/mod.rs`)

A pure function calculates the intensity from the HUD facts. It is adjacent to `screen_music`.
It gets rule 1 from `play::sudden_death_active()`, which reads the state of the match. An event is not
sufficient, because the director ignores events while a menu is open.
`audio_out` sends `Cue::MusicIntensity` when the value changes.
The simulation does not change, so `SIM_VERSION` and `PROTO_VERSION` do not change.

### 5.4 Audio director (`crates/audio`)

- Add `MusicIntensity`, `Cue::MusicIntensity` and `AudioCommand::MusicIntensity`.
- The director sends `Critical` while its music state is `SuddenDeath`. This rule covers replays.
- The director sends a command only when the effective intensity changes.
- The native synthesizer ignores the new command.

### 5.5 Browser playback (`crates/client/src/audio.js`)

- A deck holds one or more sources. Each source has its own gain node. All layer gains connect to
  one low-pass filter, and the filter connects to the deck gain.
- All sources of a deck start at the same audio clock time. They use the same loop end.
- `SuddenDeath` uses the `match` slot. Thus the music does not start again at sudden death.
- A deck starts at the current intensity, with no layer fade.
- The previous track plays until the browser decodes all layers.
- The cache counts a layer set as one track and adds the bytes of all its layers.
- `window.__artificers_audio` also gives `musicIntensity` and the target volume of each layer.

## 6. Memory

One decoded layer uses approximately 39.5 MB. The layer set uses approximately 118 MB. The download
is approximately 5.6 MB. The cache limit is 128 MiB on phones and 192 MiB on other devices. These
limits do not change. On phones, the cache removes other tracks when a match starts. If phones have
memory problems, a later change can use mono layers.

## 7. Errors

If one layer does not load or decode, the full layer set fails. The game then uses the procedural
score, as it does now for a track that fails. A partial layer set never plays.

## 8. Tests

- **Rust, client:** one test for each intensity rule. Include Squad mode, a shared keyboard, a
  spectator, zero health, the 25% limit, and a reconnection.
- **Rust, director:** sudden death overrides the cue, equal values send no second command, and a
  new match clears the override.
- **Node (`scripts/test-audio-cache.mjs`):** equal start times and loop ends, the two volume tables,
  an interrupted fade, no restart at sudden death, one failed layer, and the cache limits.
- **Assets:** a script decodes each layer and checks the frame count and the alignment with the WAV
  source. The frame count check reads the Ogg headers, so it also runs in CI.
- **UI walk:** the match slot plays the layered track, and the intensity changes with the turn.
- **Manual:** the operator listens to the fades and the loop point. A phone check covers memory.

The current tests expect several `match` tracks and a `sudden_death` slot. Change these tests to
agree with this design. Keep the playlist rotation test on the `exploration` slot.

## 9. Related changes

- `scripts/license-audit.sh`: read the file names in `layers`. Generate `THIRD_PARTY_NOTICES.md` again.
- `web/music/CREDITS.md`: add the three files and give the new slot names of the reserve tracks.
- `docs/ui-and-audio-spec.md` section 2.4: describe the layers and the sudden death rule.

## 10. Not in this change

- Other effects on the music when it is not the turn of the player.
- Layered music in the native build. It has no recorded music now.
- Changes to the practice, menu, lobby, workshop, victory and defeat music.
