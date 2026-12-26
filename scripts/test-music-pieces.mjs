#!/usr/bin/env node
// Cutting Opus files on the page, without a browser. How they sound: scripts/music-walk.mjs.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

const repo = new URL('../', import.meta.url);
globalThis.window = {};
globalThis.document = { visibilityState: 'visible' };
const { oggChecksum, readOpus, wrapOpus, Pieces, PieceSource } = await import(new URL('crates/client/src/audio.js', repo));
const { slots } = JSON.parse(await readFile(new URL('web/music/manifest.json', repo), 'utf8'));
const load = async (name) => { const b = await readFile(new URL(`web/music/${name}`, repo)); return b.buffer.slice(b.byteOffset, b.byteOffset + b.length); };
const battles = Object.values(slots).flat().filter((t) => t.layers);

test('a run of packets makes a file with the same packets', async () => {
  const opus = readOpus(await load(battles[0].layers[0].audio));
  const again = readOpus(wrapOpus(opus, 100, 351));
  assert.deepEqual(again.packets, opus.packets.slice(100, 351));
  assert.deepEqual([again.head, again.skip], [opus.head, opus.skip]);
  assert.equal(again.length, 251 * 960 - opus.skip);
});

test('the checksum of every page is the one its file came with', async () => {
  const bytes = new Uint8Array(await load(battles[0].layers[0].audio)).slice();
  const view = new DataView(bytes.buffer);
  let pages = 0;
  for (let at = 0, to; at < bytes.length; at = to, pages++) {
    const laces = bytes.subarray(at + 27, at + 27 + bytes[at + 26]);
    to = at + 27 + laces.length + laces.reduce((n, l) => n + l, 0);
    const own = view.getInt32(at + 22, true);
    view.setInt32(at + 22, 0);
    assert.equal(oggChecksum(bytes.subarray(at, to)), own);
  }
  assert.ok(pages > 20);
});

test('other files, and cut-off ones, are left to be unpacked whole', async () => {
  const name = Object.values(slots).flat().find((t) => t.audio?.endsWith('.m4a')).audio;
  assert.equal(readOpus(await load(name)), null);
  assert.equal(readOpus((await load(battles[0].layers[0].audio)).slice(0, 100_000)), null);
  for (const n of [0, 5, 40]) assert.equal(readOpus(new ArrayBuffer(n)), null);
});

/** A sound card that only writes down what it is told. */
function context(rate) {
  const c = { sampleRate: rate, currentTime: 0, nodes: [] };
  c.createBuffer = (numberOfChannels, length) => ({ numberOfChannels, length, copyToChannel() {} });
  c.createBufferSource = () => {
    const n = { connect() {}, disconnect() {}, start(when, offset = 0) { n.when = when; n.offset = offset; c.nodes.push(n); }, stop(when) { n.stopped = when; } };
    return n;
  };
  return c;
}
const decode = async (ab) => {
  const { starts, skip } = readOpus(ab);
  return { numberOfChannels: 2, length: starts.at(-1) - 2 * skip, getChannelData: () => new Float32Array(starts.at(-1)) };
};
const settle = () => new Promise((r) => setTimeout(r, 20));

test('layers of a track are queued on the same samples, without a gap, over many rounds', async () => {
  for (const track of battles) {
    const plans = await Promise.all(track.layers.map(async ({ audio }) => {
      const c = context(48000);
      const source = new PieceSource(new Pieces(readOpus(await load(audio)), c, decode), 400);
      Object.assign(source, { loop: true, loopEnd: track.duration_s });
      await source.start(1);
      source.finish();
      return c.nodes.map((n) => Math.round(n.when * 48000));
    }));
    assert.deepEqual(plans[1], plans[0]);
    assert.deepEqual(plans[2], plans[0]);
    const round = Math.round(track.duration_s * 48000);
    assert(plans[0].includes(48000 + round) && plans[0].includes(48000 + 3 * round), 'each round starts on time');
  }
});

test('keeps 12 s ahead, 30 s in the background, and rejoins in step after a long sleep', async () => {
  const c = context(48000);
  const pieces = new Pieces(readOpus(await load(battles[0].layers[0].audio)), c, decode);
  const source = new PieceSource(pieces);
  Object.assign(source, { loop: true, loopEnd: battles[0].duration_s });
  await source.start(0);
  assert.equal(c.nodes.length, 3);
  document.visibilityState = 'hidden';
  await source.fill();
  assert.equal(c.nodes.length, 8);
  document.visibilityState = 'visible';
  c.currentTime = 50.5; // 18.5 s after the last piece ended
  await source.fill();
  const back = c.nodes[8];
  assert(back.when > 50.5 && back.when < 50.6);
  assert(Math.abs(back.when - back.offset - 48) < 1e-9, 'the piece that is due, from the place that is due');
  assert.equal(c.nodes[9].when, 52);
  source.stop(55);
  assert(c.nodes.slice(8).every((n) => n.stopped === 55));
  const queued = c.nodes.length;
  c.currentTime = 54;
  await source.fill();
  assert.equal(c.nodes.length, queued, 'nothing is queued after the end of a fade');
  source.finish();
});

test('a piece that fails is tried again', async () => {
  const c = context(48000);
  let bad = 1;
  const pieces = new Pieces(readOpus(await load(battles[0].layers[0].audio)), c, (ab) => (bad-- > 0 ? Promise.reject(Error('no memory')) : decode(ab)));
  const source = new PieceSource(pieces);
  Object.assign(source, { loop: true, loopEnd: 60 });
  const warn = console.warn;
  console.warn = () => {};
  await source.start(0);
  console.warn = warn;
  assert.equal(c.nodes.length, 0);
  await source.fill();
  await settle();
  assert.equal(c.nodes.length, 3);
  source.finish();
});
