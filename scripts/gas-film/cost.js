    await until('window.__artificers_game.state().driver==="human" && window.__artificers_game.state().phase==="Action"','human turn',90000); await sleep(2000);
    await send('Emulation.setCPUThrottlingRate', {rate:6});
    const samples=[];
    for(const gas of [3,1,2,3]) {
      await ev('window.film='+gas);
      await sleep(1200);
      await ev('window.__rec.frames=[]');
      await sleep(4600);
      const frames=await ev('window.__rec.frames');
      const s=await game();
      samples.push({gas,frames,tick:s.tick,turn:s.turn,phase:s.phase,driver:s.driver});
      console.log(out,gas,s.tick,s.phase,frames.length);
    }
    await writeFile(join(out,'cost.json'),JSON.stringify(samples));
    await picture("last");
    await end(0);
