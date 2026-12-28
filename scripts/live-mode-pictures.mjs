// Throwaway: the choice between the Live modes and the name on the HUD, on one real page.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function liveModePictures({ me, hit, until, frames, gesture, mouse, dir }) {
  const mode = 'Crown Hunt';
  await mkdir(dir, { recursive: true });
  const picture = async name => {
    await frames(me, 12);
    const { data } = await me.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(dir, `mode-${name}.png`), Buffer.from(data, 'base64'));
  };
  const choose = async (select, name) => {
    await hit(me, select);
    const find = `window.__artificers_ui.options('${select}').find(o=>o.label===${JSON.stringify(mode)})?.rect`;
    const b = await until('option ' + mode, () => me.eval(find));
    await picture(name);
    const x = b.x + b.w / 2, y = b.y + b.h / 2;
    if (me.touch) await gesture(me, { x, y });
    else {
      await mouse(me, 'mouseMoved', x, y);
      await frames(me);
      await mouse(me, 'mousePressed', x, y);
      await mouse(me, 'mouseReleased', x, y);
    }
    await until(mode + ' chosen', async () => (await me.snap()).nodes[select]?.value === mode);
  };
  await hit(me, 'station.hub.simulator');
  await hit(me, 'btn.title.create_room');
  await choose('select.create.mode', '1-create-list');
  await picture('2-create-chosen');
  // Fails if the new lobby shows any error, even for a moment.
  await hit(me, 'btn.create.confirm');
  await until('lobby in the chosen mode', async () => {
    const s = await me.snap();
    return s.active_screen === 'screen.lobby_room' && s.nodes['select.lobby.play_style']?.value === mode;
  }, 20000);
  for (let i = 0; i < 2; i++) await hit(me, 'btn.lobby.add_bot');
  await until('three seats', async () => (await me.snap()).nodes['list.lobby.players']?.value?.startsWith('3/'));
  await picture('3-lobby');
  await choose('select.lobby.play_style', '4-lobby-list');
  await hit(me, 'btn.lobby.toggle_ready', s => s.nodes['btn.lobby.toggle_ready']?.selected);
  await hit(me, 'btn.lobby.start_match');
  await until('the mode on the HUD', async () => (await me.snap()).nodes['hud.banner.turn']?.value === mode, 30000);
  await picture('5-hud');
  // Give up while two bots play on, keep watching, and wait for the real result.
  await hit(me, 'btn.hud.pause');
  await hit(me, 'btn.pause.forfeit');
  await hit(me, 'btn.forfeit.confirm');
  const winner = async () => (await me.snap()).nodes['readout.post.winner']?.value;
  await until('the summary', winner, 10000);
  console.log('gave up:', await winner());
  if (await winner() !== 'You gave up · the match goes on') throw Error('unexpected summary');
  await picture('6-gave-up');
  await hit(me, 'btn.post.rematch');
  await until('watching', async () => { const s = await me.snap(); return !s.open_modals.length && s.nodes['btn.hud.leave']; });
  const seen = await me.snap();
  console.log('watching:', seen.nodes['hud.banner.turn']?.value, '| dock', !!seen.nodes['hud.dock.spells']);
  await picture('7-keep-watching');
  // The page comes back as the same player, only to watch.
  await me.send('Page.reload', {});
  await new Promise(done => setTimeout(done, 1500));
  const back = async () => { try { return await winner(); } catch { return null; } };
  await until('the summary after a reload', back, 90000);
  console.log('after a reload:', await winner());
  if (await winner() !== 'You gave up · the match goes on') throw Error('unexpected summary after a reload');
  await picture('8-reloaded');
  await hit(me, 'btn.post.rematch');
  await until('watching again', async () => { const s = await me.snap(); return !s.open_modals.length && s.nodes['btn.hud.leave']; });
  const again = await me.snap();
  console.log('watching again:', again.nodes['hud.banner.turn']?.value, '| dock', !!again.nodes['hud.dock.spells']);
  if (again.nodes['hud.banner.turn']?.value !== 'Watching · ' + mode || again.nodes['hud.dock.spells']) throw Error('not only watching');
  await picture('9-watching-again');
  const from = Date.now();
  await until('the real result', winner, 420000);
  console.log(`result after ${Math.round((Date.now() - from) / 1000)} s:`, await winner());
  if (/gave up/.test(await winner())) throw Error('still the old summary');
  await picture('10-result');
}
