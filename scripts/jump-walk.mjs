// Throwaway: where a phone shows a player who fell to the bottom of the cave, and one on high ground.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {cellToScreen} from './live-pick.mjs';

export async function walkJump({ui, send, evaluate, runStep, touchDispatch, synced, mobile, W, H, shotDir, log}) {
  const game = () => evaluate('window.__artificers_game.state()');
  const everyone = async () => {
    const o = await evaluate(`window.__artificers_game.observe('brief')`);
    return o?.artificers ?? o?.wizards;
  };
  const me = async () => (await everyone()).find((w) => w.you);
  const advance = async (ticks) => { await ui('cmd', {advance: Math.round(ticks * 1000 / 60)}); await synced(); };
  const stick = {id: 700, x: Math.round(W * 0.16), y: Math.round(H * 0.64)};
  await mkdir(shotDir, {recursive: true});
  const shot = async (name) => {
    await synced();
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await writeFile(join(shotDir, `${name}.png`), Buffer.from(data, 'base64'));
  };
  if (!mobile) {
    const steps = async (list) => { for (const step of list) await runStep(step); };
    await steps([{do: 'click', id: 'station.hub.worlds'}, {wait: {settled: true}}]);
    await shot('globe');
    await steps([{do: 'click', id: 'btn.canvas.exit'}, {do: 'click', id: 'station.hub.crafting'}, {do: 'click', id: 'btn.craft.add_book'}, {wait: {settled: true}}]);
    await shot('runes-before');
    // Where the newcomer pressed: Seek, in the row that the edge cuts.
    for (let n = 0; n < 2; n++) for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', {type, x: 664, y: 685, button: type === 'mouseMoved' ? 'none' : 'left',
        buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1});
      await synced();
    }
    await shot('runes-after-double-click');
    const slots = Object.entries((await ui('snapshot')).nodes).filter(([id]) => id.startsWith('slot.craft.rune.')).map(([, n]) => n.label);
    log(`after a double click on the cut row: ${JSON.stringify(slots)}`);
    await steps([{do: 'click', id: 'btn.craft.save_back'}, {wait: {settled: true}}, {do: 'click', id: 'station.hub.simulator'},
      {do: 'click', id: 'btn.title.quick_duel'}, {wait: {settled: true}}, {do: 'click', id: 'btn.lobby.toggle_ready'},
      {do: 'click', id: 'btn.lobby.start_match'}, {wait: {settled: true}}]);
    for (let n = 0; n < 600; n++) { const st = await game(); if (st.phase === 'Action' && st.driver === 'human') break; await advance(12); }
    await steps([{do: 'click', id: 'btn.hud.pause'}, {do: 'click', id: 'btn.pause.controls'}, {wait: {settled: true}}]);
    await shot('pause-controls');
    await steps([{do: 'click', id: 'btn.pause.resume'}]);
    for (let n = 0; n < 400; n++) {
      await advance(6);
      if ((await ui('snapshot')).nodes['hud.toast.callout']?.label?.startsWith('Time')) { log('told that time is up'); break; }
    }
    await advance(6);
    await shot('time-is-up');
    await steps([{do: 'click', id: 'btn.hud.pause'}, {do: 'click', id: 'btn.pause.forfeit'}, {do: 'click', id: 'btn.forfeit.confirm'}]);
    for (let n = 0; n < 100; n++) { if ((await ui('snapshot')).open_modals.includes('modal.post_match')) break; await advance(12); }
    await steps([{do: 'click', id: 'btn.post.main_menu'}, {wait: {settled: true}}, {do: 'click', id: 'station.hub.practice'}, {wait: {settled: true}}]);
    await advance(30);
    await shot('yard');
    return {};
  }
  for (const map of process.env.CAVES.split(',')) {
    const slug = map.toLowerCase().replaceAll(' ', '-');
    for (const step of [
      {do: 'click', id: 'station.hub.simulator'},
      {do: 'click', id: 'btn.title.quick_duel'},
      {wait: {settled: true}},
      {do: 'select', id: 'select.lobby.map', option: map},
      {do: 'click', id: 'btn.lobby.toggle_rules'},
      {do: 'select', id: 'select.lobby.turn_timer', option: 'Unlimited'},
      {do: 'click', id: 'btn.lobby.toggle_ready'},
      {do: 'click', id: 'btn.lobby.start_match'},
      {wait: {settled: true}},
    ]) await runStep(step);
    for (let n = 0; ; n++) {
      const st = await game();
      if (st.phase === 'Action' && st.driver === 'human') break;
      assert(n < 600, `the player's turn: ${st.phase}, ${st.driver}`);
      await advance(12);
    }
    await advance(60);
    await shot(`${slug}-start`);
    const where = async () => {
      const {view, map: size} = await game(), w = await me();
      return {cell: w.pos, screen: cellToScreen(view, size, w.pos), hp: w.hp};
    };
    log(`${map} start ${JSON.stringify(await where())}`);
    // Towards the middle until they have fallen and can go no further down.
    const dir = (await me()).pos[0] < (await game()).map[0] / 2 ? 1 : -1;
    let low = (await me()).pos[1], best = null, since = 0;
    await touchDispatch('touchStart', [stick]);
    await touchDispatch('touchMove', [{...stick, x: stick.x + 44 * dir}]);
    for (let n = 0; n < 90 && since < 25; n++) {
      await advance(6);
      const w = await me();
      if (!w || w.hp <= 0) break;
      since++;
      if (w.pos[1] > low + 1) { low = w.pos[1]; since = 0; }
      if (w.pos[1] >= (await game()).map[1] - 30) break;
    }
    await touchDispatch('touchEnd', []);
    await advance(40);
    log(`${map} bottom ${JSON.stringify(await where())}`);
    await shot(`${slug}-bottom`);
    for (const step of [
      {do: 'click', id: 'btn.hud.pause'}, {do: 'click', id: 'btn.pause.forfeit'}, {do: 'click', id: 'btn.forfeit.confirm'},
    ]) await runStep(step);
    for (let n = 0; n < 100; n++) {
      if ((await ui('snapshot')).open_modals.includes('modal.post_match')) break;
      await advance(12);
    }
    await runStep({do: 'click', id: 'btn.post.main_menu'});
    await runStep({wait: {settled: true}});
  }
  return {};
}
