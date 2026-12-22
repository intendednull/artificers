// The parts of the own-body walk that need no browser: `node --test scripts/test-own-body.mjs`.
import assert from 'node:assert/strict';
import net from 'node:net';
import test from 'node:test';
import {startDelayProxy} from './delay-proxy.mjs';
import {answers, newLives, overLimit} from './own-body-walk.mjs';

const frame = (t, room, drawn, more = {}) => ({t, tick: t, room: [room, 50], drawn: drawn === null ? null : [drawn, 50], down: false, placed: 0, ...more});

test('a body drawn 7 px away is over the limit, unless it is down', () => {
  assert.equal(overLimit([frame(0, 10, 16), frame(17, 10, 4), frame(34, 10, null)]).length, 0);
  assert.equal(overLimit([frame(0, 10, 17)]).length, 1);
  assert.equal(overLimit([frame(0, 10, 10, {drawn: [10, 57]})]).length, 1);
  assert.equal(overLimit([frame(0, 10, 17, {down: true})]).length, 0);
});

test('an answer is a move the pressed way, for each body', () => {
  // Pressed left at 20 while still walking right.
  const frames = [frame(0, 10, 14), frame(17, 11, 15), frame(34, 12, 14), frame(51, 13, 13), frame(68, 12, 12)];
  assert.deepEqual(answers(frames, 20, -1), {drawn: 14, room: 48});
  assert.deepEqual(answers(frames, 60, 1), {drawn: null, room: null});
});

test('an answer in the first frame after the press counts, at six frames a second', () => {
  // The first recorded browser press: the frame before it was 181 ms earlier.
  const frames = [frame(-181, 386, 386), frame(27, 386, 387), frame(214, 386, 387), frame(350, 392, 392)];
  assert.deepEqual(answers(frames, 0, 1), {drawn: 27, room: 350});
  assert.equal(answers(frames.slice(1), 0, 1).drawn, 350, 'without the frame before, the answer is missed');
});

test('the first frame of a new life is found, however long the page slept', () => {
  const frames = [frame(0, 10, 12), frame(17, 200, 203, {placed: 900}), frame(34, 201, 204, {placed: 900})];
  assert.deepEqual(newLives(frames), [{tick: 17, off: 3}]);
});

test('the proxy delays each way, keeps the order and closes', async () => {
  const echo = net.createServer((s) => s.pipe(s));
  await new Promise((r) => echo.listen(0, '127.0.0.1', r));
  const proxy = await startDelayProxy({port: echo.address().port, ms: 50});
  const s = net.connect(proxy.port, '127.0.0.1');
  await new Promise((r) => s.on('connect', r));
  s.setNoDelay(true);
  let got = '';
  const t0 = performance.now();
  const first = new Promise((r) => s.once('data', () => r(performance.now() - t0)));
  const all = new Promise((r) => s.on('data', (d) => { got += d; if (got.length >= 290) r(); }));
  for (let i = 0; i < 100; i++) { s.write(`${i} `); if (i % 10 === 0) await new Promise((r) => setTimeout(r, 1)); }
  assert(await first >= 99, 'a round trip');
  await all;
  assert.equal(got, Array.from({length: 100}, (_, i) => `${i} `).join(''));
  const closed = new Promise((r) => s.on('close', r));
  proxy.close();
  await closed;
  echo.close();
});
