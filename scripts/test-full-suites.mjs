// node --test scripts/test-full-suites.mjs
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {PARTS, plan, verdict} from './full-suites.mjs';
import {missingPartyControls} from './watching-e2e.mjs';
import {replayWasQuiet} from './live-reload-e2e.mjs';
import {walkFailureReason} from './shared-lab-e2e.mjs';

test('a standalone walk reports script faults without passing page values to the log', () => {
  const message = "Cannot access 'lastStep' before initialization";
  const reason = walkFailureReason(new ReferenceError(message + '\nprivate details'));
  assert.ok(reason.startsWith('ReferenceError: ' + message));
  assert.ok(!reason.includes('private'));
  const page = walkFailureReason(new Error('page: TypeError: private details'));
  assert.ok(page.startsWith('Error: page: TypeError'));
  assert.ok(!page.includes('private'));
});

test('a reloaded cast remains in the log without repeating the effects', () => {
  const cast = {tick: 900, artificer: 1, kind: 'cast', shown: true};
  const before = {recent_casts: [cast]};
  const kept = {...cast, shown: false};
  assert(replayWasQuiet(before, {recent_casts: [kept]}));
  for (const log of [[], [cast], [cast, kept], [{...kept, tick: 880}]]) {
    assert(!replayWasQuiet(before, {recent_casts: log}));
  }
});

test('the party banner and panel draw every offered control', () => {
  const drawn = {role: 'Button', bounds: {x: 5, y: 9, w: 90, h: 44}};
  const nodes = {
    'panel.party.follow': {role: 'Panel'},
    'btn.party.watch': drawn,
    'toggle.party.open': {...drawn, role: 'Toggle'},
    'input.party.name': {...drawn, role: 'TextInput'},
    'btn.party.promote.1': {...drawn, enabled: false},
    'btn.party.future_action': drawn,
  };
  assert.deepEqual(missingPartyControls({nodes}), []);
  for (const [id, node] of Object.entries(nodes).slice(1)) {
    for (const bounds of [null, {w: 0, h: 44}]) {
      assert.deepEqual(missingPartyControls({nodes: {...nodes, [id]: {...node, bounds}}}), [id]);
    }
  }
});

const at = (d) => readdirSync(new URL(`../tests/ui/${d}`, import.meta.url)).filter((f) => /^suite_.*\.json$/.test(f)).map((f) => d + f.slice(0, -5));
const found = [...at(''), ...at('real/'), ...at('mobile/'), ...at('mobile/real/')];

test('every suite runs once without a party, a new one too', () => {
  const parts = plan([...found, 'suite_z_brand_new']);
  const alone = Object.values(parts).filter((p) => !p.inParty).flatMap((p) => p.suites);
  assert.deepEqual([...alone].sort(), [...found, 'suite_z_brand_new'].sort());
  assert(parts.rest.suites.includes('suite_z_brand_new'));
  assert.throws(() => plan(found.filter((s) => s !== 'suite_k_anvil')), /no suite suite_k_anvil/);
});

/** Why a suite is for a phone: it asks for that layout, or its name or title says so. */
const forPhones = (name, suite) => suite.setup?.layout === 'compact_touch' || /phone|touch|mobile/i.test(`${name.split('/').pop()} ${suite.name}`);

test('a suite for phones runs in phone parts only, and every other one in desktop parts', () => {
  const misplaced = (names, read) => Object.entries(plan(names)).flatMap(([part, p]) => p.suites
    .filter((s) => forPhones(s, read(s)) !== !!p.mobile).map((s) => `${part}: ${s}`));
  const read = (s) => JSON.parse(readFileSync(new URL(`../tests/ui/${s}.json`, import.meta.url), 'utf8'));
  assert.deepEqual(misplaced(found, read), []);
  // A phone's screen in a desktop window went unnoticed until a suite expected "tap" and read "move".
  const stray = (s) => s === 'real/suite_new' ? {name: 'New', setup: {layout: 'compact_touch'}} : s === 'real/suite_new_phone' ? {name: 'New'} : read(s);
  assert.deepEqual(misplaced([...found, 'real/suite_new', 'real/suite_new_phone'], stray), ['rest: real/suite_new', 'rest: real/suite_new_phone']);
});

test('the release checks on GitHub run every part', () => {
  const file = readFileSync(new URL('../.github/workflows/release-checks.yml', import.meta.url), 'utf8');
  assert.deepEqual(file.match(/^ +part: \[(.*)\]$/m)[1].split(', ').sort(), Object.keys(PARTS).sort());
});

test('friends meet in the Lab on a desktop and on a phone', () => {
  const walks = Object.values(plan(found)).filter((p) => p.walk);
  // Meeting, and everything else a party does in the Lab and Practice, each on both.
  assert(walks.every((p) => p.walk.includes('--shared-lab')));
  assert(walks.every(p => p.walk.includes('--watching') === p.walk.includes('--meet')));
  const kinds = walks.map((p) => [p.walk.includes('--meet'), p.walk.includes('--mobile')].join());
  assert.deepEqual(kinds.sort(), ['false,false', 'false,true', 'true,false', 'true,true']);
  // These write no report, so the way they ended decides.
  assert.deepEqual(verdict(walks[0], null, 0), []);
  assert.deepEqual(verdict(walks[0], null, 1), ['the walk ended with 1']);
  assert.deepEqual(verdict(walks[0], null, 'time'), ['cut off at the time limit']);
});

test('only a complete, clean report passes', () => {
  const part = {suites: ['real/suite_x'], extra: ['replay_e2e']};
  const ok = {results: [{suite: 'suite_x', pass: true}, {suite: 'replay_e2e', pass: true}], layout: [], consoleErrors: []};
  assert.deepEqual(verdict(part, ok, 0), []);
  assert.deepEqual(verdict(part, null, 'time'), ['cut off at the time limit', 'suite_x did not run', 'replay_e2e did not run']);
  assert.deepEqual(verdict(part, {...ok, results: ok.results.slice(0, 1)}, 0), ['replay_e2e did not run']);
  assert.match(verdict(part, {...ok, results: [ok.results[1], {suite: 'suite_x', pass: false, failure: {msg: 'no'}}]}, 1)[0], /suite_x failed: no/);
  assert.match(verdict(part, {...ok, layout: ['a outside']}, 1)[0], /layout: a outside/);
  assert.match(verdict(part, ok, 1)[0], /ended with 1/);
});

test('a part whose display does not start says so', () => {
  const dir = mkdtempSync(join(tmpdir(), 'full-suites-'));
  try {
    writeFileSync(join(dir, 'index.html'), '');
    const script = fileURLToPath(new URL('./full-suites.mjs', import.meta.url));
    const run = spawnSync(process.execPath, [script, '--dist', dir, '--out', dir, '--display', '7', '--part', 'match'],
      {encoding: 'utf8', env: {...process.env, XVFB: 'false'}});
    assert.equal(run.status, 1);
    assert.match(run.stdout, /FAIL match: display :7 did not start\. No check in it ran\./);
    assert.match(run.stdout, /FAILED \(match\)/);
  } finally { rmSync(dir, {recursive: true, force: true}); }
});
