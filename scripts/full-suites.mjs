#!/usr/bin/env node
// The full desktop and phone suites, in parts that run side by side, on a finished web build:
//
//   node scripts/full-suites.mjs --out DIR                    all parts, 4 at a time (16 cores: about 23 minutes)
//   node scripts/full-suites.mjs --out DIR --jobs 1 --cores 8-11 --load 12     one after another, on a shared machine
//   node scripts/full-suites.mjs --out DIR --part party phone craft rest      only these (two machines: about 15 minutes)
//   node scripts/full-suites.mjs --list
//
// It passes only when every suite in tests/ui, and every extra check listed below, reported a
// pass. A part that crashed, was cut off or left one out is a failure, and says which.
//
// Run it inside `nix develop` after `trunk build --release --cargo-profile web` (or pass --dist DIR).
// Xvfb is taken from $XVFB or the PATH, Mesa from /run/opengl-driver. --threads sets the drawing
// threads per page (4): with fewer, real-time checks run too slowly to mean anything.
import {spawn} from 'node:child_process';
import {existsSync, openSync} from 'node:fs';
import {mkdir, readFile, readdir, rm} from 'node:fs/promises';
import {basename, dirname, join, resolve} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');

/** `suites`: file names under tests/ui. `extra`: what ui-walk checks besides, because of
 *  them. `walk`: a walk of its own instead, with these arguments, against the relay on this machine. Longest first, 3 to 15 minutes each: that is the order they start in. */
export const PARTS = {
  // The layouts again with a party connected: its button is wider then.
  party: {inParty: true, suites: ['suite_b_lobby', 'suite_c_spellforge', 'suite_d_world_canvas', 'suite_e_wardrobe', 'suite_k_anvil',
    'suite_l_live_trial', 'suite_m_editor_toolbar']},
  phone: {mobile: true, extra: ['mobile_rune_library', 'mobile_real_dom_touch', 'world_canvas_library', 'replay_e2e', 'books']},
  craft: {suites: ['suite_c_spellforge'], extra: ['desktop_wheel_scroll', 'books']},
  // Whatever no other part names, so that a new suite is never forgotten.
  rest: {rest: true, extra: []},
  editors: {suites: ['suite_d_world_canvas', 'suite_m_editor_toolbar', 'suite_k_anvil', 'suite_e_wardrobe', 'real/suite_d_custom_map'],
    extra: ['mm2_long_share_modal', 'world_canvas_library', 'live_drag_paint_before_release']},
  match: {suites: ['suite_a_title_settings', 'suite_f_match_hud', 'real/suite_f_real_match', 'real/suite_f_live_trial'],
    extra: ['keys1_real_rebind_match', 'p0b_trial_lab_and_wand_isolation', 'replay_e2e']},
  'party-phone': {mobile: true, inParty: true, suites: ['mobile/suite_l_phone_live', 'mobile/suite_w_touch_wardrobe',
    'mobile/suite_y_touch_canvas', 'mobile/suite_z_touch_anvil']},
  // Three friends in the Lab, then watching a duel and a Live Trial with a player reload at one minute.
  friends: {walk: ['--shared-lab', '--meet', '--watching'], suites: []},
  'friends-phone': {walk: ['--shared-lab', '--meet', '--watching', '--mobile', '--size', '800x360', '--safe-area', '0,44,16,44'], suites: []},
  // The same party in Practice: painting, editing a book, a match, leaving and a kick.
  'shared-lab': {walk: ['--shared-lab'], suites: []},
  'shared-lab-phone': {walk: ['--shared-lab', '--mobile', '--size', '800x360', '--safe-area', '0,44,16,44'], suites: []},
};

/** Fills in the parts that take what is left. `found` lists every suite, as in `suites`. */
export function plan(found) {
  const named = new Set(Object.values(PARTS).filter((p) => !p.inParty).flatMap((p) => p.suites ?? []));
  const parts = structuredClone(PARTS);
  parts.phone.suites = found.filter((s) => s.startsWith('mobile/'));
  parts.rest.suites = found.filter((s) => !s.startsWith('mobile/') && !named.has(s));
  for (const [name, p] of Object.entries(parts))
    for (const s of p.suites) if (!found.includes(s)) throw Error(`${name}: there is no suite ${s}`);
  return parts;
}

/** What is wrong with a part, from ui-walk's --json report (null: it never got to write one). */
export function verdict(part, report, code) {
  const wanted = [...part.suites.map((s) => basename(s)), ...(part.extra ?? [])];
  const got = new Map((report?.results ?? []).map((r) => [r.suite, r]));
  const wrong = wanted.filter((s) => !got.has(s)).map((s) => `${s} did not run`);
  for (const r of got.values()) if (!r.pass) wrong.push(`${r.suite} failed: ${r.failure?.msg ?? JSON.stringify(r.failure)}`);
  for (const l of report?.layout ?? []) wrong.push(`layout: ${l}`);
  for (const e of report?.consoleErrors ?? []) wrong.push(`console: ${typeof e === 'string' ? e : JSON.stringify(e)}`);
  if (code === 'time') wrong.unshift('cut off at the time limit');
  else if (code !== 0 && !wrong.length) wrong.push(`the walk ended with ${code}`);
  return wrong;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  const opt = {jobs: '4', threads: '4', minutes: '40', display: '90', dist: join(repo, 'dist'), part: []};
  for (let i = 2, key; i < process.argv.length; i++) {
    const a = process.argv[i];
    if (a.startsWith('--')) opt[key = a.slice(2)] = key === 'part' ? [] : true;
    else if (key === 'part') opt.part.push(a);
    else opt[key] = a;
  }
  const found = [];
  for (const d of ['', 'real/', 'mobile/', 'mobile/real/'])
    for (const f of (await readdir(join(repo, 'tests/ui', d))).sort())
      if (/^suite_.*\.json$/.test(f)) found.push(d + basename(f, '.json'));
  const parts = plan(found);
  for (const p of opt.part) if (!parts[p]) throw Error(`no part ${p}: ${Object.keys(parts).join(', ')}`);
  const names = opt.part.length ? opt.part : Object.keys(parts);
  if (opt.list) return names.forEach((n) => console.log(`${n}: ${[...parts[n].suites, ...(parts[n].extra ?? []), ...(parts[n].walk ?? [])].join(' ')}`));
  if (typeof opt.out !== 'string') throw Error('--out DIR is where logs and pictures go');
  if (!existsSync(join(opt.dist, 'index.html'))) throw Error('no web build: run trunk build, or pass --dist DIR');
  const out = resolve(opt.out);
  await mkdir(out, {recursive: true});

  // Walks with a relay share its ports, so only one of them runs at a time.
  let relay = Promise.resolve();
  const run = (name, display) => {
    if (!parts[name].walk) return start(name, display);
    const turn = relay.then(() => start(name, display));
    relay = turn.catch(() => {});
    return turn;
  };
  const start = async (name, display) => {
    const p = parts[name], log = join(out, `${name}.log`), json = join(out, `${name}.json`);
    await rm(json, {force: true});
    while (opt.load && Number((await readFile('/proc/loadavg', 'utf8')).split(' ')[0]) >= Number(opt.load)) await sleep(10_000);
    const fail = (why) => { console.log(`FAIL ${name}: ${why}. No check in it ran.`); return [why]; };
    const x = spawn(process.env.XVFB ?? 'Xvfb', [`:${display}`, '-screen', '0', '1600x1000x24', '-nolisten', 'tcp'], {stdio: 'ignore'});
    let gone = false;
    x.on('error', () => { gone = true; }).on('exit', () => { gone = true; });
    await sleep(1500);
    if (gone) return fail(`display :${display} did not start`);
    const walk = ['node', join(repo, 'scripts/ui-walk.mjs'), '--dist', resolve(opt.dist), '--json', json, '--shots', join(out, name),
      ...(p.walk ?? []), ...(p.mobile ? ['--mobile'] : []), ...(p.inParty ? ['--suites-only', '--in-party'] : []),
      ...p.suites.map((s) => join(repo, 'tests/ui', `${s}.json`))];
    const [cmd, ...args] = opt.cores ? ['taskset', '-c', opt.cores, ...walk] : walk;
    const fd = openSync(log, 'w'), t0 = Date.now();
    const code = await new Promise((done) => {
      const w = spawn(cmd, args, {stdio: ['ignore', fd, fd], env: {...process.env, DISPLAY: `:${display}`, ARTIFICERS_NO_AUDIO: '1',
        UI_WALK_MESA: '1', LP_NUM_THREADS: String(opt.threads), LIBGL_ALWAYS_SOFTWARE: '1'}});
      const late = setTimeout(() => { w.kill('SIGTERM'); done('time'); }, Number(opt.minutes) * 60_000);
      w.on('error', (e) => { clearTimeout(late); done(e.message); }).on('exit', (c, s) => { clearTimeout(late); done(c ?? s); });
    });
    // The next part of this lane starts the same display again, which fails while this one still holds it.
    x.kill();
    for (let n = 0; !gone && n < 50; n++) await sleep(100);
    const report = await readFile(json, 'utf8').then(JSON.parse).catch(() => null);
    const wrong = verdict(p, report, code);
    // A walk of its own writes no report. It ends with 0 only after its last step, and says where it failed.
    if (p.walk && wrong.length) wrong.push(...(await readFile(log, 'utf8')).split('\n').filter((l) => l.includes('FAIL during')));
    console.log(`${wrong.length ? 'FAIL' : 'pass'} ${name} (${p.walk ? 'own walk' : `${p.suites.length + (p.extra?.length ?? 0)} checks`}, ${Math.round((Date.now() - t0) / 1000)} s)`);
    for (const w of wrong.slice(0, 20)) console.log(`  ${w.slice(0, 400)}`);
    return wrong;
  };

  const queue = [...names], failed = [];
  await Promise.all(Array.from({length: Math.min(Number(opt.jobs), queue.length)}, async (_, lane) => {
    for (let name; (name = queue.shift());) if ((await run(name, Number(opt.display) + lane)).length) failed.push(name);
  }));
  console.log(failed.length ? `full suites: FAILED (${failed.join(', ')})` : `full suites: all ${names.length} parts passed`);
  process.exit(failed.length ? 1 : 0);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  main().catch((e) => { console.error(e.message); process.exit(2); });
