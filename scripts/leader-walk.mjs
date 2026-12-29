// The leader of a Live Trial (`ui-walk.mjs --leader`, with --mobile for a phone): a real local trial of an idle player
// and three bots. On every look the crowns on the health cards must match the lives beside them. The first crown and
// every life that changes hands are filmed, the flight and the words over the scorer included.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const SEATS = [0, 1, 2, 3];
const TAKEN = 2; // lives to film

export async function walkLeader({ui, send, evaluate, runStep, synced, touchPath, W, H, shotDir, log}) {
  const shot = async (name) => {
    if (!shotDir || /^(taken|crown)/.test(name)) return;
    await synced();
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, `leader-${name}-${W}x${H}.png`), Buffer.from(data, 'base64'));
  };
  for (const step of [
    {do: 'click', id: 'station.hub.simulator'},
    {do: 'click', id: 'btn.title.quick_duel'},
    {wait: {settled: true}},
    'choose',
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.add_bot'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.add_bot'},
    {wait: {settled: true}},
    {do: 'click', id: 'btn.lobby.toggle_ready'},
    {do: 'click', id: 'btn.lobby.start_match'},
    {wait: {settled: true}},
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) {
    if (step !== 'choose') { await runStep(step); continue; }
    // The last of the play styles, whatever it is called.
    const option = (await ui('options', 'select.lobby.play_style')).at(-1).label;
    log(`play style ${option}`);
    await runStep({do: 'select', id: 'select.lobby.play_style', option});
  }
  const look = async () => {
    const {nodes} = await ui('snapshot');
    const cards = SEATS.map((i) => nodes[`hud.artificer.${i}.lives`]);
    if (cards.some((c) => !c)) return null;
    const lives = cards.map((c) => (c.value === 'Out' ? 0 : [...c.value].length));
    const most = Math.max(...lives);
    const ahead = lives.filter((n) => n === most).length, still = lives.filter((n) => n > 0).length;
    const due = lives.map((n) => n === most && ahead * 2 <= still && lives.some((m) => m > 0 && m < most));
    assert.deepEqual(cards.map((c) => !!c.selected), due, `crowns for lives ${lives}`);
    assert(lives.every((n) => n <= 3), `three lives at most: ${lives}`);
    return {lives, crowned: due.some(Boolean)};
  };
  let before = null, crown = false, taken = 0;
  for (let ms = 0; ms < 300_000 && taken < TAKEN; ms += 100) {
    await ui('cmd', {advance: 100});
    const seen = await look();
    if (!seen) break; // the trial is over
    const {lives, crowned} = seen;
    const got = before && lives.findIndex((n, i) => n > before[i]);
    if (!crown && crowned) {
      crown = true;
      log(`first crown at ${ms / 1000} s, lives ${lives}`);
      await shot('crown');
    }
    if (before && got >= 0) {
      const lost = lives.findIndex((n, i) => n < before[i] && before[i] === Math.max(...before));
      // Several can fall between two looks, so only what always holds.
      assert(lost >= 0 && before[got] < before[lost], `${before} -> ${lives}`);
      taken++;
      log(`seat ${got} took a life from seat ${lost} at ${ms / 1000} s: ${before} -> ${lives}`);
      for (let k = 0; k < 14; k++) {
        await shot(`taken-${taken}-${String(k).padStart(2, '0')}`);
        await ui('cmd', {advance: 100});
        ms += 100;
      }
      before = (await look())?.lives;
      if (!before) break;
      continue;
    }
    before = lives;
  }
  // Pictures only: the end of this real trial, and of its replay.
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const over = async () => (await ui('snapshot')).open_modals.at(-1) === 'modal.post_match';
  for (let ms = 0; ms < 600_000 && !(await over()); ms += 100) await ui('cmd', {advance: 100});
  assert(await over(), 'the trial never ended');
  const end = await ui('snapshot');
  const panel = end.nodes['panel.post.cast_log'];
  const scores = end.nodes['list.post.stats'].value;
  const total = Array.from(scores.matchAll(/\((\d+) indirect\)/g)).reduce((n, m) => n + Number(m[1]), 0);
  log('LOG ' + panel.label);
  log('TOTAL ' + total);
  log('ROWS ' + end.nodes['list.post.stats']?.value);
  for (const l of (end.nodes['panel.post.cast_log']?.value ?? '').split('\n')) if (/ KO/.test(l)) log('CAST ' + l);
  await sleep(600); await shot('end');
  if (W < 700) {
    // The four scores and the log share the modal's scroll area on a short phone.
    // Start in the upper half on the scores, never inside the nested log.
    for (let i = 0; i < 3; i++) {
      await touchPath(Array.from({length: 9}, (_, j) => ({x: W / 2, y: H * .44 - 13 * j})));
      await sleep(300);
      await shot('scores-' + i);
    }
  }
  await runStep({do: 'click', id: 'btn.post.watch_replay'});
  await sleep(1500);
  await runStep({do: 'select', id: 'slider.replay.timeline', option: '100%'});
  const bar = async () => (await ui('snapshot')).nodes['readout.replay.status'];
  for (let i = 0; i < 1200 && !/Verified|Finished|Incomplete|Different/.test((await bar()).value); i++) { await ui('cmd', {advance: 100}); await sleep(50); }
  log('REPLAY ' + JSON.stringify(await bar()));
  await sleep(600); await shot('replay-end');
  await runStep({do: 'click', id: 'btn.replay.toggle_log'});
  await sleep(600); await shot('replay-end-log');
  const replay = (await ui('snapshot')).nodes['panel.replay.cast_log'];
  log('PLAYED ' + replay.label);
  assert(total > 0);
  for (const p of [panel, replay]) assert(p.label.includes(total + ' indirect in scores'));
  await runStep({do: 'select', id: 'slider.replay.timeline', option: '50%'});
  for (let i = 0; i < 500; i++) {
    await ui('cmd', {advance: 50});
    if (!/Seeking|Jumping/.test((await bar()).value)) break;
    await sleep(50);
  }
  await sleep(600); await shot('replay-back');
  log('BACK ' + (await ui('snapshot')).nodes['panel.replay.cast_log'].label);
  return taken;
}
