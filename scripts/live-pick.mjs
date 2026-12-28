// Live Trial pick-anywhere respawn driver for the two-page e2e walks (lives-spec.md §2, §6).
//
// Each idle human page that is knocked out waits for its pick window, then clicks once with a
// real mouse click on one of the sim's valid candidate spots. The bridge
// reports the applied Respawned event, including whether it was a fallback.

// A later knockout or a timeout can also make the picker disappear.
// Pin this window to the sim tick of its own fallback, even across a
// reconnect that reconstructs the match from the log.
function clickWindow(st) {
  const remaining = st.respawn?.down;
  if (!Number.isInteger(remaining) || remaining <= 0 || st.respawn.alive)
    throw Error('The guest must be down at the socket drop');
  return {start:st.tick, end:st.tick + remaining, sent:st.respawn.sent.count};
}

/** The prompt while a place can be picked: whoever has done nothing yet reads that they will be dropped in. */
export const PICKING = /^(Choose respawn|Dropping you in)/;

// The guest's own seat. When the host's connection drops, the relay hands the bots to the guest,
// whose page then lists their seats beside its own, so the bot's seat is no error.
function ownSeat(st) {
  const human = (st.your_seats ?? []).filter((s) => !(st.bot_seats ?? []).includes(s));
  return human.length === 1 ? human[0] : undefined;
}

// The relay fixture has one Artificer per seat and exactly one person on the guest's page.
// Lives are decremented at knockout, so they must match at placement.
export function respawnWindow(st) {
  const window = clickWindow(st);
  const seat = ownSeat(st);
  const lives = st.lives?.[seat];
  if (!Number.isInteger(seat) || !Number.isInteger(lives) || lives < 1)
    throw Error('Missing guest seat or remaining lives at disconnect: ' +
      JSON.stringify({tick: st.tick, seats: st.your_seats, bots: st.bot_seats, lives: st.lives, live: st.live, outcome: st.outcome, down: st.respawn?.down}));
  return {...window, seat, lives};
}

export function verifyRejoinPick(window, st, click) {
  const p = st.respawn?.placement;
  if (p && p.tick > window.start) {
    if (p.tick > window.end || p.fallback !== false)
      throw Error('The original respawn window ended without a choice at tick ' + window.end);
    if (ownSeat(st) !== window.seat ||
        st.lives?.[window.seat] !== window.lives)
      throw Error('The placement is for a different guest seat or life');
    if (!click) return null; // the HUD can trail the simulation by a frame
    if (click.at < window.start || click.at >= p.tick || st.respawn.sent.count <= window.sent)
      throw Error('The placement did not follow the rejoined guest’s click');
    return p;
  }
  if (st.tick >= window.end)
    throw Error('The guest did not pick before the original window closed at tick ' + window.end);
  return null;
}

/** Screen point (CSS px) of cell `(x, y)` under the bridge's camera `view`. */
export function cellToScreen(view, map, [x, y]) {
  const [mw, mh] = map;
  const wx = x - mw / 2 - view.center[0];
  const wy = mh / 2 - y - view.center[1];
  return { x: view.size[0] / 2 + wx * view.ppc, y: view.size[1] / 2 - wy * view.ppc };
}

// A newly opened window can still have the previous camera for one
// frame. Pick only visible arena pixels once the whole map fits. The
// desktop HUD receives mouse presses over its controls.
export function openPickSpot(snapshot, r) {
  const {size:[width, height], ppc} = r.view;
  if (r.map[0] * ppc > width + 1 || r.map[1] * ppc > height + 1) return null;
  const panels = Object.entries(snapshot.nodes).flatMap(([id,n]) => {
    const b = n.bounds;
    if (!b || id === 'canvas.hud.world' || id.startsWith('screen.') ||
        b.w <= 0 || b.h <= 0 || b.w >= width || b.h >= height) return [];
    return [b];
  });
  // Prefer the candidate nearest the enemies when it is reachable.
  for (const spot of [...r.spots].reverse()) {
    const pt = cellToScreen(r.view, r.map, spot);
    if (pt.x < 1 || pt.y < 1 || pt.x >= width - 1 || pt.y >= height - 1) continue;
    if (panels.some(b => pt.x >= b.x - 6 && pt.x <= b.x + b.w + 6 &&
                        pt.y >= b.y - 6 && pt.y <= b.y + b.h + 6)) continue;
    return {spot,pt};
  }
  return null;
}

// A second is worth reporting. A still unanswered choice must fail well
// inside the eight-second window, even if no later placement was observed.
const LATE_TICKS = 60;
const LIMIT_TICKS = 150;

async function queuedBytes(p) {
  if (!p.eval) return null;
  return p.eval(`window.__sockets?.filter(ws => ws.readyState === 1)
    .reduce((n, ws) => n + ws.bufferedAmount, 0) ?? null`);
}

function delivery(st, pend, applied = null) {
  const r = st.respawn;
  const pick = r?.pick?.deadline === pend.window.end && r.sent.count > pend.clickCount ? r.pick : null;
  return JSON.stringify({
    click: pend.tick, sent: pick?.sent_tick ?? null, attempts: pick?.attempts ?? null,
    bundled: pick?.bundle_tick ?? null, applied, refused: pick?.refused_tick ?? null,
    bodies: pick?.bodies_at_refusal, now: st.tick, rtt_ms: r?.rtt_ms ?? null,
    echo_ms: r?.input_delay_ms, queued_bytes: pend.bytes, reconnects: st.reconnects,
  });
}

export function livePicker(log, send) {
  const pending = new Map(); // page name -> pick window and attempted click
  const picks = [];
  const failures = [];
  return {
    picks,
    failures,
    /** Call once per loop iteration per page with its HUD snapshot and game state. */
    async step(p, s, st, label = '') {
      const banner = s.nodes['hud.banner.turn']?.value ?? '';
      const open = PICKING.test(banner);
      const pend = pending.get(p.name);
      const r = st.respawn;
      const click = async () => {
        const candidate = openPickSpot(s, r);
        if (!candidate) return null;
        const {spot, pt} = candidate;
        // The three commands travel on the same ordered connection. Waiting for a
        // rendered frame after each one can consume the last second of a real pick.
        await Promise.all([
          send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pt.x, y: pt.y }, p.sid),
          send('Input.dispatchMouseEvent', { type: 'mousePressed', x: pt.x, y: pt.y, button: 'left', buttons: 1, clickCount: 1 }, p.sid),
          send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: pt.x, y: pt.y, button: 'left', buttons: 0, clickCount: 1 }, p.sid),
        ]);
        return spot;
      };
      const ready = open && r?.open && r.view && r.spots?.length;
      if (!pend && ready) {
        const spot = await click();
        if (!spot) return;
        pending.set(p.name, {window: clickWindow(st), label, spot, tick: st.tick,
          clickCount: r.sent.count, bytes: await queuedBytes(p), reported: false});
        log(`${p.name}: clicked spot ${JSON.stringify(spot)} to drop in at tick ${st.tick} (${banner})${label ? ' ' + label : ''}`);
      } else if (pend && !st.catching_up) {
        const {start, end, sent} = pend.window;
        const event = r?.placement;
        const queued = await queuedBytes(p);
        if (queued != null) pend.bytes = Math.max(pend.bytes ?? 0, queued);
        if ((!event || event.tick <= start) && st.tick < end) {
          const elapsed = st.tick - pend.tick;
          const cell = r.sent.count > pend.clickCount ? r.sent.cell : null;
          const near = ([x, y]) => cell && Math.abs(x - cell[0]) <= 1 && Math.abs(y - cell[1]) <= 1;
          // A body may land or move away between submission, validation and
          // this sample. The actual BadRespawn answer wins over today's list.
          const choice = cell && r.pick?.deadline === end && near(r.pick.cell) ? r.pick : null;
          const refused = choice?.refused_tick > pend.tick || (r.refused && near(r.refused));
          if (!refused && elapsed >= LATE_TICKS && !pend.reported) {
            log(`${p.name}: waiting for a late pick ${delivery(st, pend)}`);
            pend.reported = true;
          }
          // Only try another click if the game refused this one, or the
          // click missed its target. The page resends an unanswered choice.
          const missed = !near(pend.spot) && elapsed >= LATE_TICKS;
          if (!refused && elapsed >= LIMIT_TICKS)
            throw Error(`${p.name}: unanswered respawn pick at ${JSON.stringify(pend.spot)} ${delivery(st, pend)}`);
          if (!ready || (!refused && !missed)) return;
          const spot = await click();
          if (!spot) return;
          log(`${p.name}: ${refused ? 'refused' : 'missed'} ${JSON.stringify(cell)} ${delivery(st, pend)}; clicked ${JSON.stringify(spot)} at tick ${st.tick}`);
          Object.assign(pend, {spot, tick: st.tick, clickCount: r.sent.count, bytes: queued, reported: false});
          return;
        }
        pending.delete(p.name);
        const after = (event?.tick ?? st.tick) - start;
        const pick = {page:p.name, at:start, after, banner, label:pend.label};
        if (event && !event.fallback && event.tick > start && event.tick <= end && r.sent.count > sent) {
          const delay = event.tick - pend.tick;
          const detail = delivery(st, pend, event.tick);
          if (delay > LIMIT_TICKS) throw Error(`${p.name}: respawn pick arrived too late ${detail}`);
          picks.push(pick);
          log(`${p.name}: dropped in ${after} ticks after the click (${banner})${delay >= LATE_TICKS ? ' late' : ''} ${detail}`);
        } else {
          failures.push(pick);
          log(`${p.name}: no confirmed choice between ticks ${start} and ${end} ${delivery(st, pend, event?.tick)}`);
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
export async function knockOutSelf(p, send, log, budgetMs = 60_000, others = []) {
  // The Ultimate first; the heavy standard spells too, in turn, since one Ultimate at the feet is
  // not lethal on every spawn and its cooldown is long (each slot that is cooling just refuses).
  const slots = [6, 5, 4, 2];
  const t0 = Date.now();
  for (let clicks = 0; ; clicks++) {
    const st = await p.game('state');
    if (st.respawn?.down > 0) {
      log(`${p.name}: knocked itself out at tick ${st.tick} after ${clicks} clicks`);
      return st;
    }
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
        `catching up ${st.catching_up}, respawn ${JSON.stringify({ ...st.respawn, spots: undefined })}, ${w})`);
    }
    const r = st.respawn;
    if (r?.alive && r.me && r.view) {
      await p.click(`btn.hud.spell.${slots[clicks % slots.length]}`);
      const pt = cellToScreen(r.view, r.map, [r.me[0], r.me[1] + 6]);
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
        await send('Input.dispatchMouseEvent', { type, x: pt.x, y: pt.y, button: type === 'mouseMoved' ? 'none' : 'left',
          buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 }, p.sid);
      }
    }
    await pause(150);
  }
}
