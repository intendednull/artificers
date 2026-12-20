import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkPassCasts, readyAndStart, tapTouch } from './walk-input.mjs';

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
