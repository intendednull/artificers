#!/usr/bin/env node
// Adds up the relay's anonymous lines about Live Trials, one column for each set of rules:
//   flyctl logs --app APP --no-tail | node scripts/trial-counts.mjs
//   node scripts/trial-counts.mjs LOG...
// Each trial is one line `relay: trial rules=… seats=… …` (crates/proto/src/room/trials.rs). Anything else is skipped.
// Fly keeps its logs only for a while, so save them now and then to compare longer.
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';

export function read(text) {
  return [...text.matchAll(/relay: trial (rules=\S+(?: \w+=\S+)*)/g)].map(([, line]) =>
    Object.fromEntries(line.split(' ').map((w) => w.split('=')).map(([k, v]) => [k, /^\d+$/.test(v) ? Number(v) : v])));
}

const sum = (list, f) => list.reduce((n, x) => n + f(x), 0);
const median = (list) => {
  const l = [...list].sort((a, b) => a - b);
  return l.length ? (l[(l.length - 1) >> 1] + l[l.length >> 1]) / 2 : null;
};

export function measure(all, trials) {
  const share = (part, of) => of ? `${part} of ${of} (${Math.round(100 * part / of)}%)` : '–';
  const count = (list, test) => share(list.filter(test).length, list.length);
  const over = trials.filter((t) => !['abandoned', 'split'].includes(t.end));
  const tallied = over.filter((t) => t.knockouts !== undefined);
  const people = sum(trials, (t) => t.players);
  const each = (key) => tallied.length ? (sum(tallied, (t) => t[key]) / tallied.length).toFixed(1) : '–';
  return {
    'Trials': share(trials.length, all.length),
    'Seats, on average': trials.length ? (sum(trials, (t) => t.seats) / trials.length).toFixed(1) : '–',
    'Median length of finished ones': over.length ? `${median(over.map((t) => t.seconds))} s` : '–',
    'Won by a player': count(over, (t) => t.end === 'player'),
    'Won by an idle player': count(over, (t) => t.end === 'idle_player'),
    'Won by a bot': count(over, (t) => t.end === 'bot'),
    'Draws': count(over, (t) => t.end === 'draw'),
    'Knockouts in a trial': each('knockouts'),
    'Lives taken in a trial': each('taken'),
    'Idle players': share(sum(trials, (t) => t.idle), people),
    'Players who left early': share(sum(trials, (t) => t.quits), people),
    'Abandoned by everybody': count(trials, (t) => t.end === 'abandoned'),
    'No agreed result': count(trials, (t) => t.end === 'split'),
  };
}

export function table(trials) {
  const rules = [...new Set(['standard', 'leader', ...trials.map((t) => t.rules)])];
  const columns = rules.map((r) => measure(trials, trials.filter((t) => t.rules === r)));
  return [`| | ${rules.join(' | ')} |`, `| :--- |${' ---: |'.repeat(rules.length)}`,
    ...Object.keys(columns[0]).map((k) => `| ${k} | ${columns.map((c) => c[k]).join(' | ')} |`)].join('\n');
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const files = process.argv.slice(2);
  console.log(table(read(files.length ? files.map((f) => readFileSync(f, 'utf8')).join('\n') : readFileSync(0, 'utf8'))));
}
