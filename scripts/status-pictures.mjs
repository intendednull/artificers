// Throwaway: pictures of friends' statuses, first as real friends make them, then with a full
// party that exists only in this page's model. The code in the staged party is made up.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const FAKE = '23456789ABCDE';
export async function statusPictures({ me, others, hit, until, openParty, enterPractice, frames, dir, tag, mobile }) {
  await mkdir(dir, { recursive: true });
  const picture = async name => {
    await frames(me, 25);
    const { data } = await me.send('Page.captureScreenshot', { format: 'png' });
    await writeFile(join(dir, `${tag}-${name}.png`), Buffer.from(data, 'base64'));
  };
  const [crafter, trainee] = others;
  await hit(crafter, 'station.hub.crafting');
  await enterPractice(trainee);
  await new Promise(r => setTimeout(r, 6000));
  await picture('real-lab');

  const list = (await me.snap()).nodes['list.party.members'].value.split(' · ').map(s =>
    s.match(/^(?:\[Leader\] )?(.+?)( \(You\))? \[[^\]]+\]$/));
  const mine = list.findIndex(m => m[2]) + 1;
  const stage = async count => {
    const doing = ['InLab', { AtStation: 1 }, 'InPractice', 'InMatch', 'Watching', { AtStation: 2 }, 'ReadingSummary', 'Away'];
    const extra = ['WindwardWayfarer', 'MoonlitWanderers', 'Mara', 'WWWWWWWWWWWWWWWW', 'Sol'];
    let k = 1;
    const members = Array.from({ length: count }, (_, i) => {
      const presence = i + 1 === mine ? 'InLab' : doing[k++];
      return { id: i + 1, name: list[i]?.[1] ?? extra[i - 3], presence, online: presence !== 'Away' };
    });
    const state = { code: FAKE, leader: mine, members, open: true, members_can_launch: true, lab: null, practice: null,
      game: null, watchable: false, live_watch: null };
    await me.eval(`window.__artificers_ui.act(${JSON.stringify(JSON.stringify({ Party: { State: state } }))})`);
  };
  await stage(8);
  await picture('staged-lab');
  await openParty(me);
  await stage(5);
  await picture('staged-party-5');
  await stage(8);
  await picture('staged-party-8');
  await hit(me, 'btn.party.close');
  await stage(8);
  if (!(await me.snap()).open_modals.length) await hit(me, 'station.hub.simulator');
  await stage(8);
  await picture('staged-simulator');
  await hit(me, 'btn.hub.back');
  if (!mobile) {
    await hit(me, 'station.hub.crafting');
    await stage(8);
    await picture('staged-anvil');
  }
}
