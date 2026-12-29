//! Map-0 permanent M/L & extreme determinism and invariant suites:
//! - INV-1 reproducible hash trails across XS, S, M (`768×432`), L (`1024×576`), Wide (`1024×256`),
//!   and Tall (`256×512`) through `content::local_start` -> `content::resolve` -> `Sim` (SIM 16).
//! - INV-3/4/5/6/8 invariant checks (every-tick `check_cells` and `check_actors`, periodic
//!   snapshot/restore hash equality with live bodies/stamps).
//! - INV-2 cross-target (`x86_64` native vs `wasm32-wasip1` under `wasmtime`) bit-identical trail
//!   verification (`#[ignore]` so `cargo nextest` doesn't assume `artificers-cli.wasm` is prebuilt; run via
//!   `cargo nextest run -p harness --test map_sizes_determinism --run-ignored all` after building
//!   both native and `wasm32-wasip1` `artificers-cli`).

use std::path::PathBuf;
use std::process::Command;

use harness::arena::{Scene, parse_size};
use harness::{hash_trail_sized, sized_content_sim};
use sim::{Act, Needs, Sim, TickInput};

#[test]
fn parse_size_accepts_presets_extremes_and_valid_custom_and_rejects_bad() {
    assert_eq!(parse_size("xs"), Some((256, 160)));
    assert_eq!(parse_size("S"), Some((512, 288)));
    assert_eq!(parse_size("small"), Some((512, 288)));
    assert_eq!(parse_size("m"), Some((768, 432)));
    assert_eq!(parse_size("Medium"), Some((768, 432)));
    assert_eq!(parse_size("l"), Some((1024, 576)));
    assert_eq!(parse_size("large"), Some((1024, 576)));
    assert_eq!(parse_size("wide"), Some((1024, 256)));
    assert_eq!(parse_size("tall"), Some((256, 512)));
    assert_eq!(parse_size("768x432"), Some((768, 432)));
    assert_eq!(parse_size("1024×576"), Some((1024, 576)));
    assert_eq!(parse_size("640x352"), Some((640, 352)));

    for bad in [
        "", "128x128", "224x160", "1056x576", "512x300", "512x432", "1024x224", "256x544", "xl",
    ] {
        assert_eq!(parse_size(bad), None, "{bad}");
    }
}

#[test]
fn medium_large_and_extreme_trails_are_deterministic_and_seed_dependent() {
    for (w, h) in [
        (256u16, 160u16),
        (256, 512),
        (512, 288),
        (1024, 256),
        (768, 432),
        (1024, 576),
    ] {
        let a = hash_trail_sized(w, h, 7, 300, 60).expect("trail a");
        let b = hash_trail_sized(w, h, 7, 300, 60).expect("trail b");
        let c = hash_trail_sized(w, h, 11, 300, 60).expect("trail c");
        // On the medium map a keg can end seed 7 before tick 240. Check
        // that game too, and use seed 11 for five full intervals on every map.
        let d = hash_trail_sized(w, h, 11, 300, 60).expect("trail d");
        assert_eq!(c.len(), 5, "{w}x{h}");
        assert_eq!(a, b, "{w}x{h}: INV-1 reproducibility, seed 7");
        assert_eq!(c, d, "{w}x{h}: INV-1 reproducibility, seed 11");
        // Different lengths alone would say nothing about the hashes.
        assert_eq!(a[0].0, c[0].0);
        assert_ne!(a[0].1, c[0].1, "{w}x{h}: seed sensitivity");
    }
}

/// Full M (`768×432`) and L (`1024×576`) `Sim` invariant suites (INV-3/4/5/6/8) on both Churn
/// and Flood scenes with active Ignis/Geoclast casting, `CastStroke` painting, and explosions.
#[test]
fn medium_and_large_keep_inv3_inv4_inv5_inv6_inv8_invariants() {
    for (label, w, h) in [("Medium", 768u16, 432u16), ("Large", 1024u16, 576u16)] {
        for scene in [Scene::Churn, Scene::Flood] {
            let mut sim = sized_content_sim(w, h, 19, scene).expect("sized sim");
            let tables = sim.tables().clone();
            let mut out = Vec::new();
            let mut with_bodies = 0u32;
            for t in 0..300u32 {
                let input = match sim.needs() {
                    Needs::Input(_) => {
                        let r = sim::rng::rng(19 ^ u64::from(w), t, 0, 0, 3);
                        let act = if t % 75 == 20 {
                            Some(Act::Cast {
                                slot: (r % 5) as u8,
                                power: 75,
                            })
                        } else if t % 75 == 50 {
                            Some(Act::EndTurn)
                        } else {
                            None
                        };
                        TickInput {
                            buttons: (r & 0x07) as u8,
                            aim: 9_000,
                            act,
                        }
                    }
                    Needs::Nothing | Needs::All => TickInput::default(),
                    Needs::Finished(_) => break,
                };
                out.clear();
                sim.tick(input, &mut out);
                sim.check_cells()
                    .unwrap_or_else(|v| panic!("{label} {scene:?} tick {t}: INV-4 {v:?}"));
                sim.check_actors()
                    .unwrap_or_else(|v| panic!("{label} {scene:?} tick {t}: INV-5/6/8 {v}"));
                // Also soon after each cast, with its bodies in the air.
                if t % 60 == 30 || t % 75 == 23 {
                    let snap = sim.snapshot();
                    let mut restored = Sim::restore(tables.clone(), &snap)
                        .unwrap_or_else(|e| panic!("{label} {scene:?} tick {t} restore: {e:?}"));
                    assert_eq!(
                        restored.state_hash(),
                        sim.state_hash(),
                        "{label} {scene:?} tick {t}: INV-3"
                    );
                    if !sim.bodies().is_empty() {
                        with_bodies += 1;
                    }
                }
            }
            if scene == Scene::Churn {
                assert!(
                    with_bodies > 0 || sim.tick_count() == 300,
                    "{label}: ran full tick window"
                );
            }
        }
    }
}

/// Live INV-2 cross-target check (`x86_64` native vs `wasm32-wasip1` under `wasmtime`) across
/// XS, S, M (`768×432`), L (`1024×576`), Wide (`1024×256`), and Tall (`256×512`).
///
/// Build both binaries first:
/// `cargo build -p harness --bin artificers-cli && cargo build -p harness --bin artificers-cli --target wasm32-wasip1`
#[test]
#[ignore = "requires prebuilt native artificers-cli and wasm32-wasip1 artificers-cli.wasm plus wasmtime"]
fn inv2_native_vs_wasm_sml_and_extremes() {
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let native_bin = target_dir.join("debug/artificers-cli");
    let wasm_bin = target_dir.join("wasm32-wasip1/debug/artificers-cli.wasm");
    assert!(
        native_bin.exists(),
        "missing native artificers-cli at {}",
        native_bin.display()
    );
    assert!(
        wasm_bin.exists(),
        "missing wasm artificers-cli.wasm at {}",
        wasm_bin.display()
    );

    for (label, size_arg, seed, ticks) in [
        ("XS", "xs", "7", "600"),
        ("Tall", "tall", "7", "600"),
        ("Small", "s", "7", "600"),
        ("Wide", "wide", "7", "600"),
        // As in the native test, seed 7 ends before the fifth sample here.
        ("Medium", "m", "11", "600"),
        ("Large", "l", "7", "600"),
    ] {
        let native = Command::new(&native_bin)
            .args([
                "hash-trail",
                "--size",
                size_arg,
                "--seed",
                seed,
                "--ticks",
                ticks,
                "--every",
                "60",
            ])
            .output()
            .expect("run native artificers-cli");
        assert!(
            native.status.success(),
            "native artificers-cli failed on {label}: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        let wasm = Command::new("wasmtime")
            .args([
                "run",
                wasm_bin.to_str().expect("utf8 path"),
                "hash-trail",
                "--size",
                size_arg,
                "--seed",
                seed,
                "--ticks",
                ticks,
                "--every",
                "60",
            ])
            .output()
            .expect("run wasmtime artificers-cli.wasm");
        assert!(
            wasm.status.success(),
            "wasm artificers-cli failed on {label}: {}",
            String::from_utf8_lossy(&wasm.stderr)
        );
        let nat_out = String::from_utf8(native.stdout).expect("utf8");
        let wasm_out = String::from_utf8(wasm.stdout).expect("utf8");
        assert_eq!(
            nat_out, wasm_out,
            "INV-2 DIVERGENCE on {label} ({size_arg}):\nnative:\n{nat_out}\nwasm:\n{wasm_out}"
        );
        assert!(
            nat_out.lines().count() >= 5,
            "{label}: expected at least 5 trail samples, got {}",
            nat_out.lines().count()
        );
    }
}
