// Live Trial pick-anywhere respawn on a Large map (lives-spec.md §6; `ui-walk.mjs --live-pick`,
// with --mobile for a phone tap). Real services: the idle player is knocked out by three
// reactive bots on Sunken Orchard (1024×576). While its pick window is open the camera fits the
// whole arena, so the player can drop in on the far side of the map with one click or tap.
// Dropping in returns the camera to the Artificer.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {checkFrames} from './blank-frames.mjs';
import {cellToScreen} from './live-pick.mjs';
import {checkPassCasts} from './walk-input.mjs';

const MAP = 'Sunken Orchard';
// Six times `ball element:Gunpowder on_impact ball explosive`, and a plain Ball. At the caster's own feet
// it takes about 170 health, of 120: the first cast ends the player, wherever they stand and whatever
// the bots do. (The ready-made books' big spells don't always, and then recharge for too long.)
const BOOK = 'Quick Exit';
const BOOK_CODE = 'arb2.020a517569636b2045786974' + '053a0041010a09003a004200'.repeat(6) + '013a0004';

export async function walkLivePick({ui, send, evaluate, runStep, click, tap, touchDispatch, synced, mobile, W, H, shotDir, log}) {
  // Two fingers `scale` times as far apart, a few pixels a frame.
  const pinch = async (scale) => {
    const at = (d) => [-1, 1].map((k, i) => ({x: W / 2 + k * d, y: H / 2, id: 900 + i}));
    await touchDispatch('touchStart', at(60));
    for (let i = 1; i <= 6; i++) { await touchDispatch('touchMove', at(60 * scale ** (i / 6))); await synced(); }
    await touchDispatch('touchEnd', []);
    await synced();
  };
  // Zoom, resize and rotate, then judge every frame the match rendered.
  const endWalk = async (r) => {
    for (const s of mobile ? [1.6, 1.6, 0.4] : []) await pinch(s);
    for (const [width, height] of [[H, W], [W, H], [Math.round(W * 0.7), Math.round(H * 0.8)], [W, H]]) {
      await send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile});
      await until((st) => st.respawn.view.size[0] === width && st.respawn.view.size[1] === height, `the ${width}x${height} view`, 3_000);
      await ui('cmd', {advance: 100});
      await synced();
    }
    await checkFrames(evaluate, log, async (json) => {
      if (!shotDir) return;
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, `live-pick-frames-${W}x${H}.json`), json);
    });
    return r;
  };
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
    {do: 'click', id: 'station.hub.crafting'},
    {do: 'click', id: 'tab.craft.custom.0'},
    {do: 'click', id: 'btn.craft.import'},
    {do: 'type', id: 'input.import.code', text: BOOK_CODE},
    {do: 'click', id: 'btn.import.confirm'},
    {expect: {node: 'input.craft.book_name', value: BOOK, modals: []}},
    {do: 'click', id: 'btn.craft.save_back'},
    {expect: {screen: 'screen.title'}},
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
    {do: 'select', id: 'select.lobby.map', option: MAP},
    {do: 'select', id: 'select.lobby.play_style', option: 'Live Trial'},
    {wait: {settled: true}},
    {do: 'select', id: 'select.lobby.spellbook.0', option: `Custom 1: ${BOOK}`},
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

  // The picture still brightens over the match's first frames, which a zoom at the same moment would hide.
  await until((st) => st.tick >= 20, 'the match under way', 3_000);
  const start = await game();
  const [mw, mh] = start.respawn.map;
  assert.deepEqual([mw, mh], [1024, 576], `${MAP} is a Large map`);
  // Zoom in first (mouse wheel), so the arena no longer fits: only the pick view brings the
  // far side on screen. A phone at 800×360 cannot fit a Large map at one pixel per cell even
  // unzoomed, unless it scales by fractions.
  const fits = (v) => mw * v.ppc <= v.size[0] + 1 && mh * v.ppc <= v.size[1] + 1;
  if (!mobile) {
    for (let i = 0; i < 5; i++) {
      await send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: W / 2, y: H / 2, deltaX: 0, deltaY: -100});
      await ui('cmd', {advance: 50});
    }
  } else if (fits(start.respawn.view)) {
    await pinch(2); // fractional scaling (`--query 'fx=1&intscale=0'`) fits it on a phone too
  }
  const zoomed = (await game()).respawn.view;
  assert(zoomed && !fits(zoomed), `the arena does not fit before the knockout: ${JSON.stringify(zoomed)}`);
  log(`before the knockout: ${zoomed.ppc.toFixed(2)} px per cell`);
  // The dock's area: the union of the spell keys' rects while standing.
  const keys = Object.entries((await ui('snapshot')).nodes)
    .filter(([id, n]) => id.startsWith('btn.hud.spell.') && n.bounds?.w > 0).map(([, n]) => n.bounds);
  assert(keys.length > 0, 'the spell dock is on screen while standing');
  const x0 = Math.min(...keys.map((b) => b.x)), y0 = Math.min(...keys.map((b) => b.y));
  const dockRect = {x: x0, y: y0, w: Math.max(...keys.map((b) => b.x + b.w)) - x0, h: Math.max(...keys.map((b) => b.y + b.h)) - y0};

  // The player knocks itself out, at its own feet. The first cast does it once the spawn shield is
  // gone; the other copies are there in case a click gets lost.
  let ready;
  for (let waited = 0; (await banner()) !== 'Knocked out'; waited += 100) {
    assert(waited < 30_000, 'the player knocked itself out within 30 s of game time');
    // Ten tries of 100 ms with each spell, so a cast has time to leave.
    if (waited % 1_000 === 0) {
      const {nodes} = await ui('snapshot');
      ready = [0, 1, 2, 3, 4, 5].map((s) => `btn.hud.spell.${s}`).find((id) => nodes[id]?.enabled);
      // None is ready while the player is being knocked out: the next look sees the banner.
      if (ready) await runStep({do: 'click', id: ready});
    }
    const r = (await game()).respawn;
    if (ready && r.alive && r.me && r.view) {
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
  const spots = open.st.respawn.spots.filter((c) => !cover(cellToScreen(open.st.respawn.view, [mw, mh], c)));
  assert(spots.length > 0, `the sim offers candidate spots on open arena (${open.st.respawn.spots.length} in all)`);
  log(`${spots.length} of ${open.st.respawn.spots.length} candidate spots show on open arena`);
  const [tx, ty] = spots.reduce((a, b) => (Math.abs(b[0] - outAt[0]) > Math.abs(a[0] - outAt[0]) ? b : a));
  const scr = cellToScreen(open.st.respawn.view, [mw, mh], [tx, ty]);
  log(`picking cell (${tx}, ${ty}) at screen (${scr.x.toFixed(0)}, ${scr.y.toFixed(0)})`);
  if (!mobile) {
    await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: scr.x, y: scr.y});
    await ui('cmd', {advance: 50});
  }
  await shot('live-pick-window');
  // The ground at the bottom edge is no place to stand: the room refuses it, the player reads why
  // beside the spot, and the prompt stays open for the next pick.
  const solid = cellToScreen(open.st.respawn.view, [mw, mh], [Math.round(mw * 0.6), mh - 4]);
  await (mobile ? tap(solid) : click(solid));
  const no = await until((st) => st.respawn.refused || st.respawn.alive, 'an answer to the pick in the ground', 1_000);
  assert(no.st.respawn.refused && no.st.respawn.open, `refused with the prompt open: ${JSON.stringify(no.st.respawn)}`);
  assert.deepEqual(no.st.respawn.refused, no.st.respawn.sent.cell, 'the message is at the refused pick');
  await synced();
  // Readable: on screen, and not behind the dock or a player card.
  const [bx, by, bw, bh] = (await game()).respawn.refused_box ?? [];
  assert(bx >= 0 && by >= 0 && bx + bw <= W && by + bh <= H, `the message is on screen: ${[bx, by, bw, bh]}`);
  const over = Object.entries((await ui('snapshot')).nodes).find(([id, {bounds: b}]) => id !== 'canvas.hud.world' &&
    !id.startsWith('screen.') && b?.w > 0 && b.x < bx + bw - 1 && bx < b.x + b.w - 1 && b.y < by + bh - 1 && by < b.y + b.h - 1);
  assert(!over, `the message is clear of the HUD: ${JSON.stringify(over)} covers ${[bx, by, bw, bh]}`);
  await shot('live-pick-refused');
  log(`a pick in the ground at ${JSON.stringify(no.st.respawn.refused)} was refused, with the prompt still open`);
  if (mobile) {
    // The phone clears the dock while the player is down: its area is open arena now, and a tap
    // there reaches the picker (the sim then takes or refuses the spot on its own merits).
    const under = {x: dockRect.x + dockRect.w / 2, y: dockRect.y + dockRect.h / 2};
    const now = await ui('snapshot');
    const coveredBy = cover(under);
    const keysLeft = Object.keys(now.nodes).filter((id) => id.startsWith('btn.hud.spell.'));
    assert(keysLeft.length === 0 && !coveredBy, `the dock area is clear while down (${coveredBy ?? keysLeft})`);
    const before = (await game()).respawn.sent.count;
    await tap(under);
    const after = await game();
    assert(after.respawn.sent.count === before + 1 && after.respawn.sent.cell,
      `a tap under the usual dock reaches the picker: ${JSON.stringify(after.respawn.sent)}`);
    log(`tap under the usual dock at (${under.x.toFixed(0)}, ${under.y.toFixed(0)}) sent cell ${JSON.stringify(after.respawn.sent.cell)}; window still open: ${after.respawn.open}`);
    if (!after.respawn.open) {
      log('that spot was valid, so the player dropped in there; the far-side tap is covered on desktop');
      return endWalk({tick: after.tick, at: after.respawn.me, picked: after.respawn.sent.cell});
    }
    // The player cards and the Feedback pill let taps through while the player is down.
    for (const id of ['hud.artificer.0.hp', 'btn.feedback.open']) {
      const b = (await ui('snapshot')).nodes[id]?.bounds;
      if (!b) continue;
      const pt = {x: b.x + b.w / 2, y: b.y + b.h / 2};
      const was = (await game()).respawn.sent.count;
      await tap(pt);
      const st = await game();
      assert(st.respawn.sent.count === was + 1, `a tap on ${id} reaches the picker: ${JSON.stringify(st.respawn.sent)}`);
      assert((await ui('snapshot')).open_modals.length === 0, `a tap on ${id} opens nothing`);
      log(`tap on ${id} at (${pt.x.toFixed(0)}, ${pt.y.toFixed(0)}) sent cell ${JSON.stringify(st.respawn.sent.cell)}; window still open: ${st.respawn.open}`);
      if (!st.respawn.open) {
        log('that spot was valid, so the player dropped in there; the far-side tap is covered on desktop');
        return endWalk({tick: st.tick, at: st.respawn.me, picked: st.respawn.sent.cell});
      }
    }
  }
  const beforePick = await game(); // after the self-knockout casts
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
  // It is the farthest of the spots on offer, which the room chooses: how far that is varies with
  // where the player went down. This only makes sure it is another place.
  const gone = Math.abs(at[0] - outAt[0]);
  assert(gone >= mw / 8, `the pick is away from the knockout: ${gone} of ${mw} px`);
  assert.equal(placed.b, 'Shielded', 'the selection click cast nothing: the spawn shield is up');
  // The player is Artificer 0; the bots cast as they please.
  checkPassCasts({...beforePick, active_wizard: 0}, await game());

  // The camera returns to the Artificer at the player's own zoom.
  await ui('cmd', {advance: 500});
  const after = (await game()).respawn.view;
  assert(Math.abs(after.ppc - zoomed.ppc) < 0.01, `back to the player's zoom: ${after.ppc} vs ${zoomed.ppc}`);
  const wx = at[0] - mw / 2;
  assert(Math.abs(after.center[0] - wx) < size[0] / after.ppc / 2, 'the Artificer is back in view');
  await shot('live-pick-dropped');
  return endWalk({tick: placed.st.tick, at, picked: [tx, ty]});
}
