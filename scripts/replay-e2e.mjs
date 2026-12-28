// Real user gestures, file picker and downloaded ARRP bytes. Never talk to
// a relay. Only our local simulated duel and the archived fixture are used.
import { mkdtemp, readFile, readdir, rmdir, unlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';

export async function replayRoundTrip({ send, ui, synced, runStep, checkLayout, sleep, mobile, repo, fixtureDir, shoot }) {
  const dir = await mkdtemp(join(tmpdir(), 'match-review-'));
  const assert = (condition, detail) => { if (!condition) throw new Error(detail); };
  const snap = async () => {
    await synced();
    const s = await ui('snapshot');
    checkLayout(s);
    return s;
  };
  const click = async id => {
    await runStep({ do: 'click', id });
    return snap();
  };
  const wait = async (predicate, reason, clock = 50) => {
    for (let tries = 0; tries < 150; tries++) {
      await ui('cmd', { advance: clock });
      const s = await ui('snapshot');
      if (predicate(s)) return snap();
      await sleep(10);
    }
    throw new Error(reason);
  };
  const choose = async path => {
    await click('btn.import.replay_file');
    const { result } = await send('Runtime.evaluate', {
      expression: 'document.querySelector(\'input[type=file][accept=".artreplay"]\')',
    });
    assert(result.objectId, 'Choose file did not open the local replay picker');
    await send('DOM.setFileInputFiles', { objectId: result.objectId, files: [path] });
    await send('Runtime.releaseObject', { objectId: result.objectId });
  };
  const viewer = s => s.active_screen === 'screen.replay';
  // Both playable and historical replays need an unobstructed Cast Log
  // or Summary, plus Feedback within the toolbar on every viewport.
  const checkToolbar = s => {
    const [log,feedback,exit] = ['btn.replay.toggle_log','btn.feedback.open','btn.replay.exit']
      .map(id => s.nodes[id]?.bounds);
    assert(log && feedback && exit, 'Missing replay toolbar control');
    const center = r => r.y + r.h/2;
    assert(log.x + log.w <= feedback.x + 1 && feedback.x + feedback.w <= exit.x + 1 &&
           Math.abs(center(log)-center(feedback)) <= 2 && Math.abs(center(feedback)-center(exit)) <= 2,
           'Feedback overlaps or leaves the replay toolbar');
  };
  const openReplays = async () => {
    await click('station.hub.simulator');
    await click('btn.title.replay_import');
  };
  try {
    await send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: dir }, null);
    await send('Page.setInterceptFileChooserDialog', { enabled: true });
    await ui('cmd', { reset: { real: true, relay_down: false, layout: mobile ? 'compact_touch' : 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    assert(!(await ui('snapshot')).open_modals.includes('modal.welcome'),
      'Switching to a temporary replay service asked for a name again');
    // Follow a custom title all the way into the written file. Keep the
    // authored starter path on touch as a second independent case.
    const titleToFind = mobile ? 'Ember Dart' : 'Highwater';
    if (mobile) {
      await click('station.hub.simulator');
      await click('btn.title.quick_duel');
    } else {
      await click('station.hub.crafting');
      await click('btn.craft.add_book');
      await click('tab.craft.spell.0');
      await runStep({do:'type',id:'input.craft.book_name',text:''});
      await runStep({do:'type',id:'input.craft.spell_name',text:titleToFind});
      await click('btn.craft.duel');
    }
    await wait(s => s.active_screen === 'screen.lobby_room', 'Local duel did not open');
    await click('btn.lobby.toggle_ready');
    await click('btn.lobby.start_match');
    await wait(s => s.nodes['hud.phase']?.value === 'action' && s.nodes['hud.banner.turn']?.value === 'Your Turn',
               'Did not get a human action phase', 120);
    // Include a real cast and an unconfirmed retreat interval before conceding.
    if (mobile) {
      await runStep({ do: 'canvas', id: 'canvas.hud.world', op: 'drag_path',
                      path: [[330, 130], [290, 145], [253, 150]] });
    } else {
      await runStep({ do: 'canvas', id: 'canvas.hud.world', op: 'click_at', x: 305, y: 104 });
    }
    await ui('cmd', { advance: 750 });
    const after = await snap();
    if (!after.nodes['btn.post.export_replay']) {
      await click('btn.hud.pause');
      await click('btn.pause.forfeit');
      await click('btn.forfeit.confirm');
    }
    const post = await wait(s => !!s.nodes['btn.post.watch_replay'], 'No completed match to export');
    const log = post.nodes['panel.post.cast_log'].value;
    assert(log.includes(titleToFind), 'The local cast lost its title');
    const modal = await click('btn.post.export_replay');
    assert(modal.nodes['readout.share.code']?.label.includes('names'), 'Export omitted the player-data notice');
    await click('btn.share.replay_file');
    let saved;
    for (let tries = 0; tries < 80 && !saved; tries++) {
      saved = (await readdir(dir)).find(name => name.endsWith('.artreplay'));
      if (!saved) await sleep(30);
    }
    assert(saved, 'Missing .artreplay download');
    const path = join(dir, saved);
    const bytes = await readFile(path);
    assert(bytes.subarray(0,4).toString('ascii') === 'ARRP', 'Replay file lacks the ARRP header');
    assert(bytes.readUInt16LE(4)===2, 'Expected the named replay format');
    await click('btn.share.close');
    await click('btn.post.main_menu');
    await openReplays();
    assert(viewer(await click('btn.import.last_replay')), 'Last match did not reopen');
    await click('btn.replay.exit');
    await openReplays();
    // A truncated file must leave the dialog usable for another selection.
    const broken = join(dir, 'incomplete.artreplay');
    await writeFile(broken, bytes.subarray(0, 9));
    await choose(broken);
    await wait(s => !!s.nodes['err.import.invalid_replay'], 'Missing invalid file feedback');
    await choose(path);
    const opened = await wait(viewer, 'A downloaded replay did not reopen');
    checkToolbar(opened);
    const status = s => s.nodes['readout.replay.status']?.value;
    await ui('cmd', { advance: 1200 });
    assert(status(await snap()) !== status(opened), 'Replay opened but the clock did not move');
    await click('btn.replay.play_pause');
    await runStep({do:'select', id:'slider.replay.timeline', option:'100%'});
    const result = await wait(s => /Finished|Verified|Incomplete|Different/.test(status(s)), 'Replay never reached the end');
    assert(status(result).includes('Verified'), 'A completed duel did not verify all turn hashes');
    const ended = await click('btn.replay.toggle_log');
    assert(ended.nodes['panel.replay.cast_log']?.value === log, 'Scorecard and replay disagree on casts');
    await sleep(1200);
    await shoot('log');
    console.log('replay log', log);
    const builds = await click('btn.replay.builds');
    assert(builds.nodes['panel.replay.cast_log']?.value.includes(titleToFind), 'The build viewer lost the title');
    await click('btn.replay.exit');
    await openReplays();
    if (fixtureDir) {
      // Generated by replay_custom_sizes_preserve_pixels_and_turn_hashes.
      // Force the cell stride, post-processing samplers and mesh to change.
      for (const size of ['256x160', '768x432', '1024x576']) {
        await choose(resolve(fixtureDir, 'glassworks-' + size + '.artreplay'));
        const start = await wait(viewer, 'Failed to open ' + size);
        assert(start.nodes['readout.replay.status']?.label.includes(size), 'Wrong board after loading ' + size);
        await ui('cmd', { advance: 1250 });
        await click('btn.replay.play_pause');
        await runStep({ do:'select', id:'slider.replay.timeline', option:'100%' });
        await wait(s => status(s).includes('Verified'), 'Turn hashes did not verify on ' + size);
        await click('btn.replay.exit');
        await openReplays();
      }
    }
    await choose(join(repo,'tests','replays','legacy','sim18-apothecary.artreplay'));
    const old = await wait(viewer, 'Historical replay summary did not open');
    checkToolbar(old);
    assert(!old.nodes['btn.replay.play_pause'] && status(old).includes('18') && old.nodes['panel.replay.cast_log']?.value.includes('Ember'),
           'The SIM 18 fixture must stay summary only');
    const inspected = await click('btn.replay.builds');
    assert(inspected.nodes['panel.replay.cast_log']?.value.includes('Ignis'), 'The archived spellbooks are missing');
    const title = await click('btn.replay.exit');
    assert(title.active_screen === 'screen.title', 'Replay left the viewer active');
  } finally {
    await send('Page.setInterceptFileChooserDialog', { enabled: false });
    await send('Browser.setDownloadBehavior', { behavior: 'default' }, null);
    for (const name of await readdir(dir)) await unlink(join(dir, name));
    await rmdir(dir);
  }
}
