// Run via scripts/ui-walk.mjs --element-map. Inspect the actual generated
// document. No requests to the production game or system clipboard.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export async function walkMap({send,evaluate,baseUrl,shotDir,sleep,W,H}) {
  const url=new URL('element-map.html#Acid/Metal',baseUrl);
  assert.equal(url.hostname,'127.0.0.1');
  await send('Page.navigate',{url:url.href});
  for(let i=0;i<200;i++){
    if(await evaluate('!!document.querySelector("#detail a")').catch(()=>false)) break;
    await sleep(25);
  }
  const read=expr=>evaluate('(()=>{'+expr+'})()');
  const checkPage=async key=>{
    await evaluate('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))');
    assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'),key+' overflows');
    assert(await read('return [...document.querySelectorAll("#detail a")].every(a=>a.getBoundingClientRect().width>1 && a.getBoundingClientRect().right<=innerWidth+1)'),key+' link clipped');
    if(W>=750 && H>=340){
      const visible=await read(`
        const r=document.querySelector('#matrix button.selected').getBoundingClientRect();
        const c=document.querySelector('.corner').getBoundingClientRect();
        return r.left>=c.right-1 && r.top>=c.bottom-1 && r.bottom<=innerHeight+1 &&
          document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)?.matches('button.selected');
      `);
      assert(visible,key+' selected contact hidden behind a header');
    }
    if(shotDir){
      await mkdir(shotDir,{recursive:true});
      const {data}=await send('Page.captureScreenshot',{format:'png'});
      await writeFile(join(shotDir,'contact-'+key+'-'+W+'x'+H+'.png'),Buffer.from(data,'base64'));
    }
  };
  const info=await read(`
    const grid=document.querySelectorAll('#matrix td button');
    const {forms,rules}=JSON.parse(document.querySelector('#model').textContent);
    return [forms.length,grid.length,rules.length,document.querySelectorAll('#matrix td button.live').length,
      document.querySelector('#detail').innerText,document.querySelector('#detail a')?.hash];
  `);
  assert.equal(info[0],42);
  assert.equal(info[1],info[0]**2);
  assert.equal(info[2],info[3]);
  assert.match(info[4],/Brimstone fumes/);
  assert.equal(info[5],'#spell=1.gas.element-Brimstone');
  await checkPage('acid');
  assert.equal(await read("document.querySelector('#swap').click(); return location.hash"),'#Metal/Acid');
  assert.match(await evaluate("document.querySelector('#detail').innerText"),/Inert/);
  const profiles=await read(`
    const rows=JSON.parse(document.querySelector('#model').textContent).forms;
    const src=document.querySelector('#source');
    return rows.filter(cell=>cell.phase==='Vapor').map(f=>{
      src.value=f.id; src.dispatchEvent(new Event('change'));
      const a=document.querySelector('#family a');
      return a?.hash==='#spell=1.gas'+(f.element?'.element-'+f.element:'')&&a.origin==='https://artificers.fly.dev';
    });
  `);
  assert.equal(profiles.length,14);
  assert(profiles.every(Boolean));
  const filtered=await read(`
    document.querySelector('[data-verb="Chill"]').click();
    document.querySelector('#listBtn').click();
    return [...document.querySelectorAll('#list button')].map(b=>b.dataset.key);
  `);
  assert(filtered.includes('Vapor_Water|Ice'));
  await read("document.querySelector('#gridBtn').click();document.querySelector('#clear').click()");
  await evaluate("location.hash='Brimstone/Water'");
  for(let i=0;i<80 && !await evaluate("document.querySelectorAll('#detail a').length===2");i++) await sleep(25);
  assert.deepEqual(await read("return [...document.querySelectorAll('#detail a')].map(a=>a.hash)"),[
    '#spell=1.gas.element-Water','#spell=1.gas.element-Brimstone'
  ]);
  await checkPage('two-products');
  await read("document.querySelector('#matrix button.selected').focus()");
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'ArrowRight',code:'ArrowRight',windowsVirtualKeyCode:39});
  await send('Input.dispatchKeyEvent',{type:'keyUp',key:'ArrowRight',code:'ArrowRight',windowsVirtualKeyCode:39});
  assert.equal(await evaluate('location.hash'),'#Brimstone/Oil');
  assert(await evaluate('document.activeElement.matches("#matrix .selected")'));
}
