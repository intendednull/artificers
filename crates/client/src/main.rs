//! The Bevy client (tech §1, §2.8): a view over the plain-Rust `sim`, the `ui` model and the
//! transports. Builds natively (dev window) and for `wasm32-unknown-unknown` via `trunk`.
//!
//! Keep this file a thin list of plugins: each track adds its own (C2 [`game::GamePlugin`]:
//! world pass, sim clock, camera, input, sprites; G2 [`audio::AudioPlugin`]; D2: the UI view).

mod anvil;
mod audio;
mod bench;
mod biome;
mod camera;
mod cast_hint;
mod churn;
mod clipboard;
mod config;
#[cfg(any(test, target_arch = "wasm32"))]
mod console;
mod damage;
mod early_input;
#[cfg(not(target_arch = "wasm32"))]
mod element_clips;
mod elements;
#[cfg(target_arch = "wasm32")]
mod feedback;
mod first_visit;
mod fonts;
mod fuse;
mod game;
mod gas_render;
mod hub;
mod hub_net;
pub mod hub_session;
mod input;
mod juice;
mod lifecycle;
mod p2p_link;
mod paint;
mod palette;
mod party;
mod phenomena;
mod play;
mod pointer;
mod post;
mod profile_store;
mod quad_batch;
#[cfg(test)]
mod relay_e2e;
mod relay_link;
mod render_order;
mod replay;
mod respawn_pick;
mod ropes;
mod scene;
mod seat_storage;
#[cfg(test)]
mod shader_check;
mod shell;
mod spell_fx;
mod sprite_fix;
mod sprites;
mod ui_view;
mod workshop;
mod world_render;

use bevy::prelude::*;

use config::Config;
use world_render::{Probe, ProbeData};

/// Runs what libraries want to have run before `main`, once. See `build.rs`.
#[cfg(target_arch = "wasm32")]
fn run_start_up_code() {
    unsafe extern "C" {
        fn __wasm_call_ctors();
    }
    // SAFETY: the linker makes this function, and nothing has run before `main`.
    unsafe { __wasm_call_ctors() }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    {
        run_start_up_code();
        console::install();
    }
    let cfg = Config::load();
    let probe = Probe::default();
    if let Ok(mut p) = probe.0.lock() {
        *p = ProbeData {
            gpu_wait: cfg.headless,
            ..default()
        };
    }
    let mut app = App::new();
    app.insert_resource(cfg.clone()).insert_resource(probe);
    camera::add_platform_plugins(&mut app, &cfg);
    if !cfg.headless && !cfg.bench {
        app.add_plugins(ui_view::UiViewPlugin);
    }
    app.add_plugins((
        anvil::AnvilPlugin,
        game::GamePlugin,
        gas_render::GasRenderPlugin,
        hub::LabPlugin,
        audio::AudioPlugin,
        play::PlayPlugin,
        party::PartyPlugin,
        paint::PaintPlugin,
        shell::ShellPlugin,
        lifecycle::LifecyclePlugin,
        sprite_fix::SpriteQuadFixPlugin,
        (respawn_pick::RespawnPickPlugin, cast_hint::CastHintPlugin),
        ropes::RopePlugin,
        early_input::EarlyInputPlugin,
    ))
    .run();
}
