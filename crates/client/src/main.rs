//! The Bevy client (tech §1, §2.8): a view over the plain-Rust `sim`, the `ui` model and the
//! transports. Builds natively (dev window) and for `wasm32-unknown-unknown` via `trunk`.
//!
//! # Status (U0)
//!
//! A trivial app proving the toolchain: a noir clear colour, one sprite and a line of text.
//! Track C1 starts with the render spike of tech §2.8.

use bevy::prelude::*;

/// Background: `noir` near-black (UA §1.2 placeholder until `theme.ron` exists).
const BACKDROP: Color = Color::srgb_u8(0x0b, 0x0a, 0x0d);
/// Brass accent for the placeholder sprite.
const BRASS: Color = Color::srgb_u8(0xb0, 0x8d, 0x57);

fn main() {
    App::new()
        .insert_resource(ClearColor(BACKDROP))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Brimstroke".into(),
                // web/index.html provides this canvas; ignored natively.
                canvas: Some("#brimstroke".into()),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Sprite::from_color(BRASS, Vec2::new(64.0, 80.0)),
        Transform::from_xyz(0.0, 40.0, 0.0),
    ));
    commands.spawn((
        Text2d::new(format!(
            "Brimstroke  (sim v{}, proto v{})",
            sim::SIM_VERSION,
            proto::PROTO_VERSION
        )),
        TextColor(BRASS),
        Transform::from_xyz(0.0, -40.0, 0.0),
    ));
}
