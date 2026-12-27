// Guided and blind results must never be compared by accident. Needs no build and plays no match.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync,writeFileSync,rmSync,readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {standings,summary,knockouts,jobsWorth,damageTypes} from './league-tables.mjs';

const node=(...args)=>spawnSync(process.execPath,args,{encoding:'utf8'});
const temp=body=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-logs-'));
  try{body(dir);}finally{rmSync(dir,{recursive:true,force:true});}
};
const log=(dir,name,header,seats)=>{
  const file=join(dir,name+'.jsonl');
  const duel={seats:['A','B'],winner:0,falls:[{seat:1,caused_by:'rival_spell',last_hit_by:'rival'}],pilots:seats};
  writeFileSync(file,[{sim:36,round:1,books:[{name:'A'},{name:'B'}],pilots:header},duel].map(r=>JSON.stringify(r)).join('\n')+'\n');
  return file;
};

test('logs compare only when every script was played the same way',()=>temp(dir=>{
  const guided=log(dir,'guided','guided',['guided','guided']);
  const blind=log(dir,'blind','blind',['blind','blind']);
  const mixed=log(dir,'mixed','mixed',['guided','blind']);
  const old=log(dir,'old',undefined,undefined);
  const causes=(...args)=>node('scripts/league-causes.mjs',...args);
  const alone=causes(guided);
  assert.equal(alone.status,0,alone.stderr);
  assert.equal(JSON.parse(alone.stdout).scripts,'guided');
  assert.deepEqual(JSON.parse(alone.stdout).wins,{A:1,B:0});
  assert.equal(causes(guided,guided).status,0);
  const second=log(dir,'second','guided-2',['guided-2','guided-2']);
  assert.equal(JSON.parse(causes(second).stdout).scripts,'guided-2');
  assert.notEqual(causes(guided,second).status,0);
  assert.equal(causes(old).status,0);
  for(const files of [[guided,blind],[blind,guided],[guided,old],[old,old],[mixed],[mixed,mixed]]) {
    const run=causes(...files);
    assert.notEqual(run.status,0,files.join(' '));
    assert.equal(run.stdout,'','nothing is totalled before the refusal');
    assert.match(run.stderr,/do not all use the same kind of script/);
  }
  assert.equal(causes('--blind-vs-guided',blind,guided).status,0);
  // A header that disagrees with its duels is never trusted.
  assert.match(causes(log(dir,'wrong','guided',['guided','blind'])).stderr,/says guided but its duels were mixed/);
}));

test('a scored round refuses a mix, and a runner that does not say what it played',()=>temp(dir=>{
  const books=JSON.parse(readFileSync('playtests/league/sonnet-s1/round-1-entries.json','utf8')).slice(0,2);
  const run=(pilots,runner)=>{
    const file=join(dir,'entries.json');
    writeFileSync(file,JSON.stringify(books.map((b,i)=>({...b,pilot:pilots[i]}))));
    return spawnSync(process.execPath,['scripts/spell-league.mjs',join(dir,'season'),file,'1','1'],
      {encoding:'utf8',env:{...process.env,LEAGUE_RUNNER:runner}});
  };
  const mixed=run(['guided',undefined],'/nonexistent');
  assert.match(mixed.stderr,/cannot mix guided and blind scripts\. Blind: Bellfall Volley/);
  const stale=join(dir,'runner');
  const rows=[{books:[{},{}]},...books.map(()=>({}))].map(r=>JSON.stringify(r)).join('\n');
  writeFileSync(stale,"#!/bin/sh\ncat <<'X'\n"+rows+'\nX\n',{mode:0o755});
  assert.match(run(['guided','guided'],stale).stderr,/did not record guided scripts/);
  assert.deepEqual(readdirSync(join(dir,'season')),[],'a refused round leaves no records');
}));

// Two matches with the same four, made up. B hides in the first and wins it. In the second, A and C fall together to B's trap.
const none=()=>[0,0,0,0,0,0,0];
const hit=(slot,health)=>none().map((_,i)=>i===slot-1?health:0);
const seats=['A','B','C','D'];
const tableGames=()=>[
  {map:'m',seed:1,seats,winner:1,turns:9,tide:true,score:[2,3,0,1],places:[2,1,4,3],
    casts:[hit(1,3),hit(2,1),none(),none()],damage:[hit(1,240),hit(2,12),none(),none()],
    falls:[{turn:3,seat:2,by:0,shortcut:1,cause:'Blast'},{turn:6,seat:3,by:0,shortcut:1,cause:'Blast'},{turn:9,seat:0,by:null,shortcut:null,cause:'Tide'}],
    turn_log:[[1,0,'shot',1,'shot'],[2,1,'trap',2,'no_shot']],effect:[[2,[100,120,0,60],[120,120,0,60]]],
    traps:[{turn:2,seat:1,shortcut:2,armed:true,gone:5,hurt:[[5,0,12],[5,1,3]]}],walls:[]},
  {map:'m',seed:1,seats:['B','C','D','A'],winner:0,turns:8,tide:false,score:[3,0.5,2,0.5],places:[1,3,2,3],
    casts:[hit(2,2),none(),none(),none()],damage:[hit(2,300),none(),none(),none()],
    falls:[{turn:4,seat:1,by:0,shortcut:2,cause:'Blast'},{turn:4,seat:3,by:0,shortcut:2,cause:'Blast'},{turn:8,seat:2,by:2,shortcut:1,cause:'Fall'}],
    turn_log:[[1,0,'wall',3,'opening'],[2,1,'walk',null,'nothing']],
    traps:[],walls:[{turn:1,seat:0,shortcut:3,px:90,stopped:[[2,1,4],[3,2,1]]}]}];

test('a table round pays by place, finds hiding winners and lists shared falls',()=>{
  const games=tableGames();
  const entries=seats.map(name=>({name,provider:'p',model:'m',entrant:name.toLowerCase(),spells:Array(7).fill('ball'),
    jobs:name==='B'?{2:{job:'trap'}}:undefined}));
  const table=standings(games,entries);
  assert.deepEqual(table.map(e=>[e.name,e.score,e.places]),
    [['B',6,[2,0,0,0]],['D',3,[0,1,1,0]],['A',2.5,[0,1,1,0]],['C',0.5,[0,0,1,1]]]);
  assert.deepEqual([table[0].knockouts,table[0].dealt,table[0].spells[1].job,table[0].spells[1].damage],[2,312,'trap',312]);
  assert.equal(table[2].knockouts,2);
  const s=summary(games);
  assert.deepEqual(s.hiding,{winners_below:30,matches:1,of:2,never_hurt_anyone:0});
  assert.deepEqual(s.knockouts,{by_a_rival:4,own:1,arena:1,turns_with_two_or_more:1});
  assert.deepEqual(s.turns_by_use.trap,{turns:1,why:{no_shot:1},replayed:1,changed:1,own_health:0,rivals_health:-20});
  assert.deepEqual(s.traps,{laid:1,hurt_a_rival:1,hurt_their_owner:1,health_from_rivals:12});
  assert.deepEqual(s.walls,{built:1,stopped_a_shot:1,shots_stopped:2});
  assert.deepEqual(knockouts(games).filter(k=>k.shared).map(k=>[k.line,k.fell,k.by]),[[1,'C','B'],[1,'A','B']]);
});

test('what the jobs were worth is only told for the same matches',()=>{
  const games=tableGames(), idle=tableGames();
  idle[0].score=[3,2,0,1];
  assert.deepEqual(jobsWorth(games,idle),{A:-1,B:1,C:0,D:0});
  idle[1].seed=2;
  assert.throws(()=>jobsWorth(games,idle),/not the same matches/);
  assert.throws(()=>jobsWorth(games,idle.slice(1)),/not the same matches/);
});

test('a round of guided-3 scores its tables and keeps the duels beside them',()=>temp(dir=>{
  const books=JSON.parse(readFileSync('playtests/league/sonnet-s1/round-3-entries.json','utf8')).slice(0,4)
    .map((b,i)=>({...b,name:seats[i],pilot:'guided-3',jobs:i===1?{2:{job:'trap'}}:undefined}));
  const file=join(dir,'entries.json');
  writeFileSync(file,JSON.stringify(books));
  const jsonl=(header,rows)=>[header,...rows].map(r=>JSON.stringify(r)).join('\n')+'\n';
  const header={sim:1,round:1,pilots:'guided-3',books:seats.map(name=>({name,points:90,code:'code-'+name}))};
  const pilots=Array(4).fill('guided-3');
  const tables=Array.from({length:30},tableGames).flat().map(g=>({...g,pilots}));
  const duel={map:'m',seed:1,seats:['A','C'],winner:1,denied:0,solid_loss_pct:0,pilots:pilots.slice(2),
    casts:[hit(1,1),hit(1,1)],damage:[none(),hit(1,120)],falls:[{seat:0,caused_by:'rival_spell'}]};
  writeFileSync(join(dir,'tables'),jsonl({...header,table:4},tables));
  writeFileSync(join(dir,'duels'),jsonl(header,Array(12).fill(duel)));
  const runner=join(dir,'runner');
  writeFileSync(runner,'#!/bin/sh\ncase "$*" in *--tables*) cat "'+dir+'/tables";; *) cat "'+dir+'/duels";; esac\n',{mode:0o755});
  const season=join(dir,'season');
  const run=spawnSync(process.execPath,['scripts/spell-league.mjs',season,file,'1','1'],
    {encoding:'utf8',env:{...process.env,LEAGUE_RUNNER:runner}});
  assert.equal(run.status,0,run.stderr);
  assert.match(run.stdout,/less than 30 health from others: 30 of 60/);
  const read=name=>JSON.parse(readFileSync(join(season,'round-1-'+name+'.json'),'utf8'));
  assert.deepEqual(read('table').map(e=>[e.name,e.score,e.matches,e.points]),[['B',180,60,90],['D',90,60,90],['A',75,60,90],['C',15,60,90]]);
  assert.equal(read('duels-table')[0].name,'C');
  assert.equal(read('podium')[0].name,'B');
  assert.deepEqual(read('podium')[0].jobs,{2:{job:'trap'}});
  assert.equal(readFileSync(join(season,'round-1.jsonl'),'utf8').split('\n').length,62);
  assert.equal(readFileSync(join(season,'round-1-duels.jsonl'),'utf8').split('\n').length,14);
  // The report reads tables, and the one for duels says so.
  const report=node('scripts/league-tables.mjs',join(season,'round-1.jsonl'));
  assert.equal(JSON.parse(report.stdout).traps.laid,30);
  assert.match(node('scripts/league-causes.mjs',join(season,'round-1.jsonl')).stderr,/league-tables\.mjs/);
  assert.match(node('scripts/league-tables.mjs',join(season,'round-1-duels.jsonl')).stderr,/holds duels/);
}));

test('damage by type is added up per book, and a mix takes a fifth of the ticked damage',()=>{
  const game=(seats,score,dealt,ticked)=>({seats,score,dealt_by_type:dealt,dealt_by_type_ticked:ticked});
  const report=damageTypes([
    game(['A','B'],[3,1],[{Impact:50,Burn:40,Corrode:10},{Blast:90,Burn:1}],[{Burn:40,Corrode:10},{Burn:1}]),
    game(['B','A'],[0,2],[{Blast:30},{Burn:20}],[{},{Burn:9,Corrode:1}]),
  ]);
  const [a,b]=report.books;
  assert.deepEqual([a.name,a.score,a.matches,a.ticked_total],['A',5,2,60]);
  assert.deepEqual(a.dealt,{Impact:50,Burn:60,Corrode:10});
  // 11 of 60 is under a fifth.
  assert.deepEqual([a.mix,a.mixes],[['Burn'],false]);
  assert.deepEqual([b.mix,b.mixes],[['Burn'],false]);
  assert.deepEqual(report.mixing,{books:0,points_a_match:null});
  assert.deepEqual(report.one_type,{books:2,points_a_match:1.5});
  const mixed=damageTypes([game(['A'],[3],[{Burn:4,Shock:1}],[{Burn:4,Shock:1}])]);
  assert.deepEqual(mixed.books[0].mix,['Burn','Shock']);
  assert.equal(mixed.mixing.points_a_match,3);
  // By design: B's one spell leaves two types, A's two spells one each, C nothing.
  const none=[{},{},{}];
  const planned=damageTypes([game(['A','B','C'],[3,1,0],none,none)],[
    {name:'A',goes_on_hurting:[{Burn:{}},{Shock:{}}]},{name:'B',goes_on_hurting:[{Burn:{},Blast:{}},{}]},{name:'C',goes_on_hurting:[{},null]}]);
  assert.deepEqual(planned.books.map(r=>[r.planned,r.mixed_spells]),[[['Burn','Shock'],0],[['Blast','Burn'],1],[[],0]]);
  assert.deepEqual(planned.by_design.two_or_more_types,{books:2,points_a_match:2});
  assert.deepEqual(planned.by_design.with_a_mixed_spell,{books:1,points_a_match:1});
  assert.throws(()=>damageTypes([game(['A'],[3],[{}],[{}])],[]),/no A/);
});
