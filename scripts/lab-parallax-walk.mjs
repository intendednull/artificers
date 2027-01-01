// Frame-by-frame rendered Lab parallax cross-check (`ui-walk.mjs --lab-parallax`).
// Walks the guest in both directions with reversals to the largest offsets (-5..+5) at 1280x720,
// 844x390, and 800x360 with safe-area insets. Compares rendered WebGL frames against the idle
// frame (excluding animated stations, the moving player, and UI controls) to verify:
//   1. The moving sky covers all window openings with no bare clip seams.
//   2. The moving sky stays strictly inside the Lab (never spills into phone letterbox margins).
//   3. Stationary wall/sill edges stay aligned with the idle frame.
//   4. The observed center-window sky horizontal shift matches `offset * ppc` within <1.2 screen px
//      so a deliberate 2-pixel layer shift fails the walk.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

/** Page script installed before navigation: captures full-resolution canvas pixels after rAF. */
export const parallaxSamplerSource = `(() => {
  const LAB_W = 512, LAB_H = 288, SPAWN_X = 232;
  // Animated station bounding boxes in Lab cells (from crates/client/src/hub/art/stations.rs),
  // padded by 3 cells for glow/nearest-station highlight tint.
  const STATIONS = [
    [33, 165, 95, 239],    // customize (x=64, 56x68)
    [105, 175, 175, 239],  // crafting  (x=140, 64x58)
    [207, 147, 305, 239],  // simulator (x=256, 92x86)
    [337, 167, 407, 239],  // worlds    (x=372, 64x66)
  ];
  const DOORWAY = [445, 160, 512, 239];
  const TITLE_WORDMARK = [0, 0, 155, 72];
  // Preserve WebGL drawing buffer so full-res rAF readbacks never sample a cleared backbuffer.
  const origGetContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function(type, attrs) {
    if (type === 'webgl2' || type === 'webgl') {
      return origGetContext.call(this, type, { ...(attrs || {}), preserveDrawingBuffer: true });
    }
    return origGetContext.call(this, type, attrs);
  };
  const raf = window.requestAnimationFrame.bind(window);
  const off = document.createElement('canvas');
  const ctx = off.getContext('2d', { willReadFrequently: true });

  const state = {
    armed: false,
    safeArea: { top: 0, right: 0, bottom: 0, left: 0 },
    dragRect: null,
    idle: null,
    idlePos: null,
    idleBg: null,
    frames: [],
    error: null,
  };
  window.__labParallax = state;

  function expectedOffset(x) {
    return Math.max(-5, Math.min(5, Math.round((SPAWN_X - x) * 0.025)));
  }

  function uiRects(w, h, v) {
    const rects = [];
    try {
      const snap = window.__artificers_ui?.snapshot?.();
      if (snap?.nodes) {
        for (const [id, n] of Object.entries(snap.nodes)) {
          if (id.startsWith('station.hub.') || id.startsWith('screen.') || id === 'canvas.hud.world') continue;
          const b = n?.bounds;
          if (!b || b.w <= 0 || b.h <= 0 || (b.w >= w * 0.5 && b.h >= h * 0.5)) continue;
          rects.push([b.x - 4, b.y - 4, b.x + b.w + 4, b.y + b.h + 4]);
        }
      }
      const prompt = v?.station_prompt?.[1];
      if (prompt && prompt.w > 0 && prompt.h > 0) {
        rects.push([prompt.x - 4, prompt.y - 4, prompt.x + prompt.w + 4, prompt.y + prompt.h + 4]);
      }
      if (v?.layout === 'compact_touch') {
        const sa = state.safeArea || { top: 0, right: 0, bottom: 0, left: 0 };
        const rx = Math.max(sa.left + 64, Math.min(w - sa.right - 64, sa.left + 64));
        const ry = Math.max(sa.top + 64, Math.min(h - sa.bottom - 64, h - sa.bottom - 62));
        rects.push([rx - 72, ry - 72, rx + 72, ry + 72]);
      }
      if (state.dragRect) rects.push(state.dragRect);
    } catch {}
    return rects;
  }

  function inAny(x, y, rects) {
    for (const r of rects) if (x >= r[0] && x < r[2] && y >= r[1] && y < r[3]) return true;
    return false;
  }

  // Moon bright-pixel horizontal centroid in Lab cells at offset=0 (verified against sky.rs &
  // 1280x720 idle capture: 248.70 cells). Tracking absolute moon centroid catches both static
  // layer shifts (including on 1280x720 with no letterbox) and dynamic parallax drift.
  const IDLE_MOON_CX = 248.70;

  function measureMoonCxLab(curData, w, labLeft, labTop, ppc, uis) {
    // Pure open-sky patch around the crescent moon in the center arch: Lab x in [224..290],
    // y in [52..106] (clear of stationary arch stone, tree leaves, lanterns, and station prompts).
    const x0 = Math.round(labLeft + 224 * ppc);
    const x1 = Math.round(labLeft + 290 * ppc);
    const y0 = Math.round(labTop + 52 * ppc);
    const y1 = Math.round(labTop + 106 * ppc);
    let sx = 0, count = 0;
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        if (inAny(x, y, uis)) continue;
        const i = (y * w + x) * 4;
        if (curData[i] > 210 && curData[i + 1] > 190) {
          sx += (x - labLeft) / ppc;
          count++;
        }
      }
    }
    return { moonCxLab: count >= 20 ? +(sx / count).toFixed(2) : null, moonPx: count };
  }

  window.requestAnimationFrame = (cb) => raf((t) => {
    cb(t);
    if (!state.armed) return;
    try {
      const src = document.getElementById('artificers');
      const v = window.__artificers_ui?.view?.();
      if (!src?.width || !src?.height || !v?.hub?.active || !v.hub.lab_loaded || !v.hub.player_pos) return;
      const w = src.width, h = src.height;
      if (off.width !== w || off.height !== h) { off.width = w; off.height = h; }
      ctx.drawImage(src, 0, 0, w, h);
      const data = ctx.getImageData(0, 0, w, h).data;
      // Ignore any rAF tick before WebGL has painted its first opaque frame.
      if (data[(Math.floor(h * 0.5) * w + Math.floor(w * 0.5)) * 4 + 3] < 250) return;
      const pos = v.hub.player_pos;
      const ppc = Math.min(w / LAB_W, h / LAB_H);
      const labLeft = (w - LAB_W * ppc) * 0.5;
      const labRight = labLeft + LAB_W * ppc;
      const labTop = (h - LAB_H * ppc) * 0.5;
      const uis = uiRects(w, h, v);

      if (!state.idle) {
        state.idle = new Uint8ClampedArray(data);
        state.idlePos = pos;
        // Sample bare letterbox clear colour from the bottom-right margin corner when present.
        const br = ((h - 1) * w + (w - 1)) * 4;
        state.idleBg = labLeft >= 4 ? [data[br], data[br + 1], data[br + 2]] : null;
      }

      const prev = state.frames.at(-1);
      // Skip duplicate rAF passes where player position has not changed (except overwriting
      // an earlier callback from the same rAF timestamp t).
      if (prev && prev.t !== t && prev.pos[0] === pos[0] && prev.pos[1] === pos[1] && state.frames.length > 1) return;

      const idle = state.idle;
      const bg = state.idleBg;
      const p0x = state.idlePos[0], p1x = pos[0];
      const excludeLab = [
        ...STATIONS,
        DOORWAY,
        TITLE_WORDMARK,
        [p0x - 28, 170, p0x + 28, 246],
        [p1x - 28, 170, p1x + 28, 246],
      ];

      let marginChanged = 0, edgeChanged = 0, windowChanged = 0, windowBgHits = 0;
      const diffPx = (i) =>
        Math.abs(data[i] - idle[i]) + Math.abs(data[i + 1] - idle[i + 1]) + Math.abs(data[i + 2] - idle[i + 2]);
      const diffBg = (i) =>
        Math.abs(data[i] - bg[0]) + Math.abs(data[i + 1] - bg[1]) + Math.abs(data[i + 2] - bg[2]);

      // 1. Check letterbox margins outside the Lab (moving layer must stay inside the Lab).
      // Check both against the idle frame AND against bare clear colour bg so even a static
      // protrusion already present on frame 0 is caught. Skip top-left wordmark area on the
      // left margin; any sky spill spans the full Lab height [0..h).
      if (labLeft >= 4 && bg) {
        const leftEnd = Math.floor(labLeft) - 1;
        const rightStart = Math.ceil(labRight) + 1;
        const wordmarkBottom = Math.ceil(h * 0.28);
        for (let y = 0; y < h; y += 2) {
          if (y >= wordmarkBottom) {
            for (let x = 0; x < leftEnd; x += 2) {
              if (inAny(x, y, uis)) continue;
              const i = (y * w + x) * 4;
              if (diffPx(i) > 24 || diffBg(i) > 24) marginChanged++;
            }
          }
          for (let x = rightStart; x < w; x += 2) {
            if (inAny(x, y, uis)) continue;
            const i = (y * w + x) * 4;
            if (diffPx(i) > 24 || diffBg(i) > 24) marginChanged++;
          }
        }
      }

      // 2. Check stationary masonry edges (outer walls and lower foundation stone, clear of
      // the fading title wordmark; >36 RGB sum tolerates subtle post-process lantern breathing
      // while catching any geometric edge shift).
      const edgeStrips = [
        [4, 74, 14, 140],    // west wall masonry (below title wordmark)
        [498, 20, 508, 140], // east wall masonry
        [20, 258, 492, 284], // lower foundation stone
      ];
      for (const [lx0, ly0, lx1, ly1] of edgeStrips) {
        const sx0 = Math.ceil(labLeft + lx0 * ppc);
        const sx1 = Math.floor(labLeft + lx1 * ppc);
        const sy0 = Math.ceil(labTop + ly0 * ppc);
        const sy1 = Math.floor(labTop + ly1 * ppc);
        for (let y = sy0; y < sy1; y += 2) {
          for (let x = sx0; x < sx1; x += 2) {
            if (inAny(x, y, uis)) continue;
            const lx = (x - labLeft) / ppc, ly = (y - labTop) / ppc;
            if (inAny(lx, ly, excludeLab)) continue;
            if (diffPx((y * w + x) * 4) > 36) edgeChanged++;
          }
        }
      }

      // 3. Check open sky inside all three window arches (left, center, right).
      const winBoxes = [
        [48, 66, 102, 130],   // left arch sky
        [182, 52, 330, 130],  // center arch sky
        [410, 66, 464, 130],  // right arch sky
      ];
      for (const [lx0, ly0, lx1, ly1] of winBoxes) {
        const sx0 = Math.ceil(labLeft + lx0 * ppc);
        const sx1 = Math.floor(labLeft + lx1 * ppc);
        const sy0 = Math.ceil(labTop + ly0 * ppc);
        const sy1 = Math.floor(labTop + ly1 * ppc);
        for (let y = sy0; y < sy1; y += 2) {
          for (let x = sx0; x < sx1; x += 2) {
            if (inAny(x, y, uis)) continue;
            const i = (y * w + x) * 4;
            if (diffPx(i) > 10) windowChanged++;
            if (bg && diffBg(i) <= 4) windowBgHits++;
          }
        }
      }

      const offset = expectedOffset(pos[0]);
      const { moonCxLab, moonPx } = measureMoonCxLab(data, w, labLeft, labTop, ppc, uis);
      const entry = {
        t, pos, offset, ppc, w, h,
        marginChanged, edgeChanged, windowChanged, windowBgHits,
        moonCxLab, expectedMoonCxLab: +(IDLE_MOON_CX + offset).toFixed(2), moonPx,
      };
      if (prev && prev.t === t) state.frames[state.frames.length - 1] = entry;
      else state.frames.push(entry);
    } catch (e) {
      state.error = String(e);
    }
  });
})()`;

export async function walkLabParallax({
  ui, send, evaluate, keyEvent, touchDispatch, nextFinger, synced, sleep,
  mobile, W, H, safeArea, shotDir, log,
}) {
  const view = () => ui('view');
  const ready = (v) => v?.synced && v.hub?.active && v.hub.lab_loaded && v.hub.player_pos;
  async function until(fn, why, timeout = 15000) {
    const start = Date.now();
    for (;;) {
      const v = await view();
      if (ready(v) && fn(v.hub)) return v;
      if (Date.now() - start > timeout) {
        throw Error(`Timed out waiting for ${why}: pos=${JSON.stringify(v?.hub?.player_pos)}`);
      }
      await sleep(24);
    }
  }
  const tag = `${W}x${H}${safeArea?.left ? '-insets' : ''}`;
  const snapShot = async (name) => {
    if (!shotDir) return;
    await mkdir(shotDir, { recursive: true });
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(shotDir, `parallax-${tag}-${name}.png`), Buffer.from(data, 'base64'));
  };

  await until((h) => !h.dummy_alive, 'quiet Lab on boot');
  // Wait a couple frames for initial sky/sluice render to settle, then arm the rAF sampler.
  await synced();
  await synced();
  await evaluate(`window.__labParallax.safeArea = ${JSON.stringify(safeArea)}`);
  await evaluate('window.__labParallax.armed = true');
  await synced();
  await synced();
  await snapShot('01-idle');

  // Move using keyboard on desktop or the floating left-thumb joystick on mobile (left 40% of
  // usable width, clear of the top HUD and safe-area insets, matching scripts/hub-e2e.mjs).
  const usableW = W - safeArea.left - safeArea.right;
  const usableH = H - safeArea.top - safeArea.bottom;
  const stickX = Math.round(safeArea.left + usableW * 0.18);
  const stickY = Math.round(safeArea.top + usableH * 0.52);
  async function walkUntil(dir, pred, why) {
    if (!mobile) {
      const code = dir < 0 ? 'KeyA' : 'KeyD';
      await keyEvent('keyDown', code);
      try {
        await until(pred, why);
      } finally {
        await keyEvent('keyUp', code);
      }
    } else {
      const id = nextFinger();
      const from = { id, x: stickX, y: stickY };
      const to = { id, x: stickX + dir * 48, y: stickY };
      await evaluate(`window.__labParallax.dragRect = ${JSON.stringify([stickX - 72, stickY - 72, stickX + 72, stickY + 72])}`);
      await touchDispatch('touchStart', [from]);
      try {
        await synced();
        await touchDispatch('touchMove', [to]);
        await until(pred, why);
      } finally {
        await touchDispatch('touchEnd', [to]);
        await synced();
        await synced();
        await evaluate('window.__labParallax.dragRect = null');
      }
    }
    await synced();
    await synced();
  }

  // 1. Walk left to max positive offset (+5).
  await walkUntil(-1, (h) => h.player_pos[0] <= 18, 'west wall (offset +5)');
  await snapShot('02-max-left');

  // 2. Reverse right across spawn to max negative offset (-5), stopping short of the doorway.
  await walkUntil(1, (h) => h.player_pos[0] >= 445, 'east side (offset -5)');
  await snapShot('03-max-right');

  // 3. Reverse left back to spawn (offset 0).
  await walkUntil(-1, (h) => h.player_pos[0] <= 238, 'return to spawn (offset 0)');
  await snapShot('04-reversed-idle');

  await evaluate('window.__labParallax.armed = false');
  const { error, frames } = JSON.parse(
    await evaluate('JSON.stringify({ error: window.__labParallax.error, frames: window.__labParallax.frames })')
  );
  assert.equal(error, null, `parallax sampler error: ${error}`);
  assert(frames.length >= 10, `expected >=10 sampled frames, got ${frames.length}`);

  const offsets = new Set(frames.map((f) => f.offset));
  const maxMargin = Math.max(...frames.map((f) => f.marginChanged));
  const maxEdge = Math.max(...frames.map((f) => f.edgeChanged));
  const maxBgHits = Math.max(...frames.map((f) => f.windowBgHits));
  const missingMoon = frames.filter((f) => f.moonCxLab === null).length;
  const maxShiftErrCells = Math.max(
    ...frames.map((f, idx) => {
      if (f.moonCxLab === null) return Infinity;
      // `present` uses the previous frame's feet, so allow matching either current or previous
      // sampled offset (1-frame lag), while staying strictly within 0.60 Lab cells (catches a
      // 2-pixel shift on all tested viewports).
      const prev = frames[Math.max(0, idx - 1)];
      const eCur = Math.abs(f.moonCxLab - f.expectedMoonCxLab);
      const ePrev = Math.abs(f.moonCxLab - prev.expectedMoonCxLab);
      return Math.min(eCur, ePrev);
    })
  );
  const movedAtExtremes = frames.filter((f) => Math.abs(f.offset) === 5 && f.windowChanged > 50).length;

  log(
    `${tag}: ${frames.length} frames, offsets=[${[...offsets].sort((a, b) => a - b).join(',')}], ` +
    `maxMarginChanged=${maxMargin}, maxEdgeChanged=${maxEdge}, maxWindowBgHits=${maxBgHits}, ` +
    `maxShiftErrCells=${maxShiftErrCells.toFixed(2)}, missingMoon=${missingMoon}, extremeFrames=${movedAtExtremes}`
  );

  assert(offsets.has(5) && offsets.has(-5) && offsets.has(0), `did not visit -5, 0, +5: ${[...offsets]}`);
  assert.equal(missingMoon, 0, `moon lost in ${missingMoon} frames`);
  assert.equal(maxMargin, 0, `moving sky spilled into letterbox margin (${maxMargin} changed px)`);
  assert.equal(maxEdge, 0, `stationary scene edges shifted (${maxEdge} changed px)`);
  assert.equal(maxBgHits, 0, `bare letterbox colour showed through window arch (${maxBgHits} px)`);
  assert(movedAtExtremes >= 2, `sky did not visibly shift at ±5 extremes`);
  assert(
    maxShiftErrCells <= 0.60,
    `center-window moon shift drifted ${maxShiftErrCells.toFixed(2)} Lab cells from expected offset`
  );
  return { tag, frames: frames.length, offsets: offsets.size, maxShiftErr: +maxShiftErrCells.toFixed(2) };
}
