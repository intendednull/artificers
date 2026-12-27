// Scratch: a Live Trial on film. The player of the page stands still, the other seats are bots.
// TRIAL='ADDED BOTS|FROM|TO' in ticks; one picture every 6 ticks, seats and state of each in strips.json.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
export async function filmBot({arena, ui, send, evaluate, runStep, synced, shotDir, log}) {
  const [bots, from, to] = process.env.TRIAL.split('|').map(Number);
  const game = () => evaluate('window.__artificers_game.state()');
  const advance = async (ticks) => { await ui('cmd', {advance: Math.round(ticks * 1000 / 60)}); };
  for (const step of [
    {do: 'click', id: 'station.hub.simulator'}, {do: 'click', id: 'btn.title.quick_duel'}, {wait: {settled: true}},
    {do: 'select', id: 'select.lobby.map', option: arena}, {do: 'select', id: 'select.lobby.play_style', option: 'Live Trial'}, {wait: {settled: true}},
    ...Array.from({length: bots}, () => [{do: 'click', id: 'btn.lobby.add_bot'}, {wait: {settled: true}}]).flat(),
    {do: 'click', id: 'btn.lobby.toggle_ready'},
  ]) await runStep(step);
  const nodes = (await ui('snapshot')).nodes;
  log(Object.entries(nodes).filter(([k]) => /lobby\.(team|spellbook)\.\d/.test(k)).map(([k, v]) => `${k}=${v.value ?? ''}/${v.label ?? ''}`).join(' '));
  for (const step of [{do: 'click', id: 'btn.lobby.start_match'}, {wait: {settled: true}}, {expect: {screen: 'screen.match_hud', modals: []}}]) await runStep(step);
  await mkdir(shotDir, {recursive: true});
  await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 640, y: 5});
  const seen = [];
  let st = await game();
  log(JSON.stringify(st).slice(0, 600));
  for (let k = 0; k < 4000 && (st.tick ?? 0) < from && !st.outcome; k++) { await advance(6); st = await game(); }
  for (let n = 0; n < 900 && (st.tick ?? 0) < to; n++) {
    await synced();
    const {data} = await send('Page.captureScreenshot', {format: 'jpeg', quality: 88});
    await writeFile(join(shotDir, `f-${String(n).padStart(4, '0')}.jpg`), Buffer.from(data, 'base64'));
    seen.push({n, tick: st.tick, lives: st.lives, outcome: st.outcome ?? null});
    if (st.outcome) break;
    await advance(6); st = await game();
  }
  await writeFile(join(shotDir, 'strips.json'), JSON.stringify(seen));
  assert(seen.length > 5, 'nothing filmed');
  log(`${seen.length} pictures, ticks ${seen[0].tick} to ${seen.at(-1).tick}, lives ${seen.at(-1).lives}`);
  return seen.length;
}
