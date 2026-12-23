// The guest's network stands still for 7.8 s in its own turn, then delivers everything at once
// (`ui-walk.mjs --e2e --stall`): just short of the silence after which the page reconnects. The
// room used to refuse part of it, and the turn stood still for up to half a minute.
import assert from 'node:assert/strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const STALL_MS = 7_800;

export async function walkStall({host, guest, proxy, checkDeadline, consoleErrors, log}) {
  // The next turn of the guest, from its first second; the host passes its own.
  const myTurn = async (after) => {
    let passed = -1;
    for (; ; await sleep(50)) {
      checkDeadline('the guest\'s turn');
      const [h, g] = await Promise.all([host.game('state'), guest.game('state')]);
      assert(!h.outcome, 'the match ended early');
      if (g.driver === 'human' && g.phase === 'Action' && g.turn > after) return g;
      if (h.driver === 'human' && h.phase === 'Action' && h.turn > passed) {
        passed = h.turn;
        await host.game('act', {steps: ['end_turn']});
      }
    }
  };
  const casts = () => Promise.all([host, guest].map(async (p) => (await p.game('state')).cast_seq));

  let turn = -1;
  for (const cast of [false, true]) {
    turn = (await myTurn(turn)).turn;
    const before = await casts();
    await sleep(500);
    proxy.stall(true);
    const back = Date.now() + STALL_MS;
    if (cast) {
      await sleep(back - Date.now() - 1_000);
      const r = await guest.game('act', {steps: [{cast: {slot: 1, aim_deg: 60, power: 0.8, retreat: 'stay'}}]});
      assert(!r.error, r.error);
    }
    await sleep(back - Date.now());
    const held = await guest.game('state');
    proxy.stall(false);
    // Back in play: the turn's clock moves again, or the turn is over.
    let dead;
    for (; ; await sleep(20)) {
      const g = await guest.game('state');
      if (g.turn > turn || g.phase !== held.phase || g.ticks_left < held.ticks_left - 12) { dead = Date.now() - back; break; }
      assert(Date.now() - back < 60_000, 'the turn never went on');
    }
    if (!cast) await guest.game('act', {steps: ['end_turn']});
    // The room's word on the turn, on both pages.
    let over;
    for (; ; await sleep(50)) {
      const now = await Promise.all([host.game('state'), guest.game('state')]);
      if (now.every((s) => s.hashes > turn)) { over = Date.now() - back; break; }
      assert(Date.now() - back < 90_000, 'the turn never ended');
    }
    const after = await casts(), g = await guest.game('state');
    log(`stall ${cast ? 'with a cast' : 'while aiming'}: clock at ${held.ticks_left} ticks when the network came back, moving after ${dead} ms, ` +
      `turn settled after ${over} ms, casts seen ${after.map((n, i) => n - before[i])}, reconnects ${g.reconnects}`);
    assert(dead < 1_500, `the turn stood still for ${dead} ms`);
    assert(over < 15_000, `the turn took ${over} ms to settle`);
    assert.deepEqual(after.map((n, i) => n - before[i]), cast ? [1, 1] : [0, 0], 'a cast happens once, on both pages');
    assert.equal(g.reconnects, 0, 'on the same connection');
  }
  assert.deepEqual(consoleErrors, []);
  console.log('stall: PASS');
  return 0;
}
