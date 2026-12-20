// Integration test only. No inference or match execution.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,readFileSync,writeFileSync,rmSync,existsSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';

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
    assert.equal(read(join(build,'history.json')).length,3);
    const catalog=read(join(build,'catalog.json'));
    assert.equal(catalog.runes.length,39);
    assert.equal(new Set(catalog.runes.map(r=>r.card)).size,34);
    assert.ok(catalog.runes.every(r=>!['miasma','brine','lightning','steam','aether','cryo','shed_echo','proximity','triple_cast','twin_fork','cluster_nova','starburst_ring'].includes(r.rune)));
    const rows=read(sample);
    for(const row of rows) {
      const file=join(build,'submissions',row.entrant+'.json');
      writeFileSync(file,JSON.stringify({...row,model:'cannot replace assigned identity'}));
    }
    const checked=JSON.parse(invoke('collect',dir,'1'));
    assert.deepEqual(checked.map(b=>b.points),[89,92,97]);
    assert.match(checked[1].warnings.join(' '),/Needs a Ball/);
    assert.ok(checked.every(b=>b.choices[0].slots.length>=1));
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
