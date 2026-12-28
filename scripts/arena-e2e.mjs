// Real local rooms, menu controls and rendered board pictures. No input
// is injected into the model and no party invitation leaves the tab.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const mapId = 'select.lobby.map';
const additions = ['Mossfall Vale', 'Helix Laboratory', 'Cinder Rail', 'Sunken Orchard'];

export async function walkArenas({ui, send, evaluate, runStep, synced, touchDispatch, W, H, shotDir}) {
  const {cellToScreen} = await import('./live-pick.mjs');
  const hit = id => runStep({do: 'click', id});
  const wait = until => runStep({wait: {until, timeout_ms: 8000}});
  const settle = () => runStep({wait: {settled: true}});
  const game = () => evaluate('window.__artificers_game.state()');
  const page = process.env.ROPE_PAGE;
  await mkdir(shotDir, {recursive: true});
  const shot = async name => {
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await writeFile(join(shotDir, page + '-' + name + '.png'), Buffer.from(data, 'base64'));
  };
  // The time the page's own work takes in each frame, and the time between frames.
  await evaluate(`(() => {
    const M = window.__cost = {work: [], gap: [], on: false, last: 0};
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = f => raf(t => {
      const a = performance.now();
      f(t);
      if (M.on) { M.work.push(performance.now() - a); if (M.last) M.gap.push(a - M.last); M.last = a; }
    });
  })()`);
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const quantile = (v, q) => { const s = [...v].sort((a, b) => a - b); return +s[Math.min(s.length - 1, Math.floor(s.length * q))].toFixed(2); };
  const out = [];
  const measure = async (state, during) => {
    await evaluate('(() => { const M = window.__cost; M.work = []; M.gap = []; M.last = 0; M.on = true; })()');
    await (during ? during() : sleep(6000));
    const {work, gap} = await evaluate('(() => { const M = window.__cost; M.on = false; return {work: M.work, gap: M.gap}; })()');
    const row = {page, state, frames: work.length, mean: +(work.reduce((a, b) => a + b, 0) / work.length).toFixed(2),
      median: quantile(work, 0.5), p95: quantile(work, 0.95), gap: quantile(gap, 0.5)};
    out.push(row);
    console.log('COST ' + JSON.stringify(row));
  };
  await ui('cmd', {reset: {real: true, relay_down: false, layout: 'compact_touch'}});
  await ui('cmd', {manual_clock: true});
  await synced();
  for (const [name, id, rope] of [
    ['The Belltower Foundry', 'foundry', [324, 115]], ['The Drowned Apothecary', 'apothecary', [51, 47]]]) {
    await hit('station.hub.simulator');
    await hit('btn.title.quick_duel');
    await settle();
    await wait({node: mapId, enabled: true});
    await runStep({do: 'select', id: mapId, option: name});
    await settle();
    await hit('btn.lobby.toggle_ready');
    await wait({node: 'btn.lobby.start_match', enabled: true});
    await hit('btn.lobby.start_match');
    await wait({node: 'hud.phase', value: 'action'});
    for (let n = 0; ; n++) {
      const now = await game();
      if (now.phase === 'Action' && now.driver === 'human') break;
      assert(n < 900, 'the turn of the player');
      await ui('cmd', {advance: 200});
    }
    for (let n = 0; n < 10; n++) { await ui('cmd', {advance: 64}); await synced(); }
    await send('Emulation.setCPUThrottlingRate', {rate: 6});
    await sleep(1500);
    await measure(id + ' at rest');
    const o = await evaluate(`window.__artificers_game.observe('brief')`);
    const me = (o.artificers ?? o.wizards).find(w => w.you).pos;
    const a = {id: 900, x: Math.round(W * 0.6), y: Math.round(H * 0.45)};
    const pull = async target => {
      const now = await game();
      const to = cellToScreen(now.view, now.map, target), from = cellToScreen(now.view, now.map, me);
      const k = 100 / Math.hypot(to.x - from.x, to.y - from.y);
      return {...a, x: Math.round(a.x - (to.x - from.x) * k), y: Math.round(a.y - (to.y - from.y) * k)};
    };
    const away = [me[0] + 100, me[1] - 20];
    await touchDispatch('touchStart', [a]);
    await touchDispatch('touchMove', [await pull(away)]);
    await sleep(2500);
    await touchDispatch('touchMove', [await pull(away)]);
    await sleep(500);
    await measure(id + ' aims elsewhere');
    await shot(id + '-elsewhere');
    await touchDispatch('touchMove', [await pull(rope)]);
    await sleep(2500);
    await touchDispatch('touchMove', [await pull(rope)]);
    await sleep(500);
    await measure(id + ' aims at a rope');
    await shot(id + '-rope');
    // On and off, so that the light runs again and again.
    const on = await pull(rope), off = await pull(away);
    await measure(id + ' on and off', async () => {
      for (let n = 0; n < 5; n++) {
        await touchDispatch('touchMove', [on]); await sleep(700);
        await touchDispatch('touchMove', [off]); await sleep(900);
      }
    });
    await send('Emulation.setCPUThrottlingRate', {rate: 1});
    // Back into the dead zone: no cast.
    await touchDispatch('touchMove', [a]);
    await touchDispatch('touchEnd', [a]);
    await synced();
    await hit('btn.hud.pause');
    await hit('btn.pause.forfeit');
    await hit('btn.forfeit.confirm');
    await wait({modals: ['modal.post_match']});
    await hit('btn.post.main_menu');
    await wait({screen: 'screen.title', modals: []});
    await synced();
  }
  await writeFile(join(shotDir, page + '.json'), JSON.stringify(out));
  return out.length;
}

// Local gallery checks exercise actual pointer input. Network checks use
// the same selection action to wait for both peers to acknowledge the map.
export async function selectSharedArena({host, guest, until, arena}) {
  const options=await host.ui('options',mapId);
  assert(options.some(o=>o.label===arena), 'Unknown arena '+arena);
  await host.act({Select:{id:mapId,option:arena}});
  for (const peer of [host,guest]) {
    const snapshot=await until(peer,'acknowledged preview of '+arena,30,s=>
      s.nodes[mapId]?.value===arena &&
      s.nodes['panel.lobby.arena']?.value===arena &&
      !s.nodes['badge.lobby.map_syncing']);
    assert.equal(snapshot.nodes[mapId].enabled,peer===host,'Only the host should be able to change maps');
  }
}

export async function checkSharedArena({host, guest, arena}) {
  const states=await Promise.all([host.game('state'),guest.game('state')]);
  for (const state of states) {
    assert.equal(state.level_title,arena);
    assert(state.level_hash,'Missing map hash at match start');
  }
  assert.equal(states[0].level_hash,states[1].level_hash,'Peers loaded different terrain');
}
