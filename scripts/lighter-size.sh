#!/usr/bin/env bash
set -eu
mkdir -p pictures
rustc --version
case "$BUILD" in
  small)
    CARGO_PROFILE_WEB_OPT_LEVEL=z trunk build --release --cargo-profile web --dist out/dist
    ;;
  merge)
    wasm=(out/dist/client-*.wasm)
    wasm-opt "${wasm[0]}" --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-reference-types --enable-multivalue --enable-mutable-globals --merge-similar-functions --code-folding --duplicate-function-elimination --remove-unused-module-elements --reorder-functions -o reduced.wasm
    cp reduced.wasm "${wasm[0]}"
    ;;
esac
node scripts/lighter-size.mjs out/dist | tee pictures/report.txt
node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 72 --out pictures --dist out/dist
