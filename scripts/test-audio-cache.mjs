#!/usr/bin/env node
// Permanent unit test for QA-Perf-Wasm P1-3:
//   1. Bounded in-memory decoded AudioBuffer LRU cache in crates/client/src/audio.js (3 tracks on
//      desktop, 2 on touch/low-memory devices, plus a byte budget): once warm, repeated
//      Menu <-> Crafting <-> Match transitions perform 0 extra fetches and 0 re-decodes.
//   2. Authored menu loops stay on one source; playlist slots still rotate within the LRU cap.
//   3. Deterministic / cached-first boot menu track selection in web/index.html across warm reloads.
//
// Zero npm dependencies; runs directly under Node >= 20 (`node scripts/test-audio-cache.mjs`).

import assert from 'node:assert/strict';
import { access, readdir, readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import vm from 'node:vm';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const manifestPath = join(repo, 'web/music/manifest.json');
const indexHtmlPath = join(repo, 'web/index.html');
const audioJsUrl = pathToFileURL(join(repo, 'crates/client/src/audio.js')).href;

const manifestData = JSON.parse(await readFile(manifestPath, 'utf8'));
const indexHtml = await readFile(indexHtmlPath, 'utf8');
const isMusicUrl = (url) => /\.(m4a|opus)$/.test(url);
const trackFiles = (t) => (t.layers ? t.layers.map((l) => l.audio) : [t.audio]);
const allTracks = Object.values(manifestData.slots).flat();
function durationOf(ab) {
  const href = new TextDecoder().decode(ab);
  return allTracks.find((t) => trackFiles(t).some((f) => href.endsWith(`/${f}`)))?.duration_s ?? 165;
}

function makeStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => { map.set(String(k), String(v)); },
    removeItem: (k) => { map.delete(String(k)); },
    clear: () => { map.clear(); },
  };
}

function makeFakeAudioEnv({ initialBootPreload = false, sessionStorage = makeStorage(), localStorage = makeStorage(), failUrl = null } = {}) {
  const fetchLog = [];
  let decodeCount = 0;
  const createdSources = [];
  const listeners = new Map();
  let context;

  class FakeAudioParam {
    constructor(v = 1) { this.value = v; this.ramps = []; this.curves = []; }
    setValueAtTime(v) { this.value = v; }
    setTargetAtTime(v) { this.value = v; }
    linearRampToValueAtTime(v, t) { this.value = v; this.ramps.push({ v, t }); }
    exponentialRampToValueAtTime(v, t) { this.value = v; this.ramps.push({ v, t }); }
    setValueCurveAtTime(values, t, seconds) {
      this.value = values.at(-1);
      this.curves.push({ values: [...values], t, seconds });
    }
    cancelScheduledValues() {}
  }

  class FakeNode {
    connect(dst) { this.output = dst; return dst; }
    disconnect() {}
  }

  class FakeGainNode extends FakeNode {
    constructor() { super(); this.gain = new FakeAudioParam(1); }
  }

  class FakeBufferSourceNode extends FakeNode {
    constructor() {
      super();
      this.buffer = null;
      this.loop = false;
      this.playbackRate = new FakeAudioParam(1);
      this.onended = null;
      this.started = false;
      this.stopped = false;
    }
    start(when) { this.started = true; this.startTime = when; createdSources.push(this); }
    stop() { this.stopped = true; }
  }

  class FakeAudioContext {
    constructor() {
      context = this;
      this.state = 'running';
      this.currentTime = 0;
      this.sampleRate = 48000;
      this.destination = new FakeNode();
      this.onstatechange = null;
    }
    resume() {
      this.state = 'running';
      return Promise.resolve();
    }
    createDynamicsCompressor() {
      const n = new FakeNode();
      n.threshold = new FakeAudioParam(-6);
      n.knee = new FakeAudioParam(6);
      n.ratio = new FakeAudioParam(12);
      n.attack = new FakeAudioParam(0.003);
      n.release = new FakeAudioParam(0.15);
      return n;
    }
    createGain() { return new FakeGainNode(); }
    createBiquadFilter() {
      const n = new FakeNode();
      n.frequency = new FakeAudioParam(350);
      n.Q = new FakeAudioParam(1);
      return n;
    }
    createConvolver() { const n = new FakeNode(); n.buffer = null; return n; }
    createStereoPanner() { const n = new FakeNode(); n.pan = new FakeAudioParam(0); return n; }
    createBuffer(channels, length, sampleRate) {
      return {
        numberOfChannels: channels,
        length,
        sampleRate,
        duration: length / sampleRate,
        getChannelData: () => new Float32Array(length),
      };
    }
    createBufferSource() { return new FakeBufferSourceNode(); }
    async decodeAudioData(ab) {
      decodeCount++;
      // Return a distinct object per decode so cache reuse can verify referential identity.
      return {
        id: decodeCount,
        byteLength: ab.byteLength,
        duration: durationOf(ab),
        numberOfChannels: 2,
        sampleRate: 48000,
      };
    }
  }

  const fakeFetch = async (url) => {
    const href = String(url);
    fetchLog.push(href);
    if (href.endsWith('/music/manifest.json?score=3')) {
      return { ok: true, status: 200, json: async () => manifestData };
    }
    if (failUrl && href.includes(failUrl)) return { ok: false, status: 404 };
    if (isMusicUrl(href)) {
      const bytes = new TextEncoder().encode(href).buffer;
      return { ok: true, status: 200, arrayBuffer: async () => bytes };
    }
    return { ok: false, status: 404 };
  };

  const fakeWindow = {
    AudioContext: FakeAudioContext,
    sessionStorage,
    localStorage,
    addEventListener: (ev, fn) => {
      if (!listeners.has(ev)) listeners.set(ev, new Set());
      listeners.get(ev).add(fn);
    },
    removeEventListener: (ev, fn) => {
      listeners.get(ev)?.delete(fn);
    },
  };

  if (initialBootPreload) {
    const manifestUrl = new URL('music/manifest.json?score=3', 'https://artificers.example/');
    const firstKeeper = manifestData.slots.menu.find((t) => t.saved) ?? manifestData.slots.menu[0];
    const audioUrl = new URL(firstKeeper.audio, manifestUrl).href;
    fetchLog.push(manifestUrl.href, audioUrl);
    fakeWindow.__artificers_music_preload = {
      manifest: Promise.resolve(manifestData),
      menuTrack: Promise.resolve({
        slot: 'menu',
        track: firstKeeper,
        url: audioUrl,
        ab: new TextEncoder().encode(audioUrl).buffer,
      }),
    };
  }

  globalThis.window = fakeWindow;
  globalThis.document = {
    baseURI: 'https://artificers.example/',
    visibilityState: 'visible',
    addEventListener: () => {},
  };
  globalThis.location = { search: '' };
  globalThis.fetch = fakeFetch;

  return {
    fetchLog,
    resumeContext: () => context.onstatechange(),
    getDecodeCount: () => decodeCount,
    createdSources,
    audioFetchCount: () => fetchLog.filter(isMusicUrl).length,
  };
}

const flush = () => new Promise((r) => setTimeout(r, 25));

// --- Test 1: Repeated Menu <-> Crafting <-> Match transitions keep musicDecoded bounded (0 re-fetches / 0 re-decodes).
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=cycles`);
  mod.audio_init('[]', '[]');
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Menu', transpose: 0 } }]));
  await flush();

  let snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  assert.equal(snap.musicManifest, 'ready');
  assert.equal(snap.musicSlot, 'menu');
  assert.equal(env.createdSources.at(-1).loop, true, 'preloaded menu must also loop');
  assert.equal(snap.musicDecoded, 1, 'boot preload should decode exactly 1 menu track');
  assert.equal(snap.musicCacheSize, 1);
  assert.equal(snap.errors, 0);

  // Visit Crafting, Match, Victory once each -> 4 unique tracks decoded total.
  for (const state of ['Crafting', 'Match', 'Victory', 'Menu']) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
  }
  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  const cap = snap.musicCacheMax;
  // 4 distinct tracks; with a cap under 4 the return to Menu re-decodes its evicted track.
  // The layered match track has three files.
  const firstLap = (cap >= 4 ? 4 : 5) + 2;
  assert.equal(snap.musicDecoded, firstLap, `expected ${firstLap} decodes across Menu/Crafting/Match/Victory/Menu`);
  assert.equal(env.getDecodeCount(), firstLap);
  assert.equal(env.audioFetchCount(), firstLap);
  assert.ok(cap >= 2 && cap <= 3, `cache cap ${cap}`);
  assert.equal(snap.musicCacheSize, Math.min(4, cap));
  assert.ok(snap.musicCacheBytes <= cap * 64 * 1024 * 1024, `cache bytes ${snap.musicCacheBytes}`);
  assert.equal(snap.errors, 0);

  // One warm-up lap fills the cache with Menu, Crafting and Match.
  for (const state of ['Match', 'Crafting', 'Menu']) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
  }
  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  const warmDecoded = snap.musicDecoded;
  const warmFetches = env.audioFetchCount();
  const warmHits = snap.musicCacheHits;

  // Run 10 consecutive Match <-> Menu cycles (+ Crafting hops) and verify ZERO extra fetches or decodes!
  const menuTrackFirst = snap.musicTrack;
  for (let cycle = 0; cycle < 10; cycle++) {
    mod.audio_apply(JSON.stringify([{ Music: { state: 'Match', transpose: 0 } }]));
    await flush();
    if (cycle % 2 === 0) {
      mod.audio_apply(JSON.stringify([{ Music: { state: 'Crafting', transpose: 0 } }]));
      await flush();
    }
    mod.audio_apply(JSON.stringify([{ Music: { state: 'Menu', transpose: 0 } }]));
    await flush();
  }

  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  if (cap >= 3) {
    assert.equal(snap.musicDecoded, warmDecoded, `musicDecoded must stay at ${warmDecoded} across 10 warm cycles (got ${snap.musicDecoded})`);
    assert.equal(env.getDecodeCount(), warmDecoded, `decodeAudioData calls must stay ${warmDecoded} (got ${env.getDecodeCount()})`);
    assert.equal(env.audioFetchCount(), warmFetches, `audio fetches must stay ${warmFetches} (got ${env.audioFetchCount()})`);
    assert.ok(snap.musicCacheHits - warmHits >= 25, `expected >= 25 warm cache hits, got ${snap.musicCacheHits - warmHits}`);
  }
  assert.ok(snap.musicCacheSize <= cap);
  assert.equal(snap.musicTrack, menuTrackFirst);
  assert.equal(snap.musicFallback, false);
  assert.equal(snap.errors, 0);

  // Silence any lingering timers before next test.
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Silent', transpose: 0 } }]));
  console.log(
    `pass Test 1: 10 Menu<->Match<->Crafting cycles — decoded=${snap.musicDecoded}, fetches=${env.audioFetchCount()}, ` +
    `cacheSize=${snap.musicCacheSize}/${snap.musicCacheMax}, cacheHits=${snap.musicCacheHits}, errors=${snap.errors}`,
  );
}

// --- Test 1b: opening Spellcraft switches to a single loop; closing restores the cached menu.
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=spellcraft`);
  mod.audio_init('[]', '[]');
  async function cue(state) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
    return env.createdSources.at(-1);
  }
  const menu = await cue('Menu');
  const menuBuffer = menu.buffer; // The outgoing source releases its buffer during cleanup.
  const workshop = await cue('Crafting');
  const snap = JSON.parse(window.__artificers_audio.snapshot());
  assert.equal(manifestData.slots.crafting.length, 1);
  assert.equal(snap.musicTrack, 'MUS_02_Spellcraft_Workshop_Loop');
  assert.equal(snap.musicFallback, false);
  assert.ok(env.fetchLog.at(-1).endsWith(`/${snap.musicTrack}.opus`));
  assert.equal(menu.stopped, true);
  assert.equal(workshop.loop, true);
  assert.equal(workshop.loopEnd, 2658462 / 48000);
  assert.equal(workshop.onended, null);
  assert.equal(await cue('Crafting'), workshop, 'repeat cues must not restart the workshop');
  const returned = await cue('Menu');
  assert.equal(workshop.stopped, true);
  assert.equal(returned.buffer, menuBuffer);
  assert.equal(returned.loop, true);
  assert.equal(env.audioFetchCount(), 2);
  await cue('Silent');
  console.log('pass Test 1b: Moonlit Tower -> Spellcraft Workshop loop -> cached Moonlit Tower');
}

// --- Test 1c: room setup, Quick Duel, and waiting use the same uninterrupted lobby loop.
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=lobby`);
  mod.audio_init('[]', '[]');
  const cue = (state) => mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
  const snapshot = () => JSON.parse(window.__artificers_audio.snapshot());
  cue('Menu');
  await flush();
  const menu = env.createdSources.at(-1);
  assert.equal(menu.output.gain.value, 1, 'menu starts at the default track volume');
  // A quick cancel while the first fetch is in flight leaves the original menu playing.
  cue('Lobby');
  cue('Menu');
  await flush();
  assert.equal(env.createdSources.at(-1), menu);
  assert.equal(menu.stopped, false);

  cue('Lobby');
  await flush();
  const lobbyLoop = env.createdSources.at(-1);
  assert.equal(snapshot().musicSlot, 'lobby');
  assert.equal(snapshot().musicTrack, 'MUS_03_Match_Lobby_Tension_Loop');
  assert.equal(manifestData.slots.lobby.length, 1);
  assert.ok(env.fetchLog.at(-1).endsWith(`/${manifestData.slots.lobby[0].audio}`));
  assert.equal(lobbyLoop.loop, true);
  const lobbyVolume = manifestData.slots.lobby[0].volume;
  assert.equal(lobbyLoop.output.gain.value, lobbyVolume, 'fade to the lobby trim');
  assert.equal(lobbyLoop.loopEnd, 7680000 / 48000);
  assert.equal(lobbyLoop.onended, null);
  assert.equal(menu.stopped, true);
  cue('Lobby');
  await flush();
  assert.equal(env.createdSources.at(-1), lobbyLoop);
  cue('Menu');
  await flush();
  assert.equal(lobbyLoop.stopped, true);
  assert.equal(env.createdSources.at(-1).output.gain.value, 1, 'lobby trim must not affect the menu');
  assert.equal(snapshot().musicTrack, manifestData.slots.menu[0].clip_id);
  cue('Silent');
  cue('Lobby');
  await flush();
  const waiting = env.createdSources.at(-1);
  assert.equal(waiting.output.gain.value, lobbyVolume, 'immediate start also honors the trim');
  assert.equal(snapshot().musicDecoded, 2, 're-entering the lobby should reuse its buffer');
  cue('Match');
  await flush();
  assert.equal(waiting.stopped, true);
  assert.equal(env.createdSources.at(-1).output.output.output.gain.value, 1, 'match music keeps its own volume');
  assert.equal(snapshot().musicSlot, 'match');
  assert.ok(manifestData.slots.match.some((track) => track.clip_id === snapshot().musicTrack));
  assert.equal(snapshot().errors, 0);
  cue('Silent');
  console.log('pass Test 1c: lobby cancel, uninterrupted lobby loop, menu return, match handoff');
}

// --- Test 1d: one stinger per result, not a playlist or a loop.
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=results`);
  mod.audio_init('[]', '[]');
  async function cue(state) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
    return env.createdSources.at(-1);
  }
  const snapshot = () => JSON.parse(window.__artificers_audio.snapshot());
  await cue('Menu');
  for (const [state, id] of [
    ['Victory', 'STG_04_Victory_Ancient_Ruin_Triumph'],
    ['Defeat', 'STG_05_Defeat_Hollow_Brass_Dusk'],
  ]) {
    const match = await cue('Match');
    const slot = state.toLowerCase();
    const [track] = manifestData.slots[slot];
    assert.equal(manifestData.slots[slot].length, 1);
    assert.equal(track.one_shot, true);
    const sting = await cue(state);
    assert.equal(snapshot().musicTrack, id);
    assert.ok(env.fetchLog.at(-1).endsWith(`/${track.audio}`));
    assert.equal(match.stopped, true);
    assert.equal(sting.loop, false);
    assert.equal(await cue(state), sting);
    const starts = env.createdSources.length;
    sting.onended();
    env.resumeContext();
    await cue(state);
    assert.equal(env.createdSources.length, starts, 'finished stinger must not replay');
    assert.equal(snapshot().musicTrack, null);
    assert.equal(snapshot().musicSlot, slot);
    assert.equal(sting.buffer, null);
    await cue('Match');
    const next = await cue(state);
    assert.notEqual(next, sting, 'next match can play the same result again');
    const lateEnd = next.onended;
    await cue('Menu');
    lateEnd();
    assert.equal(snapshot().musicTrack, manifestData.slots.menu[0].clip_id);
  }
  assert.equal(snapshot().errors, 0);
  await cue('Silent');
  console.log('pass Test 1d: victory and defeat play once, stay silent on resume, and re-arm next match');
}

// Practice supplies the exploration track independently of the screen director.
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=practice`);
  mod.audio_init('[]', '[]');
  const cue = async (state) => {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
  };
  const snap = () => JSON.parse(window.__artificers_audio.snapshot());
  await cue('Menu');
  mod.audio_practice(true);
  await cue('Match');
  assert.equal(snap().musicSlot, 'exploration');
  const trail = env.createdSources.at(-1);
  await cue('Menu');
  assert.equal(env.createdSources.at(-1), trail, 'Practice owns the sound until exit');
  mod.audio_practice(false);
  await flush();
  assert.equal(snap().musicTrack, manifestData.slots.menu[0].clip_id);
  assert.equal(trail.stopped, true);
  await cue('Lobby');
  assert.equal(snap().musicSlot, 'lobby');
  await cue('Match');
  await cue('Victory');
  env.createdSources.at(-1).onended();
  mod.audio_practice(true);
  await flush();
  assert.equal(snap().musicSlot, 'exploration');
  assert.ok(manifestData.slots.exploration.some(t => t.clip_id === snap().musicTrack));
  await cue('Menu');
  mod.audio_practice(false);
  await flush();
  assert.equal(snap().musicTrack, manifestData.slots.menu[0].clip_id);
  assert.equal(snap().errors, 0);
  await cue('Silent');
  console.log('pass Practice uses exploration and restores the Lab loop, including after a result');
}

// The Practice crossfade: the two tracks change together, at a constant total power.
{
  const env = makeFakeAudioEnv({ initialBootPreload: true });
  const mod = await import(`${audioJsUrl}?test=practice-crossfade`);
  mod.audio_init('[]', '[]');
  const cue = async (state) => {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
  };
  const practice = async (active) => { mod.audio_practice(active); await flush(); };
  const level = (source) => source.output.gain;
  const checkCrossfade = (oldSource, newSource, label) => {
    const down = level(oldSource).curves.at(-1);
    const up = level(newSource).curves.at(-1);
    assert.ok(down && up, `${label}: smooth curves`);
    assert.equal(down.t, up.t, `${label}: both fades start together`);
    assert.equal(up.seconds, 2.5, `${label}: new track`);
    assert.equal(down.seconds, up.seconds, `${label}: both fades end together`);
    assert.ok(up.values.every((v, i) => Math.abs(v ** 2 + down.values[i] ** 2 - 1) < 1e-6),
      `${label}: constant power`);
    assert.deepEqual([up.values[0], up.values.at(-1)], [0, 1]);
    assert.deepEqual([down.values[0], down.values.at(-1)], [1, 0]);
    for (const { values } of [down, up]) {
      const steps = values.slice(1).map((v, i) => Math.abs(v - values[i]));
      const middle = steps[Math.floor(steps.length / 2)];
      assert.ok(steps[0] < middle / 4 && steps.at(-1) < middle / 4, `${label}: smooth at each end`);
      const rising = values.at(-1) > values[0];
      assert.ok(values.every((v, i) => i === 0 || (rising ? v >= values[i - 1] : v <= values[i - 1])));
    }
  };
  await cue('Menu');
  const lab = env.createdSources.at(-1);
  await practice(true);
  const zone = env.createdSources.at(-1);
  assert.equal(JSON.parse(window.__artificers_audio.snapshot()).musicTrack, 'MUS_04_Sandbox_Practice_Zone_Loop');
  assert.equal(zone.loop, true);
  assert.equal(Math.round(zone.loopEnd * 48000), 8013913, 'loop at the full bounce length');
  checkCrossfade(lab, zone, 'Lab to Practice');

  // A quick exit must not cut a track that is still audible.
  lab.stopped = false;
  await practice(false);
  const labAgain = env.createdSources.at(-1);
  checkCrossfade(zone, labAgain, 'Practice to Lab');
  assert.equal(level(lab).ramps.at(-1).v, 0, 'the first track fades out');
  assert.ok(level(lab).ramps.at(-1).t > 0);

  // Other changes keep the standard crossfade.
  await cue('Crafting');
  const workshop = env.createdSources.at(-1);
  assert.equal(level(workshop).curves.length, 0);
  assert.deepEqual(level(workshop).ramps, [{ v: 1, t: 1.2 }]);
  assert.deepEqual(level(labAgain).ramps.at(-1), { v: 0, t: 1.2 });
  assert.equal(JSON.parse(window.__artificers_audio.snapshot()).errors, 0);
  await cue('Silent');
  console.log('pass Practice crossfade: same time, constant power, smooth, both directions');
}

// --- Test 2: LRU cap eviction + natural track completion rotation.
{
  const env = makeFakeAudioEnv({ initialBootPreload: false });
  const mod = await import(`${audioJsUrl}?test=lru-eviction`);
  mod.audio_init('[]', '[]');
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Menu', transpose: 0 } }]));
  await flush();

  let snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  assert.equal(manifestData.slots.menu.length, 1);
  assert.equal(snap.musicTrack, 'MUS_01_Main_Menu_Moonlit_Tower_Loop');
  assert.ok(env.fetchLog.at(-1).endsWith(`/${snap.musicTrack}.opus`));
  const opus = await readFile(join(repo, 'web/music', manifestData.slots.menu[0].audio));
  assert.equal(opus.toString('ascii', 0, 4), 'OggS');
  assert.equal(opus.toString('ascii', 27 + opus[26], 35 + opus[26]), 'OpusHead');
  const menu = env.createdSources.at(-1);
  assert.equal(menu.loop, true);
  assert.equal(menu.loopEnd, 4850526 / 48000, 'loop at the full bounce length');
  assert.equal(menu.onended, null, 'no playlist advance on a loop');
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Menu', transpose: 0 } }]));
  await flush();
  assert.equal(env.createdSources.at(-1), menu, 'repeated menu cues must not restart the loop');
  assert.equal(snap.musicDecoded, 1);

  // Use the reserve tracks as a playlist, because each shipped slot has one track.
  const shippedExploration = manifestData.slots.exploration;
  manifestData.slots.exploration = manifestData.slots.exploration_reserve;
  mod.audio_practice(true);
  await flush();
  assert.equal(menu.stopped, true, 'slot change must schedule a stop for the loop');
  const seenTracks = new Set([JSON.parse(window.__artificers_audio.snapshot()).musicTrack]);
  const trackCount = manifestData.slots.exploration.length;
  assert.ok(trackCount > 1);
  for (let i = 1; i < trackCount; i++) {
    const activeSrc = env.createdSources.at(-1);
    assert.equal(activeSrc.loop, false);
    assert.ok(activeSrc && typeof activeSrc.onended === 'function', 'active music source should expose onended');
    activeSrc.onended();
    await flush();
    snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
    seenTracks.add(snap.musicTrack);
    assert.ok(snap.musicCacheSize <= snap.musicCacheMax, `cacheSize exceeded cap ${snap.musicCacheMax}: ${snap.musicCacheSize}`);
  }
  assert.equal(seenTracks.size, trackCount, 'natural advance should rotate through the playlist');
  manifestData.slots.exploration = shippedExploration;
  mod.audio_practice(false);
  await flush();

  const otherStates = ['Crafting', 'SuddenDeath', 'Victory', 'Defeat'];
  for (const state of otherStates) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
    snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
    assert.ok(snap.musicCacheSize <= snap.musicCacheMax, `cacheSize exceeded cap ${snap.musicCacheMax} on ${state}: ${snap.musicCacheSize}`);
  }

  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  assert.equal(snap.musicCacheSize, snap.musicCacheMax, 'cache should fill to exactly its cap');
  const total = 1 + trackCount + otherStates.length;
  assert.equal(snap.musicDecoded, total + 2, 'the layered match track has three files');
  assert.equal(snap.musicCacheEvictions, total - snap.musicCacheMax);
  assert.equal(snap.errors, 0);

  // Re-entering a recently visited slot (Victory, still cached) must hit cache with 0 fetches/decodes.
  const decodedBefore = snap.musicDecoded;
  const fetchesBefore = env.audioFetchCount();
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Victory', transpose: 0 } }]));
  await flush();
  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  assert.equal(snap.musicDecoded, decodedBefore, 'recent slot Victory must hit LRU cache');
  assert.equal(env.audioFetchCount(), fetchesBefore, 'recent slot Victory must not re-fetch');
  assert.equal(snap.errors, 0);

  mod.audio_apply(JSON.stringify([{ Music: { state: 'Silent', transpose: 0 } }]));
  console.log(
    `pass Test 2: menu loop & LRU — rotated=${seenTracks.size}/${trackCount}, decoded=${snap.musicDecoded}, ` +
    `cacheSize=${snap.musicCacheSize}/${snap.musicCacheMax}, evictions=${snap.musicCacheEvictions}, errors=${snap.errors}`,
  );
}

// --- Test 2b: touch / low-memory devices keep at most 2 decoded tracks (~110 MiB, what a crossfade
// already holds), so a phone never pins 3+ tracks of PCM on top of the game's WASM heap.
{
  makeFakeAudioEnv({ initialBootPreload: false });
  globalThis.matchMedia = (q) => ({ matches: q === '(pointer: coarse)' });
  const mod = await import(`${audioJsUrl}?test=touch-cap`);
  delete globalThis.matchMedia;
  mod.audio_init('[]', '[]');
  for (const state of ['Menu', 'Crafting', 'Match', 'Victory', 'Menu', 'Crafting']) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
    const snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
    assert.equal(snap.musicCacheMax, 2, 'touch devices cap the cache at 2 tracks');
    assert.ok(snap.musicCacheSize <= 2, `touch cache size ${snap.musicCacheSize} on ${state}`);
    assert.equal(snap.errors, 0);
  }
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Silent', transpose: 0 } }]));
  console.log('pass Test 2b: touch devices cap decoded music at 2 tracks');
}

// --- Layered battle track: one clock, gains only.
{
  const [track] = manifestData.slots.match;
  assert.deepEqual(track.layers.map((l) => l.role), ['calm', 'active', 'critical']);
  // Every shipped layer set: three roles, and files that all last exactly `duration_s`.
  for (const { clip_id: id, duration_s: seconds, layers } of allTracks.filter((t) => t.layers)) {
    assert.deepEqual(layers.map((l) => l.role), ['calm', 'active', 'critical'], id);
    for (const { audio } of layers) {
      // Ogg: last granule position minus the pre-skip is the frame count.
      const ogg = await readFile(join(repo, 'web/music', audio));
      const head = ogg.indexOf('OpusHead');
      const last = ogg.lastIndexOf('OggS');
      const frames = Number(ogg.readBigUInt64LE(last + 6)) - ogg.readUInt16LE(head + 10);
      assert.equal(frames, Math.round(seconds * 48000), `${audio} frame count`);
    }
  }

  const env = makeFakeAudioEnv();
  const mod = await import(`${audioJsUrl}?test=layers`);
  mod.audio_init('[]', '[]');
  const send = async (...cmds) => { mod.audio_apply(JSON.stringify(cmds)); await flush(); };
  const music = (state) => ({ Music: { state, transpose: 0 } });
  const level = (intensity) => ({ MusicIntensity: { intensity } });
  const snap = () => JSON.parse(window.__artificers_audio.snapshot());

  await send(level('Calm'), music('Match'));
  const layers = env.createdSources.slice(-3);
  const gains = () => layers.map((s) => s.output.gain.value);
  assert.equal(new Set(layers.map((s) => s.startTime)).size, 1, 'one start time');
  assert.equal(new Set(layers.map((s) => s.loopEnd)).size, 1, 'one loop end');
  assert.ok(layers.every((s) => s.loop));
  assert.equal(new Set(layers.map((s) => s.output.output)).size, 1, 'one filter for all layers');
  const lowpass = layers[0].output.output;
  assert.equal(lowpass.type, 'lowpass');
  assert.deepEqual(gains(), [1, 0, 0]);
  const muffled = lowpass.frequency.value;
  assert.ok(muffled < 5000, 'the track is muffled on the turn of another player');

  const starts = env.createdSources.length;
  await send(level('Active'));
  assert.deepEqual(gains(), [1, 1, 0]);
  assert.equal(layers[1].output.gain.ramps.at(-1).t, 1.5, 'increase in 1.5 s');
  assert.deepEqual(lowpass.frequency.ramps.at(-1), { v: 20000, t: 1.5 }, 'the filter opens');
  await send(level('Critical'));
  assert.deepEqual(gains(), [1, 1, 1]);
  assert.equal(lowpass.frequency.ramps.length, 1, 'low health keeps the filter open');
  await send(music('SuddenDeath'));
  await send(level('Calm'));
  assert.deepEqual(gains(), [1, 0, 0]);
  assert.equal(layers[2].output.gain.ramps.at(-1).t, 2.5, 'decrease in 2.5 s');
  assert.deepEqual(lowpass.frequency.ramps.at(-1), { v: muffled, t: 2.5 }, 'the filter closes');
  assert.equal(env.createdSources.length, starts, 'no restart, also not at sudden death');
  assert.equal(snap().musicIntensity, 'Calm');
  assert.deepEqual(snap().musicLayers, { calm: 1, active: 0, critical: 0 });
  assert.equal(snap().errors, 0);
  await send(music('Silent'));
  assert.ok(layers.every((s) => s.stopped));

  // Full mixes: one layer at a time, with equal fade times.
  track.layer_mode = 'exclusive';
  await send(level('Active'), music('Match'));
  const mixes = env.createdSources.slice(-3);
  assert.deepEqual(mixes.map((s) => s.output.gain.value), [0, 1, 0], 'starts at the intensity');
  await send(level('Critical'));
  assert.deepEqual(mixes.map((s) => s.output.gain.value), [0, 0, 1]);
  assert.equal(mixes[1].output.gain.ramps.at(-1).t, 1.5);
  await send(music('Silent'));
  track.layer_mode = 'additive';

  // One missing layer: the procedural score, never a partial set.
  const broken = makeFakeAudioEnv({ failUrl: track.layers[2].audio });
  const failed = await import(`${audioJsUrl}?test=layers-failed`);
  failed.audio_init('[]', '[]');
  failed.audio_apply(JSON.stringify([music('Match')]));
  await flush();
  assert.equal(broken.createdSources.length, 0);
  assert.equal(snap().musicFallback, true);
  console.log('pass Layers: one clock, additive and exclusive gains, sudden death, failed layer');
}

// --- Battle music per map.
{
  // Shipped entries: each key is a built-in map, and each value is a track in the manifest.
  for (const [map, ids] of Object.entries(manifestData.match_by_map)) {
    await access(join(repo, 'content/levels', `${map}.png`));
    for (const id of [ids].flat()) {
      assert.ok(allTracks.some((t) => t.clip_id === id), `${map}: no track ${id} in the manifest`);
    }
  }

  // The shipped map music, on all built-in maps.
  {
    makeFakeAudioEnv();
    const mod = await import(`${audioJsUrl}?test=shipped-maps`);
    mod.audio_init('[]', '[]');
    const heard = {};
    // Beside the maps lie their falling pieces and an older version (`_v44`) for old replays.
    const files = (await readdir(join(repo, 'content/levels'))).filter((f) => /^[a-z_]+\.png$/.test(f));
    assert.equal(files.length, 15);
    for (const file of files) {
      const map = file.replace(/\.png$/, '');
      mod.audio_apply(JSON.stringify([{ MusicMap: { map } }, { Music: { state: 'Match', transpose: 0 } }]));
      await flush();
      const snap = JSON.parse(window.__artificers_audio.snapshot());
      assert.equal(snap.errors, 0);
      assert.deepEqual(snap.musicLayers, { calm: 1, active: 0, critical: 0 });
      (heard[snap.musicTrack] ??= []).push(map);
    }
    assert.deepEqual(heard.BAT_02_Crucible_of_the_Ancients, ['volcanic_forge']);
    assert.deepEqual(heard.BAT_03_Bell_Tower_Foundry, ['belltower_foundry']);
    assert.equal(heard.BAT_01_Whispering_Lake_Canopy.length, 13);
    mod.audio_apply(JSON.stringify([{ Music: { state: 'Silent', transpose: 0 } }]));
  }

  const shipped = manifestData.match_by_map;
  const [canopy] = manifestData.slots.match;
  const reserve = manifestData.slots.match_reserve.filter((t) => t.audio).map((t) => t.clip_id);
  manifestData.match_by_map = {
    cinder_rail: reserve[0],
    powder_mill: reserve.slice(1),
    helix_laboratory: 'no_such_track',
  };
  const env = makeFakeAudioEnv();
  const mod = await import(`${audioJsUrl}?test=maps`);
  mod.audio_init('[]', '[]');
  const snap = () => JSON.parse(window.__artificers_audio.snapshot());
  const start = async (map, state = 'Match') => {
    mod.audio_apply(JSON.stringify([{ MusicMap: { map } }, { Music: { state, transpose: 0 } }]));
    await flush();
    return snap().musicTrack;
  };
  // The first match starts before the manifest arrives.
  assert.equal(await start('cinder_rail'), reserve[0]);
  assert.equal(snap().musicSlot, 'match');
  assert.equal(snap().musicLayers, null, 'a track with one file has no layers');
  const playing = env.createdSources.at(-1);
  await start('cinder_rail', 'SuddenDeath');
  assert.equal(env.createdSources.at(-1), playing, 'sudden death keeps the track of the map');

  // From one match directly to the next, with a list, then with the default.
  assert.ok(reserve.slice(1).includes(await start('powder_mill')));
  assert.equal(playing.stopped, true);
  for (const map of ['mossfall_vale', null, 'helix_laboratory', 'constructor']) {
    assert.equal(await start(map), canopy.clip_id, `default music for ${map}`);
  }
  assert.equal(snap().errors, 0);
  assert.equal(snap().musicFallback, false);
  await start(null, 'Silent');
  manifestData.match_by_map = shipped;
  console.log('pass Maps: own track, list, default, unknown track, start before the manifest');
}

// --- Several looping battle tracks: each match gets the next one, and it stays for the match.
{
  const shipped = { match: manifestData.slots.match, byMap: manifestData.match_by_map };
  const loops = ['a', 'b', 'c'].map((id) => ({
    ...manifestData.slots.lobby[0], clip_id: `loop_${id}`, audio: `loop_${id}.opus`,
  }));
  manifestData.slots.match = loops;
  manifestData.match_by_map = { cinder_rail: ['loop_a', 'loop_b'] };
  const env = makeFakeAudioEnv();
  const mod = await import(`${audioJsUrl}?test=rotation`);
  mod.audio_init('[]', '[]');
  const snap = () => JSON.parse(window.__artificers_audio.snapshot());
  const cue = async (state, map = null) => {
    mod.audio_apply(JSON.stringify([{ MusicMap: { map } }, { Music: { state, transpose: 0 } }]));
    await flush();
    return snap().musicTrack;
  };
  for (const [map, count] of [[null, 3], ['cinder_rail', 2]]) {
    const heard = [];
    for (let i = 0; i < count * 3; i++) {
      const track = await cue('Match', map);
      const starts = env.createdSources.length;
      assert.equal(await cue('SuddenDeath', map), track, 'one track for the whole match');
      assert.equal(env.createdSources.length, starts);
      assert.notEqual(track, heard.at(-1), 'the next match gets a different track');
      heard.push(track);
      await cue('Victory', map);
    }
    for (let i = 0; i < heard.length; i += count) {
      assert.equal(new Set(heard.slice(i, i + count)).size, count, 'each track plays once per round');
    }
  }
  assert.equal(snap().errors, 0);
  await cue('Silent');
  manifestData.slots.match = shipped.match;
  manifestData.match_by_map = shipped.byMap;
  console.log('pass Rotation: a new battle track for each match, none skipped or repeated');
}

// --- Test 3: web/index.html boot preload picks deterministic / cached-first menu track on warm reload.
{
  const scriptMatches = [...indexHtml.matchAll(/<script>([\s\S]*?)<\/script>/g)];
  const preloadScript = scriptMatches.map((m) => m[1]).find((s) => s.includes('__artificers_music_preload'));
  assert.ok(preloadScript, 'web/index.html should contain __artificers_music_preload inline script');

  const sharedSession = makeStorage();
  const sharedLocal = makeStorage();

  // `begin` is what tells the page that the game file is in: its own event, or the running game.
  async function runBootPreload(randomValue, begin = (w) => w.listeners['artificers-downloaded']()) {
    const fetched = [];
    const listeners = {};
    const ctx = vm.createContext({
      URL,
      Math: { ...Math, random: () => randomValue },
      document: { baseURI: 'https://artificers.example/' },
      window: { sessionStorage: sharedSession, localStorage: sharedLocal, listeners, addEventListener: (name, f) => { listeners[name] = f; } },
      fetch: async (url) => {
        const href = String(url);
        fetched.push(href);
        if (href.endsWith('/music/manifest.json?score=3')) {
          return { ok: true, json: async () => manifestData };
        }
        return { ok: true, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4]).buffer };
      },
    });
    vm.runInContext(preloadScript, ctx);
    await new Promise((r) => setTimeout(r, 5));
    assert.equal(fetched.filter(isMusicUrl).length, 0, 'the music may not share the line with the game file');
    begin(ctx.window);
    const pre = await ctx.window.__artificers_music_preload.menuTrack;
    return { pre, fetched };
  }

  const cold = await runBootPreload(0.99);
  assert.ok(cold.pre && cold.pre.track, 'cold boot preload should resolve a menu track');
  const expectedPrimary = manifestData.slots.menu.find((t) => t.saved).clip_id;
  assert.equal(cold.pre.track.clip_id, expectedPrimary, 'cold boot should pick deterministic primary keeper');
  assert.equal(sharedSession.getItem('artificers.boot_menu_track.v1'), expectedPrimary);

  // A page that missed its own event still gets music once the game runs.
  const late = await runBootPreload(0.5, (w) => w.__artificers_music_preload.start());
  assert.equal(late.fetched.filter(isMusicUrl).length, 1);

  // 5 warm reloads with varying Math.random() must ALWAYS pick the exact same cached track!
  for (const r of [0.0, 0.25, 0.5, 0.75, 0.99]) {
    const warm = await runBootPreload(r);
    assert.equal(warm.pre.track.clip_id, expectedPrimary, `warm reload (r=${r}) drifted from cached track`);
  }

  // Returning players may still have a retired menu track cached.
  sharedSession.setItem('artificers.boot_menu_track.v1', 'b04__01_overgrown_rune_pulse_2m_s311');
  const customWarm = await runBootPreload(0.1);
  assert.equal(customWarm.pre.track.clip_id, expectedPrimary);
  assert.equal(sharedSession.getItem('artificers.boot_menu_track.v1'), expectedPrimary);

  console.log(
    `pass Test 3: web/index.html warm-reload boot track — primary=${expectedPrimary}, 5/5 warm reloads identical, ` +
    'retired track replaced',
  );
}

// --- Test 4: on a slow line the Lab's picture waits for the music, and doesn't depend on it.
{
  const source = await readFile(join(repo, 'crates/client/src/hub/picture.js'), 'utf8');
  for (const [what, menuTrack, wait] of [['music', 'later', true], ['music that failed', 'fails', true], ['no music', null, false], ['a normal line', 'later', false]]) {
    const fetched = [], listeners = {};
    let finish, fail;
    const music = new Promise((ok, no) => { finish = ok; fail = no; });
    music.catch(() => {});
    const page = {
      URL, Promise, Error, String, setTimeout: () => {}, performance: { now: () => (what === 'a normal line' ? 8_000 : 13_000) },
      document: { baseURI: 'https://artificers.example/' },
      window: { __artificers_music_preload: menuTrack && { menuTrack: music }, addEventListener: (name, f) => { listeners[name] = f; } },
      fetch: async (url) => { fetched.push(String(url)); return { ok: true, blob: async () => 'blob' }; },
      createImageBitmap: async (blob) => blob,
    };
    vm.runInNewContext(source.replace('export async', 'async') + '\nwindow.load = picture_load;', page);
    listeners['artificers-downloaded']();
    await new Promise((r) => setTimeout(r, 5));
    assert.equal(fetched.length, wait ? 0 : 1, `${what}: asked too early or not at all`);
    menuTrack === 'fails' ? fail(Error('gone')) : finish();
    assert.equal(await new Promise((ok) => page.window.load(ok, ok)), 'blob', what);
    assert.equal(fetched.length, 1, `${what}: one download`);
  }
  console.log("pass Test 4: on a slow line the Lab's picture is asked for after the music");
}

process.exit(0);
