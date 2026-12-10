#!/usr/bin/env bash
# The wasm-bindgen CLI must equal the crate version (tech §6). Checks four places agree:
# the `=` pin in crates/client/Cargo.toml, Cargo.lock, `wasm-bindgen --version` on PATH (from
# flake.nix), and Trunk.toml's [tools]. Also checks Trunk.toml's wasm_opt against `wasm-opt`.
# Run inside `nix develop` (the default shell carries the CLIs).
set -euo pipefail
cd "$(dirname "$0")/.."

pin=$(sed -n 's/^wasm-bindgen = "=\([0-9.]*\)"$/\1/p' crates/client/Cargo.toml)
lock=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
trunk=$(sed -n 's/^wasm_bindgen = "\([0-9.]*\)"$/\1/p' Trunk.toml)
cli=$(wasm-bindgen --version | awk '{ print $2 }')
flake=$(sed -n 's/.*wasm-bindgen-cli_\([0-9_]*\);.*/\1/p' flake.nix | tr _ .)

echo "wasm-bindgen: crate pin=$pin lock=$lock cli=$cli trunk=$trunk flake=$flake"
if [[ -z $pin || $pin != "$lock" || $pin != "$cli" || $pin != "$trunk" || $pin != "$flake" ]]; then
  echo "check-wasm-bindgen: MISMATCH. Pick a version nixpkgs carries (wasm-bindgen-cli_0_2_*)," >&2
  echo "pin the crate with '=', and update flake.nix, Trunk.toml and Cargo.lock together." >&2
  exit 1
fi

want_opt=$(sed -n 's/^wasm_opt = "version_\([0-9]*\)"$/\1/p' Trunk.toml)
have_opt=$(wasm-opt --version | awk '{ print $3 }')
echo "wasm-opt: trunk=$want_opt path=$have_opt"
if [[ $want_opt != "$have_opt" ]]; then
  echo "check-wasm-bindgen: Trunk.toml wasm_opt (version_$want_opt) != wasm-opt on PATH ($have_opt)" >&2
  exit 1
fi
echo "check-wasm-bindgen: ok"
