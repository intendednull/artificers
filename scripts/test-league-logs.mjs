// Guided and blind results must never be compared by accident. Needs no build and plays no match.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync,writeFileSync,rmSync,readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';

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
