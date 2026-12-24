#!/usr/bin/env node
// Composed music plays in pieces (crates/client/src/audio.js, "music in pieces") and must sound as the
// whole file does. In a real, muted browser, with the shipped code and every Opus file of the manifest:
//
//   Xvfb :90 & DISPLAY=:90 nix develop -c node scripts/music-walk.mjs [--browser firefox] [--rate 44100]
//
// 1. Rendered offline past the end of the loop, each file is compared sample by sample with itself
//    unpacked at once. All layers of a track must end on the same sample, the manifest's end.
// 2. Played live (Chromium; Firefox needs a sound device): the page freezes for 5 s, the sound is
//    suspended and resumed, and nothing is heard of it. A freeze longer than the reserve is a gap, and
//    the music then goes on where it would have been.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('..', import.meta.url));
const args = process.argv.slice(2);
const opt = (name, other) => { const i = args.indexOf(`--${name}`); return i < 0 ? other : args[i + 1]; };
const browser = opt('browser', 'chromium');
const rate = Number(opt('rate', 48000));

// Runs in the page.
async function walk(rate, live) {
  const { readOpus, wrapOpus, Pieces, PieceSource } = await import('/audio.js');
  const say = (text) => fetch('/say', { method: 'POST', body: text });
  const check = (ok, why) => { if (!ok) throw Error(why); };
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const fetched = async (name) => (await fetch(`/music/${name}`)).arrayBuffer();
  const { slots } = await (await fetch('/music/manifest.json')).json();
  const tracks = [...new Map(Object.values(slots).flat().map((t) => [t.clip_id, t])).values()];
  const off = new OfflineAudioContext(2, 1, rate);
  // Without the end that is written in the file: Chromium stops 312 samples before that one.
  const atOnce = (opus) => off.decodeAudioData(wrapOpus(opus, 0, opus.packets.length));

  const render = async (opus, truth, track, wrong = 0) => {
    const seconds = Math.min(track.duration_s ?? Infinity, opus.length / 48000);
    const length = track.loop ? Math.round(seconds * rate) : Math.floor(opus.length * rate / 48000);
    const zero = Math.round(0.05 * rate) + 37 * 128;
    const total = zero + length + 9 * rate;
    const ctx = new OfflineAudioContext(2, total, rate);
    const source = new PieceSource(new Pieces(opus, ctx, (ab) => ctx.decodeAudioData(ab)), total / rate + 1);
    source.loop = !!track.loop;
    source.loopEnd = seconds + wrong / rate;
    source.connect(ctx.destination);
    await source.start(zero / rate);
    const out = await ctx.startRendering();
    let worst = 0;
    for (const ch of [0, 1]) {
      const [heard, whole] = [out.getChannelData(ch), truth.getChannelData(ch)];
      for (let i = 0; i < total; i++) {
        const j = i - zero;
        const want = j < 0 || (!track.loop && j >= length) ? 0 : whole[j % length];
        const e = Math.abs(heard[i] - want);
        if (!(e <= worst)) worst = e;
      }
    }
    return { worst, length };
  };

  let files = 0;
  for (const track of tracks) {
    const ends = new Set();
    for (const name of track.layers ? track.layers.map((l) => l.audio) : [track.audio]) {
      const opus = readOpus(await fetched(name));
      if (!opus) { check(!name.endsWith('.opus'), `${name} can't be cut`); continue; }
      const truth = await atOnce(opus);
      const { worst, length } = await render(opus, truth, track);
      ends.add(length);
      files++;
      await say(`  ${name.slice(0, 48)}: ${length} samples${track.loop ? ' a round' : ''}, largest difference ${worst.toExponential(1)}`);
      check(worst < 2e-7, `${name} does not sound like the whole file`);
      if (track.loop) check(length === Math.round(track.duration_s * rate), `${name} ends before the manifest's end`);
      if (files === 1) {
        const { worst: caught } = await render(opus, truth, track, -1);
        check(caught > 1e-4, 'a loop that is one sample short was not noticed');
      }
    }
    check(ends.size <= 1, `the layers of ${track.clip_id} end apart: ${[...ends]}`);
  }
  check(files >= 15, `only ${files} files were compared`);
  if (!live) return;

  // Live, with a short loop, and everything that leaves the source recorded on the audio thread.
  const ctx = new AudioContext();
  await ctx.resume();
  const hz = ctx.sampleRate;
  await ctx.audioWorklet.addModule(URL.createObjectURL(new Blob([`registerProcessor('tap', class extends AudioWorkletProcessor {
    constructor() { super(); this.kept = new Float32Array(128 * 256); this.n = 0; }
    process([[left]]) {
      if (!this.n) this.from = currentFrame;
      if (left) this.kept.set(left, this.n); else this.kept.fill(0, this.n, this.n + 128);
      this.n += 128;
      if (this.n === this.kept.length) { this.port.postMessage([this.from, this.kept.slice()]); this.n = 0; }
      return true;
    } })`], { type: 'text/javascript' })));
  const tap = new AudioWorkletNode(ctx, 'tap', { channelCount: 1, channelCountMode: 'explicit' });
  const heard = [];
  tap.port.onmessage = (e) => heard.push(e.data);
  const left = ctx.createChannelSplitter(2);
  left.connect(tap, 0);
  tap.connect(ctx.destination);
  const opus = readOpus(await fetched(tracks.find((t) => t.layers).layers[0].audio));
  const whole = (await ctx.decodeAudioData(wrapOpus(opus, 0, opus.packets.length))).getChannelData(0);
  const source = new PieceSource(new Pieces(opus, ctx, (ab) => ctx.decodeAudioData(ab)));
  source.pieces.first = await source.pieces.unpack(0, source.pieces.size);
  source.loop = true;
  source.loopEnd = 13.7;
  source.connect(left);
  source.start(ctx.currentTime + 0.05);
  const freeze = (s) => { const end = performance.now() + s * 1000; while (performance.now() < end); };
  await sleep(3000);
  freeze(5);
  const reserve = source.reserve() / hz;
  check(reserve > 5, `only ${reserve.toFixed(1)} s were left after a freeze of 5 s`);
  await sleep(1500);
  await ctx.suspend();
  await sleep(1000);
  await ctx.resume();
  await sleep(2000);
  const [from, held] = [ctx.currentTime, source.reserve() / hz];
  freeze(held + 2);
  const woke = ctx.currentTime;
  await sleep(4000);
  const until = ctx.currentTime;
  source.stop(until + 0.5);
  await sleep(1500);
  const round = Math.round(13.7 * hz);
  const compare = (each) => {
    for (const [at, samples] of heard) {
      samples.forEach((x, i) => {
        const t = at + i;
        if (t >= source.zero && t < until * hz) each(t, Math.abs(x - whole[(t - source.zero) % round]));
      });
    }
  };
  let [first, last, worst] = [Infinity, 0, 0];
  compare((t, e) => { if (e > 1e-5) { first = Math.min(first, t); last = Math.max(last, t); } });
  compare((t, e) => { if (t < first || t > last) worst = Math.max(worst, e); });
  await say(`  live: ${reserve.toFixed(1)} s in reserve after a freeze of 5 s; the ${(held + 2).toFixed(1)} s freeze from ${from.toFixed(1)} s ` +
    `was silent from ${(first / hz).toFixed(1)} to ${(last / hz).toFixed(1)} s, then in step again; otherwise the largest difference is ${worst.toExponential(1)}`);
  check(first / hz > from + held - 0.1, 'something was heard before the reserve was used up');
  check(last / hz < woke + 0.5, 'the music did not come back in step');
  check(worst < 2e-7, 'what was heard is not the file');
  check(source.dead && !source.nodes.size, 'a stopped layer goes on');
}

let done;
const result = new Promise((r) => { done = r; });
const page = `<!doctype html><script type="module">(${walk})(${rate}, ${browser === 'chromium'})
  .then(() => 'pass', (e) => String(e)).then((r) => fetch('/done', { method: 'POST', body: r }));</script>`;
const server = createServer(async (req, res) => {
  const { pathname } = new URL(req.url, 'http://x');
  if (req.method === 'POST') {
    const parts = [];
    for await (const p of req) parts.push(p);
    res.end();
    const text = Buffer.concat(parts).toString();
    if (pathname === '/done') done(text); else console.log(text);
    return;
  }
  const file = pathname === '/audio.js' ? 'crates/client/src/audio.js' : /^\/music\/[\w.-]+$/.test(pathname) ? `web${pathname}` : null;
  const body = file && await readFile(join(repo, file)).catch(() => null);
  res.writeHead(body || pathname === '/' ? 200 : 404, { 'content-type': pathname === '/' ? 'text/html' : pathname.endsWith('.js') ? 'text/javascript' : 'application/octet-stream' });
  res.end(pathname === '/' ? page : body);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${server.address().port}/`;

const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
if (!browsers || !process.env.DISPLAY) throw Error('run inside nix develop, on a virtual display');
const home = join(browsers, (await readdir(browsers)).find((d) => d.startsWith(`${browser}-`)));
const profile = await mkdtemp(join(tmpdir(), 'music-walk-'));
let command = join(home, 'chrome-linux64', 'chrome');
let options = ['--mute-audio', '--autoplay-policy=no-user-gesture-required', '--no-first-run', '--no-default-browser-check',
  '--ozone-platform=x11', `--user-data-dir=${profile}`, url];
if (browser === 'firefox') {
  command = [join(home, 'firefox', 'firefox'), join(home, 'firefox')].find((f) => existsSync(f));
  options = ['--no-remote', '--profile', profile, url];
  await writeFile(join(profile, 'user.js'), 'user_pref("media.volume_scale", "0.0");\nuser_pref("browser.shell.checkDefaultBrowser", false);\n' +
    'user_pref("datareporting.policy.dataSubmissionEnabled", false);\n');
}
const proc = spawn(command, options, { stdio: 'ignore', detached: true });
proc.on('exit', () => done('the browser stopped'));
const late = setTimeout(() => done('no answer within 4 minutes'), 240_000);
const verdict = await result;
clearTimeout(late);
try { process.kill(-proc.pid, 'SIGKILL'); } catch {}
await new Promise((r) => setTimeout(r, 300));
await rm(profile, { recursive: true, force: true }).catch(() => {});
console.log(`music (${browser}, ${rate} Hz): ${verdict}`);
process.exit(verdict === 'pass' ? 0 : 1);
