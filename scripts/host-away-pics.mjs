// Pictures of a lobby whose host or guest is away: two real pages on two local relays. HOST_AWAY_PICS=1 with --e2e.
import assert from 'node:assert/strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const val = (s, id) => s.nodes[id]?.value;
const label = (s, id) => s.nodes[id]?.label;

export async function picturesOfAway({openPage, until, send, checkDeadline, log}) {
  const host = await openPage('host');
  const guest = await openPage('guest');
  await host.clickReal('station.hub.simulator');
  await host.clickReal('btn.title.create_room');
  await host.type('input.create.player_name', 'Mara');
  await host.click('btn.create.confirm');
  const code = val(await until(host, 'the lobby', 20, (s) => s.active_screen === 'screen.lobby_room'), 'badge.lobby.room_code');
  await until(host, 'a map', 20, (s) => (val(s, 'select.lobby.map') ?? '—') !== '—');
  await guest.clickReal('station.hub.simulator');
  await guest.clickReal('btn.title.join_room');
  await guest.type('input.join.player_name', 'Ben');
  await guest.type('input.join.room_code', code);
  await guest.click('btn.join.confirm');
  await until(guest, 'the lobby', 20, (s) => s.active_screen === 'screen.lobby_room');
  for (const [p, i] of [[guest, 1], [host, 0]]) {
    await p.click('btn.lobby.toggle_ready');
    await until(p, 'ready', 20, (s) => s.nodes[`badge.lobby.ready.${i}`]?.selected);
  }
  await until(host, 'start', 20, (s) => s.nodes['btn.lobby.start_match']?.enabled);
  const hide = async (p) => {
    const {targetInfo} = await send('Target.getTargetInfo', {}, p.sid);
    const cover = await send('Target.createTarget', {url: 'about:blank', browserContextId: targetInfo.browserContextId}, '');
    await send('Target.activateTarget', {targetId: cover.targetId}, '');
    return async () => {
      await send('Target.activateTarget', {targetId: targetInfo.targetId}, '');
      await send('Target.closeTarget', {targetId: cover.targetId}, '');
    };
  };
  const notice = 'badge.lobby.peer_dropped', start = 'btn.lobby.start_match', why = 'err.lobby.cannot_start', toast = 'toast.lobby.host_left';

  // A ready guest is away, and the host looks.
  let show = await hide(guest);
  let s = await until(host, 'Ben is away', 20, (n) => label(n, 'badge.lobby.ready.1') === 'Away');
  log(`host sees: ${label(s, notice)} | row ${label(s, 'badge.lobby.ready.1')} | start enabled ${s.nodes[start]?.enabled} | ${s.nodes[why]?.error_text}`);
  assert(!s.nodes[notice], 'said once, beside Start Match');
  assert.equal(s.nodes[start].enabled, false);
  assert.equal(s.nodes[why].error_text, 'Waiting for Ben, who is away');
  await sleep(700);
  await host.shot('1-guest-away-host-looks');
  await show();
  await until(host, 'Ben is back', 20, (n) => n.nodes[start]?.enabled);

  // The host is away, and the guest looks.
  show = await hide(host);
  const hid = Date.now();
  s = await until(guest, 'Mara is away', 20, (n) => !!n.nodes[notice]);
  log(`guest sees: ${label(s, notice)} | row ${label(s, 'badge.lobby.ready.0')} | start there ${!!s.nodes[start]}`);
  assert.equal(label(s, notice), 'Mara is away');
  assert(!s.nodes[start]);
  await sleep(700);
  await guest.shot('2-host-away-guest-looks');
  s = await until(guest, 'the role', 130, (n) => { checkDeadline('the role'); return !!n.nodes[start]; });
  log(`after ${((Date.now() - hid) / 1000).toFixed(0)} s the guest sees: ${label(s, toast)}`);
  assert.equal(label(s, toast), 'Mara is away · You are the host now');
  await guest.shot('3-guest-is-host');
  await sleep(3_000);
  await show();
  s = await until(guest, 'Mara is back', 20, (n) => !n.nodes[start]);
  log(`guest sees: ${label(s, toast)}`);
  assert.equal(label(s, toast), 'Mara is back and hosts again');
  await guest.shot('4-maker-is-back-guest-looks');
  s = await until(host, 'the host buttons', 20, (n) => !!n.nodes[start]);
  assert.match(label(s, 'btn.lobby.team.0'), /Mara.*\(You\)/);
  await sleep(700);
  await host.shot('5-maker-is-back-host-looks');
  await host.click('btn.lobby.toggle_ready');
  await until(host, 'start', 20, (n) => n.nodes[start]?.enabled);
  await host.click(start);
  for (const p of [host, guest]) await until(p, 'the match', 30, (n) => n.active_screen === 'screen.match_hud');
  console.log('away pictures: PASS');
  return 0;
}
