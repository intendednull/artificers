// Optional helper library for Artificers playtest strategies.
//
// Pure Node ESM, stdlib only. This is NOT a rigid DSL: a strategy module receives the full
// observation object and may use any of these helpers (or none of them). Everything here works
// from observation fields only, so it works on starter maps, custom maps, preset books and
// custom books alike.
//
// Coordinates follow the observation: pixels, x right, y DOWN. Angles follow the sim:
// 0 = right, 90 = up, 180 = left. 60 ticks = 1 second.

export const KIT_VERSION = 1;

// Desktop pointer charge: crates/client/src/input.rs FULL_CHARGE_SECS = 1.2 s.
export const FULL_CHARGE_MS = 1200;
// Touch pull-back slingshot constants (crates/client/src/pointer.rs).
export const SLINGSHOT_DEADZONE_PX = 16;
export const SLINGSHOT_MAX_PULL_PX = 120;
// Wind acceleration at wind 100 % / wind_pct 100 in Fx/tick^2 (sim/sim/spell.rs WIND_ACCEL),
// converted to px/tick^2.
const WIND_ACCEL_PX = 8 / 256;
const DEG = Math.PI / 180;

// ---------------------------------------------------------------------------- scalar / geometry

export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

export function round(v, digits = 0) {
  if (!Number.isFinite(v)) return 0;
  const m = 10 ** digits;
  return Math.round(v * m) / m;
}

export function normalizeDeg(deg) {
  const d = Number(deg) % 360;
  return d < 0 ? d + 360 : d;
}

export function angleDiff(a, b) {
  let d = normalizeDeg(a - b);
  if (d > 180) d -= 360;
  return d;
}

export function pointOf(p) {
  if (!p) return null;
  if (Array.isArray(p)) {
    const x = Number(p[0]);
    const y = Number(p[1]);
    return Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null;
  }
  if (typeof p === 'object') {
    if (Array.isArray(p.pos)) return pointOf(p.pos);
    if (p.pos && typeof p.pos === 'object') {
      const q = pointOf(p.pos);
      if (q) return q;
    }
    if ('x' in p && 'y' in p) {
      const x = Number(p.x);
      const y = Number(p.y);
      return Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null;
    }
  }
  return null;
}

export function dist(a, b) {
  const p = pointOf(a);
  const q = pointOf(b);
  if (!p || !q) return Infinity;
  return Math.hypot(q.x - p.x, q.y - p.y);
}

/** Direct bearing in degrees (0 = right, 90 = up, y down). */
export function bearingDeg(from, to) {
  const a = pointOf(from);
  const b = pointOf(to);
  if (!a || !b) return 0;
  return normalizeDeg(Math.atan2(-(b.y - a.y), b.x - a.x) / DEG);
}

/** World-space direction (y up) for an aim angle. */
export function worldDir(aimDeg) {
  const a = Number(aimDeg) * DEG;
  return { x: Math.cos(a), y: Math.sin(a) };
}

/** Screen-space direction (y down) for an aim angle. */
export function screenDir(aimDeg) {
  const a = Number(aimDeg) * DEG;
  return { x: Math.cos(a), y: -Math.sin(a) };
}

/** Rotate a bearing "upward" (toward 90 deg) by liftDeg, matching the sim's worked example. */
export function liftedAim(bearing, liftDeg = 0) {
  const b = normalizeDeg(bearing);
  const lift = Number(liftDeg) || 0;
  return normalizeDeg((b >= 90 && b <= 270 ? b - lift : b + lift));
}

// ---------------------------------------------------------------------------- observation facts

export function myArtificer(obs) {
  const list = Array.isArray(obs?.artificers) ? obs.artificers : [];
  return list.find((a) => a && a.you) ?? list.find((a) => a && a.id === obs?.you) ?? null;
}

export function allies(obs) {
  const me = myArtificer(obs);
  return (obs?.artificers ?? []).filter(
    (a) =>
      a &&
      !a.you &&
      !a.knocked_out &&
      (a.ally || (me && me.team && a.team && a.team === me.team)),
  );
}

export function foes(obs) {
  const me = myArtificer(obs);
  return (obs?.artificers ?? []).filter(
    (a) =>
      a &&
      !a.you &&
      !a.ally &&
      !a.knocked_out &&
      !(me && me.team && a.team && a.team === me.team) &&
      (a.hp === undefined || a.hp > 0),
  );
}

/** Nearest living opponent, augmented with `distance` and `bearing_deg` from you (or fromPos). */
export function nearestFoe(obs, fromPos = null) {
  const me = myArtificer(obs);
  const from = pointOf(fromPos) ?? pointOf(me);
  if (!from) return null;
  let best = null;
  for (const f of foes(obs)) {
    const p = pointOf(f);
    if (!p) continue;
    const d = dist(from, p);
    const b = bearingDeg(from, p);
    if (!best || d < best.distance) {
      const rel =
        f.rel && Number.isFinite(Number(f.rel.dist))
          ? f.rel
          : {
              dx: Math.round(p.x - from.x),
              up: Math.round(from.y - p.y),
              dist: Math.round(d),
              bearing_deg: Math.round(b),
            };
      best = { ...f, distance: d, bearing_deg: b, rel };
    }
  }
  return best;
}

export function readySpells(obs) {
  return (obs?.spells ?? []).filter(
    (s) => s && s.ready === true && !(Number(s.cd) > 0),
  );
}

export function spellBySlot(obs, slot) {
  return (obs?.spells ?? []).find((s) => Number(s.slot) === Number(slot)) ?? null;
}

export function pickReadySlot(obs, opts = {}) {
  let list = readySpells(obs);
  if (typeof opts.filter === 'function') list = list.filter(opts.filter);
  if (opts.preferUlt) {
    list = [...list].sort(
      (a, b) =>
        Number(Boolean(b.ult)) - Number(Boolean(a.ult)) ||
        Number(b.damage ?? 0) - Number(a.damage ?? 0) ||
        Number(a.slot) - Number(b.slot),
    );
  } else {
    list = [...list].sort((a, b) => Number(a.slot) - Number(b.slot));
  }
  return list[0] ?? null;
}

export function describeObservation(obs) {
  const me = myArtificer(obs);
  const foe = nearestFoe(obs);
  const ready = readySpells(obs);
  return {
    turn: obs?.turn ?? null,
    round: obs?.round ?? null,
    phase: obs?.phase ?? null,
    your_turn: Boolean(obs?.your_turn),
    you: obs?.you ?? me?.id ?? null,
    my_pos: me?.pos ?? null,
    my_hp: me?.hp ?? null,
    my_danger: me?.danger ?? null,
    nearest_foe: foe
      ? {
          id: foe.id,
          pos: foe.pos,
          hp: foe.hp,
          distance: round(foe.distance, 1),
          bearing_deg: round(foe.bearing_deg, 1),
        }
      : null,
    ready_slots: ready.map((s) => s.slot),
    spells: (obs?.spells ?? []).map((s) => ({
      slot: s.slot,
      ready: Boolean(s.ready),
      cd: s.cd ?? 0,
      ult: Boolean(s.ult),
      delivery: s.delivery ?? null,
    })),
    wind: obs?.wind ?? null,
    gravity: obs?.gravity ?? null,
    outcome: obs?.outcome ?? null,
  };
}

// ---------------------------------------------------------------------------- ballistics

export function gravityAccel(obs, spell) {
  const base = Number(obs?.g_px_per_tick2 ?? 0.19);
  const pct = Number(spell?.gravity_pct ?? 100);
  return (Number.isFinite(base) ? base : 0.19) * (Number.isFinite(pct) ? pct : 100) / 100;
}

export function windAccel(obs, spell) {
  const w = Number(obs?.wind ?? 0);
  const pct = Number(spell?.wind_pct ?? 100);
  return WIND_ACCEL_PX * (Number.isFinite(w) ? w : 0) * ((Number.isFinite(pct) ? pct : 100) / 100);
}

/**
 * Free-flight estimate for a flying spell (no terrain collision). `spell` is a slot from the
 * observation with `speed`, `gravity_pct`, `wind_pct`. Returns null for instant spells or when
 * speed is missing.
 */
export function simulateShot(obs, spell, opts = {}) {
  if (!spell || spell.speed == null || spell.instant != null) return null;
  const speed = Number(spell.speed);
  if (!(speed > 0)) return null;
  const from = pointOf(opts.from) ?? pointOf(myArtificer(obs));
  if (!from) return null;
  const power = clamp(Number(opts.power ?? 0.7), 0.01, 1);
  const aim = Number(opts.aim_deg ?? 0);
  const ticks = clamp(Math.round(Number(opts.ticks ?? 180)), 1, 600);
  const target = pointOf(opts.target);
  const dir = worldDir(aim);
  const v0 = speed * power;
  let vx = v0 * dir.x;
  let vy = -v0 * dir.y; // screen y is down
  let x = from.x;
  let y = from.y;
  const ax = windAccel(obs, spell);
  const ay = gravityAccel(obs, spell);
  const [aw, ah] = Array.isArray(obs?.arena) ? obs.arena : [512, 288];
  const path = [];
  let minDist = Infinity;
  let bestTick = 0;
  let bestPoint = null;
  let minFromDist = Infinity;
  for (let t = 1; t <= ticks; t++) {
    x += vx;
    y += vy;
    vx += ax;
    vy += ay;
    path.push({ x, y, tick: t });
    if (target) {
      const d = Math.hypot(x - target.x, y - target.y);
      if (d < minDist) {
        minDist = d;
        bestTick = t;
        bestPoint = { x, y };
      }
    }
    if (t > 3) {
      const df = Math.hypot(x - from.x, y - from.y);
      if (df < minFromDist) minFromDist = df;
    }
    if (y > ah + 260 || y < -500 || x < -350 || x > aw + 350) break;
  }
  return {
    path,
    end: { x, y },
    ticks: path.length,
    minDist,
    bestTick,
    bestPoint,
    minFromDist,
  };
}

export function ballisticPath(obs, spell, opts = {}) {
  const sim = simulateShot(obs, spell, opts);
  return sim ? sim.path : [];
}

/**
 * Estimate aim angle + power to hit `target` from where you stand (or opts.from), searching
 * lobbed arcs over the observation's gravity and wind. Returns:
 *   { aim_deg, power, miss, ticks, lift, instant, from, target }
 * `miss` is the closest approach (px) on the simulated path; use `ctx.preview(plan)` for the
 * authoritative terrain-aware check.
 */
export function estimateShot(obs, spell, target, opts = {}) {
  const targetPoint = pointOf(target) ?? pointOf(target?.pos);
  if (!targetPoint || !spell) return null;
  const from = pointOf(opts.from) ?? pointOf(myArtificer(obs));
  if (!from) return null;
  const basePower = clamp(Number(opts.power ?? 0.7), 0.01, 1);
  if (spell.instant != null || spell.speed == null) {
    return {
      aim_deg: round(normalizeDeg(bearingDeg(from, targetPoint)), 1),
      power: round(basePower, 2),
      miss: 0,
      ticks: 0,
      lift: 0,
      instant: true,
      from,
      target: targetPoint,
    };
  }
  const speed = Number(spell.speed);
  if (!(speed > 0)) return null;
  const ticks = clamp(Math.round(Number(opts.ticks ?? 180)), 1, 600);
  const powers = Array.isArray(opts.powers) && opts.powers.length
    ? opts.powers.map((p) => clamp(Number(p), 0.01, 1))
    : opts.power != null
      ? [basePower]
      : [0.55, 0.7, 0.85, 1.0];
  const bearing = bearingDeg(from, targetPoint);
  const evalAim = (power, lift) => {
    const sim = simulateShot(obs, spell, {
      from,
      aim_deg: liftedAim(bearing, lift),
      power,
      target: targetPoint,
      ticks,
    });
    return sim && Number.isFinite(sim.minDist) ? sim : null;
  };
  let best = null;
  const consider = (power, lift, sim) => {
    if (!sim) return;
    if (
      !best ||
      sim.minDist < best.miss - 0.25 ||
      (Math.abs(sim.minDist - best.miss) <= 0.25 && power > best.power)
    ) {
      best = { miss: sim.minDist, power, lift, ticks: sim.bestTick || sim.ticks };
    }
  };
  // Coarse lift sweep (-20..80 deg in 5 deg steps), then refine around the best.
  for (const power of powers) {
    for (let lift = -20; lift <= 80; lift += 5) {
      consider(power, lift, evalAim(power, lift));
    }
  }
  if (best) {
    const c = { ...best };
    for (let dl = -4; dl <= 4; dl += 0.5) {
      consider(c.power, c.lift + dl, evalAim(c.power, c.lift + dl));
    }
    const p0 = c.power;
    for (let dp = -0.12; dp <= 0.121; dp += 0.03) {
      const p = clamp(p0 + dp, 0.05, 1);
      consider(p, c.lift, evalAim(p, c.lift));
    }
  }
  if (!best) return null;
  return {
    aim_deg: round(liftedAim(bearing, best.lift), 1),
    power: round(best.power, 2),
    miss: round(best.miss, 2),
    ticks: best.ticks,
    lift: round(best.lift, 1),
    instant: false,
    from,
    target: targetPoint,
  };
}

/** Alias for estimateShot, for readability in strategies. */
export function lobEstimate(obs, spell, target, opts = {}) {
  return estimateShot(obs, spell, target, opts);
}

/**
 * A terrain-free self-blast sanity check used when no CLI preview is available (for example
 * inside the browser adapter). Prefer `ctx.preview(plan)` when it exists.
 */
export function heuristicSelfBlast(obs, spell, opts = {}) {
  if (!spell) return null;
  const radius = Number(spell.blast_radius ?? 0);
  if (!(radius > 0)) return null;
  const from = pointOf(opts.from) ?? pointOf(myArtificer(obs));
  if (!from) return null;
  const target = pointOf(opts.target);
  if (spell.instant != null || spell.speed == null) {
    if (target && dist(from, target) <= radius + 18) {
      return `target is within blast radius ${radius} + margin of you`;
    }
    return null;
  }
  if (target && dist(from, target) <= radius + 14) {
    return `target is within blast radius ${radius} + margin of you`;
  }
  const sim = simulateShot(obs, spell, {
    from,
    aim_deg: opts.aim_deg,
    power: opts.power,
    target,
    ticks: opts.ticks ?? 180,
  });
  if (sim && Number.isFinite(sim.minFromDist) && sim.minFromDist <= radius + 14) {
    return `shot path comes within ${round(sim.minFromDist, 1)} px of you (blast r${radius})`;
  }
  return null;
}

// ---------------------------------------------------------------------------- preview text parser

/** Parse the text output of `artificers-cli match preview`. Tolerant of missing sections. */
export function parsePreview(text) {
  const raw = String(text ?? '');
  const out = {
    raw,
    ok: !/cannot preview/i.test(raw),
    selfBlast: null,
    cannot: null,
    impact: null,
    closest: [],
    warnings: [],
    slot: null,
    aim_deg: null,
    power: null,
    power_pct: null,
    from: null,
    airburst: null,
    timedFuse: null,
    expired: null,
    noImpact: null,
  };
  let m;
  if ((m = raw.match(/preview slot (\d+)(?: \[ULT\])? at (-?[\d.]+)° power (\d+)% from \[(-?\d+), (-?\d+)\]/))) {
    out.slot = Number(m[1]);
    out.aim_deg = Number(m[2]);
    out.power = Number(m[3]) / 100;
    out.power_pct = Number(m[3]);
    out.from = [Number(m[4]), Number(m[5])];
  }
  if ((m = raw.match(/cannot preview:\s*(.+)/))) {
    out.cannot = m[1].trim();
    out.ok = false;
  }
  if ((m = raw.match(/WARNING \(self-blast guard[^)]*\):\s*(.+)/))) {
    out.selfBlast = m[1].trim();
  }
  for (const w of raw.matchAll(/^\s*WARNING:\s*(.+)$/gm)) {
    out.warnings.push(w[1].trim());
  }
  if ((m = raw.match(/impact(?: after (\d+) ticks)? at \[(-?\d+), (-?\d+)\] on (.+)/))) {
    out.impact = {
      tick: m[1] ? Number(m[1]) : null,
      at: [Number(m[2]), Number(m[3])],
      on: m[4].trim(),
    };
  }
  for (const c of raw.matchAll(/closest to (\S+) \(at \[(-?\d+), (-?\d+)\]\): (\d+) px, at \[(-?\d+), (-?\d+)\]/g)) {
    out.closest.push({
      id: c[1],
      pos: [Number(c[2]), Number(c[3])],
      dist: Number(c[4]),
      at: [Number(c[5]), Number(c[6])],
    });
  }
  if ((m = raw.match(/airburst after (\d+) ticks at \[(-?\d+), (-?\d+)\]/))) {
    out.airburst = { tick: Number(m[1]), at: [Number(m[2]), Number(m[3])] };
  }
  if ((m = raw.match(/timed fuse fires after (\d+) ticks at \[(-?\d+), (-?\d+)\]/))) {
    out.timedFuse = { tick: Number(m[1]), at: [Number(m[2]), Number(m[3])] };
  }
  if ((m = raw.match(/shot expired after (\d+) ticks at \[(-?\d+), (-?\d+)\]/))) {
    out.expired = { tick: Number(m[1]), at: [Number(m[2]), Number(m[3])] };
  }
  if ((m = raw.match(/no impact within (\d+) ticks/))) {
    out.noImpact = { ticks: Number(m[1]) };
  }
  out.safe = !out.cannot && !out.selfBlast;
  return out;
}

// ---------------------------------------------------------------------------- plan builders

export function castStep(slot, aim_deg, power, retreat = 'flee', extra = {}) {
  const cast = {
    slot: Number(slot),
    aim_deg: round(Number(aim_deg), 1),
    power: round(clamp(Number(power), 0.01, 1), 2),
  };
  if (retreat !== undefined && retreat !== null) cast.retreat = retreat;
  Object.assign(cast, extra);
  return { cast };
}

export function castStrokeStep(slot, points, retreat = 'flee', extra = {}) {
  const stroke = {
    slot: Number(slot),
    points: points.map((p) => {
      const q = pointOf(p);
      return [Math.round(q?.x ?? 0), Math.round(q?.y ?? 0)];
    }),
  };
  if (retreat !== undefined && retreat !== null) stroke.retreat = retreat;
  Object.assign(stroke, extra);
  return { cast_stroke: stroke };
}

export function moveToStep(x, y, max_ticks = 240) {
  return {
    move_to: {
      x: Math.round(Number(x)),
      y: Math.round(Number(y)),
      max_ticks: clamp(Math.round(Number(max_ticks) || 240), 1, 1800),
    },
  };
}

export function walkStep(dir, px) {
  return { walk: { dir: dir === 'left' ? 'left' : 'right', px: clamp(Math.round(Number(px)), 1, 1024) } };
}

export function hoverStep(ticks, dir = null) {
  const h = { ticks: clamp(Math.round(Number(ticks)), 1, 1800) };
  if (dir === 'left' || dir === 'right' || dir === 'up') h.dir = dir;
  return { hover: h };
}

export function waitStep(ticks) {
  return { wait: { ticks: clamp(Math.round(Number(ticks)), 1, 1800) } };
}

export function swiftStep(aim_deg, power) {
  return {
    swift: {
      aim_deg: round(Number(aim_deg), 1),
      power: round(clamp(Number(power), 0.01, 1), 2),
    },
  };
}

export function endTurnStep() {
  return { end_turn: null };
}

export function makePlan(...parts) {
  const steps = [];
  for (const p of parts) {
    if (!p) continue;
    if (Array.isArray(p)) steps.push(...p);
    else if (Array.isArray(p.steps)) steps.push(...p.steps);
    else steps.push(p);
  }
  return { steps };
}

export function planSteps(plan) {
  if (Array.isArray(plan)) return plan;
  if (plan && typeof plan === 'object' && Array.isArray(plan.steps)) return plan.steps;
  return [];
}

export function planHasEndTurn(plan) {
  return planSteps(plan).some((s) => s && typeof s === 'object' && 'end_turn' in s);
}

export function planHasCast(plan) {
  return planSteps(plan).some(
    (s) => s && typeof s === 'object' && ('cast' in s || 'cast_stroke' in s),
  );
}

// ---------------------------------------------------------------------------- terrain / positioning

export function skylineAt(obs, x) {
  if (!Array.isArray(obs?.skyline) || !obs.skyline.length) return null;
  const step = Number(obs.skyline_step ?? obs.map?.scale ?? 8) || 8;
  const idx = clamp(Math.floor(Number(x) / step), 0, obs.skyline.length - 1);
  return {
    y: Number(obs.skyline[idx]),
    x: idx * step + step / 2,
    index: idx,
    step,
  };
}

function isOpenMapCell(map, x, y) {
  if (!map || !Array.isArray(map.rows) || !map.rows.length) return true;
  const scale = Number(map.scale ?? 8) || 8;
  const ox = Number(map.origin?.[0] ?? 0);
  const oy = Number(map.origin?.[1] ?? 0);
  const c = Math.floor((x - ox) / scale);
  const r = Math.floor((y - oy) / scale);
  if (r < 0 || r >= map.rows.length) return true;
  const row = String(map.rows[r] ?? '');
  if (c < 0 || c >= row.length) return true;
  const ch = row[c];
  if (ch === ' ' || ch === '.' || (ch >= '1' && ch <= '9')) return true;
  const label = String(map.legend?.[ch] ?? '');
  if (!label) return true;
  return /empty|air|steam|smoke|gas|vapor|fog|mist|cloud|miasma|aether/i.test(label);
}

/** Highest reachable surface column near you (from the observation's skyline). */
export function pickHighGround(obs, opts = {}) {
  const me = myArtificer(obs);
  const mePos = pointOf(me);
  if (!mePos || !Array.isArray(obs?.skyline) || !obs.skyline.length) return null;
  const step = Number(obs.skyline_step ?? obs.map?.scale ?? 8) || 8;
  const arenaH = Number(obs?.arena?.[1] ?? 288);
  const maxDist = Number(opts.maxDist ?? 180);
  const minRise = Number(opts.minRise ?? 4);
  const preferX = opts.preferX != null ? Number(opts.preferX) : null;
  // Filter out solid map roofs/top-border ledges (e.g. y=13, y=24) and keep headroom above y.
  const minSurfaceY = Number(opts.minSurfaceY ?? 28);
  const minHeadroom = Number(opts.minHeadroom ?? 16);
  // Cap vertical climb by hover fuel (reserving margin for lateral drift and safe landing).
  const hoverRaw = opts.hoverFuel ?? me?.hover;
  const hoverFuel = hoverRaw != null && Number.isFinite(Number(hoverRaw))
    ? Math.max(0, Number(hoverRaw))
    : 100;
  const defaultMaxRise = 16 + hoverFuel * 0.75;
  const maxRise = Number(opts.maxRise ?? defaultMaxRise);
  const map = obs?.map ?? null;
  const mapScale = Number(map?.scale ?? step) || step;
  const cur = skylineAt(obs, mePos.x);
  if (!cur) return null;
  // Measure climb against the artificer's actual position, not the skyline above them
  // (when standing beneath a roof, `cur.y` is the roof top, not the floor).
  const refY = mePos.y;
  let best = null;
  for (let i = 0; i < obs.skyline.length; i++) {
    const sy = Number(obs.skyline[i]);
    if (!Number.isFinite(sy) || sy >= arenaH - 1) continue; // abyss/empty column
    if (sy < minSurfaceY) continue; // top-edge roof / ceiling band
    const rise = refY - sy;
    if (rise < minRise || rise > maxRise) continue;
    const x = i * step + step / 2;
    if (Math.abs(x - mePos.x) > maxDist) continue;
    const landingY = Math.round(sy - 8);
    if (landingY < minHeadroom) continue;
    if (map) {
      if (!isOpenMapCell(map, x, landingY)) continue;
      if (landingY - mapScale >= 0 && !isOpenMapCell(map, x, landingY - mapScale)) continue;
    }
    const score =
      sy +
      Math.abs(x - mePos.x) * 0.08 +
      (preferX != null ? Math.abs(x - preferX) * 0.04 : 0);
    if (!best || score < best.score) {
      best = {
        score,
        x: Math.round(x),
        y: landingY,
        surface_y: sy,
        rise,
      };
    }
  }
  if (!best) return null;
  return { x: best.x, y: best.y, surface_y: best.surface_y, rise: best.rise };
}

export function hazardsNear(obs, pos, radius = 40) {
  const p = pointOf(pos);
  if (!p) return [];
  const out = [];
  for (const h of obs?.hazards ?? []) {
    const b = h?.bbox;
    if (!Array.isArray(b) || b.length < 4) continue;
    const dx = Math.max(b[0] - p.x, 0, p.x - b[2]);
    const dy = Math.max(b[1] - p.y, 0, p.y - b[3]);
    const d = Math.hypot(dx, dy);
    if (d <= radius) out.push({ mat: h.mat, bbox: b, dist: round(d, 1), near: h.near ?? '' });
  }
  out.sort((a, b) => a.dist - b.dist);
  return out;
}

/** Pick a short retreat/cover point away from a threat, respecting `walk_room` when present. */
export function pickCoverPoint(obs, opts = {}) {
  const me = myArtificer(obs);
  const from = pointOf(opts.from) ?? pointOf(me);
  if (!from) return null;
  const arenaW = Number(obs?.arena?.[0] ?? 512);
  const maxDist = Number(opts.maxDist ?? 72);
  const threat = pointOf(opts.threat);
  let dir;
  if (threat && Math.abs(from.x - threat.x) >= 4) {
    dir = from.x < threat.x ? -1 : 1;
  } else if (me?.walk_room) {
    dir = Number(me.walk_room.right ?? 0) >= Number(me.walk_room.left ?? 0) ? 1 : -1;
  } else {
    dir = from.x < arenaW / 2 ? -1 : 1;
  }
  const room = me?.walk_room
    ? Math.max(0, Number(dir < 0 ? me.walk_room.left : me.walk_room.right) || 0)
    : maxDist;
  const step = Math.min(maxDist, room > 0 ? room : maxDist);
  const x = clamp(from.x + dir * step, 16, arenaW - 16);
  return { x: Math.round(x), y: Math.round(from.y), dir, distance: Math.abs(x - from.x) };
}

// ---------------------------------------------------------------------------- ui.md parsing

export function splitTableRow(line) {
  let s = String(line).trim();
  if (s.startsWith('|')) s = s.slice(1);
  if (s.endsWith('|')) s = s.slice(0, -1);
  const cells = [];
  let cur = '';
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === '\\' && s[i + 1] === '|') {
      cur += '|';
      i++;
    } else if (ch === '|') {
      cells.push(cur.trim());
      cur = '';
    } else {
      cur += ch;
    }
  }
  cells.push(cur.trim());
  return cells;
}

const cleanCell = (v) => {
  const s = String(v ?? '').trim();
  return s === '—' ? '' : s;
};

function parseBounds(s) {
  const t = String(s ?? '').trim();
  if (!t || t === 'none') return null;
  const nums = t.split(',').map((x) => Number(x.trim()));
  if (nums.length !== 4 || nums.some((n) => !Number.isFinite(n))) return null;
  return { x: nums[0], y: nums[1], w: nums[2], h: nums[3] };
}

function parsePair(s) {
  const m = String(s ?? '').match(/^(-?\d+),\s*(-?\d+)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
}

function parseKvLine(line) {
  const out = {};
  for (const part of String(line).split(' | ')) {
    const idx = part.indexOf(':');
    if (idx < 0) continue;
    const k = part.slice(0, idx).trim();
    const v = part.slice(idx + 1).trim();
    if (k) out[k] = v;
  }
  return out;
}

/**
 * Tolerant parser for `seat-ctl.mjs read <seat>` ui.md. Always returns the header, nodes and
 * events; Arena State fields are filled when present. Missing sections do not throw.
 */
export function parseUiMd(text) {
  const raw = String(text ?? '');
  const header = {};
  const nodes = {};
  const events = [];
  const arena = {
    map: null,
    sandbox: null,
    phase: null,
    round: null,
    turn: null,
    active_seat: null,
    your_seats: null,
    ticks_left: null,
    outcome: null,
    arena: null,
    ppc: null,
    you: null,
    your_turn: null,
    wind: null,
    gravity: null,
    sudden_death: null,
    artificers: [],
    spells: [],
    hazards: [],
    hazards_text: null,
  };
  let section = 'header';
  let tableLines = [];

  const flushTable = () => {
    if (tableLines.length < 2) {
      tableLines = [];
      return;
    }
    const rows = tableLines.map(splitTableRow);
    const head = rows[0].map((c) => c.toLowerCase());
    const body = rows.slice(1).filter((r) => !r.every((c) => /^:?-+:?$/.test(c) || c === ''));
    if (section.startsWith('Arena State')) {
      if (head.includes('team') && head.includes('hp')) {
        for (const r of body) {
          if (r.length < 10) continue;
          const [id, team, rel, hpRaw, worldRaw, screenRaw, statusRaw, standingRaw, losRaw, dangerRaw] = r;
          const hpText = cleanCell(hpRaw);
          const knocked = /^ko$/i.test(hpText);
          const world = parsePair(worldRaw);
          const screen = parsePair(screenRaw);
          const statusText = cleanCell(statusRaw);
          const standing = cleanCell(standingRaw);
          const losText = cleanCell(losRaw);
          const danger = cleanCell(dangerRaw);
          const relText = cleanCell(rel).toUpperCase();
          arena.artificers.push({
            id: cleanCell(id),
            team: cleanCell(team),
            you: relText === 'YOU',
            ally: relText === 'ALLY',
            knocked_out: knocked,
            hp: knocked ? 0 : Number.parseInt(hpText, 10) || 0,
            pos: world,
            approx_screen: screen,
            status: statusText ? statusText.split(',').map((s) => s.trim()).filter(Boolean) : [],
            standing_on: standing || null,
            los: losText
              ? losText === 'clear'
                ? { clear: true }
                : { clear: false, blocked_by: (losText.match(/^blocked\((.*)\)$/) || [])[1] ?? losText }
              : undefined,
            danger: danger || null,
          });
        }
      } else if (head.includes('slot') && head.includes('ready')) {
        for (const r of body) {
          if (r.length < 7) continue;
          const [slotRaw, name, cdRaw, readyRaw, ultRaw, delivery, summary] = r;
          const cdMatch = String(cdRaw).match(/(\d+)\s*\/\s*(\d+)/);
          arena.spells.push({
            slot: Number.parseInt(cleanCell(slotRaw), 10),
            name: cleanCell(name),
            cd: cdMatch ? Number(cdMatch[1]) : 0,
            cooldown: cdMatch ? Number(cdMatch[2]) : 0,
            ready: /^yes$/i.test(cleanCell(readyRaw)),
            ult: /^ult$/i.test(cleanCell(ultRaw)),
            delivery: cleanCell(delivery),
            summary: cleanCell(summary),
          });
        }
      }
    } else if (section.startsWith('Visible Nodes') && head.includes('role') && head.includes('bounds')) {
      for (const r of body) {
        if (r.length < 6) continue;
        const [idRaw, role, label, value, flagsRaw, boundsRaw] = r;
        const id = cleanCell(idRaw).replace(/^`+|`+$/g, '').trim();
        if (!id) continue;
        const flags = cleanCell(flagsRaw)
          .split(',')
          .map((f) => f.trim())
          .filter(Boolean);
        nodes[id] = {
          id,
          role: cleanCell(role),
          label: cleanCell(label),
          value: cleanCell(value),
          flags,
          enabled: flags.includes('enabled') && !flags.includes('disabled'),
          selected: flags.includes('selected'),
          bounds: parseBounds(boundsRaw),
        };
      }
    }
    tableLines = [];
  };

  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith('## ')) {
      flushTable();
      section = trimmed.slice(3).trim();
      continue;
    }
    if (trimmed.startsWith('|')) {
      tableLines.push(trimmed);
      continue;
    }
    flushTable();
    if (section === 'header') {
      const hm = trimmed.match(/^- ([a-z0-9_]+): (.*)$/);
      if (hm) header[hm[1]] = hm[2].trim();
      continue;
    }
    if (section.startsWith('Arena State')) {
      if (trimmed.startsWith('- map:')) {
        const kv = parseKvLine(trimmed.slice(2).trim());
        arena.map = kv.map ?? null;
        arena.sandbox = kv.sandbox === 'true';
        arena.phase = kv.phase ?? null;
        arena.round = kv.round != null && Number.isFinite(Number(kv.round)) ? Number(kv.round) : kv.round ?? null;
        arena.turn = kv.turn != null && Number.isFinite(Number(kv.turn)) ? Number(kv.turn) : kv.turn ?? null;
        arena.active_seat = kv.active_seat && kv.active_seat !== 'none' ? kv.active_seat : null;
        arena.ticks_left = kv.ticks_left && kv.ticks_left !== 'none' ? kv.ticks_left : null;
        if (kv.your_seats) {
          try {
            arena.your_seats = JSON.parse(kv.your_seats);
          } catch {
            arena.your_seats = kv.your_seats;
          }
        }
      } else if (trimmed.startsWith('- outcome:')) {
        const v = trimmed.slice('- outcome:'.length).trim();
        try {
          arena.outcome = JSON.parse(v);
        } catch {
          arena.outcome = v || null;
        }
      } else if (trimmed.startsWith('- arena:')) {
        const rest = trimmed.slice('- arena:'.length).trim();
        const parts = rest.split(' | ');
        const first = parts[0] ?? '';
        const dim = first.match(/(\d+)\s*x\s*(\d+)/);
        if (dim) arena.arena = [Number(dim[1]), Number(dim[2])];
        const ppc = first.match(/ppc=([\d.]+)/);
        if (ppc) arena.ppc = Number(ppc[1]);
        const kv = parseKvLine(rest);
        arena.you = kv.you && kv.you !== 'none' ? kv.you : null;
        if (kv.your_turn != null) arena.your_turn = kv.your_turn === 'true';
        if (kv.wind != null && Number.isFinite(Number(kv.wind))) arena.wind = Number(kv.wind);
        if (kv.gravity != null && Number.isFinite(Number(kv.gravity))) arena.gravity = Number(kv.gravity);
        arena.sudden_death = kv.sudden_death ?? null;
      } else if (trimmed.startsWith('- hazards:')) {
        arena.hazards_text = trimmed.slice('- hazards:'.length).trim();
      }
      continue;
    }
    if (section.startsWith('Recent Events')) {
      if (trimmed.startsWith('- ') && trimmed !== '- (none)') events.push(trimmed.slice(2).trim());
    }
  }
  flushTable();

  const viewport = { w: 1280, h: 720, touch: false, layout: null };
  const vp = String(header.viewport ?? '').match(/(\d+)\s*x\s*(\d+)\s*(?:\(touch:\s*(true|false),\s*layout:\s*([^)]+)\))?/);
  if (vp) {
    viewport.w = Number(vp[1]);
    viewport.h = Number(vp[2]);
    viewport.touch = vp[3] === 'true';
    viewport.layout = vp[4]?.trim() ?? null;
  }
  const modals =
    !header.modals || header.modals === 'none'
      ? []
      : header.modals.split(',').map((s) => s.trim()).filter(Boolean);
  const screen = header.screen && header.screen !== 'unknown' ? header.screen : null;
  const banner = nodes['hud.banner.turn'];
  let myTurn;
  if (arena && typeof arena.your_turn === 'boolean') myTurn = arena.your_turn;
  else myTurn = banner?.selected === true || banner?.value === 'Your Turn' || header.whose_turn === 'Your Turn';
  const phase =
    (header.turn_phase && header.turn_phase !== 'none' ? header.turn_phase : null) ??
    nodes['hud.phase']?.value ??
    arena.phase ??
    null;
  const over = modals.includes('modal.post_match') || Boolean(arena.outcome);
  return {
    text: raw,
    header,
    viewport,
    modals,
    arena,
    nodes,
    events,
    screen,
    phase,
    myTurn,
    over,
    seat: header.seat ?? null,
  };
}

/** Build a CLI-observation-shaped object from parsed ui.md (missing fields stay null). */
export function uiToObservation(ui) {
  const a = ui?.arena ?? {};
  const [aw, ah] = Array.isArray(a.arena) ? a.arena : [512, 288];
  const my = (a.artificers ?? []).find((x) => x.you) ?? (a.artificers ?? []).find((x) => x.id === a.you) ?? null;
  const artificers = (a.artificers ?? []).map((x) => {
    const base = {
      id: x.id,
      team: x.team,
      you: Boolean(x.you),
      ally: Boolean(x.ally),
      pos: x.pos,
      hp: x.hp,
      knocked_out: Boolean(x.knocked_out),
      grounded: true,
      status: x.status ?? [],
      standing_on: x.standing_on ?? null,
      danger: x.danger ?? null,
      los: x.los,
    };
    if (x.pos && my?.pos && !x.you) {
      const dx = x.pos[0] - my.pos[0];
      const up = my.pos[1] - x.pos[1];
      const d = Math.hypot(dx, up);
      const b = normalizeDeg(Math.atan2(up, dx) / DEG);
      base.rel = { dx, up, dist: Math.round(d), bearing_deg: Math.round(b) };
      base.distance = d;
      base.bearing_deg = b;
    }
    return base;
  });
  const spells = (a.spells ?? []).map((s) => ({
    slot: s.slot,
    name: s.name,
    modules: [],
    delivery: s.delivery,
    cooldown: s.cooldown ?? s.cd ?? 0,
    cd: s.cd ?? 0,
    ready: Boolean(s.ready),
    ult: Boolean(s.ult),
    damage: 0,
    speed: null,
    gravity_pct: null,
    wind_pct: null,
    summary: s.summary,
  }));
  const gravity = Number.isFinite(Number(a.gravity)) ? Number(a.gravity) : 1;
  return {
    v: null,
    source: 'ui.md',
    turn: a.turn != null && Number.isFinite(Number(a.turn)) ? Number(a.turn) : null,
    round: a.round != null && Number.isFinite(Number(a.round)) ? Number(a.round) : null,
    phase: ui?.phase ?? null,
    arena: [aw, ah],
    you: a.you ?? my?.id ?? null,
    your_turn: Boolean(ui?.myTurn),
    wind: Number.isFinite(Number(a.wind)) ? Number(a.wind) : 0,
    gravity,
    g_px_per_tick2: 0.19 * gravity,
    sudden_death: {},
    artificers,
    spells,
    swift: null,
    hazards: [],
    events: ui?.events ?? [],
    outcome: a.outcome ?? null,
  };
}

// ---------------------------------------------------------------------------- browser (seat-ctl) helpers

export function browserWaitTurnOp(timeout_ms = 65000) {
  return { op: 'wait', until: { my_turn: true, phase: 'action' }, timeout_ms };
}

export function browserWorldToScreen(ui, pos) {
  const p = pointOf(pos);
  if (!p) return null;
  const [aw, ah] = Array.isArray(ui?.arena?.arena) ? ui.arena.arena : [512, 288];
  const w = ui?.viewport?.w ?? 1280;
  const h = ui?.viewport?.h ?? 720;
  const ppc = Number(ui?.arena?.ppc) > 0 ? Number(ui.arena.ppc) : Math.min(w / aw, h / ah);
  return {
    x: Math.round(w / 2 + (p.x - aw / 2) * ppc),
    y: Math.round(h / 2 + (p.y - ah / 2) * ppc),
  };
}

export function browserMyScreen(ui) {
  const a = ui?.arena;
  if (!a) return null;
  const my = (a.artificers ?? []).find((x) => x.you) ?? (a.artificers ?? []).find((x) => x.id === a.you);
  if (!my) return null;
  if (my.approx_screen) return { x: my.approx_screen[0], y: my.approx_screen[1] };
  if (my.pos) return browserWorldToScreen(ui, my.pos);
  return null;
}

function nodeBlocksPoint(ui, x, y) {
  for (const n of Object.values(ui?.nodes ?? {})) {
    if (!n?.bounds) continue;
    if (String(n.id).startsWith('canvas.')) continue;
    if (String(n.role).toLowerCase() === 'canvas') continue;
    const b = n.bounds;
    if (b.w <= 0 || b.h <= 0) continue;
    if (x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h) return true;
  }
  return false;
}

export function browserFindFreePoint(ui, preferred, opts = {}) {
  const w = ui?.viewport?.w ?? 1280;
  const h = ui?.viewport?.h ?? 720;
  const margin = Number(opts.margin ?? 10);
  const pref = pointOf(preferred) ?? { x: w / 2, y: h / 2 };
  const offsets = [
    [0, 0],
    [0, -60],
    [60, 0],
    [-60, 0],
    [0, 60],
    [90, -40],
    [-90, -40],
    [0, -120],
  ];
  for (const [dx, dy] of offsets) {
    const x = clamp(pref.x + dx, margin, w - margin);
    const y = clamp(pref.y + dy, margin, h - margin);
    if (!nodeBlocksPoint(ui, x, y)) return { x: Math.round(x), y: Math.round(y) };
  }
  return {
    x: Math.round(clamp(pref.x, margin, w - margin)),
    y: Math.round(clamp(pref.y, margin, h - margin)),
  };
}

/** A viewport point along the aim direction from your artificer, avoiding HUD nodes. */
export function browserAimPoint(ui, aimDeg, opts = {}) {
  const w = ui?.viewport?.w ?? 1280;
  const h = ui?.viewport?.h ?? 720;
  const margin = Number(opts.margin ?? 10);
  const distance = Number(opts.distance ?? 150);
  const my = browserMyScreen(ui);
  if (!my) {
    const fallback = { x: Math.round(w * 0.7), y: Math.round(h * 0.35) };
    return browserFindFreePoint(ui, fallback, { margin });
  }
  const d = screenDir(aimDeg);
  for (const mult of [1, 0.7, 0.5, 1.3, 0.35, 1.6]) {
    const x = my.x + d.x * distance * mult;
    const y = my.y + d.y * distance * mult;
    if (x < margin || x > w - margin || y < margin || y > h - margin) continue;
    if (!nodeBlocksPoint(ui, x, y)) return { x: Math.round(x), y: Math.round(y) };
  }
  const x = clamp(my.x + d.x * distance, margin, w - margin);
  const y = clamp(my.y + d.y * distance, margin, h - margin);
  return { x: Math.round(x), y: Math.round(y) };
}

export function browserSelectSpellOps(ui, slot) {
  const n = Number(slot);
  const idx = n - 1;
  const node = ui?.nodes?.[`btn.hud.spell.${idx}`];
  if (node && node.enabled && node.bounds) return [{ op: 'click', id: node.id }];
  return [{ op: 'key', key: `Digit${n}` }];
}

function holdOp(ui, { dx = 0, hover = false, ms = 400 }) {
  const msClamped = clamp(Math.round(ms), 60, 2000);
  const touch = Boolean(ui?.viewport?.touch);
  if (touch) {
    const ids = [];
    if (hover) ids.push('hold.hud.touch.hover');
    if (dx < 0) ids.push('hold.hud.touch.left');
    if (dx > 0) ids.push('hold.hud.touch.right');
    if (!ids.length) return [];
    return [ids.length === 1 ? { op: 'hold', id: ids[0], ms: msClamped } : { op: 'hold', ids, ms: msClamped }];
  }
  const keys = [];
  if (hover) keys.push('Space');
  if (dx < 0) keys.push('KeyA');
  if (dx > 0) keys.push('KeyD');
  if (!keys.length) return [];
  return [keys.length === 1 ? { op: 'hold', key: keys[0], ms: msClamped } : { op: 'hold', keys, ms: msClamped }];
}

export function browserRetreatOps(ui, opts = {}) {
  const retreat = opts.retreat ?? 'flee';
  const obs = opts.observation ?? uiToObservation(ui);
  const me = myArtificer(obs);
  const mePos = pointOf(me);
  let dx = 0;
  let hover = false;
  let ms = Number(opts.ms ?? 400);
  if (retreat === 'stay') return [];
  if (typeof retreat === 'object' && retreat && Array.isArray(retreat.to)) {
    const target = pointOf(retreat.to);
    if (!target || !mePos) return [];
    dx = target.x < mePos.x - 2 ? -1 : target.x > mePos.x + 2 ? 1 : 0;
    hover = target.y < mePos.y - 8;
    const d = Math.hypot(target.x - mePos.x, target.y - mePos.y);
    ms = clamp(Math.round((d / 60) * 1000), 120, 1200);
  } else if (retreat === 'left') {
    dx = -1;
  } else if (retreat === 'right') {
    dx = 1;
  } else if (retreat === 'hover_left') {
    dx = -1;
    hover = true;
  } else if (retreat === 'hover_right') {
    dx = 1;
    hover = true;
  } else {
    const foe = nearestFoe(obs);
    const foePos = pointOf(foe);
    if (mePos && foePos) dx = mePos.x <= foePos.x ? -1 : 1;
    else dx = -1;
  }
  return holdOp(ui, { dx, hover, ms });
}

export function browserCastDesktopOps(ui, opts = {}) {
  const slot = Number(opts.slot);
  const aim = Number(opts.aim_deg ?? 0);
  const power = clamp(Number(opts.power ?? 0.7), 0.01, 1);
  const ops = [];
  if (opts.includeSelect !== false) ops.push(...browserSelectSpellOps(ui, slot));
  const point = browserAimPoint(ui, aim, { distance: opts.distance ?? 150 });
  const holdMs = clamp(Math.round(power * FULL_CHARGE_MS), 120, FULL_CHARGE_MS);
  ops.push({ op: 'click_at', x: point.x, y: point.y, hold_ms: holdMs });
  if (opts.waitAfter !== false) {
    ops.push({ op: 'wait', until: { not_phase: 'action' }, timeout_ms: opts.castWaitMs ?? 6000 });
  }
  ops.push(...browserRetreatOps(ui, { retreat: opts.retreat ?? 'flee', observation: opts.observation }));
  return ops;
}

export function browserCastTouchOps(ui, opts = {}) {
  const slot = Number(opts.slot);
  const aim = Number(opts.aim_deg ?? 0);
  const power = clamp(Number(opts.power ?? 0.7), 0.05, 1);
  const ops = [];
  if (opts.includeSelect !== false) ops.push(...browserSelectSpellOps(ui, slot));
  const w = ui?.viewport?.w ?? 1280;
  const h = ui?.viewport?.h ?? 720;
  const margin = 10;
  const pullLen = Math.max(SLINGSHOT_DEADZONE_PX + 2, SLINGSHOT_DEADZONE_PX + power * (SLINGSHOT_MAX_PULL_PX - SLINGSHOT_DEADZONE_PX));
  const a = (aim * DEG);
  // anchor - current = screenAimDir * pullLen  =>  current = anchor - screenAimDir * pullLen.
  const pvx = -Math.cos(a) * pullLen;
  const pvy = Math.sin(a) * pullLen;
  const pref = browserMyScreen(ui) ?? { x: Math.round(w * 0.56), y: Math.round(h * 0.44) };
  const minX = margin - Math.min(0, pvx);
  const maxX = w - margin - Math.max(0, pvx);
  const minY = margin - Math.min(0, pvy);
  const maxY = h - margin - Math.max(0, pvy);
  const anchor = browserFindFreePoint(
    ui,
    { x: clamp(pref.x, minX, maxX), y: clamp(pref.y, minY, maxY) },
    { margin },
  );
  anchor.x = Math.round(clamp(anchor.x, minX, maxX));
  anchor.y = Math.round(clamp(anchor.y, minY, maxY));
  const to = { x: Math.round(anchor.x + pvx), y: Math.round(anchor.y + pvy) };
  ops.push({
    op: 'drag',
    from: [anchor.x, anchor.y],
    to: [to.x, to.y],
    steps: 8,
    step_ms: 24,
  });
  if (opts.waitAfter !== false) {
    ops.push({ op: 'wait', until: { not_phase: 'action' }, timeout_ms: opts.castWaitMs ?? 6000 });
  }
  ops.push(...browserRetreatOps(ui, { retreat: opts.retreat ?? 'flee', observation: opts.observation }));
  return ops;
}

export function browserPassOps(ui) {
  const node =
    ui?.nodes?.['btn.hud.touch.pass'] ??
    ui?.nodes?.['btn.hud.pass'] ??
    Object.values(ui?.nodes ?? {}).find((n) => String(n.id).endsWith('.pass') && n.enabled);
  if (node && node.enabled && node.bounds) {
    return [
      { op: 'click', id: node.id },
      { op: 'wait', ms: 120 },
      { op: 'click', id: node.id },
    ];
  }
  // Desktop Pass has no HUD button: it is the PassTurn keybinding (Enter by default).
  if (!ui?.viewport?.touch) {
    return [{ op: 'key', key: 'Enter' }];
  }
  return [];
}

function browserMoveOps(ui, fromPos, toPos) {
  const a = pointOf(fromPos);
  const b = pointOf(toPos);
  if (!a || !b) return [];
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const distPx = Math.hypot(dx, dy);
  if (distPx < 3) return [];
  const ms = clamp(Math.round((distPx / 60) * 1000), 80, 1600);
  const ops = [];
  const dir = dx < -3 ? -1 : dx > 3 ? 1 : 0;
  const hover = dy < -8;
  if (dir !== 0 || hover) ops.push(...holdOp(ui, { dx: dir, hover, ms }));
  return ops;
}

export function parseDoAcks(stdout) {
  const lines = String(stdout ?? '').split(/\r?\n/);
  const acks = [];
  let inAcksSection = false;
  let sawAcksHeader = false;
  for (const line of lines) {
    const trimmed = line.trim();
    if (trimmed === '=== ACKS ===') {
      inAcksSection = true;
      sawAcksHeader = true;
      continue;
    }
    if (trimmed === '=== UI ===') {
      if (inAcksSection) break;
      continue;
    }
    if (!trimmed.startsWith('{')) continue;
    if (!inAcksSection && sawAcksHeader) continue;
    if (!inAcksSection && !trimmed.startsWith('{"seq":')) continue;
    try {
      const obj = JSON.parse(trimmed);
      if (obj && typeof obj === 'object' && typeof obj.ok === 'boolean') {
        acks.push(obj);
      }
    } catch {
      // Ignore non-JSON or malformed lines.
    }
  }
  return {
    acks,
    failed: acks.filter((a) => a.ok === false),
    ok: acks.every((a) => a.ok !== false),
  };
}

/**
 * Convert a TurnPlan (the same JSON shape CLI matches use) into batched seat-ctl ops.
 * Supports move_to, walk, hover, wait, cast and end_turn. cast_stroke/swift are skipped with a
 * warning in `ops.warnings`; browser-native strategies can return raw ops instead.
 */
export function browserPlanToOps(ui, plan, opts = {}) {
  let value = plan;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value);
    } catch {
      value = [];
    }
  }
  const steps = planSteps(value);
  const warnings = [];
  if (!steps.length) {
    const ops = [];
    ops.warnings = warnings;
    return ops;
  }
  const ops = [];
  // A bare end_turn returned while it is not even your Action turn usually means "nothing to do
  // right now" (e.g. a CLI strategy reused in the browser adapter). Return no ops so the caller
  // can batch a wait-for-turn + cast via browserSafeOps instead of passing on your real turn.
  if (
    steps.length === 1 &&
    steps[0] &&
    typeof steps[0] === 'object' &&
    'end_turn' in steps[0] &&
    !ui?.over &&
    (ui?.phase !== 'action' || !ui?.myTurn)
  ) {
    ops.warnings = warnings;
    return ops;
  }
  const inMatch = ui?.screen === 'screen.match_hud' || Boolean(ui?.arena?.artificers?.length);
  if (inMatch && !ui.over && (ui.phase !== 'action' || !ui.myTurn) && opts.waitForTurn !== false) {
    ops.push(browserWaitTurnOp(opts.turnWaitMs ?? 65000));
  }
  const obs = uiToObservation(ui);
  const me = myArtificer(obs);
  for (const step of steps) {
    if (!step || typeof step !== 'object' || Array.isArray(step)) continue;
    if ('move_to' in step) {
      const mt = step.move_to ?? {};
      if (me?.pos) ops.push(...browserMoveOps(ui, me.pos, { x: mt.x, y: mt.y }));
      else warnings.push('move_to skipped: no arena position');
      continue;
    }
    if ('walk' in step) {
      const w = step.walk ?? {};
      const ms = clamp(Math.round((Number(w.px ?? 0) / 60) * 1000), 60, 2000);
      ops.push(...holdOp(ui, { dx: w.dir === 'left' ? -1 : 1, ms }));
      continue;
    }
    if ('hover' in step) {
      const h = step.hover ?? {};
      const ms = clamp(Math.round((Number(h.ticks ?? 30) / 60) * 1000), 60, 2000);
      const dx = h.dir === 'left' ? -1 : h.dir === 'right' ? 1 : 0;
      ops.push(...holdOp(ui, { dx, hover: true, ms }));
      continue;
    }
    if ('wait' in step) {
      const ticks = Number(step.wait?.ticks ?? 30);
      ops.push({ op: 'wait', ms: clamp(Math.round((ticks / 60) * 1000), 1, 60000) });
      continue;
    }
    if ('swift' in step) {
      warnings.push('swift step skipped by browser adapter');
      continue;
    }
    if ('cast' in step) {
      const c = step.cast ?? {};
      const castOpts = {
        slot: c.slot,
        aim_deg: c.aim_deg,
        power: c.power,
        retreat: c.retreat ?? 'flee',
        observation: obs,
      };
      if (ui?.viewport?.touch) ops.push(...browserCastTouchOps(ui, castOpts));
      else ops.push(...browserCastDesktopOps(ui, castOpts));
      break;
    }
    if ('cast_stroke' in step) {
      warnings.push('cast_stroke step skipped by browser adapter');
      break;
    }
    if ('end_turn' in step) {
      const passOps = browserPassOps(ui);
      ops.push(...passOps);
      ops.explicitEndTurn = true;
      if (!passOps.length) {
        warnings.push('end_turn requested but no pass button is available in this viewport');
      }
      break;
    }
  }
  ops.warnings = warnings;
  return ops;
}

/**
 * Safe default browser batch: waits for your turn (inside the same `do` call), selects a ready
 * spell and casts it at the nearest foe, then retreats. Never clicks Pass. Falls back to
 * node-based `btn.hud.spell.<0..6>` detection when Arena State fields are missing.
 */
export function browserSafeOps(ui, opts = {}) {
  if (!ui || ui.over) return [];
  const ops = [];
  const inMatch = ui.screen === 'screen.match_hud' || Boolean(ui.arena?.artificers?.length) || Boolean(ui.arena?.spells?.length);
  const needWait = inMatch && (ui.phase !== 'action' || !ui.myTurn);
  if (needWait) ops.push(browserWaitTurnOp(opts.turnWaitMs ?? 65000));
  const obs = uiToObservation(ui);
  const me = myArtificer(obs);
  const foe = nearestFoe(obs);
  const ready = readySpells(obs);
  let slot = ready[0]?.slot ?? null;
  if (slot == null) {
    for (let i = 0; i < 7; i++) {
      const n = ui?.nodes?.[`btn.hud.spell.${i}`];
      if (n && n.enabled && !n.flags?.includes('disabled') && n.bounds) {
        slot = i + 1;
        break;
      }
    }
  }
  if (slot == null) return ops;
  const aim = foe ? foe.bearing_deg : 45;
  const castOpts = {
    slot,
    aim_deg: aim,
    power: opts.power ?? 0.7,
    retreat: opts.retreat ?? 'flee',
    observation: obs,
  };
  if (ui?.viewport?.touch) ops.push(...browserCastTouchOps(ui, castOpts));
  else ops.push(...browserCastDesktopOps(ui, castOpts));
  return ops;
}
