// The Easy Bot on film: `ui-walk.mjs --bot-strip TURNS --query seed=3 --shots DIR`, with
// `--bot-map 'Helix Laboratory'` to choose the map. A real duel in which the player passes.
// Every turn of the bot is saved as pictures cut round the place it started from, with what
// happened in strips.json, to see what its footwork and its wasted turns look like.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {cellToScreen} from './live-pick.mjs';

const TICKS = 12; // between pictures

export async function filmBot({turns, arena, ui, send, evaluate, runStep, synced, W, H, shotDir, log}) {
  const game = () => evaluate('window.__artificers_game.state()');
  // The bot, on its own turn: what the game observes is told from the side of whoever is playing.
  const rival = async () => {
    const o = await evaluate(`window.__artificers_game.observe('standard')`);
    return (o?.artificers ?? o?.wizards)?.find((w) => w.you);
  };
  const advance = async (ticks) => { await ui('cmd', {advance: Math.round(ticks * 1000 / 60)}); };
  for (const step of [
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
    ...(arena ? [{do: 'select', id: 'select.lobby.map', option: arena}] : []),
    {do: 'click', id: 'btn.lobby.toggle_ready'},
    {do: 'click', id: 'btn.lobby.start_match'},
    {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) {
    if (step.id === 'btn.lobby.toggle_ready') {
      const book = (await ui('snapshot')).nodes['select.lobby.spellbook.1'];
      log(`the bot brings ${book?.value}`);
    }
    await runStep(step);
  }
  await mkdir(shotDir, {recursive: true});
  const strips = [];
  for (let n = 0; strips.length < turns && n < 4000; n++) {
    const st = await game();
    if (st.outcome || !st.running) break;
    if (st.phase === 'Action' && st.driver === 'human') {
      await evaluate(`window.__artificers_game.act({steps: ['end_turn']})`);
      await advance(6);
      continue;
    }
    if (st.phase !== 'Action') { await advance(6); continue; }
    // The bot's turn: film it until the turn number moves on.
    const from = await rival();
    if (!from?.pos) break;
    const w = Math.min(150 * st.view.ppc, W), h = Math.min(100 * st.view.ppc, H);
    const strip = {turn: st.turn, casts: st.cast_seq, seen: []};
    for (let t = 0; t < 600; t += TICKS) {
      const now = await game();
      if (now.turn !== st.turn) break;
      const it = await rival();
      if (!it?.pos) break;
      await synced();
      const at = cellToScreen(now.view, now.map, from.pos);
      const clip = {x: Math.max(0, Math.min(W - w, at.x - w / 2)), y: Math.max(0, Math.min(H - h, at.y - h * 0.65)),
        width: w, height: h, scale: Math.min(1, 320 / w)};
      const {data} = await send('Page.captureScreenshot', {format: 'png', clip});
      const file = `turn-${String(st.turn).padStart(2, '0')}-${String(t).padStart(3, '0')}.png`;
      await writeFile(join(shotDir, file), Buffer.from(data, 'base64'));
      strip.seen.push({t, phase: now.phase, pos: it.pos, hp: it.hp, danger: it.danger ?? null, file});
      await advance(TICKS);
    }
    strip.casts = (await game()).cast_seq - strip.casts;
    strips.push(strip);
    await writeFile(join(shotDir, 'strips.json'), JSON.stringify(strips, null, 1));
    const xs = strip.seen.map((s) => s.pos[0]);
    log(`turn ${strip.turn}: ${strip.casts ? 'cast' : 'no cast'}, x ${xs[0]} to ${xs.at(-1)} within ${Math.min(...xs)}..${Math.max(...xs)}, hp ${strip.seen[0]?.hp} to ${strip.seen.at(-1)?.hp}`);
  }
  assert(strips.length, 'the bot had a turn');
  return strips.length;
}
