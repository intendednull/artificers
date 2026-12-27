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
