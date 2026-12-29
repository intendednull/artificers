#!/usr/bin/env bash
set -euo pipefail
# These fixture edits never enter a distributable build. One deterministic local
# match seed and one six-tick slice per picture, even on a fast runner.
sed -i '/let sim = Sim::new(self.tables.clone(), \&init).map_err/i\        let mut init=init; init.seed=7;' crates/client/src/play.rs
sed -i '/camera::add_platform_plugins(\&mut app, \&cfg);/a\    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(100)));' crates/client/src/main.rs
if [ "$RECIPE" != base ]; then export CARGO_PROFILE_WEB_OPT_LEVEL=z; fi
if [ "$RECIPE" = mixed ] || [ "$RECIPE" = hot ]; then
  for crate in bevy_ecs bevy_render bevy_ui wgpu-core wgpu-hal; do
    echo "[profile.web.package.$crate]" >>.cargo/config.toml
    echo 'opt-level = "s"' >>.cargo/config.toml
  done
  echo '[profile.web.package.client]' >>.cargo/config.toml
  if [ "$RECIPE" = hot ]; then
    echo 'opt-level = 2' >>.cargo/config.toml
  else
    echo 'opt-level = "s"' >>.cargo/config.toml
  fi
fi
rustc --version
trunk build --release --cargo-profile web --dist out
scripts/check-wasm-size.sh out/client-*.wasm | tee out/size.txt
