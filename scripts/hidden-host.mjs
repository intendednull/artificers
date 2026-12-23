// A P2P host in another tab still plays its bots' turns (`ui-walk.mjs --p2p --hidden-host`).
// Two people and two bots, the Easy Bot and the Tactical Bot. Both people pass. As soon as the
// host's own turn is over, another tab covers the host's, so the browser itself stops its frames
// and slows its timers down. The guest must see both bots finish their turns well before the room
// would forfeit them, and both pages must agree once the host is back.
import assert from 'node:assert/strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/** The room forfeits a bot's turn after about 80 s, and its Action clock is 20 s. */
const LIMIT_MS = 15_000;

export async function walkHiddenHost({host, guest, send, checkDeadline, log}) {
  const state = (p) => p.game('state');
  const pass = async (p) => {
    const st = await state(p);
    if (st.phase === 'Action' && st.driver === 'human') await p.game('act', {steps: ['end_turn']});
    return st;
  };
  const bots = [2, 3];
  // The host has had its turn, and a bot is next.
  let hosts = false;
  for (; ;) {
    checkDeadline('waiting for the host to pass');
    const st = await pass(host);
    await pass(guest);
    hosts ||= st.active_seat === 0;
    if (hosts && st.active_seat !== 0) break;
    await sleep(50);
  }
  const {targetInfo} = await send('Target.getTargetInfo', {}, host.sid);
  const cover = await send('Target.createTarget', {url: 'about:blank', browserContextId: targetInfo.browserContextId}, '');
  await send('Target.activateTarget', {targetId: cover.targetId}, '');
  await sleep(500);
  assert.equal(await host.eval('document.visibilityState'), 'hidden', 'the host is hidden');
  await host.eval(`(() => { window.__drawn = 0; const f = () => { window.__drawn++; requestAnimationFrame(f); }; requestAnimationFrame(f);
    window.__woken = 0; setInterval(() => { window.__woken++; }, 50); })()`);
  const hid = Date.now();
  const turns = new Map();
  for (; ;) {
    checkDeadline('the hidden host\'s bots');
    const st = await pass(guest);
    assert(!st.outcome, 'the match ended early');
    if (st.phase === 'Action' && bots.includes(st.active_seat)) {
      const t = turns.get(st.turn) ?? {seat: st.active_seat, from: Date.now(), casts: st.cast_seq};
      t.to = Date.now();
      turns.set(st.turn, t);
      assert(t.to - t.from < LIMIT_MS, `turn ${st.turn}: the bot in seat ${t.seat} still stands after ${t.to - t.from} ms, ${st.ticks_left} ticks left`);
    } else for (const t of turns.values()) t.cast ??= st.cast_seq > t.casts;
    if (st.active_seat === 0 && turns.size) break;
    await sleep(50);
  }
  const [drawn, woken] = await host.eval('[window.__drawn, window.__woken]');
  log(`host hidden for ${Date.now() - hid} ms: ${drawn} frames drawn, its 50 ms timer ran ${woken} times`);
  for (const [turn, t] of turns) log(`turn ${turn}, seat ${t.seat}: the bot's Action took ${t.to - t.from} ms, ${t.cast ? 'cast' : 'no cast'}`);
  assert(drawn <= 1, 'the browser drew no frames while hidden');
  assert.equal(new Set([...turns.values()].map((t) => t.seat)).size, 2, 'both bots had a turn');
  await sleep(1000);
  assert.equal((await state(guest)).active_seat, 0, 'the host\'s own turn waits');

  await send('Target.activateTarget', {targetId: targetInfo.targetId}, '');
  await send('Target.closeTarget', {targetId: cover.targetId}, '');
  // Play on until both have the hash of the same later turn.
  const start = (await state(guest)).hashes;
  for (const end = Date.now() + 60_000; ;) {
    const [h, g] = [await pass(host), await pass(guest)];
    if (h.hashes === g.hashes && g.hashes > start) {
      assert.equal(h.hash, g.hash, 'both pages play the same match');
      log(`host back: both agree on turn hash ${g.hash} (${g.hashes} turns)`);
      return;
    }
    assert(Date.now() < end, `never in step again: ${h.hashes} and ${g.hashes}`);
    await sleep(50);
  }
}
