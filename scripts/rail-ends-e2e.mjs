// The ends of a long spell on a phone: every rune by touch on the arrows, and by dragging one to the end of the row.
export async function walkRailEnds({send, ui, synced, runStep, sleep, shot}) {
  const need = (ok, message) => { if (!ok) throw Error(message); };
  const [PREV, NEXT, SLOT] = ['btn.craft.rail_prev', 'btn.craft.rail_next', 'slot.craft.rune.'];
  const state = async () => { await synced(); return (await ui('snapshot')).nodes; };
  const slots = nodes => Object.keys(nodes).filter(k => k.startsWith(SLOT)).map(k => Number(k.slice(SLOT.length))).sort((a, b) => a - b);
  const runes = nodes => slots(nodes).filter(i => !nodes[SLOT + i].label.startsWith('('));
  const covers = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
  // A tap on the far side of the arrow, which is what the library used to cover.
  const tap = async id => {
    const b = (await state())[id].bounds;
    const at = {x: b.x + b.w - 4, y: b.y + b.h / 2, id: 9};
    await send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [at]});
    await synced();
    await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
    return state();
  };
  let width, height;
  const free = (nodes, label) => {
    for (const id of [PREV, NEXT]) {
      const b = nodes[id].bounds;
      need(b && b.w >= 44 && b.h >= 44 && b.x >= 0 && b.x + b.w <= width, `${label}: ${id} at ${JSON.stringify(b)}`);
      for (const [other, n] of Object.entries(nodes))
        need(other === id || !n.bounds || other.startsWith('screen.') || !covers(b, n.bounds), `${label}: ${id} and ${other} overlap`);
    }
  };
  for ([width, height] of [[667, 375], [844, 390]]) {
    await send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: true});
    await sleep(300);
    await ui('cmd', {reset: {relay_down: false, real: true, layout: 'compact_touch'}});
    await runStep({do: 'click', id: 'station.hub.crafting'});
    let longest = {last: 0};
    const books = Object.keys(await state()).filter(k => /^tab\.craft\.(book|preset)\.\d+$/.test(k));
    for (const book of books) for (let spell = 0; spell < 7; spell++) {
      await runStep({do: 'click', id: book});
      await runStep({do: 'click', id: 'tab.craft.spell.' + spell});
      let nodes = await state();
      const label = `${width}x${height} ${book} spell ${spell + 1}`;
      if (!nodes[NEXT]) continue;
      free(nodes, label);
      need(!nodes[PREV].enabled && nodes[NEXT].enabled, label + ' does not start at its first rune');
      for (let i = 0; nodes[NEXT].enabled; i++) {
        need(i < 8, label + ' never ends');
        nodes = await tap(NEXT);
        free(nodes, label);
      }
      const last = runes(nodes).at(-1);
      if (last > longest.last) longest = {book, spell, last};
      while (nodes[PREV].enabled) nodes = await tap(PREV);
      need(slots(nodes)[0] === 0, label + ' does not go back to its first rune');
    }
    need(longest.last >= 6, 'No long spell found');
    // The first rune of the longest spell, held at the end of the row until the open end shows.
    await runStep({do: 'click', id: longest.book});
    await runStep({do: 'click', id: 'tab.craft.spell.' + longest.spell});
    await shot(`rail-${width}-first`);
    const first = (await state())[SLOT + 0].label;
    await runStep({do: 'drag', from: SLOT + 0, via: NEXT, to: SLOT + (longest.last + 1)});
    const nodes = await state();
    need(runes(nodes).at(-1) === longest.last && nodes[SLOT + longest.last].label === first, `${width}x${height}: dragging did not put ${first} last`);
    free(nodes, `${width}x${height} after dragging`);
    await shot(`rail-${width}-last`);
    console.log(`rail ${width}x${height}: ${longest.last + 1} runes by arrow and by dragging, every arrow free`);
  }
}

// Between two cutouts: Back and Save by touch, and the tools behind More.
export async function walkTopRow({send, ui, synced, runStep, sleep, shot, inspectLayout, W, H, safeArea}) {
  const need = (ok, message) => { if (!ok) throw Error(message); };
  const state = async () => { await synced(); return ui('snapshot'); };
  const MORE = 'select.craft.more';
  try {
    for (const [width, side, count] of [[740, 59, 3], [640, 59, 4], [740, 34, 0]]) {
      await send('Emulation.setDeviceMetricsOverride', {width, height: 360, deviceScaleFactor: 1, mobile: true});
      await sleep(400);
      await ui('cmd', {reset: {relay_down: false, real: true, layout: 'compact_touch'}});
      await ui('cmd', {safe_area: {top: 0, right: side, bottom: 0, left: side}});
      await runStep({do: 'click', id: 'station.hub.crafting'});
      const at = `${width} px with ${side} px cutouts`;
      const snap = await state();
      const issues = new Map();
      inspectLayout(snap, width, 360, {top: 0, right: side, bottom: 0, left: side}, issues);
      need(!issues.size, `${at}: ${[...issues.values()].join('; ')}`);
      let {nodes} = snap;
      for (const id of ['btn.craft.cancel', 'btn.craft.save_back']) {
        const b = nodes[id].bounds;
        need(b && b.x >= side && b.x + b.w <= width - side, `${at}: ${id} at ${JSON.stringify(b)}`);
      }
      // All seven spells: one press on the far side of each tab.
      for (let spell = 0; spell < 7; spell++) {
        const id = 'tab.craft.spell.' + spell, b = nodes[id].bounds;
        const at = {x: b.x + b.w - 4, y: b.y + b.h / 2, id: 9};
        await send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [at]});
        await synced();
        await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
        nodes = (await state()).nodes;
        need(nodes[id].selected, `${width} px with ${side} px cutouts: spell ${spell + 1} cannot be opened at ${JSON.stringify(b)}`);
      }
      need(!!nodes[MORE] === count > 0, `${at}: More is ${nodes[MORE] ? '' : 'not '}there`);
      await shot(`top-${width}-${side}`);
      if (count) {
        await runStep({do: 'click', id: MORE});
        await synced();
        const list = await ui('options', MORE);
        need(list.length === count && list.every(o => o.rect && o.rect.x >= side && o.rect.x + o.rect.w <= width - side && o.rect.h >= 44), `${at}: ${JSON.stringify(list)}`);
        await shot(`more-${width}-${side}`);
        await runStep({do: 'click', id: MORE});
        await runStep({do: 'select', id: MORE, option: 'Import'});
        need((await state()).open_modals.at(-1) === 'modal.import_code', at + ': Import did not open');
        await runStep({do: 'click', id: 'btn.import.cancel'});
      }
      await runStep({do: 'click', id: 'btn.craft.save_back'});
      need((await state()).active_screen === 'screen.title', at + ': Save did not leave the Workshop');
      console.log(`top row at ${at}: Back and Save free, ${count} tools behind More`);
    }
  } finally {
    await ui('cmd', {safe_area: safeArea ?? {top: 0, right: 0, bottom: 0, left: 0}});
    await send('Emulation.setDeviceMetricsOverride', {width: W, height: H, deviceScaleFactor: 1, mobile: true});
  }
}

export async function recheckTop({send,ui,synced,runStep,sleep,shot}) {
  const need=(ok,msg)=>{if(!ok)throw Error(msg)};
  const key=key=>runStep({do:'key',key});
  const MORE='select.craft.more', SAVE='btn.craft.save_back', BACK='btn.craft.cancel', DUEL='btn.craft.duel';
  const state=async()=>{await synced();return ui('snapshot')};
  const tap=id=>runStep({do:'click',id});
  const change=async(width,side)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height:360,deviceScaleFactor:1,mobile:true});
    await sleep(300);
    await ui('cmd',{safe_area:{top:0,left:side,right:side,bottom:0}});
    await sleep(300); await synced();
  };
  const setup=async (lobby=false)=>{
    await ui('cmd',{reset:{relay_down:false,real:true,layout:'compact_touch'}});
    await ui('cmd',{manual_clock:true});
    await change(740,59);
    if(lobby){
      await tap('station.hub.simulator'); await tap('btn.title.quick_duel');
      await runStep({do:'tick',ms:80});
      await tap('btn.lobby.open_craft');
    } else await tap('station.hub.crafting');
    await runStep({do:'tick',ms:2200});
  };
  const show=async name=>{
    const snap=await state(),v=await ui('view'),nodes=snap.nodes;
    const list=await ui('options', MORE);
    console.log('RECHECK',name,JSON.stringify({screen:snap.active_screen,modal:snap.open_modals,more:nodes[MORE]?.bounds,open:v.open_select,list:list.map(o=>[o.label,o.enabled,o.rect?.x,o.rect?.y]),save:nodes[SAVE]?.bounds,back:nodes[BACK]?.bounds,duel:nodes[DUEL]?.bounds}));
    await shot('review-'+name);
  };
  await setup();
  await tap(MORE);await show('start');
  await change(640,59);await show('narrow-open');
  need(!(await ui('view')).open_select,'More did not close on 3 to 4');
  await tap(MORE);await key('ArrowUp');await show('reset-selected');
  await change(740,59);
  need(!(await ui('view')).open_select,'Reset survived a fold');
  await tap(MORE);
  await change(844,0);await show('wide');
  need(!(await ui('view')).open_select,'More outlives its button');
  await change(740,59);await show('return');
  need(!(await ui('view')).open_select,'More reopened on rotating back');
  await setup();
  await tap(MORE);await change(844,0);
  await tap(SAVE);await show('wide-save');
  await setup(true);await show('lobby');
  need(!(await state()).nodes[DUEL],'Save + Duel present in lobby');
  await tap(MORE);await show('lobby-more');
  await tap(MORE);await tap(SAVE);await show('lobby-save');
  need((await state()).active_screen==='screen.lobby_room','Save did not return to lobby');
  await setup(true);await change(640,59);await tap(BACK);await show('lobby-back');
  need((await state()).active_screen==='screen.lobby_room','Back did not return to lobby');
  await setup();
  const rail=async()=>JSON.stringify(Object.entries((await state()).nodes)
    .filter(([k])=>k.startsWith('slot.craft.rune.')).map(([k,v])=>[k,v.label,v.value,v.selected]));
  await tap('slot.craft.rune.1');
  const selected=(await state()).nodes;
  need(selected['slot.craft.rune.1'].selected && selected['btn.craft.move_right']?.enabled,'Need a movable rune');
  const before=await rail();
  await tap(MORE);await show('touch-with-rune');
  await key('ArrowRight');await show('right-with-rune');
  need(await rail()===before && (await ui('view')).open_select===MORE,'Right reached the selected rune or closed the menu');
  await key('ArrowLeft');
  need(await rail()===before && (await ui('view')).open_select===MORE,'Left reached the selected rune or closed the menu');
  console.log('RECHECK selected rail unchanged',before);
  await key('ArrowDown');await show('arrow');
  need((await ui('view')).open_select===MORE && !!(await state()).nodes[MORE],'ArrowDown activated Combos');
  await key('ArrowUp');await show('import-selected');await key('Enter');await show('import-open');
  need((await state()).open_modals.at(-1)==='modal.import_code','Down Up Enter did not activate Import');
  await tap('btn.import.cancel');
  await key('ArrowRight');
  console.log('RECHECK control Right with menu closed',await rail());
  need(await rail()!==before,'Right should move the rune after closing');
  await setup();
  for(const [w,s] of [[640,64],[640,45],[650,0],[649,0],[667,44],[568,44],[640,59],[740,45],[740,44],[720,0],[780,0],[800,0]]){
    await change(w,s);await show('span-'+(w-2*s)+'-'+w);
    const {nodes}=await state();
    const tabs=Array.from({length:7},(_,i)=>nodes['tab.craft.spell.'+i]?.bounds);
    console.log('TABS',w,s,tabs.map(t=>t?.w+'@'+t?.y).join(' '));
  }

  await setup();
  for(let i=0;i<7;i++) {
    await tap('tab.craft.spell.'+i); await tap('btn.craft.clear_spell');
  }
  await tap(MORE);await show('export-disabled');
  const opts=await ui('options',MORE);
  if(opts.some(o=>o.label==='Export'&&!o.enabled)){
    await key('ArrowDown'); await key('ArrowDown');await show('skip-export');
    await key('Space');
    need((await state()).open_modals.at(-1)==='modal.import_code','Space failed to skip disabled Export');
    console.log('RECHECK disabled Export skipped');
  }
}
