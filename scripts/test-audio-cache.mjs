#!/usr/bin/env node
// Permanent unit test for QA-Perf-Wasm P1-3:
//   1. Bounded in-memory decoded AudioBuffer LRU cache in crates/client/src/audio.js (3 tracks on
//      desktop, 2 on touch/low-memory devices, plus a byte budget): once warm, repeated
//      Menu <-> Crafting <-> Match transitions perform 0 extra fetches and 0 re-decodes.
//   2. LRU eviction enforces the cap while natural track completion still rotates tracks.
//   3. Deterministic / cached-first boot menu track selection in web/index.html across warm reloads.
//
// Zero npm dependencies; runs directly under Node >= 20 (`node scripts/test-audio-cache.mjs`).

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import vm from 'node:vm';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const manifestPath = join(repo, 'web/music/manifest.json');
const indexHtmlPath = join(repo, 'web/index.html');
const audioJsUrl = pathToFileURL(join(repo, 'crates/client/src/audio.js')).href;

const manifestData = JSON.parse(await readFile(manifestPath, 'utf8'));
const indexHtml = await readFile(indexHtmlPath, 'utf8');

function makeStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => { map.set(String(k), String(v)); },
    removeItem: (k) => { map.delete(String(k)); },
    clear: () => { map.clear(); },
  };
}

function makeFakeAudioEnv({ initialBootPreload = false, sessionStorage = makeStorage(), localStorage = makeStorage() } = {}) {
  const fetchLog = [];
  let decodeCount = 0;
  const createdSources = [];
  const listeners = new Map();

  class FakeAudioParam {
    constructor(v = 1) { this.value = v; }
    setValueAtTime(v) { this.value = v; }
    setTargetAtTime(v) { this.value = v; }
    linearRampToValueAtTime(v) { this.value = v; }
    exponentialRampToValueAtTime(v) { this.value = v; }
    cancelScheduledValues() {}
  }

  class FakeNode {
    connect(dst) { return dst; }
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
    start() { this.started = true; createdSources.push(this); }
    stop() { this.stopped = true; }
  }

  class FakeAudioContext {
    constructor() {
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
        duration: 120,
        numberOfChannels: 2,
        sampleRate: 48000,
      };
    }
  }

  const fakeFetch = async (url) => {
    const href = String(url);
    fetchLog.push(href);
    if (href.endsWith('/music/manifest.json')) {
      return { ok: true, status: 200, json: async () => manifestData };
    }
    if (href.endsWith('.m4a')) {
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
    const manifestUrl = new URL('music/manifest.json', 'https://artificers.example/');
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
    getDecodeCount: () => decodeCount,
    createdSources,
    audioFetchCount: () => fetchLog.filter((u) => u.endsWith('.m4a')).length,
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
  const firstLap = cap >= 4 ? 4 : 5;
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
    assert.equal(env.audioFetchCount(), warmFetches, `.m4a fetches must stay ${warmFetches} (got ${env.audioFetchCount()})`);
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

// --- Test 2: LRU cap eviction + natural track completion rotation.
{
  const env = makeFakeAudioEnv({ initialBootPreload: false });
  const mod = await import(`${audioJsUrl}?test=lru-eviction`);
  mod.audio_init('[]', '[]');
  mod.audio_apply(JSON.stringify([{ Music: { state: 'Menu', transpose: 0 } }]));
  await flush();

  let snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  const firstMenuTrack = snap.musicTrack;
  assert.equal(snap.musicDecoded, 1);

  // Trigger natural track completion (`onended`) twice on Menu -> must rotate to different tracks!
  const seenMenuTracks = new Set([firstMenuTrack]);
  for (let i = 0; i < 3; i++) {
    const activeSrc = env.createdSources.at(-1);
    assert.ok(activeSrc && typeof activeSrc.onended === 'function', 'active music source should expose onended');
    activeSrc.onended();
    await flush();
    snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
    seenMenuTracks.add(snap.musicTrack);
    assert.ok(snap.musicCacheSize <= snap.musicCacheMax, `cacheSize exceeded cap ${snap.musicCacheMax}: ${snap.musicCacheSize}`);
  }
  assert.equal(seenMenuTracks.size, 4, `natural advance should rotate through all 4 menu tracks (saw ${seenMenuTracks.size})`);

  // Visit Match, Crafting, SuddenDeath, Victory, Defeat -> 9 total distinct tracks decoded, cache at its cap.
  for (const state of ['Match', 'Crafting', 'SuddenDeath', 'Victory', 'Defeat']) {
    mod.audio_apply(JSON.stringify([{ Music: { state, transpose: 0 } }]));
    await flush();
    snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
    assert.ok(snap.musicCacheSize <= snap.musicCacheMax, `cacheSize exceeded cap ${snap.musicCacheMax} on ${state}: ${snap.musicCacheSize}`);
  }

  snap = JSON.parse(globalThis.window.__artificers_audio.snapshot());
  assert.equal(snap.musicCacheSize, snap.musicCacheMax, 'cache should fill to exactly its cap');
  assert.equal(snap.musicDecoded, 9, 'expected 4 menu + 5 other slot tracks decoded');
  assert.equal(snap.musicCacheEvictions, 9 - snap.musicCacheMax, '9 distinct tracks should evict all but the cap');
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
    `pass Test 2: LRU cap & natural rotation — menuRotated=${seenMenuTracks.size}/4, decoded=${snap.musicDecoded}, ` +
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

// --- Test 3: web/index.html boot preload picks deterministic / cached-first menu track on warm reload.
{
  const scriptMatches = [...indexHtml.matchAll(/<script>([\s\S]*?)<\/script>/g)];
  const preloadScript = scriptMatches.map((m) => m[1]).find((s) => s.includes('__artificers_music_preload'));
  assert.ok(preloadScript, 'web/index.html should contain __artificers_music_preload inline script');

  const sharedSession = makeStorage();
  const sharedLocal = makeStorage();

  async function runBootPreload(randomValue) {
    const fetched = [];
    const ctx = vm.createContext({
      URL,
      Math: { ...Math, random: () => randomValue },
      document: { baseURI: 'https://artificers.example/' },
      window: { sessionStorage: sharedSession, localStorage: sharedLocal },
      fetch: async (url) => {
        const href = String(url);
        fetched.push(href);
        if (href.endsWith('/music/manifest.json')) {
          return { ok: true, json: async () => manifestData };
        }
        return { ok: true, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4]).buffer };
      },
    });
    vm.runInContext(preloadScript, ctx);
    const pre = await ctx.window.__artificers_music_preload.menuTrack;
    return { pre, fetched };
  }

  const cold = await runBootPreload(0.99);
  assert.ok(cold.pre && cold.pre.track, 'cold boot preload should resolve a menu track');
  const expectedPrimary = manifestData.slots.menu.find((t) => t.saved).clip_id;
  assert.equal(cold.pre.track.clip_id, expectedPrimary, 'cold boot should pick deterministic primary keeper');
  assert.equal(sharedSession.getItem('artificers.boot_menu_track.v1'), expectedPrimary);

  // 5 warm reloads with varying Math.random() must ALWAYS pick the exact same cached track!
  for (const r of [0.0, 0.25, 0.5, 0.75, 0.99]) {
    const warm = await runBootPreload(r);
    assert.equal(warm.pre.track.clip_id, expectedPrimary, `warm reload (r=${r}) drifted from cached track`);
  }

  // If sessionStorage prefers another valid menu track, warm reload honors it.
  const altTrack = manifestData.slots.menu[1].clip_id;
  sharedSession.setItem('artificers.boot_menu_track.v1', altTrack);
  const customWarm = await runBootPreload(0.1);
  assert.equal(customWarm.pre.track.clip_id, altTrack, 'warm reload should honor cached sessionStorage track');

  console.log(
    `pass Test 3: web/index.html warm-reload boot track — primary=${expectedPrimary}, 5/5 warm reloads identical, ` +
    `cached-override=${altTrack}`,
  );
}

process.exit(0);
