#!/usr/bin/env bash
set -euo pipefail
# These fixture edits never enter a distributable build. One deterministic local
# match seed and one six-tick slice per picture, even on a fast runner.
sed -i '/let sim = Sim::new(self.tables.clone(), \&init).map_err/i\        let mut init=init; init.seed=7;' crates/client/src/play.rs
sed -i '/camera::add_platform_plugins(\&mut app, \&cfg);/a\    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(100)));' crates/client/src/main.rs

HOT_DEPS=(
  bevy_ecs bevy_render bevy_ui bevy_ui_render bevy_sprite_render bevy_mesh
  bevy_asset bevy_platform bevy_extract wgpu wgpu-core wgpu-hal taffy
  hashbrown parley glow web-sys glam smallvec
)
COLD_CRATES=(
  bevy_reflect naga erased-serde ron wgsl-parse bevy_input bevy_window skrifa
  bevy_shape bevy_light bevy_winit wesl bevy_input_focus async-task
  bevy_camera bevy_text bevy_core_pipeline read-fonts harfrust png
  miniz_oxide fdeflate serde_json content bevy_math wgpu-types bevy_color
  bevy_sprite postcard net bevy_app winit bevy_time
)

case "$RECIPE" in
  base)
    ;;
  cold_z)
    for crate in "${COLD_CRATES[@]}"; do
      printf '\n[profile.web.package.%s]\nopt-level = "z"\n' "$crate" >> Cargo.toml
    done
    ;;
  deps_z_hot_s)
    printf '\n[profile.web.package."*"]\nopt-level = "z"\n' >> Cargo.toml
    for crate in "${HOT_DEPS[@]}"; do
      printf '\n[profile.web.package.%s]\nopt-level = "s"\n' "$crate" >> Cargo.toml
    done
    for crate in content net; do
      printf '\n[profile.web.package.%s]\nopt-level = "z"\n' "$crate" >> Cargo.toml
    done
    ;;
  root_z_hot_s)
    export CARGO_PROFILE_WEB_OPT_LEVEL=z
    for crate in client ui agent proto "${HOT_DEPS[@]}"; do
      printf '\n[profile.web.package.%s]\nopt-level = "s"\n' "$crate" >> Cargo.toml
    done
    ;;
  *)
    echo "unknown recipe: $RECIPE" >&2
    exit 2
    ;;
esac

rustc --version
trunk build --release --cargo-profile web --dist out
scripts/check-wasm-size.sh out/client-*.wasm | tee out/size.txt
