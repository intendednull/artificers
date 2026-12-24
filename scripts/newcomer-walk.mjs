// Somebody new enters the code of a match that is already running (`ui-walk.mjs --e2e --newcomer`,
// with --live for a Live Trial). The rules let nobody in after the start, thus a third page must
// be told so, stay usable, and leave no trace in the match.
import assert from 'node:assert/strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function walkNewcomer({host, guest, openPage, until, play, code, live, consoleErrors, log}) {
  const both = () => Promise.all([host, guest].map((p) => p.game('state')));
  const start = await both();
  assert(start.every((s) => s.running && !!s.live === live), 'the match runs on both pages');

  const third = await openPage('newcomer');
  await third.clickReal('station.hub.simulator');
  await third.clickReal('btn.title.join_room');
  await third.type('input.join.player_name', 'Circe');
  await third.type('input.join.room_code', code);
  await third.click('btn.join.confirm');
  const told = await until(third, 'the refusal', 20, (s) => Object.keys(s.nodes).some((k) => k.startsWith('err.join.')));
  const error = told.nodes['err.join.in_progress'];
  assert(error, 'told that the match already started');
  const text = error.error_text ?? error.label;
  assert.equal(text, 'That match already started');
  assert.deepEqual(told.open_modals, ['modal.lobby_join'], 'the join form stays open, with the code to correct');
  await third.shot('newcomer-refused');
  assert.equal(await third.eval("localStorage.getItem('artificers.seat.v1')"), null, 'no seat was stored');
  log(`newcomer: told "${text}"`);

  // Not stuck: out of the form, and into a room of their own.
  await third.click('btn.join.cancel');
  await until(third, 'the form to close', 10, (s) => !s.open_modals.length);
  await third.clickReal('station.hub.simulator');
  await third.clickReal('btn.title.create_room');
  await third.type('input.create.player_name', 'Circe');
  await third.click('btn.create.confirm');
  const own = await until(third, 'a room of their own', 20, (s) => s.active_screen === 'screen.lobby_room');
  assert.notEqual(own.nodes['badge.lobby.room_code']?.value, code);
  log('newcomer: opened a room of their own');

  // The match went on, for the same two, and both still agree.
  const want = live ? Number((start[0].live_hash ?? '0:').split(':')[0]) + 240 : start[0].hashes + 2;
  for (const end = Date.now() + 90_000; ; await sleep(150)) {
    if (!live) for (const p of [host, guest]) await play(p, true);
    const now = await both();
    const far = live ? now.every((s) => Number((s.live_hash ?? '0:').split(':')[0]) >= want) : now.every((s) => s.hashes >= want);
    const last = (s) => (live ? s.live_hash : s.hash);
    if (far && last(now[0]) === last(now[1])) {
      assert(now.every((s) => s.reconnects === 0), 'nobody was dropped');
      assert.deepEqual(now.map((s) => s.your_seats), start.map((s) => s.your_seats));
      log(`the match went on: ${live ? `hash ${last(now[0])}` : `${now[0].hashes} turns`} on both pages`);
      break;
    }
    assert(Date.now() < end, `the match stopped: ${JSON.stringify(now.map((s) => [s.hashes, s.live_hash, s.phase]))}`);
  }
  assert.deepEqual(consoleErrors, []);
  console.log('newcomer: PASS');
  return 0;
}
