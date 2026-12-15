// Run with scripts/ui-walk.mjs --shared-lab [--long] [--shots DIR].
// Three isolated guest profiles and a local relay. The bridges only report
// state. CDP dispatches the same pointer and keyboard events as a player.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { acceptWelcome, countWelcomeContacts } from './welcome-e2e.mjs';
import { installAudit, coverCodes } from './party-e2e.mjs';

const HOME = 'screen.title';
const HUD = 'screen.match_hud';
const POST = 'modal.post_match';
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

// Only explicitly authored messages and allowlisted diagnostics reach the log.
// In particular, neither CDP exception descriptions nor UI text are safe here.
class WalkFailure extends Error {}
function requireState(ok, why) {
  if (!ok) throw new WalkFailure(why);
}

export async function runSharedLab({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H, long }) {
  const contexts = [];
  const pages = [];
  const start = Date.now();
  const deadline = start + (long ? 720 : 540) * 1000;
  const log = text => console.log(`[shared-lab ${((Date.now() - start) / 1000).toFixed(1)}s] ${text}`);
  let stage = 'boot';
  const phase = name => { stage = name; log(name); };

  async function until(why, check, ms = 60000) {
    const limit = Math.min(deadline, Date.now() + ms);
    while (Date.now() < limit) {
      const result = await check();
      if (result) return result;
      await wait(75);
    }
    throw new WalkFailure('Timed out waiting for ' + why);
  }

  // No URLs, names, node values, codes, hashes or raw error messages in failures.
  async function diagnostics(page) {
    const state = await page.shared();
    const { active_screen, open_modals } = await page.snap();
    const id = name => /^(?:screen|modal)\.[a-z_]+$/.test(name) ? name : 'unknown';
    const info = { screen: id(active_screen), modals: open_modals.map(id) };
    if (state) {
      if (['lab', 'practice'].includes(state.kind)) info.kind = state.kind;
      if (['joining', 'seated', 'watching', 'stepped_out', 'failed'].includes(state.status)) {
        info.status = state.status;
      }
      for (const key of ['seat', 'peers', 'epoch', 'tick', 'casts', 'dummy_count', 'snapshot_joins']) {
        info[key] = Number.isSafeInteger(state[key]) ? state[key] : null;
      }
    }
    return info;
  }

  async function shot(page, tag) {
    if (!shotDir) return;
    try {
      const safe = await page.eval(`window.__artificers_ui.view().synced && (${coverCodes})()`);
      if (!safe) return;
      const { data } = await page.send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, 'shared-' + tag + '-' + page.name + '.png'), Buffer.from(data, 'base64'));
    } finally {
      await page.eval("document.querySelectorAll('.party-qa-mask').forEach(m => m.remove())");
    }
  }

  async function open(name, invite, temporary = false) {
    const { browserContextId } = await send('Target.createBrowserContext', {}, '');
    contexts.push(browserContextId);
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    const p = {
      name,
      send: (method, args = {}) => send(method, args, sessionId),
      eval: source => evaluate(source, sessionId),
      snap: () => p.eval('window.__artificers_ui.snapshot()'),
      frame: () => p.eval('window.__artificers_ui.view().frame'),
      shared: () => p.eval('window.__artificers_ui.view().hub.shared'),
      game: () => p.eval('window.__artificers_game.state()'),
    };
    await p.send('Runtime.enable');
    await p.send('Page.enable');
    await p.send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${countWelcomeContacts})()` });
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${installAudit})()` });
    if (temporary) {
      // Trigger the guest profile's Session only badge, while leaving the
      // independent party and match storage available to the browser.
      await p.send('Page.addScriptToEvaluateOnNewDocument', {
        source: 'Object.defineProperty(window,"indexedDB",{get(){throw Error("Test profile unavailable")}})',
      });
    }
    await p.send('Page.navigate', { url: invite ? pageUrl + '#p=' + invite : pageUrl });
    await until(name + ' first frame', () => p.eval(`
      !!window.__artificers_ui?.view()?.synced && !!window.__artificers_game?.state
    `).catch(() => false), 180000);
    pages.push(p);
    requireState(await p.eval('!location.hash && !window.__artificers_ui.view().manual_clock'),
      name + ' did not enter the live guest shell with a clean URL');
    await acceptWelcome({send, evaluate, sid:sessionId,
      party: invite ? 'fresh' : undefined,
      name: temporary ? 'Skyglass' : undefined,
      beforeChoice: async () => requireState(await p.eval('window.__welcomeContacts() === 0'),
        name+' initiated a connection before accepting the invitation')});
    if (invite) {
      await until(name + ' membership', async () =>
        (await p.snap()).nodes['badge.party.code']?.value === invite && (await p.eval('window.__partyAudit()')).valid);
    }
    return p;
  }

  async function frames(page, count = 2) {
    const next = (await page.frame()) + count;
    await until(page.name + ' rendered input', () => page.eval(`(() => {
      const v = window.__artificers_ui.view();
      return v.synced && v.frame >= ${next};
    })()`));
  }

  const mouse = (p, type, x, y) => p.send('Input.dispatchMouseEvent', {
    type, x, y, button: type === 'mouseMoved' ? 'none' : 'left',
    buttons: type === 'mousePressed' ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1,
  });

  async function hit(p, id, skipIf) {
    // Follow prompts may expire and automatic Ready can arrive while the cursor moves.
    const target = async () => {
      const s = await p.snap();
      if (skipIf?.(s)) return 'skip';
      const n = s.nodes[id];
      return n?.enabled && n.bounds?.w > 0 && n.bounds.h > 0 && n.bounds;
    };
    const b = await until(p.name + ' ' + id, target);
    if (b === 'skip') return;
    const x = b.x + b.w / 2, y = b.y + b.h / 2;
    await mouse(p, 'mouseMoved', x, y);
    await frames(p);
    const check = await until(p.name + ' stable ' + id, target);
    if (check === 'skip') return;
    requireState(check && x >= check.x && x < check.x + check.w && y >= check.y && y < check.y + check.h,
      p.name + ' control moved before press: ' + id);
    await mouse(p, 'mousePressed', x, y);
    try {
      await frames(p);
    } finally {
      await mouse(p, 'mouseReleased', x, y);
    }
    await frames(p);
  }

  async function renameBook(p, value) {
    const id = 'input.craft.book_name';
    await hit(p, id);
    requireState(await p.eval('window.__artificers_ui.view().focus') === id, 'Book field did not take focus');
    const key = async (code, key, vk, text) => {
      const event = { code, key, windowsVirtualKeyCode: vk };
      await p.send('Input.dispatchKeyEvent', { ...event, type: 'keyDown', text });
      await p.send('Input.dispatchKeyEvent', { ...event, type: 'keyUp' });
    };
    for (const _ of (await p.snap()).nodes[id].value) await key('Backspace', 'Backspace', 8);
    for (const ch of value) await key('Key' + ch.toUpperCase(), ch, ch.toUpperCase().charCodeAt(0), ch);
    await key('Tab', 'Tab', 9);
    await frames(p);
    requireState((await p.snap()).nodes[id]?.value === value, 'Typing the book name failed');
  }

  async function seated(group, kind, previous) {
    return until(`${group.length} seats in ${kind}`, async () => {
      const states = await Promise.all(group.map(p => p.shared()));
      if (!states.every(s => s?.kind === kind && s.status === 'seated' &&
          Number.isInteger(s.seat) && s.seat >= 0 && s.peers === group.length)) return false;
      if (new Set(states.map(s => s.seat)).size !== group.length) return false;
      const epoch = states[0].epoch;
      requireState(Number.isInteger(epoch) && states.every(s => s.epoch === epoch && Number.isInteger(s.tick)),
        kind + ' epoch or clock disagreement');
      if (previous) {
        requireState(epoch === previous.epoch, kind + ' epoch changed unexpectedly');
        if (states.some(s => s.tick <= previous.tick)) return false;
      }
      return states;
    }, 90000);
  }

  // Require a NEW shared checkpoint. A hash from before the click or from
  // another epoch would not prove the mutation reached other players.
  async function checkpoint(group, kind, initial) {
    const epoch = initial[0].epoch;
    const after = Math.max(...initial.map(s => s.tick));
    const tick = await until(kind + ' common hash', async () => {
      const states = await Promise.all(group.map(p => p.shared()));
      requireState(states.every((s, i) => s?.kind === kind && s.epoch === epoch
        && s.status === initial[i].status && s.seat === initial[i].seat && s.peers === initial[i].peers),
        kind + ' changed during the hash check');
      for (const sample of states[0].hashes) {
        if (!Number.isSafeInteger(sample.tick) || sample.tick <= after) continue;
        const common = states.map(s => s.hashes.find(h => h.tick === sample.tick));
        if (common.some(h => !h)) continue;
        requireState(typeof sample.hash === 'string' && /^(0x)?[a-f\d]+$/i.test(sample.hash)
          && common.every(h => h.hash === sample.hash), kind + ' hash mismatch at tick ' + sample.tick);
        return sample.tick;
      }
    }, 90000);
    log(`${kind}: ${group.length} clients agree at tick ${tick}`);
    return { epoch, tick };
  }

  async function agree(group, kind, previous) {
    return checkpoint(group, kind, await seated(group, kind, previous));
  }

  async function chargedShot(p) {
    const [x, y] = [W * 0.63, H * 0.34];
    await mouse(p, 'mouseMoved', x, y);
    await frames(p);
    await mouse(p, 'mousePressed', x, y);
    try {
      await frames(p, 5);
    } finally {
      await mouse(p, 'mouseReleased', x, y);
    }
  }

  async function enterPractice(p) {
    await hit(p, 'station.hub.simulator');
    await hit(p, 'btn.title.sandbox');
    await until('Practice controls', async () => {
      const s = await p.snap();
      return s.active_screen === HUD && s.nodes['btn.sandbox.craft']?.enabled;
    });
  }

  async function leavePractice(p) {
    await hit(p, 'btn.hud.pause');
    await hit(p, 'btn.pause.forfeit');
    await until('return to Lab', async () => (await p.snap()).active_screen === HOME);
  }

  async function editInPractice(editor, peer, baseline) {
    const group = [editor, peer];
    const stepOut = async () => {
      await hit(editor, 'btn.sandbox.craft');
      return until('editor stepping out of Practice', async () => {
        const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
        if (a?.kind !== 'practice' || a.status !== 'stepped_out' || a.seat !== null || a.peers !== 1 ||
            b?.kind !== 'practice' || b.status !== 'seated' || b.peers !== 1) return false;
        requireState(a.epoch === baseline.epoch && b.epoch === baseline.epoch, 'Opening the editor reset Practice');
        return [a, b];
      });
    };
    const alone = await stepOut();
    await hit(editor, 'tab.craft.custom.0');
    await renameBook(editor, 'starfall');
    await hit(peer, 'btn.hud.spell.0');
    await chargedShot(peer);
    await until('peer cast received with the editor open', async () => {
      const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
      return a?.status === 'stepped_out' && a.casts > alone[0].casts && b?.casts > alone[1].casts;
    });
    await hit(peer, 'btn.sandbox.spawn_dummy');
    const changed = await until('dummy visible to the stepped-out editor', async () => {
      const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
      return a?.status === 'stepped_out' && b?.status === 'seated' && b.tick > alone[1].tick &&
        a.epoch === baseline.epoch && b.epoch === baseline.epoch && a.peers === 1 && b.peers === 1 &&
        b.dummy_count > alone[1].dummy_count && a.dummy_count === b.dummy_count && [a, b];
    });
    const active = await checkpoint(group, 'practice', changed);
    const draft = await editor.snap();
    requireState(draft.active_screen === 'screen.spellcraft' && draft.nodes['input.craft.book_name']?.value === 'starfall',
      'Peer input interrupted the draft');
    await hit(editor, 'btn.craft.save_back');
    const saved = await agree(group, 'practice', active);
    await stepOut();
    requireState((await editor.snap()).nodes['input.craft.book_name']?.value === 'starfall',
      'Saved book did not reopen in Practice');
    await renameBook(editor, 'draft');
    await hit(editor, 'btn.craft.cancel');
    await hit(editor, 'btn.discard.confirm');
    const returned = await seated(group, 'practice', saved);
    requireState(returned.every(s => s.dummy_count === changed[1].dummy_count),
      'A book edit replaced another player’s Practice world');
    return checkpoint(group, 'practice', returned);
  }

  async function playMatch([host, first, second]) {
    const members = [host, first, second];
    const inLobby = s => s.active_screen === 'screen.lobby_room';
    await hit(host, 'btn.title.quick_duel');
    // Both pages may already have followed the three-second countdown.
    await Promise.all([first, second].map(p => hit(p, 'btn.party.follow_now', inLobby)));
    const lobbies = await until('three relay players', async () => {
      const states = await Promise.all(members.map(p => p.snap()));
      return states.every(s => inLobby(s) && s.nodes['list.lobby.players']?.value?.startsWith('3/')
        && s.nodes['badge.lobby.transport']?.value?.includes('Relay')) && states;
    });
    const codes = lobbies.map(s => s.nodes['badge.lobby.room_code']?.value);
    requireState(codes[0] && codes.every(c => c === codes[0]), 'Party members split across match lobbies');
    await Promise.all(members.map(p => hit(p, 'btn.lobby.toggle_ready',
      s => s.nodes['btn.lobby.toggle_ready']?.selected)));
    await hit(host, 'btn.lobby.start_match');
    const playing = await until('three distinct active match seats', async () => {
      const states = await Promise.all(members.map(p => p.game()));
      if (!states.every(g => g.running && g.sandbox === false && g.your_seats?.length === 1)) return false;
      return new Set(states.map(g => g.your_seats[0])).size === 3 && states;
    });
    const turn = await until('first human turn', async () => {
      const states = await Promise.all(members.map(p => p.game()));
      const active = states.findIndex(g => g.driver === 'human' && g.phase === 'Action' && g.player_alive);
      return active >= 0 && members[active];
    });
    await chargedShot(turn);
    await until('all three clients observing the match cast', async () => {
      const states = await Promise.all(members.map(p => p.game()));
      return states.every((g, i) => g.cast_seq > playing[i].cast_seq);
    });
    log('three-seat match cast confirmed');
    // In a three-way match the first conceding player gets an early result
    // while the other two still play. Keep that page on its result until all finish.
    for (const p of [second, first]) {
      const finished = s => s.open_modals.includes(POST);
      for (const id of ['btn.hud.pause', 'btn.pause.forfeit', 'btn.forfeit.confirm']) {
        await hit(p, id, finished);
      }
      await until(p.name + ' result', async () => finished(await p.snap()));
    }
    await until('everyone at post-match', async () =>
      (await Promise.all(members.map(p => p.snap()))).every(s => s.open_modals.includes(POST)));
    await Promise.all(members.map(p => hit(p, 'btn.post.main_menu')));
    await until('party intact after the match', async () =>
      (await Promise.all(members.map(p => p.snap()))).every(s => s.active_screen === HOME
        && s.nodes['btn.party.open']?.value === '3/8 online'));
  }

  try {
    phase('create party on the local relay');
    const host = await open('host');
    requireState(await host.shared() === null, 'Fresh solo guest already has a shared session');
    await hit(host, 'btn.party.open');
    await hit(host, 'btn.party.create');
    const invite = await until('party creation', async () => (await host.snap()).nodes['readout.party.code']?.value);
    requireState(/^[0-9A-Z]{13}$/.test(invite), 'Invalid party invitation');
    await hit(host, 'btn.party.close');

    phase('join with a temporary profile');
    const first = await open('first', invite, true);
    const duo = [host, first];
    const pair = await agree(duo, 'lab');
    requireState((await first.snap()).nodes['badge.title.profile_preview']?.label === 'Session only',
      'Temporary guest did not use the session-only profile');
    await hit(first, 'btn.title.settings');
    await hit(first, 'tab.settings.profile');
    const nickname = (await first.snap()).nodes['input.profile.display_name']?.value;
    const roster = (await host.snap()).nodes['list.party.members']?.value;
    requireState(nickname && roster?.includes(nickname + ' [') && !/Session only|Reload to update/.test(roster),
      'Party roster exposed a storage warning instead of the guest name');
    await hit(first, 'btn.settings.close');

    if (long) {
      phase('wait for the snapshot join boundary');
      await until('both Lab clocks past 1,800 ticks', async () =>
        (await Promise.all(duo.map(p => p.shared()))).every(s => s?.epoch === pair.epoch && s.tick > 1800), 180000);
    }
    phase('three seated guests and a peer cast');
    const second = await open('second', invite);
    const all = [host, first, second];
    const initial = await seated(all, 'lab', pair);
    if (long) requireState(initial[2].snapshot_joins > 0, 'Third player did not install a donor snapshot');
    await chargedShot(second);
    await until('Lab cast committed on all three clients', async () =>
      (await Promise.all(all.map(p => p.shared()))).every((s, i) => s?.casts > initial[i].casts));
    const lab = await agree(all, 'lab', pair);
    await shot(first, 'lab');

    phase('two enter Practice while one stays in the Lab');
    await enterPractice(host);
    await seated([first, second], 'lab', lab);
    const [soloPractice] = await seated([host], 'practice');
    await enterPractice(second);
    const [staying] = await seated([first], 'lab', lab);
    const practice = await agree([host, second], 'practice', soloPractice);
    await shot(second, 'practice');
    phase('edit a book while a peer adds a dummy');
    const edited = await editInPractice(host, second, practice);

    phase('return from Practice independently');
    await leavePractice(second);
    await seated([host], 'practice', edited);
    const waiting = await agree([first, second], 'lab', staying);
    await leavePractice(host);
    await agree(all, 'lab', waiting);
    await hit(host, 'btn.hub.simulator');
    requireState((await host.snap()).nodes['readout.sim.loadout']?.value === 'starfall',
      'Discarding the draft changed the equipped book');
    await hit(host, 'btn.hub.back');

    phase('launch a relay match and return to the Lab');
    await playMatch(all);
    await agree(all, 'lab');

    phase('remove one guest and verify invite rotation');
    await hit(host, 'btn.party.open');
    await hit(host, 'btn.party.kick.2');
    await until('rotated invite', async () => {
      const code = (await host.snap()).nodes['readout.party.code']?.value;
      return code && code !== invite && (await first.snap()).nodes['badge.party.code']?.value === code;
    });
    await hit(host, 'btn.party.close');
    await until('removed player back in a local Lab', () => second.eval(`(() => {
      const ui = window.__artificers_ui;
      const lab = ui.view().hub;
      return lab.active && lab.lab_loaded && lab.shared === null && !ui.snapshot().nodes['badge.party.code']
        && window.__partyAudit().empty;
    })()`));
    // The removed member still has a playable solo Lab, but local casts
    // must have no effect on the other two players' shared world.
    const afterKick = await seated(duo, 'lab');
    const localCasts = await second.eval('window.__artificers_ui.view().hub.casts');
    await chargedShot(second);
    await until('independent local cast after removal', async () =>
      (await second.eval('window.__artificers_ui.view().hub.casts')) > localCasts);
    const isolated = await checkpoint(duo, 'lab', afterKick);
    const peers = await seated(duo, 'lab', isolated);
    requireState(await second.shared() === null && peers.every((s, i) => s.casts === afterKick[i].casts),
      'Removed guest remained connected to the shared Lab');
    for (const page of all) {
      const audit = await page.eval('window.__partyAudit()');
      requireState(audit.clean && (page === second ? audit.empty : audit.valid), 'Party privacy check failed');
    }
    requireState(!consoleErrors.length, 'Browser console errors: ' + consoleErrors.length);
    log('pass');
    return 0;
  } catch (e) {
    log('FAIL during ' + stage + ': ' + (e instanceof WalkFailure ? e.message : 'browser or transport error'));
    for (const p of pages) {
      const info = await diagnostics(p).catch(() => ({ unavailable: true }));
      log(p.name + ' ' + JSON.stringify(info));
      await shot(p, 'failure').catch(() => {});
    }
    return 1;
  } finally {
    for (const browserContextId of contexts) {
      await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
    }
  }
}
