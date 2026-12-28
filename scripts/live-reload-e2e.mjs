// LIVE_RELOAD_LATE=1 with --watching --live runs the long case instead.
// Leave Sudden Death off so the same match is still running after 180 seconds.
export async function lateReturn({guest, host, phase, reload, shot, until, requireState, frames}) {
  phase('wait for Start to leave the history');
  await until('three minutes of live play', async () => {
    const g = await guest.game();
    if (g.live && g.tick > 10920) return true;
    await new Promise(resolve => setTimeout(resolve, 900));
  }, 260000);
  const seat = (await guest.game()).your_seats[0];
  requireState((await host.game()).lives[seat] > 0, 'Guest was already out');
  await shot(guest, 'before-late-reload');
  await guest.send('Page.addScriptToEvaluateOnNewDocument', {source: '(' + timeReturn + ')()'});
  phase('fresh page after three minutes');
  await reload([guest]);
  const answered = await until('relay answer', () => guest.eval('window.__returnMs.answer'));
  const out = await until('host sees the guest go out', async () => {
    const g = await host.game();
    return g.lives?.[seat] === 0 && g.outcome?.win != null && g;
  }, 2000);
  const elapsed = Math.round(await guest.eval('performance.now()') - answered);
  phase('guest out and host won within ' + elapsed + ' ms of refusal at tick ' + out.tick);
  requireState(elapsed <= 2000, 'Guest lingered after refusal');
  const notice = 'toast.lobby.late_return';
  const state = await until('late return notice in the Lab', async () => {
    const s = await guest.snap();
    return s.active_screen === 'screen.title' && s.nodes[notice]?.bounds && s;
  }, 10000);
  requireState(state.nodes[notice].label === "It's too late to rejoin this match."
    && !state.open_modals.length, 'Wrong explanation for the missed match');
  requireState(await guest.eval("!localStorage.getItem('artificers.seat.v1')"), 'Refused seat was retained');
  await shot(guest, 'live-refusal');
  await until('notice clears', async () => !(await guest.snap()).nodes[notice], 8000);
  await frames(guest, 5);
  requireState(!(await guest.snap()).nodes[notice], 'Repeated the refusal');
  requireState((await host.snap()).open_modals.includes('modal.post_match')
    && !(await guest.game()).live, 'Expected a result only for the host');
  await shot(guest, 'live-refusal-settled');
}

// LIVE_RELOAD_SPLIT=1 on the loopback walk only. Change one checkpoint
// in transit and let the returning page miss the terminal broadcast.
// The relay and the other player follow their normal paths throughout.
function missSplit() {
  const send = WebSocket.prototype.send;
  WebSocket.prototype.send = function(data) {
    if (new URL(this.url).pathname === '/ws' && data[0] === 9) {
      WebSocket.prototype.send = send;
      const vote = data.slice();
      // ClientMsg::LiveHash = tag, tick varint, hash varint, ended.
      let i = 1;
      while (vote[i++] & 128) {}
      vote[i] ^= 1;
      const receive = this.onmessage;
      this.onmessage = event => {
        if (new Uint8Array(event.data)[0] === 5) {
          window.__missedSplit = true;
          return;
        }
        receive.call(this, event);
      };
      return send.call(this, vote);
    }
    return send.call(this, data);
  };
}

export async function splitReturn({guest, host, phase, reload, shot, until, requireState, frames, post}) {
  phase('miss the ending of a split trial');
  await until('two players in the trial', async () => (await guest.game()).live && (await host.game()).live);
  const stored = () => guest.eval("!!localStorage.getItem('artificers.seat.v1')");
  requireState(await stored(), 'No seat before split');
  await guest.eval('(' + missSplit + ')()');
  await until('split reached both sockets', async () =>
    await guest.eval('!!window.__missedSplit') && post(await host.snap()), 15000);
  requireState(!(await host.game()).outcome, 'A split produced a result');
  requireState(await stored() && !post(await guest.snap()), 'Guest already saw the split');
  phase('return to the split trial with a stored seat');
  await reload([guest]);
  const id = 'toast.lobby.unconfirmed';
  const s = await until('unconfirmed trial notice in the Lab', async () => {
    const s = await guest.snap();
    return s.active_screen === 'screen.title' && s.nodes[id]?.bounds && s;
  }, 10000);
  requireState(!s.open_modals.length && s.nodes[id].label ===
    "This match couldn't be confirmed and ended without a result.", 'Wrong split explanation');
  requireState(await guest.eval("!localStorage.getItem('artificers.seat.v1')"), 'Finished seat was retained');
  await frames(guest, 3);
  await shot(guest, 'live-unconfirmed');
  await until('notice clears', async () => !(await guest.snap()).nodes[id], 8000);
  const settled = await guest.snap();
  requireState(settled.active_screen === 'screen.title' && !settled.open_modals.length,
    'Unexpected prompt after the split notice');
  await reload([guest]);
  await frames(guest, 5);
  requireState(!(await guest.snap()).nodes[id] && !(await guest.game()).live, 'Repeated the split ending');
  phase('one explanation after a split, no result');
}

// A fresh document uses its own performance clock. Keep only times, never
// socket URLs or the contents of a room message.
function timeReturn() {
  const t = window.__returnMs = {};
  const now = () => Math.round(performance.now());
  window.WebSocket = new Proxy(window.WebSocket, {
    construct(target, args) {
      const socket = Reflect.construct(target, args);
      if (new URL(args[0], location.href).pathname === '/ws' && t.connect == null) {
        t.connect = now();
        socket.addEventListener('open', () => { t.open = now(); });
        socket.addEventListener('message', () => { t.answer = now(); }, {once: true});
      }
      return socket;
    },
  });
  const frame = () => {
    const ui = window.__artificers_ui;
    if (ui?.view()?.synced) {
      if (t.firstFrame == null) {
        t.firstFrame = now();
        const wasm = performance.getEntriesByType('resource').find(r => r.name.split('?')[0].endsWith('.wasm'));
        if (wasm) t.wasm = Math.round(wasm.responseEnd);
      }
      const s = ui.snapshot();
      if (s.active_screen === 'screen.match_hud') {
        t.hud ??= now();
        if (s.nodes['hud.toast.callout']) t.callout = true;
        const banner = s.nodes['hud.banner.turn']?.value;
        const replay = /^Catching up ([0-9]{1,2})%$/.exec(banner);
        if (replay) {
          t.catching ??= now();
          t.firstPercent ??= Number(replay[1]);
          t.lastPercent = Number(replay[1]);
          if (s.nodes['hud.net.transport']?.value?.startsWith('Syncing')) t.duplicate = true;
        } else if (t.catching != null) {
          t.ready = now();
          return;
        }
      }
    }
    if (now() < 90000) requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

export function replayWasQuiet(before, after) {
  const cast = before.recent_casts.at(-1);
  return !!cast && after.recent_casts.some(c => c.tick === cast.tick && c.artificer === cast.artificer
    && c.kind === cast.kind && c.shown === false) && after.recent_casts.every(c => !c.shown);
}

// Both friends walks reuse the trial in which the third friend watches.
// Only inspect game state. The seat must be recovered by an ordinary page reload.
export async function reloadPlayer({host, guest, mobile, phase, until, requireState, reload,
  chargedShot, frames, inspect, shot}) {
  const both = () => Promise.all([host.game(), guest.game()]);
  const started = await until('one minute of Live Trial', async () => {
    const pair = await both();
    return pair.every(g => g.live && g.tick >= 3600 && g.respawn?.alive && !g.catching_up) && pair;
  }, 90000);
  const [h, g] = started;
  const seat = g.your_seats?.[0];
  requireState(g.your_seats?.length === 1 && Number.isInteger(seat)
    && h.your_seats?.length === 1 && h.your_seats[0] !== seat, 'Need two distinct Live Trial seats');
  requireState(guest.touch === mobile, 'Wrong player viewport before reload');
  phase(`reload seat ${seat} at tick ${g.tick} on ${guest.width}x${guest.height}`);

  // Use the sequencer's position, not the interpolated sprite. Hover works even
  // if the chosen spawn has a ledge beside it. A phone uses its floating stick.
  async function move(p, before) {
    const y = before.predict.room[1];
    const key = type => p.send('Input.dispatchKeyEvent', {type, code: 'KeyW', key: 'w',
      windowsVirtualKeyCode: 87, ...(type === 'keyDown' && {text: 'w'})});
    const id = p.nextFinger++, x = Math.round(p.width * 0.16), anchor = Math.round(p.height * 0.64);
    const touch = (type, dy = 0) => p.send('Input.dispatchTouchEvent', {
      type, touchPoints: type === 'touchEnd' ? [] : [{id, x, y: anchor + dy, force: 1}],
    });
    if (p.touch) await touch('touchStart');
    else await key('keyDown');
    try {
      if (p.touch) {
        await frames(p);
        await touch('touchMove', -54);
        await until('player joystick engaged', () => p.eval('!!window.__artificers_ui.view().joystick'));
      }
      await until(p.name + ' moved on the relay', async () => {
        const now = await p.game();
        return now.respawn?.alive && now.predict.room[1] <= y - 5
          && now.predict.changes.landed > before.predict.changes.landed;
      }, 8000);
    } finally {
      if (p.touch) await touch('touchEnd');
      else await key('keyUp');
    }
  }

  await guest.send('Page.addScriptToEvaluateOnNewDocument', {source: '(' + timeReturn + ')()'});
  const start = Date.now();
  let picture = 0;
  let lastTick = h.tick, advanced = start, gap = 0, loading = true;
  // Sample throughout navigation too. An equal final hash alone cannot detect
  // a pause followed by fast-forward on the player who stayed.
  const monitor = async () => {
    while (loading) {
      const state = await host.game();
      requireState(state.live && !state.catching_up && state.reconnects === h.reconnects
        && state.tick >= lastTick, 'The other player lost the live match');
      const ms = Date.now();
      gap = Math.max(gap, ms - advanced);
      if (state.tick > lastTick) {
        advanced = ms;
        lastTick = state.tick;
      }
      requireState(gap <= 2000, 'Other player stopped advancing for ' + gap + ' ms');
      await new Promise(resolve => setTimeout(resolve, 200));
    }
  };
  const rejoin = async () => {
    try {
      await reload([guest]);
      let captured = false;
      await until('same seat back in step', async () => {
        const [a, b] = await both();
        if (!b.live) return false;
        requireState(b.your_seats?.length === 1 && b.your_seats[0] === seat
          && b.level_hash === g.level_hash, 'Reload changed seat or map');
        if (b.catching_up && !captured) {
          const since = Date.now();
          await shot(guest, 'live-reload-loading');
          picture = Date.now() - since;
          captured = true;
        }
        return !b.catching_up && b.respawn?.alive && b.predict?.room && Math.abs(a.tick - b.tick) <= 45;
      }, 90000);
    } finally {
      loading = false;
    }
  };
  await Promise.all([rejoin(), monitor(), move(host, h)]);
  requireState(lastTick > h.tick, 'The other page made no progress during reload');
  phase(`seat ${seat} back after ${Date.now() - start} ms, peer advanced ${lastTick - h.tick} ticks, longest sampled gap ${gap} ms`);
  await frames(guest);
  const back = await guest.snap();
  inspect(guest, back);
  const times = await guest.eval('window.__returnMs');
  phase('reload ms from navigation ' + JSON.stringify(times) + ', screenshot cost ' + picture + ' ms during replay');
  requireState(times.catching != null && times.ready > times.catching, 'Missing return progress banner');
  requireState(times.lastPercent > times.firstPercent, 'Return progress never advanced');
  requireState(!times.duplicate && !times.callout && !back.nodes['hud.toast.callout'], 'Old or duplicate return banner');
  requireState(replayWasQuiet(g, await guest.game()), 'A past cast was missing or replayed its effects');
  await shot(guest, 'live-reload-back');

  async function agree(after) {
    await until('matching new Live Trial checkpoint', async () => {
      const [a, b] = await both();
      const tick = Number(a.live_hash?.split(':')[0]);
      if (!(tick > after && tick === Number(b.live_hash?.split(':')[0]))) return false;
      requireState(a.live_hash === b.live_hash, 'Live Trial worlds differ at tick ' + tick);
      return true;
    }, 30000);
  }
  await agree((await host.game()).tick);
  phase('move and cast from the recovered seat');
  await move(guest, await guest.game());
  const before = await guest.game();
  await chargedShot(guest);
  const cast = await until('both players saw the returning player cast', async () => {
    const pair = await both();
    return pair.every(s => s.cast_seq > before.cast_seq && s.recent_casts.some(c =>
      c.tick > before.tick && c.kind === 'cast' && c.artificer === seat && c.shown)) && pair;
  }, 15000);
  await shot(guest, 'live-reload-cast');
  await agree(Math.max(...cast.map(s => s.tick)));
}
