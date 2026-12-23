# Element sound composition, part 1: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The browser game composes reaction sounds from a small set of clips. Part 1 includes water, ice and snow on fire or lava, and fire that starts.

**Architecture:** The simulation reports each contact with its verbs, materials and position in `TickStats`. A deterministic composer in `crates/audio` changes these reports into episodes and clip lists. `AudioDirector` applies its voice limits to them and sends the new commands `PlayClips` and `AddClips` to the WebAudio backend.

**Tech Stack:** Rust 1.97.1, RON, WebAudio, Node 20 or later for the script tests, Python 3 with numpy, and ffmpeg.

**Specification:** [`docs/superpowers/specs/2026-12-22-element-sound-composition-design.md`](../specs/2026-12-22-element-sound-composition-design.md)

---

## Scope

This plan contains steps 1 to 4 of section 10 of the specification. It ends with the operator listening test in the game. That test can change the growth rules and the values, thus part 2 gets its plan after the test. Part 2 contains:

- the clip playback in the native build, and the listening files of `render_wavs`
- the final clips, `CREDITS.md`, `THIRD_PARTY_NOTICES.md`, the asset check and the deployment checks for `web/sfx/`
- the update of `docs/ui-and-audio-spec.md`.

Without a complete set of clips, the game sounds as it does today. The committed `web/sfx/manifest.json` has no clips. Thus this plan is safe to merge before the final clips exist.

## Rules for all tasks

- Work in the worktree of the branch `element-sound-composition`. Do not change the main checkout.
- Do not commit, push or publish the purchased sounds. They were only for the first private listening test.
- Do not add an attribution trailer to a commit message.
- `cargo nextest` is not on all computers. The commands use `cargo test`, which runs the same tests.
- Set `CARGO_BUILD_JOBS=5`. Set `ARTIFICERS_NO_AUDIO=1` for all test runs.
- Use the text of a `diff` block with `git apply`, or make the same change by hand.
- Clippy reports unused code after Task 2. Run it from Task 3.

## Verified before this plan

The code in Tasks 1 to 5 comes from a trial in a temporary clone at `5a1f6324`. Each task compiled and its tests passed. The results of the trial:

| Check | Result |
| :--- | :--- |
| Golden replays, 3 files | pass, all samples equal |
| `cargo test -p sim`, `-p audio` | pass |
| `cargo test -p content` | pass. The test `lab1_restore_mutation_fuzzer_50000` takes 11 minutes with the change and without it |
| Clippy with `-D warnings` for `sim`, `content`, `audio`, and the format check | pass |
| Browser client with `trunk build`, and `cargo check -p client --tests` | pass |
| `test-clip-playback.mjs`, `test-audio-cache.mjs` | pass |
| Mean tick time of 600 ticks, best of 3 runs | `react` +0.7%, `fire` +0.4%, `alchemy` -4.6%, `churn` -3.2% |

Nobody heard the result in the game. That is Task 6. The trial did not run the full `scripts/ci.sh`, the client tests, or the comparison with `wasm32-wasip1`.

## Changes after this plan

Tasks 1 to 5 show the code of the trial. The suite of the operator has 10 clips for stage 1, not 8. A commit after Task 5 adds `fire_burst_2` and `steam_quench_3`, sets the gain of each clip, and adds the options `seamless` and `channels` to the clip table.

## Files

| File | Change | Purpose |
| :--- | :--- | :--- |
| `crates/sim/src/event.rs`, `lib.rs`, `sim/ca.rs` | modify | The contact report |
| `crates/content/tests/contact_report.rs` | create | Tests of the contact report with the shipped reactions |
| `content/element-sounds.ron` | create | Profiles, gestures and values that the operator adjusts |
| `crates/content/src/builtin.rs` | modify | Adds the data file to the embedded files |
| `crates/audio/src/element_sounds.rs` | create | Reads the data file, selects gestures and interpolates between anchors |
| `crates/audio/src/composer.rs` | create | Episodes, growth, variation and clip lists |
| `crates/audio/src/lib.rs`, `synth.rs` | modify | New commands, voice limits, target loops |
| `crates/audio/tests/composition.rs` | create | Tests of the director with composed sounds |
| `crates/client/src/audio.js`, `audio.rs` | modify | Loads and plays the clips |
| `scripts/test-clip-playback.mjs`, `scripts/ci.sh` | create, modify | Test of the browser playback |
| `web/index.html`, `web/sfx/manifest.json` | modify, create | The asset folder |
| `scripts/prepare_element_clips.py` | create | Makes the clip files and the manifest |

---

### Task 1: Contact report

**Files:**
- Create: `crates/content/tests/contact_report.rs`
- Modify: `crates/sim/src/event.rs:7,232-262`, `crates/sim/src/lib.rs:48-51`, `crates/sim/src/sim/ca.rs:1177-1179`

`TickStats` is a shared contract type. Tell the project lead about this change before the merge (`AGENTS.md`, rule 6).

- [ ] **Step 1: Write the failing test**

File `crates/content/tests/contact_report.rs`:

```rust
//! `TickStats::contacts`: each reaction with a sound class reports its verbs, materials and
//! position.
use std::sync::Arc;

use sim::tables::{ReactionVerb, ReactionVerbs};
use sim::{
    ContactStat, Level, MatId, MatchInit, MatchMode, Sim, Tables, TickInput, TickStats, WindPreset,
};

const WIDTH: u16 = 256;
const FLOOR: u16 = 116;
const LEFT: u16 = 96;
const SPAN: u16 = 64;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).unwrap();
    Arc::new(content::compile(&set).unwrap())
}

fn material(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}

/// A layer of `above` on a layer of `below`, on bedrock.
fn layers(t: &Arc<Tables>, above: &str, below: &str) -> Sim {
    let mut init = MatchInit::duel(51, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = Level::flat(WIDTH, 144);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR * WIDTH)..].fill(material(t, "Bedrock"));
    for (y, name) in [(FLOOR - 2, above), (FLOOR - 1, below)] {
        let start = usize::from(y * WIDTH + LEFT);
        level.cells[start..start + usize::from(SPAN)].fill(material(t, name));
    }
    init.level = level;
    Sim::new(t.clone(), &init).unwrap()
}

/// The contact entries of the first `ticks` ticks.
fn run(sim: &mut Sim, ticks: u32) -> Vec<ContactStat> {
    let mut all = Vec::new();
    for _ in 0..ticks {
        sim.tick(TickInput::default(), &mut Vec::new());
        all.extend_from_slice(sim.stats().contacts());
    }
    all
}

#[test]
fn water_on_lava_reports_verbs_materials_and_position() {
    let t = tables();
    let mut sim = layers(&t, "Water", "Lava");
    let contacts = run(&mut sim, 6);
    let (water, lava) = (material(&t, "Water"), material(&t, "Lava"));
    let pair: Vec<_> = contacts
        .iter()
        .filter(|c| (c.a, c.b) == (water, lava) || (c.a, c.b) == (lava, water))
        .collect();
    assert!(!pair.is_empty(), "no contact between water and lava");
    for c in pair {
        assert!(c.verbs.contains(ReactionVerb::Heat) && c.verbs.contains(ReactionVerb::Chill));
        assert_eq!(t.sfx_classes[usize::from(c.class)], "quench");
        let (x, y) = (c.x_sum / u64::from(c.count), c.y_sum / u64::from(c.count));
        assert!(
            (u64::from(LEFT) - 8..u64::from(LEFT + SPAN) + 8).contains(&x),
            "x {x}"
        );
        assert!(
            (u64::from(FLOOR) - 8..u64::from(FLOOR)).contains(&y),
            "y {y}"
        );
    }
}

#[test]
fn burning_wood_reports_the_fire_stand_in() {
    let t = tables();
    let mut sim = layers(&t, "Wood", "Lava");
    let (fire, wood) = (material(&t, "Fire"), material(&t, "Wood"));
    let fire_cells = |sim: &Sim| sim.cells().iter().filter(|c| c.mat == fire).count();
    let mut found = false;
    for _ in 0..10 {
        let before = fire_cells(&sim);
        let reported: u32 = run(&mut sim, 1)
            .iter()
            .filter(|c| (c.a, c.b) == (fire, wood))
            .map(|c| c.count)
            .sum();
        // More contacts than `Fire` cells: some of them come from wood that burns.
        found |= reported as usize > before + fire_cells(&sim);
    }
    assert!(found, "a burning wood cell must report `Fire`");
}

#[test]
fn contact_counts_agree_with_the_class_counters() {
    let t = tables();
    let mut sim = layers(&t, "Water", "Lava");
    for _ in 0..30 {
        sim.tick(TickInput::default(), &mut Vec::new());
        let s = sim.stats();
        assert_eq!(s.contacts_dropped, 0);
        for (class, stat) in s.classes.iter().enumerate() {
            let sum: u32 = s
                .contacts()
                .iter()
                .filter(|c| usize::from(c.class) == class)
                .map(|c| c.count)
                .sum();
            assert_eq!(sum, stat.count, "class {}", t.sfx_classes[class.min(11)]);
        }
    }
}

#[test]
fn a_full_list_counts_the_dropped_contacts() {
    let mut s = TickStats::default();
    let verbs = ReactionVerbs::from(ReactionVerb::Douse);
    for i in 0..30u8 {
        s.record_contact(2, verbs, (MatId(i), MatId(0)), (10, 20));
    }
    assert_eq!(s.contacts().len(), TickStats::CONTACTS);
    assert_eq!(s.contacts_dropped, 6);
    // An entry in the list still accepts contacts.
    s.record_contact(2, verbs, (MatId(0), MatId(0)), (30, 40));
    let first = s.contacts()[0];
    assert_eq!((first.count, first.x_sum, first.y_sum), (2, 40, 60));
    assert_eq!(s.contacts_dropped, 6);
}
```

- [ ] **Step 2: Run the test to verify that it fails**

Run: `cargo test -p content --test contact_report`
Expected: a compile error, `no ContactStat in the root`.

- [ ] **Step 3: Add the report**

```diff
diff --git a/crates/sim/src/event.rs b/crates/sim/src/event.rs
index b9cc725e..e83069ad 100644
--- a/crates/sim/src/event.rs
+++ b/crates/sim/src/event.rs
@@ -3,6 +3,7 @@
 
 use serde::{Deserialize, Serialize};
 
+use crate::tables::ReactionVerbs;
 use crate::{Angle, ArtificerId, BodyId, MatId, Px, SeatId, TeamId};
 
 /// What the sim needs before the next [`crate::Sim::tick`] (tech §2.3, §4.2).
@@ -229,6 +230,21 @@ pub struct SfxStat {
     pub x_sum: u64,
 }
 
+/// The contacts of one ordered pair of materials in one tick (`TickStats::contacts`).
+#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
+pub struct ContactStat {
+    /// The audio class of the reaction rule.
+    pub class: SfxClass,
+    pub verbs: ReactionVerbs,
+    /// The material that the rule matched. A burning or charged cell reports its stand-in.
+    pub a: MatId,
+    pub b: MatId,
+    /// Contacts in this tick. `x_sum / count` and `y_sum / count` give the mean position.
+    pub count: u32,
+    pub x_sum: u64,
+    pub y_sum: u64,
+}
+
 /// Per-tick counters by audio class (tech §2.6). Reset at the start of every tick.
 #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
 pub struct TickStats {
@@ -237,11 +253,61 @@ pub struct TickStats {
     pub awake_chunks: u16,
     /// Artificers applying hover thrust this tick (`count`) and their x sum (hover hiss).
     pub hover: SfxStat,
+    /// Contacts by pair of materials, in the order of their first contact.
+    /// Only the first `contact_len` entries are valid. See [`TickStats::contacts`].
+    contacts: [ContactStat; TickStats::CONTACTS],
+    contact_len: u8,
+    /// Contacts that had no free entry in this tick.
+    pub contacts_dropped: u32,
 }
 
 impl TickStats {
     /// Maximum number of audio classes.
     pub const CLASSES: usize = 16;
+    /// Maximum number of contact entries in one tick.
+    pub const CONTACTS: usize = 24;
+
+    /// The contact entries of this tick, in the order of their first contact.
+    pub fn contacts(&self) -> &[ContactStat] {
+        &self.contacts[..usize::from(self.contact_len).min(TickStats::CONTACTS)]
+    }
+
+    /// Records one contact of `a` with `b` at `(x, y)`. If the list is full, counts the contact
+    /// in `contacts_dropped`.
+    pub fn record_contact(
+        &mut self,
+        class: SfxClass,
+        verbs: ReactionVerbs,
+        (a, b): (MatId, MatId),
+        (x, y): (u16, u16),
+    ) {
+        let len = usize::from(self.contact_len).min(TickStats::CONTACTS);
+        let found = self.contacts[..len]
+            .iter()
+            .position(|c| c.a == a && c.b == b && c.class == class && c.verbs == verbs);
+        let i = match found {
+            Some(i) => i,
+            None if len < TickStats::CONTACTS => {
+                self.contacts[len] = ContactStat {
+                    class,
+                    verbs,
+                    a,
+                    b,
+                    ..ContactStat::default()
+                };
+                self.contact_len += 1;
+                len
+            }
+            None => {
+                self.contacts_dropped = self.contacts_dropped.saturating_add(1);
+                return;
+            }
+        };
+        let c = &mut self.contacts[i];
+        c.count = c.count.saturating_add(1);
+        c.x_sum = c.x_sum.saturating_add(u64::from(x));
+        c.y_sum = c.y_sum.saturating_add(u64::from(y));
+    }
 
     /// Records one unit of activity of `class` at column `x`. Out-of-range classes are ignored.
     pub fn record(&mut self, class: SfxClass, x: u16) {
diff --git a/crates/sim/src/lib.rs b/crates/sim/src/lib.rs
index b8e9f8f3..42be6ed7 100644
--- a/crates/sim/src/lib.rs
+++ b/crates/sim/src/lib.rs
@@ -46,8 +46,8 @@ pub use cooldown::{
     spell_cooldown_ticks, useful_cooldown_levels,
 };
 pub use event::{
-    DamageCause, DamageKind, InitError, Needs, Outcome, RejectReason, RestoreError, SfxClass,
-    SfxStat, SimEvent, StampKind, TickStats, TurnPhase,
+    ContactStat, DamageCause, DamageKind, InitError, Needs, Outcome, RejectReason, RestoreError,
+    SfxClass, SfxStat, SimEvent, StampKind, TickStats, TurnPhase,
 };
 pub use fixed::{Angle, FX_ONE, Fx, Px};
 pub use init::{
diff --git a/crates/sim/src/sim/ca.rs b/crates/sim/src/sim/ca.rs
index dec7b847..cd575e19 100644
--- a/crates/sim/src/sim/ca.rs
+++ b/crates/sim/src/sim/ca.rs
@@ -1176,6 +1176,11 @@ impl Sim {
         }
         if let Some(class) = rule.sfx {
             self.stats.record(class, x);
+            // The stand-in material: a burning wood cell reports `Fire`.
+            let ma = av.map_or(a.mat, |(m, _)| m);
+            let mb = bv.map_or(b.mat, |(m, _)| m);
+            self.stats
+                .record_contact(class, rule.verbs, (ma, mb), (x, y));
         }
         if na.mat != a.mat {
             2
```

- [ ] **Step 4: Run the test to verify that it passes**

Run: `cargo test -p content --test contact_report`
Expected: `4 passed`.

- [ ] **Step 5: Make sure that the simulation did not change**

Run these two commands at the same time, with different target folders:

```bash
cargo test -p sim
CARGO_TARGET_DIR=target/replay_check cargo build -p harness --bin artificers-cli && target/replay_check/debug/artificers-cli replay verify tests/replays/*.json
```

Expected: all `sim` tests pass. The replay check prints three lines that start with `pass`. If a replay fails, stop. Do not record new golden replays.

- [ ] **Step 6: Commit**

```bash
git add crates/sim crates/content/tests/contact_report.rs
git commit -m "Report the verbs, materials and position of each reaction contact"
```

---

### Task 2: Sound data

**Files:**
- Create: `content/element-sounds.ron`, `crates/audio/src/element_sounds.rs`
- Modify: `crates/content/src/builtin.rs:12-26`, `crates/audio/src/lib.rs:39-50`

The tests are at the end of `element_sounds.rs`. The first test uses the compiled reaction table. It fails if a new reaction of the class `quench` or `fire` has no gesture.

- [ ] **Step 1: Write the data file**

File `content/element-sounds.ron`:

```ron
// The element sounds: which clips play for a reaction, and how they change with its size.
// Presentation data. It is not part of `content_hash`.
// Design: docs/superpowers/specs/2026-12-22-element-sound-composition-design.md
ElementSounds(
  // Contacts of this class use a gesture. Its synthesized burst plays only without clips.
  reaction_class: "quench",
  // Contacts of this class with the verb `Ignite` use the `Ignite` gesture.
  ignition_class: "fire",
  // The contact count in 30 frames that gives size 0, and the count that gives size 1000.
  size: (first: 2, full: 600),                                     // TUNE(operator)
  voice: (priority: 45, length_frames: 210),
  growth_impact_db: -6.0,                                          // TUNE(operator)
  profiles: [
    (name: "Fire", materials: ["Fire", "Ember"], temperature: Hot,
     loop_patches: ["fire", "sustained_fire"], clips: [
      (name: "fire_loop", role: Loop, gain_db: 0.0),
      (name: "fire_burst_1", role: Burst, gain_db: 0.0),
    ]),
    (name: "Water", materials: ["Water", "Ice", "Snow"], temperature: Cold, clips: [
      (name: "splash_1", role: Splash, gain_db: 0.0),
      (name: "splash_2", role: Splash, gain_db: 0.0),
    ]),
    (name: "Lava", materials: ["Lava"], temperature: Hot, clips: [
      (name: "lava_loop", role: Loop, gain_db: 0.0),
    ]),
    (name: "Steam", clips: [
      (name: "steam_quench_1", role: Quench, gain_db: 0.0),
      (name: "steam_quench_2", role: Quench, gain_db: 0.0),
    ]),
    (name: "Weight", clips: [
      (name: "impact_1", role: Impact, gain_db: 0.0),
    ]),
  ],
  // `target_loop`: two points of (time in ms, level in percent). The curve starts at 100 percent.
  gestures: [
    (gesture: Douse, grows: true,
     drip: (clips: [
       (role: Splash, rate: 1.6, gain_db: -10.0, length_ms: 140),
       (role: Quench, rate: 1.3, gain_db: 2.0, delay_ms: 15),
     ], target_loop: ((50, 40), (700, 80))),
     splash: (clips: [
       (role: Splash, rate: 1.0, gain_db: 0.0),
       (role: Quench, rate: 0.9, gain_db: 5.0, delay_ms: 40),
     ], target_loop: ((160, 10), (500, 0))),
     flood: (clips: [
       (role: Splash, rate: 0.75, gain_db: 2.0),
       (role: Quench, rate: 0.65, gain_db: 5.0, delay_ms: 70),
       (role: Quench, rate: 0.5, gain_db: 3.0, delay_ms: 450),
       (role: Impact, rate: 1.0, gain_db: -11.0),
     ], target_loop: ((300, 15), (900, 0)))),
    (gesture: Exchange, grows: true,
     drip: (clips: [
       (role: Splash, rate: 1.3, gain_db: -10.0, length_ms: 140),
       (role: Quench, rate: 0.95, gain_db: 3.0, delay_ms: 15),
     ], target_loop: ((50, 75), (600, 100))),
     splash: (clips: [
       (role: Splash, rate: 0.95, gain_db: 0.0),
       (role: Quench, rate: 0.7, gain_db: 6.0, delay_ms: 40),
       (role: Impact, rate: 1.0, gain_db: -12.0),
     ], target_loop: ((120, 50), (1800, 90))),
     flood: (clips: [
       (role: Splash, rate: 0.7, gain_db: 2.0),
       (role: Quench, rate: 0.52, gain_db: 6.0, delay_ms: 70),
       (role: Quench, rate: 0.42, gain_db: 4.0, delay_ms: 500),
       (role: Impact, rate: 0.8, gain_db: -6.0),
     ], target_loop: ((250, 35), (3000, 75)))),
    // Ice or snow that melts: only a small hiss.
    (gesture: Melt,
     drip: (clips: [(role: Quench, rate: 1.4, gain_db: -10.0)]),
     splash: (clips: [(role: Quench, rate: 1.25, gain_db: -7.0)]),
     flood: (clips: [(role: Quench, rate: 1.1, gain_db: -4.0)])),
    (gesture: Ignite,
     drip: (clips: [(role: Burst, rate: 1.3, gain_db: -14.0)]),
     splash: (clips: [(role: Burst, rate: 1.0, gain_db: -5.0)]),
     flood: (clips: [(role: Burst, rate: 0.8, gain_db: 0.0)])),
  ],
  overrides: [
    // A signature reaction with no hot or cold target.
    (a: "Brimstone", b: "Water", gesture: Douse),
  ],
)
```

- [ ] **Step 2: Write the loader and its tests**

File `crates/audio/src/element_sounds.rs`:

```rust
//! `content/element-sounds.ron`: the profiles of the elements and the gestures of the reactions.
//!
//! The file uses decibels, names and milliseconds. [`ElementSounds::compile`] checks the names and
//! converts the values to the integers that the composer uses.

use serde::{Deserialize, Serialize};
use sim::tables::{ReactionVerb, ReactionVerbs};
use sim::{ContactStat, MatId, SfxClass};

use crate::ConfigError;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementSounds {
    pub reaction_class: String,
    pub ignition_class: String,
    pub size: SizeRange,
    pub voice: ComposedVoice,
    pub growth_impact_db: f32,
    pub profiles: Vec<Profile>,
    pub gestures: Vec<GestureRule>,
    #[serde(default)]
    pub overrides: Vec<Override>,
}

/// The contact counts that give size 0 and size 1000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeRange {
    pub first: u32,
    pub full: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposedVoice {
    pub priority: u8,
    pub length_frames: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Temperature {
    Hot,
    Cold,
    #[default]
    Neutral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipRole {
    /// The continuous sound of the target.
    Loop,
    /// The start of a fire. From the target.
    Burst,
    /// The impact of the agent.
    Splash,
    /// The product of the reaction.
    Quench,
    /// Shared weight for large reactions.
    Impact,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub materials: Vec<String>,
    #[serde(default)]
    pub temperature: Temperature,
    /// Director patches that already play the loop of this profile. If there are none, the
    /// composer starts the loop.
    #[serde(default)]
    pub loop_patches: Vec<String>,
    pub clips: Vec<ProfileClip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileClip {
    pub name: String,
    pub role: ClipRole,
    pub gain_db: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Gesture {
    Ignite,
    Douse,
    Exchange,
    Melt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GestureRule {
    pub gesture: Gesture,
    /// A reaction that increases adds clips.
    #[serde(default)]
    pub grows: bool,
    pub drip: Anchor,
    pub splash: Anchor,
    pub flood: Anchor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub clips: Vec<AnchorClip>,
    /// Two points of (time in ms, level in percent).
    #[serde(default)]
    pub target_loop: Option<((u16, u16), (u16, u16))>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnchorClip {
    pub role: ClipRole,
    pub rate: f32,
    pub gain_db: f32,
    #[serde(default)]
    pub delay_ms: u16,
    /// Play only the first part of the clip.
    #[serde(default)]
    pub length_ms: Option<u16>,
}

/// A fixed gesture for one pair of materials, in the two directions. It has no target loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub a: String,
    pub b: String,
    pub gesture: Gesture,
}

/// The gain of a clip that only one of two anchors uses, at the anchor that does not use it.
const SILENT_CDB: i32 = -4000;
/// The length that stands for "the complete clip" during interpolation.
const COMPLETE_MS: u16 = 3000;

pub(crate) type ProfileIx = u8;

/// The integer form of [`ElementSounds`].
#[derive(Clone, Debug)]
pub(crate) struct CSounds {
    reaction_class: SfxClass,
    ignition_class: SfxClass,
    size: SizeRange,
    pub voice: ComposedVoice,
    growth_impact_cdb: i32,
    pub profiles: Vec<CProfile>,
    gestures: Vec<CGesture>,
    overrides: Vec<(MatId, MatId, Gesture)>,
    /// The profile of each material.
    by_material: Vec<Option<ProfileIx>>,
    /// Linear gain in per mille for each 0.1 dB from -60 dB to +12 dB.
    gain_table: Vec<u16>,
}

#[derive(Clone, Debug)]
pub(crate) struct CProfile {
    temperature: Temperature,
    pub loop_patches: Vec<String>,
    clips: Vec<(String, ClipRole, i32)>,
}

#[derive(Clone, Debug)]
struct CGesture {
    gesture: Gesture,
    grows: bool,
    anchors: [CAnchor; 3],
}

#[derive(Clone, Debug, Default)]
struct CAnchor {
    clips: Vec<ClipSetting>,
    curve: Option<Curve>,
}

/// One clip of a gesture at one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClipSetting {
    pub role: ClipRole,
    /// Playback rate in per mille.
    pub rate: u16,
    /// Gain in hundredths of a decibel.
    pub gain_cdb: i32,
    pub delay_ms: u16,
    /// [`COMPLETE_MS`] or more: the complete clip.
    length_ms: u16,
}

impl ClipSetting {
    pub fn length(&self) -> Option<u16> {
        (self.length_ms < COMPLETE_MS).then_some(self.length_ms)
    }
}

/// The level of the target loop after the gesture starts: (time in ms, per mille).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Curve([(u16, u16); 2]);

impl Curve {
    /// The level at `ms`. The curve starts at 1000 and holds its last level.
    pub fn level(&self, ms: u32) -> u16 {
        let mut from = (0u16, 1000u16);
        for to in self.0 {
            if ms < u32::from(to.0) {
                let t = ms.saturating_sub(u32::from(from.0));
                return mix(from.1, to.1, t, u32::from(to.0 - from.0));
            }
            from = to;
        }
        from.1
    }
}

/// The sounds that one contact selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Selection {
    pub gesture: Gesture,
    pub target: Option<ProfileIx>,
    pub agent: Option<ProfileIx>,
}

fn mix(from: u16, to: u16, t: u32, span: u32) -> u16 {
    mix_i32(i32::from(from), i32::from(to), t, span) as u16
}

fn mix_i32(from: i32, to: i32, t: u32, span: u32) -> i32 {
    let (t, span) = (i64::from(t), i64::from(span.max(1)));
    (i64::from(from) + (i64::from(to) - i64::from(from)) * t / span) as i32
}

/// `1000 * log2(n)`, linear between powers of two. It never decreases when `n` increases.
fn log2_milli(n: u32) -> u32 {
    let n = n.max(1);
    let whole = n.ilog2();
    let rest = (u64::from(n - (1 << whole)) * 1000) >> whole;
    whole * 1000 + rest as u32
}

impl ElementSounds {
    pub fn from_ron(text: &str) -> Result<ElementSounds, ConfigError> {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| ConfigError::Parse(format!("element-sounds.ron: {e}")))
    }

    /// The names of all the clips, in the order of the file.
    pub fn clip_names(&self) -> Vec<&str> {
        self.profiles
            .iter()
            .flat_map(|p| p.clips.iter().map(|c| c.name.as_str()))
            .collect()
    }

    pub(crate) fn compile<S: AsRef<str>, M: AsRef<str>>(
        &self,
        class_names: &[S],
        material_names: &[M],
    ) -> Result<CSounds, ConfigError> {
        let invalid = |m: String| ConfigError::Invalid(format!("element sounds: {m}"));
        let class = |name: &str| {
            class_names
                .iter()
                .position(|n| n.as_ref() == name)
                .map(|i| i as SfxClass)
                .ok_or_else(|| ConfigError::UnknownClass(name.to_owned()))
        };
        let material = |name: &str| {
            material_names
                .iter()
                .position(|n| n.as_ref() == name)
                .ok_or_else(|| invalid(format!("unknown material `{name}`")))
        };
        if self.size.first == 0 || self.size.full <= self.size.first {
            return Err(invalid("size: 0 < first < full is necessary".into()));
        }
        if self.voice.length_frames == 0 {
            return Err(invalid("voice: length_frames must be > 0".into()));
        }
        let mut by_material = vec![None; material_names.len()];
        let mut profiles = Vec::with_capacity(self.profiles.len());
        let mut names: Vec<&str> = Vec::new();
        for (i, p) in self.profiles.iter().enumerate() {
            for m in &p.materials {
                let slot = &mut by_material[material(m)?];
                if slot.replace(i as ProfileIx).is_some() {
                    return Err(invalid(format!("material `{m}` is in two profiles")));
                }
            }
            for c in &p.clips {
                if names.contains(&c.name.as_str()) {
                    return Err(invalid(format!("clip `{}` is defined twice", c.name)));
                }
                names.push(&c.name);
            }
            profiles.push(CProfile {
                temperature: p.temperature,
                loop_patches: p.loop_patches.clone(),
                clips: p
                    .clips
                    .iter()
                    .map(|c| (c.name.clone(), c.role, centibels(c.gain_db)))
                    .collect(),
            });
        }
        let mut gestures: Vec<CGesture> = Vec::with_capacity(self.gestures.len());
        for g in &self.gestures {
            if gestures.iter().any(|h| h.gesture == g.gesture) {
                return Err(invalid(format!("gesture {:?} is defined twice", g.gesture)));
            }
            let anchors = [&g.drip, &g.splash, &g.flood];
            for a in anchors {
                if let Some((p, q)) = a.target_loop
                    && (p.0 == 0 || q.0 <= p.0 || p.1 > 100 || q.1 > 100)
                {
                    return Err(invalid(format!("gesture {:?}: bad target_loop", g.gesture)));
                }
                if a.clips.iter().any(|c| !(0.25..=4.0).contains(&c.rate)) {
                    return Err(invalid(format!(
                        "gesture {:?}: rate not in 0.25..4",
                        g.gesture
                    )));
                }
            }
            gestures.push(CGesture {
                gesture: g.gesture,
                grows: g.grows,
                anchors: anchors.map(CAnchor::from),
            });
        }
        let mut overrides = Vec::with_capacity(self.overrides.len());
        for o in &self.overrides {
            let (a, b) = (material(&o.a)? as u8, material(&o.b)? as u8);
            overrides.push((MatId(a), MatId(b), o.gesture));
        }
        Ok(CSounds {
            reaction_class: class(&self.reaction_class)?,
            ignition_class: class(&self.ignition_class)?,
            size: self.size,
            voice: self.voice,
            growth_impact_cdb: centibels(self.growth_impact_db),
            profiles,
            gestures,
            overrides,
            by_material,
            gain_table: (-600..=120)
                .map(|tenths| crate::db_to_milli(tenths as f32 / 10.0))
                .collect(),
        })
    }
}

fn centibels(db: f32) -> i32 {
    (db * 100.0).round() as i32
}

impl From<&Anchor> for CAnchor {
    fn from(a: &Anchor) -> CAnchor {
        CAnchor {
            clips: a
                .clips
                .iter()
                .map(|c| ClipSetting {
                    role: c.role,
                    rate: (c.rate * 1000.0).round() as u16,
                    gain_cdb: centibels(c.gain_db),
                    delay_ms: c.delay_ms,
                    length_ms: c.length_ms.unwrap_or(COMPLETE_MS),
                })
                .collect(),
            curve: a
                .target_loop
                .map(|(p, q)| Curve([(p.0, p.1 * 10), (q.0, q.1 * 10)])),
        }
    }
}

impl CSounds {
    pub fn reaction_class(&self) -> usize {
        usize::from(self.reaction_class)
    }

    /// Linear gain in per mille.
    pub fn gain(&self, cdb: i32) -> u16 {
        let i = (cdb / 10 + 600).clamp(0, self.gain_table.len() as i32 - 1);
        self.gain_table[i as usize]
    }

    /// The gesture and the profiles of a contact, or `None` for a contact with no composed sound.
    pub fn select(&self, c: &ContactStat) -> Option<Selection> {
        self.select_pair(c.class, c.verbs, c.a, c.b)
    }

    fn select_pair(
        &self,
        class: SfxClass,
        verbs: ReactionVerbs,
        a: MatId,
        b: MatId,
    ) -> Option<Selection> {
        let profile = |m: MatId| self.by_material.get(usize::from(m.0)).copied().flatten();
        let (pa, pb) = (profile(a), profile(b));
        let with = |t: Temperature| {
            [pa, pb]
                .into_iter()
                .flatten()
                .find(|&p| self.profiles[usize::from(p)].temperature == t)
        };
        if class == self.ignition_class {
            // All fuels and all sources are one episode with the Fire burst.
            let burst = self
                .profiles
                .iter()
                .position(|p| p.clips.iter().any(|c| c.1 == ClipRole::Burst))?;
            return verbs.contains(ReactionVerb::Ignite).then_some(Selection {
                gesture: Gesture::Ignite,
                target: Some(burst as ProfileIx),
                agent: None,
            });
        }
        if class != self.reaction_class {
            return None;
        }
        if let Some(&(_, _, gesture)) = self
            .overrides
            .iter()
            .find(|&&(x, y, _)| (x, y) == (a, b) || (y, x) == (a, b))
        {
            return Some(Selection {
                gesture,
                target: None,
                agent: with(Temperature::Cold),
            });
        }
        let (hot, cold) = (with(Temperature::Hot), with(Temperature::Cold));
        let has = |v| verbs.contains(v);
        if has(ReactionVerb::Douse) {
            Some(Selection {
                gesture: Gesture::Douse,
                target: Some(hot?),
                agent: cold,
            })
        } else if has(ReactionVerb::Heat) && has(ReactionVerb::Chill) {
            Some(Selection {
                gesture: Gesture::Exchange,
                target: Some(hot?),
                agent: cold,
            })
        } else if has(ReactionVerb::Heat) {
            Some(Selection {
                gesture: Gesture::Melt,
                target: Some(cold?),
                agent: hot,
            })
        } else {
            None
        }
    }

    /// The size of a reaction, `0..=1000`, from its contacts in the window.
    pub fn size_of(&self, count: u32) -> u16 {
        let (lo, hi) = (log2_milli(self.size.first), log2_milli(self.size.full));
        let n = log2_milli(count).clamp(lo, hi) - lo;
        (n * 1000 / (hi - lo)) as u16
    }

    pub fn grows(&self, g: Gesture) -> bool {
        self.gesture(g).is_some_and(|g| g.grows)
    }

    fn gesture(&self, g: Gesture) -> Option<&CGesture> {
        self.gestures.iter().find(|h| h.gesture == g)
    }

    /// The clips of a gesture at `size`.
    pub fn clips_at(&self, g: Gesture, size: u16) -> Vec<ClipSetting> {
        let Some(g) = self.gesture(g) else {
            return Vec::new();
        };
        let (low, high, t) = segment(size);
        let (low, high) = (&g.anchors[low].clips, &g.anchors[high].clips);
        let mut out = Vec::new();
        for (i, c) in low.iter().enumerate() {
            let quiet = ClipSetting {
                gain_cdb: SILENT_CDB,
                ..*c
            };
            out.push(blend(
                *c,
                nth_of_role(high, c.role, rank(low, i)).unwrap_or(quiet),
                t,
            ));
        }
        for (i, c) in high.iter().enumerate() {
            if nth_of_role(low, c.role, rank(high, i)).is_none() {
                let quiet = ClipSetting {
                    gain_cdb: SILENT_CDB,
                    ..*c
                };
                out.push(blend(quiet, *c, t));
            }
        }
        out.retain(|c| c.gain_cdb > SILENT_CDB);
        out
    }

    /// The clips that a reaction adds when its size increases to `size`: one heavier Quench clip
    /// and one Impact clip.
    pub fn growth_clips(&self, g: Gesture, size: u16) -> Vec<ClipSetting> {
        let quench = self
            .clips_at(g, size)
            .into_iter()
            .find(|c| c.role == ClipRole::Quench);
        let impact = self
            .clips_at(g, 1000)
            .into_iter()
            .find(|c| c.role == ClipRole::Impact)
            .map(|c| ClipSetting {
                gain_cdb: c.gain_cdb + self.growth_impact_cdb,
                ..c
            });
        quench
            .into_iter()
            .chain(impact)
            .map(|c| ClipSetting { delay_ms: 0, ..c })
            .collect()
    }

    /// The level curve of the target loop at `size`.
    pub fn curve_at(&self, g: Gesture, size: u16) -> Option<Curve> {
        let g = self.gesture(g)?;
        let (low, high, t) = segment(size);
        match (g.anchors[low].curve, g.anchors[high].curve) {
            (Some(p), Some(q)) => Some(Curve([0, 1].map(|i| {
                (
                    mix(p.0[i].0, q.0[i].0, t, 500),
                    mix(p.0[i].1, q.0[i].1, t, 500),
                )
            }))),
            (p, q) => p.or(q),
        }
    }

    /// A clip for `role`. `turn` selects one of several clips.
    pub fn clip(&self, s: Selection, role: ClipRole, turn: u32) -> Option<(&str, i32)> {
        let owner = match role {
            ClipRole::Loop | ClipRole::Burst => Some(s.target?),
            ClipRole::Splash => Some(s.agent?),
            ClipRole::Quench | ClipRole::Impact => None,
        };
        let clips: Vec<_> = match owner {
            Some(p) => self.profiles[usize::from(p)].clips.iter().collect(),
            None => self.profiles.iter().flat_map(|p| &p.clips).collect(),
        };
        let of_role: Vec<_> = clips.into_iter().filter(|c| c.1 == role).collect();
        let c = of_role.get(turn as usize % of_role.len().max(1))?;
        Some((&c.0, c.2))
    }
}

/// The two anchors around `size` and the distance from the first, `0..=500`.
fn segment(size: u16) -> (usize, usize, u32) {
    if size < 500 {
        (0, 1, u32::from(size))
    } else {
        (1, 2, u32::from(size.min(1000) - 500))
    }
}

/// How many clips before `i` have the same role.
fn rank(clips: &[ClipSetting], i: usize) -> usize {
    clips[..i]
        .iter()
        .filter(|c| c.role == clips[i].role)
        .count()
}

fn nth_of_role(clips: &[ClipSetting], role: ClipRole, n: usize) -> Option<ClipSetting> {
    clips.iter().filter(|c| c.role == role).nth(n).copied()
}

fn blend(a: ClipSetting, b: ClipSetting, t: u32) -> ClipSetting {
    ClipSetting {
        role: a.role,
        rate: mix(a.rate, b.rate, t, 500),
        gain_cdb: mix_i32(a.gain_cdb, b.gain_cdb, t, 500),
        delay_ms: mix(a.delay_ms, b.delay_ms, t, 500),
        length_ms: mix(a.length_ms, b.length_ms, t, 500),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RON: &str = include_str!("../../../content/element-sounds.ron");

    fn shipped() -> (CSounds, sim::Tables) {
        let set = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&set).unwrap();
        let names: Vec<_> = t.materials.iter().map(|m| m.name.clone()).collect();
        let sounds = ElementSounds::from_ron(RON).unwrap();
        (sounds.compile(&t.sfx_classes, &names).unwrap(), t)
    }

    /// Each reaction of the two classes has a gesture. A new reaction with no gesture fails here.
    #[test]
    fn every_quench_and_fire_contact_has_a_gesture() {
        let (s, t) = shipped();
        let mut checked = 0;
        for (a, b) in (0..t.reactions.n).flat_map(|a| (0..t.reactions.n).map(move |b| (a, b))) {
            let (a, b) = (MatId(a), MatId(b));
            let Some(rule) = t.reactions.get(a, b) else {
                continue;
            };
            let Some(class) = rule.sfx else { continue };
            if class != s.reaction_class && class != s.ignition_class {
                continue;
            }
            let pair = (
                &t.materials[usize::from(a.0)].name,
                &t.materials[usize::from(b.0)].name,
            );
            let sel = s
                .select_pair(class, rule.verbs, a, b)
                .unwrap_or_else(|| panic!("{pair:?} has no gesture"));
            for size in [0, 500, 1000] {
                let clips = s.clips_at(sel.gesture, size);
                assert!(!clips.is_empty(), "{pair:?} is silent at size {size}");
                for c in clips {
                    assert!(
                        s.clip(sel, c.role, 0).is_some(),
                        "{pair:?}: no {:?} clip",
                        c.role
                    );
                }
            }
            checked += 1;
        }
        assert_eq!(checked, 34, "12 quench contacts and 22 fire contacts");
    }

    #[test]
    fn size_increases_with_the_count() {
        let (s, _) = shipped();
        assert_eq!((s.size_of(0), s.size_of(2)), (0, 0));
        assert_eq!((s.size_of(600), s.size_of(1_000_000)), (1000, 1000));
        let sizes: Vec<_> = (2..=600).map(|n| s.size_of(n)).collect();
        assert!(sizes.windows(2).all(|w| w[0] <= w[1]));
        assert!((400..600).contains(&s.size_of(35)), "{}", s.size_of(35));
    }

    #[test]
    fn anchors_keep_their_values_and_sizes_between_them_interpolate() {
        let (s, _) = shipped();
        let drip = s.clips_at(Gesture::Douse, 0);
        assert_eq!(drip.len(), 2);
        assert_eq!(
            (drip[0].rate, drip[0].gain_cdb, drip[0].length()),
            (1600, -1000, Some(140))
        );
        assert_eq!(s.clips_at(Gesture::Douse, 500).len(), 2);
        let flood = s.clips_at(Gesture::Douse, 1000);
        assert_eq!(flood.len(), 4);
        assert_eq!((flood[0].rate, flood[0].length()), (750, None));
        // The Impact clip of the flood anchor increases from -40 dB.
        let between = s.clips_at(Gesture::Douse, 750);
        let impact = between.iter().find(|c| c.role == ClipRole::Impact).unwrap();
        assert_eq!(impact.gain_cdb, (-4000 - 1100) / 2);
        assert_eq!(between[0].rate, 875);
    }

    #[test]
    fn the_curve_starts_at_full_level_and_holds_its_last_level() {
        let (s, _) = shipped();
        let c = s.curve_at(Gesture::Douse, 500).unwrap();
        assert_eq!(
            [0, 80, 160, 500, 9000].map(|ms| c.level(ms)),
            [1000, 550, 100, 0, 0]
        );
        assert!(s.curve_at(Gesture::Ignite, 500).is_none());
    }
}
```

- [ ] **Step 3: Run the tests to verify that the module is not connected**

Run: `cargo test -p audio --lib`
Expected: `0 passed`, because no module uses the new file.

- [ ] **Step 4: Connect the module and embed the data file**

```diff
diff --git a/crates/audio/src/lib.rs b/crates/audio/src/lib.rs
index eb3c2ad5..8fa1d0aa 100644
--- a/crates/audio/src/lib.rs
+++ b/crates/audio/src/lib.rs
@@ -37,6 +37,7 @@
 //! classes, the retreat pulse, the ambient bed) are held outside the one-shot budget.
 
 mod config;
+mod element_sounds;
 pub mod synth;
 
 use std::collections::{BTreeMap, VecDeque};
@@ -49,6 +50,7 @@ pub use config::{
     Patch, Retreat, Space, SustainedRule, Swell, db_to_milli,
 };
 use config::{CClass, Compiled, PatchIx, SLOTS};
+pub use element_sounds::{ElementSounds, Gesture};
 
 /// Five independent mix buses (UA §2.1 + P0A bus split). `Master` scales the other four.
 #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
diff --git a/crates/content/src/builtin.rs b/crates/content/src/builtin.rs
index 16f848b4..b0641bc0 100644
--- a/crates/content/src/builtin.rs
+++ b/crates/content/src/builtin.rs
@@ -9,7 +9,7 @@ macro_rules! embed {
     };
 }
 
-const FILES: [(&str, &str); 18] = embed![
+const FILES: [(&str, &str); 19] = embed![
     "flags.ron",
     "materials.ron",
     "element-families.ron",
@@ -23,6 +23,7 @@ const FILES: [(&str, &str); 18] = embed![
     "render.ron",
     "theme.ron",
     "audio.ron",
+    "element-sounds.ron",
     "spellbooks/geoclast.ron",
     "spellbooks/ignis.ron",
     "spellbooks/vial.ron",
```

- [ ] **Step 5: Run the tests to verify that they pass**

Run: `cargo test -p audio --lib`
Expected: `4 passed`. The compiler warns about unused functions. Task 3 uses them.

- [ ] **Step 6: Commit**

```bash
git add content/element-sounds.ron crates/audio crates/content/src/builtin.rs
git commit -m "Add the element sound profiles and gestures"
```

---

### Task 3: Composer and director

**Files:**
- Create: `crates/audio/src/composer.rs`, `crates/audio/tests/composition.rs`
- Modify: `crates/audio/src/lib.rs`, `crates/audio/src/synth.rs:236`

`trigger_weighted` gives its limit checks to the new function `admit`. One-shots and composed voices use the same checks. The order of the commands for existing patches does not change.

- [ ] **Step 1: Write the failing test**

File `crates/audio/tests/composition.rs`:

```rust
//! Composed element sounds through the director into the null backend.

use audio::{
    AudioCommand, AudioDirector, COMPOSED_PATCH, ClipStart, DirectorConfig, ElementSounds,
    NullBackend, Settings, View, VoiceId,
};
use sim::{MatId, TickStats};

const AUDIO_RON: &str = include_str!("../../../content/audio.ron");
const SOUNDS_RON: &str = include_str!("../../../content/element-sounds.ron");
const VIEW: View = View {
    x: 256,
    y: 144,
    width: 512,
    height: 288,
    underground: false,
};

struct Rig {
    d: AudioDirector,
    b: NullBackend,
    t: sim::Tables,
}

impl Rig {
    fn new(ready: bool) -> Rig {
        let set = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&set).unwrap();
        let names: Vec<_> = t.materials.iter().map(|m| m.name.clone()).collect();
        let cfg = DirectorConfig::from_audio_ron(AUDIO_RON).unwrap();
        let mut d = AudioDirector::new(&cfg, &t.sfx_classes).unwrap();
        let sounds = ElementSounds::from_ron(SOUNDS_RON).unwrap();
        d.set_element_sounds(&sounds, &t.sfx_classes, &names)
            .unwrap();
        d.set_clips_ready(ready);
        d.set_streamed_music(true);
        d.frame(VIEW);
        Rig {
            d,
            b: NullBackend::default(),
            t,
        }
    }

    fn mat(&self, name: &str) -> MatId {
        MatId(
            self.t
                .materials
                .iter()
                .position(|m| m.name == name)
                .unwrap() as u8,
        )
    }

    /// Adds `n` contacts of `a` with `b` at `at`, as the simulation reports them.
    fn contacts(&self, s: &mut TickStats, (a, b): (&str, &str), n: u32, at: (u16, u16)) {
        let (a, b) = (self.mat(a), self.mat(b));
        let rule = self.t.reactions.get(a, b).expect("a reaction");
        for _ in 0..n {
            s.record(rule.sfx.unwrap(), at.0);
            s.record_contact(rule.sfx.unwrap(), rule.verbs, (a, b), at);
        }
    }

    /// One simulation tick and one frame. Returns the new commands.
    fn frame(&mut self, s: &TickStats) -> Vec<AudioCommand> {
        let start = self.b.log.len();
        self.d.sim_tick(s, &[]);
        self.d.frame(VIEW);
        self.d.drain(&mut self.b);
        self.b.log[start..].to_vec()
    }

    /// `n` contacts of one pair in each of `frames` frames.
    fn run(&mut self, pair: (&str, &str), n: u32, frames: u32) -> Vec<AudioCommand> {
        let mut s = TickStats::default();
        self.contacts(&mut s, pair, n, (256, 144));
        (0..frames).flat_map(|_| self.frame(&s)).collect()
    }

    fn idle(&mut self, frames: u32) -> Vec<AudioCommand> {
        (0..frames)
            .flat_map(|_| self.frame(&TickStats::default()))
            .collect()
    }
}

fn starts(log: &[AudioCommand], looping: bool) -> Vec<(VoiceId, u16, Vec<ClipStart>)> {
    log.iter()
        .filter_map(|c| match c {
            AudioCommand::PlayClips {
                voice,
                gain,
                looping: l,
                clips,
                ..
            } if *l == looping => Some((*voice, *gain, clips.clone())),
            _ => None,
        })
        .collect()
}

fn additions(log: &[AudioCommand]) -> Vec<Vec<ClipStart>> {
    log.iter()
        .filter_map(|c| match c {
            AudioCommand::AddClips { clips, .. } => Some(clips.clone()),
            _ => None,
        })
        .collect()
}

fn names(clips: &[ClipStart]) -> Vec<&str> {
    clips.iter().map(|c| c.clip.as_str()).collect()
}

#[test]
fn water_on_fire_plays_one_gesture_after_the_measurement() {
    let mut r = Rig::new(true);
    assert!(starts(&r.run(("Water", "Fire"), 9, 4), false).is_empty());
    let log = r.run(("Water", "Fire"), 9, 1);
    let s = starts(&log, false);
    assert_eq!(s.len(), 1);
    let clips = names(&s[0].2);
    assert!(clips[0].starts_with("splash_") && clips[1].starts_with("steam_quench_"));
    assert_eq!(
        r.b.count("quench"),
        0,
        "the synthesized burst must not play"
    );
    assert_eq!(r.d.voices_of(COMPOSED_PATCH), 1);
}

#[test]
fn the_two_directions_of_a_pair_are_one_episode() {
    let mut r = Rig::new(true);
    let mut s = TickStats::default();
    r.contacts(&mut s, ("Water", "Lava"), 8, (200, 100));
    r.contacts(&mut s, ("Lava", "Water"), 8, (300, 100));
    let log: Vec<_> = (0..10).flat_map(|_| r.frame(&s)).collect();
    assert_eq!(starts(&log, false).len(), 1);
}

#[test]
fn without_clips_the_synthesized_patch_plays() {
    let mut r = Rig::new(false);
    let log = r.run(("Water", "Fire"), 9, 10);
    assert!(starts(&log, false).is_empty() && starts(&log, true).is_empty());
    assert!(r.b.count("quench") >= 1);
}

#[test]
fn a_larger_reaction_plays_slower_clips() {
    let rate = |n| {
        let mut r = Rig::new(true);
        starts(&r.run(("Water", "Fire"), n, 5), false)[0].2[0].rate
    };
    let (small, medium, large) = (rate(1), rate(8), rate(150));
    assert!(small > medium && medium > large, "{small} {medium} {large}");
}

#[test]
fn a_reaction_that_increases_adds_two_groups_at_most() {
    let mut r = Rig::new(true);
    let mut log = r.run(("Water", "Lava"), 1, 6);
    for n in [4, 12, 40, 100, 200] {
        log.extend(r.run(("Water", "Lava"), n, 7));
    }
    assert_eq!(starts(&log, false).len(), 1);
    let added = additions(&log);
    assert_eq!(added.len(), 2, "{added:?}");
    for clips in &added {
        assert!(names(clips)[0].starts_with("steam_quench_"));
        assert_eq!(names(clips)[1], "impact_1");
    }
    let total = starts(&log, false)[0].2.len() + added.iter().map(Vec::len).sum::<usize>();
    assert!(total <= 7, "{total} clips in one voice");
}

#[test]
fn a_constant_reaction_changes_to_the_sustained_bed() {
    let mut r = Rig::new(true);
    let log = r.run(("Water", "Lava"), 12, 90);
    assert_eq!(starts(&log, false).len(), 1, "one gesture for each episode");
    assert!(r.d.active_sustained_beds().contains(&"sustained_sizzle"));
    // The episode ends, and the next contact starts a new one.
    r.idle(60);
    assert_eq!(starts(&r.run(("Water", "Lava"), 12, 5), false).len(), 1);
}

#[test]
fn water_lowers_the_loop_of_a_fire_that_burns() {
    let mut r = Rig::new(true);
    let mut burn = TickStats::default();
    r.contacts(&mut burn, ("Fire", "Wood"), 400, (256, 144));
    for _ in 0..90 {
        r.frame(&burn);
    }
    assert!(r.d.active_sustained_beds().contains(&"sustained_fire"));
    let fire: Vec<_> = starts(&r.b.log, true)
        .into_iter()
        .filter(|s| s.2[0].clip == "fire_loop")
        .map(|s| s.0)
        .collect();
    let level = |log: &[AudioCommand]| {
        log.iter().rev().find_map(|c| match c {
            AudioCommand::Param { voice, gain, .. } if fire.contains(voice) => Some(*gain),
            AudioCommand::Stop { voice } if voice == fire.last().unwrap() => Some(0),
            _ => None,
        })
    };
    let before = level(&r.b.log).unwrap();
    let mut doused = burn;
    r.contacts(&mut doused, ("Water", "Fire"), 30, (256, 144));
    for _ in 0..40 {
        r.frame(&doused);
    }
    let after = level(&r.b.log).unwrap();
    assert!(before >= 300 && after <= before / 5, "{before} to {after}");
}

#[test]
fn the_lava_loop_starts_with_the_episode_and_stops_after_it() {
    let mut r = Rig::new(true);
    let log = r.run(("Water", "Lava"), 12, 10);
    let loops = starts(&log, true);
    assert_eq!(loops.len(), 1);
    assert_eq!(names(&loops[0].2), ["lava_loop"]);
    let stop = AudioCommand::Stop { voice: loops[0].0 };
    assert!(!r.idle(70).contains(&stop), "the loop fades for one second");
    assert!(r.idle(15).contains(&stop));
}

#[test]
fn ignition_plays_one_burst_and_keeps_the_fire_loop() {
    let mut r = Rig::new(true);
    let log = r.run(("Fire", "Oil"), 30, 120);
    let s = starts(&log, false);
    assert_eq!(s.len(), 1);
    assert_eq!(names(&s[0].2), ["fire_burst_1"]);
    assert!(
        starts(&log, true)
            .iter()
            .any(|s| s.2[0].clip == "fire_loop")
    );
}

#[test]
fn brimstone_in_water_uses_the_override() {
    let mut r = Rig::new(true);
    let s = starts(&r.run(("Brimstone", "Water"), 9, 5), false);
    assert_eq!(s.len(), 1);
    assert!(names(&s[0].2)[0].starts_with("splash_"));
}

#[test]
fn the_largest_reactions_keep_the_three_voices() {
    let mut r = Rig::new(true);
    let pairs = [
        (("Brimstone", "Water"), 1),
        (("Water", "Fire"), 60),
        (("Water", "Lava"), 60),
        (("Fire", "Oil"), 60),
        (("Ice", "Lava"), 1),
    ];
    let mut s = TickStats::default();
    for (pair, n) in pairs {
        r.contacts(&mut s, pair, n, (256, 144));
    }
    let log: Vec<_> = (0..8).flat_map(|_| r.frame(&s)).collect();
    assert_eq!(starts(&log, false).len(), 3);
    assert_eq!(r.d.voices_of(COMPOSED_PATCH), 3);
    // The small reactions have no Impact clip and no Burst clip.
    for s in starts(&log, false) {
        let clips = names(&s.2);
        assert!(
            clips.contains(&"impact_1") || clips == ["fire_burst_1"],
            "{clips:?}"
        );
    }
}

#[test]
fn a_far_or_muted_reaction_is_silent() {
    let mut r = Rig::new(true);
    let mut s = TickStats::default();
    r.contacts(&mut s, ("Water", "Fire"), 60, (4000, 144));
    let log: Vec<_> = (0..10).flat_map(|_| r.frame(&s)).collect();
    assert!(starts(&log, false).is_empty());

    let mut r = Rig::new(true);
    r.d.set_settings(Settings {
        muted: true,
        ..Settings::default()
    });
    assert!(starts(&r.run(("Water", "Fire"), 60, 10), false).is_empty());
}

#[test]
fn a_menu_stops_all_composed_sounds() {
    let mut r = Rig::new(true);
    r.run(("Water", "Lava"), 60, 20);
    r.d.set_sim_active(false);
    assert_eq!((r.d.active_loops(), r.d.voices_of(COMPOSED_PATCH)), (0, 0));
    let mut live: Vec<VoiceId> = Vec::new();
    r.d.drain(&mut r.b);
    for c in &r.b.log {
        match c {
            AudioCommand::PlayClips { voice, .. } => live.push(*voice),
            AudioCommand::Stop { voice } => live.retain(|v| v != voice),
            _ => {}
        }
    }
    assert!(live.is_empty(), "{live:?}");
}

#[test]
fn equal_input_gives_equal_commands_and_episodes_differ() {
    let play = || {
        let mut r = Rig::new(true);
        for _ in 0..4 {
            r.run(("Water", "Fire"), 9, 8);
            r.idle(70);
        }
        r.b.log
    };
    let log = play();
    assert_eq!(log, play());
    let s = starts(&log, false);
    assert_eq!(s.len(), 4);
    assert_ne!(
        s[0].2[0].clip, s[1].2[0].clip,
        "the splash clips take turns"
    );
    assert_ne!(s[0].2[1].rate, s[1].2[1].rate);
}
```

- [ ] **Step 2: Run the test to verify that it fails**

Run: `cargo test -p audio --test composition`
Expected: compile errors for `COMPOSED_PATCH`, `ClipStart` and `set_element_sounds`.

- [ ] **Step 3: Write the composer**

File `crates/audio/src/composer.rs`:

```rust
//! Changes contact reports into episodes and clip lists (element sound composition, §6).
//!
//! The composer has integer state and ordered containers only. It has no clock and no random
//! source: the director gives it the frame number. Equal input gives equal output.

use std::collections::{BTreeMap, VecDeque};

use sim::TickStats;

use crate::element_sounds::{CSounds, ClipSetting, Curve, Gesture, ProfileIx, Selection};
use crate::{ClipStart, VoiceId};

/// Frames from the first contact to the gesture.
const MEASURE_FRAMES: u64 = 4;
/// Frames after the gesture in which the reaction can add clips.
const GROWTH_FRAMES: u64 = 45;
const GROWTH_STEP: u16 = 250;
const MAX_GROWTH: u8 = 2;
/// Frames without a contact that end an episode.
const END_FRAMES: u64 = 20;
const WINDOW_FRAMES: u64 = 30;
/// Maximum number of clips in one voice.
const MAX_CLIPS: usize = 7;
/// The variation of the playback rate, per mille, and of the gain, hundredths of a decibel.
const RATE_VARIATION: u32 = 40;
const GAIN_VARIATION: u32 = 100;
/// The fade at the end of a clip that plays only its first part.
const CUT_FADE_MS: u16 = 60;

#[derive(Clone, Copy, Debug, Default)]
struct Contacts {
    count: u32,
    x_sum: u64,
    y_sum: u64,
}

#[derive(Clone, Debug)]
struct Episode {
    selection: Selection,
    number: u32,
    first: u64,
    last: u64,
    /// `(frame, contacts)` of the last [`WINDOW_FRAMES`] frames.
    window: VecDeque<(u64, u32)>,
    position: (i32, i32),
    /// The largest size until now.
    size: u16,
    /// The size of the last clips that the episode played.
    played_size: Option<u16>,
    growth: u8,
    clips: usize,
    voice: Option<VoiceId>,
    curve: Option<(u64, Curve)>,
}

/// What the director must do for an episode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Start {
        number: u32,
        size: u16,
        position: (i32, i32),
        clips: Vec<ClipStart>,
    },
    Add {
        voice: VoiceId,
        clips: Vec<ClipStart>,
    },
    /// The reaction continues after its growth: apply the rules for sustained reactions.
    Sustain { contacts: u32, x: i32 },
}

#[derive(Clone, Debug)]
pub(crate) struct Composer {
    pub sounds: CSounds,
    frame: BTreeMap<Selection, Contacts>,
    episodes: Vec<Episode>,
    next_number: u32,
}

impl Composer {
    pub fn new(sounds: CSounds) -> Composer {
        Composer {
            sounds,
            frame: BTreeMap::new(),
            episodes: Vec::new(),
            next_number: 0,
        }
    }

    pub fn reset(&mut self) {
        self.frame.clear();
        self.episodes.clear();
    }

    /// Adds the contacts of one simulation tick.
    pub fn record(&mut self, stats: &TickStats) {
        for c in stats.contacts() {
            if let Some(selection) = self.sounds.select(c) {
                let f = self.frame.entry(selection).or_default();
                f.count = f.count.saturating_add(c.count);
                f.x_sum = f.x_sum.saturating_add(c.x_sum);
                f.y_sum = f.y_sum.saturating_add(c.y_sum);
            }
        }
    }

    /// Applies the contacts of the frame. The largest reactions start first.
    pub fn step(&mut self, now: u64) -> Vec<Action> {
        let mut starts = Vec::new();
        let mut actions = Vec::new();
        for (selection, c) in core::mem::take(&mut self.frame) {
            let mean = |sum: u64| (sum / u64::from(c.count.max(1))) as i32;
            let position = (mean(c.x_sum), mean(c.y_sum));
            let i = self.episodes.iter().position(|e| e.selection == selection);
            let i = i.unwrap_or_else(|| {
                self.episodes.push(Episode {
                    selection,
                    number: self.next_number,
                    first: now,
                    last: now,
                    window: VecDeque::new(),
                    position,
                    size: 0,
                    played_size: None,
                    growth: 0,
                    clips: 0,
                    voice: None,
                    curve: None,
                });
                self.next_number = self.next_number.wrapping_add(1);
                self.episodes.len() - 1
            });
            let e = &mut self.episodes[i];
            e.last = now;
            e.position = position;
            e.window.push_back((now, c.count));
            if now >= e.first + MEASURE_FRAMES + GROWTH_FRAMES
                && selection.gesture != Gesture::Ignite
            {
                actions.push(Action::Sustain {
                    contacts: c.count,
                    x: position.0,
                });
            }
        }
        let sounds = &self.sounds;
        for e in &mut self.episodes {
            while e.window.front().is_some_and(|w| now >= w.0 + WINDOW_FRAMES) {
                e.window.pop_front();
            }
            let count = e.window.iter().fold(0u32, |n, w| n.saturating_add(w.1));
            e.size = e.size.max(sounds.size_of(count));
            let gesture = e.selection.gesture;
            match e.played_size {
                None if now >= e.first + MEASURE_FRAMES => {
                    e.played_size = Some(e.size);
                    let clips = clip_starts(sounds, e, sounds.clips_at(gesture, e.size), MAX_CLIPS);
                    e.clips = clips.len();
                    starts.push(Action::Start {
                        number: e.number,
                        size: e.size,
                        position: e.position,
                        clips,
                    });
                }
                Some(played)
                    if sounds.grows(gesture)
                        && e.growth < MAX_GROWTH
                        && e.size >= played + GROWTH_STEP
                        && now < e.first + MEASURE_FRAMES + GROWTH_FRAMES =>
                {
                    e.played_size = Some(e.size);
                    e.growth += 1;
                    let Some(voice) = e.voice else { continue };
                    let settings = sounds.growth_clips(gesture, e.size);
                    let clips = clip_starts(sounds, e, settings, MAX_CLIPS - e.clips);
                    e.clips += clips.len();
                    if let (Some((_, c)), Some(next)) =
                        (&mut e.curve, sounds.curve_at(gesture, e.size))
                    {
                        *c = next;
                    }
                    if !clips.is_empty() {
                        actions.push(Action::Add { voice, clips });
                    }
                }
                _ => {}
            }
        }
        self.episodes.retain(|e| now < e.last + END_FRAMES);
        starts.sort_by_key(|a| match a {
            Action::Start { number, size, .. } => (core::cmp::Reverse(*size), *number),
            _ => (core::cmp::Reverse(0), 0),
        });
        starts.append(&mut actions);
        starts
    }

    /// The director started the voice of an episode. The target loop follows its curve from now.
    pub fn started(&mut self, number: u32, voice: VoiceId, now: u64) {
        if let Some(e) = self.episodes.iter_mut().find(|e| e.number == number) {
            e.voice = Some(voice);
            e.curve = self
                .sounds
                .curve_at(e.selection.gesture, e.size)
                .map(|c| (now, c));
        }
    }

    /// The size of the episode that uses `voice`. An episode that ended has size 0.
    pub fn size_of_voice(&self, voice: VoiceId) -> u16 {
        self.episodes
            .iter()
            .find(|e| e.voice == Some(voice))
            .map_or(0, |e| e.size)
    }

    /// The level of the loop of `profile` in per mille, and the position of the largest reaction,
    /// or `None` if no episode changes that loop.
    pub fn loop_level(&self, profile: ProfileIx, now: u64) -> Option<(u16, (i32, i32))> {
        let active = self
            .episodes
            .iter()
            .filter(|e| e.selection.target == Some(profile));
        active
            .filter_map(|e| {
                let (start, curve) = e.curve?;
                let ms = now.saturating_sub(start).saturating_mul(1000) / 60;
                Some((e.size, curve.level(ms.min(60_000) as u32), e.position))
            })
            .max_by_key(|&(size, _, _)| size)
            .map(|(_, level, position)| (level, position))
    }
}

/// Selects the clips for `settings`, with the variation of the episode.
fn clip_starts(
    sounds: &CSounds,
    e: &Episode,
    settings: Vec<ClipSetting>,
    limit: usize,
) -> Vec<ClipStart> {
    let seed = scatter(e.number);
    let rate_change = (seed & 0xFFFF) % (2 * RATE_VARIATION + 1);
    let gain_change = (seed >> 16) % (2 * GAIN_VARIATION + 1);
    let mut out = Vec::with_capacity(settings.len().min(limit));
    for (i, c) in settings.into_iter().take(limit).enumerate() {
        let turn = e.number.wrapping_add((e.clips + i) as u32);
        let Some((clip, clip_cdb)) = sounds.clip(e.selection, c.role, turn) else {
            continue;
        };
        let rate = u32::from(c.rate) * (1000 - RATE_VARIATION + rate_change) / 1000;
        let cdb = c.gain_cdb + clip_cdb + gain_change as i32 - GAIN_VARIATION as i32;
        out.push(ClipStart {
            clip: clip.to_owned(),
            delay_ms: c.delay_ms,
            rate: rate as u16,
            gain: sounds.gain(cdb),
            length_ms: c.length(),
            fade_out_ms: if c.length().is_some() { CUT_FADE_MS } else { 0 },
        });
    }
    out
}

/// A fixed, well-distributed value for each episode number.
fn scatter(n: u32) -> u32 {
    let mut h = n.wrapping_add(1).wrapping_mul(2_654_435_761);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^ (h >> 13)
}
```

- [ ] **Step 4: Connect the composer to the director**

```diff
diff --git a/crates/audio/src/lib.rs b/crates/audio/src/lib.rs
index 8fa1d0aa..ebabbffa 100644
--- a/crates/audio/src/lib.rs
+++ b/crates/audio/src/lib.rs
@@ -36,6 +36,7 @@
 //! pairs. `min_gap` drops re-triggers of a patch within that many frames. Loops (continuous
 //! classes, the retreat pulse, the ambient bed) are held outside the one-shot budget.
 
+mod composer;
 mod config;
 mod element_sounds;
 pub mod synth;
@@ -45,13 +46,18 @@ use std::collections::{BTreeMap, VecDeque};
 use serde::{Deserialize, Serialize};
 use sim::{Outcome, SimEvent, TeamId, TickStats, TurnPhase};
 
+use composer::{Action, Composer};
 pub use config::{
     Ambience, ClassPlay, ClassRule, ConfigError, DirectorConfig, Duck, EventKey, EventRule, Music,
     Patch, Retreat, Space, SustainedRule, Swell, db_to_milli,
 };
-use config::{CClass, Compiled, PatchIx, SLOTS};
+use config::{CClass, CPatch, Compiled, PatchIx, SLOTS};
+use element_sounds::{ClipRole, ProfileIx, Selection};
 pub use element_sounds::{ElementSounds, Gesture};
 
+/// The name of a composed voice in [`AudioDirector::voices_of`].
+pub const COMPOSED_PATCH: &str = "composed_reaction";
+
 /// Five independent mix buses (UA §2.1 + P0A bus split). `Master` scales the other four.
 #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
 pub enum Bus {
@@ -88,6 +94,23 @@ pub enum MusicState {
     Lobby,
 }
 
+/// One clip in a composed voice.
+#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
+pub struct ClipStart {
+    /// The clip name in `element-sounds.ron` and in `web/sfx/manifest.json`.
+    pub clip: String,
+    /// Time after the command.
+    pub delay_ms: u16,
+    /// Playback rate in per mille. 1000 is the original speed.
+    pub rate: u16,
+    /// Linear gain in per mille, before the gain of the voice.
+    pub gain: u16,
+    /// Play only the first part of the clip. `None`: the complete clip.
+    pub length_ms: Option<u16>,
+    /// The fade at the end of `length_ms`.
+    pub fade_out_ms: u16,
+}
+
 /// What the backend must do. Gains and levels are linear per mille; pan is per mille,
 /// `-850..=850` (UA §2.1).
 #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
@@ -106,6 +129,21 @@ pub enum AudioCommand {
         /// Transposition in semitones (the sudden-death ostinato's climb).
         semitones: u8,
     },
+    /// Starts a voice that plays clips. `Param` and `Stop` apply to it.
+    PlayClips {
+        voice: VoiceId,
+        bus: Bus,
+        gain: u16,
+        pan: i16,
+        /// Held until [`AudioCommand::Stop`].
+        looping: bool,
+        clips: Vec<ClipStart>,
+    },
+    /// Adds clips to a voice of [`AudioCommand::PlayClips`].
+    AddClips {
+        voice: VoiceId,
+        clips: Vec<ClipStart>,
+    },
     /// Change a playing loop.
     Param {
         voice: VoiceId,
@@ -362,6 +400,33 @@ impl SustainedState {
     }
 }
 
+/// A loop that the composer owns, for example the Lava loop.
+#[derive(Clone, Copy, Debug)]
+struct ComposedLoop {
+    voice: LoopVoice,
+    /// The gain and the frame when the last episode ended.
+    ended: Option<(u16, u64)>,
+}
+
+/// The element sounds: absent until [`AudioDirector::set_element_sounds`].
+#[derive(Clone, Debug)]
+struct Composition {
+    composer: Composer,
+    /// `true` when the backend can play all the clips.
+    ready: bool,
+    /// The director patch that gives a composed voice its limits.
+    patch: PatchIx,
+    /// Patches that play the loop of a profile.
+    loop_patches: Vec<(PatchIx, ProfileIx)>,
+    loops: BTreeMap<ProfileIx, ComposedLoop>,
+}
+
+/// Maximum number of composed voices at the same time.
+const MAX_COMPOSED: u8 = 3;
+/// Frames in which a composed loop fades in, and in which it stops after its last episode.
+const COMPOSED_LOOP_ATTACK: u16 = 6;
+const COMPOSED_LOOP_TAIL: u64 = 60;
+
 /// Loop param updates smaller than these are not sent (rate limit), unless the target is reached.
 const PARAM_GAIN_STEP: u16 = 10;
 const PARAM_PAN_STEP: i16 = 20;
@@ -427,6 +492,7 @@ pub struct AudioDirector {
     /// still emits `AudioCommand::Music` and combat/UI SFX, while suppressing synthesized
     /// ambience beds (`rain`, `cellar_wind`) and procedural score loops/swells/stings.
     streamed_music: bool,
+    composition: Option<Composition>,
 }
 
 impl AudioDirector {
@@ -467,9 +533,65 @@ impl AudioDirector {
             swell_at: None,
             swell_seq: 0,
             streamed_music: false,
+            composition: None,
         })
     }
 
+    /// Adds the element sounds. `material_names[i]` names `MatId(i)`. Call this function one time,
+    /// after [`AudioDirector::new`]. The synthesized patches play until
+    /// [`AudioDirector::set_clips_ready`].
+    pub fn set_element_sounds<S: AsRef<str>, M: AsRef<str>>(
+        &mut self,
+        sounds: &ElementSounds,
+        class_names: &[S],
+        material_names: &[M],
+    ) -> Result<(), ConfigError> {
+        let sounds = sounds.compile(class_names, material_names)?;
+        let mut loop_patches = Vec::new();
+        for (i, p) in sounds.profiles.iter().enumerate() {
+            for name in &p.loop_patches {
+                let ix = self
+                    .cfg
+                    .patch(name)
+                    .ok_or_else(|| ConfigError::UnknownPatch {
+                        patch: name.clone(),
+                        used_by: "element-sounds.ron loop_patches".into(),
+                    })?;
+                loop_patches.push((ix, i as ProfileIx));
+            }
+        }
+        if self.cfg.patches.len() >= usize::from(u16::MAX) {
+            return Err(ConfigError::TooManyPatches);
+        }
+        let patch = self.cfg.patches.len() as PatchIx;
+        self.cfg.patches.push(CPatch {
+            name: COMPOSED_PATCH.into(),
+            bus: Bus::Sfx,
+            max_voices: MAX_COMPOSED,
+            priority: sounds.voice.priority,
+            gain: 1000,
+            len: sounds.voice.length_frames,
+            min_gap: 0,
+            duck: None,
+            micro: true,
+        });
+        self.composition = Some(Composition {
+            composer: Composer::new(sounds),
+            ready: false,
+            patch,
+            loop_patches,
+            loops: BTreeMap::new(),
+        });
+        Ok(())
+    }
+
+    /// Tells the director that the backend can play all the clips of the element sounds.
+    pub fn set_clips_ready(&mut self, ready: bool) {
+        if let Some(c) = &mut self.composition {
+            c.ready = ready;
+        }
+    }
+
     /// Frames elapsed since construction.
     pub fn now(&self) -> u64 {
         self.now
@@ -498,7 +620,7 @@ impl AudioDirector {
         let class_loops = self.loops.iter().filter(|l| l.is_some()).count();
         let sustained_loops = self.sustained.iter().filter(|s| s.voice.is_some()).count();
         let retreat_loop = usize::from(self.retreat.and_then(|r| r.pulse).is_some());
-        class_loops + sustained_loops + retreat_loop
+        class_loops + sustained_loops + retreat_loop + self.composed_loops().count()
     }
 
     /// Total live simulation/reaction voices (`Bus::Sfx` one-shots + class loops + sustained beds).
@@ -510,7 +632,11 @@ impl AudioDirector {
             .count();
         let class_loops = self.loops.iter().filter(|l| l.is_some()).count();
         let sustained_loops = self.sustained.iter().filter(|s| s.voice.is_some()).count();
-        one_shots + class_loops + sustained_loops
+        one_shots + class_loops + sustained_loops + self.composed_loops().count()
+    }
+
+    fn composed_loops(&self) -> impl Iterator<Item = &ComposedLoop> {
+        self.composition.iter().flat_map(|c| c.loops.values())
     }
 
     /// Patch names of currently active sustained reaction beds.
@@ -555,6 +681,9 @@ impl AudioDirector {
                 sum = sum.saturating_add(u32::from(lv.gain));
             }
         }
+        for l in self.composed_loops() {
+            sum = sum.saturating_add(u32::from(l.voice.gain));
+        }
         sum
     }
 
@@ -619,6 +748,14 @@ impl AudioDirector {
             }
             st.reset();
         }
+        if let Some(c) = &mut self.composition {
+            c.composer.reset();
+            for l in core::mem::take(&mut c.loops).into_values() {
+                self.out.push(AudioCommand::Stop {
+                    voice: l.voice.voice,
+                });
+            }
+        }
         self.sfx_start_times.clear();
         self.duck = None;
         self.push_buses();
@@ -713,8 +850,16 @@ impl AudioDirector {
         for e in events {
             self.event(e);
         }
+        let mut composed_class = None;
+        if let Some(c) = self.composition.as_mut().filter(|c| c.ready) {
+            c.composer.record(stats);
+            composed_class = Some(c.composer.sounds.reaction_class());
+        }
         let slots = stats.classes.iter().chain(core::iter::once(&stats.hover));
         for (i, s) in slots.enumerate() {
+            if composed_class == Some(i) {
+                continue; // The composer plays this class.
+            }
             match self.cfg.classes[i] {
                 Some(CClass::Loop { .. }) => {
                     let a = &mut self.acc[i];
@@ -777,6 +922,7 @@ impl AudioDirector {
     /// what arrived since the last frame, then advances the clock and frees finished one-shots.
     pub fn frame(&mut self, view: View) {
         self.view = view;
+        self.update_composition();
         self.update_loops();
         self.update_sustained();
         self.update_bed();
@@ -1151,6 +1297,17 @@ impl AudioDirector {
     fn start_loop_at(&mut self, patch: PatchIx, gain: u16, pan: i16, semitones: u8) -> VoiceId {
         let voice = self.alloc_voice();
         let p = &self.cfg.patches[usize::from(patch)];
+        if let Some(clip) = self.loop_clip_of_patch(patch) {
+            self.out.push(AudioCommand::PlayClips {
+                voice,
+                bus: p.bus,
+                gain,
+                pan,
+                looping: true,
+                clips: vec![clip],
+            });
+            return voice;
+        }
         self.out.push(AudioCommand::Play {
             voice,
             patch: p.name.clone(),
@@ -1187,7 +1344,6 @@ impl AudioDirector {
         variant: Option<u8>,
         weight: u32,
     ) {
-        let now = self.now;
         if self.settings.muted {
             self.stats.dropped_muted += 1;
             return;
@@ -1212,13 +1368,34 @@ impl AudioDirector {
             self.stats.suppressed_sustained += 1;
             return;
         }
+        let Some((voice, gain)) = self.admit(patch, spatial) else {
+            return;
+        };
+        let p = &self.cfg.patches[usize::from(patch)];
+        self.out.push(AudioCommand::Play {
+            voice,
+            patch: p.name.clone(),
+            bus: p.bus,
+            gain,
+            pan: self.pan(x),
+            looping: false,
+            variant,
+            semitones: 0,
+        });
+        self.duck_after_start(patch);
+    }
+
+    /// Applies the gap, the start rate, the voice limits and the crowd attenuation to a new
+    /// one-shot. Returns its voice and its gain, or `None` if the director drops it.
+    fn admit(&mut self, patch: PatchIx, spatial: u16) -> Option<(VoiceId, u16)> {
+        let now = self.now;
         let p = &self.cfg.patches[usize::from(patch)];
         let (bus, cap, priority, min_gap) = (p.bus, p.max_voices, p.priority, p.min_gap);
         if let Some(&last) = self.last_start.get(&patch)
             && now < last + u64::from(min_gap)
         {
             self.stats.dropped_gap += 1;
-            return;
+            return None;
         }
         // Global per-second SFX rate limit (UI, retreat tick, KO bell, stings bypass).
         let rate_limited = bus == Bus::Sfx && priority < HIGH_PRIORITY;
@@ -1226,7 +1403,7 @@ impl AudioDirector {
             self.prune_sfx_starts(now);
             if self.sfx_start_times.len() >= usize::from(self.cfg.max_starts_per_sec) {
                 self.stats.dropped_rate += 1;
-                return;
+                return None;
             }
         }
         // Per-patch cap: steal this patch's oldest voice not started this frame.
@@ -1242,7 +1419,7 @@ impl AudioDirector {
                 Some(id) => self.steal(id),
                 None => {
                     self.stats.dropped_cap += 1;
-                    return;
+                    return None;
                 }
             }
         }
@@ -1261,7 +1438,7 @@ impl AudioDirector {
                 Some(id) => self.steal(id),
                 None => {
                     self.stats.dropped_cap += 1;
-                    return;
+                    return None;
                 }
             }
         }
@@ -1285,35 +1462,229 @@ impl AudioDirector {
                 gain,
             },
         );
-        let cmd = AudioCommand::Play {
-            voice,
-            patch: p.name.clone(),
-            bus: p.bus,
-            gain,
-            pan: self.pan(x),
-            looping: false,
-            variant,
-            semitones: 0,
-        };
-        let duck = p.duck;
-        self.out.push(cmd);
         self.last_start.insert(patch, now);
         if rate_limited && self.cfg.max_starts_per_sec > 0 {
             self.sfx_start_times.push_back(now);
         }
         self.stats.played += 1;
-        if let Some((level, frames)) = duck {
+        Some((voice, gain))
+    }
+
+    /// Applies the ambience duck of `patch` and the loudness ceiling after a start.
+    fn duck_after_start(&mut self, patch: PatchIx) {
+        let now = self.now;
+        let p = &self.cfg.patches[usize::from(patch)];
+        if let Some((level, frames)) = p.duck {
             let until = now + u64::from(frames);
             self.duck = Some(match self.duck {
                 Some((l, u)) => (l.min(level), u.max(until)),
                 None => (level, until),
             });
             self.push_buses();
-        } else if self.cfg.sfx_gain_ceiling > 0 && bus == Bus::Sfx {
+        } else if self.cfg.sfx_gain_ceiling > 0 && p.bus == Bus::Sfx {
             self.push_buses();
         }
     }
 
+    /// Starts, increases and ends the composed sounds of this frame.
+    fn update_composition(&mut self) {
+        let now = self.now;
+        let Some(c) = &mut self.composition else {
+            return;
+        };
+        let patch = c.patch;
+        let class = c.composer.sounds.reaction_class();
+        for action in c.composer.step(now) {
+            match action {
+                Action::Start {
+                    number,
+                    size,
+                    position,
+                    clips,
+                } => self.start_composed(patch, number, size, position, clips),
+                Action::Add { voice, clips } => {
+                    let len = u64::from(self.cfg.patches[usize::from(patch)].len);
+                    if let Some(v) = self.voices.get_mut(&voice) {
+                        v.end = now + len;
+                        self.out.push(AudioCommand::AddClips { voice, clips });
+                    }
+                }
+                Action::Sustain { contacts, x } => {
+                    if let Some(CClass::Burst { patch, .. }) = self.cfg.classes[class]
+                        && !self.settings.muted
+                        && self
+                            .spatial_and_cull(patch, Some((x, self.view.y)))
+                            .is_some()
+                    {
+                        self.record_sustained_patch(patch, contacts.min(64), Some(x));
+                    }
+                }
+            }
+        }
+        self.update_composed_loops();
+    }
+
+    fn start_composed(
+        &mut self,
+        patch: PatchIx,
+        number: u32,
+        size: u16,
+        position: (i32, i32),
+        clips: Vec<ClipStart>,
+    ) {
+        if clips.is_empty() {
+            return;
+        }
+        if self.settings.muted {
+            self.stats.dropped_muted += 1;
+            return;
+        }
+        let Some(spatial) = self.spatial_and_cull(patch, Some(position)) else {
+            self.stats.dropped_culled += 1;
+            return;
+        };
+        // The largest reactions keep their voices.
+        let mine = self.voices.iter().filter(|(_, v)| v.patch == patch);
+        if mine.clone().count() >= usize::from(MAX_COMPOSED)
+            && let Some(c) = &self.composition
+        {
+            let smallest = mine
+                .map(|(id, _)| (c.composer.size_of_voice(*id), *id))
+                .min();
+            match smallest {
+                Some((s, id)) if s < size => self.steal(id),
+                _ => {
+                    self.stats.dropped_cap += 1;
+                    return;
+                }
+            }
+        }
+        let Some((voice, gain)) = self.admit(patch, spatial) else {
+            return;
+        };
+        self.out.push(AudioCommand::PlayClips {
+            voice,
+            bus: Bus::Sfx,
+            gain,
+            pan: self.pan(Some(position.0)),
+            looping: false,
+            clips,
+        });
+        self.duck_after_start(patch);
+        let now = self.now;
+        if let Some(c) = &mut self.composition {
+            c.composer.started(number, voice, now);
+        }
+    }
+
+    /// The loops that no director patch plays: they start with an episode and stop after it.
+    fn update_composed_loops(&mut self) {
+        let now = self.now;
+        let Some(c) = &self.composition else { return };
+        let patch = c.patch;
+        let count = c.composer.sounds.profiles.len() as ProfileIx;
+        for profile in 0..count {
+            let Some(c) = &self.composition else { return };
+            if c.loop_patches.iter().any(|&(_, p)| p == profile) {
+                continue;
+            }
+            let Some(clip) = loop_clip(&c.composer, profile) else {
+                continue;
+            };
+            let level = c.composer.loop_level(profile, now);
+            let current = c.loops.get(&profile).copied();
+            let next = match (level, current) {
+                (None, None) => continue,
+                (Some((level, position)), current) => {
+                    let spatial = self.spatial_and_cull(patch, Some(position)).unwrap_or(0);
+                    let target = (u32::from(level) * u32::from(spatial) / 1000) as u16;
+                    let pan = self.pan(Some(position.0));
+                    let step = 1000 / COMPOSED_LOOP_ATTACK;
+                    match current {
+                        None => {
+                            let voice = self.alloc_voice();
+                            let gain = target.min(step);
+                            self.out.push(AudioCommand::PlayClips {
+                                voice,
+                                bus: Bus::Sfx,
+                                gain,
+                                pan,
+                                looping: true,
+                                clips: vec![clip],
+                            });
+                            LoopVoice {
+                                voice,
+                                gain,
+                                pan,
+                                x: position.0,
+                            }
+                        }
+                        Some(l) => LoopVoice {
+                            gain: target.clamp(
+                                l.voice.gain.saturating_sub(step),
+                                l.voice.gain.saturating_add(step),
+                            ),
+                            pan,
+                            x: position.0,
+                            ..l.voice
+                        },
+                    }
+                }
+                (None, Some(l)) => {
+                    let (gain, frame) = l.ended.unwrap_or((l.voice.gain, now));
+                    let left = COMPOSED_LOOP_TAIL.saturating_sub(now - frame);
+                    if left == 0 {
+                        self.out.push(AudioCommand::Stop {
+                            voice: l.voice.voice,
+                        });
+                        if let Some(c) = &mut self.composition {
+                            c.loops.remove(&profile);
+                        }
+                        continue;
+                    }
+                    LoopVoice {
+                        gain: (u64::from(gain) * left / COMPOSED_LOOP_TAIL) as u16,
+                        ..l.voice
+                    }
+                }
+            };
+            let ended = match (level, current) {
+                (None, Some(l)) => l.ended.or(Some((l.voice.gain, now))),
+                _ => None,
+            };
+            if let Some(l) = current
+                && (l.voice.gain != next.gain || (next.pan - l.voice.pan).abs() >= PARAM_PAN_STEP)
+            {
+                self.out.push(AudioCommand::Param {
+                    voice: next.voice,
+                    gain: next.gain,
+                    pan: next.pan,
+                });
+            }
+            if let Some(c) = &mut self.composition {
+                c.loops.insert(profile, ComposedLoop { voice: next, ended });
+            }
+        }
+    }
+
+    /// The level of a loop patch during an episode that changes it, in per mille.
+    fn target_loop_level(&self, patch: PatchIx) -> u16 {
+        self.composition
+            .as_ref()
+            .and_then(|c| {
+                let &(_, profile) = c.loop_patches.iter().find(|&&(p, _)| p == patch)?;
+                c.composer.loop_level(profile, self.now)
+            })
+            .map_or(1000, |(level, _)| level)
+    }
+
+    /// The clip that replaces the synthesized loop `patch`.
+    fn loop_clip_of_patch(&self, patch: PatchIx) -> Option<ClipStart> {
+        let c = self.composition.as_ref().filter(|c| c.ready)?;
+        let &(_, profile) = c.loop_patches.iter().find(|&&(p, _)| p == patch)?;
+        loop_clip(&c.composer, profile)
+    }
+
     /// Records a discrete trigger for any sustained rule that lists `patch` in `sources`.
     /// Returns `true` if the one-shot should be suppressed because the sustained bed is engaged.
     fn record_sustained_patch(&mut self, patch: PatchIx, weight: u32, x: Option<i32>) -> bool {
@@ -1477,9 +1848,12 @@ impl AudioDirector {
             let spatial = self
                 .spatial_and_cull(patch, at.map(|cx| (cx, self.view.y)))
                 .unwrap_or(0);
+            let reaction = self.target_loop_level(patch);
             let target = (level * u64::from(self.patch_gain(patch)) / 1000 * u64::from(spatial)
+                / 1000
+                * u64::from(reaction)
                 / 1000) as u16;
-            let eff_release = if suppressed {
+            let eff_release = if suppressed || reaction < 1000 {
                 release.max(SUSTAINED_CROSSFADE_RELEASE)
             } else {
                 release
@@ -1583,6 +1957,12 @@ impl AudioDirector {
             };
 
             let at = x.or(prev_voice.map(|l| l.x));
+            let reaction = self.target_loop_level(patch);
+            let release = if reaction < 1000 {
+                release.max(SUSTAINED_CROSSFADE_RELEASE)
+            } else {
+                release
+            };
             let target = if engaged && recent_active && !self.settings.muted && self.sim_active {
                 let level =
                     (u64::from(activity).saturating_mul(1000) / u64::from(full)).clamp(250, 1000);
@@ -1591,6 +1971,8 @@ impl AudioDirector {
                     .unwrap_or(0);
                 (level * u64::from(max_gain) / 1000 * u64::from(self.patch_gain(patch)) / 1000
                     * u64::from(spatial)
+                    / 1000
+                    * u64::from(reaction)
                     / 1000) as u16
             } else {
                 0
@@ -1724,6 +2106,23 @@ impl AudioDirector {
     }
 }
 
+fn loop_clip(composer: &Composer, profile: ProfileIx) -> Option<ClipStart> {
+    let of_target = Selection {
+        gesture: Gesture::Douse,
+        target: Some(profile),
+        agent: None,
+    };
+    let (clip, cdb) = composer.sounds.clip(of_target, ClipRole::Loop, 0)?;
+    Some(ClipStart {
+        clip: clip.to_owned(),
+        delay_ms: 0,
+        rate: 1000,
+        gain: composer.sounds.gain(cdb),
+        length_ms: None,
+        fade_out_ms: 0,
+    })
+}
+
 fn centroid(count: u64, x_sum: u64) -> Option<i32> {
     (count > 0).then(|| (x_sum / count).min(i32::MAX as u64) as i32)
 }
diff --git a/crates/audio/src/synth.rs b/crates/audio/src/synth.rs
index ee4613f9..078ceadd 100644
--- a/crates/audio/src/synth.rs
+++ b/crates/audio/src/synth.rs
@@ -233,6 +233,9 @@ impl PatchTable {
                 bus: *bus,
                 level: *level,
             }),
+            // The native synthesizer has no clips. The director does not send these commands
+            // until `set_clips_ready(true)`.
+            AudioCommand::PlayClips { .. } | AudioCommand::AddClips { .. } => None,
             AudioCommand::Music { .. } => None,
         }
     }
```

- [ ] **Step 5: Run all the audio tests**

Run: `cargo test -p audio`
Expected: `composition` 14 passed, and the unit tests, `director`, `shipped`, `synth` and `voice_limit` pass with no change to their files.

- [ ] **Step 6: Run the lint and the format check**

Run: `cargo clippy -p sim -p content -p audio --all-targets -- -D warnings && cargo fmt --all --check`
Expected: no output from the format check, and no warnings.

- [ ] **Step 7: Commit**

```bash
git add crates/audio
git commit -m "Compose reaction sounds from contact reports"
```

---

### Task 4: Browser playback

**Files:**
- Create: `scripts/test-clip-playback.mjs`, `web/sfx/manifest.json`
- Modify: `crates/client/src/audio.js`, `crates/client/src/audio.rs`, `web/index.html:109`, `scripts/ci.sh:63`

The clips load after the first music track. `audio_clips_ready` is `true` only when each clip of the data file has a decoded buffer. Until then, the director plays the synthesized patches.

- [ ] **Step 1: Write the failing test**

File `scripts/test-clip-playback.mjs`:

```javascript
#!/usr/bin/env node
// Unit test for the composed element sounds in crates/client/src/audio.js: the clips load after the
// first music track, a missing clip keeps the synthesized patches, and `PlayClips`, `AddClips`,
// `Param` and `Stop` control the audio nodes.
//
// No npm dependencies. Run: `node scripts/test-clip-playback.mjs`.

import assert from 'node:assert/strict';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const audioJsUrl = pathToFileURL(join(repo, 'crates/client/src/audio.js')).href;
const NAMES = ['splash_1', 'lava_loop'];
const SFX = {
  clips: {
    splash_1: { file: 'splash_1-aa.opus' },
    lava_loop: { file: 'lava_loop-bb.opus', loop_start_s: 0.5, loop_end_s: 8.5 },
  },
};
const MUSIC = { slots: { menu: [{ clip_id: 'm', audio: 'm.opus', loop: true, duration_s: 100 }] } };

function environment({ sfx = SFX, missing = [] } = {}) {
  const fetched = [];
  const sources = [];
  let context;
  class Param {
    constructor(v = 1) { this.value = v; this.ramps = []; }
    setValueAtTime(v) { this.value = v; }
    setTargetAtTime(v) { this.value = v; }
    linearRampToValueAtTime(v, t) { this.ramps.push([v, t]); }
    cancelScheduledValues() {}
  }
  const params = ['gain', 'pan', 'threshold', 'knee', 'ratio', 'attack', 'release', 'playbackRate'];
  const node = (extra = {}) => ({
    ...Object.fromEntries(params.map((p) => [p, new Param()])),
    connect(to) { this.to = to; return to; },
    disconnect() { this.disconnected = true; },
    ...extra,
  });
  class FakeContext {
    constructor() {
      context = this;
      Object.assign(this, { state: 'running', currentTime: 0, sampleRate: 48000, destination: node() });
    }
    resume() { return Promise.resolve(); }
    createDynamicsCompressor() { return node(); }
    createGain() { return node(); }
    createConvolver() { return node(); }
    createStereoPanner() { return node(); }
    createBuffer(channels, length) { return { getChannelData: () => new Float32Array(length) }; }
    createBufferSource() {
      const n = node({ start(t) { this.at = t; sources.push(this); }, stop(t) { this.end = t; } });
      return n;
    }
    async decodeAudioData(ab) { return { duration: 2, url: new TextDecoder().decode(ab) }; }
  }
  const storage = { getItem: () => null, setItem() {}, removeItem() {} };
  globalThis.window = {
    AudioContext: FakeContext, addEventListener() {}, removeEventListener() {},
    localStorage: storage, sessionStorage: storage,
  };
  globalThis.document = { baseURI: 'https://game.example/', addEventListener() {} };
  globalThis.location = { search: '' };
  globalThis.fetch = async (url) => {
    const path = new URL(url).pathname;
    fetched.push(path);
    if (missing.includes(path)) return { ok: false, status: 404 };
    if (path === '/music/manifest.json') return { ok: true, json: async () => MUSIC };
    if (path === '/sfx/manifest.json') return { ok: true, json: async () => sfx };
    return { ok: true, arrayBuffer: async () => new TextEncoder().encode(path).buffer };
  };
  return { fetched, sources, context: () => context };
}

const settle = () => new Promise((r) => setTimeout(r, 25));
const clip = (name, extra = {}) => ({
  clip: name, delay_ms: 0, rate: 1000, gain: 1000, length_ms: null, fade_out_ms: 0, ...extra,
});
async function load(name, options) {
  const env = environment(options);
  const mod = await import(`${audioJsUrl}?test=${name}`);
  mod.audio_init('[]', '[]', JSON.stringify(NAMES));
  await settle();
  const send = (...cmds) => mod.audio_apply(JSON.stringify(cmds));
  return { env, mod, send, snap: () => JSON.parse(window.__artificers_audio.snapshot()) };
}

console.warn = () => {}; // The missing clip test causes a warning.

{
  const { env, mod, snap } = await load('order');
  const music = env.fetched.indexOf('/music/m.opus');
  assert.ok(music >= 0 && music < env.fetched.indexOf('/sfx/manifest.json'), env.fetched.join());
  assert.equal(mod.audio_clips_ready(), true);
  assert.equal(snap().clipsLoaded, 2);
  console.log('pass: the clips load after the first music track');
}
{
  const { mod, snap } = await load('missing', { missing: ['/sfx/lava_loop-bb.opus'] });
  assert.equal(mod.audio_clips_ready(), false);
  assert.equal(snap().clipsFailed, 1);
  const empty = await load('empty', { sfx: { clips: {} } });
  assert.equal(empty.mod.audio_clips_ready(), false);
  assert.equal(empty.snap().clipsFailed, 0, 'a build with no clips is not an error');
  console.log('pass: a missing clip keeps the synthesized patches');
}
{
  const { env, send, snap } = await load('play');
  const first = env.sources.length;
  send({ PlayClips: { voice: 7, bus: 'Sfx', gain: 500, pan: -200, looping: false, clips: [
    clip('splash_1', { rate: 1600, gain: 316, length_ms: 140, fade_out_ms: 60 }),
    clip('splash_1', { delay_ms: 450, rate: 500 }),
  ] } });
  const [cut, late] = env.sources.slice(first);
  assert.equal(cut.playbackRate.value, 1.6);
  assert.equal(cut.to.gain.value, 0.316);
  assert.ok(Math.abs(cut.end - (0.005 + 0.14 + 0.02)) < 1e-9, `stop at ${cut.end}`);
  assert.ok(Math.abs(late.at - 0.455) < 1e-9);
  assert.equal(late.end, undefined, 'a complete clip ends by itself');
  const out = cut.to.to;
  assert.equal(out.gain.value, 0.5);
  send({ AddClips: { voice: 7, clips: [clip('splash_1')] } });
  assert.equal(env.sources.at(-1).to.to, out, 'the new clip uses the same voice');
  send({ Param: { voice: 7, gain: 250, pan: 0 } });
  assert.equal(out.gain.value, 0.25);
  assert.equal(snap().voices, 1);
  send({ Stop: { voice: 7 } }, { AddClips: { voice: 7, clips: [clip('splash_1')] } });
  assert.equal(env.sources.length, first + 3, 'a stopped voice accepts no clips');
  assert.equal(snap().voices, 0);
  assert.equal(snap().errors, 0);
  console.log('pass: PlayClips, AddClips, Param and Stop');
}
{
  const { env, send } = await load('loop');
  send({ PlayClips: { voice: 1, bus: 'Ambience', gain: 1000, pan: 0, looping: true, clips: [clip('lava_loop')] } });
  const loop = env.sources.at(-1);
  assert.deepEqual([loop.loop, loop.loopStart, loop.loopEnd], [true, 0.5, 8.5]);
  send({ Stop: { voice: 1 } });
  assert.ok(loop.end > 0);
  console.log('pass: a loop uses the loop points and stops');
}
{
  const { env, send, snap } = await load('retire');
  send({ PlayClips: { voice: 3, bus: 'Sfx', gain: 1000, pan: 0, looping: false, clips: [
    clip('splash_1', { length_ms: 40, fade_out_ms: 10 }),
  ] } });
  assert.equal(snap().voices, 1);
  env.context().currentTime = 1;
  await new Promise((r) => setTimeout(r, 150));
  assert.equal(snap().voices, 0, 'the voice retires after its last clip');
  console.log('pass: a finished voice releases its nodes');
}
process.exit(0);
```

- [ ] **Step 2: Run the test to verify that it fails**

Run: `node scripts/test-clip-playback.mjs`
Expected: `AssertionError` in the first group, because no code gets `/sfx/manifest.json`.

- [ ] **Step 3: Add the asset folder and its manifest**

File `web/sfx/manifest.json`:

```json
{
  "clips": {}
}
```

```diff
diff --git a/scripts/ci.sh b/scripts/ci.sh
index d710257c..4be8e830 100755
--- a/scripts/ci.sh
+++ b/scripts/ci.sh
@@ -61,6 +61,7 @@ else
   node --test scripts/test-walk-input.mjs
   node --test scripts/test-own-body.mjs
   node scripts/test-audio-cache.mjs
+  node scripts/test-clip-playback.mjs
 
   step "clippy -D warnings (workspace, native client included)"
   cargo clippy --workspace --all-targets -- -D warnings
diff --git a/web/index.html b/web/index.html
index 2a90dcbe..3dc10bf2 100644
--- a/web/index.html
+++ b/web/index.html
@@ -106,6 +106,7 @@
           data-wasm-opt-params="--converge --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-reference-types --enable-multivalue --enable-mutable-globals" />
     <link data-trunk rel="copy-dir" href="assets" />
     <link data-trunk rel="copy-dir" href="music" />
+    <link data-trunk rel="copy-dir" href="sfx" />
     <link data-trunk rel="copy-dir" href="feedback" />
     <!-- Standalone reference. No map data downloads during a normal match. -->
     <link data-trunk rel="copy-file" href="../docs/element-map.html" />
```

- [ ] **Step 4: Add the playback**

```diff
diff --git a/crates/client/src/audio.js b/crates/client/src/audio.js
index 6c7bf95a..5e1cabea 100644
--- a/crates/client/src/audio.js
+++ b/crates/client/src/audio.js
@@ -22,6 +22,10 @@ const level = { Master: 1, Music: 1, Ambience: 1, Sfx: 1, Ui: 1 };
 const voices = new Map(); // director voice id -> { patch, looping, gain, pan, bus, variant, node }
 let noise = null;
 let clicks = null;
+// The clips of the composed element sounds: name -> { buffer, loopStart, loopEnd }.
+const clips = new Map();
+let clipNames = [];
+let clipsRequested = false;
 
 // Streamed soundtrack state (Music-1 / Audio-Polish).
 // Both synthesized ambience beds and procedural score patches are suppressed whenever real
@@ -139,6 +143,9 @@ const dbg = {
   preloadedTrack: null,
   immediateStarts: 0,
   suppressedStarted: 0,
+  clipsLoaded: 0,
+  clipsFailed: 0,
+  clipsPlayed: {},
   // Per-frame cost: the Rust director system (incl. this backend) and this backend alone, in µs,
   // as an exponential moving average and a running max.
   cost: { rust_us: 0, rust_max: 0, js_us: 0, js_max: 0 },
@@ -172,6 +179,8 @@ const dbg = {
       immediateStarts: this.immediateStarts,
       suppressedActive: this.suppressedActive(),
       suppressedStarted: this.suppressedStarted,
+      clipsLoaded: this.clipsLoaded, clipsFailed: this.clipsFailed,
+      clipsReady: audio_clips_ready(), clipsPlayed: this.clipsPlayed,
       started: this.started, stopped: this.stopped, errors: this.errors, counts: this.counts,
       buses: level, cost: {
         rust_us: Math.round(this.cost.rust_us), rust_max: this.cost.rust_max,
@@ -181,6 +190,11 @@ const dbg = {
   },
 };
 
+// True when each clip in `content/element-sounds.ron` has a decoded buffer.
+export function audio_clips_ready() {
+  return clipNames.length > 0 && clipNames.every((n) => clips.has(n));
+}
+
 export function audio_streamed_active() {
   return isProceduralSuppressed();
 }
@@ -239,9 +253,10 @@ function onFirstGesture() {
   } catch (_) {}
 }
 
-export function audio_init(patchesJson, tonesJson) {
+export function audio_init(patchesJson, tonesJson, clipNamesJson) {
   for (const p of JSON.parse(patchesJson)) patches[p.name] = p;
   tones = JSON.parse(tonesJson);
+  clipNames = JSON.parse(clipNamesJson || '[]');
   window.__artificers_audio = dbg;
   // Create AudioContext immediately at boot to attempt autoplay resume() and allow
   // decodeAudioData() of the first menu track before any user gesture.
@@ -330,6 +345,18 @@ function apply(c) {
     const suppressed = SUPPRESSED_WITH_MUSIC_PATCHES.has(p.patch) && isProceduralSuppressed();
     if (ctx && ctx.state === 'running' && !suppressed) start(p.voice, v);
     else if (!p.looping) voices.delete(p.voice);
+  } else if (c.PlayClips) {
+    const p = c.PlayClips;
+    dbg.started++;
+    const v = { patch: 'clips', looping: p.looping, gain: p.gain / 1000, pan: p.pan / 1000, bus: p.bus, clips: p.clips, node: null };
+    voices.set(p.voice, v);
+    if (ctx && ctx.state === 'running') start(p.voice, v);
+    else if (!p.looping) voices.delete(p.voice);
+  } else if (c.AddClips) {
+    const v = voices.get(c.AddClips.voice);
+    if (v && v.node && !v.node.dead) {
+      addClips(v.node, c.AddClips.clips, ctx.currentTime + 0.005, false);
+    }
   } else if (c.Param) {
     const v = voices.get(c.Param.voice);
     if (!v) return false;
@@ -436,9 +463,99 @@ let decodeTail = Promise.resolve();
 function decodeSerial(ab) {
   const run = decodeTail.then(() => ctx.decodeAudioData(ab));
   decodeTail = run.then(() => undefined, () => undefined);
+  // The clips load after the first music track.
+  decodeTail.then(loadClips);
   return run;
 }
 
+// -------------------------------------------------------------------- composed element sounds
+
+// Loads `sfx/manifest.json` and its clips one time. If a clip does not load, the synthesized
+// patches continue to play.
+async function loadClips() {
+  if (clipsRequested || !clipNames.length || !ctx) return;
+  clipsRequested = true;
+  try {
+    const url = new URL('sfx/manifest.json', document.baseURI);
+    const res = await fetch(url.href);
+    if (!res.ok) throw new Error('HTTP ' + res.status);
+    const list = (await res.json()).clips || {};
+    if (!clipNames.every((n) => list[n])) return; // This build has no complete set of clips.
+    await Promise.all(clipNames.map(async (name) => {
+      const c = list[name];
+      try {
+        const r = await fetch(new URL(c.file, url).href);
+        if (!r.ok) throw new Error('HTTP ' + r.status);
+        const buffer = await decodeSerial(await r.arrayBuffer());
+        clips.set(name, { buffer, loopStart: c.loop_start_s || 0, loopEnd: c.loop_end_s || 0 });
+        dbg.clipsLoaded++;
+      } catch (e) {
+        dbg.clipsFailed++;
+        console.warn('audio: clip ' + name + ': ' + e);
+      }
+    }));
+  } catch (e) {
+    dbg.clipsFailed++;
+    console.warn('audio: element sounds: ' + e);
+  }
+}
+
+// Adds clip sources to the output of a voice. Times are relative to `t`.
+function addClips(node, list, t, looping) {
+  for (const c of list) {
+    const clip = clips.get(c.clip);
+    if (!clip) {
+      dbg.errors++;
+      continue;
+    }
+    const src = ctx.createBufferSource();
+    src.buffer = clip.buffer;
+    src.playbackRate.value = c.rate / 1000;
+    const g = ctx.createGain();
+    const level = c.gain / 1000;
+    const t0 = t + c.delay_ms / 1000;
+    g.gain.setValueAtTime(level, t0);
+    src.connect(g).connect(node.out);
+    let end = t0 + clip.buffer.duration / (c.rate / 1000);
+    if (looping) {
+      src.loop = true;
+      src.loopStart = clip.loopStart;
+      if (clip.loopEnd > 0) src.loopEnd = clip.loopEnd;
+    }
+    src.start(t0);
+    if (c.length_ms != null && !looping) {
+      end = Math.min(end, t0 + c.length_ms / 1000);
+      g.gain.setValueAtTime(level, Math.max(t0, end - c.fade_out_ms / 1000));
+      g.gain.linearRampToValueAtTime(0, end);
+      src.stop(end + 0.02);
+    }
+    node.srcs.push(src);
+    node.end = Math.max(node.end, end);
+    dbg.clipsPlayed[c.clip] = (dbg.clipsPlayed[c.clip] || 0) + 1;
+  }
+}
+
+function startClips(id, v) {
+  const t = ctx.currentTime + 0.005;
+  v.node = { ...voiceOutput(v, 0), srcs: [], envs: [], end: t };
+  addClips(v.node, v.clips, t, v.looping);
+  if (!v.looping) retireAtEnd(id, v);
+}
+
+// Removes a clip voice after its last clip. `AddClips` can move the end.
+function retireAtEnd(id, v) {
+  const wait = Math.max(0, v.node.end - ctx.currentTime) + 0.05;
+  setTimeout(() => {
+    if (v.node.dead) return;
+    if (ctx.currentTime < v.node.end) {
+      retireAtEnd(id, v);
+      return;
+    }
+    teardown(v.node);
+    if (voices.get(id) === v) voices.delete(id);
+  }, wait * 1000);
+}
+
 // ------------------------------------------------------------------------- streamed soundtrack
 
 function isProceduralSuppressed() {
@@ -1154,8 +1271,8 @@ function buildShaperCurve(bits, drive) {
 }
 
 // Builds a patch into a voice node: layers -> out gain -> pan -> bus (+ reverb send).
-function build(p, v, t) {
-  const mul = Math.pow(2, (v.semitones || 0) / 12);
+// The gain, the pan and the bus of a voice, with an optional reverb send.
+function voiceOutput(v, reverbPct) {
   const out = ctx.createGain();
   out.gain.value = v.gain;
   const pan = ctx.createStereoPanner();
@@ -1164,13 +1281,19 @@ function build(p, v, t) {
   const b = bus[v.bus] || bus.Sfx;
   pan.connect(b.gain);
   const sends = [];
-  if (p.reverb_pct && b.rev) {
+  if (reverbPct && b.rev) {
     const send = ctx.createGain();
-    send.gain.value = p.reverb_pct / 100;
+    send.gain.value = reverbPct / 100;
     pan.connect(send);
     send.connect(b.rev);
     sends.push(send);
   }
+  return { out, pan, sends };
+}
+
+function build(p, v, t) {
+  const mul = Math.pow(2, (v.semitones || 0) / 12);
+  const { out, pan, sends } = voiceOutput(v, p.reverb_pct);
   const tone = v.variant != null ? tones[v.variant] : null;
   const srcs = [];
   const envs = [];
@@ -1282,6 +1405,10 @@ function envelope(g, e, t, peak, looping) {
 }
 
 function start(id, v) {
+  if (v.clips) {
+    startClips(id, v);
+    return;
+  }
   if (SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && isProceduralSuppressed()) {
     return;
   }
```

- [ ] **Step 5: Run the two audio script tests**

Run: `node scripts/test-clip-playback.mjs && node scripts/test-audio-cache.mjs`
Expected: 5 lines that start with `pass:` from the first test, and all groups of the second test pass.

- [ ] **Step 6: Connect the client**

```diff
diff --git a/crates/client/src/audio.rs b/crates/client/src/audio.rs
index 7dc0fea2..eb064838 100644
--- a/crates/client/src/audio.rs
+++ b/crates/client/src/audio.rs
@@ -14,7 +14,9 @@
 //! `content/audio.ron` patches, creates the `AudioContext` on the first user gesture, and
 //! exposes `window.__artificers_audio` for QA (live voices, recent commands, play counts).
 
-use audio::{AudioBackend, AudioCommand, AudioDirector, Cue, DirectorConfig, Settings, View};
+use audio::{
+    AudioBackend, AudioCommand, AudioDirector, Cue, DirectorConfig, ElementSounds, Settings, View,
+};
 use bevy::prelude::*;
 use sim::Phase;
 
@@ -99,11 +101,16 @@ impl Plugin for AudioPlugin {
             .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
         let mut director = AudioDirector::new(&config, &data.tables.sfx_classes)
             .unwrap_or_else(|e| panic!("built-in audio.ron is broken: {e}"));
+        let sounds = element_sounds();
+        let materials: Vec<&str> = data.tables.materials.iter().map(|m| &*m.name).collect();
+        director
+            .set_element_sounds(&sounds, &data.tables.sfx_classes, &materials)
+            .unwrap_or_else(|e| panic!("built-in element-sounds.ron is broken: {e}"));
         let tones = footstep_tones(&data.tables);
 
         #[cfg(target_arch = "wasm32")]
         let audio_backend = {
-            backend::init(&data.present.audio, &tones);
+            backend::init(&data.present.audio, &tones, &sounds.clip_names());
             backend::Backend
         };
 
@@ -136,6 +143,15 @@ impl Plugin for AudioPlugin {
     }
 }
 
+/// The shipped `content/element-sounds.ron`.
+fn element_sounds() -> ElementSounds {
+    let text = content::builtin::files()
+        .remove("element-sounds.ron")
+        .unwrap_or_default();
+    ElementSounds::from_ron(&text)
+        .unwrap_or_else(|e| panic!("built-in element-sounds.ron is broken: {e}"))
+}
+
 /// Returns `true` only when the player is actively in an unpaused match or Trial Lab
 /// (`Screen::Match { .. }`, no modal open such as Pause/Settings/Post-Match, and a live
 /// `WorldSource::Match` is active). Keeps the Title screen's live attract arena, menus,
@@ -170,6 +186,8 @@ fn drive(
     let dir = &mut *dir;
     dir.director
         .set_streamed_music(backend::streamed_music_active());
+    #[cfg(target_arch = "wasm32")]
+    dir.director.set_clips_ready(backend::clips_ready());
     let frame_cues: Vec<Cue> = cues.read().map(|AudioCue(c)| c.clone()).collect();
     if !dir.started {
         dir.started = true;
@@ -320,17 +338,27 @@ mod backend {
 
     #[wasm_bindgen(module = "/src/audio.js")]
     extern "C" {
-        fn audio_init(patches: &str, tones: &str);
+        fn audio_init(patches: &str, tones: &str, clip_names: &str);
         fn audio_apply(commands: &str);
         fn audio_stat(rust_us: u32);
         fn audio_streamed_active() -> bool;
+        fn audio_clips_ready() -> bool;
         pub fn audio_practice(active: bool);
     }
 
-    pub fn init(patches: &content::present::AudioPatches, tones: &[(f32, f32)]) {
+    pub fn init(
+        patches: &content::present::AudioPatches,
+        tones: &[(f32, f32)],
+        clip_names: &[&str],
+    ) {
         let p = serde_json::to_string(&patches.patches).unwrap_or_else(|_| "[]".into());
         let t = serde_json::to_string(tones).unwrap_or_else(|_| "[]".into());
-        audio_init(&p, &t);
+        let c = serde_json::to_string(clip_names).unwrap_or_else(|_| "[]".into());
+        audio_init(&p, &t, &c);
+    }
+
+    pub fn clips_ready() -> bool {
+        audio_clips_ready()
     }
 
     pub fn streamed_music_active() -> bool {
```

- [ ] **Step 7: Build the client for the two targets**

Run: `cargo check -p client --tests`, then `trunk build` with the pinned tools.
Expected: the two commands finish with no error, and `dist/sfx/manifest.json` exists.

- [ ] **Step 8: Commit**

```bash
git add crates/client web/index.html web/sfx/manifest.json scripts/test-clip-playback.mjs scripts/ci.sh
git commit -m "Play composed element sounds in the browser"
```

---

### Task 5: Clip preparation

**Files:**
- Create: `scripts/prepare_element_clips.py`

- [ ] **Step 1: Write the program**

File `scripts/prepare_element_clips.py`:

```python
"""Prepares the element sound clips for the browser build.

Usage: python scripts/prepare_element_clips.py <clip table> <output folder>

The clip table is a JSON file. Source paths are relative to it:
  {"clips": {"splash_1": {"source": "w.wav", "start_s": 0, "length_s": null, "gain_db": 0},
             "lava_loop": {"source": "l.wav", "start_s": 0.3, "length_s": 8.2, "loop": true}}}

Each clip of content/element-sounds.ron must be in the table. One-shots become mono files and
loops become stereo files. A loop gets a crossfade of its end into its start. The program writes
Ogg Opus files at 48 kHz with a content hash in the name, and manifest.json.
It needs ffmpeg and numpy.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import numpy as np

RATE = 48_000
CROSSFADE_S = 0.25
EDGE_FADE_S = 0.002
END_FADE_S = 0.05
MAX_DOWNLOAD_BYTES = 600 * 1024
MAX_DECODED_BYTES = 12 * 1024 * 1024
SOUNDS = Path(__file__).resolve().parent.parent / "content" / "element-sounds.ron"


def run(args, data=None):
    return subprocess.run(args, input=data, check=True, capture_output=True).stdout


def read(source, channels, start_s, length_s):
    raw = run(["ffmpeg", "-v", "error", "-i", str(source), "-ac", str(channels),
               "-ar", str(RATE), "-f", "f32le", "-"])
    samples = np.frombuffer(raw, "<f4").astype(float).reshape(-1, channels)
    first = round(start_s * RATE)
    last = len(samples) if length_s is None else first + round(length_s * RATE)
    if last > len(samples) or last - first < RATE // 10:
        raise SystemExit(f"{source}: the start and the length do not agree with the file")
    return samples[first:last].copy()


def seamless(x):
    """Mixes the end of the loop into its start, with constant power."""
    n = round(CROSSFADE_S * RATE)
    up = np.sin(np.linspace(0, np.pi / 2, n))[:, None]
    body = x[:-n].copy()
    body[:n] = body[:n] * up + x[-n:] * up[::-1]
    return body


def faded(x):
    up, down = round(EDGE_FADE_S * RATE), min(len(x) // 2, round(END_FADE_S * RATE))
    x[:up] *= np.linspace(0, 1, up)[:, None]
    x[-down:] *= np.linspace(1, 0, down)[:, None]
    return x


def main(table_path, output):
    table = json.loads(table_path.read_text("utf-8"))["clips"]
    names = re.findall(r'\(name: "(\w+)", role:', SOUNDS.read_text("utf-8"))
    if set(names) != set(table):
        raise SystemExit(f"the table and {SOUNDS.name} differ: {sorted(set(names) ^ set(table))}")
    files, manifest, decoded = {}, {}, 0
    for name in names:
        clip = table[name]
        loop = clip.get("loop", False)
        channels = 2 if loop else 1
        x = read(table_path.parent / clip["source"], channels, clip.get("start_s", 0),
                 clip.get("length_s"))
        x = (seamless(x) if loop else faded(x)) * 10 ** (clip.get("gain_db", 0) / 20)
        peak = np.abs(x).max()
        if not 0.01 < peak <= 1:
            raise SystemExit(f"{name}: the peak level is {20 * np.log10(peak + 1e-9):.1f} dB")
        opus = run(["ffmpeg", "-v", "error", "-f", "f32le", "-ar", str(RATE), "-ac", str(channels),
                    "-i", "-", "-c:a", "libopus", "-b:a", "96k" if loop else "64k",
                    "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact",
                    "-f", "ogg", "-"], x.astype("<f4").tobytes())
        file = f"{name}-{hashlib.sha256(opus).hexdigest()[:10]}.opus"
        files[file] = opus
        manifest[name] = {"file": file, "duration_s": round(len(x) / RATE, 6)}
        if loop:
            manifest[name] |= {"loop_start_s": 0, "loop_end_s": round(len(x) / RATE, 6)}
        decoded += len(x) * channels * 4
        print(f"{name:16} {len(x) / RATE:6.2f} s {len(opus) / 1024:6.1f} KB "
              f"peak {20 * np.log10(peak):6.1f} dB")
    size = sum(map(len, files.values()))
    print(f"total {size / 1024:.0f} KB, decoded {decoded / 1024 / 1024:.1f} MB")
    if size > MAX_DOWNLOAD_BYTES or decoded > MAX_DECODED_BYTES:
        raise SystemExit("the clips are larger than the limits")
    output.mkdir(parents=True, exist_ok=True)
    for file, data in files.items():
        (output / file).write_bytes(data)
    text = json.dumps({"clips": manifest}, indent=2) + "\n"
    (output / "manifest.json").write_text(text, "utf-8", newline="\n")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
```

- [ ] **Step 2: Verify that it refuses an incomplete table**

```bash
mkdir -p tests/out/element-sound/table-check
echo '{"clips": {}}' > tests/out/element-sound/table-check/table.json
python scripts/prepare_element_clips.py tests/out/element-sound/table-check/table.json tests/out/element-sound/table-check/sfx
```

Expected: exit code 1, and a message that contains `the table and element-sounds.ron differ`. No `sfx` folder exists.

- [ ] **Step 3: Commit**

```bash
git add scripts/prepare_element_clips.py
git commit -m "Add the preparation of the element sound clips"
```

---

### Task 6: Listening test in the game

This task uses the sound suite that the operator supplied on 2026-12-22 (`element-foley`, license MIT OR Apache-2.0). Keep the clips out of the branch until the operator accepts them. The trial clone has no remote, thus a push from it is not possible.

- [ ] **Step 1: Make the trial clone**

Run in Git Bash, from the worktree:

```bash
trial="$LOCALAPPDATA/artificers_browser_build/element_sound_trial"
git clone --branch element-sound-composition . "$trial"
git -C "$trial" remote remove origin
```

- [ ] **Step 2: Write the clip table**

File `tests/out/element-sound/suite-table.json`. Git ignores this folder. The two loops repeat without a click, thus they have `"seamless": true` and `"channels": 1`. The gains are in `content/element-sounds.ron`.

```json
{
 "clips": {
  "fire_loop": {
   "source": "clip-inbox/element-foley/01-core/fire/fire_loop.wav",
   "loop": true,
   "seamless": true,
   "channels": 1
  },
  "lava_loop": {
   "source": "clip-inbox/element-foley/01-core/lava/lava_loop.wav",
   "loop": true,
   "seamless": true,
   "channels": 1
  },
  "impact_1": {
   "source": "clip-inbox/element-foley/01-core/stone/heavy_impact.wav"
  },
  "fire_burst_1": {
   "source": "clip-inbox/element-foley/01-core/fire/fire_burst_01.wav"
  },
  "splash_1": {
   "source": "clip-inbox/element-foley/01-core/water/water_splash_01.wav"
  },
  "fire_burst_2": {
   "source": "clip-inbox/element-foley/01-core/fire/fire_burst_02.wav"
  },
  "splash_2": {
   "source": "clip-inbox/element-foley/01-core/water/water_splash_02.wav"
  },
  "steam_quench_1": {
   "source": "clip-inbox/element-foley/01-core/steam/steam_quench_01.wav"
  },
  "steam_quench_2": {
   "source": "clip-inbox/element-foley/01-core/steam/steam_quench_02.wav"
  },
  "steam_quench_3": {
   "source": "clip-inbox/element-foley/01-core/steam/steam_quench_03.wav"
  }
 }
}
```

- [ ] **Step 3: Prepare the clips in the trial clone**

Run: `python scripts/prepare_element_clips.py tests/out/element-sound/suite-table.json "$trial/web/sfx"`
Expected: 10 lines, then `total 417 KB, decoded 7.4 MB`. The size can change by some KB with a different ffmpeg version.

- [ ] **Step 4: Start the trial build on port 8081**

The operator can have a different build on port 8080. Do not stop it, and do not use its `target` or `dist` folder.

```bash
tools="$LOCALAPPDATA/artificers_browser_build"
cd "$trial"
env -u NO_COLOR PATH="$(cygpath "$tools")/tools:$PATH" CARGO_TARGET_DIR="$(cygpath -m "$trial")/target" \
  CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=8 TRUNK_SKIP_VERSION_CHECK=true \
  trunk serve --offline --address 127.0.0.1 --port 8081 --dist "$(cygpath -m "$trial")/dist"
```

Expected: `INFO success`. The first build compiles all the dependencies.

- [ ] **Step 5: Make sure that the clips play**

The operator opens `http://127.0.0.1:8081/`, starts the Trial Lab, puts water on lava, and runs this line in the browser console:

```javascript
JSON.parse(window.__artificers_audio.snapshot())
```

Expected: `clipsReady` is `true`, `clipsFailed` and `errors` are 0, and `clipsPlayed` contains `splash_1` or `splash_2`.

- [ ] **Step 6: The operator listens**

| Test | Listen for |
| :--- | :--- |
| One drop of water on lava, then on a small fire | A short hiss. The Lava loop is not too loud for one drop |
| A flask of water on a fire that burns for more than one second | The fire decreases when the water touches it |
| Water that slowly increases on lava | The growth clips agree with the first gesture. This is the largest risk of the design |
| A large flood on lava | Weight and a long steam tail, with no distortion |
| Water that stays on lava for some seconds | The change from the clips to the synthesized `sustained_sizzle` bed |
| Oil or wood that catches fire | One burst, then the fire loop |
| Ice and snow near fire | A small hiss that does not repeat too frequently |
| A battle with many reactions | The composed sounds do not hide the spells |

- [ ] **Step 7: Adjust the values**

Change the values in `content/element-sounds.ron` of the trial clone, and listen again. When the operator accepts them, copy that file to the worktree. Then run `cargo test -p audio` and commit:

```bash
git add content/element-sounds.ron
git commit -m "Adjust the element sounds after the listening test"
```

If the operator changes a rule, for example the growth, change the specification first.

- [ ] **Step 8: Stop the trial server and record the result**

Add the decisions of the operator to section 5.1 and section 6 of the specification, and commit it. Then write the plan for part 2.

---

### Task 7: Final checks before the pull request

- [ ] **Step 1: Measure the tick time**

Build `artificers-cli` with `--release` from the branch and from its base commit. Do not run other heavy programs. Run each of the two programs three times for each scene, in turn:

```bash
artificers-cli bench --scene react --ticks 600 --size M --json
artificers-cli bench --scene fire --ticks 600 --size M --json
```

Expected: the best `tick_us.mean` of the branch is a maximum of 2% higher, and `final_hash` is equal.

- [ ] **Step 2: Run the full check**

Run: `scripts/ci.sh` in an environment with Nix.
Expected: `=== ci: all green`. This includes the comparison of the native build with `wasm32-wasip1`.

If the computer has no Nix, run the parts that it can run, and tell the operator which parts did not run. The pull request must show the result of the full check before the merge.

- [ ] **Step 3: Examine the files of the branch**

Run: `git diff --stat main...HEAD` and `git ls-files web/sfx`
Expected: `web/sfx/manifest.json` is the only file in `web/sfx`. No audio file is in the branch.

- [ ] **Step 4: Ask the operator before the push and the pull request**

The text of the pull request tells the project lead about the new fields of `TickStats`.

---

## Relation to the specification

| Section | Task |
| :--- | :--- |
| 4 Contact report | 1 |
| 5 Sound data, 5.1 start values | 2 |
| 6.1 Size | 2 |
| 6.2 Episode, 6.3 limits, 6.4 loops, 6.5 variation | 3 |
| 7 Playback: browser, fallback, existing patches | 3, 4 |
| 7 Playback: native | part 2 |
| 8 Clips: format, names, manifest, size limits | 5 |
| 8 Clips: final clips, credits, Ogg Vorbis files | part 2 |
| 9 Tests: simulation, coverage, composer, limits, performance | 1, 2, 3, 7 |
| 9 Tests: missing clip, browser playback | 4, 6 |
| 9 Tests: native output, assets, listening files | part 2 |
| 10 Order, step 4: listening test | 6 |
