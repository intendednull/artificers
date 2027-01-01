// A real local match. Only the model clock is manual. Capture callouts
// by their content, so a change in the map clock cannot shift the pictures.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export async function walkStorm({ui, send, evaluate, runStep, synced, shotDir}) {
  const live = process.env.STORM_TURNS !== '1';
  const mode = process.env.LIVE_MODE ?? 'Live Trial';
  // In Usurp an idle player has three lives, and alone against one bot loses them before the storm.
  const bots = Number(process.env.STORM_BOTS ?? (live && mode === 'Usurp' ? 3 : 1));
  const shots = new Set();
  const game = () => evaluate('window.__artificers_game.state()');
  const shot = async (name, s) => {
    if (shots.has(name)) return;
    shots.add(name);
    console.log('storm', name, s.tick, s.round, s.storm_ticks);
    if (shotDir) {
      await synced();
      await synced();
      const {data} = await send('Page.captureScreenshot', {format: 'png'});
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, name + '.png'), Buffer.from(data, 'base64'));
    }
  };
  const click = id => ({do: 'click', id});
  const select = (id, option) => ({do: 'select', id, option});
  const ready = {wait: {settled: true}};
  for (const step of [
    click('station.hub.simulator'), click('btn.title.quick_duel'), ready,
    select('select.lobby.map', process.env.STORM_MAP ?? 'Gallows Bridges'), ready,
    ...(live ? [select('select.lobby.play_style', mode), ready] : []),
    ...Array.from({length: bots - 1}, () => [click('btn.lobby.add_bot'), ready]).flat(),
    click('btn.lobby.toggle_rules'),
    {expect: {node: 'select.lobby.sudden_death', value: 'Rising Lava Tide'}},
    select('select.lobby.sudden_death', 'Alchemical Storm'), ready,
    {expect: {node: 'select.lobby.sudden_death', value: 'Alchemical Storm'}},
    ...(!live ? [select('select.lobby.sd_round', 'Round 6'), ready] : []),
    click('btn.lobby.toggle_rules'), click('btn.lobby.toggle_ready'), click('btn.lobby.start_match'), ready,
    {expect: {screen: 'screen.match_hud', modals: []}},
  ]) await runStep(step);

  const next = live ? 'Next: ' : 'Next round: ';
  const warnings = new Map([[next + 'acid rain','01-acid'], [next + 'oil and lightning','02-oil'],
    [next + 'ember meteors','04-embers'], ['The sky picks the highest','06-highest']]);
  let passed = -1, rematches = 0;
  for (let i = 0; i < 900; i++) {
    const s = await game();
    if (s.outcome || !s.running) {
      if (shots.size || rematches === 3) break;
      // Everybody fell before the first forecast. The rematch keeps the rules and the bots.
      rematches++;
      console.log('storm: over before the storm at tick', s.tick, 'rematch', rematches);
      for (let n = 0; n < 60 && !(await ui('snapshot')).nodes['btn.post.rematch']?.enabled; n++) {
        await ui('cmd', {advance: 250});
        await synced();
      }
      for (const step of [click('btn.post.rematch'), ready,
        {expect: {screen: 'screen.lobby_room', modals: []}},
        click('btn.lobby.toggle_ready'), click('btn.lobby.start_match'), ready,
        {expect: {screen: 'screen.match_hud', modals: []}},
      ]) await runStep(step);
      passed = -1;
      continue;
    }
    const snap = await ui('snapshot');
    const alert = snap.nodes['hud.toast.callout']?.label;
    const age = s.storm_ticks;
    if (warnings.has(alert)) {
      const box = snap.nodes['hud.toast.callout'].bounds;
      await shot(warnings.get(alert), s);
      if (box) console.log('warning box', JSON.stringify(box));
    }
    if (age >= 600 && age < 1020 && age % 105 > 10 && age % 105 < 60) await shot('03-rails', s);
    if (age >= 1020 && age < 1440 && age % 105 > 10 && age % 105 < 60) await shot('05-landing', s);
    if (age >= 2700) {
      await shot('07-target', s);
      break;
    }
    if (!live && s.phase === 'Action' && s.driver === 'human' && passed !== s.turn) {
      passed = s.turn;
      await evaluate("window.__artificers_game.act({steps:['end_turn']})");
    }
    await ui('cmd', {advance: age == null ? (live ? 1000 : 500) : 300});
  }
  assert(shots.has('01-acid'), 'the opening forecast was never visible');
  return [...shots];
}
