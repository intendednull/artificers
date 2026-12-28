// A replay file on film: `ui-walk.mjs --replay-strip FILE.artreplay --shots DIR`, with
// `--strip-from TICK`, `--strip-to TICK` and `--strip-every TICKS` (default 6) to choose the part.
// Opens the file in the game's own viewer and saves one picture per step, for a film or a strip.
import assert from 'node:assert/strict';
import {mkdir, writeFile, readFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';

export async function filmReplay({file, from = 0, to = Infinity, every = 6, ui, send, runStep, synced, sleep, shotDir, log}) {
  const click = (id) => runStep({do: 'click', id});
  const advance = (ticks) => ui('cmd', {advance: Math.round(ticks * 1000 / 60)});
  const wait = async (ready, why) => {
    for (let n = 0; n < 200; n++) {
      await advance(3);
      const s = await ui('snapshot');
      if (ready(s)) return s;
      await sleep(20);
    }
    throw Error(why);
  };
  const status = async () => (await ui('snapshot')).nodes['readout.replay.status']?.value;
  await send('Page.setInterceptFileChooserDialog', {enabled: true});
  await ui('cmd', {manual_clock: true});
  await synced();
  await click('station.hub.simulator');
  await click('btn.title.replay_import');
  await click('btn.import.replay_file');
  const {result} = await send('Runtime.evaluate', {expression: 'document.querySelector(\'input[type=file][accept=".artreplay"]\')'});
  assert(result.objectId, 'the replay picker did not open');
  await send('DOM.setFileInputFiles', {objectId: result.objectId, files: [resolve(file)]});
  await wait((s) => s.active_screen === 'screen.replay', 'the replay did not open');
  // "0:03 / 0:25" style text; the slider takes steps of 10%.
  log(`opened: ${await status()}`);
  const total = Number(process.env.STRIP_TOTAL ?? 0);
  let tick = 0;
  if (from > 0) {
    assert(total > 0, 'set STRIP_TOTAL to the length of the replay in ticks');
    const pct = 10 * Math.floor(10 * from / total);
    await click('btn.replay.play_pause');
    await runStep({do: 'select', id: 'slider.replay.timeline', option: `${pct}%`});
    await synced();
    await click('btn.replay.play_pause');
    tick = Math.round(total * pct / 100);
    log(`at ${pct}%: ${await status()}`);
    // Playback can fall behind the clock it is given, so go by what the viewer says (whole seconds).
    const shown = async () => { const [m, sec] = (await status()).split(' ')[0].split(':').map(Number); return (m * 60 + sec) * 60; };
    for (let k = 0; k < 2000 && await shown() < from - 60; k++) await advance(6);
    tick = await shown();
    log(`from ${await status()}`);
  }
  // Leave the buttons, so that no tooltip covers the picture.
  await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 640, y: 5});
  await synced();
  await mkdir(shotDir, {recursive: true});
  const rows=(await readFile(file.replace('.artreplay','.txt'),'utf8')).split('\n');
  const events=rows.filter(r=>r.startsWith('cue ')).map(row=>row.split(' ').slice(1).map(Number));
  if(!events.length) throw Error('Missing support loss');
  const span = file.includes('baths') ? 204 : 232;
  const windows=[];
  for (const [at] of events) {
    if (!windows.length || at>windows.at(-1)[1]) windows.push([Math.max(0,at-82),at+span]);
  }
  const cues=[];
  let n = 0, over = 0;
  let last=-100;
  const width=file.includes('bell')?768:file.includes('baths')?512:1024;
  to=windows.at(-1)[1];

  for (; tick <= to && n < 900; tick += every, n++) {
    const window=windows.find(([a,b])=>tick>=a && tick<=b);
    if (!window) {
      const next=windows.find(([a])=>a>tick);
      if(!next)break;
      const jump=Math.min(6,Math.ceil((next[0]-tick)/every)*every);
      await advance(jump);
      tick+=jump-every;
      n--;
      continue;
    }
    for(const [at,x,bell] of events) {
      if(at<tick||at>=tick+every||at-last<5) continue;
      const pan=(x/width-0.5)*1.15;
      last=at;
      cues.push([n/30,'support_creak',pan,1.2]);
      if(bell)cues.push([n/30,'foundry_bell',pan,0.95]);
    }
    await synced();
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await writeFile(join(shotDir, `f-${String(n).padStart(4, '0')}.png`), Buffer.from(data, 'base64'));
    // Half a second more once it is over, and never stop before that.
    if (/Finished|Verified|Different/.test(await status() ?? '') && ++over > 30 / every) break;
    await advance(every);
  }
  log(`${n} pictures, ends at ${await status()}`);
  assert(n > 0, 'nothing filmed');
  log('Cues '+JSON.stringify(cues));
  const sound=await send('Runtime.evaluate',{expression:'window.__filmEffects('+JSON.stringify(cues)+','+n/30+')',awaitPromise:true,returnByValue:true});
  if(sound.exceptionDetails)throw Error(sound.exceptionDetails.exception?.description);
  await writeFile(join(shotDir,'sfx.pcm'),Buffer.from(sound.result.value,'base64'));
  return n;
}
