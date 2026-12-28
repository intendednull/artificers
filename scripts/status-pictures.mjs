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
  const extra = ['WindwardWayfarer', 'MoonlitWanderers', 'Mara', 'WWWWWWWWWWWWWWWW', 'Sol', 'Ada', 'Skyglass'];
  const stage = async (count, doing, real = false) => {
    let k = 0, e = 0;
    const members = Array.from({ length: count }, (_, i) => {
      if (i + 1 === mine) return { id: mine, name: list[i][1], presence: 'InLab', online: true };
      const presence = doing[k++];
      return { id: i + 1, name: real && list[i] ? list[i][1] : extra[e++], presence, online: presence !== 'Away' };
    });
    const state = { code: FAKE, leader: mine, members, open: true, members_can_launch: true, lab: null, practice: null,
      game: null, watchable: false, live_watch: null };
    await me.eval(`window.__artificers_ui.act(${JSON.stringify(JSON.stringify({ Party: { State: state } }))})`);
  };
  const all = [{ AtStation: 1 }, 'InPractice', 'InMatch', 'Watching', { AtStation: 2 }, 'ReadingSummary', 'Away'];
  await openParty(me);
  await picture('real-party');
  await stage(4, ['InPractice', 'Watching', 'ReadingSummary']);
  await picture('staged-party-long-names');
  await stage(8, all);
  await picture('staged-party-8');
  // The walk's own check wants every control in view.
  await stage(2, ['InPractice']);
  await frames(me, 10);
  await hit(me, 'btn.party.close');
  if (!(await me.snap()).open_modals.length) await hit(me, 'station.hub.simulator');
  await stage(4, ['InPractice', 'Watching', 'ReadingSummary']);
  await picture('staged-simulator');
  await hit(me, 'btn.hub.back');
  await stage(8, all, true);
  await picture('staged-lab');
  if (!mobile) {
    await hit(me, 'station.hub.crafting');
    await stage(8, all);
    await picture('staged-anvil');
  }
}
