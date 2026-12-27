#!/usr/bin/env node
// The three steps of .github/workflows/simulations.yml. The request comes from the environment:
// EXAMPLE, ARGS, FROM, COUNT, JOBS, and RUNNER_NUMBER for `play`.
//   plan                 checks the request and prints the runners for the matrix
//   play PACK RESULTS    this runner's share, in four processes with one thread each
//   collect PACK RESULTS all.txt from every process's output, and a short summary in Markdown
import {spawn} from 'node:child_process';
import {chmodSync, createWriteStream, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const PROCESSES = 4;

export function request(env) {
  const whole = (name, least, most) => {
    const n = Number(env[name]);
    if (!/^\d+$/.test(env[name] ?? '') || n < least || n > most) throw new Error(`${name} must be a whole number from ${least} to ${most}`);
    return n;
  };
  if (!/^[a-z0-9_]+$/.test(env.EXAMPLE ?? '')) throw new Error('EXAMPLE must be the name of a harness example');
  const args = (env.ARGS ?? '').split(/\s+/).filter(Boolean);
  const has = (word) => args.some((a) => a.includes(word));
  if (!(has('{from}') && has('{count}')) && !(has('{part}') && has('{parts}'))) {
    throw new Error('ARGS must hold {from} and {count}, or {part} and {parts}; without them every process would play the same matches');
  }
  const r = {example: env.EXAMPLE, args, from: whole('FROM', 0, 1e12), count: whole('COUNT', 1, 1e9), jobs: whole('JOBS', 1, 16)};
  if (r.count < r.jobs * PROCESSES) throw new Error(`COUNT must be at least ${r.jobs * PROCESSES}, one seed for each process`);
  return r;
}

/** The arguments of every process. The shares follow each other without a gap and differ by one seed at most. */
export function shares({args, from, count, jobs}) {
  const parts = jobs * PROCESSES;
  const at = (part) => from + Math.floor((count * part) / parts);
  return Array.from({length: parts}, (_, part) => {
    const words = {from: at(part), count: at(part + 1) - at(part), part, parts, total: count};
    return args.map((a) => a.replace(/\{(from|count|parts?|total)\}/g, (_, w) => words[w]));
  });
}

async function play(pack, out) {
  const all = shares(request(process.env));
  const first = Number(process.env.RUNNER_NUMBER) * PROCESSES;
  const lib = resolve(pack, 'lib');
  const loader = join(lib, readdirSync(lib).find((f) => f.startsWith('ld-linux')));
  // An artifact forgets what was executable.
  chmodSync(loader, 0o755);
  mkdirSync(out, {recursive: true});
  const codes = await Promise.all(all.slice(first, first + PROCESSES).map((args, i) => new Promise((done) => {
    const name = String(first + i).padStart(2, '0');
    // For examples that also write files: a folder for each process.
    const json = resolve(out, `files-${name}`);
    mkdirSync(json);
    const to = createWriteStream(join(out, `${name}.txt`));
    const started = Date.now();
    const child = spawn(loader, ['--library-path', lib, resolve(pack, 'example'), ...args],
      {env: {...process.env, JSON: json, JOBS: '1', CI_JOBS: '1'}, stdio: ['ignore', 'pipe', 'pipe']});
    child.stdout.pipe(to, {end: false});
    child.stderr.pipe(to, {end: false});
    child.on('error', (e) => to.write(`${e.message}\n`));
    child.on('close', (code, signal) => {
      const seconds = Math.round((Date.now() - started) / 1000);
      writeFileSync(join(out, `${name}.json`), JSON.stringify({args, code: code ?? signal, seconds}));
      console.log(`process ${name} (${args.join(' ')}): exit ${code ?? signal} after ${seconds} s`);
      to.end(() => done(code ?? 1));
    });
  })));
  if (codes.some((c) => c !== 0)) process.exitCode = 1;
}

export function collect(pack, out, r) {
  const all = shares(r);
  const commit = readFileSync(join(pack, 'commit.txt'), 'utf8').trim();
  let text = `${r.example}, commit ${commit}\n`;
  let seconds = 0;
  const wrong = [];
  all.forEach((args, i) => {
    const name = String(i).padStart(2, '0');
    const file = join(out, `${name}.json`);
    const end = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {code: 'missing', seconds: 0};
    seconds += end.seconds;
    if (end.code !== 0) wrong.push(`${name} (${args.join(' ')}): ${end.code}`);
    const printed = join(out, `${name}.txt`);
    text += `\n== ${name}: ${args.join(' ')} (exit ${end.code}, ${end.seconds} s)\n`;
    if (existsSync(printed)) text += readFileSync(printed, 'utf8');
  });
  writeFileSync(join(out, 'all.txt'), text);
  const hours = seconds / 3600;
  return [`**${r.example}** \`${r.args.join(' ')}\`, seeds ${r.from} to ${r.from + r.count - 1}, commit \`${commit.slice(0, 8)}\``, '',
    `${all.length - wrong.length} of ${all.length} processes ended well. ${hours.toFixed(2)} core hours, ${Math.round(r.count / Math.max(hours, 1e-9))} seeds per core hour.`,
    ...(wrong.length ? ['', 'Not well:', ...wrong.map((w) => `- ${w}`)] : []), ''].join('\n');
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [what, pack, out] = process.argv.slice(2);
  try {
    if (what === 'plan') console.log(`runners=${JSON.stringify([...Array(request(process.env).jobs).keys()])}`);
    else if (what === 'play') await play(pack, out);
    else if (what === 'collect') console.log(collect(pack, out, request(process.env)));
    else throw new Error('plan | play PACK RESULTS | collect PACK RESULTS');
  } catch (e) {
    console.error(e.message);
    process.exitCode = 2;
  }
}
