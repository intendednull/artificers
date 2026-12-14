// This run owns an empty Chromium profile and a loopback origin. Drive the
// actual browser, including a real reload, file dialog and second document.
import { mkdir, mkdtemp, readFile, readdir, unlink, rmdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

export async function checkProfile({ send, evaluate, ui, synced, runStep, checkLayout, sleep,
                                     mobile, pageUrl, W, H, shotDir, current, switchTo }) {
  if (new URL(pageUrl).hostname !== '127.0.0.1') throw Error('This test requires its local server');
  const home = current();
  const folder = await mkdtemp(join(tmpdir(), 'workshop-'));
  const state = 'readout.profile.summary';
  const help = 'readout.profile.help';
  const name = 'input.profile.display_name';
  const assert = (ok, why) => { if (!ok) throw Error(why); };
  let second, phase = 'starting';
  const picture = async label => {
    if (!shotDir) return;
    await mkdir(shotDir, { recursive:true });
    const { data } = await send('Page.captureScreenshot', {format:'png'});
    await writeFile(join(shotDir, 'profile-' + label + '.png'), Buffer.from(data, 'base64'));
  };
  const nodes = async () => {
    await synced();
    const snapshot = await ui('snapshot');
    checkLayout(snapshot);
    return snapshot.nodes;
  };
  const click = async id => {
    await runStep({do:'click', id});
    return nodes();
  };
  const type = async (id,text) => {
    await runStep({do:'type',id,text});
    assert((await nodes())[id]?.value === text, 'Could not enter ' + id);
  };
  const waitFor = async (predicate,why) => {
    for (let i=0; i<100; i++) {
      await ui('cmd', {advance:80});
      const s = (await ui('snapshot')).nodes;
      if (predicate(s)) return nodes();
      await sleep(50);
    }
    const s = (await ui('snapshot')).nodes;
    throw Error(why + ' (' + s[state]?.label + ', ' + s[help]?.label + ')');
  };
  const ready = async () => {
    const start = Date.now();
    while (!await evaluate('!!window.__runebreak_ui && !window.__previousProfilePage').catch(() => false)) {
      if (Date.now()-start > 60000) throw Error('Could not load another document');
      await sleep(100);
    }
    await ui('cmd',{manual_clock:true});
    await synced();
    await send('Page.setInterceptFileChooserDialog', {enabled:true});
  };
  const reload = async () => {
    await evaluate('window.__previousProfilePage = true');
    await send('Page.reload', {ignoreCache:true});
    await ready();
    await picture('reload');
  };
  const open = async () => {
    await click('btn.title.settings');
    return click('tab.settings.profile');
  };
  const close = () => click('btn.settings.close');
  const change = async value => {
    await type(name,value);
    await click('btn.profile.save_name');
  };
  const book = async text => {
    await click('btn.title.spellcraft');
    await click('tab.craft.custom.0');
    await type('input.craft.book_name',text);
    await click('btn.craft.save_back');
  };
  const choose = async path => {
    await click('btn.profile.import');
    const {result} = await send('Runtime.evaluate',{expression:'document.querySelector("input[type=file]:not([accept])")'});
    assert(result.objectId,'File chooser missing');
    await send('DOM.setFileInputFiles',{objectId:result.objectId,files:[path]});
    await send('Runtime.releaseObject',{objectId:result.objectId});
  };
  const saved = () => waitFor(s => /Saved in this|Tabs merged/.test(s[state]?.label),'No persisted revision');
  try {
    await ready();
    await send('Browser.setDownloadBehavior',{behavior:'allow', downloadPath:folder},null);
    phase = 'first creation';
    await book('Ember');
    await open();
    await change('Aster');
    const first = await saved();
    assert(first[state].value.includes('1 book'), 'Missing first spellbook');
    await picture('home');
    await click('btn.profile.export');
    let file;
    for (let i=0; i<60 && !file; i++) {
      file=(await readdir(folder)).find(f => f.startsWith('Workshop-') && !f.endsWith('.crdownload'));
      if (!file) await sleep(100);
    }
    assert(file, 'No backup was downloaded');
    const path = join(folder, file);
    const data = await readFile(path);
    assert(data.subarray(0,4).toString()==='RBPF', 'Missing profile header');
    phase = 'full page reload';
    console.log('profile • downloaded a local RBPF file');
    await reload();
    const restored = await open();
    assert(restored[name].value==='Aster' && restored[state].value.includes('1 book'), 'Saved name or creation lost on reload');
    await close();
    // Let both tabs see the same original. A second edit of the very same
    // item must create a copy, including after the next reload.
    phase = 'two tabs';
    console.log('profile • full reload preserved the initial name and creation');
    const other = await send('Target.createTarget', {url:'about:blank'},null);
    second = other.targetId;
    const r = await send('Target.attachToTarget',{targetId:second,flatten:true},null);
    switchTo(r.sessionId);
    await send('Page.enable');
    await send('Runtime.enable');
    await send('Emulation.setDeviceMetricsOverride',{width:W,height:H,deviceScaleFactor:1,mobile});
    if (mobile) await send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:5});
    await send('Page.navigate',{url:pageUrl});
    await ready();
    assert((await open())[name].value==='Aster','Second tab did not see existing name');
    await close();
    await book('Ocean');
    await open();
    await saved();
    switchTo(home);
    await send('Target.closeTarget',{targetId:second},null);
    second=null;
    await send('Page.bringToFront');
    await book('Storm');
    await open();
    await waitFor(s=>s[state]?.label.includes('Tabs merged'), 'Concurrent edit was not merged');
    await reload();
    assert((await open())[state].value.includes('2 books'), 'Conflict copy missing');
    await close();
    await click('btn.title.spellcraft');
    const books = [];
    for (const n of [0,1]) books.push((await click('tab.craft.custom.'+n))['input.craft.book_name'].value);
    assert(books.sort().join() === 'Ocean,Storm', 'Conflict changed a recipe name');
    await click('btn.craft.save_back');
    phase = 'open backup';
    console.log('profile • both concurrent edits are distinct, usable recipes');
    await open();
    const corrupt = join(folder,'corrupt.bin');
    data[data.length-1] ^= 1;
    await writeFile(corrupt,data);
    await choose(corrupt);
    const bad = await waitFor(s=>s[help]?.label.includes('checksum'),'Missing corrupt-backup feedback');
    assert(!bad['btn.profile.merge'] && bad[state].value.includes('2 books'),'Corrupt input changed the profile');
    await writeFile(corrupt,Buffer.alloc(4 * 1024 * 1024 + 1));
    await choose(corrupt);
    await waitFor(s=>s[help]?.label.includes('4 MiB'),'Picker missed the file size cap');
    const pick = async () => {
      await choose(path);
      return waitFor(s=>s['btn.profile.merge'],'No preview');
    };
    const firstTap = (await pick())['btn.profile.replace'].bounds;
    await picture('preview');
    const confirmation = await click('btn.profile.replace');
    const lastTap = confirmation['btn.profile.confirm_replace'].bounds;
    assert(lastTap.x >= firstTap.x + firstTap.w + 44, 'Double tap could replace all creations');
    await picture('confirm');
    const cancelled=await click('btn.profile.cancel');
    assert(cancelled[state].value.includes('2 books'),'Cancel changed the profile');
    await pick();
    const combined=await click('btn.profile.merge');
    assert(combined[state].value.includes('3 books'),'Merge did not preserve both views');
    await pick();
    await click('btn.profile.replace');
    await click('btn.profile.confirm_replace');
    assert((await saved())[state].value.includes('1 book'),'Replace did not restore original backup');
    await reload();
    await click('btn.title.spellcraft');
    assert((await click('tab.craft.custom.0'))['input.craft.book_name'].value==='Ember','Original book was not restored');
    assert((await click('tab.craft.custom.1'))['input.craft.book_name'].value==='Codex 2','Deleted slot leaked into restored backup');
    phase = 'storage denied';
    console.log('profile • limits, checksum, cancel, merge and replace passed');
    const deny = await send('Page.addScriptToEvaluateOnNewDocument', {
      source: 'Object.defineProperty(window,"indexedDB",{get(){throw new Error("Browser storage disabled for test")}})',
    });
    await reload();
    const fallback=await open();
    assert(fallback[state].label.includes('Session only'),'Missing storage-denied warning');
    await picture('temporary');
    await change('Temp');
    await close();
    await book('Temporary');
    const warning = await waitFor(s=>s['toast.profile.notice'], 'No save warning outside Settings');
    assert(JSON.stringify(warning['toast.profile.notice']).includes('Settings / Profile'), 'Missing readable backup path');
    await picture('session-notice');
    await sleep(650);
    await send('Page.removeScriptToEvaluateOnNewDocument',{identifier:deny.identifier});
    await reload();
    const finalState = await open();
    assert(finalState[name].value==='Aster' && finalState[state].value.includes('1 book'),'Read failure overwrote the good copy');
  } catch (error) {
    throw Error(phase + ' • ' + error.message);
  } finally {
    switchTo(home);
    if (second) await send('Target.closeTarget',{targetId:second},null).catch(() => {});
    await send('Browser.setDownloadBehavior',{behavior:'default'},null);
    for (const file of await readdir(folder)) await unlink(join(folder,file));
    await rmdir(folder);
  }
}
