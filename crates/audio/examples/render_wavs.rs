//! Device-free WAV renderer for Neon's ear-check of every shipped `content/audio.ron` patch
//! (native-spec §3.2). Never opens an audio device; writes 48 kHz 16-bit stereo WAVs under
//! `tests/out/nat2/`.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use audio::synth::{PatchId, PatchTable, Synth, SynthCommand};
use audio::{Bus, VoiceId};
use sim::Phase;

const SAMPLE_RATE: u32 = 48_000;

fn main() {
    let out_dir = Path::new("tests/out/nat2");
    fs::create_dir_all(out_dir).expect("create tests/out/nat2");

    let files = content::builtin::files();
    let set = content::load(&files).expect("builtin content loads");
    let present = content::load_presentation(&files, &set).expect("builtin presentation loads");
    let patches = present.audio;
    let tables = content::compile(&set).expect("builtin content compiles");
    let tones = footstep_tones(&tables);

    let find_mat = |needle: &str| {
        tables
            .materials
            .iter()
            .position(|m| m.name.eq_ignore_ascii_case(needle))
            .map(|i| i as u8)
    };
    let stone = find_mat("Stone");
    let wood = find_mat("Wood");
    let water = find_mat("Water");

    let mut count = 0usize;
    for (idx, p) in patches.patches.iter().enumerate() {
        let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
        let variant = if p.name == "footstep" { stone } else { None };
        synth.apply(&SynthCommand::Play {
            voice: VoiceId(1),
            patch: PatchId(idx as u16),
            bus: Bus::Sfx,
            gain: 1000,
            pan: 0,
            looping: p.looped,
            variant,
            semitones: 0,
        });

        let mut samples = Vec::new();
        if p.looped {
            // 3.0 s sustained + Stop + release + 0.5 s tail.
            let mut active = vec![0.0f32; (SAMPLE_RATE as usize) * 3 * 2];
            synth.render(&mut active);
            samples.extend_from_slice(&active);

            synth.apply(&SynthCommand::Stop { voice: VoiceId(1) });
            let release_ms = p
                .layers
                .iter()
                .map(|l| u32::from(l.env.release_ms))
                .max()
                .unwrap_or(100)
                .max(100);
            let tail_frames = ((release_ms as f32 * 0.001 + 0.5) * SAMPLE_RATE as f32) as usize;
            let mut tail = vec![0.0f32; tail_frames * 2];
            synth.render(&mut tail);
            samples.extend_from_slice(&tail);
        } else {
            let len_ms = p
                .layers
                .iter()
                .map(|l| {
                    u32::from(l.delay_ms)
                        + u32::from(l.env.attack_ms)
                        + u32::from(l.env.decay_ms)
                        + u32::from(l.env.release_ms)
                })
                .max()
                .unwrap_or(200);
            let total_s = (len_ms as f32 * 0.001) + if p.reverb_pct > 0 { 0.8 } else { 0.15 };
            let frames = (total_s.max(0.25) * SAMPLE_RATE as f32) as usize;
            samples.resize(frames * 2, 0.0);
            synth.render(&mut samples);
        }

        let path = out_dir.join(format!("{}.wav", p.name));
        write_wav(&path, SAMPLE_RATE, &samples);
        let pk = samples.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        let rms = (samples
            .iter()
            .map(|&s| f64::from(s) * f64::from(s))
            .sum::<f64>()
            / samples.len().max(1) as f64)
            .sqrt() as f32;
        println!(
            "  {:20} {:5.2}s  peak={:6.1} dB  rms={:6.1} dB",
            p.name,
            samples.len() as f32 / (2.0 * SAMPLE_RATE as f32),
            20.0 * pk.max(1e-6).log10(),
            20.0 * rms.max(1e-6).log10(),
        );
        count += 1;
    }

    // Extra material footstep variants so Neon can verify per-material retuning.
    let table = PatchTable::from_patches(&patches);
    if let Some(footstep) = table.resolve("footstep") {
        for (label, mat) in [("wood", wood), ("water", water)] {
            if let Some(var) = mat {
                let mut synth = Synth::new(&patches, &tones, SAMPLE_RATE);
                synth.apply(&SynthCommand::Play {
                    voice: VoiceId(1),
                    patch: footstep,
                    bus: Bus::Sfx,
                    gain: 1000,
                    pan: 0,
                    looping: false,
                    variant: Some(var),
                    semitones: 0,
                });
                let mut samples = vec![0.0f32; (SAMPLE_RATE as usize) / 4 * 2];
                synth.render(&mut samples);
                let path = out_dir.join(format!("footstep_{label}.wav"));
                write_wav(&path, SAMPLE_RATE, &samples);
                count += 1;
            }
        }
    }

    println!("rendered {count} WAV files to {}", out_dir.display());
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

fn write_wav(path: &Path, sample_rate: u32, stereo_f32: &[f32]) {
    let file = File::create(path).expect("create wav file");
    let mut w = BufWriter::new(file);
    let channels: u16 = 2;
    let bits: u16 = 16;
    let data_bytes = (stereo_f32.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits / 8);
    let block_align = channels * (bits / 8);

    w.write_all(b"RIFF").unwrap();
    w.write_all(&riff_size.to_le_bytes()).unwrap();
    w.write_all(b"WAVE").unwrap();
    w.write_all(b"fmt ").unwrap();
    w.write_all(&16u32.to_le_bytes()).unwrap();
    w.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    w.write_all(&channels.to_le_bytes()).unwrap();
    w.write_all(&sample_rate.to_le_bytes()).unwrap();
    w.write_all(&byte_rate.to_le_bytes()).unwrap();
    w.write_all(&block_align.to_le_bytes()).unwrap();
    w.write_all(&bits.to_le_bytes()).unwrap();
    w.write_all(b"data").unwrap();
    w.write_all(&data_bytes.to_le_bytes()).unwrap();

    for &s in stereo_f32 {
        let clamped = if s.is_finite() {
            s.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let pcm = (clamped * 32767.0).round() as i16;
        w.write_all(&pcm.to_le_bytes()).unwrap();
    }
    w.flush().unwrap();
}
