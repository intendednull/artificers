#!/usr/bin/env node
// Playtest browser seat harness for Artificers agent playtesters.
//
// Built on scripts/qa-seat.mjs:
// - Strictly uses real hit-tested CDP mouse/keyboard/touch input (never semantic act/cmd).
// - Always launches Chromium with --mute-audio.
// - Adds read-only Arena spatial readout (__artificers_game.observe("brief") + state()) and
//   Party/Shared-Lab readout into ui.md so LLM players can aim and strategize without screenshots.
// - Adds real-CDP in-game feedback iframe submission (`submit_feedback`) with mandatory
//   `[agent playtest]` tagging, privacy scrubbing, and local JSONL ledgering.
// - Adds `navigate`, `screenshot`, `resize`, and `keep-welcome` support.

import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  appendFile,
  mkdir,
  open,
  readFile,
  readdir,
  rename,
  rm,
  stat,
  writeFile,
} from 'node:fs/promises';
import { rmSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { acceptWelcome, assertNoWelcome } from '../welcome-e2e.mjs';

const UI_BRIDGE_GLOBAL = '__artificers_ui';
const GAME_BRIDGE_GLOBAL = '__artificers_game';
const PARTY_BRIDGE_GLOBAL = '__artificers_party';
const DOM_IDS = {
  canvas: 'artificers',
  kbBar: 'artificers-kb-bar',
  kbInput: 'artificers-kb-input',
  kbDone: 'artificers-kb-done',
  kbPaste: 'artificers-kb-paste',
};

const DEFAULT_RELAY = 'https://artificers.fly.dev';
const FORBIDDEN_FEEDBACK_RE = /(arp1-(?:answer|invite)-|[?#&](?:p|p2p|party|room|sync)=|secret=|token=)/i;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function parseViewport(raw) {
  const m = String(raw ?? '').trim().match(/^(\d+)x(\d+)$/i);
  if (!m) throw new Error(`invalid viewport ${JSON.stringify(raw)} (expected WxH)`);
  const w = Number(m[1]);
  const h = Number(m[2]);
  if (w < 200 || h < 200 || w > 4096 || h > 4096) {
    throw new Error(`viewport out of range: ${w}x${h}`);
  }
  return { w, h };
}

function isPhoneViewport(w, h) {
  return w <= 960 && h <= 480;
}

function normalizeTurnTimer(raw) {
  if (!raw) return null;
  const s = String(raw).trim().toLowerCase();
  if (s === '15' || s === '15s') return '15s';
  if (s === '20' || s === '20s' || s === '20s (default)' || s === 'default') return '20s (Default)';
  if (s === '30' || s === '30s') return '30s';
  if (s === 'unlimited' || s === 'inf' || s === 'none' || s === '∞' || s === '0') return 'Unlimited';
  return String(raw).trim();
}

function parseArgs(argv) {
  const opts = {
    dirs: [],
    seats: [],
    name: null,
    viewport: '1280x720',
    touchOverride: null,
    relayOrigin: process.env.RELAY_ORIGIN ?? DEFAULT_RELAY,
    turnTimer: null,
    events: 24,
    pollMs: 60,
    stepTimeoutMs: 35_000,
    keepWelcome: true,
    alwaysScreenshot: false,
    ledgerPath: null,
    verbose: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--verbose') opts.verbose = true;
    else if (a === '--touch') opts.touchOverride = true;
    else if (a === '--no-touch') opts.touchOverride = false;
    else if (a === '--skip-welcome') opts.keepWelcome = false;
    else if (a === '--keep-welcome') opts.keepWelcome = true;
    else if (a === '--always-screenshot') opts.alwaysScreenshot = true;
    else if (a === '--dir') opts.dirs.push(argv[++i]);
    else if (a === '--seat') opts.seats.push(argv[++i]);
    else if (a === '--name') opts.name = argv[++i];
    else if (a === '--viewport' || a === '--size') opts.viewport = argv[++i];
    else if (a === '--relay-origin') opts.relayOrigin = argv[++i];
    else if (a === '--turn-timer') opts.turnTimer = argv[++i];
    else if (a === '--events') opts.events = Number(argv[++i]);
    else if (a === '--poll-ms') opts.pollMs = Number(argv[++i]);
    else if (a === '--step-timeout') opts.stepTimeoutMs = Number(argv[++i]) * 1000;
    else if (a === '--ledger') opts.ledgerPath = resolve(argv[++i]);
    else throw new Error(`unknown argument: ${a}`);
  }
  return opts;
}

function buildSeatConfigs(opts) {
  const defVp = parseViewport(opts.viewport);
  const configs = [];
  for (const spec of opts.seats) {
    const eq = spec.indexOf('=');
    if (eq <= 0) throw new Error(`invalid --seat ${JSON.stringify(spec)} (expected NAME=DIR[@WxH])`);
    const name = spec.slice(0, eq);
    const rest = spec.slice(eq + 1);
    const at = rest.lastIndexOf('@');
    let dirPart = rest;
    let vp = defVp;
    if (at > 0 && /^\d+x\d+$/i.test(rest.slice(at + 1))) {
      dirPart = rest.slice(0, at);
      vp = parseViewport(rest.slice(at + 1));
    }
    const touch = opts.touchOverride ?? isPhoneViewport(vp.w, vp.h);
    configs.push({ name, dir: resolve(dirPart), w: vp.w, h: vp.h, touch });
  }
  for (let i = 0; i < opts.dirs.length; i++) {
    const dir = resolve(opts.dirs[i]);
    const name = opts.dirs.length === 1 && opts.name ? opts.name : basename(dir) || `seat${i + 1}`;
    const touch = opts.touchOverride ?? isPhoneViewport(defVp.w, defVp.h);
    configs.push({ name, dir, w: defVp.w, h: defVp.h, touch });
  }
  if (configs.length === 0) throw new Error('at least one --dir or --seat is required');
  return configs;
}

async function atomicWrite(path, data) {
  const tmp = `${path}.tmp.${process.pid}.${Math.random().toString(16).slice(2, 8)}`;
  await writeFile(tmp, data);
  await rename(tmp, path);
}

const KEYS = {
  Escape: ['Escape', 27],
  Enter: ['Enter', 13],
  Space: [' ', 32, ' '],
  Comma: [',', 188, ','],
  Period: ['.', 190, '.'],
  Slash: ['/', 191, '/'],
  Minus: ['-', 189, '-'],
  Equal: ['=', 187, '='],
  BracketLeft: ['[', 219, '['],
  BracketRight: [']', 221, ']'],
  Backspace: ['Backspace', 8],
  Delete: ['Delete', 46],
  Tab: ['Tab', 9],
  ArrowLeft: ['ArrowLeft', 37],
  ArrowUp: ['ArrowUp', 38],
  ArrowRight: ['ArrowRight', 39],
  ArrowDown: ['ArrowDown', 40],
  ShiftLeft: ['Shift', 16],
  ControlLeft: ['Control', 17],
  AltLeft: ['Alt', 18],
  MetaLeft: ['Meta', 91],
  F8: ['F8', 119],
  F9: ['F9', 120],
};

function normalizeKeyCode(raw) {
  if (KEYS[raw]) return raw;
  const aliases = {
    Esc: 'Escape',
    Left: 'ArrowLeft',
    Right: 'ArrowRight',
    Up: 'ArrowUp',
    Down: 'ArrowDown',
    ' ': 'Space',
  };
  if (aliases[raw]) return aliases[raw];
  if (/^[a-z]$/i.test(raw)) return `Key${raw.toUpperCase()}`;
  if (/^[0-9]$/.test(raw)) return `Digit${raw}`;
  return raw;
}

const CHAR_KEYS = {
  '.': ['Period', 190], '>': ['Period', 190],
  ',': ['Comma', 188], '<': ['Comma', 188],
  '/': ['Slash', 191], '?': ['Slash', 191],
  ';': ['Semicolon', 186], ':': ['Semicolon', 186],
  "'": ['Quote', 222], '"': ['Quote', 222],
  '[': ['BracketLeft', 219], '{': ['BracketLeft', 219],
  ']': ['BracketRight', 221], '}': ['BracketRight', 221],
  '\\': ['Backslash', 220], '|': ['Backslash', 220],
  '-': ['Minus', 189], '_': ['Minus', 189],
  '=': ['Equal', 187], '+': ['Equal', 187],
  '`': ['Backquote', 192], '~': ['Backquote', 192],
  '!': ['Digit1', 49], '@': ['Digit2', 50], '#': ['Digit3', 51],
  '$': ['Digit4', 52], '%': ['Digit5', 53], '^': ['Digit6', 54],
  '&': ['Digit7', 55], '*': ['Digit8', 56], '(': ['Digit9', 57],
  ')': ['Digit0', 48],
};

function charKeyInfo(ch) {
  if (/^[a-z]$/i.test(ch)) return { code: `Key${ch.toUpperCase()}`, vk: ch.toUpperCase().charCodeAt(0) };
  if (/^[0-9]$/.test(ch)) return { code: `Digit${ch}`, vk: ch.charCodeAt(0) };
  if (ch === ' ') return { code: 'Space', vk: 32 };
  if (CHAR_KEYS[ch]) return { code: CHAR_KEYS[ch][0], vk: CHAR_KEYS[ch][1] };
  return { code: '', vk: 0 };
}

function keyInfo(code) {
  if (KEYS[code]) {
    const [key, vk, text] = KEYS[code];
    return { key, vk, ...(text !== undefined ? { text } : {}) };
  }
  let m;
  if ((m = code.match(/^Key([A-Z])$/))) {
    return { key: m[1].toLowerCase(), vk: m[1].charCodeAt(0), text: m[1].toLowerCase() };
  }
  if ((m = code.match(/^Digit([0-9])$/))) {
    return { key: m[1], vk: m[1].charCodeAt(0), text: m[1] };
  }
  return { key: code, vk: 0 };
}

function mdCell(v) {
  if (v === null || v === undefined || v === '') return '—';
  return String(v).replace(/\|/g, '\\|').replace(/\r?\n/g, ' ');
}

function fmtBounds(b) {
  if (!b) return 'none';
  const r = (n) => (Number.isInteger(n) ? String(n) : n.toFixed(1));
  return `${r(b.x)},${r(b.y)},${r(b.w)},${r(b.h)}`;
}

function centerOf(b) {
  return { x: b.x + b.w / 2, y: b.y + b.h / 2 };
}

function nowTime() {
  return new Date().toISOString().slice(11, 23);
}

function pidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e?.code === 'EPERM';
  }
}

// One daemon per seat directory. A duplicate daemon would truncate commands.jsonl/acks.jsonl and
// bind the same live seat twice; fail fast with a clear message instead (Round 2 startup glitch).
async function acquireSeatLocks(configs) {
  const locks = [];
  const seen = new Set();
  try {
    for (const cfg of configs) {
      await mkdir(cfg.dir, { recursive: true });
      const lockPath = join(cfg.dir, '.playtest-seat.lock');
      if (seen.has(lockPath)) {
        throw new Error(`seat ${cfg.name}: duplicate seat directory ${cfg.dir} in one daemon`);
      }
      seen.add(lockPath);
      for (let attempt = 0; attempt < 2; attempt++) {
        try {
          const fh = await open(lockPath, 'wx');
          await fh.writeFile(
            JSON.stringify({ pid: process.pid, seat: cfg.name, started_at: new Date().toISOString() }) + '\n',
          );
          await fh.close();
          locks.push(lockPath);
          break;
        } catch (e) {
          if (e?.code !== 'EEXIST') throw e;
          let info = null;
          try {
            info = JSON.parse(await readFile(lockPath, 'utf8'));
          } catch {}
          const owner = Number(info?.pid);
          if (owner && owner !== process.pid && pidAlive(owner)) {
            throw new Error(
              `seat ${cfg.name}: another playtest-seat daemon (pid ${owner}) is already using ${cfg.dir}; ` +
                'stop it or use a different seat directory',
            );
          }
          await rm(lockPath, { force: true }).catch(() => {});
        }
      }
    }
    return locks;
  } catch (e) {
    for (const p of locks) await rm(p, { force: true }).catch(() => {});
    throw e;
  }
}

function validateArrp(bytes) {
  if (bytes.length < 20) throw new Error(`replay download too short (${bytes.length} bytes)`);
  if (bytes.length > 4 * 1024 * 1024) throw new Error(`replay download exceeds 4 MiB (${bytes.length} bytes)`);
  if (bytes.subarray(0, 4).toString('ascii') !== 'ARRP') {
    throw new Error(`replay download lacks ARRP magic (got ${JSON.stringify(bytes.subarray(0, 4).toString('latin1'))})`);
  }
  const format = bytes.readUInt16LE(4);
  const flags = bytes.readUInt16LE(6);
  const bodyLen = bytes.readUInt32LE(8);
  if (format !== 1) throw new Error(`unsupported ARRP format ${format}`);
  if (flags !== 0) throw new Error(`unexpected ARRP flags ${flags}`);
  if (bytes.length !== 12 + bodyLen + 8) {
    throw new Error(`ARRP length mismatch: file ${bytes.length}, header expects ${12 + bodyLen + 8}`);
  }
  return { format, flags, body_len: bodyLen };
}

class PlaytestSeat {
  constructor(cfg, { send, evaluate, pageUrl, turnTimer, maxEvents, keepWelcome, alwaysScreenshot, ledgerPath, verbose }) {
    this.name = cfg.name;
    this.dir = cfg.dir;
    this.w = cfg.w;
    this.h = cfg.h;
    this.touch = cfg.touch;
    this.send = send;
    this.evaluate = evaluate;
    this.pageUrl = pageUrl;
    this.turnTimer = turnTimer;
    this.maxEvents = Math.max(1, maxEvents);
    this.keepWelcome = keepWelcome;
    this.alwaysScreenshot = alwaysScreenshot;
    this.ledgerPath = ledgerPath;
    this.verbose = verbose;

    this.browserContextId = null;
    this.targetId = null;
    this.sid = null;

    this.commandsPath = join(this.dir, 'commands.jsonl');
    this.acksPath = join(this.dir, 'acks.jsonl');
    this.uiMdPath = join(this.dir, 'ui.md');
    this.screenPath = join(this.dir, 'screen.png');
    this.metaPath = join(this.dir, 'meta.json');

    this.readOffset = 0;
    this.lineBuf = '';
    this.seq = 0;
    this.mods = 0;
    this.nextTouchId = 1;
    this.consoleErrors = [];
    this.events = [];
    this.prevState = null;
    this.configuredRooms = new Set();
    this.recording = null;
    this.closed = false;
    this.ready = false;
    this.busy = false;
  }

  log(msg) {
    if (this.verbose) console.log(`[seat:${this.name}] ${msg}`);
  }

  recordEvent(line) {
    const rec = this.recording;
    if (!rec || rec.stopping) return;
    const now = Date.now();
    const row = JSON.stringify({
      elapsed_s: Number(((now - rec.startedWallMs) / 1000).toFixed(3)),
      wall_ms: now,
      text: line,
    }) + '\n';
    const p = appendFile(rec.eventsPath, row).catch(() => {});
    rec.pendingWrites.add(p);
    p.finally(() => rec.pendingWrites.delete(p));
  }

  onScreencastFrame(params) {
    // Acknowledge immediately so Chromium keeps emitting compositor frames.
    this.send('Page.screencastFrameAck', { sessionId: params.sessionId }, this.sid).catch(() => {});
    const rec = this.recording;
    if (!rec || rec.stopping) return;
    const idx = ++rec.frameCount;
    const wallMs = Date.now();
    const elapsedS = Number(((wallMs - rec.startedWallMs) / 1000).toFixed(3));
    const cdpTs = typeof params.metadata?.timestamp === 'number' ? params.metadata.timestamp : null;
    const ext = rec.format === 'png' ? 'png' : 'jpg';
    const file = `f_${String(idx).padStart(6, '0')}.${ext}`;
    const buf = Buffer.from(params.data, 'base64');
    const p = (async () => {
      await writeFile(join(rec.framesDir, file), buf);
      await appendFile(
        rec.framesLogPath,
        JSON.stringify({ idx, file, wall_ms: wallMs, elapsed_s: elapsedS, cdp_ts: cdpTs }) + '\n',
      );
    })().catch((e) => {
      this.log(`screencast frame #${idx} write failed: ${e.message}`);
    });
    rec.pendingWrites.add(p);
    p.finally(() => rec.pendingWrites.delete(p));
  }

  pushEvent(line) {
    const entry = `[${nowTime()}] ${line}`;
    if (this.events.length > 0 && this.events.at(-1).slice(15) === line) return;
    this.events.push(entry);
    while (this.events.length > this.maxEvents) this.events.shift();
    this.recordEvent(line);
  }

  onConsoleError(text) {
    this.consoleErrors.push(text);
    this.pushEvent(`console_error: ${text}`);
  }

  async uiRead(method, arg) {
    const argExpr = arg === undefined ? '' : JSON.stringify(arg);
    return this.evaluate(`window[${JSON.stringify(UI_BRIDGE_GLOBAL)}].${method}(${argExpr})`, this.sid);
  }

  async snapshot() {
    return this.uiRead('snapshot');
  }

  async view() {
    return this.uiRead('view');
  }

  async options(id) {
    return this.uiRead('options', id);
  }

  async gameReadOnly() {
    return this.evaluate(
      `(() => {
        const g = window[${JSON.stringify(GAME_BRIDGE_GLOBAL)}];
        if (!g || typeof g.state !== 'function') return null;
        let state = null;
        try { state = g.state(); } catch { return null; }
        let obs = null;
        if (state && state.running && !state.sandbox && typeof g.observe === 'function') {
          try { obs = g.observe('brief'); } catch {}
        }
        return { state, obs };
      })()`,
      this.sid,
    ).catch(() => null);
  }

  async partyReadOnly() {
    return this.evaluate(
      `(() => {
        const p = window[${JSON.stringify(PARTY_BRIDGE_GLOBAL)}];
        if (!p) return null;
        return {
          in_party: !!p.in_party,
          state: p.state ?? null,
          role: p.role ?? null,
          members: p.members ?? null,
          rejoins: p.rejoins ?? null,
        };
      })()`,
      this.sid,
    ).catch(() => null);
  }

  async feedbackOverlayState() {
    return this.evaluate(
      `(() => {
        const f = document.querySelector('dialog[data-qa="overlay.feedback"] iframe');
        if (!f) return { open: false };
        const d = f.contentDocument;
        if (!d) return { open: true, ready: false };
        const $ = (id) => d.getElementById(id);
        return {
          open: true,
          ready: !!($('include') && !$('include').hidden),
          receipt: !!($('receipt') && !$('receipt').hidden),
          status: $('status') && !$('status').hidden ? $('status').textContent : '',
          info: $('info') ? $('info').textContent : '',
          details_checked: !!$('details')?.checked,
          send_disabled: !!$('send')?.disabled,
          chars: $('message') ? $('message').value.length : 0,
        };
      })()`,
      this.sid,
    ).catch(() => ({ open: false }));
  }

  async kbBarState() {
    return this.evaluate(
      `(() => {
        const bar = document.getElementById(${JSON.stringify(DOM_IDS.kbBar)});
        if (!bar || bar.dataset.open !== '1') return { open: false };
        const inp = document.getElementById(${JSON.stringify(DOM_IDS.kbInput)});
        const done = document.getElementById(${JSON.stringify(DOM_IDS.kbDone)});
        const paste = document.getElementById(${JSON.stringify(DOM_IDS.kbPaste)});
        const rect = (el) => {
          if (!el || el.hidden) return null;
          const r = el.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) return null;
          return { x: r.left, y: r.top, w: r.width, h: r.height };
        };
        return {
          open: true,
          focused: !!inp && document.activeElement === inp,
          value: inp ? inp.value : '',
          done: rect(done),
          paste: rect(paste),
        };
      })()`,
      this.sid,
    );
  }

  async init() {
    await mkdir(this.dir, { recursive: true });
    await writeFile(this.commandsPath, '');
    await writeFile(this.acksPath, '');

    const { browserContextId } = await this.send('Target.createBrowserContext', {}, '');
    this.browserContextId = browserContextId;
    const { targetId } = await this.send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    this.targetId = targetId;
    const { sessionId } = await this.send('Target.attachToTarget', { targetId, flatten: true }, '');
    this.sid = sessionId;

    await this.send('Runtime.enable', {}, this.sid);
    await this.send('Page.enable', {}, this.sid);
    await this.applyViewport(this.w, this.h, this.touch);

    await this.send('Page.navigate', { url: this.pageUrl }, this.sid);
    await this.waitBridgeReady();
    if (!this.keepWelcome) {
      await acceptWelcome({ send: this.send, evaluate: this.evaluate, sid: this.sid, mobile: this.touch });
    }

    if (!this.touch && !this.keepWelcome) {
      await this.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 }, this.sid);
      await this.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 1, y: 1, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
      await this.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 1, y: 1, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
      await this.synced();
    }

    this.ready = true;
    await this.refreshEyes({ captureScreen: this.alwaysScreenshot });
    this.log(`ready (${this.w}x${this.h}, touch=${this.touch}, keepWelcome=${this.keepWelcome}) at ${this.pageUrl}`);
  }

  async applyViewport(w, h, touch) {
    this.w = w;
    this.h = h;
    this.touch = touch;
    await this.send(
      'Emulation.setDeviceMetricsOverride',
      { width: this.w, height: this.h, deviceScaleFactor: 1, mobile: this.touch },
      this.sid,
    );
    await this.send('Emulation.setTouchEmulationEnabled', { enabled: this.touch, maxTouchPoints: 5 }, this.sid);
  }

  async waitBridgeReady(timeoutMs = 180_000) {
    const t0 = Date.now();
    while (!(await this.evaluate(`!!window[${JSON.stringify(UI_BRIDGE_GLOBAL)}]`, this.sid).catch(() => false))) {
      if (Date.now() - t0 > timeoutMs) throw new Error(`${this.name}: bridge ${UI_BRIDGE_GLOBAL} never appeared`);
      await sleep(200);
    }
    await this.synced(30_000);
  }

  async synced(timeoutMs = 20_000) {
    const v0 = await this.view();
    const targetFrame = v0.frame + 2;
    const t0 = Date.now();
    for (;;) {
      const v = await this.view();
      if (v.synced && v.frame >= targetFrame) return v;
      if (Date.now() - t0 > timeoutMs) {
        if (v.frame > v0.frame) return v;
        throw new Error(`${this.name}: view never synced (frame ${v0.frame} -> ${v.frame})`);
      }
      await sleep(16);
    }
  }

  recordSnapshotEvents(snap) {
    const nodes = snap.nodes ?? {};
    const screen = snap.active_screen ?? '';
    const modals = snap.open_modals ?? [];
    const phase = nodes['hud.phase']?.value ?? null;
    const banner = nodes['hud.banner.turn']?.value ?? null;
    const round = nodes['hud.round.counter']?.value ?? null;
    const castWarn = nodes['badge.hud.cast_warn']?.error_text ?? null;

    const toasts = new Map();
    const errs = new Map();
    const hps = new Map();
    for (const [id, n] of Object.entries(nodes)) {
      if (n.role === 'Toast' || id.startsWith('toast.') || id === 'hud.toast.callout') {
        toasts.set(id, n.value ? `${n.label}: ${n.value}` : n.label);
      }
      if (id.startsWith('err.')) {
        errs.set(id, n.error_text ?? n.label);
      }
      if (/^hud\.artificer\.\d+\.hp$/.test(id)) {
        hps.set(id, { label: n.label, hp: n.value ?? '' });
      }
    }

    const p = this.prevState;
    if (!p) {
      this.pushEvent(`boot: screen=${screen}${modals.length ? ` modals=${modals.join(',')}` : ''}`);
      for (const [id, msg] of toasts) this.pushEvent(`toast ${id}: ${msg}`);
      for (const [id, msg] of errs) this.pushEvent(`error ${id}: ${msg}`);
    } else {
      if (screen !== p.screen) this.pushEvent(`screen: ${p.screen} -> ${screen}`);
      for (const m of modals) {
        if (!p.modals.includes(m)) this.pushEvent(`modal+: ${m}`);
      }
      for (const m of p.modals) {
        if (!modals.includes(m)) this.pushEvent(`modal-: ${m}`);
      }
      if (phase !== p.phase && (phase !== null || p.phase !== null)) {
        this.pushEvent(`phase: ${p.phase ?? 'none'} -> ${phase ?? 'none'}${banner ? ` (${banner})` : ''}`);
      } else if (banner !== p.banner && banner !== null) {
        this.pushEvent(`turn: ${banner}${round ? ` (${round})` : ''}`);
      }
      for (const [id, msg] of toasts) {
        if (p.toasts.get(id) !== msg) this.pushEvent(`toast ${id}: ${msg}`);
      }
      for (const [id, msg] of errs) {
        if (p.errs.get(id) !== msg) this.pushEvent(`error ${id}: ${msg}`);
      }
      if (castWarn && castWarn !== p.castWarn) {
        this.pushEvent(`cast_warn: ${castWarn}`);
      }
      for (const [id, cur] of hps) {
        const old = p.hps.get(id);
        if (old && old.hp !== cur.hp) {
          this.pushEvent(`hp ${id} (${cur.label}): ${old.hp} -> ${cur.hp}`);
        }
      }
    }

    this.prevState = { screen, modals: [...modals], phase, banner, round, castWarn, toasts, errs, hps };
  }

  formatArenaSection(game) {
    if (!game?.state?.running) return [];
    const st = game.state;
    const obs = game.obs;
    const out = ['## Arena State (read-only)', ''];
    out.push(
      `- map: ${st.level_title ?? 'unknown'} | sandbox: ${Boolean(st.sandbox)} | phase: ${st.phase} | round: ${st.round} | turn: ${st.turn} | active_seat: ${st.active_seat ?? 'none'} | your_seats: ${JSON.stringify(st.your_seats ?? [])} | ticks_left: ${st.ticks_left ?? 'none'}`,
    );
    if (st.outcome) out.push(`- outcome: ${JSON.stringify(st.outcome)}`);

    if (obs) {
      const [aw, ah] = obs.arena ?? [512, 288];
      const ppc = Math.min(this.w / aw, this.h / ah);
      const toScreen = ([wx, wy]) => [
        Math.round(this.w / 2 + (wx - aw / 2) * ppc),
        Math.round(this.h / 2 + (wy - ah / 2) * ppc),
      ];
      out.push(
        `- arena: ${aw}x${ah} (zoom1 ppc=${ppc.toFixed(2)}) | you: ${obs.you ?? 'none'} | your_turn: ${Boolean(obs.your_turn)} | wind: ${obs.wind} | gravity: ${obs.gravity} | sudden_death: ${obs.sudden_death?.mode ?? 'off'} (starts Rd ${obs.sudden_death?.starts_round ?? '?'}, active=${Boolean(obs.sudden_death?.active)})`,
      );
      out.push('');
      if (Array.isArray(obs.artificers) && obs.artificers.length > 0) {
        out.push('| id | team | you/ally | hp | world (x,y) | approx_screen (sx,sy) | status | standing | los | danger |');
        out.push('| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |');
        for (const a of obs.artificers) {
          const [sx, sy] = a.pos ? toScreen(a.pos) : ['?', '?'];
          const rel = a.you ? 'YOU' : a.ally ? 'ALLY' : 'FOE';
          const ko = a.knocked_out ? 'KO' : String(a.hp);
          const status = Array.isArray(a.status) && a.status.length ? a.status.join(',') : '—';
          const los = a.los ? (a.los.clear ? 'clear' : `blocked(${a.los.first_mat ?? '?'})`) : '—';
          out.push(
            `| ${mdCell(a.id)} | ${mdCell(a.team)} | ${rel} | ${ko} | ${a.pos ? `${a.pos[0]},${a.pos[1]}` : '—'} | ${sx},${sy} | ${mdCell(status)} | ${mdCell(a.standing_on)} | ${mdCell(los)} | ${mdCell(a.danger)} |`,
          );
        }
        out.push('');
      }
      if (Array.isArray(obs.spells) && obs.spells.length > 0) {
        out.push('| slot | name | cd | ready | ult | delivery | summary |');
        out.push('| :--- | :--- | :--- | :--- | :--- | :--- | :--- |');
        for (const s of obs.spells) {
          out.push(
            `| ${s.slot} | ${mdCell(s.name)} | ${s.cd ?? 0}/${s.cooldown ?? 0} | ${s.ready ? 'yes' : 'no'} | ${s.ult ? 'ULT' : 'std'} | ${mdCell(s.delivery)} | ${mdCell(s.summary ?? (s.modules ? s.modules.join('+') : ''))} |`,
          );
        }
        out.push('');
      }
      if (Array.isArray(obs.hazards) && obs.hazards.length > 0) {
        out.push(
          '- hazards: ' +
            obs.hazards
              .slice(0, 8)
              .map((h) => {
                const bbox = Array.isArray(h.bbox)
                  ? `[${h.bbox.join(',')}]`
                  : h.pos
                    ? `(${h.pos[0]},${h.pos[1]})`
                    : '?';
                const extra = [
                  h.cells != null ? `${h.cells} cells` : null,
                  h.near ? `near ${h.near}` : null,
                ].filter(Boolean);
                return `${h.mat ?? h.kind ?? 'haz'}@${bbox}${extra.length ? ` ${extra.join(', ')}` : ''}`;
              })
              .join('; '),
        );
      }
      if (Array.isArray(obs.events) && obs.events.length > 0) {
        out.push('- recent_sim_events:');
        for (const ev of obs.events.slice(-8)) out.push(`  - ${ev}`);
      }
    }
    out.push('');
    return out;
  }

  async refreshEyes({ captureScreen = this.alwaysScreenshot } = {}) {
    const snap = await this.snapshot();
    const view = await this.view();
    const kb = await this.kbBarState().catch(() => ({ open: false }));
    const fb = await this.feedbackOverlayState().catch(() => ({ open: false }));
    const game = await this.gameReadOnly();
    const party = await this.partyReadOnly();
    let openOptions = null;
    if (view.open_select) {
      openOptions = await this.options(view.open_select).catch(() => null);
    }
    this.recordSnapshotEvents(snap);

    const nodes = snap.nodes ?? {};
    const phase = nodes['hud.phase']?.value ?? 'none';
    const whoseTurn = nodes['hud.banner.turn']?.value ?? 'none';
    const turnTimer = nodes['hud.timer.turn']?.value ?? 'none';
    const retreatBar = nodes['hud.bar.retreat']?.value ?? null;
    const retreatMs = nodes['hud.retreat_remaining_ms']?.value ?? null;
    const round = nodes['hud.round.counter']?.value ?? 'none';
    const wind = nodes['hud.wind.vane']?.value ?? 'none';
    const net = nodes['hud.net.transport']?.value ?? nodes['badge.lobby.transport']?.value ?? 'none';

    const timers = [`turn=${turnTimer}`];
    if (retreatBar !== null) timers.push(`retreat=${retreatBar}`);
    if (retreatMs !== null) timers.push(`retreat_ms=${retreatMs}`);

    const lines = [
      '# Playtest Seat UI Snapshot',
      '',
      `- seat: ${this.name}`,
      `- timestamp: ${new Date().toISOString()}`,
      `- viewport: ${this.w}x${this.h} (touch: ${this.touch}, layout: ${snap.layout ?? view.layout ?? 'unknown'})`,
      `- screen: ${snap.active_screen ?? 'unknown'}`,
      `- modals: ${(snap.open_modals?.length ? snap.open_modals.join(', ') : 'none')}`,
      `- settled: ${Boolean(snap.settled)}`,
      `- focus: ${view.focus ?? 'none'}`,
      `- open_select: ${view.open_select ?? 'none'}`,
      `- feedback_overlay: ${fb.open ? `open (ready=${fb.ready}, receipt=${fb.receipt}, info=${JSON.stringify(fb.info)}, status=${JSON.stringify(fb.status)})` : 'closed'}`,
      `- kb_bar: ${kb.open ? `open (focused=${kb.focused}, value=${JSON.stringify(kb.value)})` : 'closed'}`,
      `- turn_phase: ${phase}`,
      `- whose_turn: ${whoseTurn}`,
      `- round: ${round}`,
      `- timers: ${timers.join(', ')}`,
      `- wind: ${wind}`,
      `- network: ${net}`,
      `- console_errors: ${this.consoleErrors.length}`,
      '',
    ];

    if (party?.in_party || view.hub?.shared) {
      lines.push('## Party & Shared Lab (read-only)', '');
      if (party?.in_party) {
        lines.push(`- party: state=${party.state} role=${party.role} members=${JSON.stringify(party.members)} rejoins=${party.rejoins}`);
      }
      if (view.hub?.shared) {
        const sh = view.hub.shared;
        lines.push(`- shared_lab: kind=${sh.kind} status=${sh.status} seat=${sh.seat} peers=${sh.peers} epoch=${sh.epoch} tick=${sh.tick}`);
      }
      lines.push('');
    }

    lines.push(...this.formatArenaSection(game));

    if (view.open_select && Array.isArray(openOptions)) {
      lines.push(`## Open Select Options (\`${view.open_select}\`)`, '');
      lines.push('| option | enabled | bounds |');
      lines.push('| :--- | :--- | :--- |');
      for (const o of openOptions) {
        lines.push(`| ${mdCell(o.label)} | ${o.enabled ? 'yes' : 'no'} | ${fmtBounds(o.rect)} |`);
      }
      lines.push('');
    }

    const entries = Object.entries(nodes);
    lines.push(`## Visible Nodes (${entries.length})`, '');
    lines.push('| id | role | label | value | flags | bounds |');
    lines.push('| :--- | :--- | :--- | :--- | :--- | :--- |');
    for (const [id, n] of entries) {
      const flags = [];
      flags.push(n.enabled ? 'enabled' : 'disabled');
      if (n.selected) flags.push('selected');
      let val = n.value ?? '';
      if (n.error_text) {
        val = val ? `${val} [err: ${n.error_text}]` : `[err: ${n.error_text}]`;
      }
      lines.push(`| \`${id}\` | ${mdCell(n.role)} | ${mdCell(n.label)} | ${mdCell(val)} | ${flags.join(', ')} | ${fmtBounds(n.bounds)} |`);
    }
    lines.push('');

    lines.push(`## Recent Events / Toasts (last ${this.maxEvents})`, '');
    if (this.events.length === 0) lines.push('- (none)');
    else for (const ev of this.events) lines.push(`- ${ev}`);
    lines.push('');

    if (captureScreen) {
      const { data } = await this.send('Page.captureScreenshot', { format: 'png' }, this.sid);
      await atomicWrite(this.screenPath, Buffer.from(data, 'base64'));
    }
    await atomicWrite(this.uiMdPath, lines.join('\n'));
    await atomicWrite(
      this.metaPath,
      JSON.stringify(
        {
          seat: this.name,
          pid: process.pid,
          ready: this.ready,
          closed: this.closed,
          viewport: `${this.w}x${this.h}`,
          touch: this.touch,
          layout: snap.layout ?? view.layout ?? 'unknown',
          url: this.pageUrl,
          screen: snap.active_screen,
          modals: snap.open_modals,
          seq: this.seq,
          console_errors: this.consoleErrors,
          recording: this.recording
            ? {
                name: this.recording.name,
                frames: this.recording.frameCount,
                elapsed_s: Number(((Date.now() - this.recording.startedWallMs) / 1000).toFixed(1)),
              }
            : null,
          updated_at: new Date().toISOString(),
        },
        null,
        2,
      ) + '\n',
    );
    return snap;
  }

  async mouseEvent(type, p, { button = 'left', buttons = null, clickCount = 1 } = {}) {
    const btnMask = buttons !== null ? buttons : type === 'mouseReleased' || type === 'mouseMoved' ? 0 : button === 'right' ? 2 : button === 'middle' ? 4 : 1;
    await this.send(
      'Input.dispatchMouseEvent',
      {
        type,
        x: p.x,
        y: p.y,
        button: type === 'mouseMoved' && btnMask === 0 ? 'none' : button,
        buttons: btnMask,
        clickCount: type === 'mouseMoved' ? 0 : clickCount,
        modifiers: this.mods,
      },
      this.sid,
    );
  }

  async touchDispatch(type, points) {
    await this.send(
      'Input.dispatchTouchEvent',
      {
        type,
        touchPoints: points.map((p) => ({
          x: Math.round(p.x),
          y: Math.round(p.y),
          id: p.id,
          radiusX: 1,
          radiusY: 1,
          force: type === 'touchEnd' || type === 'touchCancel' ? 0 : 1,
        })),
      },
      this.sid,
    );
  }

  async pointerClick(p, { button = 'left', holdMs = 0 } = {}) {
    if (this.touch && button === 'left') {
      const pt = { id: this.nextTouchId++, x: p.x, y: p.y };
      await this.touchDispatch('touchStart', [pt]);
      if (holdMs > 0) await sleep(holdMs);
      else await this.synced();
      await this.touchDispatch('touchEnd', [pt]);
      await this.synced();
      return;
    }
    await this.mouseEvent('mouseMoved', p);
    await this.synced();
    await this.mouseEvent('mousePressed', p, { button });
    if (holdMs > 0) await sleep(holdMs);
    else await this.synced();
    await this.mouseEvent('mouseReleased', p, { button });
    await this.synced();
  }

  async pointerDrag(points, { stepMs = 16, holdEndMs = 0 } = {}) {
    if (points.length < 2) throw new Error('drag requires at least 2 points');
    if (this.touch) {
      const id = this.nextTouchId++;
      await this.touchDispatch('touchStart', [{ id, x: points[0].x, y: points[0].y }]);
      await this.synced();
      for (const pt of points.slice(1)) {
        await this.touchDispatch('touchMove', [{ id, x: pt.x, y: pt.y }]);
        await sleep(Math.max(8, stepMs));
      }
      if (holdEndMs > 0) await sleep(holdEndMs);
      const last = points.at(-1);
      await this.touchDispatch('touchEnd', [{ id, x: last.x, y: last.y }]);
      await this.synced();
      return;
    }
    await this.mouseEvent('mouseMoved', points[0]);
    await this.synced();
    await this.mouseEvent('mousePressed', points[0], { button: 'left', buttons: 1 });
    await this.synced();
    for (const pt of points.slice(1)) {
      await this.mouseEvent('mouseMoved', pt, { button: 'left', buttons: 1 });
      await sleep(Math.max(8, stepMs));
    }
    if (holdEndMs > 0) await sleep(holdEndMs);
    await this.mouseEvent('mouseReleased', points.at(-1), { button: 'left', buttons: 0 });
    await this.synced();
  }

  async keyEvent(type, code, text) {
    const k = keyInfo(code);
    const outText = text ?? k.text;
    await this.send(
      'Input.dispatchKeyEvent',
      {
        type,
        code,
        key: text ?? k.key,
        windowsVirtualKeyCode: k.vk,
        modifiers: this.mods,
        ...(type === 'keyDown' && outText && !(this.mods & 2) ? { text: outText } : {}),
      },
      this.sid,
    );
  }

  async keyPress(combo, holdMs = 0) {
    const parts = String(combo).split('+');
    const code = normalizeKeyCode(parts.pop());
    const modBits = { Ctrl: ['ControlLeft', 2], Shift: ['ShiftLeft', 8], Alt: ['AltLeft', 1], Meta: ['MetaLeft', 4] };
    for (const m of parts) {
      const entry = modBits[m];
      if (!entry) throw new Error(`unknown key modifier: ${m}`);
      this.mods |= entry[1];
      await this.keyEvent('rawKeyDown', entry[0]);
    }
    await this.keyEvent('keyDown', code);
    if (holdMs > 0) await sleep(holdMs);
    await this.keyEvent('keyUp', code);
    for (const m of [...parts].reverse()) {
      const entry = modBits[m];
      await this.keyEvent('keyUp', entry[0]);
      this.mods &= ~entry[1];
    }
    await this.synced();
  }

  async typeChar(ch) {
    const { code, vk } = charKeyInfo(ch);
    await this.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ch, code, text: ch, windowsVirtualKeyCode: vk }, this.sid);
    await this.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ch, code, windowsVirtualKeyCode: vk }, this.sid);
  }

  async requireNode(id, { requireEnabled = true } = {}) {
    const snap = await this.snapshot();
    const n = snap.nodes?.[id];
    if (!n) throw new Error(`node ${id} is not visible (screen=${snap.active_screen}, modals=${JSON.stringify(snap.open_modals)})`);
    if (requireEnabled && !n.enabled) throw new Error(`node ${id} is disabled`);
    if (!n.bounds) throw new Error(`node ${id} has no bounds`);
    return n;
  }

  async resolvePoint(spec, { requireEnabled = true } = {}) {
    if (typeof spec === 'string') {
      const n = await this.requireNode(spec, { requireEnabled });
      return centerOf(n.bounds);
    }
    if (Array.isArray(spec) && spec.length === 2) {
      return { x: Number(spec[0]), y: Number(spec[1]) };
    }
    if (spec && typeof spec === 'object' && typeof spec.x === 'number' && typeof spec.y === 'number') {
      return { x: spec.x, y: spec.y };
    }
    throw new Error(`invalid point specification: ${JSON.stringify(spec)}`);
  }

  async domRectCenter(selector) {
    const r = await this.evaluate(
      `(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el) return null;
        const b = el.getBoundingClientRect();
        if (b.width <= 0 || b.height <= 0) return null;
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
      })()`,
      this.sid,
    );
    if (!r) throw new Error(`DOM element ${selector} is not visible`);
    return r;
  }

  async tapDomButton(selector) {
    const p = await this.domRectCenter(selector);
    if (this.touch) {
      await this.send(
        'Input.synthesizeTapGesture',
        { x: Math.round(p.x), y: Math.round(p.y), duration: 50, tapCount: 1, gestureSourceType: 'touch' },
        this.sid,
      ).catch(async () => {
        await this.pointerClick(p);
      });
      await this.synced();
      return;
    }
    await this.pointerClick(p);
  }

  async iframeTap(selector) {
    const pt = await this.evaluate(
      `(() => {
        const f = document.querySelector('dialog[data-qa="overlay.feedback"] iframe');
        if (!f || !f.contentDocument) return null;
        const el = f.contentDocument.querySelector(${JSON.stringify(selector)});
        if (!el) return null;
        el.scrollIntoView({ block: 'nearest' });
        const b = el.getBoundingClientRect();
        const p = f.getBoundingClientRect();
        if (b.width <= 0 || b.height <= 0) return null;
        return { x: p.x + b.x + b.width / 2, y: p.y + b.y + b.height / 2 };
      })()`,
      this.sid,
    );
    if (!pt) throw new Error(`feedback iframe element ${selector} not visible`);
    if (this.touch) {
      // Use real touch events (not Input.synthesizeTapGesture): the gesture API does not focus
      // inputs inside the feedback iframe, which caused the Round 2 "chars=0" mobile repro.
      const id = this.nextTouchId++;
      const tap = { id, x: Math.round(pt.x), y: Math.round(pt.y), radiusX: 1, radiusY: 1, force: 1 };
      await this.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [tap] }, this.sid);
      await sleep(50);
      await this.send(
        'Input.dispatchTouchEvent',
        { type: 'touchEnd', touchPoints: [{ ...tap, force: 0 }] },
        this.sid,
      );
    } else {
      await this.mouseEvent('mouseMoved', pt);
      await sleep(30);
      await this.mouseEvent('mousePressed', pt, { button: 'left', buttons: 1 });
      await sleep(30);
      await this.mouseEvent('mouseReleased', pt, { button: 'left', buttons: 0 });
    }
    await sleep(90);
  }

  async doSubmitFeedback(cmd) {
    const kind = String(cmd.kind ?? 'other').toLowerCase();
    if (!['bug', 'idea', 'other'].includes(kind)) {
      throw new Error(`invalid feedback kind ${JSON.stringify(kind)} (expected bug|idea|other)`);
    }
    const message = String(cmd.message ?? '').trim();
    if (!message.startsWith('[agent playtest]')) {
      throw new Error('feedback message MUST start with "[agent playtest]"');
    }
    const chars = Array.from(message).length;
    if (chars === 0 || chars > 1200) {
      throw new Error(`feedback message length ${chars} out of range (1..1200)`);
    }
    if (FORBIDDEN_FEEDBACK_RE.test(message.replace(/\s/g, ''))) {
      throw new Error('feedback message contains forbidden invite/code/token pattern');
    }
    const includeDetails = cmd.include_details !== false;

    let fb = await this.feedbackOverlayState();
    if (!fb.open && cmd.open_via_f8 !== false && !this.touch) {
      await this.keyPress('F8');
    }

    const t0 = Date.now();
    while (Date.now() - t0 < 16_000) {
      fb = await this.feedbackOverlayState();
      if (fb.open && fb.ready) break;
      await sleep(80);
    }
    if (!fb.open || !fb.ready) {
      throw new Error(`feedback overlay did not open/become ready (state=${JSON.stringify(fb)})`);
    }

    // Select kind radio via real CDP click.
    await this.iframeTap(`input[value="${kind}"] + span`);

    // Focus textarea and clear any pre-existing text.
    await this.iframeTap('#message');
    const existingLen = await this.evaluate(
      `document.querySelector('dialog[data-qa="overlay.feedback"] iframe')?.contentDocument?.getElementById('message')?.value?.length ?? 0`,
      this.sid,
    );
    if (existingLen > 0) {
      for (let i = 0; i < existingLen; i++) {
        await this.keyEvent('keyDown', 'Backspace');
        await this.keyEvent('keyUp', 'Backspace');
      }
    }

    // Type message via real CDP input events.
    const lines = message.split('\n');
    for (let li = 0; li < lines.length; li++) {
      for (const ch of lines[li]) {
        await this.send('Input.dispatchKeyEvent', { type: 'char', key: ch, text: ch }, this.sid);
      }
      if (li + 1 < lines.length) {
        await this.send('Input.dispatchKeyEvent', { type: 'keyDown', code: 'Enter', key: 'Enter', windowsVirtualKeyCode: 13, text: '\r' }, this.sid);
        await this.send('Input.dispatchKeyEvent', { type: 'keyUp', code: 'Enter', key: 'Enter', windowsVirtualKeyCode: 13 }, this.sid);
      }
    }
    await sleep(120);

    fb = await this.feedbackOverlayState();
    if (includeDetails && !fb.details_checked) {
      await this.iframeTap('#details');
    } else if (!includeDetails && fb.details_checked) {
      await this.iframeTap('#details');
    }
    await sleep(80);

    fb = await this.feedbackOverlayState();
    const detailsInfo = fb.info;
    if (fb.send_disabled) {
      throw new Error(`feedback #send button is disabled (status=${JSON.stringify(fb.status)}, chars=${fb.chars})`);
    }

    // Click real #send button (triggers event.isTrusted === true).
    await this.iframeTap('#send');

    const sendStart = Date.now();
    let delivered = false;
    let statusMsg = '';
    while (Date.now() - sendStart < 18_000) {
      fb = await this.feedbackOverlayState();
      if (fb.receipt) {
        delivered = true;
        break;
      }
      if (fb.status && !fb.send_disabled) {
        statusMsg = fb.status;
        break;
      }
      await sleep(100);
    }

    const record = {
      timestamp: new Date().toISOString(),
      seat: this.name,
      persona: cmd.persona ?? this.name,
      session: cmd.session ?? null,
      kind,
      message,
      include_details: includeDetails,
      details_info: detailsInfo,
      delivered,
      status: statusMsg || (delivered ? '201 Created' : 'timeout'),
    };
    if (this.ledgerPath) {
      await mkdir(dirname(this.ledgerPath), { recursive: true });
      await appendFile(this.ledgerPath, JSON.stringify(record) + '\n');
    }

    if (delivered) {
      await this.iframeTap('#done');
      const c0 = Date.now();
      while (Date.now() - c0 < 8_000) {
        if (!(await this.feedbackOverlayState()).open) break;
        await sleep(60);
      }
      await this.synced().catch(() => {});
      this.pushEvent(`feedback_sent: [${kind}] (${detailsInfo}) ${message.slice(0, 80)}`);
      return;
    }

    // Close on failure so the player isn't trapped in the overlay.
    await this.iframeTap('#cancel').catch(() => {});
    throw new Error(`feedback delivery failed: ${record.status}`);
  }

  async doSelect(id, optionLabel) {
    const n = await this.requireNode(id, { requireEnabled: true });
    if (n.role === 'Select') {
      const v0 = await this.view();
      if (v0.open_select !== id) {
        await this.pointerClick(centerOf(n.bounds));
        const t0 = Date.now();
        while ((await this.view()).open_select !== id) {
          if (Date.now() - t0 > 3000) throw new Error(`select ${id} dropdown did not open`);
          await sleep(25);
        }
      }
    }
    const opts = await this.options(id);
    if (!Array.isArray(opts)) throw new Error(`select ${id} returned no options`);
    let match = opts.find((o) => o.label === optionLabel);
    if (!match) {
      const lower = String(optionLabel).trim().toLowerCase();
      match = opts.find((o) => String(o.label).trim().toLowerCase() === lower);
    }
    if (!match) {
      const lower = String(optionLabel).trim().toLowerCase();
      match = opts.find((o) => String(o.label).trim().toLowerCase().includes(lower));
    }
    if (!match) {
      throw new Error(`select ${id} has no option ${JSON.stringify(optionLabel)} (options: ${opts.map((o) => o.label).join(', ')})`);
    }
    if (!match.enabled) throw new Error(`select ${id} option ${JSON.stringify(match.label)} is disabled`);
    if (!match.rect) throw new Error(`select ${id} option ${JSON.stringify(match.label)} has no on-screen rect`);
    await this.pointerClick(centerOf(match.rect));
  }

  async doType(cmd) {
    const text = String(cmd.text ?? '');
    const clear = cmd.clear !== false;
    const submit = Boolean(cmd.submit);
    let currentLen = 0;

    if (cmd.id) {
      const n = await this.requireNode(cmd.id, { requireEnabled: true });
      currentLen = [...(n.value ?? '')].length;
      await this.pointerClick(centerOf(n.bounds));
    }

    if (this.touch) {
      const t0 = Date.now();
      let kb = await this.kbBarState();
      while (!kb.open || !kb.focused) {
        if (Date.now() - t0 > 2500) {
          throw new Error(`tapping ${cmd.id ?? 'input'} did not open/focus #${DOM_IDS.kbBar} (state=${JSON.stringify(kb)})`);
        }
        await sleep(30);
        kb = await this.kbBarState();
      }
      if (clear) {
        const len = Math.max(currentLen, [...(kb.value ?? '')].length);
        for (let i = 0; i < len; i++) {
          await this.keyEvent('keyDown', 'Backspace');
          await this.keyEvent('keyUp', 'Backspace');
        }
      }
      for (const ch of text) await this.typeChar(ch);
      await this.synced();

      if (submit) {
        await this.keyEvent('keyDown', 'Enter');
        await this.keyEvent('keyUp', 'Enter');
        await this.synced();
      } else {
        await this.tapDomButton(`#${DOM_IDS.kbDone}`);
        const c0 = Date.now();
        while ((await this.kbBarState()).open) {
          if (Date.now() - c0 > 1200) {
            const doneCenter = await this.domRectCenter(`#${DOM_IDS.kbDone}`);
            await this.mouseEvent('mouseMoved', doneCenter);
            await this.mouseEvent('mousePressed', doneCenter, { button: 'left', buttons: 1 });
            await this.mouseEvent('mouseReleased', doneCenter, { button: 'left', buttons: 0 });
            await this.synced();
            break;
          }
          await sleep(30);
        }
      }
      return;
    }

    if (cmd.id) {
      const t0 = Date.now();
      while ((await this.view()).focus !== cmd.id) {
        if (Date.now() - t0 > 2500) {
          const v = await this.view();
          throw new Error(`clicking ${cmd.id} did not focus it (focus=${v.focus})`);
        }
        await sleep(25);
      }
    }
    if (clear) {
      for (let i = 0; i < currentLen; i++) {
        await this.keyEvent('keyDown', 'Backspace');
        await this.keyEvent('keyUp', 'Backspace');
      }
    }
    for (const ch of text) await this.typeChar(ch);
    await this.synced();
    await this.keyPress(submit ? 'Enter' : 'Tab');
  }

  async doHold(cmd) {
    const ms = Number(cmd.ms ?? 300);
    if (!Number.isFinite(ms) || ms < 1 || ms > 15_000) {
      throw new Error(`hold ms out of range (1..15000): ${cmd.ms}`);
    }
    if (cmd.key || Array.isArray(cmd.keys)) {
      const codes = (Array.isArray(cmd.keys) ? cmd.keys : [cmd.key]).map(normalizeKeyCode);
      for (const c of codes) await this.keyEvent('keyDown', c);
      await sleep(ms);
      for (const c of [...codes].reverse()) await this.keyEvent('keyUp', c);
      await this.synced();
      return;
    }
    if (cmd.id || Array.isArray(cmd.ids)) {
      const ids = Array.isArray(cmd.ids) ? cmd.ids : [cmd.id];
      const pts = [];
      for (const id of ids) {
        const n = await this.requireNode(id, { requireEnabled: !cmd.force });
        pts.push(centerOf(n.bounds));
      }
      if (this.touch) {
        const tpts = pts.map((p) => ({ id: this.nextTouchId++, x: p.x, y: p.y }));
        await this.touchDispatch('touchStart', tpts);
        await sleep(ms);
        await this.touchDispatch('touchEnd', tpts);
        await this.synced();
        return;
      }
      if (pts.length > 1) throw new Error('multi-node pointer hold requires touch mode');
      await this.pointerClick(pts[0], { holdMs: ms });
      return;
    }
    if (typeof cmd.x === 'number' && typeof cmd.y === 'number') {
      await this.pointerClick({ x: cmd.x, y: cmd.y }, { button: cmd.button ?? 'left', holdMs: ms });
      return;
    }
    throw new Error('hold requires id, ids, key, keys, or x+y');
  }

  matchesUntil(snap, until) {
    const nodes = snap.nodes ?? {};
    if (until.screen !== undefined && snap.active_screen !== until.screen) return false;
    if (until.modal !== undefined && !(snap.open_modals ?? []).includes(until.modal)) return false;
    if (until.no_modal === true && (snap.open_modals ?? []).length > 0) return false;
    if (typeof until.no_modal === 'string' && (snap.open_modals ?? []).includes(until.no_modal)) return false;
    if (until.settled !== undefined && Boolean(snap.settled) !== Boolean(until.settled)) return false;

    const phase = nodes['hud.phase']?.value ?? null;
    if (until.phase !== undefined) {
      if (Array.isArray(until.phase)) {
        if (!until.phase.includes(phase)) return false;
      } else if (phase !== until.phase) {
        return false;
      }
    }
    if (until.not_phase !== undefined && phase === until.not_phase) return false;

    const banner = nodes['hud.banner.turn']?.value ?? null;
    const mine = nodes['hud.banner.turn']?.selected === true || banner === 'Your Turn';
    if (until.my_turn !== undefined && until.my_turn !== mine) return false;
    if (until.banner !== undefined && banner !== until.banner) return false;

    if (until.node !== undefined && !nodes[until.node]?.bounds) return false;
    if (until.not_node !== undefined && !!nodes[until.not_node]) return false;
    if (until.node_enabled !== undefined) {
      const n = nodes[until.node_enabled];
      if (!n || !n.enabled || !n.bounds) return false;
    }
    if (until.node_selected !== undefined && !nodes[until.node_selected]?.selected) return false;
    if (until.node_value !== undefined) {
      const nv = until.node_value;
      const n = nodes[nv.id];
      if (!n) return false;
      const actual = n.value ?? '';
      if (nv.equals !== undefined && actual !== nv.equals) return false;
      if (nv.contains !== undefined && !actual.includes(nv.contains)) return false;
    }
    if (until.round_gte !== undefined) {
      const m = (nodes['hud.round.counter']?.value ?? '').match(/(\d+)/);
      const r = m ? Number(m[1]) : 0;
      if (r < Number(until.round_gte)) return false;
    }
    return true;
  }

  async doWait(cmd) {
    if (!cmd.until) {
      const ms = Number(cmd.ms ?? 500);
      if (!Number.isFinite(ms) || ms < 0 || ms > 120_000) {
        throw new Error(`wait ms out of range (0..120000): ${cmd.ms}`);
      }
      const end = Date.now() + ms;
      while (Date.now() < end) {
        const snap = await this.snapshot().catch(() => null);
        if (snap) this.recordSnapshotEvents(snap);
        await sleep(Math.min(200, Math.max(20, end - Date.now())));
      }
      return;
    }
    const timeoutMs = Number(cmd.timeout_ms ?? 30_000);
    const t0 = Date.now();
    for (;;) {
      const snap = await this.snapshot();
      this.recordSnapshotEvents(snap);
      if (this.matchesUntil(snap, cmd.until)) {
        await this.synced().catch(() => {});
        return;
      }
      // Also break early if match ended while waiting for my_turn!
      if (cmd.until.my_turn && (snap.open_modals ?? []).includes('modal.post_match')) {
        return;
      }
      if (Date.now() - t0 >= timeoutMs) {
        const phase = snap.nodes?.['hud.phase']?.value ?? 'none';
        const banner = snap.nodes?.['hud.banner.turn']?.value ?? 'none';
        throw new Error(
          `wait timed out after ${timeoutMs}ms for ${JSON.stringify(cmd.until)} ` +
          `(screen=${snap.active_screen}, modals=${JSON.stringify(snap.open_modals)}, phase=${phase}, banner=${banner})`,
        );
      }
      await sleep(100);
    }
  }

  async maybeApplyTurnTimer() {
    if (!this.turnTimer || this.closed) return;
    const snap = await this.snapshot().catch(() => null);
    if (!snap) return;
    if (snap.active_screen !== 'screen.lobby_room' || (snap.open_modals?.length ?? 0) > 0) return;
    if (!snap.nodes?.['btn.lobby.start_match']) return;
    const roomKey = snap.nodes?.['badge.lobby.room_code']?.value || '__local__';
    if (this.configuredRooms.has(roomKey)) return;
    this.configuredRooms.add(roomKey);

    try {
      let openedRules = false;
      if (!snap.nodes?.['select.lobby.turn_timer']) {
        const toggle = snap.nodes?.['btn.lobby.toggle_rules'];
        if (!toggle?.bounds) return;
        await this.pointerClick(centerOf(toggle.bounds));
        openedRules = true;
        const t0 = Date.now();
        while (!(await this.snapshot()).nodes?.['select.lobby.turn_timer']?.bounds) {
          if (Date.now() - t0 > 3000) throw new Error('select.lobby.turn_timer did not appear');
          await sleep(30);
        }
      }
      const cur = (await this.snapshot()).nodes?.['select.lobby.turn_timer']?.value;
      if (cur !== this.turnTimer) {
        await this.doSelect('select.lobby.turn_timer', this.turnTimer);
      }
      if (openedRules) {
        const toggle = (await this.snapshot()).nodes?.['btn.lobby.toggle_rules'];
        if (toggle?.bounds) await this.pointerClick(centerOf(toggle.bounds));
      }
      this.pushEvent(`auto_turn_timer: set ${JSON.stringify(this.turnTimer)}`);
    } catch (e) {
      this.pushEvent(`auto_turn_timer_error: ${e.message}`);
    }
  }

  async doRecordStart(cmd) {
    if (this.recording) {
      await this.doRecordStop();
    }
    const rawName = String(cmd.name ?? `rec-${Date.now()}`);
    const name = rawName.replace(/[^a-zA-Z0-9._-]/g, '_');
    const recRoot = cmd.root ? resolve(cmd.root) : resolve(this.dir, '../../recordings');
    const recDir = join(recRoot, name);
    const framesDir = join(recDir, 'frames');
    await rm(recDir, { recursive: true, force: true }).catch(() => {});
    await mkdir(framesDir, { recursive: true });
    const framesLogPath = join(recDir, 'frames.jsonl');
    const eventsPath = join(recDir, 'events.jsonl');
    await writeFile(framesLogPath, '');
    await writeFile(eventsPath, '');
    const format = cmd.format === 'png' ? 'png' : 'jpeg';
    const quality = Math.max(40, Math.min(100, Number(cmd.quality ?? 82)));
    const everyNthFrame = Math.max(1, Math.min(10, Number(cmd.every_nth_frame ?? 1)));
    const startedWallMs = Date.now();
    await writeFile(
      join(recDir, 'meta.json'),
      JSON.stringify(
        {
          name,
          seat: this.name,
          viewport: `${this.w}x${this.h}`,
          touch: this.touch,
          format,
          quality,
          every_nth_frame: everyNthFrame,
          note: cmd.note ?? '',
          started_at: new Date(startedWallMs).toISOString(),
        },
        null,
        2,
      ) + '\n',
    );
    this.recording = {
      name,
      dir: recDir,
      framesDir,
      framesLogPath,
      eventsPath,
      startedWallMs,
      frameCount: 0,
      stopping: false,
      pendingWrites: new Set(),
      format,
      quality,
      everyNthFrame,
    };
    await this.send(
      'Page.startScreencast',
      {
        format,
        quality,
        maxWidth: this.w,
        maxHeight: this.h,
        everyNthFrame,
      },
      this.sid,
    );
    this.pushEvent(`record_start: ${name} (${this.w}x${this.h})`);
  }

  async doRecordStop() {
    const rec = this.recording;
    if (!rec) return;
    rec.stopping = true;
    await this.send('Page.stopScreencast', {}, this.sid).catch(() => {});
    await Promise.allSettled([...rec.pendingWrites]);
    const endedWallMs = Date.now();
    const durationS = Number(((endedWallMs - rec.startedWallMs) / 1000).toFixed(3));
    const avgFps = durationS > 0 ? Number((rec.frameCount / durationS).toFixed(2)) : 0;
    await writeFile(
      join(rec.dir, 'summary.json'),
      JSON.stringify(
        {
          name: rec.name,
          seat: this.name,
          started_at: new Date(rec.startedWallMs).toISOString(),
          ended_at: new Date(endedWallMs).toISOString(),
          duration_s: durationS,
          frame_count: rec.frameCount,
          avg_fps: avgFps,
        },
        null,
        2,
      ) + '\n',
    );
    this.recording = null;
    this.pushEvent(`record_stop: ${rec.name} (${rec.frameCount} frames, ${durationS}s, ~${avgFps}fps)`);
  }

  async setDownloadBehavior(behavior, downloadPath) {
    const params = { behavior, browserContextId: this.browserContextId, eventsEnabled: true };
    if (downloadPath) params.downloadPath = downloadPath;
    try {
      await this.send('Browser.setDownloadBehavior', params, '');
      return;
    } catch (e) {
      if (!downloadPath) throw e;
      // Fallback for older Chromium: page-scoped download path.
      await this.send('Page.setDownloadBehavior', { behavior, downloadPath }, this.sid);
    }
  }

  async doSaveReplay(cmd) {
    const rawName = String(cmd.name ?? `rec-${Date.now()}`);
    const name = rawName.replace(/[^a-zA-Z0-9._-]/g, '_');
    const recRoot = cmd.root ? resolve(cmd.root) : resolve(this.dir, '../../recordings');
    const recDir = join(recRoot, name);
    await mkdir(recDir, { recursive: true });

    let snap = await this.snapshot();
    if (!(snap.open_modals ?? []).includes('modal.share_code')) {
      const exportId = snap.nodes?.['btn.post.export_replay']
        ? 'btn.post.export_replay'
        : snap.nodes?.['btn.replay.export']
          ? 'btn.replay.export'
          : null;
      if (!exportId) {
        throw new Error(`no Export Replay button visible (screen=${snap.active_screen}, modals=${JSON.stringify(snap.open_modals)})`);
      }
      if (snap.nodes[exportId].enabled === false) {
        throw new Error(
          'Export Replay is disabled for Unlimited turn-timer matches (they stay local). ' +
            'Use a timed match (e.g. --turn-timer 20s) to capture a .artreplay file.',
        );
      }
      await this.pointerClick(centerOf(snap.nodes[exportId].bounds));
      const t0 = Date.now();
      while (Date.now() - t0 < 10_000) {
        snap = await this.snapshot();
        if ((snap.open_modals ?? []).includes('modal.share_code') && snap.nodes?.['btn.share.replay_file']) {
          break;
        }
        await sleep(80);
      }
    }
    const fileBtn = snap.nodes?.['btn.share.replay_file'];
    if (!fileBtn?.bounds) {
      throw new Error(
        `Save .artreplay button not available (modal=${JSON.stringify(snap.open_modals)}, ` +
          `nodes=${Object.keys(snap.nodes ?? {}).filter((id) => id.startsWith('btn.share.')).join(',')})`,
      );
    }

    // Download the real ARRP file through the browser's own "Save .artreplay" link. The visible
    // share-code readout is a bounded preview, so never write that string as a replay.
    const dlDir = join(recDir, '.download');
    await rm(dlDir, { recursive: true, force: true });
    await mkdir(dlDir, { recursive: true });
    await this.setDownloadBehavior('allow', dlDir);
    try {
      await this.pointerClick(centerOf(fileBtn.bounds));
      const t0 = Date.now();
      let found = null;
      while (Date.now() - t0 < 20_000) {
        const names = await readdir(dlDir).catch(() => []);
        const partial = names.some((n) => n.endsWith('.crdownload'));
        const art = names.filter((n) => n.endsWith('.artreplay'));
        if (art.length === 1 && !partial) {
          const p = join(dlDir, art[0]);
          const st = await stat(p).catch(() => null);
          if (st && st.size >= 20) {
            found = p;
            break;
          }
        }
        await sleep(80);
      }
      if (!found) {
        const names = await readdir(dlDir).catch(() => []);
        throw new Error(`Save .artreplay download did not produce a file (saw ${JSON.stringify(names)})`);
      }
      const bytes = await readFile(found);
      const header = validateArrp(bytes);
      const sha256 = createHash('sha256').update(bytes).digest('hex');
      const outPath = join(recDir, `${name}.artreplay`);
      await rm(outPath, { force: true });
      await rename(found, outPath);
      const info = {
        name,
        file: `${name}.artreplay`,
        bytes: bytes.length,
        sha256,
        magic: 'ARRP',
        ...header,
        saved_at: new Date().toISOString(),
        source: 'btn.share.replay_file',
      };
      await writeFile(join(recDir, 'replay-info.json'), JSON.stringify(info, null, 2) + '\n', 'utf8');
      // Never leave the old truncated preview next to a real replay.
      await rm(join(recDir, 'replay-code.txt'), { force: true }).catch(() => {});
      this.pushEvent(`replay_saved: ${name} (${bytes.length} bytes .artreplay, sha256 ${sha256.slice(0, 12)})`);
    } finally {
      await this.setDownloadBehavior('default').catch(() => {});
      await rm(dlDir, { recursive: true, force: true }).catch(() => {});
    }

    snap = await this.snapshot().catch(() => null);
    if (snap?.nodes?.['btn.share.close']?.bounds) {
      await this.pointerClick(centerOf(snap.nodes['btn.share.close'].bounds));
      await this.synced().catch(() => {});
    }
  }

  async executeCommand(cmd) {
    const op = cmd.op ?? cmd.do ?? cmd.cmd;
    if (!op) throw new Error('command missing "op" field');
    switch (op) {
      case 'look':
        return { captureScreen: false };
      case 'screenshot':
        return { captureScreen: true };
      case 'click': {
        if (cmd.selector) {
          await this.tapDomButton(cmd.selector);
          return {};
        }
        if (!cmd.id) throw new Error('click requires "id" (or "selector")');
        const n = await this.requireNode(cmd.id, { requireEnabled: !cmd.force });
        await this.pointerClick(centerOf(n.bounds), {
          button: cmd.button ?? 'left',
          holdMs: Number(cmd.hold_ms ?? 0),
        });
        return {};
      }
      case 'click_at': {
        if (typeof cmd.x !== 'number' || typeof cmd.y !== 'number') {
          throw new Error('click_at requires numeric "x" and "y"');
        }
        await this.pointerClick({ x: cmd.x, y: cmd.y }, {
          button: cmd.button ?? 'left',
          holdMs: Number(cmd.hold_ms ?? 0),
        });
        return {};
      }
      case 'hover': {
        const p = cmd.id
          ? centerOf((await this.requireNode(cmd.id, { requireEnabled: false })).bounds)
          : await this.resolvePoint({ x: cmd.x, y: cmd.y });
        await this.mouseEvent('mouseMoved', p);
        await this.synced();
        return {};
      }
      case 'drag': {
        let pts;
        if (Array.isArray(cmd.path) && cmd.path.length >= 2) {
          pts = [];
          for (const raw of cmd.path) pts.push(await this.resolvePoint(raw, { requireEnabled: false }));
        } else {
          const a = await this.resolvePoint(cmd.from, { requireEnabled: !cmd.force });
          const b = await this.resolvePoint(cmd.to, { requireEnabled: false });
          const steps = Math.max(2, Math.min(64, Number(cmd.steps ?? 8)));
          pts = [];
          for (let i = 0; i <= steps; i++) {
            pts.push({ x: a.x + ((b.x - a.x) * i) / steps, y: a.y + ((b.y - a.y) * i) / steps });
          }
        }
        await this.pointerDrag(pts, {
          stepMs: Number(cmd.step_ms ?? 16),
          holdEndMs: Number(cmd.hold_end_ms ?? 0),
        });
        return {};
      }
      case 'select': {
        if (!cmd.id || cmd.option === undefined) throw new Error('select requires "id" and "option"');
        await this.doSelect(cmd.id, String(cmd.option));
        return {};
      }
      case 'key': {
        if (Array.isArray(cmd.keys)) {
          await this.doHold({ keys: cmd.keys, ms: Number(cmd.hold_ms ?? 100) });
          return {};
        }
        if (!cmd.key) throw new Error('key requires "key" (or "keys")');
        await this.keyPress(cmd.key, Number(cmd.hold_ms ?? 0));
        return {};
      }
      case 'type':
        await this.doType(cmd);
        return {};
      case 'hold':
        await this.doHold(cmd);
        return {};
      case 'wait':
        await this.doWait(cmd);
        return {};
      case 'submit_feedback':
        await this.doSubmitFeedback(cmd);
        return {};
      case 'navigate': {
        const url = String(cmd.url ?? '').trim();
        if (!url.startsWith('https://artificers.fly.dev')) {
          throw new Error(`navigate restricted to https://artificers.fly.dev (got ${JSON.stringify(url)})`);
        }
        await this.evaluate('window.__welcomeOldDocument = true', this.sid).catch(() => {});
        await this.send('Page.navigate', { url }, this.sid);
        await sleep(500);
        await this.waitBridgeReady();
        return {};
      }
      case 'resize': {
        const w = Number(cmd.width ?? 1280);
        const h = Number(cmd.height ?? 720);
        const touch = cmd.touch !== undefined ? Boolean(cmd.touch) : isPhoneViewport(w, h);
        await this.applyViewport(w, h, touch);
        if (cmd.reload !== false) {
          await this.send('Page.reload', {}, this.sid);
          await sleep(500);
          await this.waitBridgeReady();
        } else {
          await this.synced().catch(() => {});
        }
        return {};
      }
      case 'reload':
        await this.evaluate('window.__welcomeOldDocument = true', this.sid);
        await this.send('Page.reload', {}, this.sid);
        await assertNoWelcome({ send: this.send, evaluate: this.evaluate, sid: this.sid, mobile: this.touch });
        return {};
      case 'record_start':
        await this.doRecordStart(cmd);
        return {};
      case 'record_stop':
        await this.doRecordStop();
        return {};
      case 'save_replay':
        await this.doSaveReplay(cmd);
        return {};
      case 'quit':
        if (this.recording) await this.doRecordStop().catch(() => {});
        this.closed = true;
        return {};
      default:
        throw new Error(`unknown command op: ${JSON.stringify(op)}`);
    }
  }

  async readNewCommandLines() {
    const st = await stat(this.commandsPath).catch(() => null);
    if (!st || st.size <= this.readOffset) return [];
    const fh = await open(this.commandsPath, 'r');
    try {
      const len = st.size - this.readOffset;
      const buf = Buffer.alloc(len);
      const { bytesRead } = await fh.read(buf, 0, len, this.readOffset);
      this.readOffset += bytesRead;
      this.lineBuf += buf.subarray(0, bytesRead).toString('utf8');
    } finally {
      await fh.close();
    }
    const lines = [];
    let nl;
    while ((nl = this.lineBuf.indexOf('\n')) !== -1) {
      const line = this.lineBuf.slice(0, nl).trim();
      this.lineBuf = this.lineBuf.slice(nl + 1);
      if (line.length > 0) lines.push(line);
    }
    return lines;
  }

  async pollOnce() {
    if (this.closed || this.busy) return;
    this.busy = true;
    try {
      const lines = await this.readNewCommandLines();
      if (lines.length === 0) {
        const snap = await this.snapshot().catch(() => null);
        if (snap) this.recordSnapshotEvents(snap);
        await this.maybeApplyTurnTimer();
        return;
      }
      for (const rawLine of lines) {
        if (this.closed) break;
        const seq = ++this.seq;
        const t0 = Date.now();
        let ok = true;
        let error;
        let tag;
        let captureScreen = this.alwaysScreenshot;
        try {
          let cmd;
          try {
            cmd = JSON.parse(rawLine);
          } catch (pe) {
            throw new Error(`invalid JSON: ${pe.message}`);
          }
          if (!cmd || typeof cmd !== 'object' || Array.isArray(cmd)) {
            throw new Error('command must be a JSON object');
          }
          if (cmd.tag !== undefined) tag = cmd.tag;
          this.log(`#${seq} ${rawLine}`);
          const res = await this.executeCommand(cmd);
          if (res?.captureScreen) captureScreen = true;
          if (!this.closed) await this.maybeApplyTurnTimer();
        } catch (e) {
          ok = false;
          error = e?.message ?? String(e);
          this.log(`#${seq} ERROR: ${error}`);
        }
        await this.refreshEyes({ captureScreen }).catch((e) => {
          if (ok) {
            ok = false;
            error = `eye refresh failed: ${e.message}`;
          }
        });
        const ack = {
          seq,
          ok,
          ...(error !== undefined ? { error } : {}),
          took_ms: Date.now() - t0,
          ...(tag !== undefined ? { tag } : {}),
        };
        await appendFile(this.acksPath, JSON.stringify(ack) + '\n');
      }
    } finally {
      this.busy = false;
    }
  }

  async dispose() {
    if (this.recording) {
      await this.doRecordStop().catch(() => {});
    }
    if (this.browserContextId) {
      await this.send('Target.disposeBrowserContext', { browserContextId: this.browserContextId }, '').catch(() => {});
      this.browserContextId = null;
    }
  }
}

async function runMain() {
  const opts = parseArgs(process.argv.slice(2));
  const seatConfigs = buildSeatConfigs(opts);
  const turnTimer = normalizeTurnTimer(opts.turnTimer);
  const relayOrigin = opts.relayOrigin.replace(/\/+$/, '');

  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset: run inside `nix develop .#browser`');
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  if (!dir) throw new Error(`no chromium-* directory under ${browsers}`);
  const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
  const profile = join(tmpdir(), `playtest-seat-${process.pid}-${Date.now().toString(36)}`);
  await mkdir(profile, { recursive: true });
  const lockPaths = await acquireSeatLocks(seatConfigs);

  const maxW = Math.max(...seatConfigs.map((s) => s.w));
  const maxH = Math.max(...seatConfigs.map((s) => s.h));
  const chromeArgs = [
    '--headless=new',
    '--mute-audio',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    // Headless=new reserves ~140px of window height for browser UI chrome; pad outer window
    // so Emulation.setDeviceMetricsOverride + Page.startScreencast capture the full viewport.
    `--window-size=${maxW + 64},${maxH + 220}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows',
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
  ];

  const proc = spawn(chrome, [...chromeArgs, 'about:blank'], {
    stdio: ['ignore', 'ignore', 'pipe'],
    detached: true,
  });

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    try { process.kill(-proc.pid, 'SIGKILL'); } catch {}
    try { rmSync(profile, { recursive: true, force: true }); } catch {}
    for (const lockPath of lockPaths) {
      try { rmSync(lockPath, { force: true }); } catch {}
    }
  };
  process.on('exit', cleanup);
  process.on('uncaughtException', (err) => { console.error(err); cleanup(); process.exit(1); });
  process.on('unhandledRejection', (err) => { console.error(err); cleanup(); process.exit(1); });
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.on(sig, () => { cleanup(); process.exit(128 + (sig === 'SIGINT' ? 2 : sig === 'SIGTERM' ? 15 : 1)); });
  }

  const wsUrl = await new Promise((resolveUrl, rejectUrl) => {
    let buf = '';
    proc.stderr.on('data', (d) => {
      buf += d;
      const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) resolveUrl(m[1]);
    });
    proc.on('exit', () => rejectUrl(new Error(`chrome exited before DevTools ready:\n${buf}`)));
  });

  const ws = new WebSocket(wsUrl);
  await new Promise((r, j) => {
    ws.addEventListener('open', r);
    ws.addEventListener('error', (e) => j(new Error(`CDP websocket error: ${e.message ?? e}`)));
  });

  let nextId = 1;
  const pending = new Map();
  const seatsBySid = new Map();

  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
      return;
    }
    const seat = msg.sessionId ? seatsBySid.get(msg.sessionId) : null;
    if (msg.method === 'Runtime.consoleAPICalled') {
      const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
      if (msg.params.type === 'error' || /panicked|^\s*ERROR\b/.test(text)) {
        const clipped = text.slice(0, 400);
        if (seat) seat.onConsoleError(clipped);
      }
      if (opts.verbose) console.log(`[page:${seat?.name ?? '?'}] ${text}`);
    } else if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails;
      const text = d.exception?.description ?? d.text;
      if (!/Using exceptions for control flow/.test(text)) {
        const clipped = `exception: ${text}`.slice(0, 400);
        if (seat) seat.onConsoleError(clipped);
      }
    } else if (msg.method === 'Page.screencastFrame') {
      if (seat) seat.onScreencastFrame(msg.params);
    }
  });

  const send = (method, params = {}, sid = '') =>
    new Promise((resolveMsg, rejectMsg) => {
      const id = nextId++;
      const timer = setTimeout(() => {
        pending.delete(id);
        rejectMsg(new Error(`CDP ${method} timed out after ${opts.stepTimeoutMs}ms`));
      }, opts.stepTimeoutMs);
      pending.set(id, (m) => {
        clearTimeout(timer);
        if (m.error) rejectMsg(new Error(`${method}: ${m.error.message}`));
        else resolveMsg(m.result);
      });
      ws.send(JSON.stringify({ id, method, params, ...(sid ? { sessionId: sid } : {}) }));
    });

  const evaluate = async (expr, sid) => {
    const r = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true }, sid);
    if (r.exceptionDetails) {
      throw new Error(`page: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    }
    return r.result?.value;
  };

  const seats = [];
  try {
    for (const cfg of seatConfigs) {
      const pageUrl = `${relayOrigin}/index.html`;
      const seat = new PlaytestSeat(cfg, {
        send,
        evaluate,
        pageUrl,
        turnTimer,
        maxEvents: opts.events,
        keepWelcome: opts.keepWelcome,
        alwaysScreenshot: opts.alwaysScreenshot,
        ledgerPath: opts.ledgerPath,
        verbose: opts.verbose,
      });
      await seat.init();
      seatsBySid.set(seat.sid, seat);
      seats.push(seat);
    }
    console.log(
      `playtest-seat: ready (${seats.map((s) => `${s.name}:${s.w}x${s.h}${s.touch ? ':touch' : ''}@${s.dir}`).join(', ')}; origin=${relayOrigin})`,
    );
    while (seats.some((s) => !s.closed)) {
      await Promise.all(seats.map((s) => s.pollOnce()));
      await sleep(opts.pollMs);
    }
  } finally {
    for (const s of seats) await s.dispose();
    try { ws.close(); } catch {}
    cleanup();
    await rm(profile, { recursive: true, force: true }).catch(() => {});
  }
}

runMain().catch((err) => {
  console.error(`playtest-seat fatal: ${err.stack ?? err.message}`);
  process.exit(1);
});
