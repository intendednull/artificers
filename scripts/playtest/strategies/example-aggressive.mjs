import {
  nearestFoe,
  readySpells,
  estimateShot,
  liftedAim,
  normalizeDeg,
  pickHighGround,
  castStep,
  moveToStep,
  walkStep,
  makePlan,
  endTurnStep,
  heuristicSelfBlast,
} from '../strategy-kit.mjs';

export const meta = {
  name: 'example-aggressive',
  description: 'Prefers Ultimate / high-damage ready slots, repositions to high ground when the foe is far, and closes distance on cooldown turns.',
  author: 'playtest-tooling',
  notes: 'Uses skyline/high-ground and walk_room fields when present; degrades to casting from where you stand.',
};

function scoreSpell(a, b) {
  return (
    Number(Boolean(b.ult)) - Number(Boolean(a.ult)) ||
    Number(b.damage ?? 0) - Number(a.damage ?? 0) ||
    Number(b.blast_radius ?? 0) - Number(a.blast_radius ?? 0) ||
    Number(a.slot) - Number(b.slot)
  );
}

function aimCandidates(obs, spell, foe, from) {
  const est = estimateShot(obs, spell, foe.pos, { from });
  const bearing = foe.bearing_deg ?? 0;
  const list = [];
  if (est) list.push({ aim_deg: est.aim_deg, power: est.power });
  list.push({ aim_deg: liftedAim(bearing, 20), power: 0.8 });
  list.push({ aim_deg: liftedAim(bearing, 10), power: 0.95 });
  list.push({ aim_deg: normalizeDeg(bearing), power: 0.85 });
  const seen = new Set();
  return list.filter((a) => {
    const k = `${Number(a.aim_deg).toFixed(1)}:${Number(a.power).toFixed(2)}`;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

async function safeToCast(obs, ctx, spell, from, foe, plan, aim) {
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
    from,
    aim_deg: aim.aim_deg,
    power: aim.power,
    target: foe.pos,
  });
}

export default async function plan(obs, ctx) {
  if (!obs?.your_turn) return makePlan(endTurnStep());
  const me = obs.artificers?.find((a) => a.you) ?? null;
  const foe = nearestFoe(obs);
  const ready = [...readySpells(obs)].sort(scoreSpell);

  if (ready.length && foe) {
    const rej = Number(ctx?.rejections?.length ?? 0);
    const shift = rej % ready.length;
    const ordered = [...ready.slice(shift), ...ready.slice(0, shift)];
    const hg = pickHighGround(obs, { maxDist: 180, preferX: foe.pos?.[0] });
    const foeFar = Number(foe.distance ?? foe.rel?.dist ?? 0) > 160;
    const hgDist = hg && me?.pos ? Math.hypot(hg.x - me.pos[0], hg.y - me.pos[1]) : 0;
    const wantMove = Boolean(hg && foeFar && hgDist > 16);

    let first = null;
    const moveOptions = wantMove ? [true, false] : [false];
    for (const spell of ordered) {
      for (const withMove of moveOptions) {
        const from = withMove ? [hg.x, hg.y] : me?.pos;
        for (let a of aimCandidates(obs, spell, foe, from)) {
          if (rej > 0) a = { ...a, aim_deg: liftedAim(a.aim_deg, Math.min(25, rej * 8)) };
          const cast = castStep(spell.slot, a.aim_deg, a.power, 'flee', {
            only_if_arrived: false,
          });
          const plan = withMove ? makePlan(moveToStep(hg.x, hg.y, 240), cast) : makePlan(cast);
          if (!first) first = { plan, spell, aim: a, from };
          if (await safeToCast(obs, ctx, spell, from, foe, plan, a)) return plan;
        }
      }
    }
    if (first) {
      return makePlan(
        castStep(first.spell.slot, first.aim.aim_deg, first.aim.power, 'flee', {
          only_if_arrived: false,
          allow_self_blast: true,
        }),
      );
    }
  }

  // No ready spell (or no foe): reposition toward high ground / the opponent, then pass.
  const hg = pickHighGround(obs, {
    maxDist: 180,
    preferX: foe?.pos?.[0] ?? null,
  });
  if (hg) return makePlan(moveToStep(hg.x, hg.y, 240), endTurnStep());
  if (foe && me?.pos) {
    const dir = foe.pos[0] < me.pos[0] ? 'left' : 'right';
    return makePlan(walkStep(dir, 60), endTurnStep());
  }
  return makePlan(endTurnStep());
}
