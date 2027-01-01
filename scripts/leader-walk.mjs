// Throwaway pictures (branch wip/storm-and-usurp-*): the finale menu, an Usurp match from lobby to summary, and the
// places around the hidden "Host Serverless P2P" button.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export async function walkLeader({ui, send, evaluate, runStep, synced, W, H, shotDir, log}) {
  const shot = async (name) => {
    await synced();
    await synced();
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, `${W}x${H}-${name}.png`), Buffer.from(data, 'base64'));
    log(`picture ${name}`);
  };
  const click = (id) => runStep({do: 'click', id});
  const settled = () => runStep({wait: {settled: true}});
  const noP2p = async (where) => {
    const {nodes} = await ui('snapshot');
    assert(!nodes['btn.create.p2p_host'], `${where}: the button is there`);
    for (const [id, n] of Object.entries(nodes))
      for (const t of [n.label, n.value, n.error_text, n.tooltip?.summary])
        assert(!/p2p|serverless/i.test(t ?? '') || id === 'btn.join.p2p_join', `${where}: ${id} says ${t}`);
  };
  const box = async (ids) => {
    const {nodes} = await ui('snapshot');
    for (const id of ids) log(`${id} ${JSON.stringify(nodes[id]?.bounds ?? null)}`);
  };

  // Create Room, before and after the server could not be reached (there is none here).
  await click('station.hub.simulator');
  await click('btn.title.create_room');
  await noP2p('create room');
  await shot('01-create-room');
  await box(['modal.lobby_create', 'readout.create.mode', 'btn.create.confirm', 'btn.create.cancel']);
  await click('btn.create.confirm');
  for (let i = 0; i < 400; i++) {
    if ((await ui('snapshot')).nodes['err.create.server_failed']) break;
    await ui('cmd', {advance: 100});
    await new Promise((r) => setTimeout(r, 50));
  }
  const {nodes} = await ui('snapshot');
  log(`message: ${nodes['err.create.server_failed']?.label}`);
  assert(nodes['err.create.server_failed'] && nodes['btn.create.retry'], 'no message after a failed room');
  await noP2p('create room, failed');
  await shot('02-create-room-failed');
  await click('btn.create.cancel');

  await click('station.hub.simulator');
  await click('btn.title.join_room');
  assert((await ui('snapshot')).nodes['btn.join.p2p_join'].enabled, 'joining a P2P host stays');
  await shot('03-join-room');
  await click('btn.join.cancel');

  // The lobby.
  await click('station.hub.simulator');
  await click('btn.title.quick_duel');
  await settled();
  await runStep({do: 'select', id: 'select.lobby.play_style', option: 'Usurp'});
  await settled();
  for (let i = 0; i < 2; i++) { await click('btn.lobby.add_bot'); await settled(); }
  await noP2p('lobby');
  await shot('04-lobby-usurp');
  await box(['select.lobby.play_style', 'select.lobby.map', 'btn.lobby.toggle_rules']);
  await click('select.lobby.play_style');
  await shot('05-lobby-play-styles');
  await runStep({do: 'select', id: 'select.lobby.play_style', option: 'Usurp'});
  await click('btn.lobby.toggle_rules');
  await runStep({expect: {node: 'select.lobby.sudden_death', value: 'Rising Lava Tide'}});
  await shot('06-match-rules');
  const options = (await ui('options', 'select.lobby.sudden_death')).map((o) => o.label);
  assert.deepEqual(options, ['Rising Lava Tide', 'Alchemical Storm', 'Ceiling Collapse', 'Runic Meltdown', 'Off']);
  await click('select.lobby.sudden_death');
  await shot('07-match-rules-finale-menu');
  await runStep({do: 'select', id: 'select.lobby.sudden_death', option: 'Alchemical Storm'});
  await settled();
  await shot('08-match-rules-storm');
  await runStep({do: 'select', id: 'select.lobby.sudden_death', option: 'Rising Lava Tide'});
  await settled();
  await click('btn.lobby.toggle_rules');

  // The match.
  await click('btn.lobby.toggle_ready');
  await click('btn.lobby.start_match');
  await settled();
  await runStep({expect: {screen: 'screen.match_hud', modals: []}});
  await ui('cmd', {advance: 3000});
  await shot('09-hud');
  await click('btn.hud.pause');
  await noP2p('pause');
  await shot('10-pause');
  await click('btn.pause.resume');
  let crown = false;
  for (let i = 0; i < 700; i++) {
    const snap = await ui('snapshot');
    if (snap.open_modals.includes('modal.post_match')) {
      await ui('cmd', {advance: 1500});
      await shot('12-summary');
      const text = (id) => snap.nodes[id]?.value ?? snap.nodes[id]?.label;
      log(`summary: ${text('readout.post.winner')} / ${text('readout.post.why')}`);
      if (snap.nodes['btn.post.watch_replay']?.enabled) {
        await click('btn.post.watch_replay');
        await ui('cmd', {advance: 1500});
        await shot('13-replay');
      }
      return crown ? 1 : 0;
    }
    if (!crown && [0, 1, 2, 3].some((n) => snap.nodes[`hud.artificer.${n}.lives`]?.selected)) {
      crown = true;
      await shot('11-hud-crown');
    }
    await ui('cmd', {advance: 500});
  }
  throw Error('the match never ended');
}
