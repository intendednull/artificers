import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkSharedArena, selectSharedArena } from './arena-e2e.mjs';
import { peerResult } from './p2p-e2e.mjs';
import { approachAnvil, checkPassCasts, readyAndStart, tapTouch } from './walk-input.mjs';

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
