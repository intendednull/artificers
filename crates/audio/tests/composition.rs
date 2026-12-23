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
fn a_reaction_that_increases_adds_heavier_accents_to_its_voice() {
    let mut r = Rig::new(true);
    let mut log = r.run(("Water", "Lava"), 1, 6);
    for n in [4, 12, 40, 100, 200] {
        log.extend(r.run(("Water", "Lava"), n, 9));
    }
    assert_eq!(starts(&log, false).len(), 1);
    let added = additions(&log);
    assert!(added.len() >= 2, "{added:?}");
    assert!(names(&added[0])[0].starts_with("splash_"));
    assert!(names(&added[0])[1].starts_with("steam_quench_"));
    assert!(names(&added[0]).contains(&"impact_1"));
}

#[test]
fn a_constant_reaction_keeps_the_steam_loop_and_repeats_accents() {
    let mut r = Rig::new(true);
    let log = r.run(("Water", "Lava"), 12, 360);
    assert_eq!(starts(&log, false).len(), 1, "one voice for the reaction");
    assert!((3..=5).contains(&additions(&log).len()));
    let steam: Vec<_> = starts(&log, true)
        .into_iter()
        .filter(|s| s.2[0].clip == "steam_loop")
        .collect();
    assert_eq!(steam.len(), 1);
    assert!(!r.d.active_sustained_beds().contains(&"sustained_sizzle"));
    // The loop stops after the reaction, and the next contact starts a new gesture.
    let stop = AudioCommand::Stop { voice: steam[0].0 };
    assert!(r.idle(90).contains(&stop));
    assert_eq!(starts(&r.run(("Water", "Lava"), 12, 5), false).len(), 1);
}

#[test]
fn the_steam_loop_follows_the_activity() {
    let mut r = Rig::new(true);
    let start = starts(&r.run(("Water", "Lava"), 60, 40), true);
    let steam = start
        .iter()
        .find(|s| s.2[0].clip == "steam_loop")
        .unwrap()
        .0;
    let level = |r: &Rig| {
        r.b.log.iter().rev().find_map(|c| match c {
            AudioCommand::Param { voice, gain, .. } if *voice == steam => Some(*gain),
            _ => None,
        })
    };
    let strong = level(&r).unwrap();
    r.run(("Water", "Lava"), 1, 60);
    let weak = level(&r).unwrap();
    r.run(("Water", "Lava"), 60, 30);
    let again = level(&r).unwrap();
    assert!(
        weak < strong / 2 && again > weak * 2,
        "{strong} {weak} {again}"
    );
}

#[test]
fn repeated_sounds_become_quieter_and_then_recover() {
    let mut r = Rig::new(true);
    let gain = |r: &mut Rig| {
        let log = r.run(("Water", "Fire"), 9, 8);
        r.idle(25);
        starts(&log, false)[0].2[1].gain
    };
    let gains: Vec<_> = (0..6).map(|_| gain(&mut r)).collect();
    assert!(gains[5] < gains[0] * 2 / 3, "{gains:?}");
    assert!(
        gains[5] > gains[0] / 4,
        "a repeated sound is not silent: {gains:?}"
    );
    r.idle(240);
    assert!(gain(&mut r) > gains[0] * 3 / 4);
}

#[test]
fn a_reaction_that_lost_its_voice_gets_a_new_voice() {
    let mut r = Rig::new(true);
    let mut s = TickStats::default();
    for pair in [
        ("Water", "Fire"),
        ("Water", "Lava"),
        ("Fire", "Oil"),
        ("Brimstone", "Water"),
    ] {
        r.contacts(&mut s, pair, 60, (256, 144));
    }
    let mut five = s;
    r.contacts(&mut five, ("Ice", "Lava"), 4, (256, 144));
    for _ in 0..20 {
        r.frame(&five);
    }
    // The four large reactions end. The small reaction continues.
    let log = r.run(("Ice", "Lava"), 4, 150);
    let s = starts(&log, false);
    assert!(
        !s.is_empty() && names(&s[0].2)[0].starts_with("ice_crackle_"),
        "{s:?}"
    );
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
    let mut loops = starts(&log, true);
    loops.retain(|l| names(&l.2) == ["lava_loop"]);
    assert_eq!(loops.len(), 1);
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
fn the_largest_reactions_keep_their_voices() {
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
    let played = starts(&log, false);
    assert_eq!(played.len(), 4);
    assert_eq!(r.d.voices_of(COMPOSED_PATCH), 4);
    // The small reactions have no Impact clip and no Burst clip. They can use only one voice.
    let large = played
        .iter()
        .map(|s| names(&s.2))
        .filter(|clips| clips.contains(&"impact_1") || clips[0].starts_with("fire_burst_"));
    assert_eq!(large.count(), 3);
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

/// A sandbox simulation with a block of `target` on a floor.
fn block_of(r: &Rig, target: &str) -> sim::Sim {
    let t = std::sync::Arc::new(r.t.clone());
    let mut init = sim::MatchInit::duel(51, &t);
    init.config.mode = sim::MatchMode::Sandbox;
    init.config.wind = sim::WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = sim::Level::flat(WIDTH, 288);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR) * usize::from(WIDTH)..].fill(r.mat("Bedrock"));
    for y in FLOOR - 60..FLOOR {
        let start = usize::from(y) * usize::from(WIDTH) + 180;
        level.cells[start..start + 160].fill(r.mat(target));
    }
    init.level = level;
    sim::Sim::new(t, &init).unwrap()
}
const WIDTH: u16 = 512;
const FLOOR: u16 = 200;
const DRAG_FRAMES: usize = 45;

/// The complete path from the simulation: a player drags `agent` through a block of `target`
/// again and again, as in Practice. Returns the commands of each frame.
fn drag_through(agent: &str, target: &str, drags: usize) -> Vec<Vec<AudioCommand>> {
    let mut r = Rig::new(true);
    let mut sim = block_of(&r, target);
    let mut log = Vec::new();
    for n in 0..drags * DRAG_FRAMES {
        let (drag, stamp) = ((n / DRAG_FRAMES) as u16, (n % DRAG_FRAMES) as u16);
        let paint = sim::SandboxOp::Paint {
            x: 200 + stamp * 7,
            y: FLOOR - 55 + drag * 9,
            mat: r.mat(agent),
            radius: 4,
        };
        let input = sim::TickInput {
            act: (stamp < 16).then_some(sim::Act::Sandbox(paint)),
            ..Default::default()
        };
        sim.tick(input, &mut Vec::new());
        let stats = *sim.stats();
        log.push(r.frame(&stats));
    }
    assert_eq!(r.b.count("quench"), 0);
    log
}

#[test]
fn each_drag_through_a_block_gets_a_sound() {
    for (agent, target) in [("Fire", "Ice"), ("Fire", "Snow"), ("Water", "Lava")] {
        let log = drag_through(agent, target, 6);
        for (i, drag) in log.chunks(DRAG_FRAMES).enumerate() {
            let first = drag
                .iter()
                .position(|frame| !starts(frame, false).is_empty() || !additions(frame).is_empty());
            assert!(
                first.is_some_and(|f| f <= 15),
                "{agent} through {target}, drag {i}: first sound at {first:?}"
            );
        }
        let all: Vec<_> = log.concat();
        let steam = starts(&all, true);
        let steam = steam.iter().filter(|s| s.2[0].clip == "steam_loop");
        assert_eq!(steam.count(), 1, "one steam loop for {agent} and {target}");
    }
}

#[test]
fn fire_through_ice_cracks_and_a_drag_never_plays_too_many_clips() {
    let log = drag_through("Fire", "Ice", 6);
    let mut ends: Vec<(VoiceId, usize)> = Vec::new();
    let mut cracks = 0;
    for (n, frame) in log.iter().enumerate() {
        ends.retain(|e| e.1 > n);
        for c in frame {
            if let AudioCommand::AddClips { voice, clips, .. } = c {
                cracks += names(clips)
                    .iter()
                    .filter(|c| c.starts_with("ice_"))
                    .count();
                for c in clips {
                    let ms = usize::from(c.delay_ms) + usize::from(c.length_ms.unwrap_or(0));
                    ends.push((*voice, n + ms * 60 / 1000));
                }
                assert!(ends.iter().filter(|e| e.0 == *voice).count() <= 8);
            }
        }
    }
    assert!(cracks >= 4, "{cracks}");
}

#[test]
fn simulated_water_on_lava_plays_splash_steam_and_the_lava_loop() {
    let log = drag_through("Water", "Lava", 1).concat();
    let first = starts(&log, false).remove(0).2;
    assert!(names(&first)[0].starts_with("splash_"));
    assert!(names(&first)[1].starts_with("steam_quench_"));
    assert!(
        starts(&log, true)
            .iter()
            .any(|s| s.2[0].clip == "lava_loop")
    );
}

/// A liquid that falls on a floor between two walls.
struct Pour {
    /// The commands and the number of cells that landed, for each frame.
    frames: Vec<(Vec<AudioCommand>, u32)>,
}

impl Pour {
    /// Drops `stamps` discs of `liquid` with `radius` from 90 cells above the floor.
    fn new(liquid: &str, stamps: u16, radius: u8, frames: u16) -> Pour {
        let mut r = Rig::new(true);
        let mut sim = block_of(&r, "Air");
        let mut out = Vec::new();
        for n in 0..frames {
            let paint = sim::SandboxOp::Paint {
                x: 200 + (n % 16) * 8,
                y: FLOOR - 90 + (n / 16) * 12,
                mat: r.mat(liquid),
                radius,
            };
            let input = sim::TickInput {
                act: (n < stamps).then_some(sim::Act::Sandbox(paint)),
                ..Default::default()
            };
            sim.tick(input, &mut Vec::new());
            let stats = *sim.stats();
            let landed = stats.liquids().iter().map(|l| l.landed).sum();
            out.push((r.frame(&stats), landed));
        }
        Pour { frames: out }
    }

    fn log(&self) -> Vec<AudioCommand> {
        self.frames.iter().flat_map(|f| f.0.clone()).collect()
    }

    /// The clips of all the gestures and accents.
    fn clips(&self) -> Vec<ClipStart> {
        let log = self.log();
        let first = starts(&log, false).into_iter().flat_map(|s| s.2);
        first.chain(additions(&log).into_iter().flatten()).collect()
    }

    /// The highest level of the loop `name`.
    fn loop_peak(&self, name: &str) -> u16 {
        let log = self.log();
        let loops = starts(&log, true);
        let voices: Vec<_> = loops.iter().filter(|s| s.2[0].clip == name).collect();
        let level = |c: &AudioCommand| match c {
            AudioCommand::Param { voice, gain, .. } if voices.iter().any(|v| v.0 == *voice) => {
                Some(*gain)
            }
            _ => None,
        };
        let first = voices.iter().map(|v| v.1);
        log.iter().filter_map(level).chain(first).max().unwrap_or(0)
    }
}

#[test]
fn a_liquid_flows_while_it_falls_and_splashes_when_it_lands() {
    for liquid in [
        "Water",
        "Oil",
        "Acid",
        "Lava",
        "Slime",
        "ArcaneFlux",
        "HexOoze",
    ] {
        let p = Pour::new(liquid, 16, 4, 240);
        let landing = p.frames.iter().position(|f| f.1 >= 16).unwrap();
        let sound = p
            .frames
            .iter()
            .position(|f| !starts(&f.0, false).is_empty());
        let sound = sound.unwrap_or_else(|| panic!("{liquid} is silent"));
        assert!(landing > 60, "{liquid} fell for {landing} frames");
        let flow = p.frames.iter().position(|f| !starts(&f.0, true).is_empty());
        assert!(flow.is_some_and(|f| f < 15), "{liquid} falls: {flow:?}");
        assert!(
            (landing..landing + 10).contains(&sound),
            "{liquid}: {landing} {sound}"
        );
    }
}

#[test]
fn a_larger_quantity_that_falls_is_louder() {
    // The liquid does not land in the first 60 frames.
    let peaks = [(1, 2), (4, 4), (60, 8)].map(|(n, radius)| {
        let p = Pour::new("Water", n, radius, 60);
        assert!(p.clips().is_empty(), "no splash during the fall");
        p.loop_peak("water_flow")
    });
    assert!(peaks[0] > 0, "{peaks:?}");
    assert!(peaks[0] < peaks[1] && peaks[1] < peaks[2], "{peaks:?}");
}

#[test]
fn a_larger_flow_changes_from_the_small_loop_to_the_large_loop() {
    let levels = [(1, 4), (16, 4), (90, 8)].map(|(n, radius)| {
        let p = Pour::new("Water", n, radius, 300);
        (p.loop_peak("water_flow"), p.loop_peak("water_rush"))
    });
    let [small, medium, large] = levels;
    assert!(small.0 > 2 * small.1, "{levels:?}");
    assert!(medium.0 > 0 && medium.1 > 0, "{levels:?}");
    assert!(large.1 > 2 * large.0, "{levels:?}");
    // A liquid with one loop uses it for all sizes.
    let oil = [(1, 4), (90, 8)].map(|(n, r)| Pour::new("Oil", n, r, 300).loop_peak("oil_flow"));
    assert!(oil[1] > 2 * oil[0], "{oil:?}");
}

#[test]
fn only_a_large_quantity_of_water_plays_the_wave_crash() {
    let crash = |liquid, n, radius| {
        let p = Pour::new(liquid, n, radius, 300);
        let mut clips = p.clips().into_iter();
        clips.any(|c| c.clip.starts_with("wave_crash") && c.gain > 200)
    };
    assert!(!crash("Water", 1, 4) && !crash("Water", 16, 4));
    assert!(crash("Water", 90, 8) && crash("Acid", 90, 8));
    assert!(!crash("Oil", 90, 8) && !crash("Slime", 90, 8));
}

#[test]
fn a_larger_pour_is_louder_and_deeper() {
    let pours = [(1, 2), (4, 4), (64, 8)].map(|(n, radius)| Pour::new("Water", n, radius, 300));
    let loudest = |p: &Pour| p.clips().iter().map(|c| c.gain).max().unwrap();
    let deepest = |p: &Pour| {
        let clips = p.clips();
        let splashes = clips.iter().filter(|c| c.clip.starts_with("splash_"));
        splashes.map(|c| c.rate).min().unwrap()
    };
    let gains = pours.each_ref().map(loudest);
    let rates = pours.each_ref().map(deepest);
    let flows = pours.each_ref().map(|p| p.loop_peak("water_flow"));
    assert!(gains[0] < gains[1] && gains[1] < gains[2], "{gains:?}");
    assert!(rates[0] > rates[1] && rates[1] > rates[2], "{rates:?}");
    assert!(flows[0] < flows[1] && flows[1] < flows[2], "{flows:?}");
    let heavy = |p: &Pour| {
        p.clips()
            .iter()
            .any(|c| c.clip == "impact_1" && c.gain > 100)
    };
    assert!(!heavy(&pours[0]) && !heavy(&pours[1]) && heavy(&pours[2]));
    let hits = pours.each_ref().map(|p| additions(&p.log()).len());
    assert!(
        hits[0] == 0 && hits[2] >= 2,
        "a large wave has several splashes: {hits:?}"
    );
}

#[test]
fn each_liquid_has_its_own_character() {
    for (liquid, splash, flow) in [
        ("Oil", "oil_splash_", "oil_flow"),
        ("Acid", "splash_", "water_flow"),
        ("Lava", "thick_splash_", "thick_flow"),
        ("Slime", "thick_splash_", "thick_flow"),
    ] {
        let p = Pour::new(liquid, 16, 4, 200);
        assert!(
            p.clips().iter().any(|c| c.clip.starts_with(splash)),
            "{liquid}"
        );
        assert!(p.loop_peak(flow) > 0, "{liquid} has no {flow}");
    }
}

#[test]
fn a_liquid_that_settled_is_silent() {
    for liquid in ["Water", "Oil", "Lava", "Slime"] {
        let p = Pour::new(liquid, 16, 4, 1200);
        let last = p.frames.iter().rposition(|f| {
            !starts(&f.0, false).is_empty()
                || !starts(&f.0, true).is_empty()
                || !additions(&f.0).is_empty()
        });
        assert!(last.unwrap() < 700, "{liquid}: {last:?}");
        let log = p.log();
        let stopped = |v: VoiceId| log.contains(&AudioCommand::Stop { voice: v });
        assert!(starts(&log, true).iter().all(|s| stopped(s.0)), "{liquid}");
    }
}

#[test]
fn a_pour_never_takes_the_voice_of_a_reaction() {
    let mut r = Rig::new(true);
    let mut s = TickStats::default();
    for pair in [
        ("Water", "Fire"),
        ("Water", "Lava"),
        ("Fire", "Oil"),
        ("Ice", "Lava"),
    ] {
        r.contacts(&mut s, pair, 2, (256, 144));
    }
    for _ in 0..30 {
        r.frame(&s);
    }
    let water = r.mat("Water");
    s.record_liquid(water, true, 500, (256, 144));
    let log: Vec<_> = (0..30).flat_map(|_| r.frame(&s)).collect();
    assert!(starts(&log, false).is_empty());
    assert!(!log.iter().any(|c| matches!(c, AudioCommand::Stop { .. })));
}

/// Oil on water on acid burns. The last oil cells stay on the water and continue to burn.
#[test]
fn a_fire_on_oil_and_water_is_silent_after_it_ends() {
    let mut r = Rig::new(true);
    let t = std::sync::Arc::new(r.t.clone());
    let mut init = sim::MatchInit::duel(51, &t);
    init.config.mode = sim::MatchMode::Sandbox;
    init.config.wind = sim::WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = sim::Level::flat(WIDTH, 288);
    level.spawns = vec![(24, FLOOR - 1)];
    let row = usize::from(WIDTH);
    level.cells[usize::from(FLOOR) * row..].fill(r.mat("Bedrock"));
    for (rows, name) in [(174..180, "Oil"), (180..190, "Water"), (190..200, "Acid")] {
        for y in rows {
            level.cells[y * row + 100..y * row + 302].fill(r.mat("Bedrock"));
            level.cells[y * row + 102..y * row + 300].fill(r.mat(name));
        }
    }
    init.level = level;
    let mut sim = sim::Sim::new(t, &init).unwrap();
    let mut log = Vec::new();
    for n in 0..1800u16 {
        let paint = sim::SandboxOp::Paint {
            x: 150 + (n % 6) * 20,
            y: 176,
            mat: r.mat("Ember"),
            radius: 3,
        };
        let input = sim::TickInput {
            act: (n < 6).then_some(sim::Act::Sandbox(paint)),
            ..Default::default()
        };
        sim.tick(input, &mut Vec::new());
        let stats = *sim.stats();
        log.push(r.frame(&stats));
    }
    assert!(!starts(&log[..600].concat(), false).is_empty());
    let late = log[900..].concat();
    assert!(late.is_empty(), "{late:?}");
}

#[test]
fn a_trickle_plays_one_gesture_and_its_steam_loop_stops() {
    let mut r = Rig::new(true);
    let mut log = Vec::new();
    for _ in 0..60 {
        log.extend(r.run(("Water", "Fire"), 1, 1));
        log.extend(r.idle(3));
    }
    assert_eq!(starts(&log, false).len(), 1);
    assert!(additions(&log).is_empty());
    for (voice, _, clips) in starts(&log, true) {
        if clips[0].clip == "steam_loop" {
            assert!(log.contains(&AudioCommand::Stop { voice }));
        }
    }
}
