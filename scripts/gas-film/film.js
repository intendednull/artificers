    await sleep(2400);
    await writeFile(join(out,'game.json'),JSON.stringify(await game()));
    for (const [i,label] of ['clear','fire','hex','pair','powder','brimstone'].entries()) {
      await ev('window.film='+i);
      await sleep(550);
      for (let n=0; n<(i===1||i===2?6:2); n++) {
        await picture(label+n);
        await sleep(115);
      }
    }
    await end(0);
