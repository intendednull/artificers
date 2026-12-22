# Element sound composition: design

Date: 2026-12-22. Status: approved by the operator.

## 1. Purpose

Each reaction must have a sound that agrees with its elements and its size. Today, 12 sound
classes serve all reactions. For example, `quench` plays when water touches lava, when water
touches fire, and when ice melts.

The game must not need one recording for each pair of elements. It composes the sound of a
reaction from a small set of clips.

In a listening test on 2026-12-22, the operator compared two methods for water on fire and water
on lava. The operator preferred the composed sound to one constant sound for each reaction.

## 2. Terms

- **Contact:** one successful reaction between two cells.
- **Profile:** the clips and settings of one element or of one product. Steam is a product.
- **Gesture:** the rule that arranges the clips of a reaction in time. Each gesture serves one verb.
- **Target:** the element that the reaction changes, for example fire.
- **Agent:** the element that acts on the target, for example water.
- **Size:** the quantity of the reaction, from 0 to 1000.
- **Anchor:** the gesture settings at one size. The anchors are `drip` (0), `splash` (500) and
  `flood` (1000).
- **Episode:** one continuous reaction with the same gesture and the same two profiles, from its first contact to its
  end. For `Ignite`, all fuels are one episode.

## 3. Scope

| Stage | Contents |
| :-: | :--- |
| 1 | Fire, Water, Lava and Steam. All contacts of the sound class `quench`, and the ignition burst |
| 2 | The other element families and verbs |
| 3 | Contacts of the gas field. They report no sound today |

This document gives the full design for stage 1. Stages 2 and 3 use the same structure. Each stage
is a different pull request.

Not in scope: a sound for lava that has no contact, changes to spell cast sounds, and changes to music.

## 4. Contact report (`crates/sim`)

The cell automaton (`sim/ca.rs`) records the sound class of each reaction in one function. That function
knows the rule, the two materials and the position.

- Add a bounded list of contacts to `TickStats`. One entry has the sound class, the verbs, the two
  materials, the contact count, the sum of `x` and the sum of `y`. A reaction with no sound class adds no entry.
- Use the stand-in material. Thus a burning wood cell that water douses reports `Fire`.
- The list has a maximum of 24 entries for each tick. If the list is full, count the contact in
  `contacts_dropped` and do not add an entry.
- Use only integers. Keep the entries in the order of their first contact.
- Do not change the existing `classes` counters.
- If a rule must change a cell but changes none, add no entry. For example, water does not douse burning oil.

A second list, `liquids`, reports the liquids that fall and land. It has a maximum of 8 liquids for each tick.
One entry has the liquid at the surface, the count of the cells that landed, the count of the cells that
continue to fall, the sum of `x` and the sum of `y`.

- A cell in free fall is in the second count for each tick. It is in the first count one time, when the cells below
  it stop.
- If a column drains into a pool, only its lowest cell lands in each tick. The other cells continue to fall. Thus each
  cell lands approximately one time.
- The surface must fall for 3 ticks or more. Thus a pool that sinks because acid removes its floor adds only a
  small count.
- The report uses every second column and multiplies the count by 2. This decreases the time of the scan.

`TickStats` is not part of `state_hash`, and no content table changes. Thus `SIM_VERSION` and
`content_hash` stay the same. The golden replays must confirm this.

`TickStats` is a shared contract type. The project lead must agree to this change before the merge
(`AGENTS.md`, rule 6).

## 5. Sound data (`content/element-sounds.ron`)

The file is presentation data. It is not part of `content_hash`.

- **Profiles** contain the clip names, the material names and the temperature (`Hot`, `Cold` or
  `Neutral`). Stage 1 has these profiles:

| Profile | Materials | Clips |
| :--- | :--- | :--- |
| Fire | Fire, Ember | loop, burst |
| Water | Water, Ice, Snow | splash, wave crash, drop, small flow, large flow (`Rush`) |
| Oil | Oil | splash, flow |
| Slime | Slime, Hex Ooze | splash, flow |
| ThinLiquid | Acid, Arcane Flux | none (pours as Water) |
| Lava | Lava | loop (pours as Slime) |
| Steam | none (product) | quench |
| Weight | none (shared) | impact |

- **Gestures** contain the three anchors. An anchor gives the delay, the playback rate and the gain
  of each clip, and the level curve of the target loop. A gesture has one default set of anchors. A
  profile can replace that set.
- **Overrides** give a fixed gesture and product for one pair of materials. Stage 1 has one override:
  Brimstone and Water use the `Douse` gesture with the Steam product and no target loop.

If a contact has more than one verb, the first match in this list selects the gesture:

1. `Signature`
2. `Detonate`
3. `Conduct`
4. `Ignite`
5. `Douse`
6. `Heat` and `Chill` together (the `Exchange` gesture)
7. `Corrode`
8. `Heat` (the `Melt` gesture)
9. `Chill`

- **`Douse` and `Exchange`:** the target is the `Hot` profile.
- **`Melt`:** the target is the `Cold` profile. The gesture plays the Steam clip, and Ice also cracks. Sand that
  becomes Crystal has no profile in stage 1, thus it stays silent, as it is today.
- **`Ignite`:** the gesture plays the Fire burst, and the existing `fire` loop then continues. The fuel does not need a
  profile. In stage 1, this gesture applies only to contacts of the sound class `fire`. Contacts of the class
  `gas_flash` keep their patch until stage 2.

- **`Pour`:** a liquid lands. Only the cells that landed select this gesture. It has its own size range: 20 cells is
  size 0, and 6,500 cells is size 1000. The liquid that falls has a different range, `falling`.

### 5.1 Start values

These values come from the version that the operator preferred. The rate 1.0 is the original speed.
The operator adjusts them by ear with the final clips. The listening test did not include `Melt` and `Ignite` at
three sizes. Their first values are in `content/element-sounds.ron`.

| Gesture | Anchor | Splash: rate, gain | Steam: rate, gain, delay | Impact: rate, gain | Target loop level |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Douse | drip | 1.6, -10 dB, first 140 ms | 1.3, +2 dB, 15 ms | none | 40% at 50 ms, 80% at 700 ms |
| Douse | splash | 1.0, 0 dB | 0.9, +5 dB, 40 ms | none | 10% at 160 ms, 0% at 500 ms |
| Douse | flood | 0.75, +2 dB | 0.65, +5 dB, 70 ms. Then 0.5, +3 dB, 450 ms | 1.0, -11 dB | 15% at 300 ms, 0% at 900 ms |
| Exchange | drip | 1.3, -10 dB, first 140 ms | 0.95, +3 dB, 15 ms | none | 75% at 50 ms, 100% at 600 ms |
| Exchange | splash | 0.95, 0 dB | 0.7, +6 dB, 40 ms | 1.0, -12 dB | 50% at 120 ms, 90% at 1.8 s |
| Exchange | flood | 0.7, +2 dB | 0.52, +6 dB, 70 ms. Then 0.42, +4 dB, 500 ms | 0.8, -6 dB | 35% at 250 ms, 75% at 3 s |

The gains apply to those test clips. When the clips change, first adjust the gain of each new clip in
its profile.

## 6. Composition (`crates/audio`)

A new `composer` module changes contact reports into sounds. It is a part of `AudioDirector`. It uses
integer state and ordered containers, and it has no clock and no random source.

### 6.1 Size

- The composer adds the contacts of an episode in a window of 30 frames.
- It adds the two directions of a pair, for example Water-Fire and Fire-Water.
- Size increases with the logarithm of the count. Two values in the data file set the count for size
  0 and for size 1000. The start values are 2 and 600 contacts.
- Between two anchors, the composer interpolates each setting linearly. A clip that only one of the two
  anchors uses starts from -40 dB.

### 6.2 Episode

1. The first contact starts an episode. The composer measures for 4 frames (67 ms).
2. The composer plays the gesture at the measured size.
3. While the reaction continues, the composer measures its activity in the last 8 frames. A surge is an increase
   to 2.8 times the recent activity or more. Each surge plays an accent in the same voice.
4. A constant reaction plays an accent every 70 to 110 frames. `Ignite` has no such accents, because the `fire` loop
   continues.
5. The Steam loop plays during all the reactions that make steam. Its level follows the activity.
   A reaction with fewer than 20 contacts in 30 frames is a trickle. It repeats no accents, and the Steam loop stops.
6. The episode ends after 20 frames without a contact.

An accent is the first 900 ms of the first clip of each role. If the size increases by 250 or more above the largest
size of the episode, the accent adds an Impact clip.

A `Pour` episode follows the same steps, with these differences:

- Fewer than 16 cells in 8 frames start no sound.
- The splashes repeat every 22 to 40 frames while the size is 250 or more.
- The `flow` loop of the liquid plays while the size is more than 100. Its level follows the activity.
- The `flow` loop also plays while 8 cells or more fall through the air, before the first splash. Its level follows the
  number of cells that fall. The louder of the two levels applies.
- If a liquid has a `Rush` loop, that loop replaces the `flow` loop between the sizes 400 and 950, with constant power.
- A large quantity plays the `Crash` clip. A liquid without a `Crash` clip plays a second `Splash` clip.
- The splashes are 6 dB quieter while the same liquid also reacts.

The first version added a maximum of two groups of clips, and then only the synthesized sizzle continued. In the
listening test on 2026-12-22, the operator moved fire through a block of ice, and the sounds stopped. A test now
repeats this case with the simulation.

### 6.3 Limits

- One episode uses one voice of the global limit of 12, and one start of the limit of 16 for each second.
- A maximum of 4 episodes can play at the same time. The largest sizes have priority. All reactions have priority
  over all `Pour` episodes.
- One voice has a maximum of 4 clips in its first gesture and 8 accent clips at the same time. The minimum time
  between two accents is 8 frames.
- **Repetition:** each sound of an episode type makes its next sound 3 dB quieter, to a maximum of 9 dB. The
  attenuation decreases by 3 dB in each second. A reaction that becomes larger keeps its full level.
- If a voice ended or a larger reaction took its place, the next accent starts a new voice.
- The crowd attenuation, the distance attenuation, the offscreen limit and the loudness ceiling apply to
  the complete voice.
- The position is the average of `x` and `y`. Two reactions of the same pair at different positions
  make one sound at the average position. The sound classes have the same limit today.

### 6.4 Loops

- The `fire` loop exists today. After 30 ticks of fire, the `sustained_fire` bed replaces it. During an episode, the
  gesture multiplies the level of the two by the curve of the anchor. When the clips are ready, the two play the Fire
  loop clip.
- The gesture has less effect on the target loop when the reaction becomes weaker. Thus a small quantity of water
  does not keep a large fire silent.
- Lava has no loop today. The Lava loop starts with an episode in 100 ms, and stops 1 s after its end.

### 6.5 Variation

Each episode changes the playback rate by a maximum of ±4% and the gain by a maximum of ±1 dB. If a role has
more than one clip, the composer uses the clips in turn. The episode number selects the values, so that equal
input gives equal output.

## 7. Playback

The director sends two new commands. `PlayClips` starts a voice with a list of clips. `AddClips` adds clips to
a voice, and starts the voice again if its clips ended. Each list entry has the clip, the delay, the rate, the gain and the fade times.

- **Browser** (`crates/client/src/audio.js`): decode each file once and keep the buffer. Play each clip with an
  `AudioBufferSourceNode`.
- **Native** (`crates/audio/src/clip_player.rs`): the client decodes the files on a different thread and gives the
  samples to `Synth`. The `audio` crate gets no new dependency. The render function must not allocate memory or lock.
- **Fallback:** until all the clips in `element-sounds.ron` are ready, the director plays the existing synthesized patches. The
  same rule applies if a file does not load.
- **Existing patches:** when a composed sound plays, the director does not play the burst of the same sound class.

## 8. Clips (`web/sfx/`)

- Keep one lossless master outside the repository. Make an Ogg Opus file for the browser and an Ogg Vorbis file for
  native builds from that master. The native builds can decode Ogg Vorbis today.
- Use 48 kHz. Use mono for one-shots, and for loops with a mono source. Use stereo for the other loops. Put a content hash in each browser file name.
- `scripts/prepare_element_clips.py` makes the browser files in `web/sfx/` and the native files in
  `crates/client/assets/sfx/`. The native files are mono and are part of the program file.
- `manifest.json` gives the file, the length and the loop points of each clip. `element-sounds.ron` gives the role and
  the gain.
- `CREDITS.md` gives the author, the source file, the license and the SHA-256 value of each source.
- Only CC0 and CC BY sounds are permitted. NonCommercial, NoDerivatives, ShareAlike and royalty-free pack licenses are
  not permitted, because the repository is public.
- Stage 1 must add a maximum of 900 KB to the download and 20 MB of decoded audio. The clips load after the
  first menu music track. The first limits were 600 KB and 12 MB. The liquid sounds need the larger limits.

### 8.1 Clips for stage 1

| Role | Number | Requirements |
| :--- | :-: | :--- |
| Fire loop | 1 | 5 s or longer, constant level, low body with soft crackle |
| Fire burst | 1 to 2 | 1 s to 3 s, strong start |
| Splash | 2 | 2 s to 4 s, the impact at the start and falling water after it |
| Steam quench | 2 to 3 | 1.5 s to 3 s, hot metal in water or an equivalent sound |
| Lava loop | 1 | 8 s or longer, low rumble with slow movement |
| Impact | 1 | 1 s to 4 s, low and heavy, no long buildup |

The operator supplies the sources and selects the final clips by ear.

The complete list for all stages, with a description of each sound, is in
[`docs/element-sound-list.md`](../../element-sound-list.md). The sounds for liquids that move are in
[`docs/liquid-sound-list.md`](../../liquid-sound-list.md).

## 9. Tests

- **Simulation:** each entry has the expected verbs, materials, count and position. A full list counts the
  dropped contacts. The state hashes of all golden replays stay the same.
- **Coverage:** each contact of the sound classes `quench` and `fire` has a gesture or an override. The
  test fails if a new reaction has neither. This test uses the compiled reaction table.
- **Composer:** equal input gives equal commands. The size increases when the count increases. A reaction that
  increases adds a maximum of two groups of clips.
- **Limits:** the existing voice limit tests also run with composed sounds.
- **Playback:** the native output has no NaN values and stays in the range from -1 to 1. A missing clip selects the
  synthesized patch. A browser walk shows that the clips load and that the console has no errors.
- **Assets:** `scripts/license-audit.sh --check` compares the manifest, the files and the credits. It fails if a clip has no license entry, if a
  hash is wrong, or if the total size is too large.
- **Performance:** the tick time of the reaction benchmarks must not increase by more than 2%.
- **Listening files:** extend the `render_wavs` example. It writes each gesture at each anchor, and one reaction that
  increases from `drip` to `flood`.

## 10. Implementation order

1. Contact report and simulation tests.
2. Data file, composer and command tests.
3. Clip playback in the browser with a first set of clips.
4. Operator listening test in the game, with attention to section 6.2.
5. Clip playback in the native build.
6. Final clips, credits, asset check and an update of `docs/ui-and-audio-spec.md`.
