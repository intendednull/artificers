//! Scripted event sequences through the director into the null backend (G1).

use audio::{
    AudioCommand, AudioDirector, Bus, ConfigError, Cue, DirectorConfig, MusicIntensity, MusicState,
    NullBackend, Settings, View,
};
use sim::{
    ArtificerId, BodyId, DamageCause, DamageKind, Outcome, Px, SeatId, SimEvent, TeamId, TickStats,
    TurnPhase,
};

const CLASSES: [&str; 12] = [
    "fire",
    "acid",
    "quench",
    "gunpowder",
    "gas_flash",
    "electric",
    "flask",
    "crystal",
    "bounce",
    "slime_flux",
    "hexooze",
    "warp",
];
const FIRE: u8 = 0;
const GUNPOWDER: u8 = 3;

const VIEW: View = View {
    x: 256,
    y: 0,
    width: 512,
    height: 0,
    underground: false,
};

fn config() -> DirectorConfig {
    DirectorConfig::from_audio_ron(include_str!("fixtures/audio.ron")).expect("fixture parses")
}

fn director() -> AudioDirector {
    AudioDirector::new(&config(), &CLASSES).expect("fixture compiles")
}

/// Drives one frame with one sim tick; returns the commands it produced.
struct Rig {
    d: AudioDirector,
    b: NullBackend,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            d: director(),
            b: NullBackend::default(),
        }
    }

    fn tick(&mut self, stats: &TickStats, events: &[SimEvent]) -> Vec<AudioCommand> {
        self.d.sim_tick(stats, events);
        self.d.frame(VIEW);
        self.flush()
    }

    fn idle(&mut self) -> Vec<AudioCommand> {
        self.tick(&TickStats::default(), &[])
    }

    fn cue(&mut self, cue: Cue) -> Vec<AudioCommand> {
        self.d.cue(&cue);
        self.flush()
    }

    fn flush(&mut self) -> Vec<AudioCommand> {
        let start = self.b.log.len();
        self.d.drain(&mut self.b);
        self.b.log[start..].to_vec()
    }
}

fn phase(phase: TurnPhase, round: u16) -> SimEvent {
    SimEvent::PhaseChanged {
        phase,
        turn: 1,
        round,
    }
}

fn explosion(x: i32) -> SimEvent {
    SimEvent::Explosion {
        at: Px { x, y: 100 },
        radius: 12,
    }
}

fn plays<'a>(cmds: &'a [AudioCommand], patch: &str) -> Vec<&'a AudioCommand> {
    cmds.iter()
        .filter(|c| matches!(c, AudioCommand::Play { patch: p, .. } if p == patch))
        .collect()
}

#[test]
fn gunpowder_chain_reaction_stays_within_voice_caps() {
    let mut r = Rig::new();
    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    let mut max_boom = 0;
    let mut max_all = 0;
    let mut booms_started = 0;
    // 90 ticks of a fuse running across the map: 40 explosions and hundreds of gunpowder
    // reaction cells every tick.
    for t in 0..90i32 {
        let mut stats = TickStats::default();
        for c in 0..300u16 {
            stats.record(GUNPOWDER, (t as u16 * 5 + c) % 512);
        }
        let events: Vec<SimEvent> = (0..40).map(|i| explosion(t * 5 + i)).collect();
        let cmds = r.tick(&stats, &events);
        booms_started += plays(&cmds, "gunpowder").len();
        max_boom = max_boom.max(r.d.voices_of("gunpowder"));
        max_all = max_all.max(r.d.active_voices());
        assert!(
            plays(&cmds, "gunpowder").len() <= 1,
            "min_gap 3: at most one start per frame, tick {t}"
        );
    }
    assert!(max_boom <= 4, "UA §2.2 gunpowder cap is 4, saw {max_boom}");
    assert!(max_all <= 24);
    // 90 frames, min_gap 3 → 30 starts, not 3600 explosions + 90 bursts.
    assert_eq!(booms_started, 30);
    let s = r.d.stats();
    assert!(s.dropped_gap > 3000, "{s:?}");
}

#[test]
fn gunpowder_ducks_ambience_then_restores() {
    let mut r = Rig::new();
    r.idle();
    assert_eq!(r.b.bus_level(Bus::Ambience), Some(1000));
    r.tick(&TickStats::default(), &[explosion(256)]);
    assert_eq!(r.b.bus_level(Bus::Ambience), Some(501), "-6 dB");
    for _ in 0..29 {
        r.idle();
    }
    assert_eq!(r.b.bus_level(Bus::Ambience), Some(501), "held 30 frames");
    r.idle();
    assert_eq!(r.b.bus_level(Bus::Ambience), Some(1000), "released");
}

#[test]
fn burst_of_triggers_in_one_frame_never_churns() {
    // A patch with no gap: 50 hits in one frame start `cap` voices and drop the rest; voices
    // started this frame are never stolen.
    let mut cfg = config();
    for p in &mut cfg.patches {
        if p.name == "flask" {
            p.min_gap = 0;
        }
    }
    cfg.events.push(audio::EventRule {
        on: audio::EventKey::Impact,
        patch: "flask".into(),
    });
    let mut d = AudioDirector::new(&cfg, &CLASSES).unwrap();
    let events: Vec<SimEvent> = (0..50)
        .map(|i| SimEvent::Impact {
            body: BodyId(i),
            at: Px { x: 10, y: 10 },
            mat: sim::MatId(1),
        })
        .collect();
    d.sim_tick(&TickStats::default(), &events);
    let mut b = NullBackend::default();
    d.drain(&mut b);
    assert_eq!(b.count("flask"), 4);
    assert!(!b.log.iter().any(|c| matches!(c, AudioCommand::Stop { .. })));
    // Next frame, a new hit steals the oldest flask voice.
    d.frame(VIEW);
    d.sim_tick(&TickStats::default(), &events[..1]);
    let start = b.log.len();
    d.drain(&mut b);
    let new = &b.log[start..];
    let stop = new
        .iter()
        .position(|c| matches!(c, AudioCommand::Stop { .. }));
    let play = new
        .iter()
        .position(|c| matches!(c, AudioCommand::Play { patch, .. } if patch == "flask"));
    assert!(stop.is_some() && stop < play, "steal before start: {new:?}");
    assert_eq!(plays(new, "flask").len(), 1);
    assert_eq!(d.voices_of("flask"), 4);
}

#[test]
fn global_budget_steals_lowest_priority_and_spares_ui() {
    let mut cfg = config();
    cfg.max_voices = 3;
    let mut d = AudioDirector::new(&cfg, &CLASSES).unwrap();
    let mut b = NullBackend::default();
    d.cue(&Cue::Ui("ui_page".into())); // priority 100
    d.frame(VIEW);
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Impact {
            body: BodyId(0),
            at: Px { x: 0, y: 0 },
            mat: sim::MatId(1),
        }],
    ); // impact, priority 50
    let mut cast = TickStats::default();
    cast.record(5, 100); // electric, priority 50
    d.sim_tick(&cast, &[]);
    d.frame(VIEW);
    d.drain(&mut b);
    assert_eq!(d.active_voices(), 3);
    // A cast (70) must steal the oldest priority-50 voice (the impact), not the UI tab.
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Cast {
            artificer: ArtificerId(0),
            slot: 0,
            aim: 0,
            power: 50,
        }],
    );
    let start = b.log.len();
    d.drain(&mut b);
    let new = b.log[start..].to_vec();
    assert_eq!(
        new[0],
        AudioCommand::Stop {
            voice: audio::VoiceId(2)
        },
        "{new:?}"
    );
    assert_eq!(d.voices_of("ui_page"), 1);
    assert_eq!(d.voices_of("impact"), 0);
    // A low-priority hit with only higher-priority voices left is dropped.
    let before = d.stats().dropped_cap;
    d.frame(VIEW);
    d.sim_tick(&cast, &[]);
    assert!(d.voices_of("electric") == 1 && d.stats().dropped_cap == before);
    d.frame(VIEW);
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Impact {
            body: BodyId(1),
            at: Px { x: 0, y: 0 },
            mat: sim::MatId(1),
        }],
    );
    assert_eq!(d.active_voices(), 3);
}

#[test]
fn retreat_watch_ticks_start_and_stop_with_the_phase() {
    let mut r = Rig::new();
    r.cue(Cue::MatchStarted {
        local_team: None,
        retreat_ticks: 180,
        map: None,
    });
    r.idle();
    let mut tick_at = Vec::new();
    let enter = r.tick(&TickStats::default(), &[phase(TurnPhase::Retreat, 1)]);
    assert_eq!(plays(&enter, "retreat_pulse").len(), 1);
    assert_eq!(plays(&enter, "retreat_tick").len(), 1);
    tick_at.push(0);
    assert_eq!(r.b.live_loops(), vec!["rain", "retreat_pulse"]);
    for t in 1..180 {
        let cmds = r.idle();
        if !plays(&cmds, "retreat_tick").is_empty() {
            tick_at.push(t);
        }
    }
    // 2/s (every 30 ticks), every 15 in the final 60 ticks (UA §2.3).
    assert_eq!(tick_at, vec![0, 30, 60, 90, 120, 135, 150, 165]);
    let exit = r.tick(&TickStats::default(), &[phase(TurnPhase::Chaos, 1)]);
    assert!(plays(&exit, "retreat_tick").is_empty());
    assert_eq!(r.b.live_loops(), vec!["rain"], "pulse stopped");
    for _ in 0..120 {
        assert!(plays(&r.idle(), "retreat_tick").is_empty());
    }
}

#[test]
fn retreat_cut_short_by_match_end_stops_the_watch() {
    let mut r = Rig::new();
    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(1)),
        retreat_ticks: 180,
        map: None,
    });
    r.tick(&TickStats::default(), &[phase(TurnPhase::Retreat, 1)]);
    r.idle();
    let end = r.tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: Outcome::Win(TeamId(1)),
        }],
    );
    // The pulse loop and the still-ringing watch tick are both cut.
    let stops = end
        .iter()
        .filter(|c| matches!(c, AudioCommand::Stop { .. }))
        .count();
    assert_eq!(stops, 2, "{end:?}");
    assert_eq!(r.b.live_loops(), vec!["rain"]);
}

#[test]
fn mute_and_settings_silence_everything() {
    let mut r = Rig::new();
    r.idle();
    assert_eq!(r.b.bus_level(Bus::Master), Some(1000));
    r.d.set_settings(Settings {
        muted: true,
        ..Settings::default()
    });
    r.flush();
    assert_eq!(r.b.bus_level(Bus::Master), Some(0));
    let mut fire = TickStats::default();
    fire.record(GUNPOWDER, 30);
    let cmds = r.tick(&fire, &[explosion(10), phase(TurnPhase::TurnIntro, 1)]);
    assert!(
        !cmds.iter().any(|c| matches!(c, AudioCommand::Play { .. })),
        "{cmds:?}"
    );
    assert!(r.cue(Cue::Ui("ui_click".into())).is_empty());
    assert_eq!(r.d.active_voices(), 0);
    assert!(r.d.stats().dropped_muted >= 3);

    r.d.set_settings(Settings {
        master: 80,
        sfx: 0,
        ambience: 35,
        muted: false,
        ..Settings::default()
    });
    r.flush();
    assert_eq!(r.b.bus_level(Bus::Master), Some(800));
    assert_eq!(r.b.bus_level(Bus::Sfx), Some(0));
    assert_eq!(r.b.bus_level(Bus::Ambience), Some(350));
    assert_eq!(
        plays(&r.cue(Cue::Ui("ui_click".into())), "ui_click").len(),
        1
    );
}

fn intensities(cmds: &[AudioCommand]) -> Vec<MusicIntensity> {
    cmds.iter()
        .filter_map(|c| match c {
            AudioCommand::MusicIntensity { intensity } => Some(*intensity),
            _ => None,
        })
        .collect()
}

#[test]
fn match_start_sends_a_changed_map_before_the_music() {
    let start = |map: Option<&str>| Cue::MatchStarted {
        local_team: None,
        retreat_ticks: 180,
        map: map.map(str::to_owned),
    };
    let order = |cmds: &[AudioCommand]| -> Vec<String> {
        cmds.iter()
            .filter_map(|c| match c {
                AudioCommand::MusicMap { map } => Some(format!("map {map:?}")),
                AudioCommand::Music { state, .. } => Some(format!("{state:?}")),
                _ => None,
            })
            .collect()
    };
    let mut r = Rig::new();
    let first = r.cue(start(Some("sunken_orchard")));
    assert_eq!(order(&first), ["map Some(\"sunken_orchard\")", "Match"]);
    r.cue(Cue::Menu);
    let same = r.cue(start(Some("sunken_orchard")));
    assert_eq!(order(&same), ["Match"]);
    // A player's own map has no id, so the default battle music returns.
    let own = r.cue(start(None));
    assert_eq!(order(&own), ["map None"]);
}

#[test]
fn music_intensity_is_sent_once_and_sudden_death_overrides_it() {
    let start = || Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    };
    let mut r = Rig::new();
    r.cue(start());
    let active = r.cue(Cue::MusicIntensity(MusicIntensity::Active));
    assert_eq!(intensities(&active), [MusicIntensity::Active]);
    let repeated = r.cue(Cue::MusicIntensity(MusicIntensity::Active));
    assert!(intensities(&repeated).is_empty());

    let sd = r.tick(&TickStats::default(), &[SimEvent::SuddenDeath { round: 8 }]);
    assert_eq!(intensities(&sd), [MusicIntensity::Critical]);
    let hidden = r.cue(Cue::MusicIntensity(MusicIntensity::Calm));
    assert!(
        intensities(&hidden).is_empty(),
        "sudden death keeps Critical"
    );

    let next = r.cue(start());
    assert_eq!(intensities(&next), [MusicIntensity::Calm]);
}

#[test]
fn music_follows_match_phases() {
    let mut r = Rig::new();
    r.cue(Cue::Menu);
    assert_eq!(r.b.music(), Some((MusicState::Menu, 0)));
    r.cue(Cue::Lobby);
    assert_eq!(r.b.music(), Some((MusicState::Lobby, 0)));
    let repeated = r.cue(Cue::Lobby);
    assert!(
        !repeated
            .iter()
            .any(|cmd| matches!(cmd, AudioCommand::Music { .. }))
    );
    r.cue(Cue::Crafting);
    assert_eq!(r.b.music(), Some((MusicState::Crafting, 0)));
    r.cue(Cue::Menu);
    assert_eq!(r.b.music(), Some((MusicState::Menu, 0)));
    r.cue(Cue::Lobby);
    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    assert_eq!(r.b.music(), Some((MusicState::Match, 0)));
    let intro = r.tick(&TickStats::default(), &[phase(TurnPhase::TurnIntro, 1)]);
    assert_eq!(plays(&intro, "sting_turn_intro").len(), 1);

    let sd = r.tick(&TickStats::default(), &[SimEvent::SuddenDeath { round: 8 }]);
    assert_eq!(plays(&sd, "sudden_death").len(), 1);
    assert_eq!(r.b.music(), Some((MusicState::SuddenDeath, 0)));
    // Half a step every 2 rounds.
    for (round, want) in [(8, 0), (9, 0), (10, 1), (11, 1), (12, 2)] {
        r.tick(&TickStats::default(), &[phase(TurnPhase::TurnIntro, round)]);
        assert_eq!(
            r.b.music(),
            Some((MusicState::SuddenDeath, want)),
            "round {round}"
        );
    }
    let n = r.b.log.len();
    r.tick(&TickStats::default(), &[phase(TurnPhase::Action, 12)]);
    assert!(
        !r.b.log[n..]
            .iter()
            .any(|c| matches!(c, AudioCommand::Music { .. })),
        "no repeat when unchanged"
    );

    r.tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: Outcome::Win(TeamId(0)),
        }],
    );
    assert_eq!(r.b.music(), Some((MusicState::Victory, 0)));
    r.cue(Cue::Menu);
    assert_eq!(r.b.music(), Some((MusicState::Menu, 0)));

    for (local, outcome, want) in [
        (Some(TeamId(0)), Outcome::Win(TeamId(1)), MusicState::Defeat),
        (Some(TeamId(0)), Outcome::Draw, MusicState::Defeat),
        (None, Outcome::Win(TeamId(1)), MusicState::Victory),
    ] {
        r.cue(Cue::MatchStarted {
            local_team: local,
            retreat_ticks: 180,
            map: None,
        });
        r.tick(&TickStats::default(), &[SimEvent::MatchEnded { outcome }]);
        assert_eq!(r.b.music(), Some((want, 0)), "{local:?} {outcome:?}");
    }
}

#[test]
fn fire_loop_follows_intensity_and_pans_from_centroid() {
    let mut r = Rig::new();
    let fire = |n: u16, x: u16| {
        let mut s = TickStats::default();
        for _ in 0..n {
            s.record(FIRE, x);
        }
        s
    };
    // 200 of 400 cells, centred on the right edge of the view.
    let cmds = r.tick(&fire(200, 512), &[]);
    let p = plays(&cmds, "fire");
    assert_eq!(p.len(), 1);
    let AudioCommand::Play {
        gain, pan, looping, ..
    } = p[0]
    else {
        unreachable!()
    };
    assert_eq!((*gain, *pan, *looping), (500, 833, true));
    // Saturates at full.
    let cmds = r.tick(&fire(2000, 0), &[]);
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            AudioCommand::Param {
                gain: 1000,
                pan: -833,
                ..
            }
        )),
        "{cmds:?}"
    );
    // Steady state sends nothing.
    assert!(r.tick(&fire(2000, 0), &[]).is_empty());
    // Fire out: fades at 50/frame, then stops; never more than one fire voice.
    let mut frames = 0;
    loop {
        let cmds = r.idle();
        frames += 1;
        assert!(plays(&cmds, "fire").is_empty());
        if cmds.iter().any(|c| matches!(c, AudioCommand::Stop { .. })) {
            break;
        }
        assert!(frames < 100);
    }
    assert_eq!(frames, 20);
    assert_eq!(r.b.live_loops(), vec!["rain"]);
}

#[test]
fn loops_hold_while_no_sim_tick_runs() {
    let mut r = Rig::new();
    let mut s = TickStats::default();
    for _ in 0..100 {
        s.record(FIRE, 256);
    }
    r.tick(&s, &[]);
    // Frames with no sim tick (pause, waiting on input) change nothing.
    for _ in 0..30 {
        r.d.frame(VIEW);
        assert!(r.flush().is_empty());
    }
    assert_eq!(r.b.live_loops(), vec!["fire", "rain"]);
}

#[test]
fn pan_follows_uaspec_formula_and_clamps() {
    let mut r = Rig::new();
    let at = |x| SimEvent::Damage {
        artificer: ArtificerId(0),
        amount: 5,
        kind: DamageKind::Impact,
        at: Px { x, y: 0 },
        cause: DamageCause::Hit,
        by: None,
        ticked: false,
    };
    let mut cfg = config();
    cfg.events.push(audio::EventRule {
        on: audio::EventKey::Damage(DamageKind::Impact),
        patch: "bounce".into(),
    });
    for p in &mut cfg.patches {
        if p.name == "bounce" {
            p.max_voices = 8;
        }
    }
    r.d = AudioDirector::new(&cfg, &CLASSES).unwrap();
    let mut pans = Vec::new();
    for x in [256, 256 + 153, 256 - 153, 10_000, -10_000] {
        for c in r.tick(&TickStats::default(), &[at(x)]) {
            if let AudioCommand::Play { pan, patch, .. } = c
                && patch == "bounce"
            {
                pans.push(pan);
            }
        }
    }
    // (x - cam) / (0.6 · 512): 153 px → 0.498.
    assert_eq!(pans, vec![0, 498, -498, 850, -850]);
}

#[test]
fn ambient_bed_starts_once_and_muffles_underground() {
    let mut r = Rig::new();
    let first = r.idle();
    assert_eq!(plays(&first, "rain").len(), 1);
    let AudioCommand::Play { gain, bus, .. } = plays(&first, "rain")[0] else {
        unreachable!()
    };
    assert_eq!((*gain, *bus), (501, Bus::Ambience));
    r.d.frame(View {
        underground: true,
        ..VIEW
    });
    let cmds = r.flush();
    assert!(
        matches!(cmds[..], [AudioCommand::Param { gain: 316, .. }]),
        "-6 dB then -4 dB: {cmds:?}"
    );
    assert!(plays(&r.idle(), "rain").is_empty());
}

#[test]
fn ui_cues_play_by_name_with_rate_limit() {
    let mut r = Rig::new();
    assert_eq!(
        plays(&r.cue(Cue::Ui("ui_hover".into())), "ui_hover").len(),
        1
    );
    // ui_hover has min_gap 3.
    assert!(r.cue(Cue::Ui("ui_hover".into())).is_empty());
    r.idle();
    r.idle();
    assert!(r.cue(Cue::Ui("ui_hover".into())).is_empty());
    r.idle();
    assert_eq!(
        plays(&r.cue(Cue::Ui("ui_hover".into())), "ui_hover").len(),
        1
    );
    assert!(r.cue(Cue::Ui("no_such_patch".into())).is_empty());
    assert_eq!(r.d.stats().unknown_cue, 1);
}

#[test]
fn multikill_layers_extra_sound() {
    let mut r = Rig::new();
    let cast = r.tick(
        &TickStats::default(),
        &[SimEvent::Cast {
            artificer: ArtificerId(0),
            slot: 1,
            aim: 0,
            power: 90,
        }],
    );
    assert_eq!(
        cast.iter()
            .filter_map(|c| match c {
                AudioCommand::Play { patch, .. } => Some(patch.as_str()),
                _ => None,
            })
            .filter(|p| *p != "rain")
            .collect::<Vec<_>>(),
        vec!["cast"]
    );
    let ko = |w| SimEvent::Knockout {
        artificer: ArtificerId(w),
        at: Px { x: 100, y: 0 },
    };
    r.tick(
        &TickStats::default(),
        &[SimEvent::TurnBegan {
            seat: SeatId(0),
            artificer: ArtificerId(0),
        }],
    );
    let one = r.tick(&TickStats::default(), &[ko(1)]);
    assert!(plays(&one, "sting_masterpiece").is_empty());
    let two = r.tick(&TickStats::default(), &[ko(2)]);
    assert_eq!(plays(&two, "sting_masterpiece").len(), 1);
    assert_eq!(plays(&two, "ko_bell").len(), 1);
    // A new turn resets the count.
    r.tick(
        &TickStats::default(),
        &[SimEvent::TurnBegan {
            seat: SeatId(1),
            artificer: ArtificerId(1),
        }],
    );
    assert!(
        plays(
            &r.tick(&TickStats::default(), &[ko(3)]),
            "sting_masterpiece"
        )
        .is_empty()
    );
}

/// Same call sequence, same command log (the property that makes audio assertable).
#[test]
fn deterministic_command_log() {
    fn run() -> Vec<AudioCommand> {
        let mut r = Rig::new();
        r.cue(Cue::MatchStarted {
            local_team: Some(TeamId(0)),
            retreat_ticks: 120,
            map: None,
        });
        let mut seed: u32 = 0x1234_5678;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        for t in 0..600u32 {
            let mut s = TickStats::default();
            for _ in 0..next() % 64 {
                let class = (next() % 12) as u8;
                s.record(class, (next() % 512) as u16);
            }
            let mut ev = Vec::new();
            if t % 200 == 0 {
                ev.push(phase(TurnPhase::Retreat, 1));
            }
            if t % 200 == 130 {
                ev.push(phase(TurnPhase::Chaos, 1));
            }
            for _ in 0..next() % 4 {
                ev.push(explosion((next() % 512) as i32));
            }
            r.tick(&s, &ev);
            assert!(r.d.active_voices() <= 24);
        }
        r.b.log
    }
    let a = run();
    assert!(a.len() > 200);
    assert_eq!(a, run());
}

#[test]
fn config_errors_name_the_problem() {
    let mut cfg = config();
    cfg.events.push(audio::EventRule {
        on: audio::EventKey::RingOut,
        patch: "nope".into(),
    });
    assert!(matches!(
        AudioDirector::new(&cfg, &CLASSES),
        Err(ConfigError::UnknownPatch { patch, .. }) if patch == "nope"
    ));
    // Classes resolve by name against the content pack's list, never by position in audio.ron.
    assert!(matches!(
        AudioDirector::new(&config(), &["fire", "acid"]),
        Err(ConfigError::UnknownClass(c)) if c == "quench"
    ));
    let mut cfg = config();
    let dup = cfg.patches[0].clone();
    cfg.patches.push(dup);
    assert!(matches!(
        AudioDirector::new(&cfg, &CLASSES),
        Err(ConfigError::DuplicatePatch(_))
    ));
    assert!(matches!(
        DirectorConfig::from_ron("(patches: [ (name: 3) ])"),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn class_order_comes_from_content() {
    // Reordering the content pack's list moves the class index; the director follows by name.
    let mut names = CLASSES;
    names.swap(0, 3); // fire is now class 3
    let mut d = AudioDirector::new(&config(), &names).unwrap();
    let mut s = TickStats::default();
    for _ in 0..100 {
        s.record(3, 256);
    }
    d.sim_tick(&s, &[]);
    d.frame(VIEW);
    let mut b = NullBackend::default();
    d.drain(&mut b);
    assert_eq!(b.count("fire"), 1);
    assert_eq!(b.count("gunpowder"), 0);
}

#[test]
fn resolves_classes_from_sim_tables() {
    // The client passes `&tables.sfx_classes` (tech §11.2, Fable's ruling): owned strings.
    let mut tables = sim::Tables::minimal();
    tables.sfx_classes = CLASSES.iter().map(|s| s.to_string()).collect();
    let mut d = AudioDirector::new(&config(), &tables.sfx_classes).unwrap();
    let mut s = TickStats::default();
    s.record(GUNPOWDER, 256);
    d.sim_tick(&s, &[]);
    let mut b = NullBackend::default();
    d.drain(&mut b);
    assert_eq!(b.count("gunpowder"), 1);
    // Tables with no classes (e.g. `Tables::minimal`) reject a config that names any.
    assert!(matches!(
        AudioDirector::new(&config(), &sim::Tables::minimal().sfx_classes),
        Err(ConfigError::UnknownClass(_))
    ));
}

// ------------------------------------------------------------------------------------- G2 additions

/// The fixture plus footsteps, hover and a second bed, as the shipped data binds them.
fn movement_config() -> DirectorConfig {
    let mut cfg = config();
    cfg.patches.push(audio::Patch {
        name: "footstep".into(),
        bus: Bus::Sfx,
        max_voices: 3,
        priority: 40,
        gain_db: 0.0,
        len: 3,
        min_gap: 4,
        duck: None,
        micro: false,
    });
    for name in ["hover", "cellar_wind"] {
        let mut p = cfg.patches[0].clone();
        p.name = name.into();
        cfg.patches.push(p);
    }
    for on in [audio::EventKey::Footstep, audio::EventKey::Landed] {
        cfg.events.push(audio::EventRule {
            on,
            patch: "footstep".into(),
        });
    }
    cfg.hover = Some(audio::ClassPlay::Loop {
        patch: "hover".into(),
        full: 1,
        attack: 1000,
        release: 100,
    });
    cfg.ambience
        .as_mut()
        .unwrap()
        .beds
        .push("cellar_wind".into());
    cfg
}

#[test]
fn footsteps_and_landings_carry_the_material() {
    let mut d = AudioDirector::new(&movement_config(), &CLASSES).unwrap();
    let mut b = NullBackend::default();
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Footstep {
            artificer: ArtificerId(0),
            mat: sim::MatId(15),
            at: Px { x: 256, y: 0 },
        }],
    );
    for _ in 0..4 {
        d.frame(VIEW);
    }
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Landed {
            artificer: ArtificerId(0),
            mat: sim::MatId(2),
            at: Px { x: 256, y: 0 },
            speed: 900,
        }],
    );
    d.drain(&mut b);
    let variants: Vec<Option<u8>> = b
        .log
        .iter()
        .filter_map(|c| match c {
            AudioCommand::Play { patch, variant, .. } if patch == "footstep" => Some(*variant),
            _ => None,
        })
        .collect();
    assert_eq!(variants, vec![Some(15), Some(2)]);
}

#[test]
fn hover_loop_follows_hovering_artificers() {
    let mut r = Rig::new();
    r.d = AudioDirector::new(&movement_config(), &CLASSES).unwrap();
    let mut s = TickStats::default();
    s.hover.count = 1;
    s.hover.x_sum = 256;
    let on = r.tick(&s, &[]);
    assert_eq!(plays(&on, "hover").len(), 1);
    assert!(r.b.live_loops().contains(&"hover"));
    // Stops hovering: fades at 100/frame and stops.
    for _ in 0..10 {
        r.idle();
    }
    assert!(!r.b.live_loops().contains(&"hover"));
    assert_eq!(r.b.live_loops(), vec!["rain", "cellar_wind"]);
}

#[test]
fn both_beds_muffle_underground() {
    let mut r = Rig::new();
    r.d = AudioDirector::new(&movement_config(), &CLASSES).unwrap();
    r.idle();
    r.d.frame(View {
        underground: true,
        ..VIEW
    });
    let cmds = r.flush();
    let params = cmds
        .iter()
        .filter(|c| matches!(c, AudioCommand::Param { .. }))
        .count();
    assert_eq!(params, 2, "{cmds:?}");
}

/// Neon's ruling: 0 dB at view width <= 512, linear to -4 dB at >= 1024; on screen 0 dB,
/// linear to -6 dB at one view width off-centre, held there (never muted).
#[test]
fn zoom_and_offscreen_attenuation() {
    let gain_at = |width: u16, x: i32| {
        let mut cfg = config();
        cfg.events.push(audio::EventRule {
            on: audio::EventKey::Damage(DamageKind::Impact),
            patch: "bounce".into(),
        });
        let mut d = AudioDirector::new(&cfg, &CLASSES).unwrap();
        d.frame(View {
            x: 0,
            y: 0,
            width,
            height: 0,
            underground: false,
        });
        d.sim_tick(
            &TickStats::default(),
            &[SimEvent::Damage {
                artificer: ArtificerId(0),
                amount: 1,
                kind: DamageKind::Impact,
                at: Px { x, y: 0 },
                cause: DamageCause::Hit,
                by: None,
                ticked: false,
            }],
        );
        let mut b = NullBackend::default();
        d.drain(&mut b);
        b.log
            .iter()
            .find_map(|c| match c {
                AudioCommand::Play { patch, gain, .. } if patch == "bounce" => Some(*gain),
                _ => None,
            })
            .unwrap()
    };
    // Zoom, sound at the centre.
    assert_eq!(gain_at(400, 0), 1000);
    assert_eq!(gain_at(512, 0), 1000);
    assert_eq!(gain_at(768, 0), 816); // halfway between 1000 and 631 (-4 dB)
    assert_eq!(gain_at(1024, 0), 631);
    assert_eq!(gain_at(2000, 0), 631);
    // Off-screen, at width 512 (no zoom loss).
    assert_eq!(gain_at(512, 256), 1000); // screen edge
    assert_eq!(gain_at(512, -384), 751); // halfway to one width: (1000 + 501) / 2
    assert_eq!(gain_at(512, 512), 501); // -6 dB
    assert_eq!(gain_at(512, 50_000), 501); // held, never muted
    // Both: -4 dB · -6 dB.
    assert_eq!(gain_at(1024, 1024), 316);
}

fn music_config() -> DirectorConfig {
    let mut cfg = config();
    for name in [
        "drone_menu",
        "match_pulse",
        "sd_bed",
        "chord_swell",
        "sting_victory",
        "sting_defeat",
    ] {
        let mut p = cfg.patches[0].clone();
        p.name = name.into();
        p.bus = Bus::Ambience;
        p.len = 120;
        cfg.patches.push(p);
    }
    cfg.music = Some(audio::Music {
        menu: vec!["drone_menu".into()],
        crafting: vec!["drone_menu".into()],
        in_match: vec!["match_pulse".into()],
        sudden_death: vec!["match_pulse".into(), "sd_bed".into()],
        victory: Some("sting_victory".into()),
        defeat: Some("sting_defeat".into()),
        transposed: vec!["sd_bed".into()],
        swell: Some(audio::Swell {
            patch: "chord_swell".into(),
            every: (480, 720),
        }),
        suppress_with_music: Vec::new(),
    });
    cfg
}

fn semis_of(cmds: &[AudioCommand], patch: &str) -> Vec<u8> {
    cmds.iter()
        .filter_map(|c| match c {
            AudioCommand::Play {
                patch: p,
                semitones,
                ..
            } if p == patch => Some(*semitones),
            _ => None,
        })
        .collect()
}

/// The director, not the backend, plays the score: loops per state, stings, the swell.
#[test]
fn music_states_play_their_loops_and_stings() {
    let mut r = Rig::new();
    r.d = AudioDirector::new(&music_config(), &CLASSES).unwrap();
    r.cue(Cue::Menu);
    r.idle();
    assert_eq!(r.b.live_loops(), vec!["drone_menu", "rain"]);
    // Swells every 8–12 s while in the menu, never closer than 480 frames.
    let mut swells = Vec::new();
    for f in 0..3000u32 {
        if !plays(&r.idle(), "chord_swell").is_empty() {
            swells.push(f);
        }
    }
    assert!(swells.len() >= 4, "{swells:?}");
    assert!(
        swells
            .windows(2)
            .all(|w| (480..=721).contains(&(w[1] - w[0]))),
        "{swells:?}"
    );

    r.cue(Cue::Crafting);
    assert_eq!(r.b.music(), Some((MusicState::Crafting, 0)));
    assert_eq!(r.b.live_loops(), vec!["drone_menu", "rain"]);

    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    assert_eq!(r.b.live_loops(), vec!["rain", "match_pulse"]);
    for _ in 0..800 {
        assert!(
            plays(&r.idle(), "chord_swell").is_empty(),
            "no swell in a match"
        );
    }
    let sd = r.tick(&TickStats::default(), &[SimEvent::SuddenDeath { round: 8 }]);
    assert_eq!(semis_of(&sd, "sd_bed"), vec![0]);
    assert_eq!(r.b.live_loops(), vec!["rain", "match_pulse", "sd_bed"]);
    // Climb: sd_bed restarts a half step up; match_pulse is untouched.
    let up = r.tick(&TickStats::default(), &[phase(TurnPhase::TurnIntro, 10)]);
    assert_eq!(semis_of(&up, "sd_bed"), vec![1]);
    assert!(plays(&up, "match_pulse").is_empty());
    assert_eq!(r.b.live_loops(), vec!["rain", "match_pulse", "sd_bed"]);

    let end = r.tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: Outcome::Win(TeamId(0)),
        }],
    );
    assert_eq!(plays(&end, "sting_victory").len(), 1);
    assert_eq!(r.b.live_loops(), vec!["rain"]);
}

/// Audio-Polish: when streamed ACE Music is active, synthesized ambience beds and procedural
/// score loops/swells/stings must all stay silent (0 Play commands, 0 live loops), while
/// `AudioCommand::Music` state transitions and combat/UI SFX continue unchanged.
#[test]
fn streamed_music_suppresses_ambience_beds_and_procedural_score() {
    let mut cfg = music_config();
    let mut wind = cfg.patches[0].clone();
    wind.name = "cellar_wind".into();
    wind.bus = Bus::Ambience;
    cfg.patches.push(wind);
    cfg.ambience
        .as_mut()
        .unwrap()
        .beds
        .push("cellar_wind".into());

    let suppressed = [
        "rain",
        "cellar_wind",
        "drone_menu",
        "match_pulse",
        "sd_bed",
        "chord_swell",
        "sting_victory",
        "sting_defeat",
    ];

    let mut r = Rig::new();
    r.d = AudioDirector::new(&cfg, &CLASSES).unwrap();
    r.d.set_streamed_music(true);
    assert!(r.d.streamed_music());

    // Menu + 1000 idle frames: Music(Menu) fires, no beds/drone/swells.
    r.cue(Cue::Menu);
    assert_eq!(r.b.music(), Some((MusicState::Menu, 0)));
    for _ in 0..1000 {
        r.idle();
    }
    // Crafting + Match + Sudden Death (with transpose) + Victory + Defeat.
    r.cue(Cue::Crafting);
    assert_eq!(r.b.music(), Some((MusicState::Crafting, 0)));
    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    assert_eq!(r.b.music(), Some((MusicState::Match, 0)));
    r.tick(
        &TickStats::default(),
        &[
            phase(TurnPhase::TurnIntro, 1),
            SimEvent::Cast {
                artificer: ArtificerId(0),
                slot: 0,
                aim: 0,
                power: 80,
            },
            explosion(256),
        ],
    );
    r.cue(Cue::Ui("ui_click".into()));
    r.tick(&TickStats::default(), &[SimEvent::SuddenDeath { round: 8 }]);
    r.tick(&TickStats::default(), &[phase(TurnPhase::TurnIntro, 10)]);
    assert_eq!(r.b.music(), Some((MusicState::SuddenDeath, 1)));
    r.tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: Outcome::Win(TeamId(0)),
        }],
    );
    assert_eq!(r.b.music(), Some((MusicState::Victory, 0)));
    r.cue(Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    r.tick(
        &TickStats::default(),
        &[SimEvent::MatchEnded {
            outcome: Outcome::Draw,
        }],
    );
    assert_eq!(r.b.music(), Some((MusicState::Defeat, 0)));

    for patch in suppressed {
        assert_eq!(
            r.b.count(patch),
            0,
            "patch `{patch}` must never play while streamed_music is enabled"
        );
    }
    assert!(r.b.live_loops().is_empty(), "{:?}", r.b.live_loops());
    // Combat and UI SFX still work normally.
    assert_eq!(r.b.count("cast"), 1);
    assert_eq!(r.b.count("gunpowder"), 1);
    assert_eq!(r.b.count("ui_click"), 1);
    assert_eq!(r.b.count("sting_turn_intro"), 2);
    assert_eq!(r.b.count("sudden_death"), 1);

    // Fallback: turning streamed_music off restores procedural beds & current state loops.
    r.cue(Cue::Menu);
    r.d.set_streamed_music(false);
    r.idle();
    assert_eq!(r.b.live_loops(), vec!["drone_menu", "rain", "cellar_wind"]);

    // Enabling streamed_music again immediately stops all running procedural beds & loops.
    r.d.set_streamed_music(true);
    r.flush();
    assert!(r.b.live_loops().is_empty(), "{:?}", r.b.live_loops());
}
