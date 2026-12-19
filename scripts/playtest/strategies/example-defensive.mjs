import {
  nearestFoe,
  readySpells,
  estimateShot,
  liftedAim,
  normalizeDeg,
  pickCoverPoint,
  castStep,
  moveToStep,
  makePlan,
  endTurnStep,
  heuristicSelfBlast,
} from '../strategy-kit.mjs';

export const meta = {
  name: 'example-defensive',
  description: 'Fires a ready spell at the nearest foe and retreats to cover / away from danger; on cooldown turns it moves to cover instead of standing still.',
  author: 'playtest-tooling',
  notes: 'Uses danger, walk_room, threat bearing and observation spells; works with any book.',
};

function aimCandidates(obs, spell, foe, me) {
  const est = estimateShot(obs, spell, foe.pos, { from: me?.pos });
  const bearing = foe.bearing_deg ?? 0;
  const list = [];
  if (est) list.push({ aim_deg: est.aim_deg, power: est.power });
  list.push({ aim_deg: liftedAim(bearing, 20), power: 0.65 });
  list.push({ aim_deg: liftedAim(bearing, 35), power: 0.75 });
  list.push({ aim_deg: normalizeDeg(bearing), power: 0.6 });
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
      // Fall through to the heuristic.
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
  const cover = pickCoverPoint(obs, {
    from: me?.pos,
    threat: foe?.pos,
    maxDist: 72,
  });
  const retreat = cover ? { to: [cover.x, cover.y] } : 'flee';

  if (ready.length && foe) {
    const rej = Number(ctx?.rejections?.length ?? 0);
    const shift = rej % ready.length;
    const ordered = [...ready.slice(shift), ...ready.slice(0, shift)];
    let first = null;
    for (const spell of ordered) {
      for (let a of aimCandidates(obs, spell, foe, me)) {
        if (rej > 0) a = { ...a, aim_deg: liftedAim(a.aim_deg, Math.min(25, rej * 8)) };
        const plan = makePlan(castStep(spell.slot, a.aim_deg, a.power, retreat));
        if (!first) first = { plan, spell, aim: a };
        if (await safeToCast(obs, ctx, spell, me, foe, plan, a)) return plan;
      }
    }
    if (first) {
      return makePlan(
        castStep(first.spell.slot, first.aim.aim_deg, first.aim.power, retreat, {
          allow_self_blast: true,
        }),
      );
    }
  }

  // No ready spell (or no target): take cover, then end the turn explicitly.
  if (cover && me?.pos && Math.hypot(cover.x - me.pos[0], cover.y - me.pos[1]) > 6) {
    return makePlan(moveToStep(cover.x, cover.y, 200), endTurnStep());
  }
  return makePlan(endTurnStep());
}
