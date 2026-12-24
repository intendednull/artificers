#!/usr/bin/env bash
# Enforces the crate dependency table of tech §1: each crate's direct dependencies must be on its
# allow-list, only `client` may reach Bevy, and `sim` must never reach `rand`.
# Needs: cargo, jq (both in `nix develop .#headless`).
set -euo pipefail
cd "$(dirname "$0")/.."

declare -A allowed=(
  [sim]="serde postcard xxhash-rust bitflags"
  [content]="sim serde postcard ron serde_json png miniz_oxide base64 xxhash-rust"
  [audio]="sim content serde ron"
  [proto]="sim serde postcard xxhash-rust blake3 subtle"
  [net]="proto tokio tokio-tungstenite rustls webpki-roots web-sys wasm-bindgen js-sys"
  [agent]="sim content serde serde_json"
  [ui]="sim content proto agent serde"
  [harness]="sim content proto agent ui audio serde_json net tokio reqwest"
  [relay]="proto net tokio axum futures-core serde serde_json reqwest rustls webpki-roots aws-lc-rs"
  [client]="sim content proto net agent ui audio bevy wasm-bindgen serde_json web-sys js-sys wgpu-types"
)

meta=$(cargo metadata --no-deps --format-version 1 --offline 2>/dev/null || cargo metadata --no-deps --format-version 1)
fail=0
members=$(jq -r '.packages[].name' <<<"$meta" | sort)
for crate in $members; do
  if [[ -z ${allowed[$crate]+x} ]]; then
    echo "check-deps: crate '$crate' is not in the tech §1 table" >&2; fail=1; continue
  fi
  # Normal (non-dev, non-build) direct dependencies, any target, optional or not.
  deps=$(jq -r --arg c "$crate" '.packages[] | select(.name == $c) | .dependencies[] | select(.kind == null) | .name' <<<"$meta" | sort -u)
  for d in $deps; do
    if [[ " ${allowed[$crate]} " != *" $d "* ]]; then
      echo "check-deps: $crate -> $d is not allowed (tech §1)" >&2; fail=1
    fi
  done
done

# Transitive bans (normal edges, host target, all features).
for crate in $members; do
  [[ $crate == client ]] && continue
  if cargo tree -q -p "$crate" -e normal --all-features --prefix none 2>/dev/null | grep -qE '^bevy(_[a-z_]+)? v'; then
    echo "check-deps: $crate reaches Bevy; only client may (tech §1)" >&2; fail=1
  fi
done
if cargo tree -q -p sim -e normal --prefix none | grep -qE '^(rand|rand_core|getrandom) v'; then
  echo "check-deps: sim reaches rand/getrandom (tech §2.2)" >&2; fail=1
fi

# The client names a type of the graphics library that Bevy brings. After a Bevy update the two must
# still be one version, or the types no longer match and the game ships both.
versions=$(grep -A1 '^name = "wgpu-types"$' Cargo.lock | grep '^version' | sort -u)
if [[ $(wc -l <<<"$versions") -ne 1 ]]; then
  echo "check-deps: more than one wgpu-types: ${versions//$'\n'/, }. Set crates/client to the one Bevy uses" >&2; fail=1
fi

if [[ $fail -ne 0 ]]; then exit 1; fi
echo "check-deps: ok ($(wc -w <<<"$members") crates)"
