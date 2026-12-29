#!/usr/bin/env bash
set -eu
mkdir -p pictures
rustc --version
cargo build --release --lib -p audio -p harness -p sim -p content
deps=target/release/deps
json=("$deps"/libserde_json-*.rlib)
rustc --edition 2024 -L dependency="$deps" --extern audio=target/release/libaudio.rlib --extern sim=target/release/libsim.rlib --extern content=target/release/libcontent.rlib --extern serde_json="${json[0]}" scripts/prepare.rs -o prepare
./prepare
trunk build --release --cargo-profile web --dist out
scripts/check-wasm-size.sh out/client-*.wasm | tee pictures/size.txt
node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 72 --out pictures --dist out
