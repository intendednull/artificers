// Does a thinking bot hold the page up? (`ui-walk.mjs --bot-think TURNS [--mobile] [--slow N]
// [--bot easy] [--bot-team [--bot-map 'Sunken Orchard']] [--query seed=N] [--shots DIR]`). A duel against the Tactical or the Easy Bot in real time, in which the
// player passes, or with --bot-team three against three with five Tactical Bots. For every turn of the bot: the longest frame from the end of the player's turn
// until the bot acts, how long after the start of its turn that was, and how much of its clock it
// used. It also logs the match's first three seconds and, on a phone, fails if the match had to draw
// more than one font size that the Lab had not (`fonts.rs`). --slow N runs the page's processor N times slower. bot-think.json has every frame.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Runs in the page: every frame, and ten times a second where the match is.
function watch() {
  const B = window.__bot = {frames: [], seen: []};
  const frame = (t) => { B.frames.push(performance.now()); requestAnimationFrame(frame); };
  requestAnimationFrame(frame);
  setInterval(() => {
    const g = window.__artificers_game.state();
    if (g.running) B.seen.push([performance.now(), g.tick, g.turn, g.phase, g.driver, g.ticks_left, g.cast_seq, g.reports.length]);
  }, 100);
}

const pct = (list, p) => [...list].sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * p))];

/** One row per finished turn of the bot, from what `watch` recorded. */
export function botTurns(frames, seen) {
  const rows = [];
  for (const turn of new Set(seen.filter((s) => s[4] === 'bot').map((s) => s[2]))) {
    // A bot that casts on the first tick of its turn leaves no look at its Action phase, thus
    // everything counts from the last look before it.
    const start = seen.findLastIndex((s) => s[2] < turn || (s[2] === turn && s[3] === 'TurnIntro'));
    const after = seen.find((s, i) => i > start && (s[2] > turn || !['TurnIntro', 'Action'].includes(s[3])));
    if (start < 0 || !after) continue;
    const before = seen[start], mine = seen.filter((s, i) => i > start && s[2] === turn && s[3] === 'Action');
    // Acts: the first step it reports, a cast, or the end of its Action phase.
    const act = mine.find((s) => s[6] > before[6] || s[7] > 0) ?? after;
    const clock = mine.findLast((s) => s[0] <= act[0])?.[5] ?? 1200;
    // The world runs by itself from the end of the turn before.
    const settling = seen.findLastIndex((s) => s[2] < turn && ['Action', 'Retreat'].includes(s[3]));
    const from = seen[Math.max(0, settling)][0];
    const gaps = [];
    for (let i = 1; i < frames.length; i++) if (frames[i] > from && frames[i - 1] < after[0]) gaps.push(frames[i] - frames[i - 1]);
    rows.push({turn, longest: Math.round(Math.max(...gaps)), median: +pct(gaps, 0.5).toFixed(1), p95: +pct(gaps, 0.95).toFixed(1),
      acts_after_ms: Math.round(act[0] - before[0]), clock_used: +((1200 - clock) / 60).toFixed(1)});
  }
  return rows;
}

/** Five Tactical Bots beside the player, every other seat in the same team. */
async function teams(ui, evaluate, arena) {
  const act = (a) => evaluate(`window.__artificers_ui.act(${JSON.stringify(a)})`);
  const nodes = async () => (await ui('snapshot')).nodes;
  const change = async (a) => { await act(a); await sleep(500); };
  if (arena) await change({Select: {id: 'select.lobby.map', option: arena}});
  const label = async (seat) => (await nodes())[`btn.lobby.team.${seat}`];
  for (let seat = 1, n = 0; seat < 6; n++) {
    assert(n < 40, 'six seats, five of them Tactical');
    const it = await label(seat);
    if (it?.label.includes('Tactical Bot')) { seat++; continue; }
    await change({Click: it ? `btn.lobby.kick.${seat}` : 'btn.lobby.add_bot'});
  }
  for (let seat = 0; seat < 6; seat++) {
    for (let n = 0; (await label(seat)).value !== `Team ${seat % 2 + 1}`; n++) {
      assert(n < 10, `seat ${seat} joins its team`);
      await change({Click: `btn.lobby.team.${seat}`});
    }
  }
}

export async function walkBotThink({turns, slow, easy, team, arena, ui, send, evaluate, runStep, shotDir, log}) {
  for (const step of [
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
  ]) await runStep(step);
  // The button adds a player, an Easy Bot and a Tactical Bot in turn.
  const tactical = async () => (await ui('snapshot')).nodes['btn.lobby.team.1']?.label.includes('Tactical Bot');
  if (team) await teams(ui, evaluate, arena);
  for (let n = 0; !team && !easy && !(await tactical()); n++) {
    assert(n < 4, 'the lobby offers a Tactical Bot');
    await runStep({do: 'click', id: 'btn.lobby.kick.1'});
    await runStep({wait: {settled: true}});
    await runStep({do: 'click', id: 'btn.lobby.add_bot'});
    await runStep({wait: {settled: true}});
  }
  const letters = async () => (await ui('view')).glyphs;
  const drawn = await letters();
  const book = (await ui('snapshot')).nodes['select.lobby.spellbook.1']?.value;
  for (const step of [
    {do: 'click', id: 'btn.lobby.toggle_ready'},
    {do: 'click', id: 'btn.lobby.start_match'},
    {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) await runStep(step);
  if (slow > 1) await send('Emulation.setCPUThrottlingRate', {rate: slow});
  await evaluate(`(${watch})()`);
  await ui('cmd', {manual_clock: false});
  const began = Date.now();
  const played = async () => evaluate(`new Set(window.__bot.seen.filter((s) => s[3] === 'Retreat' && s[4] === 'bot').map((s) => s[2])).size`);
  for (; ;) {
    const st = await evaluate('(({phase, driver, outcome}) => ({phase, driver, outcome}))(window.__artificers_game.state())');
    if (st.outcome || await played() >= turns) break;
    assert(Date.now() - began < Math.max(240_000, turns * 25_000), `${turns} turns in time`);
    if (st.phase === 'Action' && st.driver === 'human') await evaluate(`window.__artificers_game.act({steps: ['end_turn']})`);
    await sleep(150);
  }
  const {frames, seen} = await evaluate('window.__bot');
  const opening = frames.slice(1).map((t, i) => t - frames[i]).filter((_, i) => frames[i] < frames[0] + 3000);
  log(`the first 3 s: longest frames ${opening.sort((a, b) => b - a).slice(0, 5).map(Math.round).join(', ')} ms`);
  const fresh = Object.keys(await letters()).filter((k) => !drawn[k]);
  log(`font sizes first drawn in the match: ${fresh.join(', ') || 'none'}`);
  const phone = (await ui('view')).layout === 'compact_touch';
  assert(!phone || fresh.length <= 1, 'the Lab draws the letters of a match ahead of time');
  const rows = botTurns(frames, seen);
  assert(rows.length, 'the bot had a turn');
  log(team ? `three against three, ${arena ?? 'the lobby\'s map'}` : `rival: ${easy ? 'Easy' : 'Tactical'}, its book: ${book}`);
  if (shotDir) {
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, 'bot-think.json'), JSON.stringify({slow, rows, frames, seen}));
  }
  for (const r of rows) log(JSON.stringify(r));
  const longest = rows.map((r) => r.longest);
  // It stops thinking 5 s into its turn, then checks its plan for a third of a second.
  const capped = rows.filter((r) => r.clock_used >= 5).length;
  log(`${rows.length} turns: longest frame median ${pct(longest, 0.5)} ms, worst ${Math.max(...longest)} ms; acts after median ${pct(rows.map((r) => r.acts_after_ms), 0.5)} ms, worst ${Math.max(...rows.map((r) => r.acts_after_ms))} ms; ${capped} thought for 5 s`);
  return rows;
}
