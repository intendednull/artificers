#!/usr/bin/env node
// Build a self-contained, offline replay and rune reference. From the repository root:
//   nix develop -c node scripts/spellcraft-guide.mjs
// Only the generated page and QA captures go into tests/out. Nothing ships in the game.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync as read, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { deflateSync } from 'node:zlib';
import { unpack } from './spellcraft-guide/decode.mjs';
import { checkGuide } from './spellcraft-guide/check.mjs';

const output = resolve('tests/out/spellcraft');
const source = path => read(path, 'utf8');
const asset = name => source(join('scripts/spellcraft-guide', name));
const cargo = args => execFileSync('cargo', args, {
  env: { ...process.env, ARTIFICERS_NO_AUDIO:'1', CARGO_BUILD_JOBS:process.env.CARGO_BUILD_JOBS || '2' },
  stdio: ['ignore','pipe','inherit'], encoding: 'utf8', maxBuffer: 4 << 20,
});
const frameBytes = 160 * 120 * 4;

// Store changed pixels only, as a distance from the last change and an
// XOR against the previous frame. The first frame starts on a blank canvas.
// 254 introduces a long distance and 255 an absolute position.
async function encode(file) {
  const raw = read(file);
  assert(raw.length > 0 && raw.length % frameBytes === 0, 'Incomplete practice capture');
  const encoded = Buffer.alloc(raw.length * 1.5 + 4);
  let last = -1, end = 0;
  for (let i = 0; i < raw.length; i += 4) {
    const change = raw.readUInt32LE(i) ^ (i < frameBytes ? 0 : raw.readUInt32LE(i - frameBytes));
    if (!change) continue;
    const pixel = i / 4;
    const gap = pixel - last;
    if (last < 0 || gap >= 65535) {
      encoded[end++] = 255;
      end = encoded.writeUInt32LE(pixel, end);
    } else if (gap >= 254) {
      encoded[end++] = 254;
      end = encoded.writeUInt16LE(gap, end);
    } else {
      encoded[end++] = gap;
    }
    end = encoded.writeUInt32LE(change >>> 0, end);
    last = pixel;
  }
  const data = deflateSync(encoded.subarray(0, end), {level: 7}).toString('base64');
  const clip = {data, count:raw.length/frameBytes};
  // Use the very same decoder the browser will receive.
  const decoded = await unpack(clip);
  assert(raw.equals(Buffer.from(decoded.buffer)), 'Replayed pixels differ from '+file);
  return clip;
}

function page(catalog, recordings) {
  // Reuse the tiny digit-pair strokes in the client. Fail on a missing
  // glyph instead of producing a silent gap in the reference.
  const glyphs = Object.fromEntries([...source('crates/client/src/ui_view/glyph.rs')
    .matchAll(/\("(\w+)", \w+, "([0-9 ]+)"\)/g)].map(m => [m[1],m[2]]));
  const ids = new Set([...catalog.grid.map(g=>g.emitter.raw), ...catalog.runes.map(r=>r.raw)]);
  for (const id of ids) assert(glyphs[id], 'Missing rune glyph '+id);
  catalog.glyphs = Object.fromEntries([...ids].map(id=>[id,glyphs[id]]));
  const font = name => read('content/fonts/'+name+'.ttf').toString('base64');
  const notices = ['content/fonts/Jacquard12-OFL.txt','content/fonts/PixelifySans-OFL.txt',
    'LICENSE-MIT','LICENSE-APACHE'].map(source).join('\n\n').replaceAll('&','&amp;').replaceAll('<','&lt;');
  const parts = {
    F1:font('Jacquard12-Regular'), F2:font('PixelifySans-Variable'),
    SIM:catalog.version, CARDS:catalog.cards.length, PAIRS:catalog.pairs.length,
    EMITTERS:catalog.grid.length, OPTIONS:catalog.runes.length,
    NOTICES:notices, CATALOG:JSON.stringify(catalog).replaceAll('<','\\u003c'),
    CAPTURES:JSON.stringify(recordings), CODE:unpack.toString()+'\n'+asset('view.js'),
  };
  return asset('template.html').replace(/__([A-Z0-9]+)__/g, (_,key) => {
    assert(Object.hasOwn(parts,key), 'Unknown page field '+key);
    return parts[key];
  });
}

assert(process.env.PLAYWRIGHT_BROWSERS_PATH, 'Run inside the full project flake');
mkdirSync(output,{recursive:true});
const scratch = mkdtempSync(join(output,'.frames-'));
try {
  console.log(execFileSync('rustc',['--version'],{encoding:'utf8'}).trim());
  const catalog = JSON.parse(cargo(['run','--locked','-q','-p','harness','--example','spellcraft_guide']));
  const [combinations,active,links] = catalog.counts;
  console.log(combinations+' recipes, '+active+' active, '+(combinations-active)+' Idle, '+links+' distinct lesson links');
  execFileSync('cargo',['test','--locked','-p','client','emitter_lessons_fire_two_distinct_casts_from_the_same_aim',
    '--','--test-threads=1'],{
    stdio:'inherit', env:{...process.env, SPELL_PAIR_FRAMES:scratch, ARTIFICERS_NO_AUDIO:'1',
      CARGO_BUILD_JOBS:process.env.CARGO_BUILD_JOBS || '2'},
  });
  let frames = 0;
  const recordings = [];
  for (const i of catalog.pairs.keys()) {
    const pair = [];
    for (const side of [0,1]) {
      const clip = await encode(join(scratch,'pair-'+i+'-'+side+'.rgba'));
      frames += clip.count;
      pair.push(clip);
    }
    assert.equal(pair[0].count, pair[1].count);
    recordings.push(pair);
  }
  console.log('Byte comparison passed for '+frames+' frames, '+frames*frameBytes+' RGBA bytes');
  const html = page(catalog, recordings);
  const candidate = join(scratch,'library.html');
  writeFileSync(candidate,html);
  await checkGuide(candidate, output);
  // Keep an existing known-good guide until both build and verification succeed.
  renameSync(candidate,join(output,'library.html'));
  console.log('Guide passed. Open tests/out/spellcraft/library.html ('+Buffer.byteLength(html)+' bytes)');
} finally {
  rmSync(scratch,{recursive:true,force:true});
}
