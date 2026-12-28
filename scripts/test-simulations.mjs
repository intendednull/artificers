// node --test scripts/test-simulations.mjs
import assert from 'node:assert/strict';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {collect, request, runs, shares} from './simulations.mjs';
import * as standing from './standing-books.mjs';

const env = {EXAMPLE: 'live_trials', ARGS: '{from} {count} TT PEE', FROM: '100', COUNT: '26', JOBS: '2'};

test('the shares hold every seed once', () => {
  const all = shares(request(env));
  assert.equal(all.length, 8);
  let next = 100;
  for (const [from, count, ...rest] of all) {
    assert.equal(Number(from), next);
    assert.ok(Number(count) >= 3 && Number(count) <= 4);
    assert.deepEqual(rest, ['TT', 'PEE']);
    next += Number(count);
  }
  assert.equal(next, 126);
  assert.deepEqual(shares(request({...env, ARGS: '{total} turns {part} {parts}'}))[7], ['26', 'turns', '7', '8']);
});

test('a request that would play the same matches again, or is no plain name or number, is refused', () => {
  for (const wrong of [{ARGS: '100 26'}, {ARGS: '{from} 26'}, {EXAMPLE: 'a;b'}, {EXAMPLE: '../x'}, {COUNT: '7'}, {COUNT: '1e3'}, {JOBS: '17'}, {JOBS: '0'}, {FROM: '-1'}]) {
    assert.throws(() => request({...env, ...wrong}), undefined, JSON.stringify(wrong));
  }
});

test('the results name a process that failed or never reported', () => {
  const d = mkdtempSync(join(tmpdir(), 'simulations-'));
  try {
    writeFileSync(join(d, 'commit.txt'), 'abcdef0123 A change\n');
    for (let i = 0; i < 7; i++) {
      writeFileSync(join(d, `0${i}.json`), JSON.stringify({code: i === 3 ? 1 : 0, seconds: 900}));
      writeFileSync(join(d, `0${i}.txt`), `row ${i}\n`);
    }
    const said = collect(d, d, request(env));
    assert.match(said, /6 of 8 processes ended well\. 1\.75 core hours, 15 seeds/);
    assert.match(said, /- 03 .*: 1\n- 07 .*: missing/);
    assert.match(readFileSync(join(d, 'all.txt'), 'utf8'), /== 00: 100 3 TT PEE \(exit 0, 900 s\)\nrow 0\n[^]*== 07: .*missing/);
  } finally {
    rmSync(d, {recursive: true});
  }
});

const archive = (name) => readFileSync(new URL(`../playtests/league/sonnet-s1/${name}`, import.meta.url), 'utf8');

test('the standing set plays every match once, and each process gets duels and tables', () => {
  for (const jobs of ['1', '3', '8', '16']) {
    const all = runs(request({SET: 'round-4-books', JOBS: jobs}));
    assert.equal(all.length, Number(jobs) * 4);
    const played = new Set();
    let matches = 0;
    for (const starts of all) {
      assert.deepEqual(new Set(starts.map((a) => a.includes('--tables'))), new Set([false, true]));
      for (const args of starts) {
        const [from, count] = args.at(-1).split('=')[1].split(',').map(Number);
        const most = args.includes('--tables') ? 60 : 90;
        assert.ok(from + count <= most);
        for (let i = from; i < from + count; i++, matches++) played.add([args[1], args.includes('--tables'), i].join());
      }
    }
    assert.equal(matches, standing.MATCHES);
    assert.equal(played.size, standing.MATCHES);
  }
  assert.throws(() => request({SET: 'no-such', JOBS: '8'}), /round-4-books/);
  assert.throws(() => request({SET: 'round-4-books', EXAMPLE: 'league', JOBS: '8'}), /not both/);
});

test('the standing table counts what the round 4 notes count', () => {
  const {games} = standing.read(archive('round-4-duels.jsonl') + archive('round-4.jsonl').split('\n').slice(1).join('\n'));
  const entries = JSON.parse(archive('round-4-entries.json'));
  const v = standing.measure(games, entries);
  assert.deepEqual(v['Duels over on turn 1'], [18, 90]);
  assert.deepEqual(v['Duels over by turn 2'], [39, 90]);
  assert.deepEqual(v['First to act wins the duel'], [64, 88]);
  assert.deepEqual(v['Loser of the duel never cast'], [27, 88]);
  assert.equal(v['Median turns of a duel'], 3);
  assert.equal(standing.kind('ball element:Gunpowder explosive on_impact liquid:Lava'), 'Gunpowder with Lava or Acid');
  const by = (what) => Object.entries(v).filter(([k]) => k.startsWith(`Knockouts by ${what}`)).map(([, n]) => n);
  const total = by('spell')[0][1];
  for (const list of [by('spell'), by('last hit')]) assert.equal(list.reduce((sum, [n]) => sum + n, 0), total);
});

test('the standing table refuses half a run and a book the rules no longer allow', () => {
  assert.match(standing.collect(archive('round-4-duels.jsonl'), undefined, 'abc'), /90 of 600 matches/);
  assert.match(standing.collect('Error: "entry 3: Kegs: OverBudget"\n', undefined, 'abc'), /entry 3/);
});

test('the fixed schedule reports percentage points and turns, even with changed denominators', () => {
  const run = (wins, median) => ({version: 'test', sim: 44, commit: 'abc', values: {wins, median}});
  const result = standing.table(run([1, 4], 4), run([3, 6], 3.5));
  assert.match(result, /[+]25 pp/);
  assert.match(result, /-0[.]5 turns/);
  assert.doesNotMatch(result, /chance/i);
  assert.match(standing.table(run([0, 0], 4), run([1, 4], 4)), /wins [|] — [|] 1 of 4 .* [|] — [|]/);
});
