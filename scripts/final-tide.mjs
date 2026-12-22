// Two real seats with no bots or extra inputs. Gallows Bridges drains below
// the last row. Keep presentation checks separate from agreement on the log.
import { strict as assert } from 'node:assert';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { cellToScreen } from './live-pick.mjs';

export async function enableReducedFlash(guest, until) {
  for (const id of ['station.hub.simulator','btn.hub.menu','btn.title.settings','tab.settings.a11y']) {
    await until(guest,id,15,s=>s.nodes[id]?.enabled);
    await guest.click(id);
  }
  const id='toggle.settings.reduced_flash';
  const view=await until(guest,id,15,s=>s.nodes[id]?.enabled);
  if (!view.nodes[id].selected) await guest.click(id);
  await until(guest,'reduced flash enabled',15,s=>s.nodes[id]?.selected);
  await guest.click('btn.settings.close');
  if ((await guest.snap()).nodes['btn.hub.back']) await guest.click('btn.hub.back');
  await until(guest,'back in Lab',15,s=>!s.open_modals.length && s.nodes['station.hub.simulator']?.bounds);
}

const FULL=90*60 + 35*180 + 30 + 1; // first tick showing all 288 rows
const LIMIT=FULL + 46*60;

function visible(n,bounds) {
  const b=n?.bounds;
  return b && b.w>0 && b.h>0 && b.x>=bounds.left-1 && b.y>=0 &&
    b.x+b.w<=bounds.right+1 && b.y+b.h<=bounds.bottom+1;
}

// Sample the real playfield, avoiding the HUD, instead of accepting a
// shader flag or a red status badge as evidence of a visible change.
async function capture(page, state, send, shotDir, label) {
  const {data}=await send('Page.captureScreenshot',{format:'png'},page.sid);
  if (shotDir) {
    await mkdir(shotDir,{recursive:true});
    await writeFile(join(shotDir,'tide-'+page.name+'-'+label+'.png'),Buffer.from(data,'base64'));
  }
  const {map,view}=state.respawn;
  const a=cellToScreen(view,map,[map[0]*0.35,map[1]*0.25]);
  const b=cellToScreen(view,map,[map[0]*0.85,map[1]*0.65]);
  return page.eval(`(async()=>{
    const bytes=Uint8Array.from(atob('${data}'),c=>c.charCodeAt(0));
    const image=await createImageBitmap(new Blob([bytes],{type:'image/png'}));
    const ctx=new OffscreenCanvas(image.width,image.height).getContext('2d');
    ctx.drawImage(image,0,0); image.close();
    const pixels=ctx.getImageData(${Math.round(a.x)},${Math.round(a.y)},${Math.round(b.x-a.x)},${Math.round(b.y-a.y)}).data;
    let warm=0;
    for(let i=0;i<pixels.length;i+=4) {
      if (pixels[i]>pixels[i+2]+12 && pixels[i]>pixels[i+1]+8) warm++;
    }
    return Math.round(100*warm/(pixels.length/4));
  })()`);
}

async function watch(page, {checkDeadline,send,shotDir,log}) {
  const phone=page.name==='guest';
  const layout=phone?'compact_touch':'desktop';
  const v=await page.ui('view');
  assert.equal(v.layout,layout);
  assert.equal(v.visuals.reduced_flash,phone);
  let before,after,started=false,banner=false,label=false,burn=false,previous;
  const seen=[]; // what each sample around the start of the full tide showed
  while (true) {
    checkDeadline('final tide');
    const [s,st]=await page.eval('[window.__artificers_ui.snapshot(),window.__artificers_game.state()]');
    const t=st.tick;
    assert(st.live && st.running && t<=LIMIT,layout+' did not finish in time, tick '+t);
    const {nodes}=s;
    const timer=nodes['hud.timer.turn'];
    const turn=nodes['hud.banner.turn'];
    const hp=[0,1].map(i=>Number(nodes['hud.artificer.'+i+'.hp']?.value));
    if (s.open_modals.includes('modal.post_match')) {
      assert(st.outcome && t>=FULL && st.live_hash && st.live_hashes>0);
      assert(!/HP|Tide draw/.test(nodes['readout.post.winner']?.value),'unexpected score comparison');
      const alive=st.lives.filter(n=>n>0).length;
      assert.equal(alive,st.outcome==='draw'?0:1,'a player still has a spare life');
      assert(started && banner && label && burn,
        JSON.stringify({layout,started,banner,label,burn,before,after,seen}));
      assert(after>before+8,layout+' insufficient heat contrast: '+before+' → '+after);
      await page.shot('tide-'+page.name+'-result');
      log('final tide '+layout+' finished at '+t+', '+st.live_hashes+' hashes, heat '+before+'% → '+after+'%, HP loss confirmed');
      return st;
    }
    assert.equal(s.active_screen,'screen.match_hud');
    assert.equal(st.full_tide,t>=FULL,layout+' unexpected full tide at tick '+t);
    if (before===undefined && t>=300 && t<5400) {
      before=await capture(page,st,send,shotDir,'before');
      log('final tide '+layout+' baseline '+before+'%');
    }
    if (t>=5402 && t<FULL-30) assert.equal(timer?.value,'SD');
    if (t>FULL-120 && t<FULL+240) seen.push([Date.now()%1e6,t,st.catching_up?'behind':'live',nodes['hud.toast.callout']?.label ?? '-'].join(' '));
    if (st.full_tide) {
      const [w,h]=st.respawn.view.size;
      const safe={left:phone?44:0,right:w-(phone?44:0),bottom:h-(phone?16:0)};
      if (timer?.value==='LAVA' && visible(timer,safe)) {
        started=true;
        if (turn?.value==='Final tide' && visible(turn,safe)) label=true;
      }
      const toast=nodes['hud.toast.callout'];
      if (!banner && toast?.label?.includes('everyone burns') && visible(toast,safe)) {
        banner=true;
        await page.shot('tide-'+page.name+'-alert');
      }
      if (previous) for (const i of [0,1]) {
        if (previous.hp[i]>0 && previous.hp[i]-hp[i]>=Math.min(15,previous.hp[i]) &&
            Math.floor((t-1)/30)>Math.floor((previous.t-1)/30)) burn=true;
      }
      previous={hp,t};
      if (after===undefined && t>FULL+125 && label && burn) {
        after=await capture(page,st,send,shotDir,'hot');
        log('final tide '+layout+' heat '+after+'% at '+t);
      }
    }
    await wait(t<FULL-180 ? 850 : 70);
  }
}

export async function watchFinalTide(options) {
  const {host,guest,consoleErrors}=options;
  const [a,b]=await Promise.all([watch(host,options),watch(guest,options)]);
  assert.deepEqual(a.outcome,b.outcome);
  assert.equal(a.tick,b.tick);
  assert.equal(a.live_hash,b.live_hash);
  assert.equal(a.live_hashes,b.live_hashes);
  assert.equal(consoleErrors.length,0,'console error during final tide');
  console.log('e2e: PASS: full Lava Tide, desktop and reduced-flash phone, matching final state');
  return 0;
}
