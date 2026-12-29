import {mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
export async function walkStorm({ui, send, evaluate, runStep, synced, W, H, shotDir}) {
 const live=process.env.MAP!=='Gallows turns';
 const map=live?process.env.MAP:'Gallows Bridges';
 await mkdir(shotDir,{recursive:true});
 const shot=async(label)=>{
   await synced();await synced();
   const {data}=await send('Page.captureScreenshot',{format:'png'});
   await writeFile(join(shotDir,label+'.png'),Buffer.from(data,'base64'));
 };
 try {
 for(const step of [
 {do:'click',id:'station.hub.simulator'},
 {do:'click',id:'btn.title.quick_duel'},
 {wait:{settled:true}},
 {do:'select',id:'select.lobby.map',option:map},
 {wait:{settled:true}},
 ...(live?[{do:'select',id:'select.lobby.play_style',option:'Live Trial'},{wait:{settled:true}}]:[]),
 {do:'click',id:'btn.lobby.toggle_rules'},
 {do:'select',id:'select.lobby.sudden_death',option:'Alchemical Storm'},
 {wait:{settled:true}},
 {expect:{node:'select.lobby.sudden_death',value:'Alchemical Storm'}},
 {do:'click',id:'btn.lobby.toggle_rules'},
 {do:'click',id:'btn.lobby.toggle_ready'},
 {do:'click',id:'btn.lobby.start_match'},
 {wait:{settled:true}},
 {expect:{screen:'screen.match_hud',modals:[]}}
 ])await runStep(step);
 let start;
 const frames=[[50,'01-warning'],[450,'02-acid'],[555,'03-forecast'],[670,'04-oil'],[698,'05-bolt'],[1090,'06-ember'],[1118,'07-impact'],[1222,'08-impact']];
 for(let i=0;i<650&&frames.length;i++){
  const s=await evaluate('window.__artificers_game.state()');
  const banner=(await ui('snapshot')).nodes['hud.toast.callout']?.label;
  if(start===undefined&&banner?.includes('Storm')) start=live?121:s.tick;
  if(live&&s.tick>=121) start=121;
  if(!live&&s.phase==='Action'&&s.driver==='human'&&start===undefined) await evaluate("window.__artificers_game.act({steps:['end_turn']})");
  if(s.outcome) break;
  if(s.tick-start>=frames[0][0]){
    const [,label]=frames.shift();
    console.log(map,W,H,s.tick,start,banner,label);
    await shot(label);
    continue;
  }
  await ui('cmd',{advance:100});
 }
 if(frames.length)throw Error('Missing '+JSON.stringify(frames));
 return 8;
 }catch(e){await shot('failure');throw e;}
}
