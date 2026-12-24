# Music guide

How the Artificers soundtrack works, and how to add or change music. This is for composers, contributors and coding agents.

Most changes touch only two files, and you don't need to write code to add a song or give a map its own music:

- **`web/music/manifest.json`** (the "manifest") says what plays where.
- **`web/music/CREDITS.md`** says where each track came from.

> Only the web version plays these recorded tracks. The native desktop build uses a built-in synth score instead.

## Find your task

| I want to... | Go to |
| :--- | :--- |
| Export music from my audio software | [What the files need](#what-the-files-need) |
| Add a battle track that changes with the match | [Add a layered battle track](#add-a-layered-battle-track) |
| Add a track that is a single file | [Add a track with one file](#add-a-track-with-one-file) |
| Give a map its own battle music | [Give a map its own battle music](#give-a-map-its-own-battle-music) |
| Swap in a new version of a track | [Replace a track](#replace-a-track) |
| Change how muffled or fast the battle music is | [Tune the fades and muffling](#tune-the-fades-and-muffling) |
| Find out why something isn't playing | [See what's playing](#see-whats-playing) |

## How the soundtrack is organized

- A **track** is one song in the manifest. Its **`clip_id`** is the name you use to refer to it.
- A **slot** is a named list of tracks in the manifest, one for each part of the game.
- A **layered track** is a battle track made of three audio files, its **layers**, that play together. Their roles are `calm`, `active` and `critical`.

### Slots

| Slot | Plays |
| :--- | :--- |
| `menu` | In the Lab |
| `lobby` | While setting up a room or waiting for players |
| `crafting` | In the editors |
| `match` | In battle, on maps without their own music |
| `exploration` | In Practice (Practice doesn't use battle music) |
| `victory`, `defeat` | Once, on the results screen |
| `match_reserve`, `sudden_death_reserve`, `exploration_reserve` | Never by themselves. Storage for tracks you want to keep or use on specific maps |

Two optional fields work on any track: `"volume": 0.6` turns it down, and `"one_shot": true` plays it once.

### More than one track

When a slot or a map's list has several tracks, the game shuffles them, with `"saved": true` tracks first. It doesn't follow the order you wrote them in.

- **Tracks that don't loop** take turns: when one ends, the next one starts.
- **Tracks with `"loop": true`** never end, so one plays until the player leaves that part of the game.
- **A loop ends at `duration_s` in every browser.** Until December 2026, Chrome and Edge jumped back 6.5 ms early when that was also the end of the file.
- **Battle music changes with every match**, looping or not. Each match gets the next track in the shuffle, so every track is heard before any repeats, and never twice in a row. A looping track stays for the whole match, sudden death included.
- **Other slots** may reuse the track they played last, if it's still in memory.

## How battle music reacts

A layered track is three recordings playing at once, in lockstep. The game only ever changes how loud each one is, and how muffled the track sounds. The **intensity** (calm, active or critical) decides both.

| Intensity | When | You hear (with `additive` layers) |
| :--- | :--- | :--- |
| **Calm** | Turn-based, and it isn't your turn | Calm layer, muffled |
| **Active** | Your turn, or any real-time match | Calm + active |
| **Critical** | You're at 25% health or less, or sudden death has started | All three |

- **Low health** counts on every turn, not only yours. In Squad mode, low health on just one of your two Artificers is enough.
- **Sudden death** is critical for everyone, spectators included. The song carries on without restarting.
- **Shared keyboard:** the music follows whichever local player is up.
- **Spectators and knocked-out players** hear calm in turn-based matches and active in real-time ones (until sudden death).
- **Replays** play active, or critical once sudden death starts.
- **Reconnecting:** the music holds its last intensity while the game catches up.

### Additive or exclusive layers

The `layer_mode` field decides how the three files combine:

| `layer_mode` | What each file holds | What the game does |
| :--- | :--- | :--- |
| `additive` | Only its own instruments | Stacks the layers. Whispering Lake Canopy uses this |
| `exclusive` | A complete mix | Crossfades between the files, so you hear one at a time |

To switch a song from one mode to the other, export the matching files and change that one word.

## What the files need

- **Identical length, to the sample.** Export all three layers from the same start and end points. Even a small difference makes them drift apart as they loop.
- **A clean loop.** The end has to run straight into the beginning, with reverb tails wrapped around to the start.
- **No effects shared between layers.** If the active layer's reverb is baked into the calm file, you'll hear it when the active layer is off.
- **48 kHz stereo WAV**, 24-bit if you can.
- **Headroom.** In additive mode all three play together, so check that the full stack doesn't clip.
- **Loudness around -18 LUFS.** For a layered track, aim for that with calm and active together.
- **A sensible length.** Browsers unpack music into memory: roughly 23 MB per minute for each stereo file. Three layers of 1:43 take about 118 MB, which is close to the 134 MB the game allows itself for music on phones. For anything longer, test on a phone first.

## Add a layered battle track

### 1. Export three WAVs

Export calm, active and critical from the same session. See [what the files need](#what-the-files-need).

### 2. Convert them to Opus

The game unpacks Opus files a few seconds at a time while they play, which saves phones about 100 MB in a battle. Other formats still work, but are unpacked whole.

Set `SCORE` to the folder with your WAVs, change the track name, and run this from the repository root. It needs a Bash shell and `ffmpeg`.

```bash
SCORE=path/to/your/wavs
GAIN=1.1dB
for layer in L1_Mellow L2_Active_Add L3_Desperate_Add; do
  name="BAT_02_Your_New_Track_$layer"
  ffmpeg -i "$SCORE/$name.wav" -af volume=$GAIN -map_metadata -1 \
    -c:a libopus -b:a 144k -vbr on "$name.opus"
  hash=$(sha256sum "$name.opus" | cut -c1-10)
  mv "$name.opus" "web/music/$name-$hash.opus"
done
```

- **Use the same gain on all three**, or you'll change your own mix. The `1.1dB` above is what Whispering Lake Canopy used; pick the gain your track needs.
- **Keep the hash in the file name.** Browsers keep music files for a year, so a changed file needs a new name.

### 3. Add the track to the manifest

Choose a slot:

- **`match`** makes it one of the default battle tracks. With several, the game [changes track every match](#more-than-one-track).
- **`match_reserve`** is for a track that is only for certain maps. The slot never plays by itself, so also [point a map to the track](#give-a-map-its-own-battle-music).

Then add an entry like this to that slot, using the file names from step 2:

```json
{
  "clip_id": "BAT_02_Your_New_Track",
  "label": "Your New Track",
  "source": "Original Artificers score",
  "duration_s": 102.857146,
  "lufs": -18.00,
  "saved": true,
  "loop": true,
  "layer_mode": "additive",
  "layers": [
    { "role": "calm", "audio": "BAT_02_Your_New_Track_L1_Mellow-<hash>.opus" },
    { "role": "active", "audio": "BAT_02_Your_New_Track_L2_Active_Add-<hash>.opus" },
    { "role": "critical", "audio": "BAT_02_Your_New_Track_L3_Desperate_Add-<hash>.opus" }
  ]
}
```

**Set `duration_s` to your own track's length.** It's where the loop jumps back to the start, so leaving the example's value in place would cut your track short or put the loop point in the wrong spot. For an exact value, divide the number of samples by the sample rate: 4,937,143 ÷ 48,000 = 102.857146.

`saved` marks a favorite. When a slot or list has several tracks, the ones with `"saved": true` get picked first.

### 4. Credit it

Add the track to `web/music/CREDITS.md`, naming every file.

### 5. Run the checks

See [Checks](#checks).

## Add a track with one file

Follow the [layered steps](#add-a-layered-battle-track) with one WAV. A single-file battle track is fine, it just won't change with the match.

To convert the file:

```bash
SCORE=path/to/your/wavs
GAIN=1.1dB
name="BAT_02_Your_New_Track"
ffmpeg -i "$SCORE/$name.wav" -af volume=$GAIN -map_metadata -1 \
  -c:a libopus -b:a 144k -vbr on "$name.opus"
hash=$(sha256sum "$name.opus" | cut -c1-10)
mv "$name.opus" "web/music/$name-$hash.opus"
```

In the manifest entry, use `"audio": "file.opus"` in place of `layer_mode` and `layers`.

## Give a map its own battle music

Add a line to `match_by_map` in `web/music/manifest.json`. The left side is the map's id, the right side is the track's `clip_id`:

```json
"match_by_map": {
  "sunken_orchard": "BAT_01_Whispering_Lake_Canopy",
  "cinder_rail": "BAT_02_Your_New_Track"
}
```

Then run the [checks](#checks).

- **Maps without a line use the default**, which is whatever is in the `match` slot.
- **The track can come from any slot**, including the reserve slots. To bring back one of the older battle songs on one map, just use its `clip_id`.
- **You can give a list**, such as `["song_a", "song_b"]`. See [more than one track](#more-than-one-track) for how the game picks.
- **Maps that players make use the default.** So does an edited copy of a built-in map.
- **A misspelled track id falls back to the default** in the game, but `scripts/test-audio-cache.mjs` fails on it, so you'll catch it before it ships.

### Map ids

The map ids are the file names in `content/levels/`:

| | | |
| :--- | :--- | :--- |
| `acid_catacombs` | `alchemists_cistern` | `belltower_foundry` |
| `cinder_rail` | `crystal_conduit` | `drowned_apothecary` |
| `frozen_reliquary` | `gallows_bridges` | `helix_laboratory` |
| `mossfall_vale` | `obsidian_spire` | `powder_mill` |
| `skyforge_aqueducts` | `sunken_orchard` | `volcanic_forge` |

## Replace a track

1. Convert the new version, which gives it a new hash.
2. Update the file name in the manifest and in the credits.
3. Delete the old file.
4. Run the [checks](#checks).

**Don't overwrite a file under the same name:** returning players would keep hearing the old one.

## Checks

First run `git add -A web/music`, because the license audit goes by the files Git knows about. That covers files you deleted as well as new ones. Then:

```bash
node scripts/test-audio-cache.mjs                                      # playback, map ids, track ids
scripts/license-audit.sh --generate > THIRD_PARTY_NOTICES.md           # rebuild the notices
scripts/license-audit.sh --check                                       # files, manifest and credits agree
```

- **On Windows**, if the audit says every line changed, your `jq` is writing Windows line endings; `jq -b` turns that off.
- **After changing Rust code**, also run `cargo test -p audio -p client`.
- **If you change the manifest in a way that older copies of the game couldn't read**, raise the number in `manifest.json?score=3` in `web/index.html`, `crates/client/src/audio.js` and `scripts/test-audio-cache.mjs`.

## See what's playing

In the browser console, `JSON.parse(__artificers_audio.snapshot())` shows the current state. The useful fields:

| Field | Meaning |
| :--- | :--- |
| `musicTrack`, `musicSlot`, `musicMap` | What's playing, and why |
| `musicIntensity`, `musicLayers` | The current intensity, and each layer's target volume |
| `musicLowpassHz` | The muffling. 20000 is fully open |
| `musicFallback` | `true` means a track failed to load, so the synth score is playing |

If one layer of a track can't load, none of its layers play. Check the file names in the manifest first.

## Tune the fades and muffling

These are constants near the top of `crates/client/src/audio.js`. The layer and muffling settings apply to every layered track. The Practice crossfade follows a smooth curve that keeps the overall volume steady; the other fades are straight lines.

| Constant | Now | What it does |
| :--- | :--- | :--- |
| `CALM_LOWPASS_HZ` | 1270 | How muffled calm is. Lower is more muffled, 20000 is off |
| `LAYER_INCREASE_S` | 1.5 | Seconds for a layer to fade in and the muffling to clear |
| `LAYER_DECREASE_S` | 2.5 | Seconds for a layer to fade out and the muffling to return. In `exclusive` mode, layers fade out over `LAYER_INCREASE_S` instead, so the two mixes swap evenly |
| `TRACK_CROSSFADE_S` | 1.2 | Seconds to crossfade from one song to another |
| `PRACTICE_CROSSFADE_S` | 2.5 | Seconds to crossfade when entering or leaving Practice |

The rules for choosing an intensity are in `music_intensity` in `crates/client/src/ui_view/mod.rs`.

## Where things live

| Job | File |
| :--- | :--- |
| What plays where | `web/music/manifest.json` |
| Credits and licenses | `web/music/CREDITS.md` |
| Playback, layers, fades | `crates/client/src/audio.js` |
| Intensity rules | `crates/client/src/ui_view/mod.rs` (`music_intensity`) |
| Finding a match's map id | `crates/client/src/replay.rs` (`arena`) |
| Music state and commands | `crates/audio/src/lib.rs` |
| Design notes | `docs/superpowers/specs/2026-12-21-layered-battle-music-design.md` |
