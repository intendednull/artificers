// Matches with four scripts at a table: the standings, and what the organizer wants to know about them.
//   node scripts/league-tables.mjs round-4.jsonl [the same round with --idle-jobs] [--checked REPORT]
// REPORT is what `league-pilots.mjs collect` or `check` printed for the same books.
// Reads logs only. Starts no model, plays no match.
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {readLog} from './league-logs.mjs';

/** A winner who took less than this from others in the whole match was hiding: a quarter of one player's health. */
export const HIDING=30;
const sum=list=>list.reduce((a,b)=>a+b,0);
const dealt=(game,seat)=>sum(game.damage[seat]);
const fallsBy=(game,seat)=>game.falls.filter(f=>f.by===seat&&f.seat!==seat).length;
/** Falls that share a turn. Two or more of them are the double knockouts worth a look. */
export function shared(game) {
  const turns=new Map();
  for(const f of game.falls) turns.set(f.turn,[...(turns.get(f.turn)??[]),f]);
  return [...turns.values()].filter(falls=>falls.length>1);
}

/** One row per entry, best first. Shared places share their points, so scores can end in a half. */
export function standings(games,entries,books) {
  const table=entries.map(({name,provider,model,entrant,spells,jobs},i)=>({name,provider,model,entrant,points:books?.[i]?.points,
    score:0,matches:0,places:[0,0,0,0],knockouts:0,dealt:0,
    spells:spells.map((recipe,slot)=>({recipe,job:jobs?.[slot+1]?.job??'shot',casts:0,damage:0,winningCasts:0}))}));
  for(const game of games) game.seats.forEach((name,seat)=>{
    const row=table.find(e=>e.name===name);
    row.matches++;
    row.score+=game.score[seat];
    row.places[game.places[seat]-1]++;
    row.knockouts+=fallsBy(game,seat);
    row.dealt+=dealt(game,seat);
    row.spells.forEach((spell,slot)=>{
      spell.casts+=game.casts[seat][slot];
      spell.damage+=game.damage[seat][slot];
      if(game.winner===seat) spell.winningCasts+=game.casts[seat][slot];
    });
  });
  return table.sort((a,b)=>b.score-a.score || b.places[0]-a.places[0] || a.name.localeCompare(b.name,'en'));
}

/** The five types of the damage tick. Impact always lands at once. */
export const TICKED=['Blast','Burn','Corrode','Shock','Choke'];
/** A type counts as part of a mix from this share of a book's ticked damage on. Fixed before round 4 was played. */
export const MIXED=0.2;
/**
 * What each book took from its rivals by type, and whether books that mix types place better.
 * Any explosion scatters embers, so most books end up with two types without meaning to. `checked`, the
 * checker's report, tells what a book leaves behind by design: the types of all its spells, and the spells with two or more.
 */
export function damageTypes(games,checked) {
  const books=new Map();
  for(const game of games) game.seats.forEach((name,seat)=>{
    const row=books.get(name)??{name,score:0,matches:0,dealt:{},ticked:{}};
    books.set(name,row);
    row.score+=game.score[seat];
    row.matches++;
    for(const [to,from] of [[row.dealt,game.dealt_by_type],[row.ticked,game.dealt_by_type_ticked]])
      for(const [type,health] of Object.entries(from[seat])) to[type]=(to[type]??0)+health;
  });
  const rows=[...books.values()].map(row=>{
    const all=sum(Object.values(row.ticked));
    const types=TICKED.filter(t=>all>0 && (row.ticked[t]??0)>=MIXED*all);
    return {...row,ticked_total:all,mix:types,mixes:types.length>1};
  }).sort((a,b)=>b.score/b.matches-a.score/a.matches || a.name.localeCompare(b.name,'en'));
  for(const row of rows) {
    const report=checked?.find(r=>r.name===row.name);
    if(checked && !report?.goes_on_hurting) throw Error('The checked report has no '+row.name);
    if(!report) continue;
    const spells=report.goes_on_hurting.map(s=>Object.keys(s??{}));
    row.planned=TICKED.filter(t=>spells.flat().includes(t));
    row.mixed_spells=spells.filter(s=>s.length>1).length;
  }
  const side=wanted=>{
    const of=rows.filter(wanted), matches=sum(of.map(r=>r.matches));
    return {books:of.length,points_a_match:matches?sum(of.map(r=>r.score))/matches:null};
  };
  const report={books:rows,mixing:side(r=>r.mixes),one_type:side(r=>!r.mixes)};
  if(checked) report.by_design={two_or_more_types:side(r=>r.planned.length>1),fewer:side(r=>r.planned.length<2),
    with_a_mixed_spell:side(r=>r.mixed_spells>0),without:side(r=>r.mixed_spells===0)};
  return report;
}

/** How often hiding won, how games ended, and what became of every turn spent on a job. */
export function summary(games) {
  const won=games.filter(g=>g.winner!==null);
  const quiet=won.filter(g=>dealt(g,g.winner)<HIDING);
  const jobs={};
  for(const game of games) {
    const effect=new Map((game.effect??[]).map(([turn,...healths])=>[turn,healths]));
    for(const [turn,seat,what,,why] of game.turn_log) {
      const row=jobs[what]??={turns:0,why:{}};
      row.turns++;
      row.why[why??'unknown']=(row.why[why??'unknown']??0)+1;
      const pair=effect.get(turn);
      if(!pair) continue;
      // Health at the time the player would act again: with the job, and had they passed instead.
      const change=pair[0].map((h,i)=>h-pair[1][i]);
      row.replayed=(row.replayed??0)+1;
      row.changed=(row.changed??0)+(change.some(c=>c!==0)?1:0);
      row.own_health=(row.own_health??0)+change[seat];
      row.rivals_health=(row.rivals_health??0)+sum(change)-change[seat];
    }
  }
  const traps=games.flatMap(g=>g.traps), walls=games.flatMap(g=>g.walls);
  const bitten=trap=>trap.hurt.filter(([,who])=>who!==trap.seat);
  return {
    matches:games.length,draws:games.length-won.length,
    turns:sum(games.map(g=>g.turns))/games.length,
    tide:games.filter(g=>g.tide).length,
    hiding:{winners_below:HIDING,matches:quiet.length,of:won.length,
      never_hurt_anyone:won.filter(g=>dealt(g,g.winner)===0).length},
    knockouts:{by_a_rival:sum(games.map(g=>g.falls.filter(f=>f.by!==null&&f.by!==f.seat).length)),
      own:sum(games.map(g=>g.falls.filter(f=>f.by===f.seat).length)),
      arena:sum(games.map(g=>g.falls.filter(f=>f.by===null).length)),
      turns_with_two_or_more:sum(games.map(g=>shared(g).length))},
    turns_by_use:jobs,
    traps:{laid:traps.length,hurt_a_rival:traps.filter(t=>bitten(t).length).length,
      hurt_their_owner:traps.filter(t=>t.hurt.some(([,who])=>who===t.seat)).length,
      health_from_rivals:sum(traps.flatMap(t=>bitten(t).map(([,,health])=>health)))},
    walls:{built:walls.length,stopped_a_shot:walls.filter(w=>w.stopped.length).length,
      shots_stopped:sum(walls.map(w=>w.stopped.length))}
  };
}

/** Every fall worth watching: each knockout, the shared ones marked. `line` is the match's line for --replay. */
export function knockouts(games) {
  return games.flatMap((game,line)=>{
    const together=new Set(shared(game).flat());
    return game.falls.map(f=>({line,map:game.map,turn:f.turn,fell:game.seats[f.seat],
      by:f.by===null?'the arena':f.by===f.seat?'themselves':game.seats[f.by],shortcut:f.shortcut,cause:f.cause,
      shared:together.has(f)}));
  });
}

/** Points per entry with the jobs minus points without them. Both logs must be the same matches. */
export function jobsWorth(games,idle) {
  const key=g=>JSON.stringify([g.map,g.seed,g.seats]);
  if(games.length!==idle.length || games.some((g,i)=>key(g)!==key(idle[i])))
    throw Error('These two logs are not the same matches.');
  const worth={};
  games.forEach((g,i)=>g.seats.forEach((name,seat)=>{
    worth[name]=(worth[name]??0)+g.score[seat]-idle[i].score[seat];
  }));
  return worth;
}

function main(args) {
  const at=args.indexOf('--checked');
  const checked=at<0?undefined:JSON.parse(readFileSync(args.splice(at,2)[1],'utf8'));
  const [file,without]=args;
  if(!file) throw Error('Usage: node scripts/league-tables.mjs LOG [LOG OF THE SAME ROUND WITH --idle-jobs]');
  const {header,games}=readLog(file);
  if(!header.table) throw Error(file+' holds duels. Play it with --tables.');
  const report={sim:header.sim,round:header.round,...summary(games)};
  if(without) {
    const idle=readLog(without);
    if(!idle.header.idle_jobs) throw Error(without+' was played with its jobs. Play it with --idle-jobs.');
    if(idle.header.sim!==header.sim || idle.header.content!==header.content) throw Error('These two logs come from different game versions.');
    report.points_the_jobs_were_worth=jobsWorth(games,idle.games);
  }
  if(games[0]?.dealt_by_type) report.damage_types=damageTypes(games,checked);
  report.falls=knockouts(games);
  console.log(JSON.stringify(report,null,2));
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  try {main(process.argv.slice(2));} catch(error) {console.error(error.message);process.exitCode=1;}
}
