// Pictures only: the result window with staged results. Not to be merged.
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
const T = 60;
const row = (name, team, s, dealt, env, self, kos, stolen) =>
  ({name, team, survived_ticks: s * T, damage_dealt: dealt, env_damage: env, self_damage: self, kos, stolen});
const cast = (s, seat, caster, spell_name, damage, ko = 0, stolen = null) =>
  ({tick: s * T, round: 1, turn: 0, seat, caster, slot: 0, spell_name, rune_chain: '', damage, self_damage: 0,
    indirect: {others: 0, caster: 0}, chain: 0, knockouts: ko, is_ultimate: false, is_local: seat === 0, stolen});
const LOG = {A: (v) => `stole a life from ${v}`, B: (v) => `stole ${v}'s life`, C: (v) => `took a life off ${v}`};
const fight = (why, log, [a, b, c, d] = ['Theo', 'Nina', 'Easy Bot', 'Tactical Bot'], spell = 'Drill Bit') => ({
  outcome: {Win: 0}, why, highlight: `Heaviest Hand: ${a} · 311 damage`, has_replay: true,
  rows: [row(a, 0, 92, 241, 70, 24, 4, 2), row(b, 1, 78, 180, 41, 0, 3, 1), row(c, 2, 92, 96, 33, 40, 1, 0), row(d, 3, 85, 154, 60, 12, 2, 0)],
  cast_log: [cast(31, 1, b, 'Firebomb', 27, 1), cast(44, 0, a, 'Storm Dart', 32, 1, log(d)), cast(58, 3, d, 'Shock Fog', 20),
    cast(61, 1, b, 'Ice Rampart', 26, 1, log(d)), cast(72, 0, a, spell, 26, 1, log(b)), cast(85, 0, a, 'Caldera', 40, 1), cast(92, 0, a, spell, 26, 1)],
});
// The rows of the match from the play-through that somebody won with 0 damage.
const idle = (why) => ({
  outcome: {Win: 0}, why, highlight: 'Heaviest Hand: Tactical Bot · 483 damage', has_replay: true, cast_log: [],
  rows: [row('Mara', 0, 119, 0, 0, 0, 0, 0), row('Nina', 1, 102, 0, 0, 0, 0, 0), row('Easy Bot', 2, 119, 227, 143, 94, 5, 2),
    row('Tactical Bot', 3, 112, 140, 343, 184, 7, 3), row('Easy Bot', 4, 104, 189, 250, 39, 6, 2), row('Tactical Bot', 5, 103, 153, 90, 12, 0, 0)],
});
const long = ['Grandmaster Wisp', 'Wilhelmina Moore', 'Bartholomew West', 'Tactical Bot'], spell = 'Thunderhead Cascade Mk 2';
const A = (t, who, last, s) => `${t} · ${who} knocked out ${last}, the last rival, with ${s}`;
const B = (who, from, t) => `Turning Point: ${who} stole a life from ${from} at ${t} and stayed ahead`;
const C = (who, t, last, s) => `${who} stole 2 lives, led from ${t} and finished ${last} with ${s}`;
const SHOTS = {
  'now-fight': fight(null, () => null), 'now-idle': idle(null),
  'A-fight': fight(A('1:32', 'Theo', 'Easy Bot', 'Drill Bit'), LOG.A),
  'B-fight': fight(B('Theo', 'Nina', '1:12'), LOG.B),
  'C-fight': fight(C('Theo', '1:12', 'Easy Bot', 'Drill Bit'), LOG.C),
  'A-idle': idle("1:59 · Easy Bot fell last, by nobody's hand. Mara hit nobody and is still standing."),
  'B-idle': idle('The Art of Waiting: Mara hit nobody, lost two lives and outlasted five rivals'),
  'C-idle': idle('Mara hit nobody. The others saw to each other, and the last one fell at 1:59.'),
  'A-long': fight(A('1:32', long[0], long[2], spell), LOG.A, long, spell),
  'B-long': fight(B(long[0], long[1], '1:12'), LOG.B, long, spell),
  'C-long': fight(C(long[0], '1:12', long[2], spell), LOG.C, long, spell),
};
export async function walkLeader({ui, send, runStep, synced, W, H, shotDir, log}) {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const shot = async (name) => {
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, `${name}-${W}x${H}.png`), Buffer.from(data, 'base64'));
  };
  for (const step of [
    {do: 'click', id: 'station.hub.simulator'}, {do: 'click', id: 'btn.title.quick_duel'}, {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.toggle_ready'}, {do: 'click', id: 'btn.lobby.start_match'}, {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) await runStep(step);
  const x = W / 2, at = (y) => ({touchPoints: [{x, y}]});
  const drag = async (from, way) => {
    for (let i = 0; i < 3; i++) {
      await send('Input.dispatchTouchEvent', {type: 'touchStart', ...at(H * from)}); await sleep(60);
      for (let k = 1; k <= 12; k++) { await send('Input.dispatchTouchEvent', {type: 'touchMove', ...at(H * (from + way * 0.035 * k))}); await sleep(30); }
      await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []}); await sleep(200);
    }
  };
  let n = 0;
  for (const [name, facts] of Object.entries(SHOTS)) {
    const said = await ui('act', {MatchOver: facts});
    await synced(); await sleep(700);
    const snap = await ui('snapshot');
    if (snap.open_modals.at(-1) !== 'modal.post_match') throw Error(`${name}: ${JSON.stringify(said)}`);
    if (W < 1000) { await drag(0.3, 1); await synced(); await sleep(300); }
    log(`${name}: ${snap.nodes['readout.post.why']?.value ?? '-'} | ${JSON.stringify(snap.nodes['readout.post.why']?.rect ?? null)}`);
    await shot(name); n++;
    if (W < 1000 && !name.endsWith('idle')) {
      await drag(0.72, -1);
      await synced(); await sleep(300); await shot(name + '-log');
    }
  }
  return n;
}
