// Paint separate, labelled strokes in Practice. Hold Shift until the drag ends.
export async function materials({click, select, node, game, actions, point, shot, until}) {
  await click('station.hub.simulator');
  await click('btn.title.sandbox');
  await until('sandbox',async()=> (await game()).sandbox);
  for (const [material,x] of [['Sand',.35],['Lava',.48],['ToxicGas',.61]]) {
    await select('select.sandbox.paint_mat',material);
    const b=(await node('canvas.hud.world')).bounds;
    const count=(await game()).paint_ops;
    await actions('key',[{type:'keyDown',value:'\uE008'}]);
    try {
      await point({x:b.x+b.w*x,y:b.y+b.h*.38,w:0,h:0},70,25);
    } finally {
      await actions('key',[{type:'keyUp',value:'\uE008'}]);
    }
    await until(material+' paint',async()=> (await game()).paint_ops>count);
    await shot(material);
  }
}
