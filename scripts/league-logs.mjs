// Read league logs and keep scripts flown by different pilots apart. A blind script fires without looking
// at terrain or warnings, so its results say little about a spell and never compare with guided ones.
import {readFileSync} from 'node:fs';

/** Every pilot that looks where it shoots, the newest first. */
export const GUIDED=['guided-3','guided-2','guided'];

/** One of those, "blind" or "mixed" for a list of entries, scripts or labels. */
export function pilots(list) {
  const kinds=new Set(list.map(e=>{
    const pilot=typeof e==='string'?e:e.pilot;
    return GUIDED.includes(pilot)?pilot:'blind';
  }));
  return kinds.size===1?[...kinds][0]:'mixed';
}

/** One log. Runs from before the runner recorded its scripts read "not recorded". */
export function readLog(file) {
  const [header,...games]=readFileSync(file,'utf8').trimEnd().split('\n').map(line=>JSON.parse(line));
  if(header.pilots===undefined) return {file,header,games,pilots:'not recorded'};
  const played=pilots(games.flatMap(g=>g.pilots));
  if(played!==header.pilots) throw Error(file+' says '+header.pilots+' but its duels were '+played);
  return {file,header,games,pilots:played};
}

/** Refuse to total or compare logs unless every seat in all of them was played the same way. */
export function requireSamePilots(logs) {
  if(logs.length<2 && logs[0]?.pilots!=='mixed') return;
  const kinds=new Set(logs.map(l=>l.pilots));
  if(kinds.size===1 && [...GUIDED,'blind'].includes(logs[0].pilots)) return;
  throw Error('These logs do not all use the same kind of script:\n'+
    logs.map(l=>'  '+l.file+': '+l.pilots).join('\n')+
    '\nReplay them with the current runner, all with the same --guided option or all without. '+
    'To measure what guiding itself changes, pass --blind-vs-guided.');
}
