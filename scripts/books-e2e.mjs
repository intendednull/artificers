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
    need(!!nodes['input.codex.find'] === count >= 20, 'Search field with ' + count + ' books');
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
  // A search shows the books it finds and opens none of them.
  const before = list(nodes);
  await runStep({do: 'type', id: 'input.codex.find', text: 'night'});
  nodes = (await state()).nodes;
  need(JSON.stringify(list(nodes)) === '["Nightbird"]', 'Found ' + JSON.stringify(list(nodes)));
  need(nodes['readout.codex.count'].value === '1 of 60 books', 'Count: ' + nodes['readout.codex.count'].value);
  need(nodes['input.codex.name'].value === 'Lantern', 'Searching opened another book');
  await runStep({do: 'type', id: 'input.codex.find', text: '(1'});
  await checkpoint('60-found');
  await runStep({do: 'type', id: 'input.codex.find', text: 'nothing like it'});
  nodes = (await state()).nodes;
  await checkpoint('60-found-none');
  need(!nodes['btn.codex.remove'].enabled, 'Remove acts on a book that the search does not show');
  if (mobile) nodes = await tap('btn.codex.find_clear');
  else {
    // By keyboard: Tab goes on from the field to Clear.
    await tap('input.codex.find');
    await key('Tab');
    nodes = await key('Space');
  }
  need(JSON.stringify(list(nodes)) === JSON.stringify(before), 'Books are missing after the search');
  inView(nodes, ROW, 'after the search');
  // Sorting is one step, and Undo takes it back. The open book stays open and in view.
  const reach = async (id, combo) => {
    const order = [];
    for (let i = 0; i < 45; i++) {
      const focus = (await ui('view')).focus;
      if (order.includes(focus)) break;
      order.push(focus);
      if (focus === id) {
        console.log('Review focus', combo, JSON.stringify(order));
        return;
      }
      await key(combo);
    }
    throw Error('Cannot reach ' + id + ' via ' + combo + ' ' + JSON.stringify(order));
  };
  if (!mobile) {
    await reach('btn.codex.sort', 'Tab');
    await reach('input.codex.name', 'Tab');
    await reach('btn.codex.sort', 'Shift+Tab');
    nodes = await key('Space');
  } else nodes = await tap('btn.codex.sort');
  need(JSON.stringify(list(nodes)) !== JSON.stringify(before) && !nodes['btn.codex.sort'].enabled, 'The list was not sorted');
  need(nodes[inView(nodes, ROW, 'after sorting')].label === 'Lantern', 'Sorting opened another book');
  await checkpoint('60-sorted');
  if (!mobile) {
    await reach('btn.codex.undo','Tab');
    nodes = await key('Space');
  } else nodes = await tap('btn.codex.undo');
  need(JSON.stringify(list(nodes)) === JSON.stringify(before), 'Undo did not bring the order back');
  need(nodes[inView(nodes, ROW, 'after undo')].label === 'Lantern', 'Undo opened another book');
  // One visible search result, but the open book is not among the results.
  await runStep({do:'type',id:'input.codex.find',text:'night'});
  nodes=(await state()).nodes;
  await checkpoint('review-hidden');
  console.log('Review filtered',JSON.stringify(list(nodes)),nodes['input.codex.name'].value,nodes['btn.codex.remove'].enabled);
  need(!nodes['btn.codex.remove'].enabled, 'Remove enabled with other book visible');
  need(!nodes['btn.codex.reset'].enabled, 'Reset enabled with other book visible');
  if((await state()).nodes['btn.codex.find_clear'])await tap('btn.codex.find_clear');
  nodes=(await state()).nodes;
  need(JSON.stringify(list(nodes))===JSON.stringify(before),'Books changed after Undo');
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
    const change = (id,text) => runStep({do:'type',id:'input.codex.'+id,text});
    await change('name','Nightfall');
    await change('find','night');
    nodes = await tap('input.codex.find');
    need(nodes['input.codex.name'].value === 'Nightfall' && list(nodes).length === 2, 'Expected two matching books');
    nodes = await key('Enter');
    need(nodes['input.codex.name']?.value === 'Nightbird', 'Enter did not open the first result');
    await change('name','Beacon');
    nodes = await tap('input.codex.name');
    need(!nodes['btn.codex.reset'].enabled && !nodes['btn.codex.remove'].enabled, 'Destructive controls enabled after rename');
    need(JSON.stringify(list(nodes)) === '["Nightfall"]','Rename did not leave one other book');
    await checkpoint('rename-out');
    nodes = await key('Enter');
    need(!nodes['input.codex.name'] && nodes['input.craft.book_name'].value === 'Beacon', 'Rename equipped another book');
    console.log('Review Enter opened Nightbird then kept Beacon after it left the results');
  } else await tap('btn.codex.close');
  nodes = await tap('btn.craft.cancel');
  if (!mobile) {
    need(nodes['btn.discard.confirm']?.enabled, 'No confirmation for the two unsaved renames');
    await tap('btn.discard.confirm');
    console.log('Review discarded only the unsaved renames');
  }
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
}
