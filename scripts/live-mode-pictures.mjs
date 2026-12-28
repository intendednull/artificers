// Throwaway: notices in the Lab and in a match, short, usual and as long as they can be.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function liveModePictures({ me, hit, until, frames, dir }) {
  await mkdir(dir, { recursive: true });
  const id = 'toast.party.notice';
  const shot = async name => {
    const { data } = await me.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(dir, `${name}.png`), Buffer.from(data, 'base64'));
  };
  const says = [
    ['1-short', 'Room link copied'],
    ['2-usual', 'Mira opened a room · Return to the Lab to join'],
    ['3-long', 'The match could not start: this map does not fit every player. Pick a map with more spawn points'],
    ['4-longest', Array.from({ length: 8 }, (_, i) => 'Wanderer Mirabel'.slice(0, 15) + (i + 1)).join(' · ')],
  ];
  const all = async where => {
    await frames(me, 12);
    await shot(`${where}-0-without`);
    for (const [name, text] of says) {
      for (let attempt = 1; ; attempt++) {
        await me.eval(`window.__artificers_ui.act({ Party: { Failed: ${JSON.stringify(text)} } })`);
        await frames(me, 4);
        await shot(`${where}-${name}`);
        // It must still have stood there after the picture.
        const { nodes } = await me.snap();
        const box = nodes[id]?.bounds;
        if (box) {
          const over = Object.entries(nodes).filter(([k, n]) => /^(btn|tab|slot|select|input|station|hud|badge|hold)\./.test(k) && n.bounds
            && n.bounds.x < box.x + box.w && box.x < n.bounds.x + n.bounds.w && n.bounds.y < box.y + box.h && box.y < n.bounds.y + n.bounds.h).map(([k]) => k);
          console.log(where, name, JSON.stringify(box), nodes[id].label === text ? 'whole' : 'CUT', '| over', over.join(' ') || 'nothing');
          if (where === 'match') {
            const hint = (await me.game()).cast_hint?.box;
            const hitHint = hint && hint[0] < box.x + box.w && box.x < hint[0] + hint[2] && hint[1] < box.y + box.h && box.y < hint[1] + hint[3];
            const banner = nodes['hud.banner.turn']?.bounds;
            console.log('turn', JSON.stringify(banner), 'hint', JSON.stringify(hint), 'overlap', !!hitHint);
          }
          break;
        }
        if (attempt === 4) throw Error(`${where} ${name}: gone before the picture`);
      }
      await until('the notice is gone', async () => !(await me.snap()).nodes[id], 20000);
    }
  };
  await all('lab');
  await hit(me, 'station.hub.simulator');
  await hit(me, 'btn.title.create_room');
  await hit(me, 'btn.create.confirm');
  await until('the lobby', async () => (await me.snap()).active_screen === 'screen.lobby_room', 20000);
  await hit(me, 'btn.lobby.add_bot');
  await until('two seats', async () => (await me.snap()).nodes['list.lobby.players']?.value?.startsWith('2/'));
  await hit(me, 'btn.lobby.toggle_ready', s => s.nodes['btn.lobby.toggle_ready']?.selected);
  await hit(me, 'btn.lobby.start_match');
  await until('the match', async () => (await me.snap()).active_screen === 'screen.match_hud', 30000);
  await until('the spells', async () => (await me.snap()).nodes['hud.dock.spells'], 60000);
  await new Promise(done => setTimeout(done, 5000));
  await all('match');
}
