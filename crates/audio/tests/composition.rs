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
    assert!(names(&s[0].2)[0].starts_with("fire_burst_"));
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
            clips.contains(&"impact_1") || clips[0].starts_with("fire_burst_"),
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

/// The complete path: water falls on lava in the simulation, and the director composes the sound.
#[test]
fn simulated_water_on_lava_plays_splash_steam_and_the_lava_loop() {
    const WIDTH: u16 = 512;
    const FLOOR: u16 = 200;
    let mut r = Rig::new(true);
    let t = std::sync::Arc::new(r.t.clone());
    let mut init = sim::MatchInit::duel(51, &t);
    init.config.mode = sim::MatchMode::Sandbox;
    init.config.wind = sim::WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = sim::Level::flat(WIDTH, 288);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR) * usize::from(WIDTH)..].fill(r.mat("Bedrock"));
    let mut fill = |rows: std::ops::Range<u16>, name| {
        for y in rows {
            let start = usize::from(y) * usize::from(WIDTH) + 236;
            level.cells[start..start + 40].fill(r.mat(name));
        }
    };
    fill(FLOOR - 30..FLOOR - 20, "Water");
    fill(FLOOR - 6..FLOOR, "Lava");
    init.level = level;
    let mut sim = sim::Sim::new(t, &init).unwrap();
    let mut log = Vec::new();
    for _ in 0..180 {
        sim.tick(sim::TickInput::default(), &mut Vec::new());
        let stats = *sim.stats();
        log.extend(r.frame(&stats));
    }
    let played: Vec<_> = starts(&log, false);
    let first = names(&played[0].2);
    assert!(first[0].starts_with("splash_") && first[1].starts_with("steam_quench_"));
    let loops = starts(&log, true);
    assert_eq!(names(&loops[0].2), ["lava_loop"]);
    assert_eq!(r.b.count("quench"), 0);
}
