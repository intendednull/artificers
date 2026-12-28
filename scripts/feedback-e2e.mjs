// Runs only on the walker-owned loopback HTTP server. Synthetic text is kept
// in this process, never forwarded and never printed by assertions.
import {mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {strict as assert} from 'node:assert';

const submissions = [];
let attempts = 0;

export async function acceptFixture(req,res) {
  attempts++;
  if (submissions.length >= 2 || req.method !== 'POST' || req.socket.remoteAddress !== '127.0.0.1') {
    res.writeHead(429);res.end();return;
  }
  const {headers:h} = req;
  let body = '';
  for await (const chunk of req) {
    body+=chunk;
    if(body.length>8192){res.writeHead(413);res.end();return;}
  }
  const origin='http://'+h.host;
  const expected=req.method==='POST' && req.socket.remoteAddress==='127.0.0.1'
    && h.origin===origin && h.referer===origin+'/' && h['sec-fetch-site']==='same-origin'
    && !h.authorization && !h.cookie && h['content-type']==='application/json'
    && h['x-artificers-feedback']==='1';
  let input;
  try { input=JSON.parse(body); } catch {}
  if (!expected || !input || submissions.length >= 2) {
    res.writeHead(400);res.end();return;
  }
  submissions.push({expected,input});
  await new Promise(r=>setTimeout(r,180));
  res.writeHead(submissions.length===1?503:201,{'Cache-Control':'no-store'});
  res.end();
}

// Opens the form over a running match in one page of a multiplayer walk, and checks that it says
// the match goes on, and that it does. `tick` reads the match clock.
export async function matchKeepsRunning({send,evaluate,sid,tick,capture}) {
  const key = async (key,code) => { for (const type of ['rawKeyDown','keyUp']) await send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode:code},sid); };
  const until = async (test,why) => {
    for (const end = Date.now()+20000; Date.now()<end; await new Promise(r=>setTimeout(r,60))) { const v = await test(); if (v) return v; }
    throw Error('Feedback timeout waiting for '+why);
  };
  const dialog = 'document.querySelector("dialog[data-qa=\\"overlay.feedback\\"]")';
  await key('F8',119);
  const line = await until(()=>evaluate('(()=>{const t='+dialog+'?.querySelector("iframe")?.contentDocument?.getElementById("timer");return t&&!t.hidden&&t.textContent})()',sid),'the pause line');
  assert.equal(line,'Online matches keep running while you write.');
  const before = await tick();
  await until(async()=>(await tick())>before,'the match to go on behind the form');
  await capture?.();
  await key('Escape',27);
  await until(()=>evaluate(dialog+'===null',sid),'the form to close');
}

export async function walk({ui,send,evaluate,mobile,sleep,click,press,center,synced,checkLayout,shotDir,full}) {
  const lab = () => ui('snapshot');
  const frame = 'document.querySelector("dialog[data-qa=\\"overlay.feedback\\"] iframe")';
  const form = expr => evaluate('(()=>{const f='+frame+';if(!f||!f.contentDocument?.getElementById("include"))return null;const d=f.contentDocument;const $=id=>d.getElementById(id);return ('+expr+');})()');
  const until = async (test,why,timeout=16000) => {
    const deadline = Date.now()+timeout;
    while(Date.now()<deadline) {
      if(await test())return;
      await sleep(60);
    }
    throw Error('Feedback timeout waiting for '+why);
  };
  const inspect = async id => {
    const s = await lab();
    checkLayout(s);
    const n = s.nodes[id];
    assert(n?.enabled && n.bounds,'Missing feedback route '+id);
    return center(n.bounds);
  };
  const hit = async id => {
    // The header changes action at the same location. Leave time for a distinct tap.
    if (mobile || id === 'btn.feedback.open') await sleep(420);
    await synced();
    await click(await inspect(id));
    await synced();
  };
  const tap = async selector=>{
    const point = await form('(()=>{const node=d.querySelector('+JSON.stringify(selector)+');node.scrollIntoView({block:"nearest"});const b=node.getBoundingClientRect(),p=f.getBoundingClientRect();return {x:p.x+b.x+b.width/2,y:p.y+b.y+b.height/2};})()');
    assert(point&&Number.isFinite(point.x)&&Number.isFinite(point.y),'Missing form control');
    await click(point);
    await sleep(90);
  };
  const capture = async label=>{
    if(!shotDir)return;
    await mkdir(shotDir,{recursive:true});
    const {data}=await send('Page.captureScreenshot',{format:'png'});
    await writeFile(join(shotDir,'feedback-'+label+'.png'),Buffer.from(data,'base64'));
  };
  const ready=()=>until(()=>form('!$("include").hidden'), 'form');
  const closed=async()=>{
    await until(()=>evaluate('!'+frame),'closed');
    await synced();
  };
  const type = async text=>{
    for (const key of text) await send('Input.dispatchKeyEvent',{type:'char',key,text:key});
    await sleep(120);
  };
  assert.equal((await lab()).active_screen,'screen.title');
  assert((await lab()).nodes['btn.feedback.open']?.enabled,'Persistent top Feedback button must be enabled on the Lab floor');
  await hit('station.hub.simulator');
  await hit('btn.hub.menu');
  if(full)await capture('options');
  await hit('btn.feedback.open');
  await ready();
  assert(await form('$("send").disabled && !$("details").checked'),'Blank note or metadata enabled');
  assert(await form('$("info").textContent.startsWith("Lab")'),'Bad default area');
  if(full) {
    await capture('empty');
    await tap('#message');
    await type('Unsaved synthetic note');
    assert(await form('$("message").value.length>0'),'Real typing missed the report');
    assert(!JSON.stringify(await lab()).includes('Unsaved synthetic'),'Draft reached game snapshot');
    await type(' ARP1- Answer-example');
    assert(await form('$("send").disabled && !$("status").hidden'),'Pasted peer details accepted');
    assert(!await evaluate('JSON.stringify(localStorage).concat(JSON.stringify(sessionStorage)).includes("Unsaved synthetic")'),'Draft persisted');
  }
  if(full&&!mobile)await press('Escape');else await tap('#cancel');
  await closed();
  assert.equal(attempts,0,'Opening or discarding sent a note');
  assert.deepEqual((await lab()).open_modals,['modal.hub_menu']);
  await hit('btn.hub.back');
  if(!full)return;

  if(!mobile){
    await hit('station.hub.crafting');
    await press('Ctrl+F8');
    assert(await evaluate(frame+' === null'),'Modifier chord opened a note');
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'F8',code:'F8',windowsVirtualKeyCode:119,autoRepeat:true});
    await send('Input.dispatchKeyEvent',{type:'keyUp',key:'F8',code:'F8',windowsVirtualKeyCode:119});
    await synced();
    assert(await evaluate(frame+' === null'),'Repeated F8 opened a note');
    await press('F8');
  }else{
    await hit('station.hub.simulator');
    await hit('btn.hub.menu');
    await hit('btn.feedback.open');
  }
  await ready();
  assert(await form('$("message").value===""'),'Previous note survived discard');
  const area=mobile?'lab':'spellcraft';
  const layout=mobile?'touch':'desktop';
  assert(await form('$("info").textContent.includes("'+(mobile?'Touch':'Spellcraft')+'")'),'Wrong context');
  await tap('input[value="idea"] + span');
  await tap('#message');
  await type('Move the brass dial closer.');
  await send('Input.dispatchKeyEvent',{type:'keyDown',code:'Enter',key:'Enter',windowsVirtualKeyCode:13,text:'\r'});
  await send('Input.dispatchKeyEvent',{type:'keyUp',code:'Enter',key:'Enter',windowsVirtualKeyCode:13});
  await type('A second line.');
  const example='Move the brass dial closer.\nA second line.';
  assert(await form('$("message").value==='+JSON.stringify(example)),'Newline or draft lost');
  assert.equal(attempts,0);
  await form('$("send").click()');
  assert.equal(attempts,0,'Synthetic click submitted');
  await evaluate('document.cookie="qa_probe=not_sent; SameSite=Strict"');
  await capture('typed');
  await tap('#send');
  await until(()=>form('!$("copy").hidden'), 'failed send recovery');
  assert(await form('$("message").value==='+JSON.stringify(example)),'Draft lost after error');
  assert.equal(submissions.length,1,'First attempt count');
  const first=submissions[0];
  assert(first.expected,'Bad request headers');
  assert(JSON.stringify(first.input)===JSON.stringify({kind:'idea',message:example}),'Unexpected automatic context');
  await capture('retry');
  await tap('#details');
  assert(await form('$("details").checked'),'Details did not toggle');
  await tap('#send');
  await until(()=>form('!$("receipt").hidden'), 'delivery confirmation');
  assert.equal(attempts,2,'No duplicate submission');
  assert.equal(submissions.length,2,'Both deliberate attempts reached the fixture');
  const second=submissions[1];
  assert(second.expected && second.input.kind==='idea'&&second.input.message===example,'Wrong second request');
  const meta=second.input.details;
  assert(meta.area===area&&meta.layout===layout&&/^[0-9a-f]{6,16}$/.test(meta.build),'Bad details');
  assert(Object.keys(meta).length===3&&Object.keys(second.input).length===3,'Unexpected report fields');
  assert(await form('$("message").value===""'),'Draft retained after receipt');
  await capture('sent');
  await tap('#done');
  await closed();
  if(!mobile) {
    assert.equal((await lab()).active_screen,'screen.spellcraft');
    await hit('btn.craft.cancel');
  }else await hit('btn.hub.back');
  assert.equal((await lab()).active_screen,'screen.title');
  assert.deepEqual((await lab()).open_modals,[]);

  // Check the real editor headers, including the map library's modal layer.
  // Cancelling Feedback must return to the same tool and leave the draft alone.
  const checkEditor = async (area, tool) => {
    const before = await lab();
    assert(before.nodes[tool]?.bounds, 'Missing editor control ' + tool);
    await capture(tool);
    await hit('btn.feedback.open');
    await ready();
    assert(await form('$("info").textContent.startsWith(' + JSON.stringify(area) + ')'), 'Wrong editor area');
    await tap('#cancel');
    await closed();
    const after = await lab();
    assert.deepEqual(after.open_modals, before.open_modals);
    assert.equal(after.active_screen, before.active_screen);
    assert.equal(after.nodes[tool].selected, before.nodes[tool].selected);
    assert.equal(attempts, 2, 'Cancelling in an editor sent a note');
  };
  await hit('station.hub.customize');
  if (mobile) await hit('btn.wardrobe.edit');
  await checkEditor('Wardrobe', 'btn.wardrobe.eraser');
  await hit('btn.wardrobe.cancel');
  await hit('station.hub.worlds');
  if (mobile) await hit('btn.canvas.edit');
  await checkEditor('World Canvas', 'btn.canvas.test_physics');
  await hit('btn.canvas.library');
  await checkEditor('World Canvas', 'btn.canvas.resize');
  await hit('btn.canvas.library.cancel');
  await hit('btn.canvas.exit');

  // A report at the pause screen or results summary must restore that exact
  // panel. In particular, closing it must never click Forfeit or Rematch.
  await hit('station.hub.simulator');
  await hit('btn.title.quick_duel');
  const waitButton = id=>until(async()=>!!(await lab()).nodes[id]?.enabled,id);
  await waitButton('btn.lobby.toggle_ready');
  await hit('btn.lobby.toggle_ready');
  await waitButton('btn.lobby.start_match');
  await synced();
  await sleep(400);
  await hit('btn.lobby.start_match');
  await waitButton('btn.hud.pause');
  await hit('btn.hud.pause');
  for(const [modal,stage] of [['modal.pause','Match'],['modal.post_match','Match results']]) {
    // When forfeiting during the bot's Retreat window, the sim finishes Retreat + Chaos +
    // TurnResolve before emitting MatchOver (sim/turn.rs Retreat does not check match_decided);
    // give software WebGL enough wall time for those phases without weakening the assertion.
    await until(async()=>(await lab()).open_modals.at(-1)===modal,modal,modal==='modal.post_match'?35000:16000);
    await synced();
    await capture(modal);
    await hit('btn.feedback.open');
    await ready();
    assert(await form('$("info").textContent.startsWith('+JSON.stringify(stage+' · Turn-Based · ')+')'),'Wrong report area or play style');
    if (modal==='modal.pause') {
      // This duel runs in the tab, so it holds still. An online one would not.
      assert(await form('!$("timer").hidden && $("timer").textContent==="Your match is paused while you write."'),'Local duel not shown as paused');
      await capture('paused');
      for (const [paused,line] of [[true,'Your match is paused while you write.'],[false,'Online matches keep running while you write.'],['yes','Online matches keep running while you write.']]) {
        const shown = await evaluate(`new Promise((done,fail)=>{
          const f=document.createElement('iframe');
          const get=e=>{
            if(e.source!==f.contentWindow||e.data!=='feedback-ready')return;
            removeEventListener('message',get);
            f.contentWindow.postMessage({type:'feedback-game',area:'match',layout:'touch',build:null,paused:${JSON.stringify(paused)}},location.origin);
            setTimeout(()=>{const d=f.contentDocument,t=d.getElementById('timer');done([t.hidden,t.textContent,d.getElementById('info').textContent]);f.remove();},200);
          };
          addEventListener('message',get);setTimeout(()=>fail(Error('form never loaded')),8000);
          f.src='/feedback/index.html';document.querySelector('dialog').append(f);
        })`);
        assert.deepEqual(shown,[false,line,'Match · Touch'],'Wrong line for paused='+paused);
      }
    } else assert(await form('$("timer").hidden'),'Results still talk about a running match');
    await tap('#cancel');
    await closed();
    assert.equal((await lab()).open_modals.at(-1),modal);
    if (modal==='modal.pause') {
      await hit('btn.pause.forfeit');
      await until(async()=>(await lab()).open_modals.at(-1)==='modal.confirm_forfeit','modal.confirm_forfeit');
      await hit('btn.forfeit.confirm');
    }
  }
  assert.equal(attempts,2,'Opening, closing or double dispatch sent another request');
  await hit('btn.post.main_menu');
  await until(async()=>(await lab()).active_screen==='screen.title','return to Lab');
}
