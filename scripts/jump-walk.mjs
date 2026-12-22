// The jump, filmed (`ui-walk.mjs --jump`, with --mobile for the thumbstick). In a real duel: a tap,
// a hold, a second press in the air and a tap on an empty tank, by real key or touch events. Each
// is checked by the body's height and fuel. With --shots every take is saved as a row of pictures
// cut round the player.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {cellToScreen} from './live-pick.mjs';

const TICKS = 4; // between pictures

export async function walkJump({ui, send, evaluate, runStep, touchDispatch, synced, mobile, W, H, shotDir, log}) {
  const game = () => evaluate('window.__artificers_game.state()');
  const me = async () => {
    const o = await evaluate(`window.__artificers_game.observe('brief')`);
    const w = (o?.artificers ?? o?.wizards)?.find((w) => w.you);
    assert(w?.pos, 'the player is standing');
    return w;
  };
  const advance = async (ticks) => { await ui('cmd', {advance: Math.round(ticks * 1000 / 60)}); };
  const stick = {id: 700, x: Math.round(W * 0.16), y: Math.round(H * 0.64)};
  // One press of the real control.
  const press = async (down) => {
    if (!mobile) {
      await send('Input.dispatchKeyEvent', {type: down ? 'keyDown' : 'keyUp', code: 'Space', key: ' ',
        windowsVirtualKeyCode: 32, ...(down ? {text: ' '} : {})});
    } else if (down) {
      await touchDispatch('touchStart', [stick]);
      await touchDispatch('touchMove', [{...stick, y: stick.y - 44}]);
    } else await touchDispatch('touchEnd', []);
    await synced();
  };
  const settle = async (what) => {
    let last = null, still = 0;
    for (let n = 0; n < 200; n++) {
      await advance(3);
      const {pos: [, y]} = await me();
      still = y === last ? still + 1 : 0;
      last = y;
      if (still >= 6) return;
    }
    assert.fail(`${what}: never landed`);
  };

  for (const step of [
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.toggle_ready'},
    {do: 'click', id: 'btn.lobby.start_match'},
    {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) await runStep(step);
  for (let n = 0; ; n++) {
    const st = await game();
    if (st.phase === 'Action' && st.driver === 'human') break;
    assert(n < 600, `the player's turn: ${st.phase}, ${st.driver}`);
    await advance(12);
  }
  await settle('the start');

  // `plan`: [tick, down?] in order. Returns the rise and the fuel at every picture.
  const take = async (name, plan, ticks) => {
    const start = await me();
    // Cut round the starting place, with room above for the jump.
    const where = async (pos) => { const {view, map} = await game(); return cellToScreen(view, map, pos); };
    const {ppc} = (await game()).view;
    const w = Math.min(60 * ppc, W), h = Math.min(100 * ppc, H);
    const at = await where(start.pos);
    const clip = {x: Math.max(0, Math.min(W - w, at.x - w / 2)), y: Math.max(0, Math.min(H - h, at.y - h * 0.82)),
      width: w, height: h, scale: Math.min(1, 240 / w)};
    const seen = [];
    for (let t = 0; t <= ticks; t += TICKS) {
      for (const [, down] of plan.filter(([on]) => on >= t && on < t + TICKS)) await press(down);
      const now = await me();
      seen.push({tick: t, rise: start.pos[1] - now.pos[1], hover: now.hover ?? 0});
      if (shotDir) {
        await synced();
        const p = await where(now.pos);
        assert(p.x > clip.x && p.x < clip.x + w && p.y > clip.y - 8 && p.y < clip.y + h, `${name}: in the picture at tick ${t}`);
        const {data} = await send('Page.captureScreenshot', {format: 'png', clip});
        await mkdir(shotDir, {recursive: true});
        await writeFile(join(shotDir, `jump-${name}-${String(t).padStart(3, '0')}.png`), Buffer.from(data, 'base64'));
      }
      await advance(TICKS);
    }
    await press(false).catch(() => {});
    log(`${name}: rise ${JSON.stringify(seen.map((s) => s.rise))}, fuel ${JSON.stringify(seen.map((s) => s.hover))}`);
    return {top: Math.max(...seen.map((s) => s.rise)), fuel: seen.at(-1).hover, start};
  };
  const jump = (r) => r.top >= 30 && r.top <= 38;

  const tap = await take('tap', [[0, true], [8, false]], 40);
  assert(jump(tap) && tap.fuel === 100, `a tap is a jump that burns nothing: ${JSON.stringify(tap)}`);
  await settle('the tap');
  const hold = await take('hold', [[0, true]], 40);
  assert(hold.top > 50 && hold.fuel < 100, `a hold flies: ${JSON.stringify(hold)}`);
  await settle('the hold');
  const twice = await take('second-press', [[0, true], [8, false], [24, true]], 48);
  assert(twice.top > 40 && twice.fuel < hold.fuel, `a second press hovers: ${JSON.stringify(twice)}`);
  await settle('the second press');
  // Pump the tank dry close to the ground, so that nothing gets hurt.
  for (let n = 0; (await me()).hover > 0; n++) {
    assert(n < 120, 'the tank runs dry');
    await press(true);
    await advance(20);
    await press(false);
    await advance(16);
  }
  await settle('the empty tank');
  const empty = await take('empty-tank', [[0, true], [8, false]], 40);
  assert(empty.start.hover === 0 && jump(empty), `an empty tank still jumps: ${JSON.stringify(empty)}`);
  return {tap: tap.top, hold: hold.top, twice: twice.top, empty: empty.top};
}
