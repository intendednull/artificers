// Check the local candidate in a fresh, muted, offline Chromium profile.
// Never click a public game link or send any data from the reference.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { once } from 'node:events';
import { setTimeout as pause } from 'node:timers/promises';

async function connect(browser) {
  const address = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('Chromium startup timed out')), 30_000);
    const fail = () => {
      clearTimeout(timer);
      reject(Error('Could not start Chromium'));
    };
    browser.once('error',fail);
    browser.once('exit',fail);
    browser.stderr.on('data', bytes => {
      const url = bytes.toString().match(/DevTools listening on (ws:\/\/\S+)/);
      if (url) {
        clearTimeout(timer);
        resolve(url[1]);
      }
    });
  });
  const socket = new WebSocket(address);
  await once(socket, 'open');
  return socket;
}

async function runChecks(socket, page, output) {
  let sequence = 0, sessionId;
  const pending = new Map();
  let errors = 0;
  socket.addEventListener('message', ({data}) => {
    const event = JSON.parse(data);
    if (event.method === 'Runtime.exceptionThrown') errors++;
    pending.get(event.id)?.(event);
  });
  const send = (method, params={}) => new Promise((resolve,reject) => {
    const id = ++sequence;
    const timer = setTimeout(() => reject(Error(method+' timed out')), 45_000);
    pending.set(id, reply => {
      pending.delete(id);
      clearTimeout(timer);
      if (reply.error) reject(Error(method+' failed'));
      else resolve(reply.result);
    });
    socket.send(JSON.stringify({id,method,params,sessionId}));
  });
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', {expression, awaitPromise:true, returnByValue:true});
    if (r.exceptionDetails) throw Error('Script error while checking guide');
    return r.result.value;
  };
  const wait = async condition => {
    for (let i=0; i<300; i++) {
      if (await evaluate(condition)) return;
      await pause(40);
    }
    throw Error('Timed out waiting for '+condition);
  };
  const viewport = (width,height) => send('Emulation.setDeviceMetricsOverride',
    {width,height,deviceScaleFactor:1,mobile:false});
  const screenshot = async name => {
    const {data} = await send('Page.captureScreenshot',{format:'png'});
    await writeFile(join(output,'guide-'+name+'.png'), Buffer.from(data,'base64'));
  };
  const {targetId} = await send('Target.createTarget',{url:'about:blank'});
  ({sessionId} = await send('Target.attachToTarget',{targetId, flatten:true}));
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Network.enable');
  await send('Network.setBlockedURLs',{urls:['http://*','https://*']});
  await viewport(1320,830);
  await send('Page.navigate',{url:pathToFileURL(page).href});
  await wait('!!document.querySelector("#play:not(:disabled)")');
  await evaluate('document.fonts.ready.then(()=>true)');
  await screenshot('open');
  const ids = await evaluate('orders');
  const lessons = await evaluate('db.pairs.length');
  assert.equal(ids.length,lessons);
  assert.equal(new Set(ids).size,lessons);
  for (const i of ids) {
    const ok = await evaluate(`(async () => {
      await showCast(${i});
      return state.lesson === ${i} && decoded?.length === 2 && tick > 0 && limit > 100 &&
        decoded[0].some((byte,index) => byte !== decoded[1][index]) &&
        [...document.querySelectorAll('.resource a')].every(a=>a.href.startsWith(site+'#spell=1.')) &&
        document.body.scrollWidth <= innerWidth;
    })()`);
    assert(ok,'Incorrect comparison '+i);
    await evaluate('by("play").click()');
    await wait('playing && tick > 0');
    await evaluate('by("scrub").value=42;by("scrub").dispatchEvent(new Event("input"));by("minus").click()');
    assert(await evaluate('tick===41 && !playing'));
  }
  await evaluate('by("libTab").click()');
  await wait('!by("library").hidden && !by("entries").hidden');
  for (const [w,h] of [[1320,830],[800,360],[390,844],[360,740]]) {
    await viewport(w,h);
    await pause(80);
    const ok = await evaluate(`(() => {
      let count=0;
      for (const id of navGroups.flatMap(g=>g[1])) {
        showRune(id);
        for (const choice of Array.from(by('variant').options)) {
          by('variant').value=choice.value;
          renderGrid();
          count++;
          const links = [...document.querySelectorAll('#entries a')];
          if (links.length!==5 || links.some(a=>!a.href.startsWith(site+'#spell=1.')) ||
              document.body.scrollWidth>innerWidth) return false;
        }
      }
      return count===db.runes.length;
    })()`);
    assert(ok,'Wrong recipe links or overflow at width '+w);
    await evaluate('showRune("element");by("variant").value="element-Water";renderGrid()');
    await screenshot('water-'+w);
    await evaluate('by("castTab").click()');
    await wait('!state.library && decoded!=null');
    await evaluate('showCast(db.pairs.findIndex(p=>p.title==="Catch the lift"))');
    assert(await evaluate('document.body.scrollWidth<=innerWidth'));
    await screenshot('cast-'+w);
    await evaluate('by("libTab").click()');
    await wait('state.library');
  }
  assert.equal(errors,0);
  console.log('Verified playback, navigation and spell links at four viewport sizes');
}

export async function checkGuide(page,output) {
  const root = process.env.PLAYWRIGHT_BROWSERS_PATH;
  const dir = (await readdir(root)).find(n=>n.startsWith('chromium-'));
  const chrome = join(root,dir,'chrome-linux64','chrome');
  const profile = await mkdtemp(join(tmpdir(),'artificers-guide-'));
  const browser = spawn(chrome,[
    '--headless=new','--mute-audio','--disable-gpu','--no-first-run','--disable-background-networking',
    '--user-data-dir='+profile,'--remote-debugging-port=0','about:blank',
  ], {stdio:['ignore','ignore','pipe']});
  let socket;
  try {
    socket = await connect(browser);
    await runChecks(socket,page,output);
  } finally {
    socket?.close();
    if (browser.pid && browser.exitCode === null && browser.signalCode === null) {
      const done = once(browser,'exit');
      browser.kill();
      await done;
    }
    await rm(profile,{recursive:true,force:true});
  }
}
