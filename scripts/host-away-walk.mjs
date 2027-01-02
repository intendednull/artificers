// Measures what happens to a lobby while its host's page is hidden, closed or reloaded. Two real pages on two
// local relays; another tab covers the host's, so the browser itself stops its frames. Only writes down what it
// sees. Used by relay-e2e.mjs with HOST_AWAY=present:<s>|alone:<joins at s>:<back at s>|closed|reload.
import assert from 'node:assert/strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const val = (s, id) => s.nodes[id]?.value;

function brief(s) {
  const n = s.nodes ?? {};
  const rows = [0, 1, 2, 3, 4, 5].filter((i) => n[`btn.lobby.team.${i}`])
    .map((i) => `${n[`btn.lobby.team.${i}`].label}:${n[`badge.lobby.ready.${i}`]?.selected ? 'ready' : 'not ready'}`);
  const start = n['btn.lobby.start_match'];
  const notes = Object.entries(n).filter(([k]) => /^(toast|err)\./.test(k)).map(([k, x]) => `${k}=${x.error_text ?? x.label}`);
  return JSON.stringify({screen: s.active_screen, modals: s.open_modals, rows, host_buttons: !!start, start_enabled: !!start?.enabled,
    dropped: n['badge.lobby.peer_dropped']?.label, transport: (val(s, 'badge.lobby.transport') ?? '').replace(/\d+ ms/, 'N ms'),
    map: val(s, 'select.lobby.map'), finale: val(s, 'select.lobby.sudden_death'), notes});
}

export async function walkHostAway({what, openPage, until, send, checkDeadline, log}) {
  const [kind, a, b] = what.split(':');
  const host = await openPage('host');
  const guest = await openPage('guest');
  let zero = Date.now();
  const at = () => ((Date.now() - zero) / 1000).toFixed(1).padStart(6);
  const last = {};
  async function look(p) {
    const now = brief(await p.snap());
    if (last[p.name] !== now) console.log(`${at()} s ${p.name}: ${now}`);
    last[p.name] = now;
    return JSON.parse(now);
  }
  async function watch(pages, secs, stop = () => false) {
    for (const end = Date.now() + secs * 1000; Date.now() < end; await sleep(200)) {
      checkDeadline('watching');
      for (const p of pages) if (stop(await look(p))) return true;
    }
    return false;
  }
  await host.clickReal('station.hub.simulator');
  await host.clickReal('btn.title.create_room');
  await host.type('input.create.player_name', 'Mara');
  await host.click('btn.create.confirm');
  const code = val(await until(host, 'the lobby', 20, (s) => s.active_screen === 'screen.lobby_room'), 'badge.lobby.room_code');
  await until(host, 'a map', 20, (s) => (val(s, 'select.lobby.map') ?? '—') !== '—');
  await guest.clickReal('station.hub.simulator');
  await guest.clickReal('btn.title.join_room');
  const join = async () => {
    await guest.type('input.join.player_name', 'Ben');
    await guest.type('input.join.room_code', code);
    await guest.click('btn.join.confirm');
    await watch([guest], 8, (s) => s.screen === 'screen.lobby_room');
  };
  const ready = async (p, i) => {
    await p.click('btn.lobby.toggle_ready');
    await until(p, 'ready', 20, (s) => s.nodes[`badge.lobby.ready.${i}`]?.selected);
  };
  if (kind !== 'alone') {
    await join();
    await ready(guest, 1);
    await ready(host, 0);
    await until(host, 'start', 20, (s) => s.nodes['btn.lobby.start_match']?.enabled);
  }
  await look(host);
  await look(guest);

  const {targetInfo} = await send('Target.getTargetInfo', {}, host.sid);
  zero = Date.now();
  if (kind === 'closed') {
    log('the host closes the tab');
    await send('Target.closeTarget', {targetId: targetInfo.targetId}, '');
    let pressed = false;
    await watch([guest], 150, (s) => {
      if (s.start_enabled && !pressed) { pressed = true; log('the other one presses Start Match'); void guest.click('btn.lobby.start_match'); }
      return s.rows.length === 1;
    });
    return 0;
  }
  if (kind === 'reload') {
    log('the host reloads the page');
    await send('Page.reload', {}, host.sid);
    await watch([guest], 4);
    while (!(await host.eval('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false))) {
      checkDeadline('reload');
      await look(guest);
      await sleep(200);
    }
    await watch([host, guest], 10);
    return 0;
  }

  const cover = await send('Target.createTarget', {url: 'about:blank', browserContextId: targetInfo.browserContextId}, '');
  await send('Target.activateTarget', {targetId: cover.targetId}, '');
  await sleep(300);
  assert.equal(await host.eval('document.visibilityState'), 'hidden', 'the page is hidden');
  log('the host is in another tab');
  const wait = async (until_s) => { while (Date.now() - zero < until_s * 1000) { checkDeadline('hidden'); await sleep(200); } };
  if (kind === 'alone') {
    await wait(Number(a));
    log('a friend follows the link');
    await join();
    await watch([guest], Number(b) - (Date.now() - zero) / 1000);
  } else {
    let changed = false;
    while (Date.now() - zero < Number(a) * 1000) {
      const s = await look(guest);
      if (s.host_buttons && !changed) {
        changed = true;
        // Something only a host can change. Is it still so when the first host is back?
        await guest.click('btn.lobby.toggle_rules');
        await guest.act({Select: {id: 'select.lobby.sudden_death', option: 'Off'}});
      }
      checkDeadline('hidden');
      await sleep(200);
    }
  }
  await send('Target.activateTarget', {targetId: targetInfo.targetId}, '');
  await send('Target.closeTarget', {targetId: cover.targetId}, '');
  log('the host is back');
  await watch([host, guest], 15);
  await host.click('btn.lobby.toggle_rules').catch(() => {});
  await watch([host, guest], 2);
  log(`sockets of the host: ${JSON.stringify(await host.eval('window.__closes'))}`);
  return 0;
}
