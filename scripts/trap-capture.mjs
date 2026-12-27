export const recipe = '#spell=1.ball.when_near.explosive.gas.element-Acid';
export async function spellLinks({ui, synced, runStep, sleep, checkpoint, checkLayout}) {
  await synced();
  const snap = async () => { await synced(); return ui('snapshot'); };
  if (!(await snap()).nodes['btn.combo.a']?.selected) throw Error('Missing comparison');
  await runStep({do:'click', id:'btn.combo.use'});
  await snap();
  await runStep({do:'click', id:'btn.craft.testbox_reset'});
  checkLayout(await snap());
  await runStep({do:'canvas',id:'canvas.craft.testbox',x:83,y:85});
  await snap();
  await checkpoint('aim');
  await ui('cmd',{manual_clock:false});
  for (let i=0; i<32; i++) {
    await sleep(i === 0 ? 650 : 60);
    await checkpoint(String(i).padStart(2,'0'));
  }
  await ui('cmd',{manual_clock:true});
}
