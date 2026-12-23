#!/usr/bin/env node
// Unit test for the composed element sounds in crates/client/src/audio.js: the clips load after the
// first music track, a missing clip keeps the synthesized patches, and `PlayClips`, `AddClips`,
// `Param` and `Stop` control the audio nodes.
//
// No npm dependencies. Run: `node scripts/test-clip-playback.mjs`.

import assert from 'node:assert/strict';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const audioJsUrl = pathToFileURL(join(repo, 'crates/client/src/audio.js')).href;
const NAMES = ['splash_1', 'lava_loop'];
const SFX = {
  clips: {
    splash_1: { file: 'splash_1-aa.opus' },
    lava_loop: { file: 'lava_loop-bb.opus', loop_start_s: 0.5, loop_end_s: 8.5 },
  },
};
const MUSIC = { slots: { menu: [{ clip_id: 'm', audio: 'm.opus', loop: true, duration_s: 100 }] } };

function environment({ sfx = SFX, missing = [] } = {}) {
  const fetched = [];
  const sources = [];
  let context;
  class Param {
    constructor(v = 1) { this.value = v; this.ramps = []; }
    setValueAtTime(v) { this.value = v; }
    setTargetAtTime(v) { this.value = v; }
    linearRampToValueAtTime(v, t) { this.ramps.push([v, t]); }
    cancelScheduledValues() {}
  }
  const params = ['gain', 'pan', 'threshold', 'knee', 'ratio', 'attack', 'release', 'playbackRate'];
  const node = (extra = {}) => ({
    ...Object.fromEntries(params.map((p) => [p, new Param()])),
    connect(to) { this.to = to; return to; },
    disconnect() { this.disconnected = true; },
    ...extra,
  });
  class FakeContext {
    constructor() {
      context = this;
      Object.assign(this, { state: 'running', currentTime: 0, sampleRate: 48000, destination: node() });
    }
    resume() { return Promise.resolve(); }
    createDynamicsCompressor() { return node(); }
    createGain() { return node(); }
    createConvolver() { return node(); }
    createStereoPanner() { return node(); }
    createBuffer(channels, length) { return { getChannelData: () => new Float32Array(length) }; }
    createBufferSource() {
      const n = node({ start(t) { this.at = t; sources.push(this); }, stop(t) { this.end = t; } });
      return n;
    }
    async decodeAudioData(ab) { return { duration: 2, url: new TextDecoder().decode(ab) }; }
  }
  const storage = { getItem: () => null, setItem() {}, removeItem() {} };
  globalThis.window = {
    AudioContext: FakeContext, addEventListener() {}, removeEventListener() {},
    localStorage: storage, sessionStorage: storage,
  };
  globalThis.document = { baseURI: 'https://game.example/', addEventListener() {} };
  globalThis.location = { search: '' };
  globalThis.fetch = async (url) => {
    const path = new URL(url).pathname;
    fetched.push(path);
    if (missing.includes(path)) return { ok: false, status: 404 };
    if (path === '/music/manifest.json') return { ok: true, json: async () => MUSIC };
    if (path === '/sfx/manifest.json') return { ok: true, json: async () => sfx };
    return { ok: true, arrayBuffer: async () => new TextEncoder().encode(path).buffer };
  };
  return { fetched, sources, context: () => context };
}

const settle = () => new Promise((r) => setTimeout(r, 25));
const clip = (name, extra = {}) => ({
  clip: name, delay_ms: 0, rate: 1000, gain: 1000, length_ms: null, fade_out_ms: 0, ...extra,
});
async function load(name, options) {
  const env = environment(options);
  const mod = await import(`${audioJsUrl}?test=${name}`);
  mod.audio_init('[]', '[]', JSON.stringify(NAMES));
  await settle();
  const send = (...cmds) => mod.audio_apply(JSON.stringify(cmds));
  return { env, mod, send, snap: () => JSON.parse(window.__artificers_audio.snapshot()) };
}

console.warn = () => {}; // The missing clip test causes a warning.

{
  const { env, mod, snap } = await load('order');
  const music = env.fetched.indexOf('/music/m.opus');
  assert.ok(music >= 0 && music < env.fetched.indexOf('/sfx/manifest.json'), env.fetched.join());
  assert.equal(mod.audio_clips_ready(), true);
  assert.equal(snap().clipsLoaded, 2);
  console.log('pass: the clips load after the first music track');
}
{
  const { mod, snap } = await load('missing', { missing: ['/sfx/lava_loop-bb.opus'] });
  assert.equal(mod.audio_clips_ready(), false);
  assert.equal(snap().clipsFailed, 1);
  const empty = await load('empty', { sfx: { clips: {} } });
  assert.equal(empty.mod.audio_clips_ready(), false);
  assert.equal(empty.snap().clipsFailed, 0, 'a build with no clips is not an error');
  console.log('pass: a missing clip keeps the synthesized patches');
}
{
  const { env, send, snap } = await load('play');
  const first = env.sources.length;
  send({ PlayClips: { voice: 7, bus: 'Sfx', gain: 500, pan: -200, looping: false, clips: [
    clip('splash_1', { rate: 1600, gain: 316, length_ms: 140, fade_out_ms: 60 }),
    clip('splash_1', { delay_ms: 450, rate: 500 }),
  ] } });
  const [cut, late] = env.sources.slice(first);
  assert.equal(cut.playbackRate.value, 1.6);
  assert.equal(cut.to.gain.value, 0.316);
  assert.ok(Math.abs(cut.end - (0.005 + 0.14 + 0.02)) < 1e-9, `stop at ${cut.end}`);
  assert.ok(Math.abs(late.at - 0.455) < 1e-9);
  assert.equal(late.end, undefined, 'a complete clip ends by itself');
  const out = cut.to.to;
  assert.equal(out.gain.value, 0.5);
  send({ AddClips: { voice: 7, bus: 'Sfx', gain: 400, pan: 100, clips: [clip('splash_1')] } });
  assert.equal(env.sources.at(-1).to.to, out, 'the new clip uses the same voice');
  assert.equal(out.gain.value, 0.4);
  send({ Param: { voice: 7, gain: 250, pan: 0 } });
  assert.equal(out.gain.value, 0.25);
  assert.equal(snap().voices, 1);
  send({ Stop: { voice: 7 } });
  assert.equal(snap().voices, 0);
  assert.equal(snap().errors, 0);
  console.log('pass: PlayClips, AddClips, Param and Stop');
}
{
  const { env, send } = await load('loop');
  send({ PlayClips: { voice: 1, bus: 'Ambience', gain: 1000, pan: 0, looping: true, clips: [clip('lava_loop')] } });
  const loop = env.sources.at(-1);
  assert.deepEqual([loop.loop, loop.loopStart, loop.loopEnd], [true, 0.5, 8.5]);
  send({ Stop: { voice: 1 } });
  assert.ok(loop.end > 0);
  console.log('pass: a loop uses the loop points and stops');
}
{
  const { env, send, snap } = await load('retire');
  send({ PlayClips: { voice: 3, bus: 'Sfx', gain: 1000, pan: 0, looping: false, clips: [
    clip('splash_1', { length_ms: 40, fade_out_ms: 10 }),
  ] } });
  assert.equal(snap().voices, 1);
  env.context().currentTime = 1;
  await new Promise((r) => setTimeout(r, 150));
  assert.equal(snap().voices, 0, 'the voice retires after its last clip');
  send({ AddClips: { voice: 3, bus: 'Sfx', gain: 700, pan: 0, clips: [clip('splash_1')] } });
  assert.equal(snap().voices, 1, 'more clips start a retired voice again');
  assert.equal(env.sources.at(-1).to.to.gain.value, 0.7);
  console.log('pass: a finished voice releases its nodes');
}
process.exit(0);
