// Throwaway: a reload after giving up in turns, and a page older than its server, on one real page.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function liveModePictures({ me, hit, until, frames, dir }) {
  await mkdir(dir, { recursive: true });
  const picture = async (name, settle = 12) => {
    if (settle) await frames(me, settle);
    const { data } = await me.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(dir, `next-${name}.png`), Buffer.from(data, 'base64'));
  };
  const node = async id => { try { return (await me.snap()).nodes[id]; } catch { return undefined; } };
  const ready = () => until('the page', () => me.eval('!window.__left && !!window.__artificers_ui?.view()?.synced').catch(() => false), 180000);
  const reload = async () => {
    await me.eval('window.__left = true');
    await me.send('Page.reload', {});
  };
  // An older page names the protocol before this one in its first message.
  await me.send('Page.addScriptToEvaluateOnNewDocument', { source: `
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (localStorage.getItem('qaOld') && this.url.includes('/ws?room=') && ArrayBuffer.isView(data)) {
        const copy = new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice();
        if (!this.__first) { this.__first = true; console.log('hello', copy[0], copy[1]); if (copy[1] === 11) copy[1] = 10; }
        return send.call(this, copy);
      }
      return send.call(this, data);
    };` });
  await hit(me, 'station.hub.simulator');
  await hit(me, 'btn.title.create_room');
  await hit(me, 'btn.create.confirm');
  await until('the lobby', async () => (await me.snap()).active_screen === 'screen.lobby_room', 20000);
  for (let i = 0; i < 2; i++) await hit(me, 'btn.lobby.add_bot');
  await until('three seats', async () => (await node('list.lobby.players'))?.value?.startsWith('3/'));
  await hit(me, 'btn.lobby.toggle_ready', s => s.nodes['btn.lobby.toggle_ready']?.selected);
  await hit(me, 'btn.lobby.start_match');
  await until('the match', async () => (await me.snap()).active_screen === 'screen.match_hud', 30000);
  await new Promise(done => setTimeout(done, 75000));
  await hit(me, 'btn.hud.pause');
  await hit(me, 'btn.pause.forfeit');
  await hit(me, 'btn.forfeit.confirm');
  const winner = async () => (await node('readout.post.winner'))?.value;
  await until('the summary', winner, 10000);
  console.log('gave up:', await winner());
  await picture('1-gave-up');

  await reload();
  const began = Date.now(), seen = [];
  await until('the summary after a reload', async () => {
    let s; try { s = await me.eval('window.__left ? null : window.__artificers_ui?.snapshot()'); } catch { return false; }
    if (!s) return false;
    const now = [s.active_screen, s.open_modals.at(-1) ?? '-', s.nodes['hud.banner.turn']?.value ?? '-', s.nodes['hud.dock.spells'] ? 'spells' : 'no spells'].join(' | ');
    if (seen.at(-1)?.[1] !== now) seen.push([Date.now() - began, now]);
    return s.open_modals.includes('modal.post_match');
  }, 90000);
  await picture('2-reloaded-at-once', 0);
  for (const [ms, what] of seen) console.log('after the reload', ms, 'ms:', what);
  console.log('says:', await winner(), '| numbers', !!await node('list.post.stats'));
  await until('the numbers', () => node('list.post.stats'), 60000);
  console.log('numbers after', Date.now() - began, 'ms');
  await picture('3-reloaded-numbers');

  // The server moves on while this page stays old.
  await me.eval('localStorage.setItem("qaOld", "1")');
  await reload(); await ready();
  await until('the line', () => node('toast.lobby.outdated'), 60000);
  await picture('4-outdated');
  await new Promise(done => setTimeout(done, 9000));
  const line = await node('toast.lobby.outdated'), button = await node('btn.page.reload');
  console.log('nine seconds later:', line?.label, '| button', button?.label, JSON.stringify(button?.bounds));
  if (!line || !button?.enabled) throw Error('the line or its button is gone');
  await picture('5-outdated-later');
  await hit(me, 'station.hub.simulator');
  await hit(me, 'btn.title.create_room');
  console.log('create:', (await node('btn.create.confirm'))?.enabled, '|', (await node('err.create.server_failed'))?.error_text);
  await picture('6-create-room');
  await hit(me, 'btn.create.cancel');
  for (let i = 0; i < 3 && (await me.snap()).open_modals.length; i++) {
    const close = Object.keys((await me.snap()).nodes).find(id => /^btn\..*(close|back|cancel)$/.test(id));
    if (!close) break;
    await hit(me, close);
  }
  await until('the Lab again', () => node('btn.page.reload'));
  await me.eval('localStorage.removeItem("qaOld")');
  await me.eval('window.__left = true');
  await hit(me, 'btn.page.reload').catch(e => console.log('after the tap:', e.message.slice(0, 80)));
  await ready();
  await until('the match after the button', async () => ((await me.snap().catch(() => null))?.open_modals ?? []).includes('modal.post_match'), 90000);
  console.log('after the button:', await winner());
  await picture('7-back');
}
