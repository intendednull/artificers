import {setTimeout as sleep} from 'node:timers/promises';
import {writeFileSync} from 'node:fs';
let id='';
async function wd(path,body) {
  const r=await fetch('http://127.0.0.1:4444/session'+id+path,{method:body?'POST':'GET',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  const {value}=await r.json();
  if (!r.ok) throw Error(value.message);
  return value;
}
id='/'+(await wd('',{capabilities:{alwaysMatch:process.env.BROWSER==='safari'?{browserName:'safari'}:{browserName:'chrome','goog:chromeOptions':{
  args:['--mute-audio','--enable-unsafe-swiftshader'],mobileEmulation:{deviceMetrics:{width:874,height:338,pixelRatio:3,touch:true,mobile:true}}
}}}})).sessionId;
for (const dpr of ['']) {
  await wd('/url',{url:'http://127.0.0.1:18080/index.html?simctl=1'+(dpr?'&dpr='+dpr:'')});
  await sleep(40000);
  writeFileSync('pictures/phone-'+(dpr||'auto')+'.png',Buffer.from(await wd('/screenshot'),'base64'));
}
