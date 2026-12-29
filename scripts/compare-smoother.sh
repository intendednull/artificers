#!/usr/bin/env bash
set -eu
failed=0
mkdir -p pictures
cp pages/page-before/rustc.txt pictures/rustc-before.txt || true
cp pages/page-after/rustc.txt pictures/rustc-after.txt || true
cp pages/page-before/size.txt pictures/size-before.txt || true
cp pages/page-after/size.txt pictures/size-after.txt || true

# Four alternating balanced rotations (AB, BA, AB, BA) on the same runner.
for pair in 1-before 1-after 2-after 2-before 3-before 3-after 4-after 4-before; do
    echo "=== $pair ==="
    node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 105 --out "pictures/$pair" --dist "pages/page-${pair#*-}" || failed=1
done

# Dedicated untimed exact-frame picture pass (frames 60, 180, 300) for before vs after visual parity.
for side in before after; do
    echo "=== visual-$side ==="
    node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 120 --shots 60,180,300 --out "pictures/visual-$side" --dist "pages/page-$side" || failed=1
done

node -e '
const fs = require("node:fs");
const crypto = require("node:crypto");
const pairs = ["1-before","1-after","2-after","2-before","3-before","3-after","4-after","4-before"];
const by = { before: [], after: [] };
let firstMarkers = null;
let markersMatch = true;
for (const p of pairs) {
  const side = p.split("-")[1];
  const j = JSON.parse(fs.readFileSync(`pictures/${p}/match-1.json`, "utf8"));
  by[side].push({ pair: p, p50: j.p50, p95: j.p95, p99: j.p99, mean: j.mean, worst: j.worst, frames: j.frames, tick: j.tick, cast: j.cast, buf_kb: j.buffer_kb_frame, tex_kb: j.texture_kb_frame });
  const m = JSON.stringify(j.at);
  if (firstMarkers === null) firstMarkers = m;
  else if (firstMarkers !== m) markersMatch = false;
}
const med = (arr) => { const s = [...arr].sort((a,b) => a-b); const n = s.length; return n % 2 ? s[(n-1)/2] : +((s[n/2-1]+s[n/2])/2).toFixed(2); };
const spread = (arr) => `${Math.min(...arr).toFixed(1)}..${Math.max(...arr).toFixed(1)}`;
const summary = { markersMatch, before: {}, after: {}, visualShaMatch: {} };
for (const side of ["before", "after"]) {
  const rows = by[side];
  summary[side] = {
    rotations: rows,
    p50_median: med(rows.map(r => r.p50)),
    p50_spread: spread(rows.map(r => r.p50)),
    p99_median: med(rows.map(r => r.p99)),
    p99_spread: spread(rows.map(r => r.p99)),
    mean_median: med(rows.map(r => r.mean)),
    mean_spread: spread(rows.map(r => r.mean)),
  };
}
const sha = (f) => crypto.createHash("sha256").update(fs.readFileSync(f)).digest("hex");
for (const f of ["frame-60.png", "frame-180.png", "frame-300.png"]) {
  const a = sha(`pictures/visual-before/${f}`);
  const b = sha(`pictures/visual-after/${f}`);
  summary.visualShaMatch[f] = { same: a === b, before: a.slice(0, 16), after: b.slice(0, 16) };
}
fs.writeFileSync("pictures/report.json", JSON.stringify(summary, null, 2));
console.log(JSON.stringify(summary, null, 2));
' || failed=1
exit "$failed"
