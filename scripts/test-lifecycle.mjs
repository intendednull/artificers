// The online event and tab return share one callback. Both must leave a
// hidden tab alone and use the latest callback after a shell reset.
import assert from 'node:assert/strict';

globalThis.window = new EventTarget();
globalThis.document = Object.assign(new EventTarget(), {
  visibilityState: 'visible',
  getElementById: () => null,
});
globalThis.requestAnimationFrame = () => 1;
const {lifecycle_init} = await import('../crates/client/src/lifecycle.js');

let old = 0;
let current = 0;
lifecycle_init(false, false, () => old++);
assert.equal(old, 0, 'no connection on launch');
window.dispatchEvent(new Event('online'));
assert.equal(old, 1);
lifecycle_init(false, false, () => current++);
document.visibilityState = 'hidden';
window.dispatchEvent(new Event('online'));
document.dispatchEvent(new Event('visibilitychange'));
assert.equal(current, 0);
document.visibilityState = 'visible';
document.dispatchEvent(new Event('visibilitychange'));
window.dispatchEvent(new Event('online'));
assert.equal(current, 2);
assert.equal(old, 1, 'no stale handler after reset');
console.log('Visible network and foreground retry checks passed');

// Each import is a fresh page. Session storage survives across reloads of that tab.
class Element extends EventTarget {
  children = [];
  style = {};
  setAttribute() {}
  appendChild(child) { this.children.push(child); }
  querySelector(selector) {
    if (selector === '.' + this.className) return this;
    for (const child of this.children) {
      const match = child.querySelector(selector);
      if (match) return match;
    }
  }
}
let time = 1_000_000, page = 0;
let timer;
globalThis.setTimeout = (callback, delay) => { timer = {callback, delay}; };
Date.now = () => time;
const values = new Map();
const storage = {getItem: key => values.get(key) ?? null, setItem: (key, v) => values.set(key, v)};
async function lose(screen, mode, {hidden=false, modal=false, feedback=false, loading=false, seat=null, owns=()=>mode===1, store=storage, rejoin}={}) {
  const canvas = new Element();
  const body = new Element();
  let reloads = 0;
  globalThis.window = Object.assign(new EventTarget(), {
    sessionStorage: store,
    localStorage: {getItem:()=>seat},
    location: {reload() { reloads++; }},
    __artificers_ui: {snapshot: () => ({active_screen:screen,open_modals:modal?['modal.welcome']:[]})},
  });
  globalThis.document = Object.assign(new EventTarget(), {
    querySelector:selector=>selector==='dialog[open]' && feedback ? new Element() : null,
    body, visibilityState:hidden?'hidden':'visible', createElement:()=>new Element(),
    getElementById:id=>id==='artificers' || (loading && id==='artificers-loading') ? canvas : null,
  });
  const api = await import('../crates/client/src/lifecycle.js?page='+ ++page);
  api.lifecycle_init(false,false,null,null,null,owns);
  api.lifecycle_set_state(false,mode,rejoin);
  const loss = new Event('webglcontextlost',{cancelable:true});
  canvas.dispatchEvent(loss);
  assert(loss.defaultPrevented);
  assert.equal(reloads,0);
  const button = body.querySelector('.ar-ctx-btn');
  assert(button && !button.disabled);
  return {
    body, button, api, count:()=>reloads,
    text:()=>['title','badge','body','warn','btn'].map(k=>body.querySelector('.ar-ctx-'+k))
      .filter(e=>e.style.display!=='none').map(e=>e.textContent).join(' | '),
    restore:()=>canvas.dispatchEvent(new Event('webglcontextrestored')),
    foreground() {
      document.visibilityState='visible';
      document.dispatchEvent(new Event('visibilitychange'));
    },
  };
}
const lab = await lose('screen.title',0);
assert.match(lab.body.querySelector('.ar-ctx-body').textContent,/Restoring/);
lab.restore();
lab.foreground();
lab.restore();
assert.equal(lab.count(),1);
time+=119999;
const retry = await lose('screen.title',0);
retry.restore();
retry.foreground();
assert.equal(retry.count(),0);
retry.button.dispatchEvent(new Event('click'));
assert.equal(retry.count(),1);
time+=1;
const live = await lose('screen.match_hud',1);
live.restore();
assert.equal(live.count(),1,'no delay on restored relay matches');
for (const [screen, mode] of [['screen.title',0],['screen.lobby_room',1],['screen.match_hud',1]]) {
  values.clear();
  const phone = await lose(screen,mode,{hidden:true});
  phone.foreground();
  assert.equal(phone.count(),1,'foreground can recover even without a restore event');
  phone.restore();
  assert.equal(phone.count(),1);
}
values.clear();
let stillMine = true;
const replaced = await lose('screen.match_hud',1,{owns:()=>stillMine});
stillMine = false;
replaced.restore();
replaced.foreground();
assert.equal(replaced.count(),0,'seat changed while graphics were lost');
const idle = await lose('screen.title',0);
window.localStorage.getItem = ()=>'occupied';
idle.foreground();
assert.equal(idle.count(),0,'another tab entered a room while the Lab was hidden');
for (const args of [
  ['screen.title',0,{seat:'occupied'}],['screen.lobby_room',1,{owns:()=>false}],
  ['screen.match_hud',1,{owns:()=>false}],
  ['screen.title',0,{feedback:true}],['screen.match_hud',1,{feedback:true}],
  ['screen.title',0,{loading:true}],['screen.spellcraft',0],['screen.spellcraft',1],['screen.match_hud',2],
  ['screen.match_hud',0],['screen.title',0,{modal:true}],['screen.unknown',0],
  ['screen.title',0,{store:{getItem(){throw Error('blocked');}}}],
  ['screen.title',0,{store:{getItem:()=>null,setItem(){}}}],
]) {
  values.clear();
  const manual = await lose(...args);
  manual.restore();
  manual.foreground();
  assert.equal(manual.count(),0);
  manual.button.dispatchEvent(new Event('click'));
  assert.equal(manual.count(),1);
}
values.clear();
const expired = await lose('screen.title',0);
assert.equal(timer.delay,10000);
time+=timer.delay;
timer.callback();
assert.doesNotMatch(expired.body.querySelector('.ar-ctx-body').textContent,/Restoring/);
expired.restore();
assert.equal(expired.count(),0,'no surprise navigation after the message changes');
expired.foreground();
assert.equal(expired.count(),1);
// What the dialog promises is what will happen, in words of the game.
const plain = (d) => { assert.doesNotMatch(d.text(),/context|relay|p2p|webgl|graphics/i); return d.text(); };
const MATCH = ['screen.match_hud',1];
values.clear();
assert.match(plain(await lose(...MATCH)),/SEAT IS SAVED.*rejoin by yourself/);
assert.match(plain(await lose(...MATCH,{feedback:true})),/SEAT IS SAVED.*straight back in.*Reload & Rejoin/);
assert.match(plain(await lose('screen.match_hud',2)),/no way back into this match/);
assert.match(plain(await lose('screen.title',0,{modal:true})),/Reload to carry on/);
// The room hasn't answered yet: no promise, and the page still reloads by itself.
assert.match(plain(await lose('screen.match_hud',3,{feedback:true,owns:()=>true})),/picture\. Reload to carry on\. \| Reload$/);
values.clear();
const asking = await lose('screen.match_hud',3,{owns:()=>true});
assert.match(plain(asking),/Restoring the picture… \| Reload$/);
asking.restore();
assert.equal(asking.count(),1);
values.clear();
// Another tab takes the seat or forgets it, before the picture goes or while the dialog stands there.
assert.match(plain(await lose(...MATCH,{owns:()=>false})),/no way back into this match.*Reload$/);
assert.match(plain(await lose('screen.lobby_room',1,{owns:()=>false})),/Reload to carry on/);
assert.match(plain(await lose(...MATCH,{feedback:true,owns(){throw Error('no answer');}})),/no way back/);
let mine = true;
const taken = await lose(...MATCH,{feedback:true,owns:()=>mine});
assert.match(plain(taken),/SEAT IS SAVED/);
mine = false;
window.dispatchEvent(new Event('storage'));
assert.match(plain(taken),/no way back into this match/);
assert.doesNotMatch(plain(taken),/SEAT IS SAVED|Rejoin/);
for (const feedback of [false,true]) {
  // A reload in the last seconds of the three minutes could still arrive too late.
  const late = await lose(...MATCH,{rejoin:60_000,feedback});
  assert.match(plain(late),/SEAT IS SAVED/);
  time += 45_000;
  timer.callback();
  assert.match(plain(late),/This will be close/);
  assert.doesNotMatch(plain(late),/SEAT IS SAVED|by yourself|straight back/);
  time += 15_000;
  timer.callback();
  assert.match(plain(late),/too late to rejoin.*return to the Lab.*Back to the Lab/);
  assert.doesNotMatch(plain(late),/SEAT IS SAVED|by yourself|straight back|Rejoin/);
}
console.log('Context recovery, foreground, manual fallback and cooldown checks passed');
