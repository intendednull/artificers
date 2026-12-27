// The player's list of books with 3, 12 and 60 of them, on a disposable local browser profile.
// Everything is a real tap, scroll, key press or page reload. Pictures of every size with --shots.
export async function walkBooks({pageUrl, send, evaluate, ui, synced, runStep, checkLayout, sleep, checkpoint, mobile, W, H}) {
  if (new URL(pageUrl).hostname !== '127.0.0.1') throw Error('Requires an isolated local test profile');
  const need = (ok, message) => { if (!ok) throw Error(message); };
  const state = async () => {
    await synced();
    const snap = await ui('snapshot');
    checkLayout(snap);
    return snap;
  };
  const tap = async id => { await runStep({do: 'click', id}); return (await state()).nodes; };
  const key = async code => { await runStep({do: 'key', key: code}); return (await state()).nodes; };
  const ids = (nodes, prefix) => Object.keys(nodes).filter(k => k.startsWith(prefix))
    .sort((a, b) => Number(a.slice(prefix.length)) - Number(b.slice(prefix.length)));
  const ROW = 'tab.codex.book.', TAB = 'tab.craft.book.';
  const list = nodes => ids(nodes, ROW).map(k => nodes[k].label);
  // The open book must be fully visible and large enough to hit.
  const inView = (nodes, prefix, label) => {
    const id = ids(nodes, prefix).find(k => nodes[k].selected);
    const b = nodes[id]?.bounds;
    need(b && b.y >= 0 && b.y + b.h <= H && b.h >= (mobile ? 43 : 32), `${label}: open book out of view ${id} ${JSON.stringify(b)}`);
    return id;
  };
  const scroll = async (nodes, dy) => {
    const box = Object.values(ids(nodes, ROW).map(k => nodes[k].bounds).filter(Boolean));
    need(box.length >= 3, 'Fewer than three books on screen');
    const at = {x: box[1].x + box[1].w / 2, y: box[1].y + box[1].h / 2};
    if (mobile) {
      const touch = (type, y) => send('Input.dispatchTouchEvent', {type, touchPoints: y === null ? [] : [{x: at.x, y, id: 7}]});
      await touch('touchStart', at.y + 80);
      for (let i = 1; i <= 8; i++) { await touch('touchMove', at.y + 80 - dy * i / 8); await sleep(20); }
      await touch('touchEnd', null);
    } else {
      await send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...at});
      await synced();
      await send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: at.x, y: at.y, deltaX: 0, deltaY: dy});
    }
    await sleep(150);
    return (await state()).nodes;
  };

  // Boots from the browser's own store. A test reset of the page would only keep things in memory.
  const reload = async () => {
    // The store writes half a second after the last change.
    await sleep(1500);
    await evaluate('window.__previousBooksPage = true');
    await send('Page.reload', {ignoreCache: true});
    const until = Date.now() + 60000;
    while (!await evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading") && !window.__previousBooksPage').catch(() => false)) {
      need(Date.now() < until, 'The page did not come back');
      await sleep(100);
    }
    await ui('cmd', {manual_clock: true});
    const snap = await state();
    need(snap.active_screen === 'screen.title' && !snap.open_modals.length, 'The reload ended elsewhere: ' + [snap.active_screen, ...snap.open_modals]);
  };

  await reload();
  let nodes = await tap('station.hub.crafting');
  need(ids(nodes, TAB).length === 5 && ids(nodes, TAB).every(k => nodes[k].value === 'ready-made'), 'A new player should find five ready-made books');
  await checkpoint('new-player');
  nodes = await tap('btn.craft.books');
  await tap(ROW + '4');
  nodes = await tap('btn.codex.remove');
  nodes = await tap('btn.codex.remove');
  need(list(nodes).length === 3 && nodes['btn.codex.undo'] && nodes['btn.codex.again.1'], 'Three books, undo and two to add again');
  await checkpoint('3-list');
  await tap('btn.codex.close');
  await checkpoint('3-editor');
  await tap('btn.craft.books');
  await runStep({do: 'type', id: 'input.codex.name', text: 'Nightbird'});
  nodes = (await state()).nodes;
  need(ids(nodes, ROW).some(k => nodes[k].label === 'Nightbird' && nodes[k].value === 'edited'), 'Renaming a ready-made book did not mark it');

  for (const count of [12, 60]) {
    while (list(nodes).length < count) nodes = await tap('btn.codex.add');
    inView(nodes, ROW, count + ' after adding');
    await checkpoint(count + '-list');
    // Scrolling moves the rows and opens nothing.
    const open = ids(nodes, ROW).find(k => nodes[k].selected);
    if (!mobile) {
      nodes = await key('Home');
      need(nodes[ROW + '0'].selected, 'Home does not open the first book');
      nodes = await key('PageDown');
      need(nodes[ROW + '1'].selected, 'Page Down does not move the book');
      nodes = await key('PageUp');
      nodes = await key('ArrowDown');
      inView(nodes, ROW, count + ' by keyboard');
      nodes = await key('End');
      // Holding Delete removes one book, and Undo brings it back.
      const press = (type, autoRepeat) => send('Input.dispatchKeyEvent', {type, autoRepeat, key: 'Delete', code: 'Delete', windowsVirtualKeyCode: 46});
      await press('rawKeyDown', false);
      for (let i = 0; i < 4; i++) { await sleep(40); await press('rawKeyDown', true); }
      await press('keyUp', false);
      nodes = (await state()).nodes;
      need(list(nodes).length === count - 1, `Holding Delete left ${list(nodes).length} of ${count} books`);
      nodes = await tap('btn.codex.undo');
      need(list(nodes).length === count, 'Undo did not bring the book back');
    }
    need(nodes[open].selected, 'Lost the open book');
    const top = nodes[open].bounds.y;
    nodes = await scroll(nodes, -120);
    need(nodes[open].selected, 'Scrolling opened another book');
    need(!nodes[open].bounds || nodes[open].bounds.y > top + 20, 'The list did not scroll');
    await tap('btn.codex.close');
    nodes = (await state()).nodes;
    inView(nodes, TAB, count + ' beside the editor');
    await checkpoint(count + '-editor');
    nodes = await tap('btn.craft.books');
  }

  await runStep({do: 'type', id: 'input.codex.name', text: 'Lantern'});
  nodes = (await state()).nodes;
  const saved = list(nodes);
  await tap('btn.codex.close');
  const save = (await state()).nodes['btn.craft.save_back'].bounds;
  need(save && save.x + save.w <= W, 'Save is outside the screen: ' + JSON.stringify(save));
  await tap('btn.craft.save_back');
  await reload();
  await tap('station.hub.crafting');
  nodes = await tap('btn.craft.books');
  need(JSON.stringify(list(nodes)) === JSON.stringify(saved), 'The list changed on reload');
  need(nodes[inView(nodes, ROW, 'after reload')].label === 'Lantern', 'The equipped book changed on reload');
  if (!mobile) {
    await key('End');
    const sizes = [list((await state()).nodes).length];
    const del = (type, autoRepeat) => send('Input.dispatchKeyEvent', {
      type, key:'Delete', code:'Delete', windowsVirtualKeyCode:46, autoRepeat,
    });
    for(const repeat of [false, true, true, true]) {
      await del('rawKeyDown', repeat);
      sizes.push(list((await state()).nodes).length);
    }
    await del('keyUp', false);
    console.log('Held Delete, list lengths', JSON.stringify(sizes));
    await checkpoint('held-delete');
    nodes = await tap('btn.codex.undo');
    console.log('After Undo remove', list(nodes).length);
    await tap('btn.codex.close');
    await tap('btn.craft.save_back');
    await reload();
    await tap('station.hub.crafting');
    nodes = await tap('btn.craft.books');
    console.log('After Save and reload',list(nodes).length);
    need(list(nodes).length===60, 'One held key removed extra books despite Undo');
  }
  await tap('btn.codex.close');
  await tap('btn.craft.cancel');

  await tap('station.hub.simulator');
  await tap('btn.title.quick_duel');
  const seat = 'select.lobby.spellbook.0';
  nodes = (await state()).nodes;
  need(nodes[seat].value === 'Lantern', 'The lobby equips another book: ' + nodes[seat].value);
  await runStep({do: 'click', id: seat});
  await synced();
  await checkpoint('60-lobby');
  // The picker opens at the current book. Take another one that is in view with it.
  const options = await ui('options', seat);
  need(options.find(o => o.label === 'Lantern')?.rect, 'The picker opens away from the current book');
  const other = options.filter(o => o.rect && o.label !== 'Lantern').at(-1);
  need(other, 'Only one book in the picker');
  await runStep({do: 'select', id: seat, option: other.label});
  nodes = await tap('btn.lobby.open_craft');
  need(nodes['input.craft.book_name'].value === other.label, 'The Workshop and the lobby disagree on the book');

  if (!mobile) {
    const reach=async (id,direction='Tab')=>{
      const visited=new Set();
      for(let i=0;i<100;i++){
        if((await ui('view')).focus===id)return;
        await key(direction);
        const f=(await ui('view')).focus;
        if(visited.has(f))break;
        visited.add(f);
      }
      need((await ui('view')).focus===id,'Could not reach '+id+' via '+direction+' '+[...visited]);
    };
    await reach('btn.craft.books');
    await key('Enter');
    await reach('input.codex.name');
    await key('Ctrl+KeyA');
    nodes=await key('KeyZ');
    need(nodes['input.codex.name']?.value==='z','Failed to rename via keyboard');
    await checkpoint('keyboard-rename');
    await key('Tab');
    await reach('btn.codex.remove','Shift+Tab');
    for(const autoRepeat of [false,true,true]){
      await send('Input.dispatchKeyEvent',{type:'keyDown',code:'Space',key:' ',text:' ',windowsVirtualKeyCode:32,autoRepeat});
      await synced();
    }
    await send('Input.dispatchKeyEvent',{type:'keyUp',code:'Space',key:' ',windowsVirtualKeyCode:32});
    nodes=(await state()).nodes;
    console.log('Held Space over Remove',list(nodes).length);
    need(list(nodes).length===59,'Held Space should remove one book');
  }
}
