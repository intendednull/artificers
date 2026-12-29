//! The shipped `content/audio.ron` director section, against the shipped sfx class list and the
//! synth patches of the same file.

use audio::{AudioCommand, AudioDirector, ClassPlay, Cue, DirectorConfig, NullBackend, View};
use serde::Deserialize;
use sim::{Px, SimEvent, TeamId, TickStats, TurnPhase};

const AUDIO_RON: &str = include_str!("../../../content/audio.ron");
const SFX_RON: &str = include_str!("../../../content/sfx.ron");

/// Just the names and loop flags of B1's synth patches (`content::present::Patch`).
#[derive(Deserialize)]
#[serde(rename = "Audio")]
struct Synth {
    patches: Vec<SynthPatch>,
}

#[derive(Deserialize)]
#[serde(rename = "Patch")]
struct SynthPatch {
    name: String,
    #[serde(default)]
    looped: bool,
}

fn classes() -> Vec<String> {
    ron::from_str(SFX_RON).expect("sfx.ron parses")
}

fn shipped() -> (DirectorConfig, AudioDirector) {
    let cfg = DirectorConfig::from_audio_ron(AUDIO_RON).expect("director section parses");
    let d = AudioDirector::new(&cfg, &classes()).expect("director section compiles");
    (cfg, d)
}

#[test]
fn every_director_patch_exists_in_patches_and_agrees_on_looping() {
    let (cfg, _) = shipped();
    let synth: Synth = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(AUDIO_RON)
        .expect("patches parse");
    let mut loops: Vec<&str> = cfg
        .classes
        .iter()
        .filter_map(|c| match &c.play {
            ClassPlay::Loop { patch, .. } => Some(patch.as_str()),
            ClassPlay::Burst { .. } => None,
        })
        .collect();
    loops.extend(
        cfg.ambience
            .iter()
            .flat_map(|a| a.beds.iter().map(String::as_str)),
    );
    if let Some(m) = &cfg.music {
        for l in [&m.menu, &m.crafting, &m.in_match, &m.sudden_death] {
            loops.extend(l.iter().map(String::as_str));
        }
    }
    loops.extend(cfg.hover.iter().filter_map(|h| match h {
        ClassPlay::Loop { patch, .. } => Some(patch.as_str()),
        ClassPlay::Burst { .. } => None,
    }));
    loops.extend(cfg.sustained.iter().map(|s| s.patch.as_str()));
    loops.extend(cfg.retreat.as_ref().and_then(|r| r.pulse.as_deref()));
    for p in &cfg.patches {
        let s = synth
            .patches
            .iter()
            .find(|s| s.name == p.name)
            .unwrap_or_else(|| panic!("director patch `{}` has no synth patch", p.name));
        let looped = loops.contains(&p.name.as_str());
        assert_eq!(
            s.looped, looped,
            "`{}`: synth looped vs director role",
            p.name
        );
    }
    // Every sfx class has a director binding.
    for c in classes() {
        assert!(
            cfg.classes.iter().any(|r| r.class == c),
            "class `{c}` unbound"
        );
    }
}

#[test]
fn shipped_director_runs_a_turn_within_caps() {
    let (_, mut d) = shipped();
    let mut b = NullBackend::default();
    let view = View {
        x: 256,
        y: 144,
        width: 512,
        height: 288,
        underground: false,
    };
    let class = |name: &str| classes().iter().position(|c| c == name).unwrap() as u8;
    let (fire, gunpowder) = (class("fire"), class("gunpowder"));
    d.cue(&Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    let phase = |phase| SimEvent::PhaseChanged {
        phase,
        turn: 1,
        round: 1,
    };
    let mut ticks = 0;
    for t in 0..400i32 {
        let mut ev = Vec::new();
        let mut s = TickStats::default();
        match t {
            0 => ev.push(phase(TurnPhase::TurnIntro)),
            60 => ev.push(phase(TurnPhase::Action)),
            100 => ev.push(phase(TurnPhase::Retreat)),
            280 => ev.push(phase(TurnPhase::Chaos)),
            _ => {}
        }
        if (100..340).contains(&t) {
            for i in 0..300 {
                s.record(gunpowder, ((t + i) % 512) as u16);
                s.record(fire, 300);
            }
            ev.extend((0..20).map(|i| SimEvent::Explosion {
                at: Px { x: t + i, y: 0 },
                radius: 10,
            }));
        }
        d.sim_tick(&s, &ev);
        d.frame(view);
        assert!(d.voices_of("gunpowder") <= 4, "tick {t}");
        assert!(d.active_voices() <= 24, "tick {t}");
        let n = b.log.len();
        d.drain(&mut b);
        ticks += b.log[n..]
            .iter()
            .filter(|c| matches!(c, AudioCommand::Play { patch, .. } if patch == "retreat_tick"))
            .count();
    }
    assert_eq!(ticks, 8, "retreat watch ticks over a 180-tick retreat");
    assert_eq!(b.count("sting_turn_intro"), 1);
    assert_eq!(b.count("retreat_pulse"), 1);
    assert_eq!(b.count("fire"), 1);
    // Retreat ended at 280 (pulse stopped), the fire at 340 (faded out): only the match music and the beds remain.
    assert_eq!(b.live_loops(), vec!["match_pulse", "rain", "cellar_wind"]);
}

#[test]
fn storm_bands_have_distinct_shipped_cues() {
    use sim::StormCue::*;
    for (cue, name) in [
        (Acid, "quench"),
        (Oil, "flask"),
        (Embers, "gas_flash"),
        (Highest, "foundry_bell"),
        (Lightning, "cloud_discharge"),
        (Meteor, "stamp_shatter"),
    ] {
        let (_, mut d) = shipped();
        let mut b = NullBackend::default();
        let mut stats = TickStats::default();
        stats.storm_cue = Some(cue);
        d.sim_tick(&stats, &[]);
        d.frame(View {
            x: 256,
            y: 144,
            width: 512,
            height: 288,
            underground: false,
        });
        d.drain(&mut b);
        assert_eq!(b.count(name), 1, "{cue:?}");
    }
}

#[test]
fn swift_cast_triggers_dedicated_swift_cast_patch() {
    let (_, mut d) = shipped();
    let mut b = NullBackend::default();
    let view = View {
        x: 256,
        y: 144,
        width: 512,
        height: 288,
        underground: false,
    };
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::SwiftCast {
            artificer: sim::ArtificerId(0),
            utility: 0,
        }],
    );
    d.frame(view);
    d.drain(&mut b);
    assert_eq!(b.count("swift_cast"), 1);
    assert_eq!(b.count("cast"), 0);
}

#[test]
fn shipped_streamed_mode_has_zero_ambience_or_procedural_music_beds() {
    let (_, mut d) = shipped();
    d.set_streamed_music(true);
    let mut b = NullBackend::default();
    let view = View {
        x: 256,
        y: 144,
        width: 512,
        height: 288,
        underground: false,
    };
    d.cue(&Cue::Menu);
    for _ in 0..800 {
        d.frame(view);
    }
    d.cue(&Cue::Crafting);
    d.frame(view);
    d.cue(&Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::PhaseChanged {
            phase: TurnPhase::TurnIntro,
            turn: 1,
            round: 1,
        }],
    );
    d.frame(view);
    d.sim_tick(&TickStats::default(), &[SimEvent::SuddenDeath { round: 8 }]);
    d.frame(view);
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: sim::Outcome::Win(TeamId(0)),
        }],
    );
    d.frame(view);
    d.drain(&mut b);

    for patch in [
        "rain",
        "cellar_wind",
        "drone_menu",
        "match_pulse",
        "sd_bed",
        "chord_swell",
        "sting_victory",
        "sting_defeat",
        "sting_turn_intro",
    ] {
        assert_eq!(
            b.count(patch),
            0,
            "shipped director emitted `{patch}` in streamed mode"
        );
    }
    assert!(b.live_loops().is_empty(), "{:?}", b.live_loops());
    assert_eq!(b.count("sudden_death"), 1);
}

#[test]
fn shipped_fallback_ambience_beds_are_gentle() {
    #[derive(Deserialize)]
    #[serde(rename = "Audio")]
    struct AudioLayers {
        patches: Vec<PatchLayers>,
    }
    #[derive(Deserialize)]
    #[serde(rename = "Patch")]
    struct PatchLayers {
        name: String,
        layers: Vec<LayerGain>,
    }
    #[derive(Deserialize)]
    #[serde(rename = "Layer")]
    struct LayerGain {
        #[serde(default)]
        gain_db: f32,
    }
    let parsed: AudioLayers = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(AUDIO_RON)
        .expect("audio.ron patches parse");
    for bed in ["rain", "cellar_wind"] {
        let p = parsed
            .patches
            .iter()
            .find(|p| p.name == bed)
            .unwrap_or_else(|| panic!("missing bed `{bed}`"));
        for l in &p.layers {
            assert!(
                l.gain_db <= -30.0,
                "fallback bed `{bed}` layer too loud ({} dB > -30 dB)",
                l.gain_db
            );
        }
    }
}

#[test]
fn terrain_stamp_events_play_dedicated_patches_and_respect_voice_caps() {
    use sim::{MatId, StampKind};

    let (_, mut d) = shipped();
    let mut b = NullBackend::default();
    let view = View {
        x: 256,
        y: 144,
        width: 512,
        height: 288,
        underground: false,
    };
    d.cue(&Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    d.frame(view);
    d.drain(&mut b);
    b.log.clear();

    for (i, (kind, expect_patch)) in [
        (StampKind::Fill, "stamp_fill"),
        (StampKind::Erase, "stamp_erase"),
        (StampKind::Shatter, "stamp_shatter"),
        (StampKind::Transmute, "stamp_transmute"),
    ]
    .into_iter()
    .enumerate()
    {
        // Space stamps by 10 frames so each kind clears min_gap cleanly.
        for _ in 0..10 {
            d.frame(view);
        }
        d.sim_tick(
            &TickStats::default(),
            &[SimEvent::Stamp {
                kind,
                at: Px {
                    x: 220 + (i as i32) * 20,
                    y: 144,
                },
                to: Px {
                    x: 260 + (i as i32) * 20,
                    y: 144,
                },
                size: 24,
                mat: MatId(2),
            }],
        );
        d.frame(view);
        d.drain(&mut b);
        assert_eq!(
            b.count(expect_patch),
            1,
            "expected `{expect_patch}` for {kind:?}"
        );
    }

    // Flood 120 rapid Shatter/Fill stamps across 40 frames: P0A caps must hold with zero runaway voices.
    for t in 0..40i32 {
        let evs = [
            SimEvent::Stamp {
                kind: StampKind::Shatter,
                at: Px { x: 256, y: 144 },
                to: Px { x: 256, y: 144 },
                size: 64,
                mat: MatId::AIR,
            },
            SimEvent::Stamp {
                kind: StampKind::Fill,
                at: Px { x: 256, y: 144 },
                to: Px { x: 260 + t, y: 144 },
                size: 13,
                mat: MatId(5),
            },
        ];
        d.sim_tick(&TickStats::default(), &evs);
        d.frame(view);
        assert!(
            d.active_voices() <= 12,
            "frame {t}: active voices {} exceeded P0A cap 12",
            d.active_voices()
        );
        assert!(d.voices_of("stamp_shatter") <= 2);
        assert!(d.voices_of("stamp_fill") <= 2);
    }
    assert!(
        d.active_sustained_beds().contains(&"sustained_rumble"),
        "repeated shatter stamps must engage sustained_rumble bed"
    );

    // Background sim silence gate must immediately silence all stamp SFX.
    d.set_sim_active(false);
    d.drain(&mut b);
    b.log.clear();
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Stamp {
            kind: StampKind::Shatter,
            at: Px { x: 256, y: 144 },
            to: Px { x: 256, y: 144 },
            size: 64,
            mat: MatId::AIR,
        }],
    );
    d.frame(view);
    d.drain(&mut b);
    assert_eq!(b.count("stamp_shatter"), 0);
}
