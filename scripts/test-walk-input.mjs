import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkSharedArena, selectSharedArena } from './arena-e2e.mjs';
import { peerResult } from './p2p-e2e.mjs';
import { livePicker, openPickSpot, respawnWindow, verifyRejoinPick } from './live-pick.mjs';
import { approachAnvil, checkLiveHud, checkPassCasts, readyAndStart, tapTouch } from './walk-input.mjs';

test('a relay rejoin must place the guest by choice inside the original knockout window', () => {
  const guest = {your_seats:[1], lives:[4,3,4]};
  const opening = {...guest, tick:1068, respawn:{down:538, alive:false, sent:{count:2}}};
  const window = respawnWindow(opening);
  const state = (tick, placement, count=3) => ({...guest, tick, respawn:{placement, sent:{count}}});
  const click = {at:1520};
  const accepted = {tick:1540, fallback:false};
  assert.deepEqual(window,{start:1068, end:1606, sent:2, seat:1, lives:3});
  assert.equal(verifyRejoinPick(window,state(1320,{tick:802,fallback:true})),null);
  assert.equal(verifyRejoinPick(window,state(1580,accepted),click),accepted);
  assert.equal(verifyRejoinPick(window,state(1615,{tick:1606,fallback:false}),click).tick,1606);
  assert.throws(()=>verifyRejoinPick(window,state(1606,{tick:1606,fallback:true}),click),/without a choice/);
  assert.throws(()=>verifyRejoinPick(window,state(13632,{tick:13632,fallback:false}),{at:13594}),/without a choice/);
  assert.throws(()=>verifyRejoinPick(window,state(1610,null)),/original window/);
  assert.throws(()=>verifyRejoinPick(window,state(1580,accepted,2),click),/guest/);
  assert.throws(()=>verifyRejoinPick(window,{...state(1580,accepted), lives:[4,2,3]},click),/different guest/);
  assert.throws(()=>verifyRejoinPick(window,{...state(1580,accepted), your_seats:[2]},click),/different guest/);
  assert.throws(()=>respawnWindow({...opening, lives:[]}),/Missing guest/);
  // The host's connection dropped too, so the guest's page drives the bot as well.
  for (const seats of [{your_seats:[1,2], bot_seats:[2]}, {your_seats:[0,1], bot_seats:[0]}]) {
    assert.deepEqual(respawnWindow({...opening, ...seats}), window);
    assert.equal(verifyRejoinPick(window,{...state(1580,accepted), ...seats},click),accepted);
  }
  assert.throws(()=>respawnWindow({...opening, your_seats:[1,2], bot_seats:[]}),/Missing guest/);
  assert.throws(()=>respawnWindow({...opening, your_seats:[2], bot_seats:[2]}),/Missing guest/);
  assert.throws(()=>verifyRejoinPick(window,{...state(1580,accepted), your_seats:[1,2], bot_seats:[1]},click),/different guest/);
  assert.throws(()=>respawnWindow(state(1608,null)),/must be down/);
});

test('a Live Trial picker waits for the overview and uses an exposed arena pixel', () => {
  const snapshot = {nodes:{
    'canvas.hud.world': {bounds:{x:0, y:0, w:960, h:540}},
    'hud.banner.turn': {bounds:{x:740, y:0, w:180, h:40}},
  }};
  const state = {map:[1024,576], spots:[[512,288],[860,16]],
    view:{size:[960,540], center:[0,0], ppc:1}};
  assert.equal(openPickSpot(snapshot,state),null,'previous camera would crop this map');
  state.view.ppc = 960/1024;
  assert.deepEqual(openPickSpot(snapshot,state),{spot:[512,288],pt:{x:480,y:270}});
  state.spots.shift();
  assert.equal(openPickSpot(snapshot,state),null,'do not click a HUD control');
});

test('the picker distinguishes a last-tick click from a fallback even with the same quick HUD change', async () => {
  for (const fallback of [true, false]) {
    const driver = livePicker(() => {}, async () => {});
    const guest = {name:'guest'};
    const hud = value => ({nodes:{'hud.banner.turn':{value}}});
    await driver.step(guest, hud('Choose respawn · 1s'), {tick:140,
      respawn:{open:true, alive:false, down:2, sent:{count:0}, map:[100,60],
        spots:[[50,30]],view:{center:[0,0],ppc:1,size:[100,60]}}});
    await driver.step(guest, hud('Shielded'), {tick:152,
      respawn:{open:false, alive:true, down:0, sent:{count:1}, placement:{tick:142,fallback}}});
    assert.equal(driver.picks.length, Number(!fallback));
    assert.equal(driver.failures.length, Number(fallback));
  }
});

test('the picker clicks again when the camera moved under the first click', async () => {
  const hud = {nodes:{'hud.banner.turn':{value:'Choose respawn · 7s'}}};
  const state = (tick, sent) => ({tick, respawn:{open:true, alive:false, down:400-tick, sent, map:[100,60],
    spots:[[50,30]], view:{center:[0,0],ppc:1,size:[100,60]}}});
  const run = async cell => {
    let presses = 0;
    const driver = livePicker(() => {}, async (_, e) => { presses += e.type === 'mousePressed'; });
    const guest = {name:'guest'};
    await driver.step(guest, hud, state(100,{count:0}));
    await driver.step(guest, hud, state(130,{count:1,cell}));
    assert.equal(presses, 1, 'the pick is still on its way');
    await driver.step(guest, hud, state(165,{count:1,cell}));
    assert.equal(presses, 2);
    await driver.step(guest, hud, {tick:190, respawn:{open:false, alive:true, down:0, sent:{count:2,cell:[50,30]},
      placement:{tick:185,fallback:false}}});
    assert.deepEqual([driver.picks.length, driver.failures.length], [1, 0]);
  };
  await run([13,8]); // the camera moved under the first click
});

test('a registered safe click can be late, but a missing answer still fails', async () => {
  const hud = {nodes:{'hud.banner.turn':{value:'Choose respawn · 7s'}}};
  const state = (tick, pick) => ({tick, respawn:{open:true, alive:false, down:400-tick,
    sent:{count:Number(!!pick),cell:[50,30]}, map:[100,60], spots:[[50,30]], rtt_ms:190,
    pick, view:{center:[0,0],ppc:1,size:[100,60]}}});
  const guest = {name:'guest', eval: async () => 42};
  const answer = {cell:[50,30], deadline:400, sent_tick:106, attempts:1};
  for (const outcome of ['late', 'refused', 'missing', 'too late']) {
    let presses = 0;
    const logs = [];
    const driver = livePicker(s => logs.push(s), async (_, e) => { presses += e.type === 'mousePressed'; });
    await driver.step(guest, hud, state(100, null));
    await driver.step(guest, hud, state(166, answer));
    assert.equal(presses, 1);
    if (outcome === 'missing') {
      await assert.rejects(driver.step(guest, hud, state(251, answer)), /unanswered respawn pick.*"queued_bytes":42/);
      continue;
    }
    if (outcome === 'refused') {
      const denied = {...answer, bundle_tick:167, refused_tick:167};
      await driver.step(guest, hud, state(168, denied));
      await driver.step(guest, hud, state(169, denied));
      assert.equal(presses, 2, 'one new click after the refusal');
      assert(logs.some(s => s.includes('"refused":167')));
      continue;
    }
    const at = outcome === 'late' ? 168 : 270;
    const placed = state(at + 10, {...answer, bundle_tick:at});
    Object.assign(placed.respawn, {open:false, alive:true, down:0, placement:{tick:at, fallback:false}});
    if (outcome === 'too late') {
      await assert.rejects(driver.step(guest, hud, placed), /arrived too late/);
    } else {
      await driver.step(guest, hud, placed);
      assert.equal(driver.picks[0].after, 68);
      assert(logs.some(s => s.includes('"sent":106') && s.includes('"applied":168') && s.includes('"rtt_ms":190')));
    }
  }
});

test('a respawn click delivers release in order even with a slow browser acknowledgement', async () => {
  const events = [];
  let done;
  const wait = new Promise(resolve => { done = resolve; });
  const picker = livePicker(() => {}, (command, event) => {
    assert.equal(command, 'Input.dispatchMouseEvent');
    events.push(event.type);
    return wait;
  });
  const result = picker.step({name:'guest'}, {nodes:{'hud.banner.turn':{value:'Choose respawn · 3s'}}},
    {tick:1234, respawn:{open:true, alive:false, down:150, sent:{count:0}, map:[100,60],
      spots:[[50,30]], view:{center:[0,0],ppc:1,size:[100,60]}}});
  assert.deepEqual(events, ['mouseMoved', 'mousePressed', 'mouseReleased']);
  done();
  await result;
});

test('a tap queues release before a slow input acknowledgement or frame sync', async () => {
  const point = { id: 23, x: 100, y: 40 };
  const calls = [];
  let acknowledge;
  const blocked = new Promise(resolve => { acknowledge = resolve; });
  const done = tapTouch(point, (type, [finger]) => {
    assert.deepEqual(finger, point);
    calls.push(type);
    if (type === 'touchStart') return blocked;
  }, () => calls.push('sync'));
  assert.deepEqual(calls, ['touchStart', 'touchEnd']);
  acknowledge();
  await done;
  assert.deepEqual(calls, ['touchStart', 'touchEnd', 'sync']);
});

const rect = x => ({ x, y: 340, w: 80, h: 44 });
function lobby(selected, enabled, bounds) {
  return {
    active_screen: 'screen.lobby_room', open_modals: [],
    nodes: {
      'btn.lobby.toggle_ready': { selected, enabled: true, bounds: rect(120) },
      'btn.lobby.start_match': { enabled, bounds },
    }
  };
}
const hud = { active_screen: 'screen.match_hud', nodes: { 'hud.phase': { value: 'turn_intro' } } };

function simulate(frames, clicks) {
  const wait = async (predicate, label) => {
    while (frames.length) {
      const next = frames.shift();
      if (predicate(next)) return next;
    }
    throw Error(label);
  };
  return readyAndStart(wait, bounds => clicks.push(bounds.x), 'test duel');
}

test('Start needs acknowledged Ready and current, enabled, unobscured bounds', async () => {
  const clicks = [];
  const frames = [
    lobby(false, false, rect(200)), lobby(false, true, rect(210)),
    lobby(true, false, rect(220)), lobby(true, true, null),
    {...lobby(true, true, rect(230)), open_modals: ['modal.settings']},
    lobby(true, true, rect(240)), hud,
  ];
  await simulate(frames, clicks);
  assert.deepEqual(clicks, [120, 240]);
  assert.equal(frames.length, 0);
});

test('an already-ready player is not toggled off while waiting for a map', async () => {
  const clicks = [];
  await simulate([lobby(true, false, rect(200)), lobby(true, true, rect(220)), hud], clicks);
  assert.deepEqual(clicks, [220]);
});

test('a lost tap fails at the correct transition without a second tap', async () => {
  const clicks = [];
  await assert.rejects(simulate([lobby(false, false, rect(200)), lobby(false, false, rect(200))], clicks),
    /Ready acknowledgement/);
  assert.deepEqual(clicks, [120]);
  clicks.length = 0;
  await assert.rejects(simulate([lobby(false, false, rect(200)), lobby(true, true, rect(220))], clicks),
    /match HUD/);
  assert.deepEqual(clicks, [120, 220]);
});

test('Pass ignores prior casts and a fast bot reply but catches a player cast', () => {
  const before = { active_wizard: 0, cast_seq: 1 };
  const player = { artificer: 0 };
  const bot = { artificer: 1 };
  checkPassCasts(before, { cast_seq: 1, recent_casts: [player] });
  checkPassCasts(before, { cast_seq: 2, recent_casts: [player, bot] });
  assert.throws(() => checkPassCasts(before, { cast_seq: 3, recent_casts: [player, bot] }), /released a spell/);
  assert.throws(() => checkPassCasts(before, { cast_seq: 3, recent_casts: [bot] }), /Missing cast history/);
});


test('both peers acknowledge the host preview and use the same document', async () => {
  const arena='Helix Laboratory';
  const actions=[];
  const match={level_title:arena,level_hash:'aa'};
  const host={
    ui:async (method,id)=>{
      assert.equal(method,'options');
      assert.equal(id,'select.lobby.map');
      return [{label:arena}];
    },
    act:async action=>actions.push(action),
    game:async ()=>match,
  };
  const guest={game:async ()=>({...match})};
  let checked=0;
  const until=async (peer,what,secs,ready)=>{
    const nodes={
      'select.lobby.map':{value:arena,enabled:peer===host},
      'panel.lobby.arena':{value:arena},
    };
    assert(!ready({nodes:{...nodes,'badge.lobby.map_syncing':{}}}));
    assert(!ready({nodes:{...nodes,'panel.lobby.arena':{value:'Cinder Rail'}}}));
    assert(ready({nodes}));
    checked++;
    return {nodes};
  };
  await selectSharedArena({host,guest,arena,until});
  assert.equal(checked,2);
  assert.deepEqual(actions,[{Select:{id:'select.lobby.map',option:arena}}]);
  await checkSharedArena({host,guest,arena});
  guest.game=async ()=>({...match,level_hash:'bb'});
  await assert.rejects(checkSharedArena({host,guest,arena}), /different terrain/);
});

test('network summaries use the trail of the active play style',()=>{
  const result={live:true,live_hashes:91,live_hash:'10920:ab',hashes:0,hash:null};
  assert.equal(peerResult(result),'91 live checkpoints, last 10920:ab');
  assert.equal(peerResult({live:false,hashes:8,hash:'ab'}),'8 turns, hash ab');
});

test('a jump can land at the Anvil and a late release can walk past it', async () => {
  const at = (x, nearest_station = null) => ({player_pos: [x, 235], nearest_station});
  const arrived = at(151, 'crafting');
  assert.equal(await approachAnvil(arrived, () => assert.fail('already there')), arrived);
  const keys = [];
  const result = await approachAnvil(at(190), async (key, stop) => {
    keys.push(key);
    if (keys.length === 1) {
      assert(!stop(at(180)));
      assert(stop(at(160, 'crafting')));
      return at(103);
    }
    assert(!stop(at(104)));
    assert(stop(at(117, 'crafting')));
    return arrived;
  });
  assert.deepEqual(keys, ['KeyA', 'KeyD']);
  assert.equal(result, arrived);
  await assert.rejects(approachAnvil(at(72), async (_, stop) => {
    assert(stop(at(180)), 'release after crossing even when no station was sampled');
    return at(72);
  }), /Could not stop/);
});

test('checkLiveHud fails clearly if the player is eliminated or knocked out before the spell-bar check', () => {
  const view = { width: 844, height: 390, safeArea: { left: 0, top: 0, right: 0, bottom: 0 } };
  const bar = (heading, lives = '4 lives', timer = '1:30') => ({
    'hud.banner.turn': { value: heading, bounds: { x: 260, y: 6, w: 180, h: 24 } },
    'hud.timer.turn': { value: timer, bounds: { x: 448, y: 6, w: 60, h: 24 } },
    'hud.round.counter': { value: lives, bounds: { x: 516, y: 6, w: 64, h: 24 } },
  });
  const spell = (value = 'ready') => ({
    value,
    tooltip: { summary: 'Every turn · 1.5s live · Peak hit 24 · 18px', chips: ['10 pts'] },
  });
  const dock = Object.fromEntries([
    ['hud.dock.spells', { bounds: { x: 180, y: 330, w: 480, h: 48 } }],
    ...Array.from({ length: 7 }, (_, i) => ['btn.hud.spell.' + i, spell(i === 3 ? '2 seconds' : 'ready')]),
    ['btn.hud.utility', { value: 'ready', tooltip: { summary: 'Cooldown 8s', chips: [] } }],
  ]);

  assert.doesNotThrow(() => checkLiveHud({ layout: 'compact_touch', nodes: { ...bar('Live Trial'), ...dock } }, view));
  assert.throws(
    () => checkLiveHud({ layout: 'compact_touch', nodes: bar('Eliminated · Watching', '0 lives', 'SD') }, view),
    /eliminated before the check/,
  );
  assert.throws(
    () => checkLiveHud({ layout: 'compact_touch', nodes: bar('Choose respawn · 7s', '3 lives', '0:42') }, view),
    /knocked out before the check/,
  );
  // Post-91.5 s SD clock check still verifies top-bar bounds even when the idle player was eliminated.
  assert.doesNotThrow(() => checkLiveHud(
    { layout: 'compact_touch', nodes: bar('Eliminated · Watching', '0 lives', 'SD') },
    { ...view, spells: false },
  ));
});
