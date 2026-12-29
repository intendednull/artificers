#!/usr/bin/env bash
set -eu
failed=0
mkdir -p pictures
cp pages/page-before/rustc.txt pictures/rustc-before.txt || true
cp pages/page-after/rustc.txt pictures/rustc-after.txt || true
cp pages/page-before/size.txt pictures/size-before.txt || true
cp pages/page-after/size.txt pictures/size-after.txt || true

echo "=== pixel-by-pixel comparison (rain=0&grain=0) ==="
node scripts/compare-frames.mjs \
  --a pages/page-before --b pages/page-after \
  --out pictures/pixel-diff \
  --size 640x360 --seats 6 --map "Sunken Orchard" --seed 7 \
  --frames 60 --step 100 --shots 12,24,40,56 --fx "rain=0&grain=0" || failed=1

# Four alternating balanced rotations (AB, BA, AB, BA) on the same runner.
for pair in 1-before 1-after 2-after 2-before 3-before 3-after 4-after 4-before; do
    echo "=== $pair ==="
    node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 105 --out "pictures/$pair" --dist "pages/page-${pair#*-}" || failed=1
done

node -e '
const fs = require("node:fs");
const pairs = ["1-before","1-after","2-after","2-before","3-before","3-after","4-after","4-before"];
const by = { before: [], after: [] };
let firstMarkers = null;
let markersMatch = true;
for (const p of pairs) {
  const side = p.split("-")[1];
  const j = JSON.parse(fs.readFileSync(`pictures/${p}/match-1.json`, "utf8"));
  by[side].push({
    pair: p, p50: j.p50, p95: j.p95, p99: j.p99, mean: j.mean, worst: j.worst,
    frames: j.frames.length, tick: j.tick, cast: j.cast,
    buf_kb: j.buffer_kb_frame, tex_kb: j.texture_kb_frame,
    createBuffer_match: j.createBuffer_match, deleteBuffer_match: j.deleteBuffer_match,
    createBuffer_total: j.createBuffer_total,
    createTexture_match: j.createTexture_match, deleteTexture_match: j.deleteTexture_match,
  });
  const m = JSON.stringify(j.at);
  if (firstMarkers === null) firstMarkers = m;
  else if (firstMarkers !== m) markersMatch = false;
}
const med = (arr) => { const s = [...arr].sort((a,b) => a-b); const n = s.length; return n % 2 ? s[(n-1)/2] : +((s[n/2-1]+s[n/2])/2).toFixed(2); };
const spread = (arr) => `${Math.min(...arr).toFixed(1)}..${Math.max(...arr).toFixed(1)}`;
const summary = { markersMatch, before: {}, after: {} };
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
    buf_kb_median: med(rows.map(r => r.buf_kb)),
    tex_kb_median: med(rows.map(r => r.tex_kb)),
    createBuffer_match_median: med(rows.map(r => r.createBuffer_match)),
    deleteBuffer_match_median: med(rows.map(r => r.deleteBuffer_match)),
    createBuffer_total_median: med(rows.map(r => r.createBuffer_total)),
  };
}

// B2 exact texture breakdown from 1-after (identical to before).
const j1 = JSON.parse(fs.readFileSync("pictures/1-after/match-1.json", "utf8"));
const nf = j1.frames.length;
const cats = { cells: [0, 0], skyline: [0, 0], gas: [0, 0], others: [0, 0] };
const otherShapes = [];
for (const [shape, [calls, bytes]] of Object.entries(j1.up.texture ?? {})) {
  const m = shape.match(/^(\d+)x(\d+) fmt ([0-9a-f]+)$/);
  if (!m) { cats.others[0] += calls; cats.others[1] += bytes; otherShapes.push({ shape, calls, kb_f: +(bytes / nf / 1024).toFixed(3) }); continue; }
  const w = +m[1], h = +m[2], fmt = m[3];
  if (fmt === "8d99" && h === 1) { cats.skyline[0] += calls; cats.skyline[1] += bytes; }
  else if (fmt === "8d99" && h > 1) { cats.cells[0] += calls; cats.cells[1] += bytes; }
  else if (w === 64 && h === 36 && (fmt === "1908" || fmt === "8227")) { cats.gas[0] += calls; cats.gas[1] += bytes; }
  else { cats.others[0] += calls; cats.others[1] += bytes; otherShapes.push({ shape, calls, kb_f: +(bytes / nf / 1024).toFixed(3) }); }
}
summary.b2_textures = {
  frames: nf,
  total_kb_frame: +(j1.calls.texture[1] / nf / 1024).toFixed(2),
  createTexture_match: j1.createTexture_match,
  deleteTexture_match: j1.deleteTexture_match,
  categories: Object.fromEntries(Object.entries(cats).map(([k, [calls, bytes]]) => [k, { calls, kb_frame: +(bytes / nf / 1024).toFixed(2), pct: +((bytes * 100) / j1.calls.texture[1]).toFixed(2) }])),
  others_detail: otherShapes.sort((a, b) => b.kb_f - a.kb_f).slice(0, 15),
};
summary.pixel_diff = JSON.parse(fs.readFileSync("pictures/pixel-diff/summary.json", "utf8"));
fs.writeFileSync("pictures/report.json", JSON.stringify(summary, null, 2));
console.log(JSON.stringify(summary, null, 2));
' || failed=1
exit "$failed"
