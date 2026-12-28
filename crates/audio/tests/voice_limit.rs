//! Permanent automated audio voice-limit, sustained-bed, lifecycle-silence, and offscreen-culling
//! CI tests (P0A Audio-Voice-Limit). Runs purely on `AudioDirector` + `NullBackend` and device-free
//! `audio::synth::Synth` (never opens an OS audio device).

use std::collections::VecDeque;

use audio::synth::{PatchTable, Synth, SynthCommand};
use audio::{AudioCommand, AudioDirector, Bus, Cue, DirectorConfig, MusicState, NullBackend, View};
use sim::{
    ArtificerId, BodyId, DamageCause, DamageKind, MatId, Outcome, Px, SimEvent, TeamId, TickStats,
    TurnPhase,
};

const AUDIO_RON: &str = include_str!("../../../content/audio.ron");
const SFX_RON: &str = include_str!("../../../content/sfx.ron");

const VIEW: View = View {
    x: 256,
    y: 144,
    width: 512,
    height: 288,
    underground: false,
};

fn classes() -> Vec<String> {
    ron::from_str(SFX_RON).expect("sfx.ron parses")
}

fn class_id(name: &str) -> u8 {
    classes()
        .iter()
        .position(|c| c == name)
        .unwrap_or_else(|| panic!("missing sfx class `{name}`")) as u8
}

fn shipped() -> (DirectorConfig, AudioDirector) {
    let cfg = DirectorConfig::from_audio_ron(AUDIO_RON).expect("audio.ron director parses");
    let d = AudioDirector::new(&cfg, &classes()).expect("audio.ron director compiles");
    (cfg, d)
}

fn plays_of<'a>(cmds: &'a [AudioCommand], patch: &str) -> Vec<&'a AudioCommand> {
    cmds.iter()
        .filter(|c| matches!(c, AudioCommand::Play { patch: p, .. } if p == patch))
        .collect()
}

/// Feed a 739-explosion chain reaction + concurrent reactions across ticks into `AudioDirector`;
/// assert max concurrent voices <= CAP, peak voices/sec <= RATE_CAP, `sustained_rumble` engages
/// cleanly instead of spamming one-shots, and cumulative bus gain stays bounded under ceiling.
#[test]
fn chain_739_explosion_storm_stays_under_voice_caps() {
    let (cfg, mut d) = shipped();
    d.set_streamed_music(true);
    let mut b = NullBackend::default();
    d.cue(&Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    d.frame(VIEW);
    d.drain(&mut b);

    let gunpowder = class_id("gunpowder");
    let gas_flash = class_id("gas_flash");
    let slime_flux = class_id("slime_flux");
    let quench = class_id("quench");
    let electric = class_id("electric");

    let mut total_explosions = 0usize;
    let mut max_concurrent_oneshots = 0usize;
    let mut max_concurrent_sfx = 0usize;
    let mut max_gunpowder_voices = 0usize;
    let mut max_effective_sfx_gain = 0u32;
    let mut sfx_start_window: VecDeque<u64> = VecDeque::new();
    let mut peak_sfx_starts_per_sec = 0usize;
    let mut rumble_ever_engaged = false;

    // Spread 739 explosions across 124 frames (~6 blasts/frame) alongside concurrent reactions.
    for frame in 0..124u64 {
        let blasts_this_frame = if frame < 119 { 6 } else { 5 }; // 119*6 + 5*5 = 739
        let mut ev = Vec::with_capacity(blasts_this_frame + 2);
        for i in 0..blasts_this_frame {
            ev.push(SimEvent::Explosion {
                at: Px {
                    x: 160 + ((frame as i32 * 7 + i as i32 * 13) % 192),
                    y: 144,
                },
                radius: 16,
            });
            total_explosions += 1;
        }
        ev.push(SimEvent::Impact {
            body: BodyId(frame as u32),
            at: Px { x: 256, y: 144 },
            mat: MatId(1),
        });
        let mut s = TickStats::default();
        for i in 0..40u16 {
            s.record(gunpowder, 200 + (i % 100));
            s.record(gas_flash, 220 + (i % 80));
            s.record(slime_flux, 240 + (i % 60));
            s.record(quench, 260 + (i % 60));
            s.record(electric, 280 + (i % 60));
        }

        let log_start = b.log.len();
        d.sim_tick(&s, &ev);
        d.frame(VIEW);
        d.drain(&mut b);

        max_concurrent_oneshots = max_concurrent_oneshots.max(d.active_voices());
        max_concurrent_sfx = max_concurrent_sfx.max(d.active_sfx_voices());
        max_gunpowder_voices = max_gunpowder_voices.max(d.voices_of("gunpowder"));
        max_effective_sfx_gain = max_effective_sfx_gain.max(d.effective_sfx_gain_sum());
        if d.active_sustained_beds().contains(&"sustained_rumble") {
            rumble_ever_engaged = true;
        }

        // Count one-shot Bus::Sfx Play commands in trailing 60 frames (1 second).
        for cmd in &b.log[log_start..] {
            if let AudioCommand::Play {
                bus: Bus::Sfx,
                looping: false,
                ..
            } = cmd
            {
                sfx_start_window.push_back(frame);
            }
        }
        while let Some(&t) = sfx_start_window.front() {
            if frame >= t + 60 {
                sfx_start_window.pop_front();
            } else {
                break;
            }
        }
        peak_sfx_starts_per_sec = peak_sfx_starts_per_sec.max(sfx_start_window.len());
    }

    assert_eq!(total_explosions, 739);
    assert!(
        max_concurrent_oneshots <= usize::from(cfg.max_voices),
        "concurrent one-shots {max_concurrent_oneshots} exceeded cap {}",
        cfg.max_voices
    );
    assert!(
        max_concurrent_oneshots <= 12,
        "global one-shot cap must be <= 12, saw {max_concurrent_oneshots}"
    );
    assert!(
        max_gunpowder_voices <= 2,
        "gunpowder per-event cap must be <= 2, saw {max_gunpowder_voices}"
    );
    assert!(
        peak_sfx_starts_per_sec <= usize::from(cfg.max_starts_per_sec),
        "peak one-shots/sec {peak_sfx_starts_per_sec} exceeded ceiling {}",
        cfg.max_starts_per_sec
    );
    assert!(
        rumble_ever_engaged,
        "sustained_rumble must engage during 739-explosion storm"
    );
    assert_eq!(
        b.count("sustained_rumble"),
        1,
        "sustained_rumble should start once and hold cleanly"
    );
    assert!(
        b.count("gunpowder") <= 4,
        "739 explosions must not spam gunpowder one-shots once sustained_rumble engages (played {})",
        b.count("gunpowder")
    );
    assert!(
        max_effective_sfx_gain <= u32::from(cfg.sfx_gain_ceiling),
        "effective cumulative SFX gain {max_effective_sfx_gain} exceeded ceiling {}",
        cfg.sfx_gain_ceiling
    );
    assert!(
        d.stats().suppressed_sustained >= 700,
        "expected most of the 739 blasts to be aggregated into sustained_rumble: {:?}",
        d.stats()
    );

    // After the storm ends, all sustained beds fade out cleanly within <= 1.0 s (60 frames).
    let mut fade_frames = 0u32;
    while !d.active_sustained_beds().is_empty() && fade_frames < 120 {
        d.sim_tick(&TickStats::default(), &[]);
        d.frame(VIEW);
        d.drain(&mut b);
        fade_frames += 1;
    }
    assert!(
        fade_frames <= 60,
        "sustained beds took {fade_frames} frames (> 1.0 s) to fade out"
    );
    assert!(
        b.live_loops().is_empty(),
        "leftover loops: {:?}",
        b.live_loops()
    );
    eprintln!(
        "[voice_limit] 739-blast storm: max_oneshots={max_concurrent_oneshots}, max_sfx={max_concurrent_sfx}, \
         peak_starts_per_sec={peak_sfx_starts_per_sec}, gunpowder_plays={}, max_eff_gain={max_effective_sfx_gain}/{}, \
         fade_frames={fade_frames}",
        b.count("gunpowder"),
        cfg.sfx_gain_ceiling
    );
}

/// Feed 5 seconds (300 frames) of continuous burning and sizzling reactions; assert one-shots
/// throttle down and crossfade into `sustained_fire` / `sustained_sizzle` (1 voice each!),
/// intensity scales smoothly within bounds, and once activity stops, sustained beds fade out to
/// 0 voices within <= 1.0 s.
#[test]
fn long_burn_and_sizzle_crossfade_to_sustained_bed_and_fade_out() {
    let (_, mut d) = shipped();
    d.set_streamed_music(true);
    let mut b = NullBackend::default();
    d.cue(&Cue::MatchStarted {
        local_team: Some(TeamId(0)),
        retreat_ticks: 180,
        map: None,
    });
    d.frame(VIEW);
    d.drain(&mut b);

    let fire = class_id("fire");
    let acid = class_id("acid");
    let quench = class_id("quench");

    let mut max_sustained_fire_gain = 0u16;
    let mut max_sustained_sizzle_gain = 0u16;
    let mut quench_plays_after_1s = 0usize;

    // 5 seconds = 300 frames of continuous fire + acid + quench reactions, ramping intensity up
    // in the middle so we can observe smooth intensity scaling.
    for frame in 0..300u32 {
        let cells = if (100..220).contains(&frame) { 300 } else { 40 };
        let mut s = TickStats::default();
        for _ in 0..cells {
            s.record(fire, 220);
            s.record(acid, 300);
        }
        s.record(quench, 300);
        let ev = [
            SimEvent::Damage {
                artificer: ArtificerId(0),
                amount: 1,
                kind: DamageKind::Burn,
                at: Px { x: 220, y: 144 },
                cause: DamageCause::Contact { mat: MatId(1) },
                by: None,
                ticked: false,
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 1,
                kind: DamageKind::Corrode,
                at: Px { x: 300, y: 144 },
                cause: DamageCause::Contact { mat: MatId(2) },
                by: None,
                ticked: false,
            },
        ];

        let log_start = b.log.len();
        d.sim_tick(&s, &ev);
        d.frame(VIEW);
        d.drain(&mut b);

        if frame >= 60 {
            quench_plays_after_1s += plays_of(&b.log[log_start..], "quench").len();
        }
        for cmd in &b.log[log_start..] {
            match cmd {
                AudioCommand::Play { patch, gain, .. } if patch == "sustained_fire" => {
                    max_sustained_fire_gain = max_sustained_fire_gain.max(*gain);
                }
                AudioCommand::Play { patch, gain, .. } if patch == "sustained_sizzle" => {
                    max_sustained_sizzle_gain = max_sustained_sizzle_gain.max(*gain);
                }
                AudioCommand::Param { voice, gain, .. } => {
                    // Track peak Param gains for sustained beds by checking live voice patch.
                    if let Some(AudioCommand::Play { patch, .. }) = b
                        .log
                        .iter()
                        .find(|c| matches!(c, AudioCommand::Play { voice: v, .. } if v == voice))
                    {
                        if patch == "sustained_fire" {
                            max_sustained_fire_gain = max_sustained_fire_gain.max(*gain);
                        } else if patch == "sustained_sizzle" {
                            max_sustained_sizzle_gain = max_sustained_sizzle_gain.max(*gain);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // After 5 seconds of continuous burn + sizzle:
    // - Both sustained beds are active (1 voice each!), and base fire/acid loops have yielded.
    let live = b.live_loops();
    assert_eq!(
        live.iter().filter(|&&p| p == "sustained_fire").count(),
        1,
        "expected exactly 1 sustained_fire voice, live={live:?}"
    );
    assert_eq!(
        live.iter().filter(|&&p| p == "sustained_sizzle").count(),
        1,
        "expected exactly 1 sustained_sizzle voice, live={live:?}"
    );
    assert!(
        !live.contains(&"fire") && !live.contains(&"acid"),
        "base fire/acid loops should crossfade out once sustained beds engage: live={live:?}"
    );
    assert_eq!(
        quench_plays_after_1s, 0,
        "harsh quench one-shots must stay suppressed after sustained_sizzle engages"
    );
    assert!(
        (100..=650).contains(&max_sustained_fire_gain),
        "sustained_fire peak gain {max_sustained_fire_gain} should be warm and strictly capped"
    );
    assert!(
        (100..=600).contains(&max_sustained_sizzle_gain),
        "sustained_sizzle peak gain {max_sustained_sizzle_gain} should be warm and strictly capped"
    );

    // Activity stops: both sustained beds must fade out smoothly to 0 voices within <= 1.0 s (60 frames).
    let mut fade_frames = 0u32;
    while (!d.active_sustained_beds().is_empty() || d.active_loops() > 0) && fade_frames < 120 {
        d.sim_tick(&TickStats::default(), &[]);
        d.frame(VIEW);
        d.drain(&mut b);
        fade_frames += 1;
    }
    assert!(
        (15..=60).contains(&fade_frames),
        "expected smooth fade-out in 0.25..=1.0 s, took {fade_frames} frames"
    );
    assert_eq!(d.active_sfx_voices(), 0);
    assert!(
        b.live_loops().is_empty(),
        "leftover loops: {:?}",
        b.live_loops()
    );
    eprintln!(
        "[voice_limit] 5s burn+sizzle: fire_peak_gain={max_sustained_fire_gain}, \
         sizzle_peak_gain={max_sustained_sizzle_gain}, fade_frames={fade_frames}"
    );
}

/// During peak chaos (explosions + sustained fire + sizzle + retreat active), trigger match end
/// (`MatchEnded`), screen change (`Cue::Menu` / `Cue::Crafting`), and Trial Lab backgrounding
/// (`set_sim_active(false)`); assert ALL one-shots and sustained beds drop to 0 active voices
/// immediately (<= 1.0 s) and subsequent background events while inactive emit 0 SFX commands.
#[test]
fn match_end_and_screen_change_silence_all_sfx_within_one_second() {
    let fire = class_id("fire");
    let quench = class_id("quench");
    let gunpowder = class_id("gunpowder");

    // Helper: drive a director to peak chaos with active sustained beds + one-shots + retreat.
    let drive_to_chaos = |d: &mut AudioDirector, b: &mut NullBackend| {
        d.set_streamed_music(true);
        d.set_sim_active(true);
        d.cue(&Cue::MatchStarted {
            local_team: Some(TeamId(0)),
            retreat_ticks: 180,
            map: None,
        });
        d.sim_tick(
            &TickStats::default(),
            &[SimEvent::PhaseChanged {
                phase: TurnPhase::Retreat,
                turn: 1,
                round: 1,
            }],
        );
        d.frame(VIEW);
        for t in 0..45u32 {
            let mut s = TickStats::default();
            for _ in 0..120 {
                s.record(fire, 256);
                s.record(gunpowder, 256);
            }
            s.record(quench, 256);
            let ev = [
                SimEvent::Explosion {
                    at: Px { x: 256, y: 144 },
                    radius: 14,
                },
                SimEvent::Damage {
                    artificer: ArtificerId(0),
                    amount: 2,
                    kind: DamageKind::Burn,
                    at: Px { x: 256, y: 144 },
                    cause: DamageCause::Contact { mat: MatId(1) },
                    by: None,
                    ticked: false,
                },
                SimEvent::Impact {
                    body: BodyId(t),
                    at: Px { x: 256, y: 144 },
                    mat: MatId(1),
                },
            ];
            d.sim_tick(&s, &ev);
            d.frame(VIEW);
        }
        d.drain(b);
        assert!(
            d.active_sfx_voices() > 0 && !d.active_sustained_beds().is_empty(),
            "chaos setup must activate sustained beds and SFX voices"
        );
    };

    // Case A: MatchEnded during peak chaos (simulating modal.post_match opening on the same frame).
    {
        let (_, mut d) = shipped();
        let mut b = NullBackend::default();
        drive_to_chaos(&mut d, &mut b);

        // Simulate client audio.rs seeing modal.post_match on the MatchEnded frame.
        d.set_sim_active(false);
        d.sim_tick(
            &TickStats::default(),
            &[SimEvent::MatchEnded {
                outcome: Outcome::Win(TeamId(0)),
            }],
        );
        d.frame(VIEW);
        d.drain(&mut b);

        assert_eq!(
            d.active_sfx_voices(),
            0,
            "all SFX voices must stop on MatchEnded"
        );
        assert_eq!(d.active_loops(), 0, "all loops must stop on MatchEnded");
        assert!(
            b.live_loops().is_empty(),
            "live loops after MatchEnded: {:?}",
            b.live_loops()
        );
        assert_eq!(
            b.music(),
            Some((MusicState::Victory, 0)),
            "Victory music must still trigger cleanly"
        );

        // Background sim ticks while on post-match must emit ZERO commands.
        let before = b.log.len();
        for _ in 0..60 {
            let mut s = TickStats::default();
            for _ in 0..200 {
                s.record(fire, 256);
                s.record(quench, 256);
            }
            d.sim_tick(
                &s,
                &[SimEvent::Explosion {
                    at: Px { x: 256, y: 144 },
                    radius: 16,
                }],
            );
            d.frame(VIEW);
        }
        d.drain(&mut b);
        assert!(
            b.log[before..].is_empty(),
            "post-match background sim emitted commands: {:?}",
            &b.log[before..]
        );
    }

    // Case B: Screen change to Menu / Crafting (leaving Trial Lab to Title or Spellcraft).
    for screen_cue in [Cue::Menu, Cue::Crafting] {
        let (_, mut d) = shipped();
        let mut b = NullBackend::default();
        drive_to_chaos(&mut d, &mut b);

        d.set_sim_active(false);
        d.cue(&screen_cue);
        d.frame(VIEW);
        d.drain(&mut b);

        assert_eq!(
            d.active_sfx_voices(),
            0,
            "screen {screen_cue:?} must stop all SFX"
        );
        assert_eq!(
            d.active_loops(),
            0,
            "screen {screen_cue:?} must stop all loops"
        );
        assert!(
            b.live_loops().is_empty(),
            "live loops after {screen_cue:?}: {:?}",
            b.live_loops()
        );

        // Title backdrop / background Trial Lab sim ticks emit ZERO commands while inactive.
        let before = b.log.len();
        for _ in 0..60 {
            let mut s = TickStats::default();
            for _ in 0..200 {
                s.record(fire, 256);
                s.record(gunpowder, 256);
                s.record(quench, 256);
            }
            d.sim_tick(
                &s,
                &[
                    SimEvent::Explosion {
                        at: Px { x: 256, y: 144 },
                        radius: 14,
                    },
                    SimEvent::MatchEnded {
                        outcome: Outcome::Draw,
                    },
                ],
            );
            d.frame(VIEW);
        }
        d.drain(&mut b);
        assert!(
            b.log[before..].is_empty(),
            "background sim on {screen_cue:?} emitted commands: {:?}",
            &b.log[before..]
        );
    }
}

/// Verify far-offscreen micro-reactions (`quench`, `electric`, `impact`, `footstep`, `fire`)
/// are completely culled while on-screen ones play normally, and offscreen major explosions
/// attenuate cleanly.
#[test]
fn offscreen_micro_reactions_culled() {
    let (_, mut d) = shipped();
    d.set_streamed_music(true);
    let mut b = NullBackend::default();
    d.frame(VIEW); // center=(256, 144), width=512, height=288 -> micro cull at 85% = 435 px X / 245 px Y
    d.drain(&mut b);

    let quench = class_id("quench");
    let fire = class_id("fire");

    // Far offscreen horizontally (x = 1200, dx = 944 > 435) and vertically (y = 800, dy = 656 > 245).
    let mut far_stats = TickStats::default();
    for _ in 0..200 {
        far_stats.record(fire, 1200);
        far_stats.record(quench, 1200);
    }
    d.sim_tick(
        &far_stats,
        &[
            SimEvent::Impact {
                body: BodyId(1),
                at: Px { x: 1200, y: 144 },
                mat: MatId(1),
            },
            SimEvent::Impact {
                body: BodyId(2),
                at: Px { x: 256, y: 800 },
                mat: MatId(1),
            },
            SimEvent::Footstep {
                artificer: ArtificerId(0),
                mat: MatId(1),
                at: Px { x: 1200, y: 144 },
            },
        ],
    );
    d.frame(VIEW);
    d.drain(&mut b);

    assert_eq!(b.count("quench"), 0, "far-offscreen quench must be culled");
    assert_eq!(b.count("impact"), 0, "far-offscreen impact must be culled");
    assert_eq!(
        b.count("footstep"),
        0,
        "far-offscreen footstep must be culled"
    );
    assert_eq!(b.count("fire"), 0, "far-offscreen fire loop must be culled");
    assert!(
        d.stats().dropped_culled >= 4,
        "expected culled counter >= 4, got {:?}",
        d.stats()
    );

    // Offscreen explosion at 1 viewport width away (x = 256 + 512 = 768) still plays, attenuated!
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Explosion {
            at: Px { x: 768, y: 144 },
            radius: 16,
        }],
    );
    d.frame(VIEW);
    d.drain(&mut b);
    let far_boom_gain = b
        .log
        .iter()
        .find_map(|c| match c {
            AudioCommand::Play { patch, gain, .. } if patch == "gunpowder" => Some(*gain),
            _ => None,
        })
        .expect("offscreen explosion at 1x viewport width should still be audible");

    // Advance past gunpowder.len (64 frames) so the on-screen comparison runs solo without crowd ducking.
    for _ in 0..70 {
        d.frame(VIEW);
    }
    let before = b.log.len();
    d.sim_tick(
        &TickStats::default(),
        &[SimEvent::Explosion {
            at: Px { x: 256, y: 144 },
            radius: 16,
        }],
    );
    d.frame(VIEW);
    d.drain(&mut b);
    let near_boom_gain = b.log[before..]
        .iter()
        .find_map(|c| match c {
            AudioCommand::Play { patch, gain, .. } if patch == "gunpowder" => Some(*gain),
            _ => None,
        })
        .expect("on-screen explosion should play");
    assert!(
        far_boom_gain < near_boom_gain / 2,
        "offscreen explosion ({far_boom_gain}) should be strongly attenuated vs on-screen ({near_boom_gain})"
    );

    // On-screen micro-reactions play normally.
    let mut near_stats = TickStats::default();
    near_stats.record(quench, 256);
    d.sim_tick(&near_stats, &[]);
    d.frame(VIEW);
    d.drain(&mut b);
    assert_eq!(b.count("quench"), 1, "on-screen quench must play");
}

/// Verify `sustained_flow` engages on repeated liquid/powder/slime churn and fades out cleanly.
#[test]
fn sustained_flow_engages_on_liquid_churn_and_fades_out() {
    let (_, mut d) = shipped();
    d.set_streamed_music(true);
    let mut b = NullBackend::default();
    d.frame(VIEW);
    d.drain(&mut b);

    let flask = class_id("flask");
    let bounce = class_id("bounce");

    for _ in 0..45 {
        let mut s = TickStats::default();
        s.record(flask, 256);
        s.record(bounce, 260);
        d.sim_tick(&s, &[]);
        d.frame(VIEW);
    }
    d.drain(&mut b);

    assert!(
        d.active_sustained_beds().contains(&"sustained_flow"),
        "sustained_flow should engage during sustained liquid/bounce churn"
    );
    assert_eq!(b.count("sustained_flow"), 1);

    let mut fade_frames = 0u32;
    while !d.active_sustained_beds().is_empty() && fade_frames < 120 {
        d.sim_tick(&TickStats::default(), &[]);
        d.frame(VIEW);
        d.drain(&mut b);
        fade_frames += 1;
    }
    assert!(
        fade_frames <= 60,
        "sustained_flow fade-out took {fade_frames} frames (> 1.0 s)"
    );
}

/// Verify native `audio::synth::Synth` SFX bus limiter keeps stacked blasts strictly bounded
/// within `[-1.0, 1.0]` and below harsh clipping levels.
#[test]
fn native_synth_sfx_limiter_bounds_stacked_explosions() {
    let files = content::builtin::files();
    let set = content::load(&files).expect("builtin content loads");
    let present = content::load_presentation(&files, &set).expect("builtin presentation loads");
    let table = PatchTable::from_patches(&present.audio);
    let mut synth = Synth::new(&present.audio, &[], 48_000);

    let boom = table.resolve("gunpowder").expect("gunpowder patch");
    let rumble = table
        .resolve("sustained_rumble")
        .expect("sustained_rumble patch");

    // Slam 8 full-gain gunpowder explosions + sustained_rumble simultaneously onto Bus::Sfx.
    for i in 0..8u32 {
        synth.apply(&SynthCommand::Play {
            voice: audio::VoiceId(i + 1),
            patch: boom,
            bus: Bus::Sfx,
            gain: 1000,
            pan: 0,
            looping: false,
            variant: None,
            semitones: 0,
        });
    }
    synth.apply(&SynthCommand::Play {
        voice: audio::VoiceId(99),
        patch: rumble,
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: true,
        variant: None,
        semitones: 0,
    });

    let mut buf = vec![0.0f32; 48_000 * 2]; // 1 second stereo
    synth.render(&mut buf);
    let peak = buf.iter().fold(0.0f32, |m, &s| {
        assert!(s.is_finite(), "non-finite sample");
        m.max(s.abs())
    });
    assert!(peak > 0.05 && peak <= 1.0, "peak={peak}");
}

/// Verify all 5 buses (`Master`, `Music`, `Ambience`, `Sfx`, `Ui`) are strictly independent:
/// setting `ambience = 0` leaves `Bus::Music` untouched, setting `music = 0` leaves `Bus::Ambience`
/// untouched, and native `Synth` DSP preserves `Bus::Music` output when `Bus::Ambience` is muted.
#[test]
fn five_buses_isolate_music_ambience_sfx_and_ui() {
    use audio::Settings;

    let (_, mut d) = shipped();
    let mut b = NullBackend::default();

    d.set_settings(Settings {
        master: 90,
        music: 80,
        ambience: 60,
        sfx: 70,
        ui: 50,
        muted: false,
    });
    d.frame(VIEW);
    d.drain(&mut b);

    assert_eq!(b.bus_level(Bus::Master), Some(900));
    assert_eq!(b.bus_level(Bus::Music), Some(800));
    assert_eq!(b.bus_level(Bus::Ambience), Some(600));
    assert_eq!(b.bus_level(Bus::Sfx), Some(700));
    assert_eq!(b.bus_level(Bus::Ui), Some(500));

    // Turning Ambience to 0 must NOT alter Bus::Music, Bus::Sfx, or Bus::Ui!
    let before = b.log.len();
    d.set_settings(Settings {
        master: 90,
        music: 80,
        ambience: 0,
        sfx: 70,
        ui: 50,
        muted: false,
    });
    d.drain(&mut b);
    assert_eq!(b.bus_level(Bus::Ambience), Some(0));
    assert_eq!(b.bus_level(Bus::Music), Some(800));
    assert_eq!(b.bus_level(Bus::Sfx), Some(700));
    assert_eq!(b.bus_level(Bus::Ui), Some(500));
    assert!(
        !b.log[before..].iter().any(|c| matches!(
            c,
            AudioCommand::BusLevel {
                bus: Bus::Music,
                ..
            }
        )),
        "muting Ambience must not emit a BusLevel change on Bus::Music: {:?}",
        &b.log[before..]
    );

    // Turning Music to 0 must NOT alter Bus::Ambience, Bus::Sfx, or Bus::Ui!
    d.set_settings(Settings {
        master: 90,
        music: 0,
        ambience: 60,
        sfx: 70,
        ui: 50,
        muted: false,
    });
    d.drain(&mut b);
    assert_eq!(b.bus_level(Bus::Music), Some(0));
    assert_eq!(b.bus_level(Bus::Ambience), Some(600));
    assert_eq!(b.bus_level(Bus::Sfx), Some(700));
    assert_eq!(b.bus_level(Bus::Ui), Some(500));

    // Turning UI to 0 must NOT alter Bus::Sfx or Bus::Music!
    d.set_settings(Settings {
        master: 90,
        music: 80,
        ambience: 60,
        sfx: 70,
        ui: 0,
        muted: false,
    });
    d.drain(&mut b);
    assert_eq!(b.bus_level(Bus::Ui), Some(0));
    assert_eq!(b.bus_level(Bus::Sfx), Some(700));
    assert_eq!(b.bus_level(Bus::Music), Some(800));

    // Native DSP verification: muting Bus::Ambience leaves Bus::Music audible and vice versa.
    let files = content::builtin::files();
    let set = content::load(&files).expect("builtin content loads");
    let present = content::load_presentation(&files, &set).expect("builtin presentation loads");
    let table = PatchTable::from_patches(&present.audio);
    let mut synth = Synth::new(&present.audio, &[], 48_000);
    synth.apply(&SynthCommand::BusLevel {
        bus: Bus::Ambience,
        level: 0,
    });
    synth.apply(&SynthCommand::BusLevel {
        bus: Bus::Music,
        level: 1000,
    });
    synth.apply(&SynthCommand::Play {
        voice: audio::VoiceId(1),
        patch: table.resolve("drone_menu").expect("drone_menu"),
        bus: Bus::Music,
        gain: 1000,
        pan: 0,
        looping: true,
        variant: None,
        semitones: 0,
    });
    let mut buf = vec![0.0f32; 48_000 * 2];
    synth.render(&mut buf);
    let music_peak = buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!(
        music_peak > 1e-3,
        "Bus::Music must remain audible when Bus::Ambience is 0 (peak={music_peak})"
    );
}

#[test]
fn a_cloud_discharge_sounds_once_across_a_fork_and_respects_pause() {
    let (_, mut d) = shipped();
    let mut b = NullBackend::default();
    let at = Px { x: 250, y: 144 };
    d.set_sim_active(true);
    d.frame(VIEW);
    for _ in 0..6 {
        d.cloud_discharge(at);
    }
    d.drain(&mut b);
    assert_eq!(b.count("cloud_discharge"), 1);
    d.set_sim_active(false);
    for _ in 0..40 {
        d.frame(VIEW);
    }
    d.cloud_discharge(at);
    d.drain(&mut b);
    assert_eq!(b.count("cloud_discharge"), 1);
}

#[test]
fn supports_lost_together_give_one_immediate_creak() {
    let (_, mut d) = shipped();
    let mut b = NullBackend::default();
    let cue = SimEvent::SupportLost {
        bell: true,
        at: Px { x: 200, y: 120 },
        mat: MatId(4),
    };
    d.frame(VIEW);
    d.sim_tick(&TickStats::default(), &[cue.clone(), cue]);
    d.drain(&mut b);
    assert_eq!(plays_of(&b.log, "support_creak").len(), 1);
    assert_eq!(plays_of(&b.log, "foundry_bell").len(), 1);
}
