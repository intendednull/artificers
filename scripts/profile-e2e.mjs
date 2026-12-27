// This run owns an empty Chromium profile and a loopback origin. Drive the
// actual browser, including a real reload, file dialog and second document.
import { mkdir, mkdtemp, readFile, readdir, unlink, rmdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { acceptWelcome, assertNoWelcome } from './welcome-e2e.mjs';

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
  const ready = async (temporary = false) => {
    const start = Date.now();
    while (!await evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading") && !window.__previousProfilePage').catch(() => false)) {
      if (Date.now()-start > 60000) throw Error('Could not load another document');
      await sleep(100);
    }
    const page = {send, evaluate, mobile, sid:current()};
    if (temporary) await acceptWelcome({...page, name:'Temporary'});
    else await assertNoWelcome(page);
    await ui('cmd',{manual_clock:true});
    await synced();
    await send('Page.setInterceptFileChooserDialog', {enabled:true});
  };
  const reload = async (temporary = false) => {
    await evaluate('window.__previousProfilePage = true');
    await send('Page.reload', {ignoreCache:true});
    await ready(temporary);
    await picture('reload');
  };
  const open = async () => {
    const id = 'badge.title.profile_preview';
    const preview = (await nodes())[id];
    assert(preview?.enabled === false && preview.value, 'Lab profile should be read-only');
    await click('station.hub.simulator');
    const options = await click('btn.hub.menu');
    assert(options[id]?.enabled && options[id].label === 'Profile', 'Options lost the profile shortcut');
    const profile = await click(id);
    assert(profile['tab.settings.profile']?.selected, 'Profile shortcut opened the wrong settings tab');
    assert(profile[name]?.value && (preview.selected || profile[name].value === preview.label), 'Name changed through Lab options');
    return profile;
  };
  const close = () => click('btn.settings.close');
  const change = async value => {
    await type(name,value);
    await click('btn.profile.save_name');
  };
  const book = async text => {
    await click('station.hub.crafting');
    // The player's first own book comes after the five ready-made ones.
    await click((await nodes())['tab.craft.book.5'] ? 'tab.craft.book.5' : 'btn.craft.add_book');
    await type('input.craft.book_name',text);
    await click('tab.craft.spell.0');
    await type('input.craft.spell_name',text+' Tide');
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
    assert(data.subarray(0,4).toString()==='ARPF', 'Missing profile header');
    phase = 'full page reload';
    console.log('profile • downloaded a local ARPF file');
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
    await click('station.hub.crafting');
    const books = [];
    for (const n of [5,6]) {
      const active=await click('tab.craft.book.'+n);
      const title = active['input.craft.book_name'].value;
      assert(active['input.craft.spell_name'].value === title+' Tide', 'Merge detached a title from its book');
      books.push(title);
    }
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
    await click('station.hub.crafting');
    const restoredBook = await click('tab.craft.book.5');
    assert(restoredBook['input.craft.book_name'].value==='Ember','Original book was not restored');
    assert(restoredBook['input.craft.spell_name'].value==='Ember Tide','Backup dropped a custom title');
    assert(!restoredBook['tab.craft.book.6'],'A replaced book leaked into the restored backup');
    phase = 'storage denied';
    console.log('profile • limits, checksum, cancel, merge and replace passed');
    const deny = await send('Page.addScriptToEvaluateOnNewDocument', {
      source: 'Object.defineProperty(window,"indexedDB",{get(){throw new Error("Browser storage disabled for test")}})',
    });
    await reload(true);
    const badge='badge.title.profile_preview';
    const entry=(await nodes())[badge];
    assert(entry?.value?.includes('Session only') && entry.value.includes('Settings / Profile'), 'No early session-only warning on the title');
    await picture('temporary-title');
    const map=await click('station.hub.worlds');
    assert(map['toast.profile.notice']?.label?.includes('Settings / Profile'),'No warning before the first map edit');
    if(mobile) assert(map['panel.mobile.editor_gate']?.value?.includes('Session only'), 'Map intro implied permanent storage');
    await picture('temporary-map');
    await click('btn.canvas.exit');
    const outfit=await click('station.hub.customize');
    assert(outfit['toast.profile.notice']?.label?.includes('Settings / Profile'),'No warning on entering Wardrobe');
    if(mobile) assert(outfit['panel.mobile.editor_gate']?.value?.includes('replays'), 'Session notice hid artwork disclosure');
    await picture('temporary-outfit');
    await click(mobile?'btn.wardrobe.save_back':'btn.wardrobe.cancel');
    const forge=await click('station.hub.crafting');
    assert(forge['toast.profile.notice']?.label?.includes('Settings / Profile'),'No warning before editing spells');
    await picture('temporary-forge');
    await click('btn.craft.cancel');
    const fallback=await open();
    assert(fallback[state].label.includes('Session only'),'Missing storage-denied warning');
    assert(fallback[name].value === 'Temporary', 'Temporary name did not survive navigation');
    assert(!fallback['btn.profile.recovery'], 'Denied storage cannot offer a fresh start');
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
    assert(!(await nodes())[badge].value.includes('Session only'), 'Title warning survived restored storage');
    const finalState = await open();
    assert(finalState[name].value==='Aster' && finalState[state].value.includes('1 book'),'Read failure overwrote the good copy');

    phase = 'unreadable save recovery';
    // Only this process's isolated loopback origin ever receives these data.
    // Simulate corruption without changing the revision, including a second
    // write between the two confirmation clicks.
    const record = (bytes, write) => evaluate(`(async () => {
      if (location.origin !== ${JSON.stringify(new URL(pageUrl).origin)}) throw Error('unexpected origin');
      const expected = new Uint8Array(${JSON.stringify(Array.from(bytes))});
      return new Promise((resolve,reject) => {
        const open=indexedDB.open('artificers',1);
        open.onerror=()=>reject(Error('test store inaccessible'));
        open.onsuccess=()=>{
          const db=open.result;
          const tx=db.transaction('kv', ${write?'"readwrite"':'"readonly"'});
          const store=tx.objectStore('kv');
          if (${write}) store.put(expected,'profile.v1');
          const get=store.get('profile.v1');
          tx.onabort=()=>{db.close();reject(Error('fixture transaction failed'));};
          tx.oncomplete=()=>{
            db.close();
            const stored=get.result;
            resolve(stored.length===expected.length && stored.every((v,i)=>v===expected[i]));
          };
        };
      });
    })()`);
    const future=Buffer.from(data);
    // The format check precedes the checksum and body parser. Do not ask a
    // stale build to understand the future payload just to protect it.
    future.writeUInt16LE(65534,4);
    assert(await record(future,true),'Could not prepare a newer header');
    await reload(true);
    assert((await nodes())[badge]?.value?.includes('Reload to update'), 'Title does not distinguish a protected save from refused storage');
    const protectedSave=await open();
    assert(protectedSave[state].label.includes('Reload to update'), 'Newer record lacks an update prompt');
    const readOnly=await click('btn.profile.recovery');
    assert(!readOnly['btn.profile.start_fresh'] && readOnly['btn.profile.download_original']?.enabled &&
      readOnly[state].value.includes('still here'), 'A stale tab must only offer the raw download');
    await picture('protected');
    await click('btn.profile.cancel');
    await change('Too old');
    await sleep(650);
    assert(await record(future,false),'A stale tab overwrote the newer record');
    console.log('profile • newer version protected without losing raw download');
    assert(await record(data,true),'Could not prepare damaged record');
    await reload(true);
    const unreadable=await open();
    assert(unreadable[state].label.includes('unreadable'), 'Missing original save warning');
    await click('btn.profile.recovery');
    await click('btn.profile.download_original');
    let original;
    for(let i=0;i<60&&!original;i++){
      original=(await readdir(folder)).find(f=>f.startsWith('Workshop-original-') && f.endsWith('.bin'));
      if(!original)await sleep(100);
    }
    assert(original && data.equals(await readFile(join(folder,original))),'Raw recovery bytes changed');
    await picture('damaged');
    const repair = async () => {
      const start=(await nodes())['btn.profile.start_fresh'].bounds;
      const confirm=(await click('btn.profile.start_fresh'))['btn.profile.confirm_fresh'].bounds;
      assert(confirm.x >= start.x + start.w + 44, 'Double-tap could replace an unreadable save');
    };
    await repair();
    await picture('fresh');
    await click('btn.profile.cancel');
    assert(await record(data,false),'Cancel changed the damaged record');
    await click('btn.profile.recovery');
    await repair();
    const updated=Buffer.from(data);
    updated[updated.length-1]^=2;
    assert(await record(updated,true),'Could not simulate a second tab');
    await click('btn.profile.confirm_fresh');
    await waitFor(s=>s[state]?.label.includes('reload before retrying'),'Recovery raced a changed record');
    assert(await record(updated,false),'Another tab’s update was lost during recovery');
    await reload(true);
    await open();
    await change('Clover');
    await click('btn.profile.recovery');
    await repair();
    await click('btn.profile.confirm_fresh');
    await saved();
    await reload();
    const fresh=await open();
    assert(fresh[name].value==='Clover' && !fresh['btn.profile.recovery'], 'New session did not persist');
    console.log('profile • byte-exact recovery, guarded reset and changed-record refusal passed');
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
