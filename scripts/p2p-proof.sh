#!/usr/bin/env bash
# P2P fallback proof (tech §4.6): two headless Chromium pages on localhost exchange a WebRTC
# invite and answer code, join one RoomCore room hosted in the first page (P2pHost), and play a
# FakeSim lockstep match to the same hash trail. Builds the `net` example `p2p_proof` for
# wasm32 (never part of the client), runs wasm-bindgen, then scripts/p2p-proof.mjs.
#
#   scripts/p2p-proof.sh                 host candidates as plain IPs (CI)
#   scripts/p2p-proof.sh --mdns          Chrome's default mDNS-obfuscated host candidates
#   scripts/p2p-proof.sh --stun stun:stun.l.google.com:19302   public STUN (needs internet)
#
# Needs the full dev shell (wasm-bindgen, node, Chromium); re-enters it if necessary.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${IN_NIX_SHELL:-} ]] || ! command -v wasm-bindgen >/dev/null || [[ -z ${PLAYWRIGHT_BROWSERS_PATH:-} ]]; then
  exec nix develop --command "$0" "$@"
fi
tgt=${CARGO_TARGET_DIR:-target}
out=$tgt/p2p-proof
cargo build -q -p net --example p2p_proof --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir "$out" \
  "$tgt/wasm32-unknown-unknown/debug/examples/p2p_proof.wasm"
cat >"$out/index.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>p2p proof</title>
<script type="module">
  import init, * as p2p from './p2p_proof.js';
  await init();
  window.p2p = p2p;
  window.p2p_status = '{}';
  window.p2p_stop = () => clearInterval(window.p2p_timer);
  window.p2p_run = () => window.p2p_timer = setInterval(() => {
    try { window.p2p_status = p2p.frame(performance.now()); }
    catch (e) { window.p2p_status = JSON.stringify({ state: 'Error', note: String(e) }); }
  }, 16);
  // What the client does on pagehide: close every link so guests learn at once.
  addEventListener('pagehide', () => { try { p2p.host_shutdown(); } catch {} });
  window.p2p_ready = true;
</script>
HTML
exec node scripts/p2p-proof.mjs "$out" "$@"
