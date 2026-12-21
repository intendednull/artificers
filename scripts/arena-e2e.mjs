// Real local rooms, menu controls and rendered board pictures. No input
// is injected into the model and no party invitation leaves the tab.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const mapId = 'select.lobby.map';
const additions = ['Mossfall Vale', 'Helix Laboratory', 'Cinder Rail', 'Sunken Orchard'];

export async function walkArenas({
  ui, send, evaluate, runStep, synced, click, center, press, touchPath, checkLayout,
  mobile, W, H, safeArea, shotDir,
}) {
  const hit = id => runStep({do: 'click', id});
  const wait = until => runStep({wait: {until, timeout_ms: 8000}});
  const settle = () => runStep({wait: {settled: true}});
  const snapshot = async () => {
    const snap = await ui('snapshot');
    checkLayout(snap);
    return snap;
  };
  const chooser = async () => {
    const v = await ui('view');
    assert.equal(v.open_select, mapId);
    assert(v.arena_picker, 'Missing map preview grid');
    return v.arena_picker;
  };
  const shot = async name => {
    const {data} = await send('Page.captureScreenshot', {format: 'png'});
    if (shotDir) {
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, name + '.png'), Buffer.from(data, 'base64'));
    }
    return data;
  };
  // Read back the actual pixels in the browser. A missing texture can
  // leave both the button and its image node with perfectly good bounds.
  const signatures = new Map();
  const sample = (png, rects) => evaluate(`(async()=>{
    const raw = Uint8Array.from(atob('${png}'), c=>c.charCodeAt(0));
    const image = await createImageBitmap(new Blob([raw], {type:'image/png'}));
    const ctx = new OffscreenCanvas(image.width,image.height).getContext('2d',{willReadFrequently:true});
    ctx.drawImage(image,0,0);
    image.close();
    return ${JSON.stringify(rects)}.map(({x,y,w,h})=>{
      const rgba=ctx.getImageData(Math.round(x),Math.round(y),Math.floor(w),Math.floor(h)).data;
      const colors=new Set();
      let signature=0, bright=0;
      const mean=[0,0,0];
      for(let i=0;i<rgba.length;i+=4){
        const rgb=rgba[i]*65536+rgba[i+1]*256+rgba[i+2];
        if(Math.max(rgba[i],rgba[i+1],rgba[i+2])>72) bright++;
        for(let c=0;c<3;c++)mean[c]+=rgba[i+c];
        colors.add(rgb);
        signature=(Math.imul(signature,31)+rgb)>>>0;
      }
      return {colors:colors.size,bright,signature,mean:mean.map(x=>Math.round(x*4/rgba.length))};
    });
  })()`);
  const inside = (a, b) => a.x >= b.x - 1 && a.y >= b.y - 1 &&
    a.x + a.w <= b.x + b.w + 1 && a.y + a.h <= b.y + b.h + 1;
  const safe = {x:safeArea.left, y:safeArea.top, w:W-safeArea.left-safeArea.right, h:H-safeArea.top-safeArea.bottom};
  const buttons = async (picker, key) => {
    const b = picker.controls[key];
    assert(b && inside(b, safe) && b.w >= 43 && b.h >= 43, key + ' not reachable');
    await click(center(b));
  };
  const checkPage = async (name, seen) => {
    const picker = await chooser();
    const opts = await ui('options', mapId);
    const end = Math.min(picker.start + picker.page_size, opts.length);
    const rects = [];
    const controls = Object.values(picker.controls);
    for (let i=0; i<opts.length; i++) {
      const b = opts[i].rect, thumb = picker.images[i];
      if (i<picker.start || i>=end) {
        assert(!b && !thumb, 'Off-page arena is still active');
        continue;
      }
      assert(b && inside(b,safe), opts[i].label + ' outside viewport');
      assert(thumb && thumb.w>72 && thumb.h>38 && inside(thumb,b), opts[i].label + ' missing picture');
      assert(Math.abs(thumb.w/16 - thumb.h/9)<0.27, 'Stretched picture');
      // Ignore the small badge at the top of a saved or current card.
      rects.push({...thumb, y:thumb.y+thumb.h*.28, h:thumb.h*.70});
      controls.push(b);
    }
    for (const [i,b] of controls.entries()) {
      assert(inside(b,safe) && b.h>=43 && b.w>=43, 'Clipped or short gallery control');
      for(const a of controls.slice(0,i))
        assert(b.x>=a.x+a.w-1 || a.x>=b.x+b.w-1 || b.y>=a.y+a.h-1 || a.y>=b.y+b.h-1, 'Overlapping gallery controls');
    }
    const pixels = await sample(await shot(name),rects);
    for (const [i,p] of pixels.entries()) {
      const label=opts[picker.start+i].label;
      assert(p.colors>12 && p.bright>30, label + ' has no visible terrain');
      if (seen) {
        assert(!seen.has(p.signature), 'Repeated thumbnail at ' + label);
        seen.add(p.signature);
        signatures.set(label,p.mean);
      } else if (label==='Custom 1: Copy of Helix Laboratory') {
        const source=signatures.get('Helix Laboratory');
        assert(p.mean.every((value,c)=>Math.abs(value-source[c])<10), 'A fresh copy lost the laboratory colors');
      }
    }
    return picker;
  };
  const open = async () => {
    await hit('station.hub.simulator');
    await hit('btn.title.quick_duel');
    await settle();
    await wait({node:mapId,enabled:true});
  };
  await ui('cmd',{reset:{real:true, relay_down:false, layout:mobile?'compact_touch':'desktop'}});
  await ui('cmd',{manual_clock:true});
  await synced();
  await open();
  const current = async () => (await snapshot()).nodes[mapId]?.value;
  const initial = await current();
  const options = await ui('options',mapId);
  assert.deepEqual(options.slice(11,15).map(o=>o.label),additions);
  const cold = Date.now();
  await hit(mapId);
  console.log('  First gallery tap to settled view ' + (Date.now()-cold) + 'ms');
  const seen=new Set();
  let page=await checkPage('arena-grid-1',seen);
  assert.equal(page.start,0);
  if (page.page_size<options.length) {
    const first=(await ui('options', mapId))[1].rect;
    if(mobile){
      const start=center(first);
      await touchPath([start,{x:start.x-35,y:start.y},{x:start.x-72,y:start.y}]);
    } else {
      await buttons(page,'Next');
    }
    page=await checkPage('arena-grid-2',seen);
    assert.equal(page.start,page.page_size);
    assert.equal(await current(),initial,'Paging changed the lobby');
    await buttons(page,'Prev');
    page=await chooser();
    assert.equal(page.start,0);
  }
  assert.equal(seen.size,options.length);
  await buttons(page,'Back');
  assert.equal((await ui('view')).open_select,null);
  assert.equal(await current(),initial);
  const warm = Date.now();
  await hit(mapId);
  console.log('  Reopened gallery in ' + (Date.now()-warm) + 'ms');
  if (mobile) {
    await buttons(await chooser(),'Back');
    assert.equal(await current(),initial);
  } else {
    await press('End');
    assert.equal((await chooser()).focus,options.length-1);
    assert.equal(await current(),initial,'Keyboard browsing changed the lobby');
    await press('Escape');
    assert.equal(await current(),initial);
    await hit(mapId);
    await press('ArrowRight');
    await press('Enter');
    await settle();
    assert.equal(await current(),options[1].label);
  }
  // The first two maps share dimensions. Changing only the terrain
  // texture leaves the wrong skyline. Exercise M, L, then the Lab too.
  const maps = new Set();
  for (const [index, name] of additions.entries()) {
    if(index) await open();
    await runStep({do:'select',id:mapId,option:name});
    await settle();
    assert.equal(await current(),name);
    const preview=(await snapshot()).nodes['panel.lobby.arena'];
    assert(preview?.bounds && preview.value===name, 'Wrong selected preview for '+name);
    if (mobile) {
      const end = safeArea.top + (H - safeArea.top - safeArea.bottom) * 0.82;
      const {y,h} = preview.bounds;
      assert(y+h <= end+1, 'Spawn counts or device advice clipped below the map for '+name);
    }
    await shot('lobby-'+index);
    await hit('btn.lobby.toggle_ready');
    await wait({node:'btn.lobby.start_match',enabled:true});
    await hit('btn.lobby.start_match');
    await wait({node:'hud.phase',value:'action'});
    await synced();
    const state=await evaluate('window.__artificers_game.state()');
    assert.equal(state.level_title,name);
    assert(state.level_hash && !maps.has(state.level_hash));
    maps.add(state.level_hash);
    const [p]=await sample(await shot('match-'+index),[{x:W*.28,y:H*.28,w:W*.44,h:H*.43}]);
    assert(p.colors>30 && p.bright>150, 'World did not draw for '+name);
    // A WebGL world can keep the previous sky even while the title,
    // thumbnail, terrain and level hash all update. Sample broad color
    // relationships so a change of device or spawn seat is harmless.
    const [r,g,b]=p.mean;
    const matchesScene=[
      g>r+12 && g>b+2,              // Green forest terraces
      b>r+24 && b>g+10,             // Cobalt laboratory
      r>g+24 && r>b+24,             // Rust and firelight
      g>r+7 && b>r+7 && b>=g-2,     // Deep teal canopy
    ];
    assert(matchesScene[index], name+' has the wrong scenery, mean RGB '+p.mean);
    console.log('  '+name+' started with '+p.colors+' colors in the playfield, mean RGB '+p.mean);
    await hit('btn.hud.pause');
    await hit('btn.pause.forfeit');
    await hit('btn.forfeit.confirm');
    await wait({modals:['modal.post_match']});
    await hit('btn.post.main_menu');
    await wait({screen:'screen.title',modals:[]});
    await synced();
  }
  await shot('lab-return');
  await hit('station.hub.worlds');
  await hit('btn.canvas.library');
  const shelf=await snapshot();
  for (let i=0;i<15;i++) {
    const tile=shelf.nodes['btn.canvas.library.item.'+i];
    assert(tile?.bounds && inside(tile.bounds,safe), 'Editor tile outside safe area at '+i);
    assert.equal(tile.value,options[i].label,'Editor and lobby disagree at tile '+i);
  }
  await shot('canvas-library');
  await hit('btn.canvas.library.item.12');
  await hit('btn.canvas.library.copy');
  await hit('btn.canvas.save');
  await wait({stored:'map.0'});
  await hit('btn.canvas.exit');
  await open();
  const custom='Custom 1: Copy of Helix Laboratory';
  assert.equal(await current(),custom);
  await hit(mapId);
  const saved=await checkPage('arena-grid-saved');
  assert.equal(saved.focus,options.length);
  assert((await ui('options',mapId)).at(-1).rect);
  await buttons(saved,'Back');
  await runStep({do:'select',id:mapId,option:additions[0]});
  await settle();
  assert.equal(await current(),additions[0]);
  await runStep({do:'select',id:mapId,option:custom});
  await settle();
  assert.equal(await current(),custom);
  return seen.size;
}

// Local gallery checks exercise actual pointer input. Network checks use
// the same selection action to wait for both peers to acknowledge the map.
export async function selectSharedArena({host, guest, until, arena}) {
  const options=await host.ui('options',mapId);
  assert(options.some(o=>o.label===arena), 'Unknown arena '+arena);
  await host.act({Select:{id:mapId,option:arena}});
  for (const peer of [host,guest]) {
    const snapshot=await until(peer,'acknowledged preview of '+arena,30,s=>
      s.nodes[mapId]?.value===arena &&
      s.nodes['panel.lobby.arena']?.value===arena &&
      !s.nodes['badge.lobby.map_syncing']);
    assert.equal(snapshot.nodes[mapId].enabled,peer===host,'Only the host should be able to change maps');
  }
}

export async function checkSharedArena({host, guest, arena}) {
  const states=await Promise.all([host.game('state'),guest.game('state')]);
  for (const state of states) {
    assert.equal(state.level_title,arena);
    assert(state.level_hash,'Missing map hash at match start');
  }
  assert.equal(states[0].level_hash,states[1].level_hash,'Peers loaded different terrain');
}
