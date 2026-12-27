// node --test scripts/test-simulations.mjs
import assert from 'node:assert/strict';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {collect, request, shares} from './simulations.mjs';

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
