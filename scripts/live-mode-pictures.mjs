// Throwaway: the choice between the Live modes and the name on the HUD, on one real page.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function liveModePictures({ me, hit, until, frames, gesture, mouse, dir }) {
  const mode = 'Crown Chase';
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
  const seen = new Set();
  await hit(me, 'btn.create.confirm', undefined, () => until('a new lobby without an error', async () => {
    const s = await me.snap();
    const e = s.nodes['err.lobby.cannot_start'];
    const text = e ? JSON.stringify([e.label, e.value, e.error_text]) : 'none';
    if (s.active_screen === 'screen.lobby_room' && !seen.has(text)) { seen.add(text); console.log(`new lobby at ${Date.now() % 100000} ms, error: ${text}`); }
    return s.active_screen === 'screen.lobby_room' && !e;
  }, 20000));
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
}
