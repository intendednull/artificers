// Live Trial pick-anywhere respawn driver for the two-page e2e walks (lives-spec.md §2, §6).
//
// Each idle human page that is knocked out waits for its pick window, then clicks once with a
// real mouse click on one of the sim's valid candidate spots (read from the game bridge, which
// also reports the camera). The pick counts only if the page leaves the window within
// PICK_TICKS of the click, long before the 8 s fallback would place it.

const PICK_TICKS = 90;

/** Screen point (CSS px) of cell `(x, y)` under the bridge's camera `view`. */
export function cellToScreen(view, map, [x, y]) {
  const [mw, mh] = map;
  const wx = x - mw / 2 - view.center[0];
  const wy = mh / 2 - y - view.center[1];
  return { x: view.size[0] / 2 + wx * view.ppc, y: view.size[1] / 2 - wy * view.ppc };
}

export function livePicker(log, send) {
  const pending = new Map(); // page name -> { tick, label }
  const picks = [];
  const failures = [];
  return {
    picks,
    failures,
    /** Call once per loop iteration per page with its HUD snapshot and game state. */
    async step(p, s, st, label = '') {
      const banner = s.nodes['hud.banner.turn']?.value ?? '';
      const open = banner.startsWith('Choose respawn');
      const pend = pending.get(p.name);
      const r = st.respawn;
      if (open && !pend && r?.open && r.view && r.spots?.length) {
        // The candidate nearest the enemies (the list runs farthest first): not the fallback.
        const spot = r.spots[r.spots.length - 1];
        const pt = cellToScreen(r.view, r.map, spot);
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pt.x, y: pt.y }, p.sid);
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: pt.x, y: pt.y, button: 'left', buttons: 1, clickCount: 1 }, p.sid);
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: pt.x, y: pt.y, button: 'left', buttons: 0, clickCount: 1 }, p.sid);
        pending.set(p.name, { tick: st.tick, label });
        log(`${p.name}: clicked spot ${JSON.stringify(spot)} to drop in at tick ${st.tick} (${banner})${label ? ' ' + label : ''}`);
      } else if (pend && !open && banner !== 'Knocked out') {
        pending.delete(p.name);
        const after = st.tick - pend.tick;
        const pick = { page: p.name, at: pend.tick, after, banner, label: pend.label };
        if (after <= PICK_TICKS) {
          picks.push(pick);
          log(`${p.name}: dropped in ${after} ticks after the click (${banner})`);
        } else {
          failures.push(pick);
          log(`${p.name}: placed ${after} ticks after the click: the fallback, not the pick`);
        }
      }
    },
  };
}

const pause = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Knocks page `p`'s own Artificer out in a few seconds instead of waiting minutes for bots:
 * the default book's Ultimate (slot 7), clicked at its own feet with real mouse clicks. A
 * headless probe of the shipped maps put it down in 4–5 s (264–296 ticks). Returns once the
 * HUD shows the knockout.
 */
export async function knockOutSelf(p, send, log, budgetMs = 30_000, others = []) {
  await p.click('btn.hud.spell.6');
  const t0 = Date.now();
  for (let clicks = 0; ; clicks++) {
    const st = await p.game('state');
    const s = await p.snap();
    const banner = s.nodes['hud.banner.turn']?.value ?? '';
    if (banner === 'Knocked out' || st.respawn?.open) {
      log(`${p.name}: knocked itself out at tick ${st.tick} after ${clicks} clicks`);
      return st;
    }
    // Every 5 s: Ultimate (slot 6) casts each page has applied, by Artificer, so a cast lost on
    // its way to the sequencer shows up as missing on every page.
    if (clicks % 30 === 29) {
      for (const q of [p, ...others]) {
        const qs = await q.game('state');
        const ult = (qs.recent_casts ?? []).filter((c) => c.slot === 6).map((c) => `a${c.artificer}@${c.tick}`);
        log(`  ${q.name} at tick ${qs.tick}: Ultimate casts applied [${ult.join(' ')}], lives ${JSON.stringify(qs.lives)}, me ${JSON.stringify(qs.respawn?.me)}`);
      }
    }
    if (Date.now() - t0 > budgetMs) {
      const w = (st.reports ?? []).length;
      throw new Error(`${p.name}: no self knockout within ${budgetMs} ms (${banner}; casts ${st.cast_seq}, ` +
        `catching up ${st.catching_up}, respawn ${JSON.stringify({ ...st.respawn, spots: undefined })}, selected ${JSON.stringify(s.nodes['btn.hud.spell.6']?.selected)}, ${w})`);
    }
    const r = st.respawn;
    if (r?.alive && r.me && r.view) {
      const pt = cellToScreen(r.view, r.map, [r.me[0], r.me[1] + 6]);
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
        await send('Input.dispatchMouseEvent', { type, x: pt.x, y: pt.y, button: type === 'mouseMoved' ? 'none' : 'left',
          buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 }, p.sid);
      }
    }
    await pause(150);
  }
}
