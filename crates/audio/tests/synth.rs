//! Device-free tests for `audio::synth` (native-spec §3.2).

use audio::clip_player::ClipBank;
use audio::synth::{
    DEFAULT_QUEUE_CAPACITY, PatchId, PatchTable, Synth, SynthCommand, command_queue,
};
use audio::{AudioCommand, Bus, ClipStart, VoiceId};
use content::present::AudioPatches;
use sim::Phase;

const SAMPLE_RATE: u32 = 48_000;

fn load_shipped() -> (AudioPatches, Vec<(f32, f32)>) {
    let files = content::builtin::files();
    let set = content::load(&files).expect("builtin content loads");
    let present = content::load_presentation(&files, &set).expect("builtin presentation loads");
    let tables = content::compile(&set).expect("builtin content compiles");
    let tones = footstep_tones(&tables);
    (present.audio, tones)
}

fn footstep_tones(tables: &sim::Tables) -> Vec<(f32, f32)> {
    tables
        .materials
        .iter()
        .map(|m| {
            let name = m.name.to_ascii_lowercase();
            match m.phase {
                _ if name.contains("wood") || name.contains("shroom") => (600.0, 1.2),
                _ if name.contains("ice") || name.contains("crystal") || name.contains("glass") => {
                    (3200.0, 0.9)
                }
                _ if name.contains("metal") => (2400.0, 1.0),
                Phase::Solid => (1400.0, 1.0),
                Phase::Powder => (2600.0, 1.1),
                Phase::Liquid => (500.0, 1.6),
                Phase::Gas | Phase::Energy => (0.0, 0.0),
            }
        })
        .collect()
}

fn rms(buf: &[f32]) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    let sum: f64 = buf.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / buf.len() as f64).sqrt() as f32
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()))
}

#[test]
fn every_shipped_patch_renders_non_silent_finite_bounded_audio() {
    let (patches, tones) = load_shipped();
    assert!(!patches.patches.is_empty());

    // Find a solid material index (Stone) for footstep variant test.
    let stone_variant = tones
        .iter()
        .position(|&(hz, g)| hz > 1000.0 && g > 0.5)
        .map(|i| i as u8);

    for (idx, patch) in patches.patches.iter().enumerate() {
        let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
        let variant = if patch.name == "footstep" {
            stone_variant
        } else {
            None
        };
        synth.apply(&SynthCommand::Play {
            voice: VoiceId(1),
            patch: PatchId(idx as u16),
            bus: Bus::Sfx,
            gain: 1000,
            pan: 0,
            looping: patch.looped,
            variant,
            semitones: 0,
        });

        // Render 1.5 seconds (enough for delayed layers and slow attacks like drone_menu).
        let mut buf = vec![0.0f32; (SAMPLE_RATE as usize) * 2 * 3 / 2];
        synth.render(&mut buf);

        for (i, &s) in buf.iter().enumerate() {
            assert!(
                s.is_finite(),
                "patch `{}` produced non-finite sample {s} at {i}",
                patch.name
            );
            assert!(
                s.abs() <= 1.0,
                "patch `{}` exceeded full scale ({s}) at {i}",
                patch.name
            );
        }
        let p = peak(&buf);
        let r = rms(&buf);
        assert!(
            p > 1e-4 && r > 1e-5,
            "patch `{}` rendered silent (peak={p}, rms={r})",
            patch.name
        );
    }
}

#[test]
fn air_footstep_variant_is_silent() {
    let (patches, tones) = load_shipped();
    let table = PatchTable::from_patches(&patches);
    let footstep = table.resolve("footstep").expect("footstep patch");
    let air_variant = tones
        .iter()
        .position(|&(hz, g)| hz == 0.0 && g == 0.0)
        .expect("air tone") as u8;

    let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
    synth.apply(&SynthCommand::Play {
        voice: VoiceId(1),
        patch: footstep,
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: false,
        variant: Some(air_variant),
        semitones: 0,
    });
    let mut buf = vec![0.0f32; (SAMPLE_RATE as usize) / 4 * 2];
    synth.render(&mut buf);
    assert_eq!(peak(&buf), 0.0, "footstep on Air must be silent");
}

#[test]
fn stop_fades_loops_and_oneshots_to_silence() {
    let (patches, tones) = load_shipped();
    let table = PatchTable::from_patches(&patches);

    // 1. Continuous loop (`fire`, release_ms: 300).
    let fire = table.resolve("fire").expect("fire patch");
    let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
    synth.apply(&SynthCommand::Play {
        voice: VoiceId(10),
        patch: fire,
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: true,
        variant: None,
        semitones: 0,
    });
    let mut active_buf = vec![0.0f32; (SAMPLE_RATE as usize) / 2 * 2];
    synth.render(&mut active_buf);
    assert!(
        rms(&active_buf) > 1e-3,
        "loop should be audible before Stop"
    );

    synth.apply(&SynthCommand::Stop { voice: VoiceId(10) });
    // Render through the 300 ms release + margin (0.6 s).
    let mut fade_buf = vec![0.0f32; (SAMPLE_RATE as usize) * 6 / 10 * 2];
    synth.render(&mut fade_buf);
    assert_eq!(synth.active_voices(), 0, "stopped loop must deactivate");

    // Tail after release must be silent.
    let mut tail_buf = vec![0.0f32; (SAMPLE_RATE as usize) / 4 * 2];
    synth.render(&mut tail_buf);
    assert!(
        peak(&tail_buf) < 1e-5,
        "stopped loop must reach silence (peak={})",
        peak(&tail_buf)
    );

    // 2. Reverberant one-shot (`ko_bell`, 60% reverb) stopped early.
    let bell = table.resolve("ko_bell").expect("ko_bell patch");
    let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
    synth.apply(&SynthCommand::Play {
        voice: VoiceId(20),
        patch: bell,
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: false,
        variant: None,
        semitones: 0,
    });
    let mut hit = vec![0.0f32; (SAMPLE_RATE as usize) / 10 * 2];
    synth.render(&mut hit);
    assert!(peak(&hit) > 1e-2);

    synth.apply(&SynthCommand::Stop { voice: VoiceId(20) });
    // 30 ms voice fade + ~2.5 s for cellar reverb tail to decay completely.
    let mut decay = vec![0.0f32; (SAMPLE_RATE as usize) * 5 / 2 * 2];
    synth.render(&mut decay);
    assert_eq!(synth.active_voices(), 0);

    let mut silence = vec![0.0f32; (SAMPLE_RATE as usize) / 4 * 2];
    synth.render(&mut silence);
    assert!(
        peak(&silence) < 1e-4,
        "reverb tail after Stop must decay to silence (peak={})",
        peak(&silence)
    );
}

#[test]
fn same_commands_produce_bit_identical_buffers() {
    let (patches, tones) = load_shipped();
    let table = PatchTable::from_patches(&patches);

    let run = || {
        let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
        let cmds = [
            (
                0,
                SynthCommand::Play {
                    voice: VoiceId(1),
                    patch: table.resolve("rain").unwrap(),
                    bus: Bus::Ambience,
                    gain: 800,
                    pan: 0,
                    looping: true,
                    variant: None,
                    semitones: 0,
                },
            ),
            (
                0,
                SynthCommand::Play {
                    voice: VoiceId(2),
                    patch: table.resolve("gunpowder").unwrap(),
                    bus: Bus::Sfx,
                    gain: 1000,
                    pan: -450,
                    looping: false,
                    variant: None,
                    semitones: 0,
                },
            ),
            (
                4,
                SynthCommand::BusLevel {
                    bus: Bus::Ambience,
                    level: 501,
                },
            ),
            (
                8,
                SynthCommand::Play {
                    voice: VoiceId(3),
                    patch: table.resolve("crystal").unwrap(),
                    bus: Bus::Sfx,
                    gain: 900,
                    pan: 600,
                    looping: false,
                    variant: None,
                    semitones: 2,
                },
            ),
            (
                12,
                SynthCommand::Param {
                    voice: VoiceId(1),
                    gain: 400,
                    pan: 200,
                },
            ),
            (16, SynthCommand::Stop { voice: VoiceId(1) }),
        ];

        let block_frames = 512;
        let mut out = Vec::new();
        for block in 0..32usize {
            for (at, cmd) in &cmds {
                if *at == block {
                    synth.apply(cmd);
                }
            }
            let mut chunk = vec![0.0f32; block_frames * 2];
            synth.render(&mut chunk);
            out.extend_from_slice(&chunk);
        }
        out
    };

    let a = run();
    let b = run();
    assert_eq!(a.len(), b.len());
    assert!(
        a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()),
        "identical command sequences must render bit-identical audio"
    );
}

#[test]
fn heavy_polyphony_never_clips_above_full_scale_or_produces_nan() {
    let (patches, tones) = load_shipped();
    let table = PatchTable::from_patches(&patches);
    let boom = table.resolve("gunpowder").unwrap();
    let flux = table.resolve("slime_flux").unwrap();
    let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);

    // Fire 80 simultaneous loud voices (exceeds MAX_VOICES = 64 to exercise stealing too).
    for i in 0..80u32 {
        synth.apply(&SynthCommand::Play {
            voice: VoiceId(i),
            patch: if i % 2 == 0 { boom } else { flux },
            bus: Bus::Sfx,
            gain: 2000,
            pan: ((i as i16 * 37) % 1700) - 850,
            looping: false,
            variant: None,
            semitones: (i % 7) as u8,
        });
    }

    let mut buf = vec![0.0f32; (SAMPLE_RATE as usize) * 2];
    synth.render(&mut buf);
    assert!(peak(&buf) > 0.5, "limiter stress test must be loud");
    for (i, &s) in buf.iter().enumerate() {
        assert!(s.is_finite(), "non-finite sample at {i}");
        assert!(s.abs() <= 1.0, "sample {s} exceeded full scale at {i}");
    }
}

#[test]
fn pan_and_bus_levels_route_correctly() {
    let (patches, tones) = load_shipped();
    let table = PatchTable::from_patches(&patches);
    let click = table.resolve("ui_click").unwrap();

    // Pan left vs right.
    let measure_lr = |pan: i16| {
        let mut s = Synth::new(&patches, &tones, SAMPLE_RATE);
        s.apply(&SynthCommand::Play {
            voice: VoiceId(1),
            patch: click,
            bus: Bus::Sfx,
            gain: 1000,
            pan,
            looping: false,
            variant: None,
            semitones: 0,
        });
        let mut buf = vec![0.0f32; (SAMPLE_RATE as usize) / 10 * 2];
        s.render(&mut buf);
        let l: Vec<f32> = buf.chunks_exact(2).map(|c| c[0]).collect();
        let r: Vec<f32> = buf.chunks_exact(2).map(|c| c[1]).collect();
        (rms(&l), rms(&r))
    };
    let (ll, lr) = measure_lr(-850);
    assert!(ll > lr * 3.0, "left pan should favour left ({ll} vs {lr})");
    let (rl, rr) = measure_lr(850);
    assert!(
        rr > rl * 3.0,
        "right pan should favour right ({rl} vs {rr})"
    );

    // Master bus 0 silences output after bus smoother settles.
    let mut s = Synth::new(&patches, &tones, SAMPLE_RATE);
    s.apply(&SynthCommand::BusLevel {
        bus: Bus::Master,
        level: 0,
    });
    let mut settle = vec![0.0f32; (SAMPLE_RATE as usize) / 2 * 2];
    s.render(&mut settle);
    s.apply(&SynthCommand::Play {
        voice: VoiceId(2),
        patch: table.resolve("gunpowder").unwrap(),
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: false,
        variant: None,
        semitones: 0,
    });
    let mut muted = vec![0.0f32; (SAMPLE_RATE as usize) / 4 * 2];
    s.render(&mut muted);
    assert!(
        peak(&muted) < 1e-4,
        "master bus 0 must silence output (peak={})",
        peak(&muted)
    );
}

#[test]
fn bounded_queue_roundtrips_and_counts_drops_when_full() {
    let (mut tx, mut rx) = command_queue(16);
    assert_eq!(tx.capacity(), 16);
    assert_eq!(tx.dropped(), 0);

    let samples = [
        SynthCommand::Play {
            voice: VoiceId(u32::MAX),
            patch: PatchId(u16::MAX),
            bus: Bus::Ambience,
            gain: 1234,
            pan: -850,
            looping: true,
            variant: Some(255),
            semitones: 12,
        },
        SynthCommand::Play {
            voice: VoiceId(0),
            patch: PatchId(0),
            bus: Bus::Sfx,
            gain: 0,
            pan: 850,
            looping: false,
            variant: None,
            semitones: 0,
        },
        SynthCommand::Param {
            voice: VoiceId(42),
            gain: 999,
            pan: i16::MIN,
        },
        SynthCommand::Stop { voice: VoiceId(77) },
        SynthCommand::BusLevel {
            bus: Bus::Master,
            level: 501,
        },
    ];

    for i in 0..16 {
        assert!(tx.push(samples[i % samples.len()]));
    }
    // Queue is now full: next 5 pushes drop and increment dropped counter.
    for _ in 0..5 {
        assert!(!tx.push(SynthCommand::Stop {
            voice: VoiceId(999),
        }));
    }
    assert_eq!(tx.dropped(), 5);
    assert_eq!(rx.dropped(), 5);

    // Original 16 items pop intact in FIFO order.
    for i in 0..16 {
        assert_eq!(rx.pop(), Some(samples[i % samples.len()]));
    }
    assert_eq!(rx.pop(), None);

    // Default capacity sanity check.
    let (tx2, _rx2) = command_queue(DEFAULT_QUEUE_CAPACITY);
    assert_eq!(tx2.capacity(), DEFAULT_QUEUE_CAPACITY);
}

#[test]
fn patch_table_resolves_names_and_ignores_music_telemetry() {
    let (patches, _) = load_shipped();
    let table = PatchTable::from_patches(&patches);
    assert_eq!(table.len(), patches.patches.len());

    let cmd = AudioCommand::Play {
        voice: VoiceId(1),
        patch: "gunpowder".into(),
        bus: Bus::Sfx,
        gain: 1000,
        pan: -200,
        looping: false,
        variant: None,
        semitones: 0,
    };
    let translated = table.translate(&cmd).expect("known patch resolves");
    assert!(matches!(
        translated,
        SynthCommand::Play {
            voice: VoiceId(1),
            pan: -200,
            ..
        }
    ));

    assert!(
        table
            .translate(&AudioCommand::Play {
                voice: VoiceId(2),
                patch: "does_not_exist".into(),
                bus: Bus::Sfx,
                gain: 1000,
                pan: 0,
                looping: false,
                variant: None,
                semitones: 0,
            })
            .is_none()
    );
    assert!(
        table
            .translate(&AudioCommand::Music {
                state: audio::MusicState::Match,
                transpose: 0,
            })
            .is_none()
    );
    assert!(
        table
            .translate(&AudioCommand::MusicIntensity {
                intensity: audio::MusicIntensity::Critical,
            })
            .is_none()
    );
}

#[test]
fn odd_and_empty_buffers_and_unknown_patch_never_panic() {
    let (patches, tones) = load_shipped();
    let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
    synth.apply(&SynthCommand::Play {
        voice: VoiceId(1),
        patch: PatchId(9999),
        bus: Bus::Sfx,
        gain: 1000,
        pan: 0,
        looping: false,
        variant: Some(250),
        semitones: 0,
    });
    let mut empty = [];
    synth.render(&mut empty);
    let mut odd = [1.0f32; 5];
    synth.render(&mut odd);
    assert_eq!(odd[4], 0.0);
}

fn no_patches() -> AudioPatches {
    AudioPatches {
        patches: Vec::new(),
    }
}

/// Clip 0 is a constant level of 0.5 for 0.1 s. Clip 1 is a slope from 0 to 1 for 0.1 s.
fn clip_synth() -> (Synth, PatchTable) {
    let synth = Synth::new(&no_patches(), &[], SAMPLE_RATE);
    let slope = (0..4800).map(|i| i as f32 / 4800.0).collect();
    let bank = ClipBank::new(SAMPLE_RATE, vec![vec![0.5; 4800], slope]);
    assert!(synth.clip_store().set(bank).is_ok());
    let table = PatchTable::default().with_clips(&["level", "slope"]);
    (synth, table)
}

fn clip(name: &str, delay_ms: u16, length_ms: Option<u16>) -> ClipStart {
    ClipStart {
        clip: name.into(),
        delay_ms,
        rate: 1000,
        gain: 400,
        length_ms,
        fade_out_ms: 10,
    }
}

fn play_clips(looping: bool, clips: Vec<ClipStart>) -> AudioCommand {
    AudioCommand::PlayClips {
        voice: VoiceId(7),
        bus: Bus::Ui,
        gain: 1000,
        pan: 0,
        looping,
        clips,
    }
}

/// Sends the command through the queue, as the client does.
fn send(synth: &mut Synth, table: &PatchTable, cmd: &AudioCommand) {
    let (mut tx, mut rx) = command_queue(16);
    table.translate_each(cmd, |c| assert!(tx.push(c)));
    while let Some(c) = rx.pop() {
        synth.apply(&c);
    }
}

/// Renders `ms` and returns the peak of each 10 ms.
fn peaks(synth: &mut Synth, ms: usize) -> Vec<f32> {
    let mut buf = vec![0.0; ms * 96];
    synth.render(&mut buf);
    assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    buf.chunks(960).map(peak).collect()
}

#[test]
fn clip_commands_keep_their_values_in_the_queue() {
    let (_, table) = clip_synth();
    let cmd = AudioCommand::AddClips {
        voice: VoiceId(u32::MAX),
        bus: Bus::Ambience,
        gain: 65_535,
        pan: -850,
        clips: vec![
            ClipStart {
                clip: "slope".into(),
                delay_ms: 65_535,
                rate: 1040,
                gain: 65_534,
                length_ms: Some(65_533),
                fade_out_ms: 65_532,
            },
            clip("not_a_clip", 0, None),
        ],
    };
    let (mut tx, mut rx) = command_queue(16);
    let mut sent = Vec::new();
    table.translate_each(&cmd, |c| {
        sent.push(c);
        tx.push(c);
    });
    assert_eq!(sent.len(), 2, "an unknown clip gives no command");
    let received: Vec<_> = std::iter::from_fn(|| rx.pop()).collect();
    assert_eq!(sent, received);
}

#[test]
fn clips_play_with_delay_length_and_fade_then_retire() {
    let (mut synth, table) = clip_synth();
    let clips = vec![clip("level", 50, Some(40))];
    send(&mut synth, &table, &play_clips(false, clips));
    let p = peaks(&mut synth, 200);
    assert!(
        p[..5].iter().all(|&v| v == 0.0),
        "silent in the delay: {p:?}"
    );
    let level = 0.5 * 0.4 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((p[6] - level).abs() < 0.01, "{p:?}");
    assert!(p[9..].iter().all(|&v| v == 0.0), "silent at the end: {p:?}");
    assert_eq!(synth.active_voices(), 0, "the voice retires");
}

#[test]
fn a_clip_loop_continues_and_stops_with_a_fade() {
    let (mut synth, table) = clip_synth();
    send(
        &mut synth,
        &table,
        &play_clips(true, vec![clip("level", 0, None)]),
    );
    let p = peaks(&mut synth, 1000);
    assert!(p.iter().all(|&v| v > 0.13), "the loop has a gap: {p:?}");

    synth.apply(&SynthCommand::Param {
        voice: VoiceId(7),
        gain: 500,
        pan: 0,
    });
    let p = peaks(&mut synth, 400);
    assert!((p[39] / p[0] - 0.5).abs() < 0.05, "{p:?}");

    synth.apply(&SynthCommand::Stop { voice: VoiceId(7) });
    let p = peaks(&mut synth, 200);
    assert!(p[2] > p[6] && p[6] > 0.0, "a fade, not a cut: {p:?}");
    assert!(p[11..].iter().all(|&v| v == 0.0), "{p:?}");
    assert_eq!(synth.active_voices(), 0);
}

#[test]
fn added_clips_join_a_voice_or_start_it_again() {
    let (mut synth, table) = clip_synth();
    let add = AudioCommand::AddClips {
        voice: VoiceId(7),
        bus: Bus::Ui,
        gain: 1000,
        pan: 0,
        clips: vec![clip("level", 0, None)],
    };
    send(
        &mut synth,
        &table,
        &play_clips(false, vec![clip("level", 0, None)]),
    );
    let one = peaks(&mut synth, 20)[1];
    send(&mut synth, &table, &add);
    let two = peaks(&mut synth, 20)[1];
    assert_eq!(synth.active_voices(), 1);
    assert!((two / one - 2.0).abs() < 0.05, "{one} {two}");

    peaks(&mut synth, 300);
    assert_eq!(synth.active_voices(), 0);
    send(&mut synth, &table, &add);
    assert!(peaks(&mut synth, 20)[1] > 0.1, "the voice starts again");
}

#[test]
fn clip_overload_and_missing_clips_are_safe() {
    let (mut synth, table) = clip_synth();
    for round in 0..40u32 {
        for voice in 0..50 {
            for entry in 0..14u16 {
                let mut c = clip(["level", "slope"][usize::from(entry % 2)], entry, None);
                (c.gain, c.rate) = (4000, [0, 1000, 65_535][usize::from(entry % 3)]);
                let looping = voice % 2 == 0;
                table.translate_each(
                    &AudioCommand::PlayClips {
                        voice: VoiceId(voice),
                        bus: [Bus::Sfx, Bus::Ambience, Bus::Music][voice as usize % 3],
                        gain: 4000,
                        pan: 2000,
                        looping,
                        clips: vec![c; 14],
                    },
                    |c| synth.apply(&c),
                );
            }
            if (voice + round) % 3 == 0 {
                synth.apply(&SynthCommand::Stop {
                    voice: VoiceId(voice),
                });
            }
        }
        peaks(&mut synth, 10);
    }

    // Clips have no effect before the store is set.
    let mut empty = Synth::new(&no_patches(), &[], SAMPLE_RATE);
    send(
        &mut empty,
        &table,
        &play_clips(true, vec![clip("level", 0, None)]),
    );
    assert!(peaks(&mut empty, 50).iter().all(|&v| v == 0.0));
    assert_eq!(empty.active_voices(), 0);
}
