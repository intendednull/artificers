// Procedural WebAudio backend + streamed soundtrack (tech §11.2, UA §2.1, Music-1).
// Every decision (which sound, caps, stealing, ducking, panning, attenuation, music state) is
// the Rust director's; this file plays `audio::AudioCommand`s (JSON) by synthesising the
// `content/audio.ron` patches and streaming `music/manifest.json` tracks via fetch +
// decodeAudioData + AudioBufferSourceNode through deck gain -> musicGain -> Music -> Master -> limiter.
//
// The AudioContext is created at app startup so returning players with autoplay permission hear
// menu music immediately and first-time players have the initial menu track fetched and decoded
// before their very first tap/keypress (Audio-Polish). Until the context is running, one-shots
// are dropped and non-suppressed loops wait for unlock.
//
// QA: window.__artificers_audio — live voices, recent commands, play counts, context state,
// musicSlot, musicTrack, musicManifest, musicDecoded, resumeAttempted, preloadedSlot,
// preloadedTrack, immediateStarts, suppressedActive, suppressedStarted.
// `?audiolog=1` also prints a one-line summary to the console every second.

let patches = {};
let tones = [];
let ctx = null;
const bus = {}; // Master / Music / Ambience / Sfx / Ui -> { gain, rev }
const level = { Master: 1, Music: 1, Ambience: 1, Sfx: 1, Ui: 1 };
const voices = new Map(); // director voice id -> { patch, looping, gain, pan, bus, variant, node }
let noise = null;
let clicks = null;
// The clips of the composed element sounds: name -> { buffer, loopStart, loopEnd }.
const clips = new Map();
let clipNames = [];
let clipsRequested = false;

// Streamed soundtrack state (Music-1 / Audio-Polish).
// Both synthesized ambience beds and procedural score patches are suppressed whenever real
// streamed music is loading or playing (restored only on offline/fetch/decode fallback).
const AMBIENCE_BED_PATCHES = new Set([
  'rain',
  'cellar_wind',
]);
const SCORE_PATCHES = new Set([
  'drone_menu',
  'match_pulse',
  'sd_bed',
  'chord_swell',
  'sting_victory',
  'sting_defeat',
  'sting_turn_intro',
]);
const SUPPRESSED_WITH_MUSIC_PATCHES = new Set([
  ...SCORE_PATCHES,
  ...AMBIENCE_BED_PATCHES,
]);
const SLOT_BY_STATE = {
  Silent: null,
  Menu: 'menu',
  Lobby: 'lobby',
  Crafting: 'crafting',
  Match: 'match',
  SuddenDeath: 'match', // the same track, with every layer
  Victory: 'victory',
  Defeat: 'defeat',
};
const MUSIC_GAIN_LEVEL = 0.50;
// Layer volumes [calm, active, critical] for each intensity. `additive` layers stack.
// `exclusive` layers are full mixes, and one sounds at a time.
const LAYER_ROLES = ['calm', 'active', 'critical'];
const LAYER_VOLUMES = {
  additive: { Calm: [1, 0, 0], Active: [1, 1, 0], Critical: [1, 1, 1] },
  exclusive: { Calm: [1, 0, 0], Active: [0, 1, 0], Critical: [0, 0, 1] },
};
const TRACK_CROSSFADE_S = 1.2;
// A change to or from Practice has a longer, smooth crossfade. TUNE(operator).
const PRACTICE_CROSSFADE_S = 2.5;
// A track that a second change interrupts during its fade becomes silent in this time.
const INTERRUPTED_FADE_S = 0.3;
const LAYER_INCREASE_S = 1.5;
const LAYER_DECREASE_S = 2.5;
// All layers must start in the same render block, so schedule them a little ahead.
const LAYER_START_DELAY_S = 0.05;
// While another player acts, a low-pass filter muffles the battle track. It opens on the local
// turn, at low health and in sudden death. TUNE(operator).
const CALM_LOWPASS_HZ = 1270;
const OPEN_LOWPASS_HZ = 20000;
let musicIntensity = 'Calm';

function lowpassTarget() {
  const hz = musicIntensity === 'Calm' ? CALM_LOWPASS_HZ : OPEN_LOWPASS_HZ;
  return Math.min(hz, ctx.sampleRate / 2);
}

function layerVolume(track, role) {
  const table = LAYER_VOLUMES[track.layer_mode] || LAYER_VOLUMES.additive;
  return table[musicIntensity][LAYER_ROLES.indexOf(role)] ?? 0;
}

// Changes only gains and the filter. The sources continue, so the layers stay synchronized.
function applyIntensity() {
  dbg.musicIntensity = musicIntensity;
  const deck = activeDeck;
  if (!ctx || !deck || !deck.track.layers) return;
  const t = ctx.currentTime;
  for (const layer of deck.layers) {
    const target = layerVolume(deck.track, layer.role);
    if (target === layer.target) continue;
    const decrease = target < layer.target && deck.track.layer_mode !== 'exclusive';
    const current = layer.gain.gain.value;
    layer.target = target;
    layer.gain.gain.cancelScheduledValues(t);
    layer.gain.gain.setValueAtTime(current, t);
    layer.gain.gain.linearRampToValueAtTime(
      target, t + (decrease ? LAYER_DECREASE_S : LAYER_INCREASE_S));
  }
  dbg.musicLayers = layerTargets(deck);

  const hz = lowpassTarget();
  if (hz === deck.lowpassHz) return;
  const { frequency } = deck.lowpass;
  const current = frequency.value;
  const seconds = hz < deck.lowpassHz ? LAYER_DECREASE_S : LAYER_INCREASE_S;
  deck.lowpassHz = hz;
  frequency.cancelScheduledValues(t);
  frequency.setValueAtTime(current, t);
  // Pitch is logarithmic, so an exponential ramp gives an even change.
  frequency.exponentialRampToValueAtTime(hz, t + seconds);
  dbg.musicLowpassHz = hz;
}

function layerTargets(deck) {
  if (!deck.track.layers) return null;
  return Object.fromEntries(deck.layers.map((l) => [l.role, l.target]));
}

// An Opus track stays packed ("music in pieces"), so it takes a few MB here. Any other file is
// decoded whole, which is big: a 2.5 min stereo track is ~55 MiB of float32 PCM (48 kHz). The cache
// keeps the playing track plus the most recent other slot(s) so Menu <-> Crafting <-> Match hops
// skip the fetch + decode, but stays small on phones, where a tab is killed long before desktop:
// 2 tracks on low-memory or touch devices (no more than a crossfade already holds), 3 elsewhere.
// A byte budget backs the count up in case a track is unusually long.
const MUSIC_TRACK_BUDGET_BYTES = 64 * 1024 * 1024;
const MUSIC_BUFFER_CACHE_MAX = (() => {
  try {
    const nav = globalThis.navigator;
    const lowMem = nav && typeof nav.deviceMemory === 'number' && nav.deviceMemory <= 4;
    const touch = globalThis.matchMedia && globalThis.matchMedia('(pointer: coarse)').matches;
    return lowMem || touch ? 2 : 3;
  } catch (_) {
    return 2;
  }
})();
const MUSIC_CACHE_BUDGET_BYTES = MUSIC_BUFFER_CACHE_MAX * MUSIC_TRACK_BUDGET_BYTES;
const BOOT_MENU_TRACK_KEY = 'artificers.boot_menu_track.v1';
const UNLOCK_EVENTS = ['pointerdown', 'touchstart', 'keydown', 'touchend', 'click'];

let musicGain = null;
let manifestUrl = null;
let manifest = null;
let manifestState = 'loading'; // 'loading' | 'ready' | 'failed'
let streamFallback = false;
let desiredSlot = null;
let oneShotFinished = false; // A finished result stays silent through tab resume.
let sceneSlot = null;
let currentMap = null; // Id of a built-in map, or null for a player's own map.
let inPractice = false;

// `match_by_map` in the manifest gives a map its own battle music: one `clip_id`, or a list of
// them, from any slot. A map without an entry uses the `match` slot. Each map with an entry acts as
// a slot of its own (`match@<map>`), so a change of map changes the track.
const MAP_SLOT = 'match@';

function mapTracks(map) {
  const byMap = manifest && manifest.match_by_map;
  if (!map || !byMap || !Object.hasOwn(byMap, map)) return [];
  const all = Object.values(manifest.slots).flat();
  return [byMap[map]].flat().map((id) => all.find((t) => t.clip_id === id)).filter(Boolean);
}

function slotTracks(slot) {
  if (!manifest || !slot) return null;
  return slot.startsWith(MAP_SLOT) ? mapTracks(slot.slice(MAP_SLOT.length)) : manifest.slots[slot];
}

function slotName(slot) {
  return slot && slot.startsWith(MAP_SLOT) ? 'match' : slot;
}

function selectSlot() {
  let next = inPractice ? 'exploration' : sceneSlot;
  if (next === 'match' && mapTracks(currentMap).length > 0) next = MAP_SLOT + currentMap;
  if (next === desiredSlot) return false;
  desiredSlot = next;
  oneShotFinished = false;
  dbg.musicSlot = slotName(next);
  if (manifestState === 'ready' && streamFallback) {
    streamFallback = false;
    dbg.musicFallback = false;
    suppressProceduralBedsAndScore();
  }
  return true;
}

export function audio_practice(active) {
  inPractice = active;
  if (selectSlot()) syncMusic();
}
let activeDeck = null;   // { slot, track, layers: [{ role, source, gain, target }], lowpass, lowpassHz, gain, advanceTimer, cleanupTimer }
let outgoingDeck = null; // { layers, gain, cleanupTimer } — at most 1 outgoing during fade
let preloaded = null;    // { slot, track, buffers } — pre-decoded while suspended / before frame 1
let pendingAbort = null;
let pendingSlot = null;
let loadSeq = 0;
let unlockListenersArmed = false;
const bags = new Map();  // slot -> { queue: Track[], lastClipId: string | null }
// Bounded LRU cache of decoded tracks keyed by `trackKeyFor` (QA-Perf-Wasm P1-3). An entry is
// one AudioBuffer for each file of the track, so a layer set enters and leaves as a whole.
// Map iteration order is insertion order: oldest entry first, most-recently-used entry last.
const decodedCache = new Map();

const dbg = {
  ctx: 'none',
  started: 0,
  stopped: 0,
  stolen: 0,
  errors: 0,
  counts: {},
  last: [],
  music: 'Silent',
  musicSlot: null,
  musicMap: null,
  musicTrack: null,
  musicIntensity: 'Calm',
  musicLayers: null,
  musicLowpassHz: null,
  musicManifest: 'loading',
  musicDecoded: 0,
  musicFetches: 0,
  musicCacheSize: 0,
  musicCacheBytes: 0,
  musicCacheMax: MUSIC_BUFFER_CACHE_MAX,
  musicCacheHits: 0,
  musicCacheMisses: 0,
  musicCacheEvictions: 0,
  musicReserveS: null, // the least that was ever queued ahead, once it had been full
  musicGaps: 0,
  musicPieceErrors: 0,
  musicFallback: false,
  resumeAttempted: false,
  preloadedSlot: null,
  preloadedTrack: null,
  immediateStarts: 0,
  suppressedStarted: 0,
  clipsLoaded: 0,
  clipsFailed: 0,
  clipsPlayed: {},
  // Per-frame cost: the Rust director system (incl. this backend) and this backend alone, in µs,
  // as an exponential moving average and a running max.
  cost: { rust_us: 0, rust_max: 0, js_us: 0, js_max: 0 },
  live() {
    return [...voices.values()]
      .filter((v) => v.node || ((!ctx || ctx.state !== 'running') && !(SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && isProceduralSuppressed())))
      .map((v) => v.patch);
  },
  voices() {
    return [...voices.values()].filter((v) => v.node).length;
  },
  suppressedActive() {
    return [...voices.values()]
      .filter((v) => SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && v.node != null)
      .map((v) => v.patch);
  },
  snapshot() {
    return JSON.stringify({
      ctx: this.ctx, voices: this.voices(), live: this.live(), music: this.music,
      musicSlot: this.musicSlot, musicMap: this.musicMap, musicTrack: this.musicTrack,
      musicIntensity: this.musicIntensity, musicLayers: this.musicLayers,
      musicLowpassHz: this.musicLowpassHz,
      musicManifest: this.musicManifest, musicDecoded: this.musicDecoded,
      musicFetches: this.musicFetches,
      musicCacheSize: this.musicCacheSize, musicCacheMax: this.musicCacheMax,
      musicCacheBytes: this.musicCacheBytes,
      musicCacheHits: this.musicCacheHits, musicCacheMisses: this.musicCacheMisses,
      musicCacheEvictions: this.musicCacheEvictions,
      musicReserveS: this.musicReserveS,
      musicGaps: this.musicGaps,
      musicPieceErrors: this.musicPieceErrors,
      musicFallback: this.musicFallback,
      resumeAttempted: this.resumeAttempted,
      preloadedSlot: this.preloadedSlot,
      preloadedTrack: this.preloadedTrack,
      immediateStarts: this.immediateStarts,
      suppressedActive: this.suppressedActive(),
      suppressedStarted: this.suppressedStarted,
      clipsLoaded: this.clipsLoaded, clipsFailed: this.clipsFailed,
      clipsReady: audio_clips_ready(), clipsPlayed: this.clipsPlayed,
      started: this.started, stopped: this.stopped, errors: this.errors, counts: this.counts,
      buses: level, cost: {
        rust_us: Math.round(this.cost.rust_us), rust_max: this.cost.rust_max,
        js_us: Math.round(this.cost.js_us), js_max: Math.round(this.cost.js_max),
      },
    });
  },
};

// True when each clip in `content/element-sounds.ron` has a decoded buffer.
export function audio_clips_ready() {
  return clipNames.length > 0 && clipNames.every((n) => clips.has(n));
}

export function audio_streamed_active() {
  return isProceduralSuppressed();
}

function armUnlockListeners() {
  if (unlockListenersArmed) return;
  unlockListenersArmed = true;
  for (const ev of UNLOCK_EVENTS) {
    window.addEventListener(ev, onFirstGesture, { capture: true });
  }
}

function disarmUnlockListeners() {
  if (!unlockListenersArmed) return;
  unlockListenersArmed = false;
  for (const ev of UNLOCK_EVENTS) {
    window.removeEventListener(ev, onFirstGesture, { capture: true });
  }
}

function onContextUnlocked() {
  if (!ctx || ctx.state !== 'running') return;
  dbg.ctx = ctx.state;
  disarmUnlockListeners();
  // Start any deferred non-suppressed loops.
  for (const [id, v] of voices) {
    if (v.looping && !v.node && !(SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && isProceduralSuppressed())) {
      start(id, v);
    }
  }
  syncMusic();
}

function onFirstGesture() {
  ensureContext();
  if (!ctx) return;
  if (ctx.state === 'running') {
    onContextUnlocked();
    return;
  }
  // Call resume() synchronously inside the gesture handler so pre-decoded menu music starts
  // with zero delay the instant the AudioContext unlocks.
  try {
    const p = ctx.resume();
    if (ctx.state === 'running') {
      onContextUnlocked();
      return;
    }
    if (p && typeof p.then === 'function') {
      p.then(() => {
        if (!ctx) return;
        dbg.ctx = ctx.state;
        if (ctx.state === 'running') onContextUnlocked();
      }).catch(() => {});
    }
  } catch (_) {}
}

export function audio_init(patchesJson, tonesJson, clipNamesJson) {
  for (const p of JSON.parse(patchesJson)) patches[p.name] = p;
  tones = JSON.parse(tonesJson);
  clipNames = JSON.parse(clipNamesJson || '[]');
  window.__artificers_audio = dbg;
  // Create AudioContext immediately at boot to attempt autoplay resume() and allow
  // decodeAudioData() of the first menu track before any user gesture.
  ensureContext();
  if (ctx) {
    dbg.resumeAttempted = true;
    if (ctx.state === 'running') {
      onContextUnlocked();
    } else {
      armUnlockListeners();
      try {
        const p = ctx.resume();
        if (p && typeof p.then === 'function') {
          p.then(() => {
            if (!ctx) return;
            dbg.ctx = ctx.state;
            if (ctx.state === 'running') onContextUnlocked();
          }).catch(() => {});
        }
      } catch (_) {}
    }
  } else {
    armUnlockListeners();
  }
  loadManifest();
  document.addEventListener('visibilitychange', () => {
    for (const source of playingPieces) source.fill();
    if (document.visibilityState === 'visible' && ctx && ctx.state !== 'running') {
      armUnlockListeners();
      ctx.resume().then(() => {
        if (!ctx) return;
        dbg.ctx = ctx.state;
        if (ctx.state === 'running') onContextUnlocked();
      }).catch(() => {});
    }
  });
  if (new URLSearchParams(location.search).has('audiolog')) {
    setInterval(() => console.log('AUDIO ' + dbg.snapshot()), 1000);
  }
}

export function audio_stat(rustUs) {
  dbg.cost.rust_us += (rustUs - dbg.cost.rust_us) * 0.05;
  dbg.cost.rust_max = Math.max(dbg.cost.rust_max, rustUs);
}

export function audio_apply(json) {
  const t0 = performance.now();
  try {
    applyAll(json);
  } finally {
    const us = (performance.now() - t0) * 1000;
    dbg.cost.js_us += (us - dbg.cost.js_us) * 0.05;
    dbg.cost.js_max = Math.max(dbg.cost.js_max, us);
  }
}

function applyAll(json) {
  let cmds;
  try {
    cmds = JSON.parse(json);
  } catch (e) {
    dbg.errors++;
    return;
  }
  let musicChanged = false;
  for (const c of cmds) {
    dbg.last.push(c);
    if (dbg.last.length > 64) dbg.last.shift();
    try {
      if (apply(c)) musicChanged = true;
    } catch (e) {
      dbg.errors++;
      if (dbg.errors < 5) console.warn('audio: ' + e);
    }
  }
  if (musicChanged) syncMusic();
}

function apply(c) {
  if (c.Play) {
    const p = c.Play;
    dbg.counts[p.patch] = (dbg.counts[p.patch] || 0) + 1;
    dbg.started++;
    const v = { patch: p.patch, looping: p.looping, gain: p.gain / 1000, pan: p.pan / 1000, bus: p.bus, variant: p.variant, semitones: p.semitones || 0, node: null };
    voices.set(p.voice, v);
    const suppressed = SUPPRESSED_WITH_MUSIC_PATCHES.has(p.patch) && isProceduralSuppressed();
    if (ctx && ctx.state === 'running' && !suppressed) start(p.voice, v);
    else if (!p.looping) voices.delete(p.voice);
  } else if (c.PlayClips) {
    const p = c.PlayClips;
    dbg.started++;
    const v = { patch: 'clips', looping: p.looping, gain: p.gain / 1000, pan: p.pan / 1000, bus: p.bus, clips: p.clips, node: null };
    voices.set(p.voice, v);
    if (ctx && ctx.state === 'running') start(p.voice, v);
    else if (!p.looping) voices.delete(p.voice);
  } else if (c.AddClips) {
    const p = c.AddClips;
    const v = voices.get(p.voice);
    // A voice retires after its last clip. More clips start it again.
    if (!v || !v.node || v.node.dead) return apply({ PlayClips: { ...p, looping: false } });
    setGainAndPan(v, p);
    addClips(v.node, p.clips, ctx.currentTime + 0.005, false);
  } else if (c.Param) {
    const v = voices.get(c.Param.voice);
    if (!v) return false;
    setGainAndPan(v, c.Param);
  } else if (c.Stop) {
    const v = voices.get(c.Stop.voice);
    voices.delete(c.Stop.voice);
    dbg.stopped++;
    if (v && v.node) {
      const fastStop = v.bus === 'Sfx' || (typeof v.patch === 'string' && v.patch.startsWith('sustained_'));
      const rel = v.looping
        ? (fastStop ? Math.min(releaseOf(v.patch), 0.15) : releaseOf(v.patch))
        : 0.03;
      release(v.node, rel);
    }
  } else if (c.BusLevel) {
    level[c.BusLevel.bus] = c.BusLevel.level / 1000;
    if (ctx) setBus(c.BusLevel.bus);
  } else if (c.MusicMap) {
    currentMap = c.MusicMap.map;
    dbg.musicMap = currentMap;
    return selectSlot();
  } else if (c.MusicIntensity) {
    if (Object.hasOwn(LAYER_VOLUMES.additive, c.MusicIntensity.intensity)) {
      musicIntensity = c.MusicIntensity.intensity;
      applyIntensity();
    }
  } else if (c.Music) {
    dbg.music = c.Music.state + (c.Music.transpose ? '+' + c.Music.transpose : '');
    sceneSlot = Object.prototype.hasOwnProperty.call(SLOT_BY_STATE, c.Music.state)
      ? SLOT_BY_STATE[c.Music.state]
      : null;
    return selectSlot();
  }
  return false;
}

// ------------------------------------------------------------------------------------ context

function ensureContext() {
  if (ctx) return;
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return;
  ctx = new AC();
  dbg.ctx = ctx.state;
  ctx.onstatechange = () => {
    if (!ctx) return;
    dbg.ctx = ctx.state;
    if (ctx.state === 'running') onContextUnlocked();
  };
  const limiter = ctx.createDynamicsCompressor();
  limiter.threshold.value = -6;
  limiter.knee.value = 6;
  limiter.ratio.value = 12;
  limiter.attack.value = 0.003;
  limiter.release.value = 0.15;
  limiter.connect(ctx.destination);
  const master = ctx.createGain();
  master.connect(limiter);
  const verb = ctx.createConvolver();
  verb.connect(master);
  bus.Master = { gain: master };
  // Dedicated SFX bus limiter (P0A Audio-Voice-Limit): guarantees stacked blasts/reactions
  // never clip, overwhelm the player, or pump the streamed soundtrack on the Music bus.
  const sfxLimiter = ctx.createDynamicsCompressor();
  sfxLimiter.threshold.value = -10;
  sfxLimiter.knee.value = 6;
  sfxLimiter.ratio.value = 16;
  sfxLimiter.attack.value = 0.002;
  sfxLimiter.release.value = 0.12;
  sfxLimiter.connect(master);
  for (const name of ['Music', 'Ambience', 'Sfx', 'Ui']) {
    const gain = ctx.createGain();
    gain.connect(name === 'Sfx' ? sfxLimiter : master);
    const rev = ctx.createGain();
    rev.connect(verb);
    bus[name] = { gain, rev };
  }
  musicGain = ctx.createGain();
  musicGain.gain.value = MUSIC_GAIN_LEVEL;
  // Route streamed music strictly through Bus::Music -> Master (NEVER Bus::Ambience).
  musicGain.connect(bus.Music.gain);
  for (const b of ['Master', 'Music', 'Ambience', 'Sfx', 'Ui']) setBus(b);
  noise = {};
  clicks = new Map();
  afterFirstPicture([
    () => { verb.buffer = cellarImpulse(); },
    ...['White', 'Pink', 'Brown'].map((kind) => () => noiseFor(kind)),
    // Every click loop too, off any frame that plays an explosion: each is a 2 s buffer filled
    // sample by sample, which used to land inside audio_apply on the first blast (P2-2).
    ...clickRates().map(([low, high]) => () => clickBuffer(low, high)),
  ]);
  if (ctx.state === 'running') onContextUnlocked();
}

// Work that can wait until the loading screen has gone: one piece at a time, with frames between.
function afterFirstPicture(jobs) {
  const next = () => {
    const loading = document.getElementById && document.getElementById('artificers-loading');
    if (!loading && ctx) jobs.shift()();
    if (jobs.length) setTimeout(next, loading ? 250 : 50);
  };
  setTimeout(next, 0);
}

function clickRates() {
  return Object.values(patches).flatMap((p) => p.layers || [])
    .map((l) => l.source && l.source.Clicks && l.source.Clicks.rate).filter(Boolean);
}

// Made on first use, if a sound comes before `afterFirstPicture`.
function noiseFor(kind) {
  const known = kind in { White: 0, Pink: 0, Brown: 0 } ? kind : 'White';
  return (noise[known] ??= noiseBuffer(known));
}

// Chromium decodes on a shared audio thread: two decodes at once stall node creation
// (createBiquadFilter, createOscillator) on the main thread for 3–11 ms (P2-2). Music decodes run
// one at a time; a superseded load still waits its turn and is then dropped by its caller.
let decodeTail = Promise.resolve();
function decodeSerial(ab) {
  const run = decodeTail.then(() => ctx.decodeAudioData(ab));
  decodeTail = run.then(() => undefined, () => undefined);
  // The clips load after the first music track.
  decodeTail.then(loadClips);
  return run;
}

// ---------------------------------------------------------------------------- music in pieces
//
// Unpacked, a two-minute layer is 40 MB, and a browser holds the page up while it hands that over:
// 125 ms on a slow phone, three times at the start of a match. So an Opus file stays packed and is
// unpacked a few seconds at a time while it plays. Opus is a row of independent packets, thus the
// page can wrap a run of them as a small file. A decoder that starts in the middle needs a run-up,
// which is cut off again. After that each sample is the same as in the whole file. Files of
// another kind are still unpacked whole.

const PIECE_S = 4;
// Unpacked ahead of the ear. A page in the background gets its timers late, so it keeps more.
const PIECES_AHEAD_S = 12;
const PIECES_AHEAD_HIDDEN_S = 30;
// One second at 48 kHz, the rate of all Opus. Half of that is not enough for equal samples.
const RUN_UP = 48000;
// A source must be told a little before its first sample, or it starts late against the next piece.
const PIECE_START_DELAY_S = 0.05;

// Eight tables, for eight bytes at a time: byte by byte, the next pieces of a battle's layers held a slow phone
// up for 30 to 60 ms, every eight seconds. Signed, so that no step makes a number too large for a small integer.
const OGG_CRC = new Int32Array(8 * 256);
for (let i = 0; i < 256; i++) {
  let r = i << 24;
  for (let k = 0; k < 8; k++) r = r < 0 ? (r << 1) ^ 0x04c11db7 : r << 1;
  OGG_CRC[i] = r;
}
for (let i = 256; i < OGG_CRC.length; i++) OGG_CRC[i] = (OGG_CRC[i - 256] << 8) ^ OGG_CRC[OGG_CRC[i - 256] >>> 24];

/** The checksum of an Ogg page whose own checksum is still zero. */
export function oggChecksum(b) {
  const T = OGG_CRC;
  const whole = b.length & ~7;
  let c = 0;
  let i = 0;
  for (; i < whole; i += 8) {
    c = T[1792 + (b[i] ^ (c >>> 24))] ^ T[1536 + (b[i + 1] ^ ((c >>> 16) & 255))]
      ^ T[1280 + (b[i + 2] ^ ((c >>> 8) & 255))] ^ T[1024 + (b[i + 3] ^ (c & 255))]
      ^ T[768 + b[i + 4]] ^ T[512 + b[i + 5]] ^ T[256 + b[i + 6]] ^ T[b[i + 7]];
  }
  for (; i < b.length; i++) c = (c << 8) ^ T[(c >>> 24) ^ b[i]];
  return c;
}

// Samples in a packet (RFC 6716, 3.1).
function opusPacketSamples(p) {
  const config = p[0] >> 3;
  const frame = config < 12 ? [480, 960, 1920, 2880][config & 3]
    : config < 16 ? [480, 960][config & 1]
      : [120, 240, 480, 960][config & 3];
  const code = p[0] & 3;
  return frame * (code === 0 ? 1 : code < 3 ? 2 : p[1] & 63);
}

/** The packets of an Ogg Opus file with one stream, or null for any other file. */
export function readOpus(ab) {
  const bytes = new Uint8Array(ab);
  const view = new DataView(ab);
  const packets = [];
  let parts = [];
  let serial = null;
  let end = 0;
  for (let at = 0; at + 27 <= bytes.length;) {
    if (view.getUint32(at) !== 0x4f676753) return null; // "OggS"
    const count = bytes[at + 26];
    let to = at + 27 + count;
    if (to > bytes.length) return null;
    serial ??= view.getUint32(at + 14, true);
    if (view.getUint32(at + 14, true) !== serial) return null;
    end = view.getUint32(at + 6, true) + view.getInt32(at + 10, true) * 2 ** 32;
    let from = to;
    for (let i = 0; i < count; i++) {
      const size = bytes[at + 27 + i];
      to += size;
      if (size === 255) continue;
      parts.push(bytes.subarray(from, to));
      packets.push(parts.length === 1 ? parts[0] : joinBytes(parts));
      parts = [];
      from = to;
    }
    if (from < to) parts.push(bytes.subarray(from, to)); // goes on in the next page
    if (to > bytes.length) return null;
    at = to;
  }
  const head = packets.shift();
  packets.shift(); // the tags
  if (!packets.length || head.length < 19 || String.fromCharCode(...head.subarray(0, 8)) !== 'OpusHead') return null;
  if (head[18] !== 0 || packets.some((p) => !p.length)) return null;
  const skip = head[10] | (head[11] << 8);
  const starts = [0];
  for (const p of packets) starts.push(starts[starts.length - 1] + opusPacketSamples(p));
  return { head, packets, starts, skip, bytes: bytes.length, length: Math.min(end, starts[packets.length]) - skip };
}

function joinBytes(list) {
  const out = new Uint8Array(list.reduce((n, b) => n + b.length, 0));
  let at = 0;
  for (const b of list) {
    out.set(b, at);
    at += b.length;
  }
  return out;
}

/** An Ogg Opus file of the packets `from` to `to`. */
export function wrapOpus(opus, from, to) {
  const pages = [];
  const page = (packets, granule, flags) => {
    const lacing = [];
    for (const p of packets) {
      for (let left = p.length; ; left -= 255) {
        lacing.push(Math.min(left, 255));
        if (left < 255) break;
      }
    }
    const out = joinBytes([new Uint8Array(27), Uint8Array.from(lacing), ...packets]);
    const view = new DataView(out.buffer);
    view.setUint32(0, 0x4f676753);
    out[5] = flags;
    view.setUint32(6, granule, true);
    view.setUint32(14, 1, true);
    view.setUint32(18, pages.length, true);
    out[26] = lacing.length;
    view.setInt32(22, oggChecksum(out), true);
    pages.push(out);
  };
  page([opus.head], 0, 2);
  // "OpusTags" with no names in it.
  page([Uint8Array.of(79, 112, 117, 115, 84, 97, 103, 115, 0, 0, 0, 0, 0, 0, 0, 0)], 0, 0);
  for (let i = from; i < to;) {
    const packets = [];
    let laces = 0;
    for (; i < to; i++) {
      const more = Math.floor(opus.packets[i].length / 255) + 1;
      if (packets.length && laces + more > 255) break;
      laces += more;
      packets.push(opus.packets[i]);
    }
    page(packets, opus.starts[i] - opus.starts[from], i === to ? 4 : 0);
  }
  return joinBytes(pages).buffer;
}

/** An Opus file that unpacks piece by piece. It stands where an `AudioBuffer` would. */
export class Pieces {
  constructor(opus, context, decode) {
    this.opus = opus;
    this.context = context;
    this.decode = decode;
    this.rate = context.sampleRate;
    this.size = PIECE_S * this.rate; // samples of a piece
    this.length = Math.floor(opus.length * this.rate / 48000);
    this.duration = opus.length / 48000;
    this.numberOfChannels = opus.head[9];
    this.first = null;
  }

  /** `count` samples from the start of piece `index`. */
  async unpack(index, count) {
    const { opus, rate } = this;
    const begin = index * PIECE_S * 48000; // in the finished sound, at 48 kHz
    // The run-up starts where a whole number of samples at this rate lies before the piece.
    let from = 0;
    for (let i = 1; i < opus.packets.length && opus.starts[i] <= begin - RUN_UP; i++) {
      if (((begin - opus.starts[i]) * rate) % 48000 === 0) from = i;
    }
    // Chromium takes the skipped samples off the end too, and a change of rate looks ahead.
    const need = begin + Math.ceil(count * 48000 / rate) + 2 * opus.skip + 960;
    let to = from;
    while (to < opus.packets.length && opus.starts[to] < need) to++;
    const raw = await this.decode(wrapOpus(opus, from, to));
    const offset = (begin - opus.starts[from]) * rate / 48000;
    const missing = offset + count - raw.length;
    if (missing > rate / 50) throw new Error('piece ' + index + ' is ' + missing + ' samples short');
    const out = this.context.createBuffer(raw.numberOfChannels, count, rate);
    for (let ch = 0; ch < raw.numberOfChannels; ch++) {
      out.copyToChannel(raw.getChannelData(ch).subarray(offset, offset + count), ch);
    }
    return out;
  }
}

const playingPieces = new Set();

/** Plays `Pieces` as an `AudioBufferSourceNode` plays a buffer. */
export class PieceSource {
  constructor(pieces, ahead = null) {
    this.pieces = pieces;
    this.ahead = ahead;
    this.loop = false;
    this.loopEnd = 0;
    this.onended = null;
    this.target = null;
    this.nodes = new Set();
    this.at = 0; // samples since the start that have a node
    this.stopAt = Infinity;
    this.dead = false;
    this.filled = false;
  }

  connect(target) {
    this.target = target;
  }

  start(when) {
    const { rate, length } = this.pieces;
    this.zero = Math.round(when * rate);
    this.end = this.loop ? Math.round(this.loopEnd * rate) : length;
    playingPieces.add(this);
    this.timer = setInterval(() => this.fill(), 1000);
    return this.fill();
  }

  /** Samples between the ear and the end of what has a node. */
  reserve() {
    return this.zero + this.at - this.pieces.context.currentTime * this.pieces.rate;
  }

  // Unpacks and queues pieces until enough are ahead. One at a time, so the layers take turns.
  async fill() {
    if (this.dead || this.busy) return;
    this.busy = true;
    const { pieces, end } = this;
    const { rate, size, context } = pieces;
    try {
      for (;;) {
        const hidden = document.visibilityState === 'hidden';
        const ahead = (this.ahead ?? (hidden ? PIECES_AHEAD_HIDDEN_S : PIECES_AHEAD_S)) * rate;
        if (this.filled) dbg.musicReserveS = Math.min(dbg.musicReserveS ?? Infinity, this.reserve() / rate);
        if (this.reserve() >= ahead) this.filled = true;
        const over = !this.loop && this.at >= end;
        if (over || this.zero + this.at >= this.stopAt || this.reserve() >= ahead) return;
        const index = Math.floor((this.at % end) / size);
        const count = Math.min(size, end - index * size);
        // After a long sleep: go on where the music would be by now.
        if (this.reserve() + count <= 0) {
          this.at += count;
          continue;
        }
        let buffer = index === 0 && pieces.first;
        if (!buffer || buffer.length !== count) buffer = await pieces.unpack(index, count);
        if (index === 0) pieces.first = buffer;
        if (this.dead) return;
        this.play(buffer, count);
      }
    } catch (e) {
      // Tried again within a second, with seconds in reserve.
      dbg.musicPieceErrors++;
      console.warn('audio: music piece: ' + e);
    } finally {
      this.busy = false;
    }
  }

  play(buffer, count) {
    const { context, rate } = this.pieces;
    const begin = this.zero + this.at;
    this.at += count;
    const late = this.filled ? Math.ceil(context.currentTime * rate) + rate / 50 - begin : 0;
    if (late > 0) dbg.musicGaps++;
    if (late >= count) return;
    const node = context.createBufferSource();
    node.buffer = buffer;
    node.connect(this.target);
    if (late > 0) node.start((begin + late) / rate, late / rate);
    else node.start(begin / rate);
    if (this.stopAt < Infinity) node.stop(this.stopAt / rate);
    this.nodes.add(node);
    const last = !this.loop && this.at >= this.end;
    node.onended = () => {
      node.disconnect();
      this.nodes.delete(node);
      if (this.dead) return;
      if (last) {
        this.finish();
        if (this.onended) this.onended();
      } else if (this.stopAt < Infinity && !this.nodes.size) {
        this.finish();
      } else {
        this.fill();
      }
    };
  }

  stop(when) {
    if (when === undefined) {
      this.finish();
      return;
    }
    this.stopAt = when * this.pieces.rate;
    for (const node of this.nodes) node.stop(when);
  }

  finish() {
    this.dead = true;
    clearInterval(this.timer);
    playingPieces.delete(this);
    for (const node of this.nodes) {
      node.onended = null;
      try { node.stop(); } catch (_) {}
      node.disconnect();
      node.buffer = null;
    }
    this.nodes.clear();
  }

  disconnect() {
    this.finish();
  }
}

// A music file, ready to start: its first piece, or all of it if it can't be cut.
async function decodeMusic(ab) {
  const opus = readOpus(ab);
  if (opus && opus.length > 2 * PIECE_S * 48000) {
    const pieces = new Pieces(opus, ctx, decodeSerial);
    try {
      pieces.first = await pieces.unpack(0, pieces.size);
      return pieces;
    } catch (e) {
      console.warn('audio: a music file is unpacked whole: ' + e);
    }
  }
  return decodeSerial(ab);
}

// -------------------------------------------------------------------- composed element sounds

// Loads `sfx/manifest.json` and its clips one time. If a clip does not load, the synthesized
// patches continue to play.
async function loadClips() {
  if (clipsRequested || !clipNames.length || !ctx) return;
  clipsRequested = true;
  try {
    const url = new URL('sfx/manifest.json', document.baseURI);
    const res = await fetch(url.href);
    if (!res.ok) throw new Error('HTTP ' + res.status);
    const list = (await res.json()).clips || {};
    if (!clipNames.every((n) => list[n])) return; // This build has no complete set of clips.
    await Promise.all(clipNames.map(async (name) => {
      const c = list[name];
      try {
        const r = await fetch(new URL(c.file, url).href);
        if (!r.ok) throw new Error('HTTP ' + r.status);
        const buffer = await decodeSerial(await r.arrayBuffer());
        clips.set(name, { buffer, loopStart: c.loop_start_s || 0, loopEnd: c.loop_end_s || 0 });
        dbg.clipsLoaded++;
      } catch (e) {
        dbg.clipsFailed++;
        console.warn('audio: clip ' + name + ': ' + e);
      }
    }));
  } catch (e) {
    dbg.clipsFailed++;
    console.warn('audio: element sounds: ' + e);
  }
}

function setGainAndPan(v, p) {
  v.gain = p.gain / 1000;
  v.pan = p.pan / 1000;
  if (!v.node) return;
  const t = ctx.currentTime;
  v.node.out.gain.setTargetAtTime(v.gain, t, 0.03);
  v.node.pan.pan.setTargetAtTime(v.pan, t, 0.03);
}

// Adds clip sources to the output of a voice. Times are relative to `t`.
function addClips(node, list, t, looping) {
  for (const c of list) {
    const clip = clips.get(c.clip);
    if (!clip) {
      dbg.errors++;
      continue;
    }
    const src = ctx.createBufferSource();
    src.buffer = clip.buffer;
    src.playbackRate.value = c.rate / 1000;
    const g = ctx.createGain();
    const level = c.gain / 1000;
    const t0 = t + c.delay_ms / 1000;
    g.gain.setValueAtTime(level, t0);
    src.connect(g).connect(node.out);
    let end = t0 + clip.buffer.duration / (c.rate / 1000);
    if (looping) {
      src.loop = true;
      src.loopStart = clip.loopStart;
      if (clip.loopEnd > 0) src.loopEnd = clip.loopEnd;
    }
    src.start(t0);
    if (c.length_ms != null && !looping) {
      end = Math.min(end, t0 + c.length_ms / 1000);
      g.gain.setValueAtTime(level, Math.max(t0, end - c.fade_out_ms / 1000));
      g.gain.linearRampToValueAtTime(0, end);
      src.stop(end + 0.02);
    }
    node.srcs.push(src);
    // A long reaction adds many clips. Remove each clip when it ends.
    src.onended = () => {
      g.disconnect();
      const i = node.srcs.indexOf(src);
      if (i >= 0) node.srcs.splice(i, 1);
    };
    node.end = Math.max(node.end, end);
    dbg.clipsPlayed[c.clip] = (dbg.clipsPlayed[c.clip] || 0) + 1;
  }
}

function startClips(id, v) {
  const t = ctx.currentTime + 0.005;
  v.node = { ...voiceOutput(v, 0), srcs: [], envs: [], end: t };
  addClips(v.node, v.clips, t, v.looping);
  if (!v.looping) retireAtEnd(id, v);
}

// Removes a clip voice after its last clip. `AddClips` can move the end.
function retireAtEnd(id, v) {
  const wait = Math.max(0, v.node.end - ctx.currentTime) + 0.05;
  setTimeout(() => {
    if (v.node.dead) return;
    if (ctx.currentTime < v.node.end) {
      retireAtEnd(id, v);
      return;
    }
    teardown(v.node);
    if (voices.get(id) === v) voices.delete(id);
  }, wait * 1000);
}

// ------------------------------------------------------------------------- streamed soundtrack

function isProceduralSuppressed() {
  return !streamFallback && manifestState !== 'failed';
}

function suppressProceduralBedsAndScore() {
  if (!ctx) return;
  for (const v of voices.values()) {
    if (SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && v.node) {
      release(v.node, 0.25);
      v.node = null;
    }
  }
}

function restoreProceduralBedsAndScore() {
  if (!ctx || ctx.state !== 'running') return;
  for (const [id, v] of voices) {
    if (v.looping && !v.node && SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch)) {
      start(id, v);
    }
  }
}

function readBootMenuTrackId() {
  try {
    return (
      (window.sessionStorage && window.sessionStorage.getItem(BOOT_MENU_TRACK_KEY)) ||
      (window.localStorage && window.localStorage.getItem(BOOT_MENU_TRACK_KEY)) ||
      null
    );
  } catch (_) {
    return null;
  }
}

function writeBootMenuTrackId(clipId) {
  if (!clipId) return;
  try {
    if (window.sessionStorage) window.sessionStorage.setItem(BOOT_MENU_TRACK_KEY, clipId);
    if (window.localStorage) window.localStorage.setItem(BOOT_MENU_TRACK_KEY, clipId);
  } catch (_) {}
}

function pickBootMenuTrack(tracks) {
  if (!Array.isArray(tracks) || tracks.length === 0) return null;
  const cachedId = readBootMenuTrackId();
  if (cachedId) {
    const match = tracks.find((t) => t && t.clip_id === cachedId);
    if (match) return match;
  }
  const keepers = tracks.filter((t) => !!t.saved);
  const pool = keepers.length > 0 ? keepers : tracks;
  return pool[0] || null;
}

function trackUrls(track) {
  if (!track || !manifestUrl) return null;
  const files = Array.isArray(track.layers) ? track.layers.map((l) => l.audio) : [track.audio];
  if (files.length === 0 || files.some((f) => !f)) return null;
  return files.map((f) => new URL(f, manifestUrl).href);
}

// Cache key of a track. For one file it is the address, as the boot preload expects.
function trackKeyFor(track) {
  const urls = trackUrls(track);
  return urls && urls.join(' ');
}

function cacheGet(url) {
  if (!url || !decodedCache.has(url)) return null;
  const buf = decodedCache.get(url);
  // Refresh LRU recency by moving key to the Map tail.
  decodedCache.delete(url);
  decodedCache.set(url, buf);
  return buf;
}

// Decoded PCM bytes of an AudioBuffer (float32 per sample per channel).
function pcmBytes(buf) {
  if (buf instanceof Pieces) return buf.opus.bytes + (buf.first ? pcmBytes(buf.first) : 0);
  const frames = buf.length || Math.round((buf.duration || 0) * (buf.sampleRate || 48000));
  return frames * (buf.numberOfChannels || 2) * 4;
}

function cacheBytes() {
  let n = 0;
  for (const buffers of decodedCache.values()) for (const b of buffers) n += pcmBytes(b);
  return n;
}

function cacheSet(url, buf) {
  if (!url || !buf) return;
  if (decodedCache.has(url)) decodedCache.delete(url);
  decodedCache.set(url, buf);
  // Never evicts the newest entry (the track about to play).
  while (
    decodedCache.size > 1 &&
    (decodedCache.size > MUSIC_BUFFER_CACHE_MAX || cacheBytes() > MUSIC_CACHE_BUDGET_BYTES)
  ) {
    const oldest = decodedCache.keys().next().value;
    decodedCache.delete(oldest);
    dbg.musicCacheEvictions++;
  }
  dbg.musicCacheSize = decodedCache.size;
  dbg.musicCacheBytes = cacheBytes();
}

function findCachedTrackForSlot(slot) {
  const tracks = slotTracks(slot);
  if (!Array.isArray(tracks) || tracks.length === 0) return null;
  const bag = bags.get(slot);
  if (bag && bag.lastClipId) {
    const last = tracks.find((t) => t && t.clip_id === bag.lastClipId);
    if (last) {
      const url = trackKeyFor(last);
      if (url && decodedCache.has(url)) return { track: last, url };
    }
  }
  // Fall back to the most-recently-used cached track belonging to this slot.
  let best = null;
  let bestRank = -1;
  let rank = 0;
  const rankByUrl = new Map();
  for (const key of decodedCache.keys()) rankByUrl.set(key, rank++);
  for (const t of tracks) {
    const url = trackKeyFor(t);
    if (!url) continue;
    const r = rankByUrl.get(url);
    if (r !== undefined && r > bestRank) {
      bestRank = r;
      best = { track: t, url };
    }
  }
  return best;
}

// Seed a slot's shuffle bag after an early index.html preload already chose `playedClipId`.
function markTrackPlayed(slot, playedClipId) {
  const tracks = slotTracks(slot);
  if (!Array.isArray(tracks) || tracks.length === 0) return;
  const remaining = tracks.filter((t) => t.clip_id !== playedClipId);
  const keepers = shuffleInPlace(remaining.filter((t) => !!t.saved));
  const rest = shuffleInPlace(remaining.filter((t) => !t.saved));
  bags.set(slot, { queue: keepers.concat(rest), lastClipId: playedClipId });
}

async function consumeBootMenuPreload(menuTrackPromise) {
  if (!menuTrackPromise) return false;
  // Claim a sequence slot so syncMusic() doesn't start a duplicate 'menu' fetch while
  // the index.html prefetch is finishing or decoding.
  cancelPendingFetch();
  const ac = new AbortController();
  pendingAbort = ac;
  pendingSlot = 'menu';
  const mySeq = loadSeq;
  try {
    const pre = await menuTrackPromise;
    if (ac.signal.aborted || mySeq !== loadSeq) return true;
    if (!pre || !pre.ab || !pre.track) {
      if (pendingAbort === ac) {
        pendingAbort = null;
        pendingSlot = null;
      }
      return false;
    }
    if (desiredSlot !== null && desiredSlot !== 'menu') {
      if (pendingAbort === ac) {
        pendingAbort = null;
        pendingSlot = null;
      }
      return false;
    }
    ensureContext();
    if (!ctx) {
      if (pendingAbort === ac) {
        pendingAbort = null;
        pendingSlot = null;
      }
      return false;
    }
    const bootUrl = pre.url || trackKeyFor(pre.track);
    dbg.musicFetches++;
    let buffers = cacheGet(bootUrl);
    if (buffers) {
      dbg.musicCacheHits++;
    } else {
      dbg.musicCacheMisses++;
      buffers = [await decodeMusic(pre.ab)];
      cacheSet(bootUrl, buffers);
      dbg.musicDecoded++;
    }
    writeBootMenuTrackId(pre.track.clip_id);
    markTrackPlayed('menu', pre.track.clip_id);
    if (ac.signal.aborted || mySeq !== loadSeq) return true;
    if (pendingAbort === ac) {
      pendingAbort = null;
      pendingSlot = null;
    }
    if (ctx && ctx.state === 'running' && (desiredSlot === 'menu' || desiredSlot === null)) {
      preloaded = null;
      if (desiredSlot === 'menu') {
        startDeck('menu', pre.track, buffers, false);
      } else {
        preloaded = { slot: 'menu', track: pre.track, buffers };
        dbg.preloadedSlot = 'menu';
        dbg.preloadedTrack = pre.track.clip_id;
      }
    } else if ((desiredSlot === null || desiredSlot === 'menu') && !activeDeck) {
      preloaded = { slot: 'menu', track: pre.track, buffers };
      dbg.preloadedSlot = 'menu';
      dbg.preloadedTrack = pre.track.clip_id;
    }
    return true;
  } catch (_) {
    if (pendingAbort === ac) {
      pendingAbort = null;
      pendingSlot = null;
    }
    return false;
  }
}

async function loadManifest() {
  manifestState = 'loading';
  dbg.musicManifest = 'loading';
  try {
    manifestUrl = new URL('music/manifest.json?score=3', document.baseURI);
    let data = null;
    let bootMenuTrackP = null;
    if (window.__artificers_music_preload) {
      const boot = window.__artificers_music_preload;
      window.__artificers_music_preload = null;
      bootMenuTrackP = boot.menuTrack || null;
      boot.start?.(); // The game runs, so its file is in, whatever the page noticed.
      if (boot.manifest) data = await boot.manifest;
    }
    if (!data) {
      const res = await fetch(manifestUrl.href);
      if (!res.ok) throw new Error('HTTP ' + res.status);
      data = await res.json();
    }
    if (!data || typeof data.slots !== 'object' || !data.slots) {
      throw new Error('invalid manifest');
    }
    manifest = data;
    manifestState = 'ready';
    dbg.musicManifest = 'ready';
    streamFallback = false;
    dbg.musicFallback = false;
    // The match can start before the manifest arrives, so look for the music of its map again.
    selectSlot();
    suppressProceduralBedsAndScore();
    if ((desiredSlot === null || desiredSlot === 'menu') && !activeDeck && !preloaded && bootMenuTrackP) {
      const used = await consumeBootMenuPreload(bootMenuTrackP);
      if (used) {
        if (desiredSlot !== null && desiredSlot !== 'menu') syncMusic();
        return;
      }
    }
    if (desiredSlot !== null) {
      syncMusic();
    } else if (!activeDeck && !preloaded && !pendingAbort) {
      // Pre-fetch and decode the first menu track right on boot, before frame 1 or any gesture.
      playSlot('menu', { isAdvance: false, preloadOnly: true });
    }
  } catch (_) {
    manifest = null;
    manifestState = 'failed';
    dbg.musicManifest = 'failed';
    streamFallback = true;
    dbg.musicFallback = true;
    restoreProceduralBedsAndScore();
  }
}

function shuffleInPlace(arr) {
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const tmp = arr[i];
    arr[i] = arr[j];
    arr[j] = tmp;
  }
  return arr;
}

// Weighted-keeper shuffle bag: saved: true keepers first in random order, then the rest,
// avoiding an immediate repeat across a reshuffle boundary.
function nextTrack(slot) {
  const tracks = slotTracks(slot);
  if (!Array.isArray(tracks) || tracks.length === 0) return null;
  let bag = bags.get(slot);
  if (!bag) {
    bag = { queue: [], lastClipId: null };
    bags.set(slot, bag);
  }
  if (tracks.length === 1) {
    bag.lastClipId = tracks[0].clip_id;
    return tracks[0];
  }
  if (bag.queue.length === 0) {
    const keepers = shuffleInPlace(tracks.filter((t) => !!t.saved));
    const rest = shuffleInPlace(tracks.filter((t) => !t.saved));
    const order = keepers.concat(rest);
    if (bag.lastClipId && order.length > 1 && order[0].clip_id === bag.lastClipId) {
      const swapWith = keepers.length > 1
        ? 1 + Math.floor(Math.random() * (keepers.length - 1))
        : 1;
      const tmp = order[0];
      order[0] = order[swapWith];
      order[swapWith] = tmp;
    }
    bag.queue = order;
  }
  const track = bag.queue.shift();
  bag.lastClipId = track.clip_id;
  return track;
}

function destroyDeck(deck) {
  if (!deck) return;
  if (deck.advanceTimer != null) {
    clearTimeout(deck.advanceTimer);
    deck.advanceTimer = null;
  }
  if (deck.cleanupTimer != null) {
    clearTimeout(deck.cleanupTimer);
    deck.cleanupTimer = null;
  }
  for (const { source, gain } of deck.layers) {
    source.onended = null;
    try { source.stop(); } catch (_) {}
    try { source.disconnect(); } catch (_) {}
    try { source.buffer = null; } catch (_) {}
    if (gain) {
      try { gain.disconnect(); } catch (_) {}
    }
  }
  deck.layers = [];
  if (deck.lowpass) {
    try { deck.lowpass.disconnect(); } catch (_) {}
    deck.lowpass = null;
  }
  if (deck.gain) {
    try { deck.gain.disconnect(); } catch (_) {}
    deck.gain = null;
  }
}

function crossfadeFor(oldSlot, newSlot) {
  if (oldSlot !== newSlot && (oldSlot === 'exploration' || newSlot === 'exploration')) {
    return { seconds: PRACTICE_CROSSFADE_S, smooth: true };
  }
  return { seconds: TRACK_CROSSFADE_S, smooth: false };
}

function fadeGain(param, from, to, t, seconds, smooth) {
  param.cancelScheduledValues(t);
  if (smooth) {
    // Slow at each end. The two sides of a crossfade have a constant total power, so the
    // music does not become quieter in the middle.
    const curve = Float32Array.from({ length: 65 }, (_, i) => {
      const angle = Math.PI / 4 * (1 - Math.cos(Math.PI * i / 64));
      return from * Math.cos(angle) + to * Math.sin(angle);
    });
    curve[64] = to;
    param.setValueCurveAtTime(curve, t, seconds);
  } else {
    param.setValueAtTime(from, t);
    param.linearRampToValueAtTime(to, t + seconds);
  }
}

// Fades a deck to silence, then releases it.
function retireDeck(deck, seconds, smooth) {
  if (deck.cleanupTimer != null) clearTimeout(deck.cleanupTimer);
  const t = ctx.currentTime;
  if (deck.gain) fadeGain(deck.gain.gain, deck.gain.gain.value, 0, t, seconds, smooth);
  for (const { source } of deck.layers) {
    try { source.stop(t + seconds + 0.05); } catch (_) {}
  }
  deck.cleanupTimer = setTimeout(() => {
    if (outgoingDeck === deck) outgoingDeck = null;
    destroyDeck(deck);
  }, Math.ceil((seconds + 0.12) * 1000));
}

function fadeOutActive(fadeSecs, smooth = false) {
  if (!activeDeck) return;
  const out = activeDeck;
  activeDeck = null;
  dbg.musicLayers = null;
  dbg.musicLowpassHz = null;
  if (out.advanceTimer != null) {
    clearTimeout(out.advanceTimer);
    out.advanceTimer = null;
  }
  if (!ctx) {
    destroyDeck(out);
    return;
  }
  // Only one track has a long fade. An older one that is still audible ends quickly, not with a cut.
  if (outgoingDeck) retireDeck(outgoingDeck, Math.min(INTERRUPTED_FADE_S, fadeSecs), false);
  outgoingDeck = out;
  retireDeck(out, fadeSecs, smooth);
}

function cancelPendingFetch() {
  loadSeq++;
  if (pendingAbort) {
    pendingAbort.abort();
    pendingAbort = null;
  }
  pendingSlot = null;
}

function syncMusic() {
  if (manifestState !== 'ready' || streamFallback || oneShotFinished) return;
  if (desiredSlot === null) {
    preloaded = null;
    cancelPendingFetch();
    fadeOutActive(1.2);
    dbg.musicTrack = null;
    return;
  }
  if (preloaded && preloaded.slot !== desiredSlot) {
    preloaded = null;
  }
  if (!ctx || ctx.state !== 'running') {
    // Pre-fetch and pre-decode the desired slot while suspended so the first gesture starts
    // playback immediately with zero network/decode latency.
    if (preloaded && preloaded.slot === desiredSlot) return;
    if (pendingAbort && pendingSlot === desiredSlot) return;
    playSlot(desiredSlot, { isAdvance: false, preloadOnly: true });
    return;
  }
  if (activeDeck && activeDeck.slot === desiredSlot) {
    // Cancelling room setup before the lobby track loads must not restart the menu.
    if (pendingAbort && pendingSlot !== desiredSlot) cancelPendingFetch();
    return;
  }
  // Zero-delay start from pre-decoded buffer!
  if (preloaded && preloaded.slot === desiredSlot) {
    const ready = preloaded;
    preloaded = null;
    cancelPendingFetch();
    startDeck(ready.slot, ready.track, ready.buffers, false);
    return;
  }
  if (pendingAbort && pendingSlot === desiredSlot) {
    return;
  }
  playSlot(desiredSlot, { isAdvance: false, preloadOnly: false });
}

function activateDecodedTrack(slot, track, buffers, { isAdvance, preloadOnly }) {
  if (ctx && ctx.state === 'running' && desiredSlot === slot) {
    preloaded = null;
    startDeck(slot, track, buffers, true);
  } else if (
    (preloadOnly || !ctx || ctx.state !== 'running') &&
    (desiredSlot === null || desiredSlot === slot) &&
    !activeDeck
  ) {
    preloaded = { slot, track, buffers };
    dbg.preloadedSlot = slot;
    dbg.preloadedTrack = track.clip_id;
  }
}

async function playSlot(slot, { isAdvance = false, preloadOnly = false } = {}) {
  cancelPendingFetch();

  // On slot transitions (Menu <-> Crafting <-> Match), reuse a cached AudioBuffer for this slot
  // with 0 network fetches and 0 decodeAudioData() calls (QA-Perf-Wasm P1-3). Natural track
  // completions (`isAdvance: true`) still rotate through the slot's shuffle bag. So does each new
  // match when there is a choice: battle loops never complete, and would repeat forever.
  const choice = slotTracks(slot);
  const newBattle = slotName(slot) === 'match' && Array.isArray(choice) && choice.length > 1;
  if (!isAdvance && !newBattle) {
    const cached = findCachedTrackForSlot(slot);
    if (cached) {
      const buffers = cacheGet(cached.url);
      if (buffers) {
        dbg.musicCacheHits++;
        if (!bags.has(slot)) markTrackPlayed(slot, cached.track.clip_id);
        else bags.get(slot).lastClipId = cached.track.clip_id;
        ensureContext();
        activateDecodedTrack(slot, cached.track, buffers, { isAdvance: false, preloadOnly });
        return;
      }
    }
  }

  let track = null;
  if (!isAdvance && slot === 'menu' && !bags.has('menu')) {
    track = pickBootMenuTrack(manifest && manifest.slots && manifest.slots.menu);
    if (track) {
      writeBootMenuTrackId(track.clip_id);
      markTrackPlayed('menu', track.clip_id);
    }
  } else {
    track = nextTrack(slot);
  }
  if (!track) {
    triggerStreamFallback(slot);
    return;
  }

  const urls = trackUrls(track);
  if (!urls) {
    triggerStreamFallback(slot);
    return;
  }
  const key = trackKeyFor(track);
  const cachedBuffers = cacheGet(key);
  if (cachedBuffers) {
    dbg.musicCacheHits++;
    ensureContext();
    activateDecodedTrack(slot, track, cachedBuffers, { isAdvance, preloadOnly });
    return;
  }

  const ac = new AbortController();
  pendingAbort = ac;
  pendingSlot = slot;
  const mySeq = loadSeq;
  dbg.musicCacheMisses++;
  try {
    // Every layer or none: one failed file fails the track.
    const files = await Promise.all(urls.map(async (url) => {
      dbg.musicFetches++;
      const res = await fetch(url, { signal: ac.signal });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      return res.arrayBuffer();
    }));
    if (ac.signal.aborted || mySeq !== loadSeq) return;
    ensureContext();
    if (!ctx) {
      if (pendingAbort === ac) {
        pendingAbort = null;
        pendingSlot = null;
      }
      return;
    }
    // decodeAudioData works while AudioContext is 'suspended', letting us pre-decode on boot!
    const buffers = [];
    for (const file of files) {
      buffers.push(await decodeMusic(file));
      dbg.musicDecoded++;
      // A complete track is worth caching, but do not decode more layers for a superseded load.
      if (buffers.length === files.length) cacheSet(key, buffers);
      if (ac.signal.aborted || mySeq !== loadSeq) return;
    }
    if (pendingAbort === ac) {
      pendingAbort = null;
      pendingSlot = null;
    }
    activateDecodedTrack(slot, track, buffers, { isAdvance, preloadOnly });
  } catch (err) {
    if (ac.signal.aborted || mySeq !== loadSeq || (err && err.name === 'AbortError')) {
      return;
    }
    if (pendingAbort === ac) {
      pendingAbort = null;
      pendingSlot = null;
    }
    triggerStreamFallback(slot);
  }
}

function triggerStreamFallback(slot) {
  if (desiredSlot !== slot && !(desiredSlot === null && slot === 'menu')) return;
  preloaded = null;
  streamFallback = true;
  dbg.musicFallback = true;
  fadeOutActive(0.8);
  dbg.musicTrack = null;
  restoreProceduralBedsAndScore();
}

function startDeck(slot, track, buffers, crossfade) {
  const oneShot = track.one_shot === true;
  const hadActive = !!activeDeck;
  // Clear the match music quickly without fading away the first hit of a stinger.
  const fade = crossfadeFor(activeDeck && activeDeck.slot, slot);
  if (hadActive && oneShot) fadeOutActive(0.08);
  else if (hadActive) fadeOutActive(crossfade ? fade.seconds : 0, crossfade && fade.smooth);

  const layered = Array.isArray(track.layers);
  const inPieces = buffers[0] instanceof Pieces;
  const t = ctx.currentTime + (layered ? LAYER_START_DELAY_S : inPieces ? PIECE_START_DELAY_S : 0);
  // Optional linear track trim, independent of the player's Music and Master sliders.
  const volume = Number.isFinite(track.volume) ? Math.max(0, Math.min(1, track.volume)) : 1;
  const gain = ctx.createGain();
  if (!oneShot && hadActive && crossfade) {
    fadeGain(gain.gain, 0, volume, t, fade.seconds, fade.smooth);
  } else {
    // Boot, first gesture unlock, or the attack of a one-shot.
    gain.gain.setValueAtTime(volume, t);
    dbg.immediateStarts++;
  }
  // Layers -> low-pass -> deck gain. The Q of -3 dB gives no resonant peak.
  let lowpass = null;
  if (layered) {
    lowpass = ctx.createBiquadFilter();
    lowpass.type = 'lowpass';
    lowpass.Q.value = -3;
    lowpass.frequency.value = lowpassTarget();
    lowpass.connect(gain);
  }
  // One end for all layers, or they would drift apart with each repeat.
  const loopEnd = Math.min(track.duration_s, ...buffers.map((b) => b.duration));
  const layers = buffers.map((buffer, i) => {
    const cut = buffer instanceof Pieces;
    const source = cut ? new PieceSource(buffer) : ctx.createBufferSource();
    if (!cut) source.buffer = buffer;
    // Authored loops repeat on the audio clock, not the playlist's early crossfade timer.
    source.loop = !oneShot && track.loop === true;
    if (source.loop && track.duration_s > 0) {
      source.loopEnd = loopEnd;
    }
    if (!layered) {
      source.connect(gain);
      return { role: null, source, gain: null, target: 1 };
    }
    const { role } = track.layers[i];
    const target = layerVolume(track, role);
    const layerGain = ctx.createGain();
    layerGain.gain.value = target;
    source.connect(layerGain);
    layerGain.connect(lowpass);
    return { role, source, gain: layerGain, target };
  });
  gain.connect(musicGain);
  for (const layer of layers) layer.source.start(t);

  const deck = {
    slot,
    track,
    layers,
    lowpass,
    lowpassHz: layered ? lowpassTarget() : null,
    gain,
    advanceTimer: null,
    cleanupTimer: null,
  };
  activeDeck = deck;
  dbg.musicSlot = slotName(slot);
  dbg.musicTrack = track.clip_id;
  dbg.musicLayers = layerTargets(deck);
  dbg.musicLowpassHz = deck.lowpassHz;

  // Layers have equal lengths, so the first one stands for the deck.
  const { source } = layers[0];
  const { duration } = buffers[0];
  // Slot changes still stop this source via fadeOutActive.
  if (source.loop) return;
  if (oneShot) {
    source.onended = () => {
      if (activeDeck !== deck) return;
      activeDeck = null;
      destroyDeck(deck);
      dbg.musicTrack = null;
      oneShotFinished = desiredSlot === slot;
    };
    return; // Never schedule a playlist advance for a stinger.
  }

  const endS = track.trim_end_s != null
    ? Math.min(track.trim_end_s, duration)
    : duration;
  const advanceAfterS = Math.max(0.2, endS - TRACK_CROSSFADE_S);
  deck.advanceTimer = setTimeout(() => {
    if (activeDeck !== deck || desiredSlot !== slot) return;
    playSlot(slot, { isAdvance: true });
  }, Math.round(advanceAfterS * 1000));

  source.onended = () => {
    if (activeDeck !== deck) return;
    activeDeck = null;
    destroyDeck(deck);
    if (desiredSlot === slot && !pendingAbort && !streamFallback) {
      playSlot(slot, { isAdvance: true });
    }
  };
}

function setBus(b) {
  const t = ctx.currentTime;
  bus[b].gain.gain.setTargetAtTime(level[b], t, 0.02);
  if (bus[b].rev) bus[b].rev.gain.setTargetAtTime(level[b], t, 0.02);
}

// Dark stone-cellar tail, ~0.45 s (UA §2.1): stereo noise with a fast-then-slow decay.
function cellarImpulse() {
  const len = Math.floor(ctx.sampleRate * 0.45);
  const buf = ctx.createBuffer(2, len, ctx.sampleRate);
  for (let ch = 0; ch < 2; ch++) {
    const d = buf.getChannelData(ch);
    let lp = 0;
    for (let i = 0; i < len; i++) {
      const t = i / len;
      lp += 0.35 * (Math.random() * 2 - 1 - lp); // darken
      d[i] = lp * Math.pow(1 - t, 2.5) * (i < 64 ? i / 64 : 1);
    }
  }
  return buf;
}

function noiseBuffer(color) {
  const len = ctx.sampleRate * 2;
  const buf = ctx.createBuffer(1, len, ctx.sampleRate);
  const d = buf.getChannelData(0);
  let b0 = 0, b1 = 0, b2 = 0, last = 0;
  for (let i = 0; i < len; i++) {
    const w = Math.random() * 2 - 1;
    if (color === 'White') d[i] = w * 0.5;
    else if (color === 'Pink') {
      b0 = 0.99765 * b0 + w * 0.099046;
      b1 = 0.963 * b1 + w * 0.2965164;
      b2 = 0.57 * b2 + w * 1.0526913;
      d[i] = (b0 + b1 + b2 + w * 0.1848) * 0.11;
    } else {
      last = (last + 0.02 * w) / 1.02;
      d[i] = last * 3.5;
    }
  }
  return buf;
}

// Stochastic clicks at `rate` per second (a 2 s loop of random impulses).
function clickBuffer(lo, hi) {
  const key = lo + ':' + hi;
  if (clicks.has(key)) return clicks.get(key);
  const len = ctx.sampleRate * 2;
  const buf = ctx.createBuffer(1, len, ctx.sampleRate);
  const d = buf.getChannelData(0);
  const n = Math.round(((lo + hi) / 2) * 2);
  for (let k = 0; k < n; k++) {
    const at = Math.floor(Math.random() * (len - 64));
    const amp = 0.3 + Math.random() * 0.7;
    for (let j = 0; j < 48; j++) d[at + j] += amp * (Math.random() * 2 - 1) * (1 - j / 48);
  }
  clicks.set(key, buf);
  return buf;
}

// ------------------------------------------------------------------------------------- voices

const dbToGain = (db) => Math.pow(10, (db || 0) / 20);
const waveType = { Sine: 'sine', Triangle: 'triangle', Saw: 'sawtooth', Square: 'square' };
const filterType = { Lowpass: 'lowpass', Highpass: 'highpass', Bandpass: 'bandpass' };

function releaseOf(name) {
  const p = patches[name];
  if (!p) return 0.1;
  return Math.max(0.03, ...p.layers.map((l) => (l.env.release_ms || 0) / 1000));
}

function lengthOf(p) {
  return Math.max(...p.layers.map((l) => ((l.delay_ms || 0) + (l.env.attack_ms || 0) + l.env.decay_ms + (l.env.release_ms || 0)) / 1000));
}

// Pitch path over `ms` through `points`, scaled by `mul`.
function sweep(param, s, t, mul) {
  const pts = s.points.length ? s.points : [440];
  param.setValueAtTime(Math.max(1, pts[0] * mul), t);
  const step = (s.ms || 0) / 1000 / Math.max(1, pts.length - 1);
  for (let i = 1; i < pts.length; i++) param.exponentialRampToValueAtTime(Math.max(1, pts[i] * mul), t + step * i);
}

// Curves depend only on (bits, drive): built once each instead of 1,024 tanh() per voice start.
const shaperCurves = new Map();
function shaperCurve(bits, drive) {
  const key = bits + ':' + drive;
  let c = shaperCurves.get(key);
  if (!c) {
    c = buildShaperCurve(bits, drive);
    shaperCurves.set(key, c);
  }
  return c;
}

function buildShaperCurve(bits, drive) {
  const n = 1024;
  const c = new Float32Array(n);
  const k = 1 + drive / 10;
  const q = bits ? Math.pow(2, bits - 1) : 0;
  for (let i = 0; i < n; i++) {
    let x = (i / (n - 1)) * 2 - 1;
    if (drive) x = Math.tanh(k * x) / Math.tanh(k);
    if (q) x = Math.round(x * q) / q;
    c[i] = x;
  }
  return c;
}

// Builds a patch into a voice node: layers -> out gain -> pan -> bus (+ reverb send).
// The gain, the pan and the bus of a voice, with an optional reverb send.
function voiceOutput(v, reverbPct) {
  const out = ctx.createGain();
  out.gain.value = v.gain;
  const pan = ctx.createStereoPanner();
  pan.pan.value = v.pan;
  out.connect(pan);
  const b = bus[v.bus] || bus.Sfx;
  pan.connect(b.gain);
  const sends = [];
  if (reverbPct && b.rev) {
    const send = ctx.createGain();
    send.gain.value = reverbPct / 100;
    pan.connect(send);
    send.connect(b.rev);
    sends.push(send);
  }
  return { out, pan, sends };
}

function build(p, v, t) {
  const mul = Math.pow(2, (v.semitones || 0) / 12);
  const { out, pan, sends } = voiceOutput(v, p.reverb_pct);
  const tone = v.variant != null ? tones[v.variant] : null;
  const srcs = [];
  const envs = [];
  for (const l of p.layers) {
    const t0 = t + (l.delay_ms || 0) / 1000;
    let head = ctx.createGain(); // layer input
    const sources = source(l.source, head, t0, mul, p.looped || v.looping);
    srcs.push(...sources);
    let node = head;
    if (l.filter) {
      const f = ctx.createBiquadFilter();
      f.type = filterType[l.filter.kind] || 'lowpass';
      f.Q.value = l.filter.q ?? 0.707;
      if (tone) f.frequency.setValueAtTime(Math.max(20, tone[0]), t0);
      else sweep(f.frequency, l.filter.hz, t0, 1);
      node.connect(f);
      node = f;
    }
    if (l.crush_bits || l.drive_pct) {
      const ws = ctx.createWaveShaper();
      ws.curve = shaperCurve(l.crush_bits || 0, l.drive_pct || 0);
      node.connect(ws);
      node = ws;
    }
    if (l.am_hz) {
      const am = ctx.createGain();
      am.gain.value = 0.5;
      const lfo = ctx.createOscillator();
      lfo.frequency.value = l.am_hz;
      const depth = ctx.createGain();
      depth.gain.value = 0.5;
      lfo.connect(depth).connect(am.gain);
      lfo.start(t0);
      srcs.push(lfo);
      node.connect(am);
      node = am;
    }
    const env = ctx.createGain();
    const peak = dbToGain(l.gain_db) * (tone ? tone[1] : 1);
    envelope(env.gain, l.env, t0, peak, p.looped || v.looping);
    node.connect(env).connect(out);
    envs.push({ env, peak });
  }
  return { out, pan, srcs, sends, envs };
}

function source(s, into, t, mul, looping) {
  const made = [];
  if (s.Osc) {
    const o = ctx.createOscillator();
    o.type = waveType[s.Osc.wave] || 'sine';
    sweep(o.frequency, s.Osc.hz, t, mul);
    o.connect(into);
    made.push(o);
  } else if (s.Noise) {
    const n = ctx.createBufferSource();
    n.buffer = noiseFor(s.Noise);
    n.loop = true;
    n.playbackRate.value = mul;
    n.connect(into);
    made.push(n);
  } else if (s.Partials) {
    const g = ctx.createGain();
    g.gain.value = 1 / Math.max(1, s.Partials.length);
    g.connect(into);
    for (const hz of s.Partials) {
      const o = ctx.createOscillator();
      o.frequency.value = hz * mul;
      o.connect(g);
      made.push(o);
    }
  } else if (s.Fm) {
    const car = ctx.createOscillator();
    const mod = ctx.createOscillator();
    const idx = ctx.createGain();
    sweep(car.frequency, s.Fm.hz, t, mul);
    sweep(mod.frequency, s.Fm.hz, t, mul * s.Fm.ratio);
    const base = (s.Fm.hz.points[0] || 440) * mul;
    idx.gain.value = s.Fm.index * base;
    mod.connect(idx).connect(car.frequency);
    car.connect(into);
    made.push(car, mod);
  } else if (s.Clicks) {
    const c = ctx.createBufferSource();
    c.buffer = clickBuffer(s.Clicks.rate[0], s.Clicks.rate[1]);
    c.loop = true;
    c.connect(into);
    made.push(c);
  }
  for (const m of made) m.start(t, m.buffer ? Math.random() * 1.5 : undefined);
  return made;
}

function envelope(g, e, t, peak, looping) {
  const a = (e.attack_ms || 0) / 1000;
  const d = e.decay_ms / 1000;
  const r = (e.release_ms || 0) / 1000;
  const sus = looping && !e.sustain ? 1 : e.sustain || 0;
  g.setValueAtTime(0, t);
  if (e.reverse) {
    // Swell into the hit, then cut.
    g.linearRampToValueAtTime(peak, t + a + d);
    g.linearRampToValueAtTime(0, t + a + d + 0.01 + r);
    return;
  }
  g.linearRampToValueAtTime(peak, t + Math.max(a, 0.002));
  if (d > 0) g.linearRampToValueAtTime(Math.max(peak * sus, 0), t + a + d);
  if (!looping && sus > 0) g.linearRampToValueAtTime(0, t + a + d + Math.max(r, 0.01));
}

function start(id, v) {
  if (v.clips) {
    startClips(id, v);
    return;
  }
  if (SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch) && isProceduralSuppressed()) {
    return;
  }
  if (SUPPRESSED_WITH_MUSIC_PATCHES.has(v.patch)) {
    dbg.suppressedStarted++;
  }
  const p = patches[v.patch];
  if (!p) {
    dbg.errors++;
    voices.delete(id);
    return;
  }
  const t = ctx.currentTime + 0.005;
  v.node = build(p, v, t);
  if (!v.looping && !p.looped) {
    const end = t + lengthOf(p) + 0.05;
    for (const s of v.node.srcs) s.stop(end);
    const last = v.node.srcs[0];
    if (last) last.onended = () => {
      teardown(v.node);
      if (voices.get(id) === v) voices.delete(id);
    };
  }
}

function release(node, secs) {
  const t = ctx.currentTime;
  node.out.gain.cancelScheduledValues(t);
  node.out.gain.setValueAtTime(node.out.gain.value, t);
  node.out.gain.linearRampToValueAtTime(0, t + secs);
  for (const s of node.srcs) {
    try {
      s.stop(t + secs + 0.02);
    } catch (e) {}
  }
  setTimeout(() => teardown(node), (secs + 0.1) * 1000);
}

function teardown(node) {
  if (!node || node.dead) return;
  node.dead = true;
  try {
    node.pan.disconnect();
    for (const s of node.sends) s.disconnect();
  } catch (e) {}
}

// Film branch only. Rebuild just the game's spot effects on a disconnected
// offline graph. No speaker, microphone, media element or soundtrack.
window.__filmEffects = async (cues, seconds) => {
  const offline = new OfflineAudioContext(2, Math.ceil(48000 * seconds), 48000);
  const previous = [ctx, bus.Sfx, noise, clicks];
  try {
    ctx = offline;
    noise = {};
    clicks = new Map();
    const main = ctx.createGain();
    main.gain.value = 0.86;
    main.connect(ctx.destination);
    bus.Sfx = {gain:main};
    for (const [when,name,pan,gain] of cues) {
      if (!patches[name]) throw Error('missing effect '+name);
      const voice = build(patches[name],{gain,pan,bus:'Sfx',looping:false},when);
      for (const s of voice.srcs) s.stop(when + lengthOf(patches[name]) + 0.1);
    }
  } finally {
    [ctx, bus.Sfx, noise, clicks] = previous;
  }
  const rendered = await offline.startRendering();
  const [left,right] = [rendered.getChannelData(0),rendered.getChannelData(1)];
  const pcm=new Int16Array(left.length*2);
  let peak=0;
  for(let i=0;i<left.length;i++){
    peak=Math.max(peak,Math.abs(left[i]),Math.abs(right[i]));
    pcm[i*2]=Math.tanh(left[i])*30000;
    pcm[i*2+1]=Math.tanh(right[i])*30000;
  }
  if(!(peak>0.01)) throw Error('silent '+peak);
  let out='';
  const u=new Uint8Array(pcm.buffer);
  for(let i=0;i<u.length;i+=8192)out+=String.fromCharCode(...u.subarray(i,i+8192));
  return btoa(out);
};
