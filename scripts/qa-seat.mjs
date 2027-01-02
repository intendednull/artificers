#!/usr/bin/env node
// QA-Driver browser seat ("eyes and hands" harness for LLM playtesters).
//
// Drives one or more real Artificers browser seats over Chrome DevTools Protocol (no npm deps),
// strictly using real hit-tested synthetic input (Input.dispatchMouseEvent, Input.dispatchKeyEvent,
// Input.dispatchTouchEvent) and never calling semantic test-bridge shortcuts (`act`/`cmd`).
// The UI bridge is read-only, used solely to produce raw, unsummarised `ui.md` snapshots and
// resolve QA node ids to their real on-screen bounds.
//
// Usage:
//   scripts/qa-seat.mjs --dir DIR [options]
//   scripts/qa-seat.mjs --seat host=DIR1 --seat guest=DIR2[@844x390] [options]
//   scripts/qa-seat.mjs --smoke
//
// Options:
//   --dir DIR                 Seat directory (repeatable for multi-seat in one browser)
//   --seat NAME=DIR[@WxH]     Named seat directory with optional per-seat viewport (repeatable)
//   --name NAME               Seat name when using a single --dir (default: basename(dir))
//   --viewport WxH            Default viewport: 1280x720 | 844x390 | 800x360 (default: 1280x720)
//   --touch / --no-touch      Force touch emulation on/off (default: auto for W<=960 && H<=480)
//   --relay-origin URL        App/relay origin (default: local scripts/relay-local.sh on :18080)
//   --turn-timer VALUE        Lobby turn timer override via real clicks (15s|20s|30s|Unlimited)
//   --events N                Recent event/toast lines to keep in ui.md (default: 20)
//   --poll-ms N               Command polling interval in ms (default: 50)
//   --step-timeout S          CDP command timeout in seconds (default: 30)
//   --verbose                 Log executed commands and page console output
//   --smoke                   Run scripts/qa-seat-smoke.mjs
//
// With UI_WALK_MESA=1, LIBGL_ALWAYS_SOFTWARE=1 and an Xvfb display it draws with Mesa instead of SwiftShader.
// RELAY_STATIC_DIR names another web build than dist/.
//
// Seat directory files:
//   commands.jsonl   Agent appends one JSON command per line (terminated by \n)
//   acks.jsonl       Seat appends {seq, ok, error?, took_ms} after eyes are refreshed
//   ui.md            Raw, unsummarised visible UiSnapshot + header + open select + recent events
//   screen.png       Real rendered viewport PNG screenshot
//   meta.json        Seat metadata, readiness flag, console error count/list

import { spawn } from 'node:child_process';
import {
  appendFile,
  mkdir,
  open,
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
import { tapTouch } from './walk-input.mjs';
import { acceptWelcome, assertNoWelcome } from './welcome-e2e.mjs';

// The state of the match, and who stands where with how much health. `observe` fails outside a match.
const GAME = `(() => { const g = window.__artificers_game; if (!g) return null; const s = g.state(); let o = null;
  try { o = g.observe('brief'); } catch {} return s && {...s, observed: typeof o === 'string' ? JSON.parse(o) : o}; })()`;

// Keep the bridge global name in one constant (renamed to __artificers_ui in Pass B).
const UI_BRIDGE_GLOBAL = '__artificers_ui';
const DOM_IDS = {
  canvas: 'artificers',
  kbBar: 'artificers-kb-bar',
  kbInput: 'artificers-kb-input',
  kbDone: 'artificers-kb-done',
  kbPaste: 'artificers-kb-paste',
};

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_RELAY = 'http://127.0.0.1:18080';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function printHelp() {
  console.log(`Usage:
  node scripts/qa-seat.mjs --dir DIR [options]
  node scripts/qa-seat.mjs --seat host=DIR1 --seat guest=DIR2[@844x390] [options]
  node scripts/qa-seat.mjs --smoke

Options:
  --dir DIR                 Seat directory (repeatable)
  --seat NAME=DIR[@WxH]     Named seat with optional per-seat viewport (repeatable)
  --name NAME               Seat name for single --dir
  --viewport WxH            1280x720 | 844x390 | 800x360 (default: 1280x720)
  --touch / --no-touch      Force touch emulation (default: auto when W<=960 && H<=480)
  --relay-origin URL        Relay/app origin (default: local relay-local.sh on :18080)
  --turn-timer VALUE        Auto-set lobby turn timer via real clicks (15s|20s|30s|Unlimited)
  --events N                Last N event/toast lines in ui.md (default: 20)
  --poll-ms N               Command poll interval in ms (default: 50)
  --step-timeout S          CDP timeout in seconds (default: 30)
  --verbose                 Verbose console logging
  --smoke                   Run the two-seat desktop + mobile smoke test

Commands (append JSON lines to <dir>/commands.jsonl):
  {"op":"look"}
  {"op":"click","id":"station.hub.simulator"}
  {"op":"click","id":"btn.title.create_room"}
  {"op":"double","id":"card.craft.rune.bounce"}
  {"op":"click_at","x":760,"y":280,"hold_ms":600}
  {"op":"hover","id":"card.craft.rune.0"}
  {"op":"drag","from":[480,170],"to":[400,200],"steps":8}
  {"op":"drag","from":[480,170],"to":[400,200],"shot":true}  (also held.png: the screen before letting go)
  {"op":"select","id":"select.lobby.turn_timer","option":"Unlimited"}
  {"op":"key","key":"KeyD","hold_ms":400}
  {"op":"type","id":"input.create.player_name","text":"Morgana"}
  {"op":"hold","id":"hold.hud.touch.right","ms":450}
  {"op":"wait","ms":500}
  {"op":"wait","until":{"phase":"action","my_turn":true},"timeout_ms":30000}
  {"op":"reload"}
  {"op":"open","path":"/#p=CODE"}    (with --cold NAME the seat has not opened the game yet)
  {"op":"game"}                      (the match state of the page, into game.json)
  {"op":"film","name":"cast-1","ms":4000,"every":250}  (pictures and match state, into film/cast-1)
  {"op":"file","id":"btn.profile.import","path":"tests/profiles/three-slots.artificers"}
  {"op":"scroll","at":"tab.codex.book.1","dy":300}
  {"op":"close"}                     (the page is closed; "open" brings the person back)
  {"op":"viewport","w":800,"h":360}  (a phone turned round)
  {"op":"quit"}`);
}

function parseViewport(raw) {
  const m = String(raw ?? '').trim().match(/^(\d+)x(\d+)$/i);
  if (!m) throw new Error(`invalid viewport ${JSON.stringify(raw)} (expected WxH, e.g. 1280x720)`);
  const w = Number(m[1]);
  const h = Number(m[2]);
  if (w < 200 || h < 200 || w > 4096 || h > 4096) {
    throw new Error(`viewport out of range: ${w}x${h}`);
  }
  return { w, h };
}

function isPhoneViewport(w, h) {
  return (w <= 960 && h <= 480) || (w <= 480 && h <= 960);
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
    relayOrigin: process.env.RELAY_ORIGIN ?? null,
    turnTimer: null,
    events: 20,
    pollMs: 50,
    stepTimeoutMs: 30_000,
    verbose: false,
    smoke: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--help' || a === '-h') {
      opts.help = true;
    } else if (a === '--smoke') {
      opts.smoke = true;
    } else if (a === '--verbose') {
      opts.verbose = true;
    } else if (a === '--touch') {
      opts.touchOverride = true;
    } else if (a === '--no-touch') {
      opts.touchOverride = false;
    } else if (a === '--dir') {
      opts.dirs.push(argv[++i]);
    } else if (a === '--seat') {
      opts.seats.push(argv[++i]);
    } else if (a === '--name') {
      opts.name = argv[++i];
    } else if (a === '--viewport' || a === '--size') {
      opts.viewport = argv[++i];
    } else if (a === '--relay-origin') {
      opts.relayOrigin = argv[++i];
    } else if (a === '--cold') {
      opts.cold = [...(opts.cold ?? []), argv[++i]];
    } else if (a === '--turn-timer') {
      opts.turnTimer = argv[++i];
    } else if (a === '--events') {
      opts.events = Number(argv[++i]);
    } else if (a === '--poll-ms') {
      opts.pollMs = Number(argv[++i]);
    } else if (a === '--step-timeout') {
      opts.stepTimeoutMs = Number(argv[++i]) * 1000;
    } else {
      throw new Error(`unknown argument: ${a}`);
    }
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
  if (configs.length === 0) {
    throw new Error('at least one --dir or --seat is required (see --help)');
  }
  return configs;
}

async function atomicWrite(path, data) {
  const tmp = `${path}.tmp.${process.pid}.${Math.random().toString(16).slice(2, 8)}`;
  await writeFile(tmp, data);
  await rename(tmp, path);
}

// --- Key code mapping (real CDP Input.dispatchKeyEvent).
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

// --- Per-seat controller over one CDP sessionId.
class QaSeat {
  constructor(cfg, { send, evaluate, pageUrl, turnTimer, maxEvents, verbose }) {
    this.name = cfg.name;
    this.dir = cfg.dir;
    this.w = cfg.w;
    this.h = cfg.h;
    this.touch = cfg.touch;
    this.cold = !!cfg.cold;
    this.send = send;
    this.evaluate = evaluate;
    this.pageUrl = pageUrl;
    this.turnTimer = turnTimer;
    this.maxEvents = Math.max(1, maxEvents);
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
    this.closed = false;
    this.ready = false;
    this.busy = false;
  }

  log(msg) {
    if (this.verbose) console.log(`[qa-seat:${this.name}] ${msg}`);
  }

  pushEvent(line) {
    const entry = `[${nowTime()}] ${line}`;
    if (this.events.length > 0 && this.events.at(-1).slice(15) === line) return;
    this.events.push(entry);
    while (this.events.length > this.maxEvents) this.events.shift();
  }

  onConsoleError(text) {
    this.consoleErrors.push(text);
    this.pushEvent(`console_error: ${text}`);
  }

  // Read-only UI bridge calls only. Never calls `act` or `cmd`.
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
    // Start fresh command/ack logs for this seat run.
    await writeFile(this.commandsPath, '');
    await writeFile(this.acksPath, '');

    // SHARE="theo=host ada=nina": Theo's page is another tab of the host's browser, with the same storage.
    const of = Object.fromEntries((process.env.SHARE ?? '').split(' ').filter(Boolean).map((x) => x.split('=')))[this.name];
    const contexts = globalThis.__contexts ??= {};
    this.browserContextId = of ? contexts[of] : (await this.send('Target.createBrowserContext', {}, '')).browserContextId;
    if (!this.browserContextId) throw new Error(`${this.name}: no browser of ${of} yet`);
    contexts[this.name] = this.browserContextId; this.onload = [];
    if (!of) await this.newTab();

    if (this.cold) {
      // A visitor who has not opened the game yet. The first command is `open`.
      this.ready = true;
      await writeFile(this.metaPath, JSON.stringify({ name: this.name, ready: true, cold: true }, null, 2));
      return;
    }
    await this.send('Page.navigate', { url: this.pageUrl }, this.sid);
    await this.waitBridgeReady();
    await acceptWelcome({send:this.send, evaluate:this.evaluate, sid:this.sid, mobile:this.touch});

    // Give the desktop canvas keyboard focus with a real click at the top-left corner (1,1).
    if (!this.touch) {
      await this.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 }, this.sid);
      await this.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 1, y: 1, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
      await this.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 1, y: 1, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
      await this.synced();
    }

    this.ready = true;
    await this.refreshEyes();
    this.log(`ready (${this.w}x${this.h}, touch=${this.touch}) at ${this.pageUrl}`);
  }

  /** A tab of this seat's browser, opened in front of the others. */
  async newTab() {
    const { targetId } = await this.send('Target.createTarget', { url: 'about:blank', browserContextId: this.browserContextId }, '');
    this.targetId = targetId;
    const { sessionId } = await this.send('Target.attachToTarget', { targetId, flatten: true }, '');
    this.sid = sessionId; globalThis.__seats?.set(sessionId, this);
    await this.send('Runtime.enable', {}, this.sid);
    await this.send('Page.enable', {}, this.sid);
    await this.send('Emulation.setDeviceMetricsOverride', { width: this.w, height: this.h, deviceScaleFactor: 1, mobile: this.touch }, this.sid);
    if (this.touch) await this.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, this.sid);
    for (const source of this.onload) await this.send('Page.addScriptToEvaluateOnNewDocument', { source }, this.sid);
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
        // Under heavy load, at least ensure one laid-out frame happened.
        if (v.frame > v0.frame) return v;
        throw new Error(`${this.name}: view never synced (frame ${v0.frame} -> ${v.frame})`);
      }
      await sleep(12);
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

  async refreshEyes() {
    const snap = await this.snapshot();
    const view = await this.view();
    const kb = await this.kbBarState().catch(() => ({ open: false }));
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
      '# QA Seat UI Snapshot',
      '',
      `- seat: ${this.name}`,
      `- timestamp: ${new Date().toISOString()}`,
      `- viewport: ${this.w}x${this.h} (touch: ${this.touch}, layout: ${snap.layout ?? view.layout ?? 'unknown'})`,
      `- screen: ${snap.active_screen ?? 'unknown'}`,
      `- modals: ${(snap.open_modals?.length ? snap.open_modals.join(', ') : 'none')}`,
      `- settled: ${Boolean(snap.settled)}`,
      `- focus: ${view.focus ?? 'none'}`,
      `- open_select: ${view.open_select ?? 'none'}`,
      `- held: ${view.held ?? 0}`,
      `- kb_bar: ${kb.open ? `open (focused=${kb.focused}, value=${JSON.stringify(kb.value)}, done=${fmtBounds(kb.done)}, paste=${fmtBounds(kb.paste)})` : 'closed'}`,
      `- turn_phase: ${phase}`,
      `- whose_turn: ${whoseTurn}`,
      `- round: ${round}`,
      `- timers: ${timers.join(', ')}`,
      `- wind: ${wind}`,
      `- network: ${net}`,
      `- console_errors: ${this.consoleErrors.length}`,
      '',
    ];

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
    if (this.events.length === 0) {
      lines.push('- (none)');
    } else {
      for (const ev of this.events) lines.push(`- ${ev}`);
    }
    lines.push('');

    const { data } = await this.send('Page.captureScreenshot', { format: 'png' }, this.sid);
    await atomicWrite(this.screenPath, Buffer.from(data, 'base64'));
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
          updated_at: new Date().toISOString(),
        },
        null,
        2,
      ) + '\n',
    );
    return snap;
  }

  // --- Low-level real CDP input primitives.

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
      if (holdMs > 0) {
        await this.touchDispatch('touchStart', [pt]);
        await sleep(holdMs);
        await this.touchDispatch('touchEnd', [pt]);
        await this.synced();
      } else {
        await tapTouch(pt, this.touchDispatch.bind(this), this.synced.bind(this));
      }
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

  async pointerDrag(points, { stepMs = 16, holdStartMs = 0, holdEndMs = 0, atEnd = null } = {}) {
    if (points.length < 2) throw new Error('drag requires at least 2 points');
    if (this.touch) {
      const id = this.nextTouchId++;
      // Waiting for a frame here would turn the start of a drag into a long press on a slow page.
      await this.touchDispatch('touchStart', [{ id, x: points[0].x, y: points[0].y }]);
      if (holdStartMs > 0) await sleep(holdStartMs);
      for (const pt of points.slice(1)) {
        await this.touchDispatch('touchMove', [{ id, x: pt.x, y: pt.y }]);
        await sleep(Math.max(8, stepMs));
      }
      if (holdEndMs > 0) await sleep(holdEndMs);
    if (atEnd) await atEnd();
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
    if (atEnd) await atEnd();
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
    if (!n.bounds) throw new Error(`node ${id} has no bounds (not laid out)`);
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
      // Synthesize a real browser touch tap gesture so DOM button `click` listeners fire natively.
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
      throw new Error(`select ${id} has no option ${JSON.stringify(optionLabel)} (options: ${opts.map((o) => o.label).join(', ')})`);
    }
    if (id === 'select.lobby.map') {   // the pages of the map picker, turned as a player does
      const index = opts.findIndex(o => o.label === match.label);
      for (let k = 0; k < 12 && !match.rect; k++) {
        const v = await this.view(), c = v.arena_picker?.controls?.[index < v.arena_picker.start ? 'Prev' : 'Next'];
        if (!c) break;
        await this.pointerClick(centerOf(c)); await sleep(120);
        match = (await this.options(id))[index];
      }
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
            // Fallback: real mouse click at #artificers-kb-done's real DOM rect (still real CDP input).
            const doneCenter = await this.domRectCenter(`#${DOM_IDS.kbDone}`);
            await this.mouseEvent('mouseMoved', doneCenter);
            await this.mouseEvent('mousePressed', doneCenter, { button: 'left', buttons: 1 });
            await this.mouseEvent('mouseReleased', doneCenter, { button: 'left', buttons: 0 });
            await this.synced();
            break;
          }
          await sleep(30);
        }
        if ((await this.kbBarState()).open) {
          throw new Error(`#${DOM_IDS.kbBar} stayed open after tapping #${DOM_IDS.kbDone}`);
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
    // Named local handoffs share the same semantic marker. Keep older clients usable.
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
        await sleep(Math.min(150, Math.max(10, end - Date.now())));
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
      if (Date.now() - t0 >= timeoutMs) {
        const phase = snap.nodes?.['hud.phase']?.value ?? 'none';
        const banner = snap.nodes?.['hud.banner.turn']?.value ?? 'none';
        throw new Error(
          `wait timed out after ${timeoutMs}ms for ${JSON.stringify(cmd.until)} ` +
          `(screen=${snap.active_screen}, modals=${JSON.stringify(snap.open_modals)}, phase=${phase}, banner=${banner})`,
        );
      }
      await sleep(80);
    }
  }

  async maybeApplyTurnTimer() {
    if (!this.turnTimer || this.closed) return;
    const snap = await this.snapshot().catch(() => null);
    if (!snap) return;
    if (snap.active_screen !== 'screen.lobby_room' || (snap.open_modals?.length ?? 0) > 0) return;
    // Only the room admin can change lobby rules (`btn.lobby.start_match` is admin-only).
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
          if (Date.now() - t0 > 3000) throw new Error('select.lobby.turn_timer did not appear after opening Match Rules');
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
      this.pushEvent(`auto_turn_timer: set ${JSON.stringify(this.turnTimer)} via real clicks`);
      this.log(`applied --turn-timer ${this.turnTimer} in room ${roomKey}`);
    } catch (e) {
      this.pushEvent(`auto_turn_timer_error: ${e.message}`);
      this.log(`failed --turn-timer: ${e.message}`);
    }
  }

  async executeCommand(cmd) {
    const op = cmd.op ?? cmd.do ?? cmd.cmd;
    if (!op) throw new Error('command missing "op" field');

    switch (op) {
      case 'look':
        return;

      case 'click': {
        if (cmd.selector) {
          await this.tapDomButton(cmd.selector);
          return;
        }
        if (!cmd.id) throw new Error('click requires "id" (or "selector")');
        const n = await this.requireNode(cmd.id, { requireEnabled: !cmd.force });
        await this.pointerClick(centerOf(n.bounds), {
          button: cmd.button ?? 'left',
          holdMs: Number(cmd.hold_ms ?? 0),
        });
        return;
      }

      case 'double': {
        const p = centerOf((await this.requireNode(cmd.id)).bounds);
        // Sent in one go: the game wants both within 450 ms.
        if (this.touch) {
          const taps = [0, 1].map(() => ({ id: this.nextTouchId++, x: p.x, y: p.y }));
          await Promise.all(taps.flatMap((t) => [this.touchDispatch('touchStart', [t]), this.touchDispatch('touchEnd', [t])]));
        } else {
          await this.mouseEvent('mouseMoved', p);
          await this.synced();
          await Promise.all([1, 2].flatMap(() => ['mousePressed', 'mouseReleased'].map((type) => this.mouseEvent(type, p, { button: 'left' }))));
        }
        await this.synced();
        return;
      }

      case 'click_at': {
        if (typeof cmd.x !== 'number' || typeof cmd.y !== 'number') {
          throw new Error('click_at requires numeric "x" and "y"');
        }
        await this.pointerClick({ x: cmd.x, y: cmd.y }, {
          button: cmd.button ?? 'left',
          holdMs: Number(cmd.hold_ms ?? 0),
        });
        return;
      }

      case 'hover': {
        const p = cmd.id
          ? centerOf((await this.requireNode(cmd.id, { requireEnabled: false })).bounds)
          : await this.resolvePoint({ x: cmd.x, y: cmd.y });
        await this.mouseEvent('mouseMoved', p);
        await this.synced();
        return;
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
          holdStartMs: Number(cmd.hold_start_ms ?? 0),
          holdEndMs: Number(cmd.hold_end_ms ?? 0),
          // What the screen looks like just before letting go, into held.png and held.json.
          atEnd: cmd.shot ? async () => {
            const {data} = await this.send('Page.captureScreenshot', {format: 'png'}, this.sid);
            await writeFile(join(this.dir, 'held.png'), Buffer.from(data, 'base64'));
            await writeFile(join(this.dir, 'held.json'),
              JSON.stringify(await this.evaluate(GAME, this.sid)));
          } : null,
        });
        return;
      }

      case 'select': {
        if (!cmd.id || cmd.option === undefined) throw new Error('select requires "id" and "option"');
        await this.doSelect(cmd.id, String(cmd.option));
        return;
      }

      case 'key': {
        if (Array.isArray(cmd.keys)) {
          await this.doHold({ keys: cmd.keys, ms: Number(cmd.hold_ms ?? 100) });
          return;
        }
        if (!cmd.key) throw new Error('key requires "key" (or "keys")');
        await this.keyPress(cmd.key, Number(cmd.hold_ms ?? 0));
        return;
      }

      case 'type':
        await this.doType(cmd);
        return;

      case 'hold':
        await this.doHold(cmd);
        return;

      case 'wait':
        await this.doWait(cmd);
        return;

      case 'front':
        // The person clicks on this tab. The others are hidden then.
        await this.send('Page.bringToFront', {}, this.sid); await sleep(Number(cmd.ms ?? 600)); this.cold = false;
        return;

      case 'shut':
        // The tab is closed. What it kept for itself is gone, what the browser keeps stays.
        await this.send('Target.closeTarget', { targetId: this.targetId }, ''); this.sid = null; this.cold = true;
        return;

      case 'open': {
        // A link, as another person would tap it: nothing is accepted or typed for them.
        if (!this.sid) await this.newTab();
        if (typeof cmd.path !== 'string') throw new Error('open requires "path", such as "/#p=CODE"');
        await this.send('Page.navigate', { url: 'about:blank' }, this.sid);
        await this.send('Page.navigate', { url: new URL(cmd.path, this.pageUrl).href }, this.sid);
        await this.waitBridgeReady();
        await this.synced();
        this.cold = false;
        return;
      }

      case 'away':
        // The page is closed. `open` brings it back, with what the browser remembers.
        await this.send('Page.navigate', { url: 'about:blank' }, this.sid);
        this.cold = true;
        return;

      case 'knock_out': {
        // Casts the heavy spells at one's own feet until down.
        const t0 = Date.now(); let last;
        for (let k = 0; Date.now() - t0 < Number(cmd.ms ?? 150000); k++) {
          const s = last = await this.evaluate('(() => { const s = window.__artificers_game?.state(); return s && {tick: s.tick, r: {...s.respawn, spots: 0}, hp: s.hp}; })()', this.sid);
          if (s?.r?.down > 0) return;
          const r = s?.r;
          if (r?.alive && r.me && r.view) {
            const slot = (await this.snapshot()).nodes?.[`btn.hud.spell.${[6, 5, 4, 2, 3, 0][k % 6]}`];
            if (slot?.bounds) await this.pointerClick(centerOf(slot.bounds));
            const [W, H] = r.view.size, x = W / 2 + (r.me[0] - r.map[0] / 2 - r.view.center[0]) * r.view.ppc, y = H / 2 - (r.map[1] / 2 - r.me[1] - 6 - r.view.center[1]) * r.view.ppc;
            if (this.touch) {   // pull up to cast down
              const cx = W * .5 + (k % 3 - 1) * 12, cy = H * .5;
              await this.executeCommand({op: 'drag', from: [W * .5, cy], to: [cx, cy - 120], steps: 5, step_ms: 25, hold_end_ms: 120});
              // Nothing more is touched before it is clear whether that was the knockout.
              await sleep(1100); continue;
            }
            for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await this.send('Input.dispatchMouseEvent', {type, x, y,
              button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1}, this.sid);
          }
          await sleep(150);
        }
        throw new Error('still standing: ' + JSON.stringify(last).slice(0, 500));
      }

      case 'choose_place': {
        // Down in a Live Trial: presses a free place as soon as the choice is open. With `pull`, nothing leaves the page
        // from just before the press on, and 300 ms later its connections close. Then writes down what the page says.
        const look = () => this.evaluate(`(() => { const s = window.__artificers_game?.state(); const n = window.__artificers_ui?.snapshot()?.nodes ?? {};
          return s && {tick: s.tick, r: s.respawn, reconnects: s.reconnects, catching: s.catching_up, banner: n['hud.banner.turn']?.value ?? null}; })()`, this.sid);
        const t0 = Date.now(), line = []; let g, spot, at;
        for (;;) {
          g = await look(); const r = g?.r;
          if (r?.open && r.view && r.spots?.length && r.map[0] * r.view.ppc <= r.view.size[0] + 1) {
            const [W, H] = r.view.size;
            const all = r.spots.map(c => ({c, x: W / 2 + (c[0] - r.map[0] / 2 - r.view.center[0]) * r.view.ppc, y: H / 2 - (r.map[1] / 2 - c[1] - r.view.center[1]) * r.view.ppc}));
            const free = all.filter(q => this.touch ? q.x > W * .3 && q.x < W * .75 && q.y > 90 && q.y < H - 110 : q.x > 330 && q.x < W - 200 && q.y > 120 && q.y < H - 150);
            if (free.length) { at = free[Math.floor(free.length / 2)]; spot = at.c; break; }
          }
          if (Date.now() - t0 > 15000) throw new Error('no choice was open: ' + JSON.stringify({...g, r: {...r, spots: r?.spots?.length}}).slice(0, 700));
          await sleep(40);
        }
        if (cmd.after) await sleep(Number(cmd.after));
        const before = {tick: g.tick, down: g.r.down, count: g.r.sent.count, waited_ms: Date.now() - t0};
        if (cmd.pull) await this.evaluate('window.__pulled = true', this.sid);
        if (this.touch) await this.pointerClick(at); else
        for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await this.send('Input.dispatchMouseEvent', {type, x: at.x, y: at.y,
          button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1}, this.sid);
        const t1 = Date.now(); let lost = null, last = '';
        while (Date.now() - t1 < 14000) {
          if (cmd.pull && lost === null && Date.now() - t1 > 300) lost = await this.evaluate(
            '(() => { const n = window.__lost || 0; window.__pulled = false; for (const s of window.__cables) if (s.readyState < 2) s.close(); return n; })()', this.sid);
          g = await look(); const r = g?.r; if (!r) { await sleep(40); continue; }
          const now = {tick: g.tick, down: r.down, alive: r.alive, count: r.sent.count, cell: r.sent.cell, pick: r.pick, refused: r.refused, reconnects: g.reconnects, banner: g.banner};
          const key = JSON.stringify([now.alive, now.count, now.pick && {...now.pick, bodies_at_refusal: 0}, now.refused, now.reconnects, now.banner]);
          if (key !== last) { line.push({ms: Date.now() - t1, ...now}); last = key; }
          if (r.alive && !g.catching && r.placement?.tick > before.tick) break;
          await sleep(40);
        }
        await writeFile(join(this.dir, 'eval.json'), JSON.stringify({spot, before, lost, line, placement: g?.r?.placement, me: g?.r?.me}));
        return;
      }

      case 'press_as_it_changes': {
        // A finger on a button while it turns into another one. `held`: down before, up `after` ms later. Otherwise taps at
        // the times in `taps` after the change. `watch`: the node whose label tells of the change, if not the button itself.
        const see = () => this.evaluate(`(() => { const s = window.__artificers_ui.snapshot(), n = s.nodes[${JSON.stringify(cmd.id)}], w = s.nodes[${JSON.stringify(cmd.watch ?? cmd.id)}];
          return {label: n?.label ?? null, on: n?.enabled ?? null, b: n?.bounds ?? null, w: w?.label ?? null, screen: s.active_screen, modals: (s.open_modals ?? []).join()}; })()`, this.sid);
        const line = [], t0 = Date.now(); let last = '', g = await see(); const was = g.w, p = centerOf(g.b), pt = { id: this.nextTouchId++, x: p.x, y: p.y };
        const note = (what) => { const k = JSON.stringify(g); if (what || k !== last) line.push({ms: Date.now() - t0, ...(what ? {what} : {}), ...g}); last = k; };
        const down = () => this.touch ? this.touchDispatch('touchStart', [pt]) : this.mouseEvent('mousePressed', p, {button: 'left'});
        const up = () => this.touch ? this.touchDispatch('touchEnd', [pt]) : this.mouseEvent('mouseReleased', p, {button: 'left'});
        if (!this.touch) await this.mouseEvent('mouseMoved', p);
        if (cmd.comes_back) {   // Presses it, waits until it has gone and stands there again, and presses the same place at once.
          note('begins'); await down(); await this.synced(); await sleep(30); await up(); note('first press');
          while ((g = await see()).b && Date.now() - t0 < 15000) await sleep(8);
          note('gone'); while (!(g = await see()).b && Date.now() - t0 < 60000) await sleep(5);
          note('back'); await sleep(Number(cmd.comes_back)); const t3 = Date.now(); pt.id = this.nextTouchId++; await down(); await this.synced(); await sleep(30); await up(); g = await see(); note(`second press, down for ${Date.now() - t3}`);
          for (const t2 = Date.now(); Date.now() - t2 < 3000;) { g = await see(); note(); await sleep(15); }
          await writeFile(join(this.dir, 'eval.json'), JSON.stringify({line})); return;
        }
        note('begins'); if (cmd.held) { await down(); note('down'); }
        while (g.w === was && Date.now() - t0 < Number(cmd.limit ?? 40000)) { await sleep(8); g = await see(); }
        const t1 = Date.now(); note(g.w === was ? 'never changed' : 'changed');
        if (cmd.held) { await sleep(Number(cmd.after ?? 120)); await up(); g = await see(); note('up'); }
        // An ordinary click: down for at least a frame, and nothing asked of the page between two of them.
        for (const at of cmd.taps ?? []) { await sleep(Math.max(0, at - (Date.now() - t1))); pt.id = this.nextTouchId++; const t = Date.now() - t1; await down(); await this.synced(); await sleep(30); await up(); await this.synced(); const t2 = Date.now() - t1; g = await see(); note(`tap from ${t} to ${t2}`); }
        for (const t2 = Date.now(); Date.now() - t2 < Number(cmd.look ?? 2500);) { g = await see(); note(); await sleep(15); }
        await writeFile(join(this.dir, 'eval.json'), JSON.stringify({changed_ms: t1 - t0, line}));
        return;
      }

      case 'rapid': {
        // The same place again and again at a fixed pace, as an impatient hand does. Nothing waits for the page.
        if (cmd.watch) {   // Goes to where the button stands now, as soon as somebody else is in the row (`watch`).
          const see = () => this.evaluate(`(() => { const n = window.__artificers_ui.snapshot().nodes, b = n[${JSON.stringify(cmd.id)}]; return {b: b?.bounds ?? null, on: b?.enabled ?? null, w: n[${JSON.stringify(cmd.watch)}]?.label ?? null}; })()`, this.sid);
          const line = [], t = Date.now(); let g = await see();
          for (let k = 0; k < Number(cmd.times) && g.b; k++) {
            const q = centerOf(g.b), pt = {id: this.nextTouchId++, x: q.x, y: q.y}, was = g.w, t1 = Date.now();
            if (!this.touch) await this.mouseEvent('mouseMoved', q);
            await (this.touch ? this.touchDispatch('touchStart', [pt]) : this.mouseEvent('mousePressed', q, {button: 'left'})); await sleep(Number(cmd.held ?? 90));
            await (this.touch ? this.touchDispatch('touchEnd', [pt]) : this.mouseEvent('mouseReleased', q, {button: 'left'}));
            line.push({at: t1 - t, on: g.on, who: was}); do { await sleep(10); g = await see(); } while (g.w === was && Date.now() - t1 < 2500);
            line.at(-1).gone_after = g.w === was ? null : Date.now() - t1;
          }
          await sleep(1200); await writeFile(join(this.dir, 'eval.json'), JSON.stringify(line)); return;
        }
        const n = await this.requireNode(cmd.id, {requireEnabled: false}), p = centerOf(n.bounds), t0 = Date.now(), at = [];
        if (!this.touch) await this.mouseEvent('mouseMoved', p);
        for (let k = 0; k < Number(cmd.times); k++) {
          await sleep(Math.max(0, k * Number(cmd.gap ?? 400) - (Date.now() - t0))); at.push(Date.now() - t0); const pt = {id: this.nextTouchId++, x: p.x, y: p.y};
          await (this.touch ? this.touchDispatch('touchStart', [pt]) : this.mouseEvent('mousePressed', p, {button: 'left'})); await sleep(Number(cmd.held ?? 130));
          await (this.touch ? this.touchDispatch('touchEnd', [pt]) : this.mouseEvent('mouseReleased', p, {button: 'left'}));
        }
        await sleep(1800); await writeFile(join(this.dir, 'eval.json'), JSON.stringify(at)); return;
      }

      case 'pictures': {
        // Only looks: pictures of the page and words from it, whatever state it is in. `js` runs after the first picture.
        const dir = join(this.dir, 'film', String(cmd.name)); await mkdir(dir, {recursive: true}); const log = [], t0 = Date.now();
        const soon = (p) => Promise.race([p, sleep(2500).then(() => null)]).catch(() => null);
        for (let n = 0; Date.now() - t0 < Number(cmd.ms); n++) {
          const at = Date.now() - t0, got = await soon(this.send('Page.captureScreenshot', {format: 'jpeg', quality: 80}, this.sid));
          if (got) await writeFile(join(dir, `${String(n).padStart(3, '0')}.jpg`), Buffer.from(got.data, 'base64'));
          log.push({n, at, picture: !!got, says: cmd.says ? await soon(this.evaluate(cmd.says, this.sid)) : null});
          if (n === 1 && cmd.js) await soon(this.evaluate(cmd.js, this.sid));
          await sleep(Math.max(0, Number(cmd.every ?? 300) - (Date.now() - t0 - at)));
        }
        await writeFile(join(dir, 'log.json'), JSON.stringify(log));
        return;
      }

      case 'film_loading': {
        // What a player sees from the first moment on: pictures while the page loads, whatever state it is in.
        const dir = join(this.dir, 'film', String(cmd.name ?? 'loading')); await mkdir(dir, {recursive: true});
        let going = true; const log = [], t0 = Date.now();
        const camera = (async () => { for (let n = 0; going && n < 400; n++) {
          const at = Date.now() - t0;
          try { const {data} = await Promise.race([this.send('Page.captureScreenshot', {format: 'jpeg', quality: 80}, this.sid), sleep(2500).then(() => { throw new Error('no picture'); })]); await writeFile(join(dir, `${String(n).padStart(3, '0')}.jpg`), Buffer.from(data, 'base64')); log.push({n, at}); } catch { /* between two pages */ }
          await sleep(40);
        } })();
        await this.executeCommand(cmd.reload ? {op: 'reload'} : {op: 'open', path: cmd.path}); await sleep(Number(cmd.ms ?? 3000)); going = false; await camera;
        await writeFile(join(dir, 'log.json'), JSON.stringify(log));
        return;
      }

      case 'trace_start':
        await globalThis.__trace.start(cmd.categories);
        return;
      case 'trace_stop': {
        const events = await globalThis.__trace.stop();
        const {createWriteStream} = await import('node:fs'); const {createGzip} = await import('node:zlib');
        const {once} = await import('node:events');
        const zip = createGzip(); const out = createWriteStream(join(this.dir, `${cmd.name}.json.gz`)); zip.pipe(out);
        zip.write('[\n'); let k = 0;
        for (const e of events) if (!zip.write((k++ ? ',\n' : '') + JSON.stringify(e))) await once(zip, 'drain');
        zip.end('\n]\n'); await once(out, 'finish');
        return;
      }

      case 'eval':
        // For a cable that is pulled, and nothing a player couldn't suffer. `onload` stays for the pages after this one.
        if (cmd.onload) { this.onload.push(cmd.js); if (this.sid) await this.send('Page.addScriptToEvaluateOnNewDocument', {source: cmd.js}, this.sid); }
        else await writeFile(join(this.dir, 'eval.json'), JSON.stringify(await this.evaluate(cmd.js, this.sid) ?? null));
        return;

      case 'game':
        // What the game itself says, for things that are drawn and are no control.
        await writeFile(join(this.dir, 'game.json'),
          JSON.stringify(await this.evaluate(GAME, this.sid)));
        return;

      case 'film': {
        // What a player sees for a while: a picture every so often, and what the game says at that moment.
        const dir = join(this.dir, 'film', String(cmd.name).replace(/[^A-Za-z0-9_-]/g, '-'));
        await mkdir(dir, {recursive: true});
        // `do`: what the player does meanwhile, begun after the first pictures, so that its first moment is on film.
        let doing = null, failed = null;
        const t0 = Date.now(), log = [];
        for (let n = 0; Date.now() - t0 < Number(cmd.ms ?? 3000); n++) {
          const at = Date.now() - t0;
          const {data} = await this.send('Page.captureScreenshot', {format: 'jpeg', quality: 80}, this.sid);
          await writeFile(join(dir, `${String(n).padStart(3, '0')}.jpg`), Buffer.from(data, 'base64'));
          log.push({n, at, game: await this.evaluate(GAME, this.sid)});
          if (n === 1 && cmd.do) doing = this.executeCommand(cmd.do).catch((e) => { failed = e; });
          await sleep(Math.max(0, Number(cmd.every ?? 250) - (Date.now() - t0 - at)));
        }
        await doing;
        await writeFile(join(dir, 'log.json'), JSON.stringify(log));
        if (failed) throw failed;
        return;
      }

      case 'file': {
        // Chooses a file in the dialog that `id` opens.
        await this.send('Page.setInterceptFileChooserDialog', {enabled: true}, this.sid);
        await this.executeCommand({op: 'click', id: cmd.id});
        const {result} = await this.send('Runtime.evaluate',
          {expression: cmd.accept ? `document.querySelector('input[type=file][accept="${cmd.accept}"]')` : 'document.querySelector("input[type=file]:not([accept])")'}, this.sid);
        if (!result.objectId) throw new Error('no file dialog');
        await this.send('DOM.setFileInputFiles', {objectId: result.objectId, files: [resolve(cmd.path)]}, this.sid);
        await this.synced();
        return;
      }

      case 'scroll': {
        // A wheel turn, or a finger's swipe: `dy` down the list.
        const a = await this.resolvePoint(cmd.at, {requireEnabled: false}), dy = Number(cmd.dy);
        if (this.touch) await this.pointerDrag(Array.from({length: 9}, (_, i) => ({x: a.x, y: a.y - (dy * i) / 8})), {stepMs: 20});
        else {
          await this.mouseEvent('mouseMoved', a);
          await this.synced();
          await this.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: a.x, y: a.y, deltaX: 0, deltaY: dy}, this.sid);
        }
        await sleep(150);
        await this.synced();
        return;
      }

      case 'close':
        // The page and its connections are gone, its storage stays.
        await this.send('Page.navigate', { url: 'about:blank' }, this.sid);
        this.cold = true;
        return;

      case 'viewport':
        this.w = Number(cmd.w);
        this.h = Number(cmd.h);
        await this.send('Emulation.setDeviceMetricsOverride',
          { width: this.w, height: this.h, deviceScaleFactor: 1, mobile: this.touch }, this.sid);
        await this.synced();
        return;

      case 'cutouts': {
        // The notch of a phone at both sides, and the bar below.
        const insets = {top: 0, right: Number(cmd.side ?? 0), bottom: Number(cmd.bottom ?? 0), left: Number(cmd.side ?? 0)};
        await this.send('Emulation.setSafeAreaInsetsOverride', {insets}, this.sid);
        await this.evaluate(`window.${UI_BRIDGE_GLOBAL}.cmd(${JSON.stringify({safe_area: insets})})`, this.sid);
        await this.synced();
        return;
      }

      case 'downloads':
        await mkdir(join(this.dir, 'files'), {recursive: true});
        await this.send('Browser.setDownloadBehavior', {behavior: 'allow', downloadPath: join(this.dir, 'files'), browserContextId: this.browserContextId}, '');
        return;

      case 'reload':
        await this.evaluate('window.__welcomeOldDocument = true', this.sid);
        await this.send('Page.reload', {}, this.sid);
        await assertNoWelcome({send:this.send, evaluate:this.evaluate, sid:this.sid, mobile:this.touch});
        return;

      case 'quit':
        this.closed = true;
        return;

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
        // Lightweight background observation for event/toast capture + auto turn-timer.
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
          await this.executeCommand(cmd);
          // Apply --turn-timer via real clicks right after entering an admin lobby, before acking.
          if (!this.closed && !this.cold) await this.maybeApplyTurnTimer();
        } catch (e) {
          ok = false;
          error = e?.message ?? String(e);
          this.log(`#${seq} ERROR: ${error}`);
        }
        // Always refresh eyes BEFORE writing acks.jsonl so polling agents read fresh ui.md + screen.png.
        if (!this.cold) await this.refreshEyes().catch((e) => {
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
    if (this.browserContextId) {
      await this.send('Target.disposeBrowserContext', { browserContextId: this.browserContextId }, '').catch(() => {});
      this.browserContextId = null;
    }
  }
}

async function runMain() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help) {
    printHelp();
    process.exit(0);
  }
  if (opts.smoke) {
    const { runSmoke } = await import('./qa-seat-smoke.mjs');
    const code = await runSmoke(process.argv.slice(2).filter((a) => a !== '--smoke'));
    process.exit(code);
  }

  const seatConfigs = buildSeatConfigs(opts).map((s) => ({ ...s, cold: !!opts.cold?.includes(s.name) }));
  const turnTimer = normalizeTurnTimer(opts.turnTimer);

  // --- Relay startup (local scripts/relay-local.sh by default unless --relay-origin is given).
  const relayOrigin = (opts.relayOrigin ?? DEFAULT_RELAY).replace(/\/+$/, '');
  const externalRelay = !!opts.relayOrigin;
  const healthy = () => fetch(`${relayOrigin}/healthz`).then((r) => r.ok, () => false);
  let relayProc = null;
  if (!externalRelay && !(await healthy())) {
    relayProc = spawn(join(REPO, 'scripts/relay-local.sh'), [], {
      cwd: REPO,
      stdio: ['ignore', 'inherit', 'inherit'],
      detached: true,
    });
    const t0 = Date.now();
    while (!(await healthy())) {
      if (relayProc.exitCode !== null) throw new Error('relay-local.sh exited before becoming healthy');
      if (Date.now() - t0 > 600_000) throw new Error(`relay never became healthy at ${relayOrigin}`);
      await sleep(500);
    }
  }

  // --- Chromium over CDP (copy ui-walk.mjs's --mute-audio + process-group cleanup guard).
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset: run inside `nix develop`');
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  if (!dir) throw new Error(`no chromium-* directory under ${browsers}`);
  const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
  const profile = join(tmpdir(), `qa-seat-${process.pid}-${Date.now().toString(36)}`);
  await mkdir(profile, { recursive: true });

  const maxW = Math.max(...seatConfigs.map((s) => s.w));
  const maxH = Math.max(...seatConfigs.map((s) => s.h));
  // The bounded software renderer of ui-walk.mjs: real-time play is far too slow on SwiftShader.
  const mesa = process.env.UI_WALK_MESA === '1';
  if (mesa && (!process.env.DISPLAY || process.env.LIBGL_ALWAYS_SOFTWARE !== '1'))
    throw new Error('UI_WALK_MESA needs a virtual X display and LIBGL_ALWAYS_SOFTWARE=1');
  const chromeArgs = [
    '--mute-audio', '--disable-features=WebRtcHideLocalIpsWithMdns',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    `--window-size=${maxW},${maxH}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows',
    ...(mesa ? ['--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl', '--enable-webgl', '--ignore-gpu-blocklist',
      '--disable-software-rasterizer', '--disable-gpu-compositing', '--num-raster-threads=1'] :
      process.env.UI_CARD ? ['--headless=new', '--use-gl=angle', `--use-angle=${process.env.UI_CARD}`, '--enable-gpu', '--ignore-gpu-blocklist', '--disable-software-rasterizer', '--disable-gpu-shader-disk-cache',
        '--ozone-platform=headless', '--render-node-override=/dev/dri/renderD128'] :
      ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader']),
  ];
  if (process.env.CHROME_HOST_RULES) {
    chromeArgs.push(`--host-resolver-rules=${process.env.CHROME_HOST_RULES}`);
  }

  const proc = spawn(chrome, [...chromeArgs, 'about:blank'], {
    stdio: ['ignore', 'ignore', 'pipe'],
    detached: true,
  });

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    try { process.kill(-proc.pid, 'SIGKILL'); } catch {}
    if (relayProc) {
      try { process.kill(-relayProc.pid, 'SIGTERM'); } catch {}
    }
    try { rmSync(profile, { recursive: true, force: true }); } catch {}
  };
  process.on('exit', cleanup);
  process.on('uncaughtException', (err) => {
    console.error(err);
    cleanup();
    process.exit(1);
  });
  process.on('unhandledRejection', (err) => {
    console.error(err);
    cleanup();
    process.exit(1);
  });
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.on(sig, () => {
      cleanup();
      process.exit(128 + (sig === 'SIGINT' ? 2 : sig === 'SIGTERM' ? 15 : 1));
    });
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
  // A recording of what the whole browser does: started and stopped by a seat.
  const traced = []; let traceDone = null;
  globalThis.__trace = {
    start: (categories) => { traced.length = 0; return send('Tracing.start', {traceConfig: {recordMode: 'recordAsMuchAsPossible', includedCategories: categories}, transferMode: 'ReportEvents'}); },
    stop: async () => { const done = new Promise((r) => { traceDone = r; }); await send('Tracing.end'); await Promise.race([done, sleep(60000)]); return traced; },
  };
  const pending = new Map();
  const seatsBySid = globalThis.__seats = new Map();

  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
      return;
    }
    if (msg.method === 'Tracing.dataCollected') { for (const e of msg.params.value) traced.push(e); return; }
    if (msg.method === 'Tracing.tracingComplete') { traceDone?.(); return; }
    const seat = msg.sessionId ? seatsBySid.get(msg.sessionId) : null;
    if (msg.method === 'Runtime.consoleAPICalled') {
      const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
      if (msg.params.type === 'error' || /panicked|^\s*ERROR\b/.test(text)) {
        const clipped = text.slice(0, 400);
        if (seat) seat.onConsoleError(clipped);
        else console.error(`[chrome] ${clipped}`);
      }
      if (opts.verbose) console.log(`[page:${seat?.name ?? '?'}] ${text}`);
    } else if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails;
      const text = d.exception?.description ?? d.text;
      // winit uses an exception for control flow on the web; not an error.
      if (!/Using exceptions for control flow/.test(text)) {
        const clipped = `exception: ${text}`.slice(0, 400);
        if (seat) seat.onConsoleError(clipped);
        else console.error(`[chrome] ${clipped}`);
      }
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
      const seat = new QaSeat(cfg, {
        send,
        evaluate,
        pageUrl,
        turnTimer,
        maxEvents: opts.events,
        verbose: opts.verbose,
      });
      await seat.init();
      seatsBySid.set(seat.sid, seat);
      seats.push(seat);
    }

    console.log(
      `qa-seat: ready (${seats.map((s) => `${s.name}:${s.w}x${s.h}${s.touch ? ':touch' : ''}@${s.dir}`).join(', ')}; origin=${relayOrigin}${turnTimer ? `; turn-timer=${turnTimer}` : ''})`,
    );

    // Main loop: service all seats concurrently until all have received {"op":"quit"} or process is signaled.
    // Each seat has its own loop: somebody who waits doesn't hold up the others.
    await Promise.all(seats.map(async (s) => {
      while (!s.closed) {
        await s.pollOnce();
        await sleep(opts.pollMs);
      }
    }));
  } finally {
    for (const s of seats) await s.dispose();
    try { ws.close(); } catch {}
    cleanup();
    await rm(profile, { recursive: true, force: true }).catch(() => {});
  }
}

const isEntry = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntry) {
  runMain().catch((err) => {
    console.error(`qa-seat fatal: ${err.stack ?? err.message}`);
    process.exit(1);
  });
}
