#!/usr/bin/env bash
# Builds the deploy package and verifies it locally (tech §4.5, §6; docs/deploy-conventions.md).
# Never contacts Fly.
#
#   scripts/stage-deploy.sh --stage-only   static relay + release web build into deploy/stage/
#   scripts/stage-deploy.sh                ... then docker build (image artificers-relay:local)
#   scripts/stage-deploy.sh --smoke        ... then docker run it and check it end to end:
#                                          /healthz, page + wasm content types and brotli, two
#                                          WsNative clients play a match through the container,
#                                          image size and idle RSS/CPU
#
# deploy/stage/relay   static musl relay (stripped)
# deploy/stage/dist/   trunk --release --cargo-profile web, with .br siblings (brotli -q 11)
#
# Env: CI_JOBS (cargo jobs, default 4), SMOKE_PORT (host port, default 18480),
#      STAGE_REUSE_WEB=1 (keep an existing $tgt/web-release instead of rebuilding it),
#      CARGO_TARGET_DIR (build outside the checkout, e.g. ~/.cache/artificers-target/deploy).
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${IN_NIX_SHELL:-} ]] || ! command -v trunk >/dev/null; then
  exec nix develop --command "$0" "$@"
fi

mode=${1:-build}
case $mode in --stage-only|build|--smoke) ;; *) sed -n '2,17p' "$0"; exit 2 ;; esac
jobs=${CI_JOBS:-4}
image=artificers-relay:local
stage=deploy/stage
tgt=${CARGO_TARGET_DIR:-target}
web=$tgt/web-release
musl=x86_64-unknown-linux-musl
echo "stage: $(rustc --version); jobs=$jobs; 1-min load=$(cut -d' ' -f1 /proc/loadavg)"

# --- static relay ------------------------------------------------------------------------------
nice -n 10 cargo build --release -j "$jobs" --target "$musl" -p relay
relay=$tgt/$musl/release/relay
if ! file "$relay" | grep -q 'static'; then
  echo "stage: $relay is not statically linked: $(file "$relay")" >&2; exit 1
fi

# --- release web build + brotli ----------------------------------------------------------------
if [[ -z ${STAGE_REUSE_WEB:-} || ! -f $web/index.html ]]; then
  remap_flags="--remap-path-prefix=$HOME=~ --remap-path-prefix=$PWD=."
  CARGO_BUILD_JOBS=$jobs TRUNK_SKIP_VERSION_CHECK=true \
    RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$remap_flags" \
    nice -n 10 trunk build --release --cargo-profile web --dist "$web"
fi
find "$web" -type f -name '*.br' -delete
find "$web" -type f \( -name '*.wasm' -o -name '*.js' -o -name '*.html' -o -name '*.css' \
  -o -name '*.json' -o -name '*.svg' -o -name '*.ron' -o -name '*.txt' \) -print0 \
  | xargs -0 -r brotli -q 11 -k -f

rm -rf "$stage"
mkdir -p "$stage"
strip -o "$stage/relay" "$relay"
cp -r "$web" "$stage/dist"
# Distroless runs as nonroot: ensure every staged asset (feedback, music, sprites) is world-readable.
chmod -R a+rX "$stage/dist"
echo "stage: relay $(du -h "$stage/relay" | cut -f1) ($(file -b "$stage/relay" | cut -d, -f1-2,4))"
for w in "$stage"/dist/*.wasm; do
  echo "stage: $(basename "$w") $(du -h "$w" | cut -f1), brotli $(du -h "$w.br" | cut -f1)"
  scripts/check-wasm-size.sh "$w"
done
echo "stage: $(du -sh "$stage" | cut -f1) staged in $stage"
[[ $mode == --stage-only ]] && exit 0

# --- image -------------------------------------------------------------------------------------
docker build -q -t "$image" -f deploy/Dockerfile deploy
echo "image: $image $(docker image ls "$image" --format "{{.Size}}") (compressed content $(docker image inspect -f "{{.Size}}" "$image" | numfmt --to=iec))"
[[ $mode == --smoke ]] || exit 0

# --- smoke: run it like a Fly Machine (256 MB, 1 shared CPU) -----------------------------------
port=${SMOKE_PORT:-18480}
name=artificers-smoke-$$
docker run -d --rm --name "$name" --memory 256m --cpus 1 -p "127.0.0.1:$port:8080" "$image" >/dev/null
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
base=http://127.0.0.1:$port
for _ in $(seq 100); do curl -sf -o /dev/null "$base/healthz" && break; sleep 0.1; done

fail() { echo "smoke: FAILED: $*" >&2; docker logs "$name" >&2 || true; exit 1; }
check() { # check <what> <want> <got>
  if [[ $3 == "$2" ]]; then echo "smoke: $1: $3"; else fail "$1: want '$2', got '$3'"; fi
}
head_of() { curl -s -o /dev/null -D - "$@" | tr -d '\r'; }
hdr() { grep -i "^$1:" | head -1 | cut -d' ' -f2-; }

check "GET /healthz" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$base/healthz")"
page=$(head_of -H 'Accept-Encoding: br' "$base/")
check "GET / status" 200 "$(head -1 <<<"$page" | cut -d' ' -f2)"
check "GET / content-type" "text/html; charset=utf-8" "$(hdr content-type <<<"$page")"
wasm=$(basename "$(ls "$stage"/dist/*.wasm | head -1)")
w=$(head_of -H 'Accept-Encoding: gzip, br' "$base/$wasm")
check "GET /$wasm content-type" application/wasm "$(hdr content-type <<<"$w")"
check "GET /$wasm content-encoding" br "$(hdr content-encoding <<<"$w")"
check "GET /$wasm cache-control" "public, max-age=31536000, immutable" "$(hdr cache-control <<<"$w")"
check "GET /$wasm bytes (br)" "$(stat -c %s "$stage/dist/$wasm.br")" \
  "$(curl -s -H 'Accept-Encoding: br' "$base/$wasm" | wc -c)"
check "GET /$wasm bytes (identity)" "$(stat -c %s "$stage/dist/$wasm")" \
  "$(curl -s "$base/$wasm" | wc -c)"
js=$(basename "$(ls "$stage"/dist/*.js | head -1)")
j=$(head_of "$base/$js")
check "GET /$js content-type" "text/javascript; charset=utf-8" "$(hdr content-type <<<"$j")"
check "GET /$js cache-control" "public, max-age=31536000, immutable" "$(hdr cache-control <<<"$j")"
fav=$(head_of "$base/favicon.ico")
check "GET /favicon.ico status" 200 "$(head -1 <<<"$fav" | cut -d' ' -f2)"
check "GET /favicon.ico content-type" "image/x-icon" "$(hdr content-type <<<"$fav")"
if [[ -f "$stage/dist/music/manifest.json" ]]; then
  mm=$(head_of -H 'Accept-Encoding: br' "$base/music/manifest.json")
  check "GET /music/manifest.json status" 200 "$(head -1 <<<"$mm" | cut -d' ' -f2)"
  check "GET /music/manifest.json content-type" "application/json" "$(hdr content-type <<<"$mm")"
  check "GET /music/manifest.json cache-control" "public, max-age=300" "$(hdr cache-control <<<"$mm")"
  for song in "$stage"/dist/music/*.m4a "$stage"/dist/music/*.opus; do
    track=${song##*/}
    case "$track" in
      *.m4a) type=audio/mp4 ;;
      *.opus) type=audio/ogg ;;
    esac
    mt=$(head_of "$base/music/$track")
    check "GET /music/$track status" 200 "$(head -1 <<<"$mt" | cut -d' ' -f2)"
    check "GET /music/$track content-type" "$type" "$(hdr content-type <<<"$mt")"
    check "GET /music/$track cache-control" "public, max-age=31536000, immutable" "$(hdr cache-control <<<"$mt")"
  done
fi

fb=$(head_of "$base/feedback/index.html")
check "feedback page" 200 "$(head -1 <<<"$fb" | cut -d' ' -f2)"
check "feedback frame policy" "frame-ancestors 'self'" "$(hdr content-security-policy <<<"$fb")"
check "feedback root alias" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$base/feedback")"
check "feedback slash alias" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$base/feedback/")"
check "feedback inbox has no public read method" 405 "$(curl -s -o /dev/null -w '%{http_code}' "$base/api/feedback")"
check "cross-site feedback refused" 403 "$(curl -s -o /dev/null -w '%{http_code}' -H 'Origin: https://example.invalid' -H 'X-Artificers-Feedback: 1' -H 'Content-Type: application/json' -d '{}' "$base/api/feedback")"

echo "smoke: two WsNative clients (FakeSim) play a match through the container"
RELAY_EXTERNAL=127.0.0.1:$port nice -n 10 cargo nextest run -j "$jobs" -p relay \
  --run-ignored only --no-capture external_relay_two_players_converge 2>&1 \
  | grep -E 'external relay|PASS|FAIL|Summary|panicked'

echo "smoke: idle footprint (container idle 20 s after the match)"
sleep 20
for i in 1 2 3; do
  docker stats --no-stream --format 'smoke: idle sample {{.MemUsage}} mem, {{.CPUPerc}} cpu, {{.PIDs}} pids' "$name"
  sleep 2
done
echo "smoke: image $(docker image ls "$image" --format "{{.Size}}") (compressed $(docker image inspect -f "{{.Size}}" "$image" | numfmt --to=iec))," \
  "relay $(du -h "$stage/relay" | cut -f1), dist $(du -sh "$stage/dist" | cut -f1)"
echo "smoke: ok"
