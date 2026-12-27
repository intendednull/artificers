#!/usr/bin/env node
// The ten books of league round 4 as a standing test of a rules change. Their authors built them for the rules of
// SIM 43, so they find what older books miss. .github/workflows/simulations.yml plays them (`-f set=round-4-books`),
// docs/github-checks.md says how to read the table. By hand, from the log of such a run:
//   node scripts/standing-books.mjs all.txt
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const BOOKS = 'playtests/league/sonnet-s1/round-4-entries.json';
const BASELINE = 'playtests/league/standing-books-baseline.json';

export const EXAMPLE = 'league';
/** The runner's round numbers. Each has its own seeds and maps; the league itself played 4. */
const ROUNDS = [4, 5, 6, 7];
const DUELS = 90, TABLES = 60;
export const MATCHES = ROUNDS.length * (DUELS + TABLES);

/** Every process gets its share of the duels and of the longer matches at tables of four. */
export function runs(parts) {
  return Array.from({length: parts}, (_, part) => [[DUELS, []], [TABLES, ['--tables']]].flatMap(([each, more]) => {
    const [from, to] = [part, part + 1].map((p) => Math.floor((ROUNDS.length * each * p) / parts));
    return ROUNDS.flatMap((round, i) => {
      const [a, b] = [Math.max(from, i * each), Math.min(to, (i + 1) * each)];
      return a < b ? [[BOOKS, String(round), '1', '--aim-error=3,3', ...more, `--part=${a - i * each},${b - a}`]] : [];
    });
  }));
}

const KINDS = ['Gunpowder alone', 'Gunpowder with Lava or Acid', 'Lava or Volcano', 'Other'];
export function kind(recipe) {
  const hot = /Lava|volcano/.test(recipe);
  if (/Gunpowder/.test(recipe)) return hot || /Acid/.test(recipe) ? KINDS[1] : KINDS[0];
  return hot ? KINDS[2] : KINDS[3];
}

const median = (list) => {
  const l = [...list].sort((a, b) => a - b);
  return (l[(l.length - 1) >> 1] + l[l.length >> 1]) / 2;
};

/** Counts as [how many, of how many]; anything else is a plain number. */
export function measure(games, entries) {
  const recipe = (name, shortcut) => entries.find((e) => e.name === name).spells[shortcut - 1];
  const tables = games.filter((g) => g.table), duels = games.filter((g) => !g.table);
  const count = (list, test) => [list.filter(test).length, list.length];
  const decided = duels.filter((g) => g.winner !== null);
  const opener = (g) => g.turn_log[0][1];
  const falls = tables.flatMap((g) => g.falls.filter((f) => f.by !== null && f.by !== f.seat)
    // A fall without a shortcut has no spell to its name.
    .map((f) => ({kind: f.shortcut ? kind(recipe(g.seats[f.by], f.shortcut)) : 'Other', type: f.cause.replace(/^(Contact|Status or cloud) /, '')})));
  const firstOut = (g) => Math.min(...g.falls.map((f) => f.turn));
  const free = entries.filter((e) => !e.spells.some((s) => /Gunpowder/.test(s))).map((e) => e.name);
  const seats = tables.flatMap((g) => g.seats.map((name, i) => ({name, won: g.winner === i})));
  const types = [...new Set(falls.map((f) => f.type))].map((t) => [t, count(falls, (f) => f.type === t)]);
  return {
    'Duels over on turn 1': count(duels, (g) => g.turns <= 1),
    'Duels over by turn 2': count(duels, (g) => g.turns <= 2),
    'First to act wins the duel': count(decided, (g) => opener(g) === g.winner),
    'Loser of the duel never cast': count(decided, (g) => g.casts[1 - g.winner].every((n) => n === 0)),
    'Median turns of a duel': median(duels.map((g) => g.turns)),
    'Tables with someone out on turn 1': count(tables, (g) => firstOut(g) <= 1),
    'Tables with someone out by turn 4': count(tables, (g) => firstOut(g) <= 4),
    'First to act wins the table': count(tables.filter((g) => g.winner !== null), (g) => g.turn_log[0][1] === g.winner),
    'Median turns at a table': median(tables.map((g) => g.turns)),
    'Tables won by a book without Gunpowder': count(seats.filter((s) => free.includes(s.name)), (s) => s.won),
    ...Object.fromEntries(KINDS.map((k) => [`Knockouts by spell: ${k}`, count(falls, (f) => f.kind === k)])),
    ...Object.fromEntries(types.sort((a, b) => b[1][0] - a[1][0]).map(([t, n]) => [`Knockouts by last hit: ${t}`, n])),
  };
}

// This is a fixed, paired schedule. Totals alone cannot give a sampling error.
function change(was, now) {
  const share = Array.isArray(was);
  if (share && (!was[1] || !now[1])) return '—';
  const delta = share ? 100 * (now[0] / now[1] - was[0] / was[1]) : now - was;
  const rounded = Number(delta.toFixed(1));
  return (rounded > 0 ? '+' : '') + rounded + (share ? ' pp' : ' turns');
}

function show(v) {
  if (!Array.isArray(v)) return String(v);
  const [count, total] = v;
  return total ? `${count} of ${total} (${(100 * count / total).toFixed(1)}%)` : '—';
}

export function table(base, now) {
  const rows = [...new Set([...Object.keys(base.values), ...Object.keys(now.values)])].map((name) => {
    let [was, is] = [base.values[name], now.values[name]];
    // A kind of last hit that only one side has is a zero on the other.
    if (!was && Array.isArray(is)) was = [0, base.values[`Knockouts by spell: ${KINDS[0]}`][1]];
    if (!is && Array.isArray(was)) is = [0, now.values[`Knockouts by spell: ${KINDS[0]}`][1]];
    return `| ${name} | ${show(was)} | ${show(is)} | ${change(was, is)} |`;
  });
  return [`| | Baseline: ${base.version}, SIM ${base.sim}, \`${base.commit.slice(0, 8)}\` | This run: SIM ${now.sim}, \`${now.commit.slice(0, 8)}\` | Change |`,
    '| :--- | ---: | ---: | ---: |', ...rows].join('\n');
}

/** Every match of a log, once, and the rules they were played with. */
export function read(text) {
  const lines = text.split('\n').filter((l) => l.startsWith('{')).map((l) => JSON.parse(l));
  const headers = lines.filter((l) => l.books), games = lines.filter((l) => l.seats);
  if (new Set(headers.map((h) => `${h.sim} ${h.content}`)).size !== 1) throw new Error('These matches were not all played with the same rules');
  if (new Set(games.map((g) => JSON.stringify([!!g.table, g.map, g.seed, g.seats]))).size !== games.length) throw new Error('Some matches are in the log twice');
  return {sim: headers[0].sim, content: headers[0].content, games};
}

/** The comparison as Markdown. Also writes summary.json, which can become the next baseline. */
export function collect(text, out, commit) {
  const refused = text.split('\n').find((l) => l.startsWith('Error: '));
  if (refused) return `No table. The runner said: ${refused}`;
  let log;
  try { log = read(text); } catch (e) { return `No table. ${e.message}`; }
  if (log.games.length !== MATCHES) return `No table: ${log.games.length} of ${MATCHES} matches were played.`;
  const now = {version: 'unreleased', sim: log.sim, content: log.content, commit: commit.split(' ')[0],
    values: measure(log.games, JSON.parse(readFileSync(join(root, BOOKS), 'utf8')))};
  if (out) writeFileSync(join(out, 'summary.json'), JSON.stringify(now, null, 1) + '\n');
  return table(JSON.parse(readFileSync(join(root, BASELINE), 'utf8')), now);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const text = readFileSync(process.argv[2], 'utf8');
  console.log(collect(text, undefined, text.split('\n')[0].split('commit ')[1] ?? 'unknown'));
}
