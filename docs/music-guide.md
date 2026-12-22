# Music guide

How the soundtrack works, and how to add or change music. This is for composers, contributors and coding agents.

Most changes only touch two files: **`web/music/manifest.json`**, which says what plays where, and **`web/music/CREDITS.md`**, which says where each track came from. You don't need to write code to add a song or give a map its own music.

> The web version plays these recorded tracks. The native desktop build doesn't: it uses a built-in synth score instead.

## Common jobs

### Give a map its own battle music

Add a line to `match_by_map` in `web/music/manifest.json`. The left side is the map's id, the right side is the track's `clip_id`:

```json
"match_by_map": {
  "sunken_orchard": "BAT_01_Whispering_Lake_Canopy",
  "cinder_rail": "BAT_02_Your_New_Track"
}
```

That's all. A few things to know:

- **Maps without a line use the default**, which is whatever is in the `match` slot.
- **The track can come from any slot**, including the reserve slots. To bring back one of the older battle songs on one map, just use its `clip_id`.
- **You can give a list**, such as `["song_a", "song_b"]`. The game plays through the list as songs end. A track with `"loop": true` never ends, so a list is only useful for songs that don't loop.
- **Maps that players make use the default.** So does an edited copy of a built-in map.
- **A misspelled track id falls back to the default** in the game, but `scripts/test-audio-cache.mjs` fails on it, so you'll catch it before it ships.

The map ids are the file names in `content/levels/`:

| | | |
| :--- | :--- | :--- |
| `acid_catacombs` | `alchemists_cistern` | `belltower_foundry` |
| `cinder_rail` | `crystal_conduit` | `drowned_apothecary` |
| `frozen_reliquary` | `gallows_bridges` | `helix_laboratory` |
| `mossfall_vale` | `obsidian_spire` | `powder_mill` |
| `skyforge_aqueducts` | `sunken_orchard` | `volcanic_forge` |

### Add a layered battle track

1. **Export three WAVs** from the same session: calm, active and critical. See [what the files need](#what-the-files-need).
2. **Convert them to Opus.** Use the same gain on all three, or you'll change your own mix. The hash in the file name matters because browsers keep music files for a year. A changed file needs a new name.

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

3. **Add the track to the manifest.** Put it in the `match` slot to make it part of the default battle music. If it's only for certain maps, put it in `match_reserve`, which never plays by itself, and point to it from `match_by_map`.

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

4. **Credit it** in `web/music/CREDITS.md`, naming every file.
5. **Run the [checks](#checks).**

### Add a track with one file

Same steps with one WAV. Use `"audio": "file.opus"` in place of `layer_mode` and `layers`. A single-file battle track is fine, it just won't change with the match.

### Replace a track

Convert the new version, which gives it a new hash, then update the file name in the manifest and the credits and delete the old file. Don't overwrite a file under the same name: returning players would keep hearing the old one.

## How battle music reacts

A layered track is three recordings playing at once, in lockstep. The game only ever changes how loud each one is.

| Intensity | When | You hear |
| :--- | :--- | :--- |
| **Calm** | Turn-based, and it isn't your turn | Calm layer, muffled |
| **Active** | Your turn, or any real-time match | Calm + active |
| **Critical** | You're at 25% health or less, or sudden death has started | All three |

- Low health counts on every turn, not only yours. In Squad mode, one of your two Artificers is enough.
- Sudden death is critical for everyone, spectators included. The song carries on without restarting.
- With a shared keyboard, the music follows whichever local player is up.
- Spectators and knocked-out players hear calm in turn-based matches and active in real-time ones.
- Practice doesn't use battle music. It plays the `exploration` slot.

### Additive or separate mixes

`layer_mode` decides how the three files combine:

- **`additive`**: each file holds only its own instruments, and they stack. This is what Whispering Lake Canopy uses.
- **`exclusive`**: each file is a complete mix, and the game crossfades between them.

To switch a song from one to the other, export the matching files and change that one word.

### Tuning the feel

These are constants near the top of `crates/client/src/audio.js`. They apply to every layered track.

| Constant | Now | What it does |
| :--- | :--- | :--- |
| `CALM_LOWPASS_HZ` | 1270 | How muffled calm is. Lower is more muffled, 20000 is off |
| `LAYER_INCREASE_S` | 1.5 | Seconds for a layer to fade in and the muffling to clear |
| `LAYER_DECREASE_S` | 2.5 | Seconds for a layer to fade out and the muffling to return |
| `TRACK_CROSSFADE_S` | 1.2 | Seconds to crossfade from one song to another |

The rules for choosing an intensity are in `music_intensity` in `crates/client/src/ui_view/mod.rs`.

## What the files need

- **Identical length, to the sample.** Export all three layers from the same start and end points. Even a small difference makes them drift apart as they loop.
- **A clean loop.** The end has to run straight into the beginning, with reverb tails wrapped around to the start.
- **No effects shared between layers.** If the active layer's reverb is baked into the calm file, you'll hear it when the active layer is off.
- **48 kHz stereo WAV**, 24-bit if you can.
- **Headroom.** In additive mode all three play together, so check that the full stack doesn't clip.
- **Loudness around -18 LUFS.** For a layered track, aim for that with calm and active together.
- **A sensible length.** Browsers unpack music into memory: roughly 23 MB per minute for each stereo file. Three layers of 1:43 take about 118 MB, which is close to the 134 MB the game allows itself for music on phones. For anything longer, test on a phone first.

## Slots

| Slot | Plays |
| :--- | :--- |
| `menu` | In the Lab |
| `lobby` | While setting up a room or waiting for players |
| `crafting` | In the editors |
| `match` | In battle, on maps without their own music |
| `exploration` | In Practice |
| `victory`, `defeat` | Once, on the results screen |
| `match_reserve`, `sudden_death_reserve` | Never by themselves. Storage for tracks you want to keep or use on specific maps |

Two optional fields work on any track: `"volume": 0.6` turns it down, and `"one_shot": true` plays it once.

## Checks

```bash
node scripts/test-audio-cache.mjs                                      # playback, map ids, track ids
scripts/license-audit.sh --generate > THIRD_PARTY_NOTICES.md           # rebuild the notices
scripts/license-audit.sh --check                                       # files, manifest and credits agree
```

Run `git add` on new music files before the audit, because it only looks at files Git knows about. On Windows, if the audit says every line changed, your `jq` is writing Windows line endings; `jq -b` turns that off.

After changing Rust code, also run `cargo test -p audio -p client`.

If you change the manifest in a way that older copies of the game couldn't read, raise the number in `manifest.json?score=3` in `web/index.html`, `crates/client/src/audio.js` and `scripts/test-audio-cache.mjs`.

### Seeing what's playing

In the browser console, `JSON.parse(__artificers_audio.snapshot())` shows the current state. The useful fields:

| Field | Meaning |
| :--- | :--- |
| `musicTrack`, `musicSlot`, `musicMap` | What's playing, and why |
| `musicIntensity`, `musicLayers` | The current intensity, and each layer's target volume |
| `musicLowpassHz` | The muffling. 20000 is fully open |
| `musicFallback` | `true` means a track failed to load, so the synth score is playing |

If one layer can't load, none of them play. Check the file names in the manifest first.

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
