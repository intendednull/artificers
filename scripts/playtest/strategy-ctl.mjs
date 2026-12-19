#!/usr/bin/env node
// strategy-ctl.mjs — run, iterate, compare and share Artificers playtest strategies.
//
// Node stdlib only; no npm dependencies and no network service. See
// docs/playtest/strategy-tooling.md for the workflow.
//
// Subcommands:
//   run <strategy> --match DIR [--seat N] [--detail standard] [--max-turns N] [--fallback]
//   browser <strategy> --seat SEAT [--seat-ctl PATH] [--max-turns N] [--once]
//   bench --strategy name=path [--strategy name2=path2] --maps m1,m2 --seeds 1,7 --vs bot:tactical
//   list [--json]
//   init <name> [--force]

import { execFile, spawn } from 'node:child_process';
import { appendFile, mkdir, mkdtemp, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import * as kit from './strategy-kit.mjs';

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(SCRIPT_DIR, '../..');
const STRATEGIES_DIR = join(SCRIPT_DIR, 'strategies');
const SELF = fileURLToPath(import.meta.url);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const firstLine = (s) => String(s ?? '').trim().split(/\r?\n/)[0] ?? '';

// ---------------------------------------------------------------------------- tiny CLI parser

function parseArgs(argv, spec = {}) {
  const values = new Set(spec.values ?? []);
  const multi = new Set(spec.multi ?? []);
  const bools = new Set(spec.bools ?? []);
  const pos = [];
  const opts = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--') {
      pos.push(...argv.slice(i + 1));
      break;
    }
    if (!a.startsWith('--')) {
      pos.push(a);
      continue;
    }
    let name;
    let inline;
    const eq = a.indexOf('=');
    if (eq > 0) {
      name = a.slice(2, eq);
      inline = a.slice(eq + 1);
    } else {
      name = a.slice(2);
    }
    if (bools.has(name)) {
      opts[name] = inline === undefined ? true : !/^(0|false|no)$/i.test(inline);
      continue;
    }
    if (multi.has(name)) {
      const v = inline ?? argv[++i];
      if (v === undefined) throw new Error(`--${name} needs a value`);
      (opts[name] ??= []).push(v);
      continue;
    }
    if (values.has(name)) {
      const v = inline ?? argv[++i];
      if (v === undefined) throw new Error(`--${name} needs a value`);
      opts[name] = v;
      continue;
    }
    throw new Error(`unknown flag --${name}`);
  }
  return { pos, opts };
}

function boolOpt(opts, name, dflt) {
  if (`no-${name}` in opts) return !opts[`no-${name}`];
  if (name in opts) return Boolean(opts[name]);
  return dflt;
}

function numOpt(opts, name, dflt) {
  if (!(name in opts)) return dflt;
  const n = Number(opts[name]);
  if (!Number.isFinite(n)) throw new Error(`--${name} must be a number, got ${JSON.stringify(opts[name])}`);
  return n;
}

// ---------------------------------------------------------------------------- process helpers

function cliInvocation(cli, args) {
  if (/\.(?:mjs|cjs|js)$/i.test(cli)) {
    return { cmd: process.execPath, args: [resolve(cli), ...args] };
  }
  return { cmd: cli, args };
}

function execProcess(cmd, args, opts = {}) {
  const timeout = Number(opts.timeout ?? 120_000);
  return new Promise((resolvePromise) => {
    execFile(
      cmd,
      args,
      {
        cwd: opts.cwd,
        env: opts.env ?? process.env,
        maxBuffer: 64 * 1024 * 1024,
        timeout,
        encoding: 'utf8',
      },
      (err, stdout, stderr) => {
        let code = 0;
        let timedOut = false;
        let error = null;
        if (err) {
          code = typeof err.code === 'number' ? err.code : 1;
          timedOut = Boolean(err.killed && err.signal === 'SIGTERM');
          if (err.code === 'ENOENT') error = `command not found: ${cmd}`;
          else if (timedOut) error = `timed out after ${timeout} ms`;
          else if (typeof err.code !== 'number') error = err.message;
        }
        resolvePromise({
          code,
          stdout: stdout ?? '',
          stderr: stderr ?? '',
          timedOut,
          error,
        });
      },
    );
  });
}

function runCli(cli, args, opts = {}) {
  const inv = cliInvocation(cli, args);
  return execProcess(inv.cmd, inv.args, opts);
}

/**
 * Persistent stdio JSON-Lines client for `artificers-cli match serve`.
 * Keeps compiled content and active `Live` matches in memory across calls.
 */
class MatchDaemon {
  constructor(cli) {
    this.cli = cli;
    this.proc = null;
    this.buffer = '';
    this.nextId = 1;
    this.pending = new Map();
    this.stderrTail = '';
    this.closed = false;
  }

  ensureStarted() {
    if (this.proc) return;
    if (this.closed) throw new Error('match daemon is closed');
    const inv = cliInvocation(this.cli, ['match', 'serve']);
    const child = spawn(inv.cmd, inv.args, { stdio: ['pipe', 'pipe', 'pipe'] });
    this.proc = child;
    this.buffer = '';
    this.stderrTail = '';
    child.stdout.setEncoding('utf8');
    child.stderr.setEncoding('utf8');
    child.stdout.on('data', (chunk) => this._onStdout(chunk));
    child.stderr.on('data', (chunk) => {
      this.stderrTail = (this.stderrTail + chunk).slice(-2000);
    });
    child.on('error', (err) => {
      this._failAll(`match daemon error: ${err.message}`);
      this.proc = null;
    });
    child.on('close', (code, signal) => {
      const reason = this.stderrTail.trim()
        ? `match daemon exited (${code ?? signal}): ${firstLine(this.stderrTail)}`
        : `match daemon exited (${code ?? signal})`;
      this._failAll(reason);
      this.proc = null;
    });
    child.stdin.on('error', () => {
      // Handled by close listener.
    });
  }

  _onStdout(chunk) {
    this.buffer += chunk;
    let nl;
    while ((nl = this.buffer.indexOf('\n')) >= 0) {
      const line = this.buffer.slice(0, nl).trim();
      this.buffer = this.buffer.slice(nl + 1);
      if (!line) continue;
      const reply = tryParseJson(line);
      if (!reply || typeof reply !== 'object') continue;
      const entry = this.pending.get(reply.id);
      if (!entry) continue;
      this.pending.delete(reply.id);
      if (entry.timer) clearTimeout(entry.timer);
      const code = typeof reply.exit === 'number' ? reply.exit : reply.ok ? 0 : 1;
      entry.resolve({
        code,
        stdout: String(reply.stdout ?? ''),
        stderr: String(reply.stderr ?? ''),
        timedOut: false,
        error: null,
        ok: Boolean(reply.ok),
      });
    }
  }

  _failAll(message) {
    for (const [, entry] of this.pending) {
      if (entry.timer) clearTimeout(entry.timer);
      entry.resolve({
        code: 1,
        stdout: '',
        stderr: this.stderrTail,
        timedOut: false,
        error: message,
        ok: false,
      });
    }
    this.pending.clear();
  }

  call(req, timeoutMs = 120_000) {
    try {
      this.ensureStarted();
    } catch (e) {
      return Promise.resolve({
        code: 1,
        stdout: '',
        stderr: '',
        timedOut: false,
        error: e?.message ?? String(e),
        ok: false,
      });
    }
    const id = this.nextId++;
    const payload = JSON.stringify({ ...req, id }) + '\n';
    return new Promise((resolvePromise) => {
      const timer = setTimeout(() => {
        if (!this.pending.has(id)) return;
        this.pending.delete(id);
        resolvePromise({
          code: 1,
          stdout: '',
          stderr: this.stderrTail,
          timedOut: true,
          error: `match daemon timed out after ${timeoutMs} ms`,
          ok: false,
        });
      }, timeoutMs);
      this.pending.set(id, { resolve: resolvePromise, timer });
      try {
        this.proc.stdin.write(payload, 'utf8');
      } catch (e) {
        clearTimeout(timer);
        this.pending.delete(id);
        resolvePromise({
          code: 1,
          stdout: '',
          stderr: this.stderrTail,
          timedOut: false,
          error: `match daemon write failed: ${e?.message ?? e}`,
          ok: false,
        });
      }
    });
  }

  async close() {
    if (this.closed) return;
    this.closed = true;
    const child = this.proc;
    if (!child) return;
    const exited = new Promise((res) => child.once('close', () => res()));
    try {
      await Promise.race([this.call({ cmd: 'quit' }, 2000), exited]);
    } catch {
      // Ignore shutdown errors.
    }
    try {
      child.stdin.end();
    } catch {
      // Ignore.
    }
    const done = await Promise.race([exited.then(() => true), sleep(500).then(() => false)]);
    if (!done && this.proc) {
      try {
        child.kill('SIGTERM');
      } catch {
        // Ignore.
      }
    }
    this.proc = null;
  }
}

async function existsFile(p) {
  try {
    const s = await stat(p);
    return s.isFile();
  } catch {
    return false;
  }
}

async function resolveStrategyPath(spec) {
  const candidates = [];
  if (spec) {
    candidates.push(resolve(spec));
    if (!spec.endsWith('.mjs')) candidates.push(resolve(`${spec}.mjs`));
    candidates.push(join(STRATEGIES_DIR, spec));
    if (!spec.endsWith('.mjs')) candidates.push(join(STRATEGIES_DIR, `${spec}.mjs`));
  }
  for (const c of candidates) {
    if (await existsFile(c)) return c;
  }
  throw new Error(
    `strategy not found: ${JSON.stringify(spec)} (looked in cwd and ${STRATEGIES_DIR})`,
  );
}

async function importStrategy(path) {
  const url = pathToFileURL(path).href;
  const mod = await import(`${url}?v=${Date.now()}-${Math.random().toString(36).slice(2, 8)}`);
  const planFn =
    (typeof mod.default === 'function' ? mod.default : null) ??
    (typeof mod.plan === 'function' ? mod.plan : null) ??
    (typeof mod.decide === 'function' ? mod.decide : null);
  return { mod, planFn };
}

function strategyName(path, mod) {
  const m = mod?.meta;
  if (m && typeof m === 'object' && m.name) return String(m.name);
  return basename(path).replace(/\.mjs$/i, '');
}

function normalizePlanReturn(value) {
  if (typeof value === 'string') {
    const s = value.trim();
    if (!s) throw new Error('strategy returned an empty string');
    let parsed;
    try {
      parsed = JSON.parse(s);
    } catch (e) {
      throw new Error(`strategy returned a string that is not JSON: ${e.message}`);
    }
    return normalizePlanReturn(parsed);
  }
  if (Array.isArray(value)) {
    return JSON.stringify({ steps: value });
  }
  if (value && typeof value === 'object') {
    if (Array.isArray(value.steps)) return JSON.stringify({ steps: value.steps });
    if (value.plan !== undefined && value.steps === undefined) return normalizePlanReturn(value.plan);
    const stepKeys = ['walk', 'hover', 'move_to', 'wait', 'swift', 'cast', 'cast_stroke', 'end_turn'];
    if (stepKeys.some((k) => k in value)) return JSON.stringify({ steps: [value] });
    throw new Error('strategy returned an object without steps');
  }
  throw new Error('strategy returned no plan');
}

function tryParseJson(text) {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

function summarizePlan(plan) {
  const steps = kit.planSteps(plan);
  if (!steps.length) return '(empty plan)';
  return steps
    .map((s) => {
      if (!s || typeof s !== 'object') return String(s);
      if ('cast' in s) {
        const c = s.cast ?? {};
        return `cast slot ${c.slot} aim ${c.aim_deg} power ${c.power} retreat=${JSON.stringify(c.retreat ?? 'flee')}`;
      }
      if ('move_to' in s) return `move_to (${s.move_to?.x},${s.move_to?.y})`;
      if ('end_turn' in s) return 'end_turn';
      const k = Object.keys(s)[0] ?? '?';
      return k;
    })
    .join(' + ');
}

// ---------------------------------------------------------------------------- observation / preview helpers

function parseObservationText(text) {
  const lines = String(text ?? '').split(/\r?\n/);
  for (const line of lines) {
    const t = line.trim();
    if (!t.startsWith('{')) continue;
    if (!t.includes('"v"') && !t.includes('"artificers"')) continue;
    const obj = tryParseJson(t);
    if (obj && typeof obj === 'object' && ('v' in obj || 'your_turn' in obj || 'artificers' in obj)) {
      return obj;
    }
  }
  // Tolerant fallback: try the whole stdout or a brace-delimited slice.
  const whole = tryParseJson(String(text ?? '').trim());
  if (whole && typeof whole === 'object' && ('v' in whole || 'artificers' in whole)) return whole;
  const start = String(text ?? '').indexOf('{"v"');
  if (start >= 0) {
    const end = String(text ?? '').indexOf('\n', start);
    const slice = end >= 0 ? String(text).slice(start, end) : String(text).slice(start);
    const obj = tryParseJson(slice.trim());
    if (obj) return obj;
  }
  return null;
}

function isRejectedAct(act) {
  if (!act) return true;
  if (act.error) return true;
  if (act.code !== 0) return true;
  if (/^\s*REJECTED/m.test(act.stdout)) return true;
  if (/^ERROR while running/m.test(act.stdout)) return true;
  return false;
}

function extractOutcome(text) {
  const m = String(text ?? '').match(/MATCH OVER:[^\n]*/i);
  return m ? m[0].trim() : null;
}

// ---------------------------------------------------------------------------- run

async function readMatchFile(dir) {
  const p = join(dir, 'match.json');
  const raw = await readFile(p, 'utf8').catch((e) => {
    throw new Error(`cannot read ${p}: ${e.message}`);
  });
  const obj = JSON.parse(raw);
  if (!Array.isArray(obj.seats)) throw new Error(`${p}: missing seats array`);
  return obj;
}

function resolveSeat(matchFile, seatOpt) {
  const seats = matchFile.seats;
  if (seatOpt != null) {
    const n = Number(seatOpt);
    if (!Number.isInteger(n) || n < 1 || n > seats.length) {
      throw new Error(`--seat must be 1..=${seats.length}, got ${seatOpt}`);
    }
    return { seat: n, index: n - 1, seats };
  }
  const llm = seats.map((s, i) => (s === 'llm' ? i + 1 : null)).filter(Boolean);
  if (llm.length === 1) return { seat: llm[0], index: llm[0] - 1, seats };
  if (llm.length === 0) throw new Error(`no llm seat in ${seats.join(',')}; pass --seat N`);
  throw new Error(`match has ${llm.length} llm seats (${llm.join(', ')}); pass --seat N`);
}

async function cmdRun(argv) {
  const { pos, opts } = parseArgs(argv, {
    values: ['match', 'seat', 'detail', 'max-turns', 'retries', 'cli', 'preview-ticks', 'turn-wait'],
    bools: ['fallback', 'no-fallback', 'daemon', 'no-daemon'],
  });
  const strategySpec = pos[0];
  if (!strategySpec) throw new Error('usage: strategy-ctl.mjs run <strategy> --match DIR [--seat N]');
  if (!opts.match) throw new Error('run needs --match DIR');
  const detail = opts.detail ?? 'standard';
  if (!['brief', 'standard', 'full'].includes(detail)) {
    throw new Error(`--detail must be brief, standard or full, got ${detail}`);
  }
  return runStrategyMatch({
    strategySpec,
    matchDir: resolve(opts.match),
    seatOpt: opts.seat,
    detail,
    maxTurns: Math.max(1, Math.round(numOpt(opts, 'max-turns', 200))),
    retries: Math.max(0, Math.round(numOpt(opts, 'retries', 2))),
    previewTicks: Math.min(180, Math.max(1, Math.round(numOpt(opts, 'preview-ticks', 180)))),
    turnWaitMs: Math.max(1000, numOpt(opts, 'turn-wait', 180) * 1000),
    fallbackEnabled: boolOpt(opts, 'fallback', true),
    cli: opts.cli ?? process.env.ARTIFICERS_CLI ?? 'artificers-cli',
    useDaemon: boolOpt(opts, 'daemon', false),
    daemon: null,
  });
}

async function runStrategyMatch(params) {
  const {
    strategySpec,
    matchDir,
    seatOpt,
    detail,
    maxTurns,
    retries,
    previewTicks,
    turnWaitMs,
    fallbackEnabled,
    cli,
    useDaemon,
    daemon: sharedDaemon,
  } = params;

  const strategyPath = await resolveStrategyPath(strategySpec);
  const { mod, planFn } = await importStrategy(strategyPath);
  if (!planFn) {
    throw new Error(
      `strategy ${strategyPath} must export a default function, plan(), or decide()`,
    );
  }
  const name = strategyName(strategyPath, mod);
  const matchFile = await readMatchFile(matchDir);
  const { seat, index, seats } = resolveSeat(matchFile, seatOpt);
  if (seats[index] !== 'llm') {
    throw new Error(`seat ${seat} is ${seats[index]}, not an llm seat`);
  }
  const joined = Boolean(matchFile.joined);
  const ownsDaemon = !joined && !sharedDaemon && useDaemon;
  const daemon = !joined ? (sharedDaemon ?? (ownsDaemon ? new MatchDaemon(cli) : null)) : null;
  const runLogPath = join(matchDir, 'strategy-run.jsonl');
  const tmpDir = await mkdtemp(join(tmpdir(), 'artificers-strategy-'));
  let tempSeq = 0;
  const writeTempPlan = async (planText) => {
    const p = join(tmpDir, `plan-${++tempSeq}.json`);
    await writeFile(p, planText, 'utf8');
    return p;
  };

  const observeOnce = async () => {
    const res = daemon
      ? await daemon.call({ cmd: 'observe', dir: matchDir, seat, detail }, 120_000)
      : await runCli(cli, ['match', 'observe', matchDir, '--seat', String(seat), '--detail', detail], {
          timeout: 120_000,
        });
    const observation = parseObservationText(res.stdout);
    const over = /MATCH OVER/i.test(res.stdout) || Boolean(observation?.outcome);
    return { ...res, observation, over };
  };
  const previewPlan = async (planValue, pOpts = {}) => {
    const planText = normalizePlanReturn(planValue);
    const ticks = Math.min(180, Math.max(1, Math.round(Number(pOpts.ticks ?? previewTicks))));
    const res = daemon
      ? await daemon.call({ cmd: 'preview', dir: matchDir, seat, plan: planText, ticks }, 120_000)
      : await runCli(
          cli,
          [
            'match',
            'preview',
            matchDir,
            '--seat',
            String(seat),
            '--plan-file',
            await writeTempPlan(planText),
            '--ticks',
            String(ticks),
          ],
          { timeout: 120_000 },
        );
    const parsed = kit.parsePreview(res.stdout);
    parsed.code = res.code;
    parsed.stderr = res.stderr.trim();
    if (res.error) parsed.error = res.error;
    return parsed;
  };
  const actPlan = async (planValue) => {
    const planText = normalizePlanReturn(planValue);
    if (daemon) {
      return daemon.call({ cmd: 'act', dir: matchDir, seat, plan: planText }, 120_000);
    }
    const file = await writeTempPlan(planText);
    return runCli(cli, ['match', 'act', matchDir, '--seat', String(seat), '--plan-file', file], {
      timeout: joined ? 330_000 : 120_000,
    });
  };

  const makeCtx = (obs, attempt, rejections) => {
    const ctx = {
      matchDir,
      seat,
      cli,
      strategyPath,
      strategyName: name,
      meta: mod.meta ?? null,
      attempt,
      maxAttempts: 1 + retries,
      rejections: [...rejections],
      lastRejection: rejections.length ? rejections[rejections.length - 1]?.reason ?? null : null,
      lastPreview: null,
      previews: [],
      async preview(planValue, pOpts = {}) {
        const parsed = await previewPlan(planValue, pOpts);
        ctx.lastPreview = parsed;
        ctx.previews.push(parsed);
        return parsed;
      },
      async cli(args, cOpts = {}) {
        const list = Array.isArray(args) ? args : String(args).trim().split(/\s+/).filter(Boolean);
        return runCli(cli, list, { timeout: cOpts.timeout ?? 120_000 });
      },
      async fallbackPlan() {
        const cands = await fallbackCandidates(obs, ctx);
        return cands[0]?.plan ?? kit.makePlan(kit.endTurnStep());
      },
    };
    return ctx;
  };

  const fallbackCandidates = async (obs, ctx) => {
    const me = kit.myArtificer(obs);
    const foe = kit.nearestFoe(obs);
    const ready = kit.readySpells(obs);
    if (!ready.length) {
      return [{ plan: kit.makePlan(kit.endTurnStep()), reason: 'no ready spell', endTurn: true }];
    }
    if (!foe) {
      return [{ plan: kit.makePlan(kit.endTurnStep()), reason: 'no foe', endTurn: true }];
    }
    const cands = [];
    for (const spell of ready) {
      const est = kit.estimateShot(obs, spell, foe.pos, { from: me?.pos });
      const bearing = foe.bearing_deg ?? (me ? kit.bearingDeg(me.pos, foe.pos) : 0);
      const aims = [];
      if (est) aims.push({ aim_deg: est.aim_deg, power: est.power });
      aims.push({ aim_deg: kit.liftedAim(bearing, 20), power: 0.7 });
      aims.push({ aim_deg: kit.normalizeDeg(bearing), power: 0.7 });
      const seen = new Set();
      for (const a of aims) {
        const key = `${Number(a.aim_deg).toFixed(1)}:${Number(a.power).toFixed(2)}`;
        if (seen.has(key)) continue;
        seen.add(key);
        cands.push({ slot: spell.slot, aim_deg: a.aim_deg, power: a.power, spell });
      }
    }
    const unsafe = [];
    for (const c of cands) {
      const plan = kit.makePlan(kit.castStep(c.slot, c.aim_deg, c.power, 'flee'));
      let prev = null;
      try {
        prev = await ctx.preview(plan, { ticks: 180 });
      } catch {
        prev = null;
      }
      const risky = prev
        ? Boolean(prev.selfBlast || prev.cannot)
        : Boolean(
            kit.heuristicSelfBlast(obs, c.spell, {
              from: me?.pos,
              aim_deg: c.aim_deg,
              power: c.power,
              target: foe.pos,
            }),
          );
      const entry = {
        plan,
        preview: prev,
        slot: c.slot,
        aim_deg: c.aim_deg,
        power: c.power,
        reason: 'fallback',
        safe: !risky,
      };
      if (!risky) {
        // First preview-safe cast is the fallback; stop previewing further candidates.
        return [
          entry,
          {
            ...entry,
            plan: kit.makePlan(
              kit.castStep(c.slot, c.aim_deg, c.power, 'flee', { allow_self_blast: true }),
            ),
            selfBlastBypass: true,
            reason: 'fallback retry (allow_self_blast)',
          },
        ];
      }
      unsafe.push(entry);
    }
    // Every ready cast previews as self-blast: still cast (never idle) with the explicit bypass.
    return unsafe.slice(0, 2).map((e) => ({
      ...e,
      plan: kit.makePlan(
        kit.castStep(e.slot, e.aim_deg, e.power, 'flee', { allow_self_blast: true }),
      ),
      selfBlastBypass: true,
      reason: 'fallback (all ready casts self-blast; allow_self_blast)',
    }));
  };

  const applyFallback = async (obs, ctx) => {
    const attempts = [];
    const cands = await fallbackCandidates(obs, ctx);
    for (const cand of cands) {
      const planText = normalizePlanReturn(cand.plan);
      const at0 = Date.now();
      const act = await actPlan(planText);
      const rejected = isRejectedAct(act);
      const rec = {
        attempt: 'fallback',
        plan: cand.plan,
        preview: cand.preview ?? null,
        act_output: act.stdout.trim(),
        act_code: act.code,
        stderr: act.stderr.trim() || undefined,
        rejected,
        fallback: true,
        self_blast_bypass: Boolean(cand.selfBlastBypass),
        reason: cand.reason,
        duration_ms: Date.now() - at0,
      };
      attempts.push(rec);
      if (!rejected) {
        return {
          accepted: true,
          attempts,
          plan: cand.plan,
          preview: cand.preview ?? null,
          act_output: rec.act_output,
          act_code: act.code,
          fallback: true,
          selfBlastBypass: Boolean(cand.selfBlastBypass),
          endTurn: Boolean(cand.endTurn),
        };
      }
    }
    // Last resort: end_turn so a broken turn cannot loop forever. Recorded as an explicit
    // fallback end-turn; the acceptance case never hits this while a safe cast exists.
    const endPlan = kit.makePlan(kit.endTurnStep());
    const at0 = Date.now();
    const act = await actPlan(endPlan);
    const rejected = isRejectedAct(act);
    const rec = {
      attempt: 'fallback-end-turn',
      plan: endPlan,
      preview: null,
      act_output: act.stdout.trim(),
      act_code: act.code,
      stderr: act.stderr.trim() || undefined,
      rejected,
      fallback: true,
      fallback_end_turn: true,
      duration_ms: Date.now() - at0,
    };
    attempts.push(rec);
    return {
      accepted: !rejected,
      attempts,
      plan: endPlan,
      preview: null,
      act_output: rec.act_output,
      act_code: act.code,
      fallback: true,
      endTurn: true,
      fallbackEndTurn: true,
    };
  };

  const appendRunRecord = async (record) => {
    await appendFile(runLogPath, JSON.stringify(record) + '\n', 'utf8');
  };

  let acted = 0;
  let fallbackCount = 0;
  let rejectedCount = 0;
  let matchOver = false;
  let outcome = null;
  let waitStart = Date.now();

  try {
    outer: while (acted < maxTurns) {
      const obsRes = await observeOnce();
      if (obsRes.over) {
        matchOver = true;
        outcome = extractOutcome(obsRes.stdout) ?? obsRes.observation?.outcome ?? 'match over';
        break;
      }
      if (!obsRes.observation) {
        if (obsRes.error || obsRes.code !== 0) {
          throw new Error(
            `observe failed (exit ${obsRes.code}): ${obsRes.error ?? firstLine(obsRes.stderr || obsRes.stdout)}`,
          );
        }
        if (/no llm seat/i.test(obsRes.stdout)) {
          throw new Error(firstLine(obsRes.stdout));
        }
        // No JSON yet (for example a joined match still starting): wait briefly.
        if (Date.now() - waitStart > turnWaitMs) throw new Error('timed out waiting for an observation');
        await sleep(250);
        continue;
      }
      let obs = obsRes.observation;
      if (!obs.your_turn) {
        if (Date.now() - waitStart > turnWaitMs) {
          throw new Error(`timed out waiting for seat ${seat} turn (${Math.round(turnWaitMs / 1000)} s)`);
        }
        if (joined) {
          const st = await runCli(cli, ['match', 'status', matchDir, '--wait', '20'], { timeout: 45_000 });
          if (/MATCH OVER/i.test(st.stdout)) {
            matchOver = true;
            outcome = extractOutcome(st.stdout) ?? 'match over';
            break;
          }
        } else {
          const st = daemon
            ? await daemon.call({ cmd: 'status', dir: matchDir }, 60_000)
            : await runCli(cli, ['match', 'status', matchDir], { timeout: 60_000 });
          if (/MATCH OVER/i.test(st.stdout)) {
            matchOver = true;
            outcome = extractOutcome(st.stdout) ?? 'match over';
            break;
          }
          if (/no llm seat is waiting|softlock/i.test(st.stdout)) {
            throw new Error(`softlock: ${firstLine(st.stdout)}`);
          }
          await sleep(180);
        }
        continue;
      }
      waitStart = Date.now();

      const record = {
        ts: new Date().toISOString(),
        turn: obs.turn,
        round: obs.round,
        seat,
        strategy: name,
        strategy_path: strategyPath,
        observation: kit.describeObservation(obs),
        attempts: [],
        plan: null,
        preview: null,
        act_output: null,
        act_code: null,
        timing_ms: 0,
        fallback: false,
        rejected: false,
        accepted: false,
        error: null,
        outcome: null,
      };
      const turnT0 = Date.now();
      const rejections = [];
      let acceptedAttempt = null;
      let abortedRetry = false;
      const attemptsAllowed = 1 + retries;

      for (let attempt = 1; attempt <= attemptsAllowed; attempt++) {
        if (attempt > 1) {
          const re = await observeOnce();
          if (re.over) {
            matchOver = true;
            outcome = extractOutcome(re.stdout) ?? re.observation?.outcome ?? 'match over';
            abortedRetry = true;
            break;
          }
          if (!re.observation?.your_turn) {
            abortedRetry = true;
            break;
          }
          obs = re.observation;
          record.observation = kit.describeObservation(obs);
        }
        const ctx = makeCtx(obs, attempt, rejections);
        let raw;
        try {
          raw = await planFn(obs, ctx);
        } catch (e) {
          const msg = `strategy error: ${e?.message ?? e}`;
          record.attempts.push({ attempt, error: msg, rejected: true });
          rejections.push({ attempt, reason: msg, plan: null });
          record.rejected = true;
          rejectedCount++;
          console.log(`[turn ${record.turn} seat ${seat}] ${name}: attempt ${attempt} ERROR ${msg}`);
          continue;
        }
        let planText;
        try {
          planText = normalizePlanReturn(raw);
        } catch (e) {
          const msg = `invalid plan return: ${e.message}`;
          record.attempts.push({ attempt, error: msg, rejected: true });
          rejections.push({ attempt, reason: msg, plan: raw ?? null });
          record.rejected = true;
          rejectedCount++;
          console.log(`[turn ${record.turn} seat ${seat}] ${name}: attempt ${attempt} ERROR ${msg}`);
          continue;
        }
        const parsedPlan = tryParseJson(planText);
        const preview = ctx.lastPreview ?? null;
        const at0 = Date.now();
        const act = await actPlan(planText);
        const rejected = isRejectedAct(act);
        const attemptRec = {
          attempt,
          plan: parsedPlan ?? planText,
          preview,
          act_output: act.stdout.trim(),
          act_code: act.code,
          stderr: act.stderr.trim() || undefined,
          rejected,
          duration_ms: Date.now() - at0,
        };
        record.attempts.push(attemptRec);
        if (!rejected) {
          acceptedAttempt = attemptRec;
          record.plan = attemptRec.plan;
          record.preview = preview;
          record.act_output = attemptRec.act_output;
          record.act_code = act.code;
          record.accepted = true;
          record.outcome = extractOutcome(act.stdout);
          break;
        }
        const reason =
          firstLine(act.stdout) ||
          firstLine(act.stderr) ||
          act.error ||
          `act exited ${act.code}`;
        rejections.push({ attempt, reason, plan: attemptRec.plan });
        record.rejected = true;
        rejectedCount++;
        console.log(`[turn ${record.turn} seat ${seat}] ${name}: attempt ${attempt} REJECTED: ${reason}`);
      }

      if (abortedRetry) {
        // Match ended or the turn moved on while retrying; nothing to log as an acted turn.
        if (matchOver) break outer;
        continue outer;
      }

      if (!acceptedAttempt) {
        if (!fallbackEnabled) {
          record.error = 'strategy attempts exhausted and fallback disabled';
          record.timing_ms = Date.now() - turnT0;
          await appendRunRecord(record);
          throw new Error(
            `turn ${record.turn} seat ${seat}: strategy failed and --no-fallback is set (${record.attempts.length} attempts)`,
          );
        }
        const fbCtx = makeCtx(obs, 'fallback', rejections);
        const fb = await applyFallback(obs, fbCtx);
        record.attempts.push(...fb.attempts);
        record.fallback = true;
        record.plan = fb.plan;
        record.preview = fb.preview ?? null;
        record.act_output = fb.act_output;
        record.act_code = fb.act_code;
        record.accepted = fb.accepted;
        record.fallback_end_turn = Boolean(fb.fallbackEndTurn);
        record.outcome = extractOutcome(fb.act_output);
        fallbackCount++;
        if (!fb.accepted) {
          record.error = 'fallback failed';
          record.timing_ms = Date.now() - turnT0;
          await appendRunRecord(record);
          throw new Error(
            `turn ${record.turn} seat ${seat}: fallback failed: ${firstLine(fb.act_output)}`,
          );
        }
        console.log(
          `[turn ${record.turn} seat ${seat}] ${name}: fallback accepted (${summarizePlan(fb.plan)})${fb.selfBlastBypass ? ' [self-blast bypass]' : ''}${fb.fallbackEndTurn ? ' [end_turn]' : ''}`,
        );
      } else {
        console.log(
          `[turn ${record.turn} seat ${seat}] ${name}: ${summarizePlan(record.plan)} -> accepted`,
        );
      }

      record.timing_ms = Date.now() - turnT0;
      if (!record.accepted) {
        record.error = record.error ?? 'turn not accepted';
        await appendRunRecord(record);
        throw new Error(`turn ${record.turn} seat ${seat}: unrecoverable act failure`);
      }
      await appendRunRecord(record);
      acted++;
      if (record.outcome) {
        matchOver = true;
        outcome = record.outcome;
        break;
      }
    }

    if (!matchOver) {
      // One last check: maybe the last act ended the match and the loop hit max-turns.
      const finalObs = await observeOnce().catch(() => null);
      if (finalObs?.over) {
        matchOver = true;
        outcome = extractOutcome(finalObs.stdout) ?? finalObs.observation?.outcome ?? 'match over';
      }
    }
    console.log(
      `[strategy-ctl] ${name} seat ${seat}: ${matchOver ? `MATCH OVER (${outcome ?? 'ended'})` : `stopped after ${acted} turns`}; turns=${acted} fallbacks=${fallbackCount} rejected_attempts=${rejectedCount}; log=${runLogPath}`,
    );
    return 0;
  } finally {
    if (ownsDaemon && daemon) await daemon.close().catch(() => {});
    await rm(tmpDir, { recursive: true, force: true }).catch(() => {});
  }
}

// ---------------------------------------------------------------------------- browser

function bareEndTurnPlan(raw) {
  let value = raw;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value);
    } catch {
      return false;
    }
  }
  const steps = kit.planSteps(value);
  return steps.length === 1 && steps[0] && typeof steps[0] === 'object' && 'end_turn' in steps[0];
}

function normalizeBrowserOps(ui, raw) {
  if (raw == null) return { ops: [], warnings: ['strategy returned nothing'], explicitEndTurn: false };
  if (Array.isArray(raw)) {
    const ops = raw;
    const warnings = Array.isArray(raw.warnings) ? raw.warnings : [];
    if (ops.length === 0 || ops.every((o) => o && typeof o === 'object' && ('op' in o || 'do' in o || 'cmd' in o))) {
      return { ops, warnings, explicitEndTurn: Boolean(ops.explicitEndTurn) };
    }
    const converted = kit.browserPlanToOps(ui, { steps: raw });
    return {
      ops: converted,
      warnings: converted.warnings ?? warnings,
      explicitEndTurn: Boolean(converted.explicitEndTurn),
    };
  }
  if (typeof raw === 'object' && Array.isArray(raw.ops)) {
    return {
      ops: raw.ops,
      warnings: Array.isArray(raw.warnings) ? raw.warnings : [],
      explicitEndTurn: Boolean(raw.explicitEndTurn),
    };
  }
  const ops = kit.browserPlanToOps(ui, raw);
  return {
    ops,
    warnings: ops.warnings ?? [],
    explicitEndTurn: Boolean(ops.explicitEndTurn),
  };
}

async function cmdBrowser(argv) {
  const { pos, opts } = parseArgs(argv, {
    values: ['seat', 'seat-ctl', 'max-turns', 'log', 'turn-wait-ms', 'loop-delay-ms', 'max-loops'],
    bools: ['once'],
  });
  const strategySpec = pos[0];
  if (!strategySpec) throw new Error('usage: strategy-ctl.mjs browser <strategy> --seat SEAT [--once]');
  const seat = opts.seat;
  if (!seat) throw new Error('browser needs --seat SEAT (e.g. sora)');
  const seatCtl = resolve(opts['seat-ctl'] ?? join(SCRIPT_DIR, 'seat-ctl.mjs'));
  const maxTurns = Math.max(1, Math.round(numOpt(opts, 'max-turns', 100)));
  const once = Boolean(opts.once);
  const logPath = resolve(opts.log ?? join(REPO_ROOT, 'target/playtest/strategy-browser.jsonl'));
  const turnWaitMs = Math.max(1000, Math.round(numOpt(opts, 'turn-wait-ms', 65000)));
  const loopDelayMs = Math.max(0, Math.round(numOpt(opts, 'loop-delay-ms', 150)));
  const maxLoops = Math.max(1, Math.round(numOpt(opts, 'max-loops', 500)));

  const strategyPath = await resolveStrategyPath(strategySpec);
  const { mod, planFn } = await importStrategy(strategyPath);
  if (!planFn && typeof mod.browser !== 'function') {
    throw new Error(`strategy ${strategyPath} must export browser(), a default function, plan(), or decide()`);
  }
  const name = strategyName(strategyPath, mod);
  await mkdir(dirname(logPath), { recursive: true });

  const makeBrowserCtx = (ui) => {
    const observation = kit.uiToObservation(ui);
    const ctx = {
      seat,
      strategyName: name,
      meta: mod.meta ?? null,
      ui,
      text: ui.text,
      observation,
      viewport: ui.viewport,
      nodes: ui.nodes,
      arena: ui.arena,
      header: ui.header,
      events: ui.events,
      screen: ui.screen,
      modals: ui.modals,
      phase: ui.phase,
      turnPhase: ui.phase,
      myTurn: ui.myTurn,
      yourTurn: ui.myTurn,
      over: ui.over,
      round: ui.arena?.round ?? ui.header.round ?? null,
      turn: ui.arena?.turn ?? null,
      kit,
      waitTurnOp: (timeout_ms = turnWaitMs) => kit.browserWaitTurnOp(timeout_ms),
      selectSpell: (slot) => kit.browserSelectSpellOps(ui, slot),
      castDesktop: (o = {}) => kit.browserCastDesktopOps(ui, { ...o, observation }),
      castTouch: (o = {}) => kit.browserCastTouchOps(ui, { ...o, observation }),
      retreat: (o = {}) => kit.browserRetreatOps(ui, { ...o, observation }),
      planToOps: (plan) => kit.browserPlanToOps(ui, plan, { turnWaitMs }),
      safeOps: () => kit.browserSafeOps(ui, { turnWaitMs }),
    };
    return { ctx, observation };
  };

  const callStrategy = async (ui) => {
    const { ctx, observation } = makeBrowserCtx(ui);
    if (typeof mod.browser === 'function') {
      const raw = await mod.browser(ctx);
      return normalizeBrowserOps(ui, raw);
    }
    if (planFn) {
      let raw = await planFn(observation, ctx);
      // CLI strategies commonly return a bare end_turn when !your_turn. In browser mode that
      // would fall through to the generic safe default and ignore the strategy's own spell and
      // aim, so ask the strategy to plan as if it were our turn; browserPlanToOps still prefixes
      // the batched wait-for-turn before the chosen cast.
      if (!mod.browser && !ctx.myTurn && bareEndTurnPlan(raw)) {
        const forced = { ...observation, your_turn: true, phase: 'action' };
        raw = await planFn(forced, {
          ...ctx,
          observation: forced,
          myTurn: true,
          yourTurn: true,
          my_turn: true,
          phase: 'action',
          turnPhase: 'action',
        });
      }
      return normalizeBrowserOps(ui, raw);
    }
    const raw = await mod.decide(ctx);
    return normalizeBrowserOps(ui, raw);
  };

  let acted = 0;
  let loops = 0;
  let failures = 0;
  let safeFallbackTurnKey = null;
  try {
    while (loops < maxLoops) {
      loops++;
      const read = await execProcess(process.execPath, [seatCtl, 'read', seat], { timeout: 60_000 });
      if (read.code !== 0) {
        throw new Error(
          `seat-ctl read ${seat} failed (exit ${read.code}): ${read.error ?? firstLine(read.stderr || read.stdout)}`,
        );
      }
      const ui = kit.parseUiMd(read.stdout);
      if (ui.over) {
        console.log(`[browser seat ${seat}] MATCH OVER (${JSON.stringify(ui.arena?.outcome ?? 'post_match')})`);
        break;
      }
      const turnKey = `${ui.arena?.turn ?? ''}:${ui.phase ?? ''}:${Boolean(ui.myTurn)}`;
      let ops = [];
      let warnings = [];
      let strategyError = null;
      let explicitEndTurn = false;
      let source = 'strategy';
      if (safeFallbackTurnKey && safeFallbackTurnKey === turnKey) {
        safeFallbackTurnKey = null;
        const safe = kit.browserSafeOps(ui, { turnWaitMs });
        if (safe.length > 0) {
          ops = safe;
          source = 'safe_default_after_ack_failure';
        }
      } else {
        safeFallbackTurnKey = null;
        try {
          const got = await callStrategy(ui);
          ops = got.ops;
          warnings = got.warnings;
          explicitEndTurn = Boolean(got.explicitEndTurn);
        } catch (e) {
          strategyError = `strategy error: ${e?.message ?? e}`;
        }
      }
      if ((!ops || ops.length === 0) && !explicitEndTurn) {
        const safe = kit.browserSafeOps(ui, { turnWaitMs });
        if (safe.length > 0) {
          ops = safe;
          source = strategyError ? 'safe_default_after_error' : 'safe_default';
        }
      }
      if (!ops.length) {
        if (explicitEndTurn) source = 'strategy_end_turn';
        const rec = {
          ts: new Date().toISOString(),
          seat,
          strategy: name,
          screen: ui.screen,
          phase: ui.phase,
          my_turn: ui.myTurn,
          turn: ui.arena?.turn ?? null,
          round: ui.arena?.round ?? null,
          source,
          ops: [],
          warnings,
          explicit_end_turn: explicitEndTurn,
          strategy_error: strategyError,
          note: ui.over ? 'match over' : explicitEndTurn ? 'explicit end_turn with no pass control' : 'no ops',
        };
        await appendJsonl(logPath, rec);
        if (strategyError) console.log(`[browser seat ${seat}] ${strategyError}; no safe ops`);
        else if (explicitEndTurn && warnings.length) {
          console.log(`[browser seat ${seat}] WARNING: ${warnings.join('; ')}`);
        }
        if (once) break;
        if (ui.over) break;
        await sleep(Math.max(loopDelayMs, 250));
        continue;
      }
      const at0 = Date.now();
      const doArgs = [seatCtl, 'do', seat, ...ops.map((o) => JSON.stringify(o))];
      const doRes = await execProcess(process.execPath, doArgs, { timeout: 120_000 });
      const duration = Date.now() - at0;
      const castBatch = ops.some((o) => o.op === 'click_at' || o.op === 'drag');
      const parsedAcks = kit.parseDoAcks(doRes.stdout);
      const failedAcks = parsedAcks.failed;
      const ackFailed = failedAcks.length > 0;
      const ackErrorSummary = failedAcks
        .map((a) => `seq ${a.seq ?? '?'}: ${a.error ?? 'ok:false'}`)
        .join('; ');
      const rec = {
        ts: new Date().toISOString(),
        seat,
        strategy: name,
        screen: ui.screen,
        phase: ui.phase,
        my_turn: ui.myTurn,
        turn: ui.arena?.turn ?? null,
        round: ui.arena?.round ?? null,
        source,
        ops,
        warnings,
        explicit_end_turn: explicitEndTurn,
        cast_batch: castBatch,
        exit_code: doRes.code,
        ack_failed: ackFailed,
        failed_acks: failedAcks,
        duration_ms: duration,
        output_tail: (doRes.stdout ?? '').slice(-2000),
        stderr_tail: (doRes.stderr ?? '').slice(-1000),
        strategy_error: strategyError,
      };
      await appendJsonl(logPath, rec);
      console.log(
        `[browser seat ${seat}] loop ${loops} phase=${ui.phase ?? '?'} my_turn=${ui.myTurn} source=${source} ops=${ops.length}${castBatch ? ' cast' : ''} exit=${doRes.code}${ackFailed ? ` ack_failed=${failedAcks.length}` : ''} (${duration}ms)`,
      );
      if (ackFailed) {
        console.warn(`[browser seat ${seat}] WARNING: seat-ctl do reported ok:false ack(s): ${ackErrorSummary}`);
      }
      if (castBatch) acted++;
      if (once || acted >= maxTurns) break;
      if (doRes.code !== 0 || ackFailed) {
        failures++;
        if (ackFailed && source === 'strategy' && !explicitEndTurn && ui.myTurn && !ui.over) {
          safeFallbackTurnKey = turnKey;
        }
        if (failures >= 3) {
          const detail = ackErrorSummary || doRes.error || firstLine(doRes.stderr || doRes.stdout);
          throw new Error(`seat-ctl do failed ${failures} times: ${detail}`);
        }
      } else {
        failures = 0;
      }
      await sleep(loopDelayMs);
    }
    if (loops >= maxLoops && !once) {
      console.log(`[browser seat ${seat}] stopped after ${loops} loops (${acted} cast batches); log=${logPath}`);
    } else {
      console.log(`[browser seat ${seat}] ${name}: loops=${loops} cast_batches=${acted}; log=${logPath}`);
    }
    return 0;
  } finally {
    // Nothing to clean up: seat-ctl owns the browser seat.
  }
}

async function appendJsonl(path, obj) {
  await appendFile(path, JSON.stringify(obj) + '\n', 'utf8');
}

// ---------------------------------------------------------------------------- bench

function slug(s) {
  return String(s).replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'x';
}

function splitRowForSummary(line) {
  return kit.splitTableRow(line);
}

function parseSummarizeTable(text) {
  const rows = new Map();
  for (const line of String(text ?? '').split(/\r?\n/)) {
    const t = line.trim();
    if (!t.startsWith('|')) continue;
    const cells = splitRowForSummary(t);
    if (!cells.length) continue;
    if (cells[0].toLowerCase() === 'match') continue;
    if (cells.every((c) => /^:?-+:?$/.test(c) || c === '')) continue;
    if (cells.length < 11) continue;
    rows.set(cells[0], {
      dir: cells[0],
      map_seed: cells[1],
      seats: cells[2],
      result: cells[3],
      turns: cells[4],
      plans: cells[5],
      rejected: cells[6],
      failed_steps: cells[7],
      violations: cells[8],
      errors: cells[9],
      replay: cells[10],
    });
  }
  return rows;
}

function resultForSeat(resultText, seat) {
  const t = String(resultText ?? '');
  if (/draw/i.test(t)) return 'draw';
  if (/in progress/i.test(t)) return 'in_progress';
  if (/team A wins/i.test(t)) return seat === 1 ? 'win' : 'loss';
  if (/team B wins/i.test(t)) return seat === 2 ? 'win' : 'loss';
  return 'unknown';
}

async function readJsonl(path) {
  const raw = await readFile(path, 'utf8').catch(() => '');
  const out = [];
  for (const line of raw.split(/\r?\n/)) {
    const t = line.trim();
    if (!t) continue;
    const obj = tryParseJson(t);
    if (obj) out.push(obj);
  }
  return out;
}

function summarizeRunLog(lines) {
  let accepted = 0;
  let rejectedAttempts = 0;
  let fallbackTurns = 0;
  let endTurns = 0;
  let idleEndTurns = 0;
  let failedStepsFromOutput = 0;
  let errors = 0;
  let timingSum = 0;
  let timingCount = 0;
  for (const l of lines) {
    if (l.accepted !== false && !l.error) accepted++;
    for (const a of l.attempts ?? []) {
      if (a?.rejected) rejectedAttempts++;
      if (typeof a?.act_output === 'string') {
        const lines2 = a.act_output.split(/\r?\n/);
        failedStepsFromOutput += lines2.filter((x) => /\bFAILED\b|\bPARTIAL\b/.test(x)).length;
      }
    }
    if (l.fallback) fallbackTurns++;
    if (kit.planHasEndTurn(l.plan)) {
      endTurns++;
      if ((l.observation?.ready_slots?.length ?? 0) > 0) idleEndTurns++;
    }
    if (l.error) errors++;
    if (Number.isFinite(Number(l.timing_ms))) {
      timingSum += Number(l.timing_ms);
      timingCount++;
    }
  }
  return {
    turns: lines.length,
    accepted,
    rejectedAttempts,
    fallbackTurns,
    endTurns,
    idleEndTurns,
    failedStepsFromOutput,
    errors,
    avgTurnMs: timingCount ? Math.round(timingSum / timingCount) : 0,
  };
}

function escapeHtml(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

async function cmdBench(argv) {
  const { opts } = parseArgs(argv, {
    values: ['maps', 'seeds', 'vs', 'out', 'books', 'hp', 'max-turns', 'detail', 'cli', 'retries', 'timeout', 'turn-wait', 'jobs'],
    multi: ['strategy'],
    bools: ['fallback', 'no-fallback', 'daemon', 'no-daemon'],
  });
  const rawStrategies = opts.strategy ?? [];
  if (!rawStrategies.length) {
    throw new Error('bench needs at least one --strategy name=path');
  }
  const strategies = [];
  for (const spec of rawStrategies) {
    let name;
    let pathSpec;
    const eq = spec.indexOf('=');
    if (eq > 0) {
      name = spec.slice(0, eq);
      pathSpec = spec.slice(eq + 1);
    } else {
      pathSpec = spec;
      name = basename(spec).replace(/\.mjs$/i, '');
    }
    const path = await resolveStrategyPath(pathSpec);
    strategies.push({ name, path });
  }
  const vs = opts.vs ?? 'bot:tactical';
  if (vs === 'llm' && strategies.length !== 2) {
    throw new Error('--vs llm requires exactly two --strategy name=path arguments');
  }
  if (vs !== 'llm' && !/^(bot:(easy|tactical)|pass)$/.test(vs)) {
    throw new Error(`--vs must be bot:easy, bot:tactical, pass, or llm (got ${vs})`);
  }
  const maps = String(opts.maps ?? 'drowned_apothecary').split(',').map((s) => s.trim()).filter(Boolean);
  const seeds = String(opts.seeds ?? '1').split(',').map((s) => Number(s.trim())).filter((n) => Number.isFinite(n));
  if (!maps.length) throw new Error('--maps must list at least one map');
  if (!seeds.length) throw new Error('--seeds must list at least one numeric seed');
  const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\..*$/, '');
  const outDir = resolve(opts.out ?? join(REPO_ROOT, 'target/playtest', `bench-${stamp}`));
  const matchesDir = join(outDir, 'matches');
  await mkdir(matchesDir, { recursive: true });
  const cli = opts.cli ?? process.env.ARTIFICERS_CLI ?? 'artificers-cli';
  const detail = opts.detail ?? 'standard';
  const maxTurns = Math.max(1, Math.round(numOpt(opts, 'max-turns', 200)));
  const retries = Math.max(0, Math.round(numOpt(opts, 'retries', 2)));
  const timeoutSec = Math.max(10, numOpt(opts, 'timeout', 600));
  const turnWaitSec = Math.max(5, numOpt(opts, 'turn-wait', 180));
  const fallbackEnabled = boolOpt(opts, 'fallback', true);
  const daemonEnabled = boolOpt(opts, 'daemon', true);
  const jobsRaw = Math.round(numOpt(opts, 'jobs', 1));
  if (jobsRaw < 1) throw new Error(`--jobs must be >= 1, got ${jobsRaw}`);
  const jobs = Math.min(8, jobsRaw);
  const books = opts.books ?? null;
  const hp = opts.hp ?? null;
  const benchT0 = Date.now();

  const matchPlans = [];
  for (const map of maps) {
    for (const seed of seeds) {
      if (vs === 'llm') {
        const [s1, s2] = strategies;
        const id = `${slug(map)}-s${seed}-${slug(s1.name)}-vs-${slug(s2.name)}`;
        matchPlans.push({
          id,
          map,
          seed,
          seats: ['llm', 'llm'],
          runs: [
            { seat: 1, strategy: s1, opponent: s2.name },
            { seat: 2, strategy: s2, opponent: s1.name },
          ],
        });
      } else {
        for (const s of strategies) {
          const id = `${slug(map)}-s${seed}-${slug(s.name)}-vs-${slug(vs)}`;
          matchPlans.push({
            id,
            map,
            seed,
            seats: ['llm', vs],
            runs: [{ seat: 1, strategy: s, opponent: vs }],
          });
        }
      }
    }
  }

  const matchesByIdx = new Array(matchPlans.length);
  const runResultsByIdx = new Array(matchPlans.length);
  const replayChecks = {};
  let nextIdx = 0;

  const runOneMatch = async (mi, workerDaemon) => {
    const mp = matchPlans[mi];
    const dir = join(matchesDir, `${String(mi + 1).padStart(2, '0')}-${mp.id}`);
    const newReq = {
      cmd: 'new',
      dir,
      map: mp.map,
      seed: mp.seed,
      seats: mp.seats.join(','),
    };
    if (books) newReq.books = books;
    if (hp != null) newReq.hp = Number(hp);
    const newArgs = [
      'match',
      'new',
      dir,
      '--map',
      mp.map,
      '--seed',
      String(mp.seed),
      '--seats',
      mp.seats.join(','),
    ];
    if (books) newArgs.push('--books', books);
    if (hp != null) newArgs.push('--hp', String(hp));
    const created = workerDaemon
      ? await workerDaemon.call(newReq, 120_000)
      : await runCli(cli, newArgs, { timeout: 120_000 });
    const createOk = created.code === 0 && !created.error;
    const matchRec = {
      id: mp.id,
      dir,
      map: mp.map,
      seed: mp.seed,
      seats: mp.seats,
      create_ok: createOk,
      create_code: created.code,
      create_error: createOk ? null : created.error ?? firstLine(created.stderr || created.stdout),
      runs: [],
      meta: null,
      summarize_row: null,
      replay_check: null,
    };
    matchesByIdx[mi] = matchRec;
    if (!createOk) {
      console.log(`[bench] ${mp.id}: match new failed: ${matchRec.create_error}`);
      runResultsByIdx[mi] = mp.runs.map((r) => ({
        match_id: mp.id,
        match_dir: dir,
        seat: r.seat,
        strategy: r.strategy.name,
        strategy_path: r.strategy.path,
        opponent: r.opponent,
        map: mp.map,
        seed: mp.seed,
        run_exit: null,
        run_error: `match new failed: ${matchRec.create_error}`,
        stdout_tail: '',
        stderr_tail: '',
        log_lines: [],
      }));
      return;
    }

    const launchRun = async (r) => {
      if (workerDaemon && vs !== 'llm') {
        try {
          const code = await runStrategyMatch({
            strategySpec: r.strategy.path,
            matchDir: dir,
            seatOpt: r.seat,
            detail,
            maxTurns,
            retries,
            previewTicks: 180,
            turnWaitMs: turnWaitSec * 1000,
            fallbackEnabled,
            cli,
            useDaemon: true,
            daemon: workerDaemon,
          });
          return { run: r, res: { code, stdout: '', stderr: '', error: null } };
        } catch (e) {
          return { run: r, res: { code: 1, stdout: '', stderr: e?.message ?? String(e), error: e?.message ?? String(e) } };
        }
      }
      const args = [
        SELF,
        'run',
        r.strategy.path,
        '--match',
        dir,
        '--seat',
        String(r.seat),
        '--detail',
        detail,
        '--max-turns',
        String(maxTurns),
        '--retries',
        String(retries),
        '--cli',
        cli,
        '--turn-wait',
        String(turnWaitSec),
      ];
      if (fallbackEnabled) args.push('--fallback');
      else args.push('--no-fallback');
      if (daemonEnabled) args.push('--daemon');
      else args.push('--no-daemon');
      const res = await execProcess(process.execPath, args, { timeout: timeoutSec * 1000 });
      return { run: r, res };
    };
    const settled = await Promise.all(mp.runs.map(launchRun));
    const perMatchRuns = [];
    for (const { run: r, res } of settled) {
      const allLines = await readJsonl(join(dir, 'strategy-run.jsonl'));
      // Head-to-head seats share DIR/strategy-run.jsonl; count only this seat's turns.
      const lines = allLines.filter((l) => l.seat === undefined || Number(l.seat) === r.seat);
      const runError =
        res.error ??
        (res.code !== 0 ? firstLine(res.stderr || res.stdout) || `run exited ${res.code}` : null);
      perMatchRuns.push({
        match_id: mp.id,
        match_dir: dir,
        seat: r.seat,
        strategy: r.strategy.name,
        strategy_path: r.strategy.path,
        opponent: r.opponent,
        map: mp.map,
        seed: mp.seed,
        run_exit: res.code,
        run_error: runError,
        stdout_tail: (res.stdout ?? '').slice(-1500),
        stderr_tail: (res.stderr ?? '').slice(-1000),
        log_lines: lines,
      });
      matchRec.runs.push({ seat: r.seat, strategy: r.strategy.name, exit: res.code, error: runError });
    }
    runResultsByIdx[mi] = perMatchRuns;
    if (workerDaemon) {
      const rc = await workerDaemon.call({ cmd: 'replay-check', dir }, 120_000);
      const ok = rc.code === 0 && /replay-check ok/i.test(rc.stdout) && !rc.error;
      replayChecks[dir] = {
        ok,
        code: rc.code,
        output: (rc.stdout || rc.stderr || rc.error || '').trim(),
      };
    }
    console.log(
      `[bench] ${mi + 1}/${matchPlans.length} ${mp.id}: ${mp.runs
        .map((r) => {
          const hit = settled.find((s) => s.run === r);
          return `${r.strategy.name}@${r.seat}:${hit?.res.code ?? '?'}`;
        })
        .join(' ')}`,
    );
  };

  const workerCount = Math.min(jobs, matchPlans.length);
  const workers = [];
  for (let wi = 0; wi < workerCount; wi++) {
    workers.push(
      (async () => {
        const workerDaemon = daemonEnabled && vs !== 'llm' ? new MatchDaemon(cli) : null;
        try {
          while (true) {
            const mi = nextIdx++;
            if (mi >= matchPlans.length) break;
            await runOneMatch(mi, workerDaemon);
          }
        } finally {
          if (workerDaemon) await workerDaemon.close().catch(() => {});
        }
      })(),
    );
  }
  await Promise.all(workers);

  const matches = matchesByIdx.filter(Boolean);
  const runResults = runResultsByIdx.flat().filter(Boolean);
  const createdDirs = matches.filter((m) => m.create_ok).map((m) => m.dir);

  // Summarize (skipping redundant replay-check because every dir is verified by worker daemons or
  // the fallback replay-check loop immediately below).
  let summarizeText = '';
  let summarizeCode = null;
  if (createdDirs.length) {
    const sum = await runCli(cli, ['match', 'summarize', '--no-replay', ...createdDirs], {
      timeout: 180_000,
    });
    summarizeText = sum.stdout;
    summarizeCode = sum.code;
    if (sum.error) summarizeText += `\n[summarize error] ${sum.error}\n`;
  }
  const summarizeRows = parseSummarizeTable(summarizeText);
  for (const dir of createdDirs) {
    if (replayChecks[dir]) continue;
    const rc = await runCli(cli, ['match', 'replay-check', dir], { timeout: 120_000 });
    const ok = rc.code === 0 && /replay-check ok/i.test(rc.stdout) && !rc.error;
    replayChecks[dir] = {
      ok,
      code: rc.code,
      output: (rc.stdout || rc.stderr || rc.error || '').trim(),
    };
  }
  const elapsedMs = Date.now() - benchT0;
  const succeededMatches = matches.filter(
    (m) => m.create_ok && m.runs.length > 0 && m.runs.every((r) => r.exit === 0 && !r.error),
  ).length;

  // Gather meta + metrics.
  const runs = [];
  for (const rr of runResults) {
    const matchRec = matches.find((m) => m.dir === rr.match_dir);
    let meta = null;
    try {
      meta = JSON.parse(await readFile(join(rr.match_dir, 'meta.json'), 'utf8'));
    } catch {
      meta = null;
    }
    if (matchRec && !matchRec.meta && meta) matchRec.meta = meta;
    const row = summarizeRows.get(rr.match_dir) ?? summarizeRows.get(rr.match_dir.replace(/\/$/, '')) ?? null;
    if (matchRec && row && !matchRec.summarize_row) matchRec.summarize_row = row;
    const rc = replayChecks[rr.match_dir] ?? null;
    if (matchRec && rc && !matchRec.replay_check) matchRec.replay_check = rc;
    const seatIdx = rr.seat - 1;
    const summary = summarizeRunLog(rr.log_lines ?? []);
    const metaFailed = meta?.failed_steps?.[seatIdx];
    const metaPlans = meta?.plans?.[seatIdx];
    const metaRejected = meta?.rejected?.[seatIdx];
    const resultText = row?.result ?? 'unknown';
    const strategyResult = resultForSeat(resultText, rr.seat);
    const replayOk = rc ? rc.ok : /^ok$/i.test(row?.replay ?? '');
    const errors =
      (meta?.errors?.length ?? 0) +
      (rr.run_error ? 1 : 0) +
      (summary.errors ?? 0);
    runs.push({
      match_id: rr.match_id,
      match_dir: rr.match_dir,
      strategy: rr.strategy,
      strategy_path: rr.strategy_path,
      seat: rr.seat,
      opponent: rr.opponent,
      map: rr.map,
      seed: rr.seed,
      result: resultText,
      strategy_result: strategyResult,
      turns: summary.turns,
      plans_accepted: metaPlans ?? summary.accepted,
      rejected_plans: metaRejected ?? summary.rejectedAttempts,
      rejected_attempts: summary.rejectedAttempts,
      fallback_turns: summary.fallbackTurns,
      end_turns: summary.endTurns,
      idle_end_turns: summary.idleEndTurns,
      failed_steps: metaFailed ?? summary.failedStepsFromOutput,
      violations: meta?.violation_total ?? 0,
      errors,
      replay_check: replayOk ? 'ok' : `FAIL${row?.replay ? ` (${row.replay})` : ''}`,
      replay_ok: replayOk,
      avg_turn_ms: summary.avgTurnMs,
      run_exit: rr.run_exit,
      run_error: rr.run_error,
      stdout_tail: rr.stdout_tail,
      stderr_tail: rr.stderr_tail,
      summarize_row: row,
      log_path: join(rr.match_dir, 'strategy-run.jsonl'),
    });
  }

  // Per-match replay check attached.
  for (const m of matches) {
    m.replay_check = replayChecks[m.dir] ?? m.replay_check ?? null;
  }

  // Aggregates by strategy.
  const aggregates = {};
  for (const r of runs) {
    const a = (aggregates[r.strategy] ??= {
      matches: 0,
      wins: 0,
      losses: 0,
      draws: 0,
      in_progress: 0,
      unknown: 0,
      turns: 0,
      plans_accepted: 0,
      rejected_attempts: 0,
      fallback_turns: 0,
      end_turns: 0,
      idle_end_turns: 0,
      failed_steps: 0,
      violations: 0,
      errors: 0,
      replay_failures: 0,
      avg_turn_ms: 0,
    });
    a.matches++;
    if (r.strategy_result === 'win') a.wins++;
    else if (r.strategy_result === 'loss') a.losses++;
    else if (r.strategy_result === 'draw') a.draws++;
    else if (r.strategy_result === 'in_progress') a.in_progress++;
    else a.unknown++;
    a.turns += r.turns;
    a.plans_accepted += r.plans_accepted;
    a.rejected_attempts += r.rejected_attempts;
    a.fallback_turns += r.fallback_turns;
    a.end_turns += r.end_turns;
    a.idle_end_turns += r.idle_end_turns;
    a.failed_steps += r.failed_steps;
    a.violations += r.violations;
    a.errors += r.errors;
    if (!r.replay_ok) a.replay_failures++;
    a.avg_turn_ms += r.avg_turn_ms;
  }
  for (const a of Object.values(aggregates)) {
    a.avg_turn_ms = a.matches ? Math.round(a.avg_turn_ms / a.matches) : 0;
  }

  const config = {
    maps,
    seeds,
    vs,
    strategies: strategies.map((s) => ({ name: s.name, path: s.path })),
    books,
    hp: hp != null ? Number(hp) : null,
    max_turns: maxTurns,
    detail,
    fallback: fallbackEnabled,
    daemon: daemonEnabled,
    jobs,
    retries,
    cli,
    out: outDir,
  };
  const bench = {
    generated_at: new Date().toISOString(),
    elapsed_ms: elapsedMs,
    succeeded_matches: succeededMatches,
    config,
    matches,
    runs,
    aggregates,
    summarize_text: summarizeText,
    summarize_code: summarizeCode,
    replay_checks: replayChecks,
  };
  await writeFile(join(outDir, 'bench.json'), JSON.stringify(bench, null, 2) + '\n', 'utf8');

  // Markdown summary.
  const md = [];
  md.push('# Artificers strategy bench');
  md.push('');
  md.push(`Generated: ${bench.generated_at}`);
  md.push('');
  md.push(
    `Config: maps=${maps.join(',')} seeds=${seeds.join(',')} vs=${vs} strategies=${strategies
      .map((s) => s.name)
      .join(',')}${books ? ` books=${books}` : ''}${hp != null ? ` hp=${hp}` : ''} detail=${detail} fallback=${fallbackEnabled} retries=${retries} jobs=${jobs} daemon=${daemonEnabled}`,
  );
  md.push(`Elapsed: ${(elapsedMs / 1000).toFixed(2)} s (${succeededMatches}/${matches.length} matches succeeded)`);
  md.push('');
  md.push('## Aggregate by strategy');
  md.push('');
  md.push(
    '| strategy | matches | W-L-D | turns | accepted | rejected | fallback | idle/pass | failed steps | violations | errors | replay fail | avg turn ms |',
  );
  md.push('| :--- | ---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |');
  for (const s of strategies) {
    const a = aggregates[s.name];
    if (!a) continue;
    md.push(
      `| ${s.name} | ${a.matches} | ${a.wins}-${a.losses}-${a.draws}${a.in_progress ? ` (${a.in_progress} in progress)` : ''}${a.unknown ? ` (${a.unknown} unknown)` : ''} | ${a.turns} | ${a.plans_accepted} | ${a.rejected_attempts} | ${a.fallback_turns} | ${a.idle_end_turns} | ${a.failed_steps} | ${a.violations} | ${a.errors} | ${a.replay_failures} | ${a.avg_turn_ms} |`,
    );
  }
  md.push('');
  md.push('## Matches');
  md.push('');
  md.push(
    '| strategy | seat | opponent | map | seed | result / winner | outcome | turns | accepted | rejected | fallback | idle/pass | failed steps | violations | errors | replay |',
  );
  md.push('| :--- | ---: | :--- | :--- | ---: | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |');
  for (const r of runs) {
    md.push(
      `| ${r.strategy} | ${r.seat} | ${r.opponent} | ${r.map} | ${r.seed} | ${r.result} | ${r.strategy_result} | ${r.turns} | ${r.plans_accepted} | ${r.rejected_attempts} | ${r.fallback_turns} | ${r.idle_end_turns} | ${r.failed_steps} | ${r.violations} | ${r.errors} | ${r.replay_check} |`,
    );
  }
  md.push('');
  md.push('## Outputs');
  md.push('');
  md.push(`- bench.json: \`${join(outDir, 'bench.json')}\``);
  md.push(`- matches: \`${matchesDir}\``);
  md.push(`- summarize output is embedded in bench.json (summarize exit ${summarizeCode})`);
  md.push('');
  const mdText = md.join('\n');
  await writeFile(join(outDir, 'summary.md'), mdText, 'utf8');

  // Concise HTML summary.
  const htmlRows = runs
    .map(
      (r) => `<tr>
<td>${escapeHtml(r.strategy)}</td><td>${r.seat}</td><td>${escapeHtml(r.opponent)}</td>
<td>${escapeHtml(r.map)}</td><td>${r.seed}</td><td>${escapeHtml(r.result)}</td>
<td>${escapeHtml(r.strategy_result)}</td><td>${r.turns}</td><td>${r.plans_accepted}</td>
<td>${r.rejected_attempts}</td><td>${r.fallback_turns}</td><td>${r.idle_end_turns}</td>
<td>${r.failed_steps}</td><td>${r.violations}</td><td>${r.errors}</td>
<td>${escapeHtml(r.replay_check)}</td></tr>`,
    )
    .join('\n');
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Artificers strategy bench</title>
<style>body{font-family:system-ui,sans-serif;margin:24px;color:#1d252d;background:#f6f1e7}h1{font-size:22px}table{border-collapse:collapse;margin:12px 0;font-size:13px}th,td{border:1px solid #c8bda9;padding:4px 8px;text-align:left}th{background:#e7dcc8}code{background:#eee}</style>
</head><body>
<h1>Artificers strategy bench</h1>
<p>Generated: ${escapeHtml(bench.generated_at)}<br>Config: ${escapeHtml(JSON.stringify(config))}</p>
<table><thead><tr><th>strategy</th><th>seat</th><th>opponent</th><th>map</th><th>seed</th><th>result / winner</th><th>outcome</th><th>turns</th><th>accepted</th><th>rejected</th><th>fallback</th><th>idle/pass</th><th>failed steps</th><th>violations</th><th>errors</th><th>replay</th></tr></thead>
<tbody>
${htmlRows}
</tbody></table>
</body></html>
`;
  await writeFile(join(outDir, 'summary.html'), html, 'utf8');

  console.log('');
  console.log(mdText);
  return succeededMatches > 0 ? 0 : 1;
}

// ---------------------------------------------------------------------------- list

async function cmdList(argv) {
  const { opts } = parseArgs(argv, { bools: ['json'] });
  let entries = [];
  try {
    entries = (await readdir(STRATEGIES_DIR)).filter((f) => f.endsWith('.mjs')).sort();
  } catch {
    entries = [];
  }
  const rows = [];
  for (const file of entries) {
    const path = join(STRATEGIES_DIR, file);
    const base = file.replace(/\.mjs$/i, '');
    let meta = null;
    let error = null;
    try {
      const { mod } = await importStrategy(path);
      meta = mod.meta && typeof mod.meta === 'object' ? mod.meta : null;
    } catch (e) {
      error = e?.message ?? String(e);
    }
    rows.push({
      name: meta?.name ?? base,
      file,
      path,
      description: meta?.description ?? '',
      author: meta?.author ?? '',
      notes: meta?.notes ?? '',
      tags: meta?.tags ?? [],
      error,
    });
  }
  if (opts.json) {
    console.log(JSON.stringify(rows, null, 2));
    return 0;
  }
  if (!rows.length) {
    console.log(`No strategies in ${STRATEGIES_DIR}. Create one with: strategy-ctl.mjs init <name>`);
    return 0;
  }
  console.log('| strategy | file | author | description |');
  console.log('| :--- | :--- | :--- | :--- |');
  for (const r of rows) {
    const desc = r.error ? `LOAD ERROR: ${r.error}` : r.description;
    console.log(
      `| ${r.name} | ${r.file} | ${r.author || '—'} | ${String(desc).replace(/\|/g, '\\|')} |`,
    );
  }
  return 0;
}

// ---------------------------------------------------------------------------- init

function strategyTemplate(name) {
  return `import {
  nearestFoe,
  readySpells,
  estimateShot,
  liftedAim,
  castStep,
  makePlan,
  endTurnStep,
} from '../strategy-kit.mjs';

export const meta = {
  name: ${JSON.stringify(name)},
  description: 'Describe what this strategy does and when to use it.',
  author: 'playtester',
  notes: 'Created by strategy-ctl init. Uses observation fields only, so it works on any map/book.',
};

// plan(observation, ctx) returns a TurnPlan object/array/JSON string.
// ctx.preview(plan, { ticks }) runs \`artificers-cli match preview --plan-file\`; ctx.cli(args)
// runs another CLI command; ctx.rejections lists earlier rejected attempts this turn.
export default async function plan(obs, ctx) {
  if (!obs?.your_turn) return makePlan(endTurnStep());
  const me = obs.artificers?.find((a) => a.you);
  const foe = nearestFoe(obs);
  const ready = readySpells(obs);
  if (!ready.length || !foe) return makePlan(endTurnStep());
  const spell = ready[0];
  const est = estimateShot(obs, spell, foe.pos, { from: me?.pos });
  const bearing = foe.bearing_deg ?? 0;
  const aim = est ? est.aim_deg : liftedAim(bearing, 20);
  const power = est ? est.power : 0.7;
  const direct = makePlan(castStep(spell.slot, aim, power, 'flee'));
  if (ctx?.preview) {
    const preview = await ctx.preview(direct, { ticks: 180 });
    if (!preview.selfBlast && !preview.cannot) return direct;
    const lob = makePlan(castStep(spell.slot, liftedAim(bearing, 35), 0.75, 'flee'));
    const p2 = await ctx.preview(lob, { ticks: 180 });
    if (!p2.selfBlast && !p2.cannot) return lob;
    return makePlan(castStep(spell.slot, liftedAim(bearing, 35), 0.75, 'flee', { allow_self_blast: true }));
  }
  return direct;
}

// Optional browser hook: return a list of seat-ctl ops for the browser adapter. If omitted,
// strategy-ctl.mjs browser converts the TurnPlan returned by plan() into batched seat-ctl ops.
// export function browser(ctx) {
//   return [...ctx.waitTurnOp(), ...ctx.castDesktop({ slot: 1, aim_deg: 45, power: 0.7, retreat: 'flee' })];
// }
`;
}

async function cmdInit(argv) {
  const { pos, opts } = parseArgs(argv, { bools: ['force'] });
  const raw = pos[0];
  if (!raw) throw new Error('usage: strategy-ctl.mjs init <name> [--force]');
  const name = String(raw).replace(/\.mjs$/i, '');
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(name)) {
    throw new Error(`invalid strategy name ${JSON.stringify(raw)} (use letters, digits, . _ -)`);
  }
  await mkdir(STRATEGIES_DIR, { recursive: true });
  const path = join(STRATEGIES_DIR, `${name}.mjs`);
  if ((await existsFile(path)) && !opts.force) {
    throw new Error(`${path} already exists (pass --force to overwrite)`);
  }
  await writeFile(path, strategyTemplate(name), 'utf8');
  console.log(`created ${path}`);
  return 0;
}

// ---------------------------------------------------------------------------- help / main

const HELP = `strategy-ctl.mjs — Artificers playtest strategies (Node stdlib only)

Usage:
  node scripts/playtest/strategy-ctl.mjs run <strategy-file-or-name> --match DIR
       [--seat N] [--detail standard] [--max-turns N] [--fallback|--no-fallback]
       [--daemon|--no-daemon] [--retries N] [--cli PATH] [--preview-ticks N] [--turn-wait SECS]
       Drive a CLI match DIR (artificers-cli match observe/preview/act). Logs DIR/strategy-run.jsonl.

  node scripts/playtest/strategy-ctl.mjs browser <strategy-file-or-name> --seat SEAT
       [--seat-ctl PATH] [--max-turns N] [--once] [--log PATH] [--turn-wait-ms MS]
       Drive a browser/CDP seat through seat-ctl.mjs in batched do calls.
       Logs target/playtest/strategy-browser.jsonl (override with --log).

  node scripts/playtest/strategy-ctl.mjs bench --strategy name=path [--strategy name2=path2]
       [--maps m1,m2] [--seeds 1,7] [--vs bot:tactical|bot:easy|pass|llm]
       [--out DIR] [--books ignis,volta] [--hp N] [--max-turns N] [--detail standard]
       [--jobs N] [--daemon|--no-daemon] [--fallback|--no-fallback]
       [--retries N] [--timeout SECS] [--turn-wait SECS] [--cli PATH]
       Compare strategies across maps/seeds/opponents. --vs llm takes exactly two strategies.
       --jobs N (1-8, default 1) runs matches concurrently; daemon mode is enabled by default.
       Writes bench.json, summary.md and summary.html under --out (default target/playtest/bench-<ts>).

  node scripts/playtest/strategy-ctl.mjs list [--json]
       List scripts/playtest/strategies/*.mjs with metadata.

  node scripts/playtest/strategy-ctl.mjs init <name> [--force]
       Scaffold scripts/playtest/strategies/<name>.mjs.

Strategy module contract:
  export const meta = { name, description, author, notes };
  export default async function plan(observation, ctx) { return { steps: [...] }; }
  Optional: export function browser(ctx) { return [ /* seat-ctl ops */ ]; }
  ctx.preview(plan, {ticks}) -> parsed preview; ctx.cli(args) -> {code,stdout,stderr};
  ctx.rejections / ctx.lastRejection / ctx.attempt for retries.
  See docs/playtest/strategy-tooling.md and scripts/playtest/strategy-kit.mjs.
`;

async function main() {
  const [, , cmd, ...rest] = process.argv;
  try {
    switch (cmd) {
      case 'run':
        return await cmdRun(rest);
      case 'browser':
        return await cmdBrowser(rest);
      case 'bench':
        return await cmdBench(rest);
      case 'list':
        return await cmdList(rest);
      case 'init':
        return await cmdInit(rest);
      case undefined:
      case 'help':
      case '--help':
      case '-h':
        console.log(HELP);
        return 0;
      default:
        throw new Error(`unknown subcommand ${JSON.stringify(cmd)} (try help)`);
    }
  } catch (e) {
    console.error(`strategy-ctl: ${e?.message ?? e}`);
    return 1;
  }
}

const code = await main();
process.exitCode = code;
