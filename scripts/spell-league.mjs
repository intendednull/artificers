// Freeze one model-authored round. The runner executes no arbitrary entrant code.
import {readFileSync, writeFileSync, mkdirSync, existsSync} from 'node:fs';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {GUIDED,pilots} from './league-logs.mjs';
import {standings,summary} from './league-tables.mjs';

const [, , directory, file, number, repeats = '5', aimError] = process.argv;
if (!directory || !file || !/^[1-9]\d?$/.test(repeats) || !/^[1-9]\d?$/.test(number) || (aimError && !/^\d+,\d+$/.test(aimError)))
  throw Error('Usage: node scripts/spell-league.mjs SEASON ENTRIES.json ROUND [pairs per matchup] [aim error as DEGREES,POWER]');
const read = path => JSON.parse(readFileSync(path,'utf8'));
const save = (path,value) => writeFileSync(path,JSON.stringify(value,null,2)+'\n',{flag:'wx'});
const round=Number(number);
const prefix=join(directory,'round-'+round);
const entries=read(file);
if (!Array.isArray(entries) || entries.length<2 || new Set(entries.map(e=>e.name)).size!==entries.length)
  throw Error('Need two or more uniquely named model entries.');
for (const e of entries) {
  for (const key of ['name','provider','model','entrant'])
    if(typeof e[key]!=='string'||!e[key].trim()) throw Error('Missing '+key);
  if(!Number.isInteger(e.near)||e.near<0||e.near>2048||!Number.isInteger(e.lift)||Math.abs(e.lift)>180||
    !Number.isInteger(e.power)||e.power<1||e.power>100) throw Error('Invalid script for '+e.name);
}
const played=pilots(entries);
const best=GUIDED.find(p=>entries.some(e=>e.pilot===p));
const blind=entries.every(e=>e.pilot===best||!e.pilot);
if(played==='mixed') throw Error('One table cannot mix '+(blind?'guided and blind scripts. Blind: ':'different guided pilots. The others: ')+
  entries.filter(e=>e.pilot!==best).map(e=>e.name).join(', ')+'. Add "pilot":"'+best+'" to those entries.');
const identities = list=>list.map(e=>JSON.stringify([e.provider,e.model,e.entrant])).sort();
if(new Set(identities(entries)).size!==entries.length) throw Error('Each entrant needs a unique identity');
if(round>1 && JSON.stringify(identities(entries))!==JSON.stringify(identities(read(join(directory,'round-'+(round-1)+'-entries.json')))))
  throw Error('Changing entrants requires a new season.');
if (existsSync(prefix+'-entries.json')) throw Error('That round is already archived');
mkdirSync(directory,{recursive:true});
const runner=process.env.LEAGUE_RUNNER || join(process.env.CARGO_TARGET_DIR || 'target','release','examples','league');
function play(expected,...options) {
  const log=execFileSync(runner,[file,String(round),repeats,...(aimError?['--aim-error='+aimError]:[]),...options],{encoding:'utf8',maxBuffer:256<<20});
  const [header,...games]=log.trim().split('\n').map(line=>JSON.parse(line));
  if (games.length!==expected) throw Error('Incomplete round');
  if (aimError && [header.aim_error?.degrees,header.aim_error?.power].join()!==aimError) throw Error('The runner did not record the aim error. Rebuild it from this checkout.');
  if (header.pilots!==played) throw Error('The runner did not record '+played+' scripts. Rebuild it from this checkout.');
  return {log,header,games};
}
// From guided-3 on, four at a table is the scored round and the duels are played beside it.
const scored=played==='guided-3'?play(60*Number(repeats),'--tables'):undefined;
const duels=scored?prefix+'-duels':prefix;
const {log,header,games}=play(entries.length*(entries.length-1)*Number(repeats));
const table=entries.map(({name,provider,model,entrant,spells},i)=>({name,provider,model,entrant,points:header.books[i].points,wins:0,losses:0,draws:0,
  spells:spells.map(recipe=>({recipe,casts:0,damage:0,winningCasts:0}))}));
const feedback=entries.filter(e=>e.feedback).map(({name,model,provider,entrant,feedback})=>({name,model,provider,entrant,feedback}));
for(const game of games) {
  game.seats.forEach((name,seat)=>{
    const stats=table.find(e=>e.name===name);
    stats[game.winner===null?'draws':game.winner===seat?'wins':'losses']++;
    stats.spells.forEach((spell,slot)=>{
      spell.casts+=game.casts[seat][slot];
      spell.damage+=game.damage[seat][slot];
      if(game.winner===seat) spell.winningCasts+=game.casts[seat][slot];
    });
  });
  if(game.denied) feedback.push({review:'Rejected input',game});
  if(game.solid_loss_pct>=80) feedback.push({review:'Large terrain change',game});
  if(game.casts.some(slots=>slots.every(n=>n===0))) feedback.push({review:'One side never cast',game});
}
table.sort((a,b)=>2*(b.wins-a.wins)+b.draws-a.draws || a.name.localeCompare(b.name,'en'));
for(const game of scored?.games??[]) {
  if(game.denied) feedback.push({review:'Rejected input',game});
  if(game.solid_loss_pct>=80) feedback.push({review:'Large terrain change',game});
}
const ranked=scored?standings(scored.games,entries,scored.header.books):table;
save(prefix+'-entries.json',entries);
writeFileSync(duels+'.jsonl',log,{flag:'wx'});
save(duels+'-table.json',table);
if(scored) {
  writeFileSync(prefix+'.jsonl',scored.log,{flag:'wx'});
  save(prefix+'-table.json',ranked);
}
save(prefix+'-feedback.json',feedback);
save(prefix+'-podium.json',ranked.slice(0,3).map(({name})=>{
  const {model,provider,entrant,pilot,near,close,far,stand,lift,power,aim,jobs}=entries.find(e=>e.name===name);
  return {name,model,provider,entrant,round,pilot,near,close,far,stand,lift,power,aim,jobs,code:header.books.find(b=>b.name===name).code};
}));
// Whose spell decided each duel: the last cast without which the loser would still be standing.
const decided={rival_spell:0,own_spell:0,arena:0,draw:0};
for(const {winner,falls} of games) decided[winner===null?'draw':falls.findLast(f=>f.seat!==winner)?.caused_by??'arena']++;
console.log('Decided by',JSON.stringify(decided));
if(scored) {
  const {hiding,knockouts}=summary(scored.games);
  console.log('Round',round,scored.games.length,played,'matches at tables of four,',
    ranked.map(e=>e.name+' '+e.score+' ('+e.places.join('/')+')').join(', '));
  console.log('Winners who took less than',hiding.winners_below,'health from others:',hiding.matches,'of',hiding.of);
  console.log('Knockouts',JSON.stringify(knockouts));
}
console.log(scored?'Beside it, unscored:':'Round',round,games.length,played,'duels',table.map(e=>e.name+' '+[e.wins,e.losses,e.draws].join('/')).join(', '));
