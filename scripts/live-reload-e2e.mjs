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

  const start = Date.now();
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
          await shot(guest, 'live-reload-loading');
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
  inspect(guest, await guest.snap());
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
      c.tick > before.tick && c.kind === 'cast' && c.artificer === seat)) && pair;
  }, 15000);
  await shot(guest, 'live-reload-cast');
  await agree(Math.max(...cast.map(s => s.tick)));
}
