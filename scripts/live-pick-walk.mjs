// Live Trial pick-anywhere respawn on a Large map (lives-spec.md §6; `ui-walk.mjs --live-pick`,
// with --mobile for a phone tap). Real services: the idle player is knocked out by three
// reactive bots on Sunken Orchard (1024×576). While its pick window is open the camera fits the
// whole arena, so the player can drop in on the far side of the map with one click or tap.
// Dropping in returns the camera to the Artificer.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {cellToScreen} from './live-pick.mjs';

const MAP = 'Sunken Orchard';

export async function walkLivePick({ui, send, evaluate, runStep, click, tap, mobile, W, H, shotDir, log}) {
  const game = () => evaluate('window.__artificers_game.state()');
  const shot = async (name) => {
    if (!shotDir) return;
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, `${name}-${W}x${H}.png`), Buffer.from(data, 'base64'));
  };
  const banner = async () => (await ui('snapshot')).nodes['hud.banner.turn']?.value ?? '';
  // `ms` is model time: the walker owns the clock, so a slow renderer cannot time out early.
  const until = async (pred, what, ms) => {
    for (let waited = 0; ; waited += 50) {
      const st = await game();
      const b = await banner();
      if (pred(st, b)) return {st, b};
      assert(waited < ms, `${what}: timed out after ${ms} ms of game time (banner ${JSON.stringify(b)})`);
      await ui('cmd', {advance: 50});
    }
  };

  for (const step of [
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
    {do: 'select', id: 'select.lobby.map', option: MAP},
    {do: 'select', id: 'select.lobby.play_style', option: 'Live Trial'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.add_bot'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.add_bot'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.add_bot'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.toggle_ready'},
    {do: 'click', id: 'btn.lobby.start_match'},
    {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
    {wait: {until: {node: 'hud.banner.turn', value: 'Live Trial'}, timeout_ms: 5000}},
  ]) await runStep(step);

  const start = await game();
  const [mw, mh] = start.respawn.map;
  assert.deepEqual([mw, mh], [1024, 576], `${MAP} is a Large map`);
  // Zoom in first (mouse wheel), so the arena no longer fits: only the pick view brings the
  // far side on screen. A phone at 800×360 cannot fit a Large map at one pixel per cell even
  // unzoomed.
  const fits = (v) => mw * v.ppc <= v.size[0] + 1 && mh * v.ppc <= v.size[1] + 1;
  if (!mobile) {
    for (let i = 0; i < 5; i++) {
      await send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: W / 2, y: H / 2, deltaX: 0, deltaY: -100});
      await ui('cmd', {advance: 50});
    }
  }
  const zoomed = (await game()).respawn.view;
  assert(zoomed && !fits(zoomed), `the arena does not fit before the knockout: ${JSON.stringify(zoomed)}`);
  log(`before the knockout: ${zoomed.ppc.toFixed(2)} px per cell`);

  // Knock the player out fast: the Ultimate, clicked at its own feet (a headless probe puts it
  // down in about 5 s), rather than waiting minutes for a bot.
  await runStep({do: 'click', id: 'btn.hud.spell.6'});
  for (let waited = 0; (await banner()) !== 'Knocked out'; waited += 100) {
    assert(waited < 30_000, 'the player knocked itself out within 30 s of game time');
    const r = (await game()).respawn;
    if (r.alive && r.me && r.view) {
      const pt = cellToScreen(r.view, r.map, [r.me[0], r.me[1] + 6]);
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
        await send('Input.dispatchMouseEvent', {type, x: pt.x, y: pt.y, button: type === 'mouseMoved' ? 'none' : 'left',
          buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1});
      }
    }
    await ui('cmd', {advance: 100});
  }
  // Knocked out: the 2 s beat, then the window opens with the whole arena in view.
  const down = await until((st, b) => b === 'Knocked out', 'the knockout', 1_000);
  const outAt = down.st.respawn.me;
  log(`knocked out at tick ${down.st.tick}, centre ${JSON.stringify(outAt)}`);
  await until((st, b) => b.startsWith('Choose respawn') && st.respawn.open, 'the pick window', 4_000);
  // The camera fits the arena within a few frames of the window opening.
  const open = await until((st) => st.respawn.open && fits(st.respawn.view), 'the whole arena in view while picking', 1_000);
  const {center, ppc, size} = open.st.respawn.view;
  log(`picking: ${ppc.toFixed(3)} px per cell, the whole ${mw}×${mh} arena in the ${size[0]}×${size[1]} view`);

  // The far side: of the sim's valid candidate spots, the one farthest across the map from
  // where the Artificer went down (a player would aim at open ground the same way; the ghost
  // turns red over trees and walls).
  // A tap or click on a HUD widget (cards, buttons, dock) goes to that widget, so the spot must
  // show on open arena.
  const snap = await ui('snapshot');
  const cover = (pt) => Object.entries(snap.nodes).find(([id, n]) => id !== 'canvas.hud.world' && !id.startsWith('screen.') && n.bounds &&
    n.bounds.w > 0 && n.bounds.w < size[0] && n.bounds.h < size[1] && pt.x >= n.bounds.x - 8 &&
    pt.x <= n.bounds.x + n.bounds.w + 8 && pt.y >= n.bounds.y - 8 && pt.y <= n.bounds.y + n.bounds.h + 8)?.[0];
  for (const c of open.st.respawn.spots) {
    const pt = cellToScreen(open.st.respawn.view, [mw, mh], c);
    log(`spot ${JSON.stringify(c)} at (${pt.x.toFixed(0)}, ${pt.y.toFixed(0)}): ${cover(pt) ?? 'open'}`);
  }
  const spots = open.st.respawn.spots.filter((c) => !cover(cellToScreen(open.st.respawn.view, [mw, mh], c)));
  assert(spots.length > 0, `the sim offers candidate spots on open arena (${open.st.respawn.spots.length} in all)`);
  const [tx, ty] = spots.reduce((a, b) => (Math.abs(b[0] - outAt[0]) > Math.abs(a[0] - outAt[0]) ? b : a));
  const scr = cellToScreen(open.st.respawn.view, [mw, mh], [tx, ty]);
  log(`picking cell (${tx}, ${ty}) at screen (${scr.x.toFixed(0)}, ${scr.y.toFixed(0)})`);
  if (!mobile) {
    await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: scr.x, y: scr.y});
    await ui('cmd', {advance: 50});
  }
  await shot('live-pick-window');
  const castsBefore = (await game()).cast_seq ?? 0; // after the self-knockout casts
  // A phone tap holds the finger down for a frame, as a real tap does.
  await (mobile ? tap(scr) : click(scr));
  const placed = await until((st) => st.respawn.alive, 'the drop-in', 1_000).catch(async (e) => {
    const st = await game();
    log(`no drop-in: picks sent ${JSON.stringify(st.respawn.sent)}, window open ${st.respawn.open}`);
    throw e;
  });
  log(`picks sent: ${JSON.stringify(placed.st.respawn.sent)}`);
  assert(!(await banner()).startsWith('Choose respawn'), 'the window closed');
  const at = placed.st.respawn.me;
  log(`dropped in at centre ${JSON.stringify(at)} (picked feet ${tx}, ${ty}), banner ${JSON.stringify(placed.b)}`);
  assert(Math.abs(at[0] - tx) <= 16 && Math.abs(at[1] - (ty - 6)) <= 16,
    `placed at the far-side pick: ${JSON.stringify(at)} vs (${tx}, ${ty})`);
  assert(Math.abs(at[0] - outAt[0]) >= mw / 3, 'the pick is on the far side from the knockout');
  assert.equal(placed.b, 'Shielded', 'the selection click cast nothing: the spawn shield is up');
  assert.equal((await game()).cast_seq ?? 0, castsBefore, 'no cast on the selection click');

  // The camera returns to the Artificer at the player's own zoom.
  await ui('cmd', {advance: 500});
  const after = (await game()).respawn.view;
  assert(Math.abs(after.ppc - zoomed.ppc) < 0.01, `back to the player's zoom: ${after.ppc} vs ${zoomed.ppc}`);
  const wx = at[0] - mw / 2;
  assert(Math.abs(after.center[0] - wx) < size[0] / after.ppc / 2, 'the Artificer is back in view');
  await shot('live-pick-dropped');
  return {tick: placed.st.tick, at, picked: [tx, ty]};
}
