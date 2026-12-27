// Integration test only. No inference or match execution.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFile,execFileSync} from 'node:child_process';
import {mkdtempSync,mkdirSync,readdirSync,readFileSync,writeFileSync,rmSync,existsSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {promisify} from 'node:util';

const invoke=(...args)=>execFileSync(process.execPath,['scripts/league-pilots.mjs',...args],
  {encoding:'utf8',stdio:['ignore','pipe','pipe']});
const sample='playtests/league/helium/drafts.json';
const read=file=>JSON.parse(readFileSync(file,'utf8'));
test('opt-in archived scripts are paired with legal workshop versions of their books',()=>{
  const file='playtests/league/workshop-podium.json';
  const adapted=read(file);
  const archived=read('playtests/league/sim26/round-3-podium.json');
  const bundled=read('content/league.json');
  const runner=process.env.LEAGUE_RUNNER || join(process.env.CARGO_TARGET_DIR || 'target','release','examples','league');
  const {books}=JSON.parse(execFileSync(runner,['--check',file],{encoding:'utf8'}));
  assert.equal(books.length,3);
  books.forEach((b,i)=>{
    const {code,source_sim,adapted_for_sim,...pilot}=bundled[i];
    const {code:old,...original}=archived[i];
    const {spells,...authored}=adapted[i];
    assert.deepEqual(pilot,original);
    assert.deepEqual(authored,original);
    assert.equal(code,b.code);
    assert.equal(source_sim,26);
    assert.ok(adapted_for_sim>source_sim && b.points<=100);
    assert.deepEqual(b.spells.flatMap(s=>s.warnings),[]);
  });
});
test('Helium authors use the current catalog and the actual book compiler',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-briefs-'));
  try{
    invoke('prepare',dir,'1','3','playtests/league/sim26');
    const build=join(dir,'build-1');
    const history=read(join(build,'history.json'));
    assert.equal(history.length,3);
    for(const [i,round] of history.entries()){
      assert.equal(round.pilots,'blind');
      assert.equal(round.round,i+1);
      assert.equal(round.games,100);
      assert.equal(Object.values(round.maps).reduce((a,b)=>a+b),round.games);
      assert.equal(readFileSync(join(build,round.matches),'utf8'),
        readFileSync('playtests/league/sim26/round-'+round.round+'.jsonl','utf8'));
    }
    const catalog=read(join(build,'catalog.json'));
    const map=read(join(build,'reactions.json'));
    assert.equal(map.sim,catalog.sim);
    assert.equal(map.content_hash,catalog.content);
    assert.equal(map.forms.length,42);
    assert.deepEqual(map.rules.find(r=>r.a==='Acid' && r.b==='Metal').vapors,['Vapor_Brimstone']);
    assert.equal(catalog.runes.length,41);
    assert.ok(['carry','warp'].every(name=>catalog.runes.some(r=>r.rune===name)));
    const orchard=catalog.maps.find(m=>m.id==='sunken_orchard');
    assert.deepEqual(orchard.size,[1024,576]);
    assert.equal(orchard.gravity_pct,65);
    assert.equal(orchard.wind,'calm');
    assert.deepEqual(orchard.duel_spawns,[[384,309],[640,309]]);
    assert.ok(catalog.maps.every(m=>m.duel_spawns.length===2));
    const timing=catalog.cooldown;
    assert.equal(timing.base_ticks_by_price.length,catalog.points+1);
    assert.equal(timing.base_ticks_by_price[12],1200);
    assert.equal(timing.floor_ticks,72);
    assert.equal(new Set(catalog.runes.map(r=>r.card)).size,36);
    assert.ok(catalog.runes.every(r=>!['miasma','brine','lightning','steam','aether','cryo','shed_echo','proximity','triple_cast','twin_fork','cluster_nova','starburst_ring'].includes(r.rune)));
    const rows=read(sample);
    for(const row of rows) {
      const file=join(build,'submissions',row.entrant+'.json');
      writeFileSync(file,JSON.stringify({...row,model:'cannot replace assigned identity'}));
    }
    const checked=JSON.parse(invoke('collect',dir,'1'));
    // The second book's Cooldown level on a Volcano is Idle and free since SIM 36, so it costs 4 less.
    assert.deepEqual(checked.map(b=>b.points),[89,88,97]);
    assert.match(checked[1].warnings.join(' '),/Needs a Ball/);
    assert.ok(checked.every(b=>b.choices[0].slots.length>=1));
    assert.ok(checked.every(b=>b.titles.length===7 && b.stats.length===7));
    assert.deepEqual(read(join(build,'entries.json')),rows);
    assert.equal(existsSync(join(dir,'round-1.jsonl')),false);
    assert.throws(()=>invoke('collect',dir,'1'));
    const bad=join(dir,'invalid.json');
    writeFileSync(bad,JSON.stringify([
      {...rows[0],spells:['gas miasma',...rows[0].spells.slice(1)]},
      {...rows[0],aim:{'9':{power:200}}},
      {...rows[0],spells:Array(7).fill('ball '+'power_up '.repeat(10))}
    ]));
    assert.throws(()=>invoke('check',bad),e=>{
      assert.equal(JSON.parse(e.stdout).filter(v=>v.error).length,3);
      return true;
    });
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('an unscored freeze preserves custom spell titles and rejects invalid display text',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-titles-'));
  try {
    invoke('prepare',dir,'1','2');
    const build=join(dir,'build-1');
    const [one,two]=read(sample);
    const writeOne=entry=>writeFileSync(join(build,'submissions','helium-01.json'),JSON.stringify(entry));
    writeFileSync(join(build,'submissions','helium-02.json'),JSON.stringify(two));
    for (const bad of [{name:'A\u200bB'},{spell_names:['few']},{spell_names:['R\u202eTL','','','','','','']}]) {
      writeOne({...one,...bad});
      assert.throws(()=>invoke('collect',dir,'1'));
      assert.ok(!existsSync(join(build,'entries.json')));
    }
    const spell_names=['Verdigris','','','','','',''];
    const spells=['ball on_impact gas element:Acid','ball','gas','line','ball','line','ball'];
    writeOne({...one,spells,spell_names});
    const [first]=JSON.parse(invoke('collect',dir,'1'));
    assert.equal(first.titles[0],'Verdigris');
    assert.equal(first.titles[1],'Ball');
    assert.deepEqual(first.stats[0],{peak_hit:14,peak_blast:0,extent:'ball_radius',px:3});
    assert.deepEqual(read(join(build,'entries.json'))[0].spell_names,spell_names);
    assert.ok(!existsSync(join(dir,'round-1.jsonl')));
  } finally {rmSync(dir,{recursive:true,force:true});}
});

test('unscored checks explain the active price and both cooldown units',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-price-'));
  try{
    const [draft]=read(sample);
    const file=join(dir,'chain.json');
    const spells=['ball straight trail cooldown_up','ball on_impact liquid:Acid',
      'ball split on_impact liquid:Acid cooldown_up','line bounce','ball cooldown_up',
      'ball '+'bounce '.repeat(39),'ball'];
    writeFileSync(file,JSON.stringify([{...draft,spells}]));
    const [report]=JSON.parse(invoke('check',file));
    assert.deepEqual(report.prices,[10,12,18,3,2,41,2]);
    assert.deepEqual(report.pricesBeforeCooldown,[6,12,14,3,2,41,2]);
    assert.deepEqual(report.cooldowns,[0,4,4,0,0,8,0]);
    assert.deepEqual(report.liveSeconds,[1.2,20,20,1.2,1.2,42.25,1.2]);
    assert.deepEqual(report.goes_on_hurting,[
      {Burn:{from:'Fire',per_tick:3,per_second:6,per_turn:30}},
      {Corrode:{from:'Acid',per_tick:7,per_second:14,per_turn:70}},
      {Corrode:{from:'Acid',per_tick:7,per_second:14,per_turn:70}},
      {},{},{},{}
    ]);
    const moves=['ball carry','line carry','gas carry','liquid:Water carry','brush:Water carry',
      'ball warp on_impact gas carry','line warp'];
    writeFileSync(file,JSON.stringify([{...draft,spells:moves}]));
    const [movement]=JSON.parse(invoke('check',file));
    assert.deepEqual(movement.prices,[6,7,7,7,7,19,6]);
    assert.equal(existsSync(join(dir,'round-1.jsonl')),false);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('guards cover exact cutoffs, diagonals and the gap before a second key is available',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-aim-'));
  try{
    const [draft]=read(sample);
    const aim=Object.fromEntries([1,2,3,4,5,6,7].map(slot=>[slot,{min_distance:slot===1?10:slot===2?56:80}]));
    const file=join(dir,'guarded.json');
    writeFileSync(file,JSON.stringify([{...draft,near:55,aim}]));
    const [report]=JSON.parse(invoke('check',file));
    assert.deepEqual(report.choices.map(c=>c.distanceSquared),[0,100,55**2+1,56**2,80**2]);
    assert.deepEqual(report.choices.map(c=>c.order),['close','close','far','far','far']);
    assert.deepEqual(report.choices.map(c=>c.slots),[[],[1],[1],draft.far.filter(s=>s<=2),draft.far]);
    assert.equal(report.choices[2].range,'d > 55 and d < 56 px');
    assert.match(report.warnings.join(' '),/All seven actions blocked.*Only shortcut 1 can fire/);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('a maximum distance closes a key just past its range',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-max-'));
  try{
    const [draft]=read(sample);
    const aim=Object.fromEntries([1,2,3,4,5,6,7].map(slot=>[slot,{max_distance:slot===1?300:90}]));
    const file=join(dir,'reach.json');
    writeFileSync(file,JSON.stringify([{...draft,pilot:'guided',stand:[60,120],near:55,aim}]));
    const [report]=JSON.parse(invoke('check',file));
    assert.deepEqual(report.choices.map(c=>c.distanceSquared),[0,55**2+1,90**2+1,300**2+1]);
    assert.deepEqual(report.choices.map(c=>c.slots),[draft.close,draft.far,[1],[]]);
    assert.equal(report.choices[1].range,'d > 55 and d ≤ 90 px');
    assert.doesNotMatch(report.warnings.join(' '),/fires blind/);
    for(const bad of [{aim:{1:{min_distance:90,max_distance:80}}},{stand:[120,60]},{pilot:'clever'}]) {
      writeFileSync(file,JSON.stringify([{...draft,pilot:'guided',...bad}]));
      assert.throws(()=>invoke('check',file));
    }
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('every brief points to the round packet when the season has one',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-packet-'));
  try{
    const text='# Round 1 packet\n';
    writeFileSync(join(dir,'round-1-packet.md'),text);
    invoke('prepare',dir,'1','2');
    const build=join(dir,'build-1');
    assert.equal(readFileSync(join(build,'packet.md'),'utf8'),text);
    for(const id of ['helium-01','helium-02']) assert.match(readFileSync(join(build,id+'.txt'),'utf8'),/Read packet\.md first/);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('a handed out round works from its own folder and never carries organizer notes',async()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-handout-'));
  const runner=resolve(process.env.LEAGUE_RUNNER || join(process.env.CARGO_TARGET_DIR || 'target','release','examples','league'));
  const handout=(...args)=>execFileSync('scripts/league-handout.sh',args,
    {encoding:'utf8',stdio:['ignore','pipe','pipe'],env:{...process.env,LEAGUE_RUNNER:runner}});
  try{
    // Notes under names an organizer might pick, beside and inside the season's records.
    const secret='Organizer notes, not for entrants';
    const notes='# '+secret+'\n';
    mkdirSync(join(dir,'organizer'));
    for(const name of ['organizer/notes.md','notes.md','round-1-organizer.md','round-1-lessons.json']) writeFileSync(join(dir,name),notes);
    writeFileSync(join(dir,'round-1-packet.md'),'# Packet\n');
    invoke('prepare',dir,'1','2');
    handout('give',dir,'1');
    const home=id=>join(dir,'pilots',id,'round-1');
    for(const root of [join(dir,'build-1'),join(dir,'pilots'),join(dir,'tools-1')])
      for(const entry of readdirSync(root,{recursive:true,withFileTypes:true})) if(entry.isFile())
        assert.ok(!readFileSync(join(entry.parentPath,entry.name)).includes(secret),entry.name);
    assert.deepEqual(readdirSync(home('helium-01')).sort(),
      ['brief.txt','catalog.json','check.sh','history.json','matches','packet.md','reactions.json','start.txt']);
    assert.ok(!readFileSync(join(home('helium-01'),'check.sh'),'utf8').includes(process.cwd()));
    const start=readFileSync(join(home('helium-02'),'start.txt'),'utf8');
    assert.ok(start.startsWith('You are entrant helium-02 in round 1 ') && start.includes('Your folder is '+home('helium-02')+'\n'));
    assert.ok(!start.includes(process.cwd()));
    assert.throws(()=>handout('give',dir,'1'),e=>/already handed out/.test(e.stderr));
    const [one,two]=read(sample);
    writeFileSync(join(home('helium-01'),'submission.json'),JSON.stringify(one));
    const report=JSON.parse(execFileSync(join(home('helium-01'),'check.sh'),{encoding:'utf8'}));
    assert.deepEqual([report[0].name,report[0].points],[one.name,89]);
    // Several candidates in one run, several runs at once, and nothing left behind.
    const check=(...files)=>promisify(execFile)(join(home('helium-01'),'check.sh'),files,{encoding:'utf8'});
    const drafts=[one,two].map((d,i)=>({...d,name:'Draft '+(i+1)}));
    drafts.forEach((d,i)=>writeFileSync(join(home('helium-01'),'draft-'+(i+1)+'.json'),JSON.stringify(d)));
    const runs=await Promise.all([check('draft-1.json','draft-2.json'),check('draft-2.json'),check('draft-1.json')]);
    assert.deepEqual(runs.map(r=>JSON.parse(r.stdout).map(b=>b.name)),[['Draft 1','Draft 2'],['Draft 2'],['Draft 1']]);
    writeFileSync(join(home('helium-01'),'broken.json'),'{');
    await assert.rejects(check('draft-1.json','broken.json'),e=>/broken\.json: /.test(e.stderr));
    assert.deepEqual(readdirSync(home('helium-01')).filter(f=>f.startsWith('.')),[]);
    assert.throws(()=>handout('take',dir,'1'),e=>/No submission from: helium-02/.test(e.stderr));
    writeFileSync(join(home('helium-02'),'submission.json'),JSON.stringify(two));
    handout('take',dir,'1');
    assert.equal(JSON.parse(invoke('collect',dir,'1')).length,2);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('history counts the runner\'s reviews and leaves their duels in the matches file',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-reviews-'));
  try{
    invoke('prepare',dir,'1','2','playtests/league/sonnet-s1');
    const round=read(join(dir,'build-1','history.json')).find(r=>r.round===2);
    assert.equal(round.feedback.filter(f=>f.entrant).length,10);
    assert.deepEqual(round.feedback.at(-1),{reviews:{'One side never cast':85}});
    assert.ok(round.feedback.every(f=>!f.game));
  }finally{rmSync(dir,{recursive:true,force:true});}
});
test('a round played with an aim error says so in its log, and differs from one without',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-aim-'));
  try{
    const file=join(dir,'entries.json');
    writeFileSync(file,JSON.stringify(read('playtests/league/sonnet-s1/round-2-entries.json').slice(0,2)));
    const play=(name,...aim)=>{
      execFileSync('node',['scripts/spell-league.mjs',join(dir,name),file,'1','1',...aim],{encoding:'utf8',stdio:'pipe'});
      return readFileSync(join(dir,name,'round-1.jsonl'),'utf8').trim().split('\n').map(JSON.parse);
    };
    const [exact,shaken]=[play('exact'),play('shaken','90,0')];
    assert.equal(exact[0].aim_error,undefined);
    assert.deepEqual(shaken[0].aim_error,{degrees:90,power:0});
    assert.notDeepEqual(shaken.slice(1).map(g=>g.hash),exact.slice(1).map(g=>g.hash));
  }finally{rmSync(dir,{recursive:true,force:true});}
});
test('one duel of a round can be saved as a replay that ends like the recorded one',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-replay-'));
  try{
    const runner=process.env.LEAGUE_RUNNER || join(process.env.CARGO_TARGET_DIR || 'target','release','examples','league');
    const file=join(dir,'entries.json'), film=join(dir,'duel.artreplay');
    writeFileSync(file,JSON.stringify(read('playtests/league/sonnet-s1/round-2-entries.json').slice(0,2)));
    const play=(...more)=>execFileSync(runner,[file,'1','1','--aim-error=3,3',...more],{encoding:'utf8',stdio:'pipe'}).trim().split('\n').map(JSON.parse);
    // The runner plays the file back itself and refuses one that ends differently.
    assert.equal(play('--replay=1,'+film)[1].hash,play()[2].hash);
    assert.equal(readFileSync(film).subarray(0,4).toString(),'ARRP');
    assert.throws(()=>play('--replay=2,'+film),e=>/no such duel/.test(e.stderr));
  }finally{rmSync(dir,{recursive:true,force:true});}
});
test('from round 2 on, collection names every script that would fire blind',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-blind-'));
  try{
    const drafts=read(sample).slice(0,2);
    const first=join(dir,'round-1-entries.json');
    writeFileSync(first,JSON.stringify(drafts));
    invoke('prepare',dir,'2',first);
    const build=join(dir,'build-2');
    const submit=pilots=>drafts.forEach((d,i)=>
      writeFileSync(join(build,'submissions',d.entrant+'.json'),JSON.stringify({...d,pilot:pilots[i]})));
    const refused=(pilots,names)=>{
      submit(pilots);
      assert.throws(()=>invoke('collect',dir,'2'),e=>
        e.stderr.includes('blind: '+names.join(', ')+'. Add "pilot":"guided"'));
      assert.ok(!existsSync(join(build,'entries.json')));
    };
    const [a,b]=drafts.map(d=>d.entrant);
    refused([undefined,undefined],[a,b]);
    refused(['guided',undefined],[b]);
    submit(['guided','guided']);
    invoke('collect',dir,'2');
    assert.ok(read(join(build,'entries.json')).every(e=>e.pilot==='guided'));
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('round 3 flies the second pilot, explains the risk and keeps what each entrant chose',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-risk-'));
  try{
    const drafts=read(sample).slice(0,2);
    const earlier=join(dir,'round-2-entries.json');
    writeFileSync(earlier,JSON.stringify(drafts));
    invoke('prepare',dir,'3',earlier);
    const build=join(dir,'build-3');
    const brief=readFileSync(join(build,drafts[0].entrant+'.txt'),'utf8');
    for(const word of ['"pilot":"guided-2"','"careful"','"normal", the default','"bold"']) assert.ok(brief.includes(word),word);
    assert.ok(!brief.includes('"pilot":"guided".'));
    const submit=extra=>drafts.forEach((d,i)=>
      writeFileSync(join(build,'submissions',d.entrant+'.json'),JSON.stringify({...d,...extra[i]})));
    submit([{pilot:'guided'},{pilot:'guided-2'}]);
    assert.throws(()=>invoke('collect',dir,'3'),e=>
      e.stderr.includes('do not use the pilot of this round: '+drafts[0].entrant+'. Add "pilot":"guided-2"'));
    submit([{pilot:'guided-2',risk:'reckless'},{pilot:'guided-2'}]);
    assert.throws(()=>invoke('collect',dir,'3'),e=>/invalid priorities/.test(e.stdout+e.stderr));
    submit([{pilot:'guided-2',risk:'bold'},{pilot:'guided-2'}]);
    invoke('collect',dir,'3');
    assert.deepEqual(read(join(build,'entries.json')).map(e=>e.risk),['bold',undefined]);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('round 4 explains the jobs without naming a rune for them, and keeps what each entrant chose',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-jobs-'));
  try{
    const drafts=read(sample).slice(0,2);
    const earlier=join(dir,'round-3-entries.json');
    writeFileSync(earlier,JSON.stringify(drafts));
    invoke('prepare',dir,'4',earlier);
    const build=join(dir,'build-4');
    const brief=readFileSync(join(build,drafts[0].entrant+'.txt'),'utf8');
    for(const word of ['"pilot":"guided-3"','"careful"','"move"','"wall"','"trap"','"no_shot"','"hurt"','"opening"','"below"',
      'Four scripts sit at a table','18 of the 41 runes were in no book']) assert.ok(brief.includes(word),word);
    assert.ok(!brief.includes('"pilot":"guided-2"') && !brief.includes('undefined'));
    // Which runes suit a job is what the round is meant to find out.
    const catalog=read(join(build,'catalog.json'));
    const about=brief.split('\n\n').filter(p=>p.includes('"trap"'));
    for(const p of about) for(const {rune} of catalog.runes) if(rune.includes('_')) assert.ok(!p.includes(rune),rune);
    assert.ok(catalog.maps.every(m=>m.table_spawns.length===4));
    const submit=extra=>drafts.forEach((d,i)=>
      writeFileSync(join(build,'submissions',d.entrant+'.json'),JSON.stringify({...d,pilot:'guided-3',...extra[i]})));
    submit([{pilot:'guided-2'},{}]);
    assert.throws(()=>invoke('collect',dir,'4'),e=>
      e.stderr.includes('do not use the pilot of this round: '+drafts[0].entrant+'. Add "pilot":"guided-3"'));
    submit([{jobs:{2:{job:'dance'}}},{}]);
    assert.throws(()=>invoke('collect',dir,'4'),e=>/invalid priorities.*jobs/.test(e.stdout+e.stderr));
    const jobs={2:{job:'wall',when:'hurt',below:45},4:{job:'trap'}};
    submit([{jobs},{}]);
    const [report]=JSON.parse(invoke('collect',dir,'4'));
    // A shortcut with a job is no shot at any distance.
    assert.ok(report.choices.every(c=>!c.slots.includes(2)&&!c.slots.includes(4)));
    assert.deepEqual([1,3].map(i=>report.measured[i].job),['wall','trap']);
    assert.deepEqual(read(join(build,'entries.json')).map(e=>e.jobs),[jobs,undefined]);
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('a draft over budget keeps the others measured and is named, and a job that never works is too',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-mixed-check-'));
  try{
    const [draft]=read(sample);
    const file=join(dir,'drafts.json');
    const dear={...draft,name:'Too dear',spells:Array(7).fill('ball explosive'+' power_up'.repeat(8))};
    const fine={...draft,name:'Fine',pilot:'guided-3',spells:['ball explosive','ball explosive','','','','',''],jobs:{2:{job:'wall'}}};
    writeFileSync(file,JSON.stringify([dear,fine]));
    assert.throws(()=>invoke('check',file),e=>{
      const [first,second]=JSON.parse(e.stdout);
      assert.match(first.error,/Points by shortcut/);
      assert.ok(second.measured[0].against_a_target_at_arms_length.gap_px===40);
      assert.match(second.warnings.join(' '),/Shortcut 2 · never does its job \("wall"\)/);
      assert.match(e.stderr,/entry 1 of 2.*The others are measured as usual/);
      return true;
    });
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('the packet and checker give entrants measured facts and prices over budget',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-facts-'));
  try{
    invoke('prepare',dir,'1','2');
    const {facts}=read(join(dir,'build-1','catalog.json'));
    assert.equal(facts.health,120);
    assert.deepEqual(facts.damage_clock,{
      damage_tick_world_ticks:30,damage_ticks_per_second:2,world_ticks_per_turn:300,
      world_after_landing:60,damage_ticks_per_turn:10,
      ticked_types:['Blast','Burn','Corrode','Shock','Choke'],
      reaction_blasts:{gunpowder_cell:30,gas_flash:20,slime_flux:20},
      lava_tide_per_tick:15
    });
    assert.ok(facts.own_blast.own_health_lost>0);
    assert.deepEqual(facts.fans.find(f=>f.rune==='split'&&f.copies===4).degrees_from_aim,[-40,-20,0,20,40]);
    const ball=facts.flights.find(f=>f.recipe==='ball').landing_px;
    const best=g=>Math.max(...ball[g].at(-1).px);
    assert.ok(best('low')>best('normal') && best('normal')>best('heavy'));
    const [draft]=read(sample);
    const file=join(dir,'book.json');
    const spells=['ball straight explosive split split split split','ball straight on_impact liquid:Lava','gas','ball straight explosive split',
      'ball straight explosive','ball split on_impact ball split','ball on_impact ball'];
    writeFileSync(file,JSON.stringify([{...draft,pilot:'guided',lift:0,power:100,aim:{},spells}]));
    const [{measured}]=JSON.parse(invoke('check',file));
    assert.equal(measured.length,7);
    assert.equal(measured[0].opening_rays,5);
    // Split shares the spell: all rays together do what the spell does without its Splits.
    assert.equal(measured[4].damage_if_every_ray_lands,32);
    assert.equal(measured[0].damage_if_every_ray_lands,measured[4].damage_if_every_ray_lands);
    assert.ok(measured[6].damage_if_every_ray_lands>0);
    assert.equal(measured[5].damage_if_every_ray_lands,measured[6].damage_if_every_ray_lands);
    // A Fan of five has a ray along the aim, and each blast is too small to reach the caster.
    // The rays of a Fan of two pass either side of a level aim, so the script has to tilt it
    // by about that angle. A body this close covers a few degrees.
    const off=Math.max(...facts.fans.find(f=>f.rune==='split'&&f.copies===1).degrees_from_aim);
    assert.ok(off>10);
    for(const t of measured[3].against_a_standing_target) assert.ok(Math.abs(t.cast.lift-off)<=5);
    for(const t of [0,3].flatMap(i=>measured[i].against_a_standing_target)) {
      assert.ok(t.damage_that_turn>0);
      assert.equal(t.own_health_lost,0);
    }
    const [pool]=measured[1].against_a_standing_target;
    assert.ok(pool.damage_if_they_stay_3_turns>pool.damage_that_turn);
    assert.ok(pool.by_type.Burn>0);
    writeFileSync(file,JSON.stringify([{...draft,spells:Array(7).fill('ball explosive'+' power_up'.repeat(8))}]));
    assert.throws(()=>invoke('check',file),e=>/Points by shortcut: \[21, 21/.test(JSON.parse(e.stdout)[0].error));
  }finally{rmSync(dir,{recursive:true,force:true});}
});

test('preparation accepts mixed providers and cannot replace one model with another',()=>{
  const dir=mkdtempSync(join(tmpdir(),'artificers-mixed-'));
  try{
    const roster=join(dir,'models.json');
    const pair=[{entrant:'a',model:'model-one',provider:'provider-one'},
      {entrant:'b',model:'model-two',provider:'provider-two'}];
    writeFileSync(roster,JSON.stringify(pair));
    invoke('prepare',dir,'1',roster);
    const build=join(dir,'build-1');
    const drafts=read(sample);
    for(const [index,entry] of pair.entries()) {
      writeFileSync(join(build,'submissions',entry.entrant+'.json'),JSON.stringify(drafts[index]));
    }
    invoke('collect',dir,'1');
    const frozen=read(join(build,'entries.json'));
    assert.deepEqual(frozen.map(({entrant,provider,model})=>({entrant,provider,model})),pair);
    assert.equal(existsSync(join(dir,'round-1.jsonl')),false);
  }finally{rmSync(dir,{recursive:true,force:true});}
});
