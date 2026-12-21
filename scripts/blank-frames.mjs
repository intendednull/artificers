// A black or stale frame lasts one refresh, so a screenshot misses it. This samples the game
// canvas after every rendered frame and judges the whole run afterwards (`--live-pick`).
import assert from 'node:assert/strict';

// Samples a grid over the middle of the picture, clear of the HUD's edges, with the tick and
// the camera view the bridge reports.
const COLS = 40, ROWS = 22, X = 6, Y = 5, W = 28, H = 11;

/** Page script (before navigation): records `window.__frames`. */
export const samplerSource = `(() => {
  const raf = window.requestAnimationFrame.bind(window);
  const c = document.createElement('canvas');
  c.width = ${COLS}; c.height = ${ROWS};
  const g = c.getContext('2d', {willReadFrequently: true});
  window.__frames = [];
  window.requestAnimationFrame = (cb) => raf((t) => {
    cb(t);
    try {
      const src = document.getElementById('artificers');
      if (!src?.width || !window.__artificers_game) return;
      const st = window.__artificers_game.state();
      if (!(st?.tick >= 0) || !st.respawn?.view) return;
      g.drawImage(src, 0, 0, ${COLS}, ${ROWS});
      const d = g.getImageData(${X}, ${Y}, ${W}, ${H}).data;
      const px = [];
      for (let i = 0; i < d.length; i += 4) px.push(Math.round((d[i] + d[i + 1] + d[i + 2]) / 3));
      const f = {t, tick: st.tick, ppc: st.respawn.view.ppc, size: st.respawn.view.size.map(Math.round).join('x'), px};
      // Other callbacks of the same refresh see the picture before this frame's.
      const all = window.__frames;
      if (all.at(-1)?.t === t) all[all.length - 1] = f; else all.push(f);
    } catch (e) { window.__framesError = String(e); }
  });
})()`;

const mean = (px) => px.reduce((a, b) => a + b, 0) / px.length;
const apart = (a, b) => mean(a.px.map((v, i) => Math.abs(v - b.px[i])));

/**
 * Frames that went dark between two brighter ones, and frames that changed zoom or size but
 * still look much more like the picture before the change than the one after (the camera glides
 * on for a while, so the next frame is never quite the same).
 */
export function judgeFrames(frames) {
  const lum = frames.map((f) => mean(f.px));
  const dark = [], stale = [];
  let changes = 0;
  // The bridge copies the view before the camera moves: a frame's own view is in the next one.
  const view = (i) => `${frames[i + 1].ppc} ${frames[i + 1].size}`;
  for (let i = 1; i + 2 < frames.length; i++) {
    const [a, f, b] = [frames[i - 1], frames[i], frames[i + 1]];
    const at = {frame: i, tick: f.tick, view: [view(i - 1), view(i)], lum: [lum[i - 1], lum[i], lum[i + 1]].map((x) => +x.toFixed(1))};
    const isDark = lum[i] < 0.5 * Math.min(lum[i - 1], lum[i + 1]);
    if (isDark) dark.push(at);
    if (view(i) !== view(i - 1)) {
      changes++;
      const settled = view(i + 1) === view(i);
      const [before, after] = [apart(f, a), apart(f, b)];
      if (settled && !isDark && before < 0.5 * after) stale.push({...at, before: +before.toFixed(1), after: +after.toFixed(1)});
    }
  }
  return {frames: frames.length, changes, dark, stale};
}

export async function checkFrames(evaluate, log, dump) {
  const {error, frames} = JSON.parse(await evaluate('JSON.stringify({error: window.__framesError ?? null, frames: window.__frames})'));
  assert.equal(error, null, 'the frame sampler ran');
  if (dump) await dump(JSON.stringify(frames));
  const r = judgeFrames(frames);
  log(`${r.frames} rendered frames, ${r.changes} zoom or size changes: ${r.dark.length} dark, ${r.stale.length} stale`);
  for (const x of r.dark) log(`dark ${JSON.stringify(x)}`);
  for (const x of r.stale) log(`stale ${JSON.stringify(x)}`);
  assert(r.changes >= 6, `the walk changed zoom or size ${r.changes} times`);
  assert.equal(r.dark.length, 0, 'no frame of the match goes blank');
  assert.equal(r.stale.length, 0, 'a zoom or resize shows in the frame that makes it');
  return r;
}
