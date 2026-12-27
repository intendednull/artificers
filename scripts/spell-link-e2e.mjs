// Single-spell links in the real client, using only the walker's
// temporary browser profile, mock clipboard and local static server.
import { assertNoWelcome } from './welcome-e2e.mjs';
// Opening a legacy recipe should retain its material and the pillar shape.
// Shares from that point forward contain only editable workshop ingredients.
export const recipe = '#spell=1.lobbed_bomb.on_impact.earth_pillar-Crystal';
const canonical = '#spell=1.ball.explosive.on_impact.ball.create_terrain-Crystal~1818181818181818';

export async function spellLinks({send, evaluate, ui, synced, runStep, checkLayout, sleep, pageUrl, checkpoint, safeArea, mobile}) {
  const page = new URL(pageUrl);
  if (page.hostname !== '127.0.0.1') throw Error('Spell checks require the local walker');
  const assert = (ok, message) => { if (!ok) throw Error(message); };
  const state = async () => {
    await synced();
    const snapshot = await ui('snapshot');
    checkLayout(snapshot);
    return snapshot;
  };
  const tap = async id => {
    await runStep({do:'click', id});
    return (await state()).nodes;
  };
  const waitFor = async (what, condition) => {
    for (let i=0; i<100; i++) {
      if (await condition()) return;
      await sleep(80);
    }
    throw Error('Did not see ' + what);
  };
  const afterNavigation = async () => {
    const start = Date.now();
    while (!await evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading") && !window.__previousSpellPage').catch(() => false)) {
      if (Date.now() - start > 60000) throw Error('Could not load a new document');
      await sleep(150);
    }
    await assertNoWelcome({send,evaluate,mobile});
    await ui('cmd',{manual_clock:true});
    if (safeArea) await ui('cmd',{safe_area:safeArea});
    return state();
  };
  let sampleNumber=0;
  const fresh = async fragment => {
    const url = new URL(page);
    url.searchParams.set('sample',String(++sampleNumber));
    url.hash = fragment;
    await evaluate('window.__previousSpellPage = true');
    await send('Page.navigate',{url:url.href});
    return afterNavigation();
  };
  const pasted = async fragment => {
    await evaluate('location.hash = ' + JSON.stringify(fragment));
    await waitFor('fragment consumption',()=>evaluate('location.hash === ""'));
    return state();
  };
  const book = async () => {
    const snapshot = await state();
    return JSON.stringify(Object.entries(snapshot.nodes).filter(([key])=>key.startsWith('slot.craft.rune.'))
      .map(([key,n])=>[key,n.label,n.value]));
  };
  const copy = async () => {
    // Never request clipboard access, including in a failure path.
    await evaluate('Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText:async s=>{window.__copiedSpell=s;}}});window.__copiedSpell=null');
    await tap('btn.craft.export');
    await checkpoint?.('export');
    await tap('btn.share.spell');
    const value = await evaluate('window.__copiedSpell');
    await tap('btn.share.close');
    return value;
  };
  // The walker's first visit used this exact link while the name prompt was up.
  await waitFor('deferred spell after naming', async () => (await state()).nodes['btn.combo.a']?.selected);
  assert(await evaluate('!location.hash'), 'First-visit spell link was not consumed');
  await tap('btn.combo.back');
  // Baseline the shortcut that would be replaced. Probe a fragment
  // arriving over an open draft before testing the boot route.
  await tap('station.hub.crafting');
  await tap('btn.craft.add_book');
  await tap('tab.craft.spell.6');
  const before = await book();
  let snap = await pasted(recipe);
  assert(!snap.nodes['btn.combo.use'] && await book() === before,'A link interrupted editing');
  await tap('btn.craft.save_back');
  // The added book is stored half a second later. Then the page may go.
  await sleep(1500);
  snap = await fresh(recipe);
  assert(snap.nodes['btn.combo.a']?.selected && snap.nodes['btn.combo.mine']?.label === 'Next book','Boot comparison');
  assert(await evaluate('!location.hash && new URL(location.href).searchParams.has("sample")'),'Query not preserved');
  await checkpoint?.('preview');
  await evaluate('Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText:async s=>{window.__copiedSpell=s;}}})');
  await tap('btn.share.spell');
  assert(await evaluate('window.__copiedSpell') === page.origin+'/'+canonical,'Link A copied the wrong row');
  await tap('btn.combo.b');
  await tap('btn.share.spell');
  const localLink=await evaluate('window.__copiedSpell');
  assert(localLink.startsWith(page.origin+'/#spell=1.') && localLink!==page.origin+'/'+canonical,'Link B did not switch to the local spell');
  await tap('btn.combo.back');
  assert((await state()).active_screen === 'screen.title','Back did not return to Title');
  await tap('station.hub.crafting');
  await tap('tab.craft.book.5');
  await tap('tab.craft.spell.6');
  assert(await book() === before,'Back replaced a recipe');
  await tap('btn.craft.save_back');
  // The public examples exercise a delayed carrier, a painted wire and a
  // repeated Ring level. Opening or copying them must preserve the draft.
  for (const [code,cost] of [
    ['ball.sticky.duration_up.short_fuse.gas.element-Acid',17],
    ['brush-Ice.when_near.gas.element-Electricity',15],
    ['line.black_hole.on_expire.ball.split_ring.split_ring.explosive',23],
  ]) {
    const link='#spell=1.'+code;
    const example=await pasted(link);
    const row=example.nodes['btn.combo.a'];
    assert(row?.selected && row.value?.startsWith(cost+' pts'), 'Incorrect preview for '+code);
    await tap('btn.share.spell');
    assert(await evaluate('window.__copiedSpell')===page.origin+'/'+link,'Lost a level or binding for '+code);
    await tap('btn.combo.back');
  }
  // A legal book can now include single spells longer than 256 characters.
  const longRecipe = '#spell=1.ball.dig' + '.range_up'.repeat(30);
  snap = await pasted(longRecipe);
  assert(snap.nodes['btn.combo.a']?.selected, 'Long emitter spell was truncated or discarded');
  await tap('btn.share.spell');
  assert(await evaluate('window.__copiedSpell') === page.origin + '/' + longRecipe, 'Long spell changed during import');
  await tap('btn.combo.back');
  // A custom label is presentation metadata. Share and undo it atomically
  // with the destination recipe. Test the full reload separately below.
  const label = 'Verdigris';
  const named = '#spell=2.'+Buffer.from(label,'utf8').toString('hex')+'.ball.on_impact.gas.element-Acid';
  snap = await pasted(named);
  assert(snap.nodes['btn.combo.a']?.selected, 'The named link did not open');
  const namedDraft = await tap('btn.combo.use');
  assert(namedDraft['input.craft.spell_name']?.value===label, 'The shared title was not equipped');
  assert(await copy()===page.origin+'/'+named, 'Named spell copy changed the title or ingredients');
  await checkpoint?.('named-link');
  const undo = await tap('btn.craft.clear_spell');
  assert(!undo['input.craft.spell_name']?.value && await book()===before, 'Undo kept the shared title');
  await runStep({do:'key',key:'Escape'});
  if ((await state()).nodes['btn.discard.confirm']) await tap('btn.discard.confirm');
  assert((await state()).active_screen==='screen.title','Could not discard the named spell');

  for (const bad of ['#spell=2.e280ae.ball','#spell=2.ff.ball','#spell=2.'+'61'.repeat(21)+'.ball','#spell=1.lobbed_bomb.unknown','#spell=1.earth_pillar-Air','#spell=1.'+'x'.repeat(4097)]) {
    snap=await pasted(bad);
    assert(snap.active_screen==='screen.title' && !snap.open_modals.length,'Invalid spell activated');
  }
  const again = await pasted(recipe);
  const title = 'readout.combo.rule';
  assert(again.nodes[title]?.label === 'New book · Spell 7', 'Lost the previous local selection');
  assert(!again.nodes['toast.profile.notice']?.label.includes('Cannot open'), 'Old link error still shown');
  for (const n of ['New book (2)','Ignis','Volta','Vial','Geoclast','Zephyr','New book']) {
    const next = await tap('btn.combo.mine');
    assert(next[title]?.label === n + ' · Spell 7', 'Book change moved the shortcut');
  }
  assert((await tap('btn.combo.next'))[title]?.label === 'New book · Spell 1','Slot 7 did not wrap to 1');
  const dest=await tap('btn.combo.prev');
  assert(dest['readout.combo.rule']?.label==='New book · Spell 7','Wrong destination');
  await tap('btn.combo.b');
  await checkpoint?.('destination');
  await tap('btn.combo.use');
  const changed = await book();
  assert(changed!==before && changed.includes('Create Terrain'),'Link did not enter the draft');
  assert(await copy()===page.origin+'/'+canonical,'Link is not the canonical single recipe on this origin');
  await tap('btn.craft.clear_spell');
  assert(await book()===before,'Undo did not restore the original shortcut');
  await runStep({do:'key',key:'Escape'});
  const confirm=await state();
  if (confirm.nodes['btn.discard.confirm']) await tap('btn.discard.confirm');
  assert((await state()).active_screen==='screen.title','Could not discard the trial');
  // Verify a pasted URL and explicit save independently of the boot path.
  await tap('station.hub.crafting');
  await tap('tab.craft.book.5');
  await tap('tab.craft.spell.6');
  await tap('btn.craft.import');
  await runStep({do:'type',id:'input.import.code',text:page.origin+'/'+canonical});
  await tap('btn.import.confirm');
  await tap('btn.combo.use');
  assert(await book()===changed,'Paste changed the shared recipe');
  await checkpoint?.('draft');
  await tap('btn.craft.save_back');
  await sleep(500);
  await evaluate('window.__previousSpellPage = true');
  await send('Page.reload',{ignoreCache:true});
  await afterNavigation();
  assert((await state()).active_screen==='screen.title','Reload reopened a consumed link');
  await tap('station.hub.crafting');
  await tap('tab.craft.book.5');
  await tap('tab.craft.spell.6');
  assert(await copy()===page.origin+'/'+canonical,'Saved order or material changed on reload');
  await tap('btn.craft.save_back');

  // Open the public examples. Previewing or discarding a comparison
  // must leave the player's previously saved codex alone.
  for (const [code, points, wait] of [
    ['ball.on_impact.liquid-Acid', '12 pts', 'Every 5th turn · 20s live'],
    ['ball.on_impact.liquid-Acid.cooldown_up', '16 pts', 'Every 4th turn · 15s live'],
    ['ball.warp.on_impact.gas.carry', '19 pts', 'Every 7th turn · 31.5s live'],
  ]) {
    const link='#spell=1.'+code;
    const comparison=await pasted(link);
    assert(comparison.nodes['btn.combo.a']?.selected,'Missing preview for '+code);
    const draft=await tap('btn.combo.use');
    assert(draft['meter.craft.spell_budget']?.value===points,'Linked spell price differs from the workshop');
    assert(draft['readout.craft.spell_stats']?.value===wait,'Linked spell wait differs from the workshop');
    if (code.includes('.warp.')) {
      assert(draft['slot.craft.rune.1']?.label==='Warp' &&
        draft['slot.craft.rune.4']?.label==='Carry · Lift','Linked movement bound to the wrong emitter');
      await checkpoint?.('warp-lift');
    }
    assert(await copy()===page.origin+'/'+link,'Modified the shared recipe '+code);
    await runStep({do:'key',key:'Escape'});
    if ((await state()).nodes['btn.discard.confirm']) await tap('btn.discard.confirm');
    assert((await state()).active_screen==='screen.title','Could not discard the draft for '+code);
  }
  await tap('station.hub.crafting');
  await tap('tab.craft.book.5');
  await tap('tab.craft.spell.6');
  assert(await copy()===page.origin+'/'+canonical,'Discarding an example changed the saved spell');
  await tap('btn.craft.save_back');
  // Change the query to force a new document, not just a fragment change.
  const loaded=await fresh(named);
  assert(loaded.nodes['btn.combo.a']?.selected,'Fresh load did not reopen a named spell');
  const equipped=await tap('btn.combo.use');
  assert(equipped['input.craft.spell_name']?.value===label,'Page load dropped a spell title');
  assert(await copy()===page.origin+'/'+named,'Named link changed during navigation');
}
