export const recipe = '';
export async function spellLinks({ui, synced, runStep, sleep, checkpoint, checkLayout}) {
  await ui('cmd',{manual_clock:false});
  await synced();
  const snap = async () => { await synced(); return ui('snapshot'); };
  for (const id of ['station.hub.simulator','btn.title.sandbox']) {
    await runStep({do:'click',id});
    await synced();
  }
  await sleep(1000);
  const first = await snap();
  checkLayout(first);
  await checkpoint('still');
  const id = 'toggle.sandbox.walk_dummies';
  if (!first.nodes['btn.sandbox.spawn_dummy']) throw Error('Did not enter Practice');
  if (!first.nodes[id]) return;
  if (first.nodes[id].selected) throw Error('Expected walking off');
  console.log('walk bounds',JSON.stringify(first.nodes[id].bounds));
  await runStep({do:'click',id});
  await sleep(380);
  const next = await snap();
  checkLayout(next);
  await checkpoint('walking');
  if (!next.nodes[id].selected) throw Error('Could not start walking');
  await sleep(400);
  await checkpoint('later');
  await runStep({do:'click',id:'btn.sandbox.reset'});
  if ((await snap()).nodes[id].selected) throw Error('Reset left walking on');
}
