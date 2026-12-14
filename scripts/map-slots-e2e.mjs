// A disposable, loopback-only browser profile. Construct eight distinct
// valid fixtures with real editor actions. Choose, cancel and confirm
// replacements using real clicks, then compare the eight thumbnails
// pixel-for-pixel in the new document.
export async function mapSlots({pageUrl,send,evaluate,ui,synced,runStep,checkLayout,sleep,checkpoint}){
  if (new URL(pageUrl).hostname !== '127.0.0.1') throw Error('Requires an isolated local test profile');
  const require = (ok,message)=>{if(!ok)throw Error(message)};
  const state = async () => {
    await synced();
    const snap = await ui('snapshot');
    checkLayout(snap);
    return snap;
  };
  const press=async id=>{
    await runStep({do:'click',id});
    return (await state()).nodes;
  };
  const reload=async()=>{
    await evaluate('window.__previousMapPage=true');
    await send('Page.reload',{ignoreCache:true});
    const until=Date.now()+60000;
    while(!await evaluate('!!window.__runebreak_ui && !window.__previousMapPage').catch(()=>false)){
      require(Date.now()<until,'Could not reload map store');
      await sleep(100);
    }
    await ui('cmd',{manual_clock:true});
    require((await state()).active_screen==='screen.title','Did not boot on title');
  };
  const make = async (number) => {
    const s=await press('btn.title.world_canvas');
    const stone=Object.keys(s).find(id=>id.startsWith('palette.canvas.mat.') && s[id].label==='Stone');
    require(stone,'Missing Stone ink');
    const drag=(x,y,a,b)=>({Canvas:{id:'canvas.canvas.level',op:{DragPath:[[x,y],[a,b]]}}});
    const spawn=x=>({Canvas:{id:'canvas.canvas.level',op:{ClickAt:{x,y:223}}}});
    for(const op of [
      {Click:stone},
      {Click:'tool.canvas.line'},
      {Select:{id:'slider.canvas.brush_size',option:'32'}},
      drag(0,240,511,240),drag(0,272,511,272),
      drag(132+number*24,235,132+number*24,197-number*15),
      {Click:'tool.canvas.spawn'},spawn(70),spawn(435),
    ])await ui('act',op);
    const draft=(await state()).nodes;
    require(draft['badge.canvas.validator']?.value==='pass','Invalid fixture '+number+' '+draft['canvas.canvas.level']?.value);
  };
  const save='btn.canvas.save';
  const slots='btn.canvas.replace.slot.';
  const confirm='btn.canvas.replace.confirm';
  const cancel='btn.canvas.replace.cancel';
  const shots=async()=>{
    const snap=await state();
    require(snap.open_modals.includes('modal.canvas.replace'),'Ninth map silently replaced a map');
    require(!snap.nodes[confirm]?.enabled,'Destructive confirmation was enabled by default');
    const pixels=[];
    for(let i=0;i<8;i++){
      const n=snap.nodes[slots+i];
      require(n?.value==='Custom Map '+(i+1),'Slot '+(i+1)+' missing or renamed');
      const b=n.bounds;
      require(b&& b.w>=80 && b.h>=50,'Thumbnail clipped');
      const clip={x:Math.ceil(b.x)+9,y:Math.ceil(b.y)+8,width:Math.floor(b.w)-18,height:Math.floor(b.h)-36,scale:1};
      const {data}=await send('Page.captureScreenshot',{format:'png',clip});
      pixels.push(data);
    }
    return pixels;
  };
  for(let i=0;i<8;i++){
    await make(i);
    const after=await press(save);
    require(after[save]?.label==='Save map '+(i+1),'Wrong slot on save '+(i+1));
    await press('btn.canvas.exit');
  }
  await sleep(600);
  await make(8);
  await press(save);
  const before=await shots();
  require(new Set(before).size===8,'Expected eight different map thumbnails');
  await checkpoint('full');
  const selected=await press(slots+2);
  require(selected[confirm]?.enabled && selected[slots+2].selected,'Replacement not selected');
  const a=selected[slots+2].bounds,b=selected[confirm].bounds;
  require(a.y+a.h<b.y,'Second tap could hit the confirm button');
  await press(slots+2);
  await checkpoint('choose');
  await press(cancel);
  require((await state()).nodes[save]?.label==='Save','Cancel bound the new draft to a slot');
  await press(save);
  const unchanged=await shots();
  require(before.every((p,i)=>p===unchanged[i]),'A map changed on Cancel');
  await press(slots+2);
  const replaced=await press(confirm);
  require(replaced[save]?.label==='Save map 3','Replace did not bind map 3');
  await press('btn.canvas.exit');
  await sleep(600);
  await reload();
  await make(8);
  await press(save);
  const after=await shots();
  for(let i=0;i<8;i++) require((after[i]===before[i])===(i!==2),'Unexpected change at slot '+(i+1));
  await checkpoint('restored');
  await press(cancel);
  await press('btn.canvas.exit');
  await press('btn.discard.confirm');
  require((await state()).active_screen==='screen.title','Draft failed to close');
}
