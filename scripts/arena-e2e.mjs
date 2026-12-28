// Real local rooms, menu controls and rendered board pictures. No input
// is injected into the model and no party invitation leaves the tab.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const mapId = 'select.lobby.map';
const additions = ['Mossfall Vale', 'Helix Laboratory', 'Cinder Rail', 'Sunken Orchard'];

export async function walkArenas({ui, send, evaluate, runStep, synced, touchDispatch, mobile, W, H, shotDir}) {
  const {readFile} = await import('node:fs/promises');
  const {cellToScreen} = await import('./live-pick.mjs');
  const hit = id => runStep({do: 'click', id});
  const wait = until => runStep({wait: {until, timeout_ms: 8000}});
  const settle = () => runStep({wait: {settled: true}});
  const game = () => evaluate('window.__artificers_game.state()');
  const advance = ticks => ui('cmd', {advance: Math.round(ticks * 1000 / 60)});
  await mkdir(shotDir, {recursive: true});
  const shot = async name => {
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await writeFile(join(shotDir, name + '.png'), Buffer.from(data, 'base64'));
  };
  const maps = [
    ['The Drowned Apothecary', 'drowned_apothecary'], ['Gallows Bridges', 'gallows_bridges'],
    ['The Powder Mill', 'powder_mill'], ['Volcanic Forge', 'volcanic_forge'],
    ['Frozen Reliquary', 'frozen_reliquary'], ['The Acid Catacombs', 'acid_catacombs'],
    ['Obsidian Spire', 'obsidian_spire'], ['The Belltower Foundry', 'belltower_foundry'],
  ];
  await ui('cmd', {reset: {real: true, relay_down: false, layout: mobile ? 'compact_touch' : 'desktop'}});
  await ui('cmd', {manual_clock: true});
  await synced();
  const where = {};
  for (const [name, id] of maps) {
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
    if (!mobile) await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: W / 2, y: 12});
    for (let n = 0; n < 6; n++) { await advance(4); await synced(); }
    await shot(id);
    const st = await game();
    where[id] = {view: st.view, map: st.map};
    if (['belltower_foundry', 'drowned_apothecary', 'gallows_bridges'].includes(id)) {
      for (let n = 0; ; n++) {
        const now = await game();
        if (now.phase === 'Action' && now.driver === 'human') break;
        assert(n < 900, 'the turn of the player');
        await advance(12);
      }
      for (let n = 0; n < 10; n++) { await advance(4); await synced(); }
      // The mouse has not moved in this turn: nothing may be lit.
      await shot(id + '-rest');
      const {pieces} = JSON.parse(await readFile('content/levels/' + id + '.pieces.json', 'utf8'));
      const o = await evaluate(`window.__artificers_game.observe('brief')`);
      const me = (o.artificers ?? o.wizards).find(w => w.you).pos;
      const ropes = pieces.map(p => ({p, s: p.supports[0]})).filter(({s}) => s.anchor === 'top' && s.rows[0].length <= 3)
        .map(({p, s}) => ({name: p.name, x: s.at[0] + 1, y: s.at[1] + Math.floor(s.rows.length * 0.65)}));
      ropes.sort((a, b) => Math.hypot(a.x - me[0], a.y - me[1]) - Math.hypot(b.x - me[0], b.y - me[1]));
      const above = ropes.filter(r => r.y < me[1]);
      const rope = above[0] ?? ropes[0];
      console.log(id, 'me', JSON.stringify(me), 'aims at', JSON.stringify(rope));
      if (!mobile) {
        await send('Input.dispatchKeyEvent', {type: 'keyDown', code: 'Digit4', key: '4', windowsVirtualKeyCode: 52, text: '4'});
        await send('Input.dispatchKeyEvent', {type: 'keyUp', code: 'Digit4', key: '4', windowsVirtualKeyCode: 52});
        await synced();
      } else {
        const s = await ui('snapshot');
        console.log(Object.keys(s.nodes).filter(k => k.includes('slot') || k.includes('hud')).join(' '));
      }
      const now = await game();
      const to = cellToScreen(now.view, now.map, [rope.x, rope.y]);
      const from = cellToScreen(now.view, now.map, [me[0], me[1]]);
      const far = Math.hypot(to.x - from.x, to.y - from.y);
      let finger = null;
      if (!mobile) await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: to.x, y: to.y});
      else {
        // Pull back, away from the rope.
        const a = {id: 900, x: Math.round(W * 0.6), y: Math.round(H * 0.45)};
        const k = Math.min(110, H * 0.3) / far;
        finger = {...a, x: Math.round(a.x - (to.x - from.x) * k), y: Math.round(a.y - (to.y - from.y) * k)};
        await touchDispatch('touchStart', [a]);
        await synced();
        await touchDispatch('touchMove', [finger]);
      }
      for (let n = 0; n < 8; n++) { await synced(); await shot(id + '-aim-' + n); }
      if (!mobile) {
        await send('Input.dispatchMouseEvent', {type: 'mousePressed', button: 'left', clickCount: 1, x: to.x, y: to.y});
        // The camera moves while the spell charges: stay on the rope.
        let at = to;
        for (let n = 0; n < 24; n++) {
          await advance(3); await synced();
          const g = await game();
          at = cellToScreen(g.view, g.map, [rope.x, rope.y]);
          await send('Input.dispatchMouseEvent', {type: 'mouseMoved', button: 'left', buttons: 1, x: at.x, y: at.y});
        }
        await synced();
        await send('Input.dispatchMouseEvent', {type: 'mouseReleased', button: 'left', clickCount: 1, x: at.x, y: at.y});
        // The cast happens in the next tick, where the mouse is then.
        await synced(); await advance(2); await synced();
        await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: W / 2, y: 12});
      } else await touchDispatch('touchEnd', [finger]);
      for (let n = 0; n < 24; n++) { await advance(n < 16 ? 2 : 8); await synced(); await shot(id + '-cut-' + String(n).padStart(2, '0')); }
    }
    await hit('btn.hud.pause');
    await hit('btn.pause.forfeit');
    await hit('btn.forfeit.confirm');
    await wait({modals: ['modal.post_match']});
    await hit('btn.post.main_menu');
    await wait({screen: 'screen.title', modals: []});
    await synced();
  }
  await writeFile(join(shotDir, 'where.json'), JSON.stringify(where));
  return maps.length;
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

