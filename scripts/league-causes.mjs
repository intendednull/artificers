// Say how the duels in a league log were decided. Reads logs only. No matches, no models.
// Usage: node scripts/league-causes.mjs ROUND.jsonl [more logs]
// Logs from the runner's --explain option also show whose casts cost whom how much health.
import {readFileSync} from 'node:fs';

for(const file of process.argv.slice(2)) {
  const games=readFileSync(file,'utf8').trimEnd().split('\n').slice(1).map(line=>JSON.parse(line));
  const decided={rival_spell:0,own_spell:0,arena:0,draw:0};
  const credited={rival:0,self:0,none:0};
  for(const {winner,falls} of games) {
    const fall=falls.findLast(f=>f.seat!==winner);
    decided[winner===null?'draw':fall?.caused_by??'arena']++;
    if(winner!==null) credited[fall?.last_hit_by??'none']++;
  }
  const result={file,duels:games.length,decided_by:decided,last_hit_credited_to:credited};
  const turns=games.flatMap(g=>g.trace??[]);
  if(turns.length) {
    const sum=(rows,f)=>rows.reduce((n,t)=>n+f(t),0);
    const own=t=>t.own_loss-t.own_loss_passing, foe=t=>t.foe_loss-t.foe_loss_passing;
    const casts=turns.filter(t=>t.cast);
    const seen=casts.filter(t=>t.cast.warned);
    result.turns=turns.length;
    result.casts=casts.length;
    result.health_lost={to_rival_casts:sum(casts,foe),to_own_casts:sum(casts,own),
      anyway:sum(turns,t=>t.own_loss_passing+t.foe_loss_passing)};
    result.casts_the_guide_warned_about={casts:seen.length,own_health_lost:sum(seen,own),rival_health_lost:sum(seen,foe)};
  }
  console.log(JSON.stringify(result,null,2));
}
