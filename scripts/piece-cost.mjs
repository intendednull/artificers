// Run the same six-player Live inputs for SIM 44 and the build under test.
// node scripts/piece-cost.mjs old.wasm new.wasm in the browser shell with Xvfb.
// The server binds to loopback. Only the probe and the two modules are served.
import {readFile,mkdtemp,readdir} from 'node:fs/promises';
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const [baseline,current]=await Promise.all(process.argv.slice(2,4).map(path=>readFile(path)));
if(!baseline || !current) throw Error('Expected baseline and current WASI modules');
const server=createServer((r,res)=>{
  res.setHeader('Cross-Origin-Opener-Policy','same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy','require-corp');
  res.setHeader('Content-Type',r.url==='/'?'text/html':'application/wasm');
  res.end(r.url==='/'?'<!doctype html><title>Live Trial timing</title>':r.url==='/old.wasm'?baseline:r.url==='/new.wasm'?current:'');
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const path=process.env.PLAYWRIGHT_BROWSERS_PATH;
const dir=(await readdir(path)).find(d=>d.startsWith('chromium-'));
const chrome=spawn(join(path,dir,'chrome-linux64/chrome'),['--mute-audio','--remote-debugging-port=0','--no-first-run','--no-default-browser-check','--user-data-dir='+await mkdtemp(join(tmpdir(),'rig-v8-')),'about:blank'],{stdio:['ignore','ignore','pipe'],detached:true});
try{
 const ws=new WebSocket(await new Promise((resolve,reject)=>{
   let lines='';
   chrome.stderr.on('data',d=>{lines+=d;const m=lines.match(/listening on (ws:\/\/\S+)/);if(m)resolve(m[1]);});
   chrome.on('exit',reject);
 }));
 await new Promise(r=>ws.addEventListener('open',r));
 const wait=new Map();let id=0,sid;
 ws.addEventListener('message',e=>{let m=JSON.parse(e.data);wait.get(m.id)?.(m);wait.delete(m.id);});
 const send=(method,params={})=>new Promise((ok,no)=>{
   wait.set(++id,m=>m.error?no(Error(m.error.message)):ok(m.result));
   ws.send(JSON.stringify({method,params,id,sessionId:sid}));
 });
 const {targetInfos}=await send('Target.getTargets');
 sid=(await send('Target.attachToTarget',{targetId:targetInfos.find(t=>t.type==='page').targetId,flatten:true})).sessionId;
 await send('Page.enable');
 await send('Emulation.setDeviceMetricsOverride',{width:800,height:360,mobile:true,deviceScaleFactor:1});
 await send('Page.navigate',{url:'http://127.0.0.1:'+server.address().port+'/'});
 await new Promise(r=>setTimeout(r,750));
 async function measure(build){
   const mod=await WebAssembly.compileStreaming(fetch('/'+build+'.wasm'));
   const encoder=new TextDecoder();
   let log='',memory;
   const view=()=>new DataView(memory.buffer);
   const zero=(p,n)=>{view().setUint32(p,0,true);view().setUint32(n,0,true);return 0;};
   const imports={
     environ_sizes_get:zero,args_sizes_get:zero,environ_get:()=>0,args_get:()=>0,
     clock_time_get:(clock,precision,dest)=>{view().setBigUint64(dest,BigInt(Math.round(performance.now()*1e6)),true);return 0;},
     fd_write:(fd,io,n,result)=>{
       let len=0;
       for(let i=0;i<n;i++){
         const ptr=view().getUint32(io+8*i,true),size=view().getUint32(io+8*i+4,true);
         log+=encoder.decode(new Uint8Array(memory.buffer,ptr,size));len+=size;
       }
       view().setUint32(result,len,true);return 0;
     },
     random_get:(p,n)=>{crypto.getRandomValues(new Uint8Array(memory.buffer,p,n));return 0;},
     proc_exit:c=>{throw Error('exit '+c+' '+log);}
   };
   for(const {name} of WebAssembly.Module.imports(mod)) imports[name]??=()=>8;
   const app=await WebAssembly.instantiate(mod,{wasi_snapshot_preview1:imports});
   memory=app.exports.memory;
   try{app.exports._start();}catch(e){throw Error(e.message+' '+log);}
   return log;
 }
 await send('Emulation.setCPUThrottlingRate',{rate:4});
 for(const build of ['old','new']){
   const data=await send('Runtime.evaluate',{
     expression:'('+measure+')('+JSON.stringify(build)+')',awaitPromise:true,returnByValue:true
   });
   if(data.exceptionDetails)throw Error(data.exceptionDetails.exception?.description);
   console.log('CPU rate 4',build);
   console.log(data.result.value);
 }
 ws.close();
}finally{server.close();process.kill(-chrome.pid,'SIGKILL');}
