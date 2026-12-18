import {
  nearestFoe,
  readySpells,
  estimateShot,
  liftedAim,
  normalizeDeg,
  castStep,
  makePlan,
  endTurnStep,
  heuristicSelfBlast,
} from '../strategy-kit.mjs';

export const meta = {
  name: 'example-aimed',
  description: 'Safe aimed cast at the nearest opponent: estimates the arc, previews for self-blast, retreats, and never idles while a spell is ready.',
  author: 'playtest-tooling',
  notes: 'Works on any map and any preset/custom book using observation fields only. Falls back to allow_self_blast only when every ready cast previews as self-blast.',
};

function aimCandidates(obs, spell, foe, me) {
  const est = estimateShot(obs, spell, foe.pos, { from: me?.pos });
  const bearing = foe.bearing_deg ?? 0;
  const list = [];
  if (est) list.push({ aim_deg: est.aim_deg, power: est.power });
  list.push({ aim_deg: liftedAim(bearing, 20), power: 0.7 });
  list.push({ aim_deg: liftedAim(bearing, 35), power: 0.8 });
  list.push({ aim_deg: normalizeDeg(bearing), power: 0.7 });
  const seen = new Set();
  return list.filter((a) => {
    const k = `${Number(a.aim_deg).toFixed(1)}:${Number(a.power).toFixed(2)}`;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

async function safeToCast(obs, ctx, spell, me, foe, plan, aim) {
  if (ctx?.preview) {
    try {
      const p = await ctx.preview(plan, { ticks: 180 });
      if (p.selfBlast || p.cannot) return false;
      return true;
    } catch {
      // Fall through to the terrain-free heuristic.
    }
  }
  return !heuristicSelfBlast(obs, spell, {
    from: me?.pos,
    aim_deg: aim.aim_deg,
    power: aim.power,
    target: foe.pos,
  });
}

export default async function plan(obs, ctx) {
  if (!obs?.your_turn) return makePlan(endTurnStep());
  const me = obs.artificers?.find((a) => a.you) ?? null;
  const foe = nearestFoe(obs);
  const ready = readySpells(obs);
  if (!ready.length) return makePlan(endTurnStep());
  if (!foe) return makePlan(endTurnStep());

  const rej = Number(ctx?.rejections?.length ?? 0);
  const shift = rej % ready.length;
  const ordered = [...ready.slice(shift), ...ready.slice(0, shift)];
  let firstPlan = null;
  let firstSpell = null;
  let firstAim = null;

  for (const spell of ordered) {
    for (let a of aimCandidates(obs, spell, foe, me)) {
      if (rej > 0) a = { ...a, aim_deg: liftedAim(a.aim_deg, Math.min(25, rej * 8)) };
      const plan = makePlan(castStep(spell.slot, a.aim_deg, a.power, 'flee'));
      if (!firstPlan) {
        firstPlan = plan;
        firstSpell = spell;
        firstAim = a;
      }
      if (await safeToCast(obs, ctx, spell, me, foe, plan, a)) return plan;
    }
  }

  // Every ready cast previewed as self-blast: still cast (never idle) with the explicit bypass.
  if (firstPlan) {
    return makePlan(
      castStep(firstSpell.slot, firstAim.aim_deg, firstAim.power, 'flee', {
        allow_self_blast: true,
      }),
    );
  }
  return makePlan(endTurnStep());
}
