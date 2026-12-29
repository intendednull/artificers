    // Repeatable presentation fixture around every participant, without affecting play.
    let film = js_sys::Reflect::get(&js_sys::global(), &"film".into()).unwrap().as_f64().unwrap_or(0.) as u32;
    let mut sample;
    let snap = if let WorldSource::Match(m) = &*source && film > 0 {
        let n = usize::from(GAS_W) * usize::from(GAS_H);
        sample = sim::GasSnapshot {
            w: GAS_W, h: GAS_H, tick: film,
            vx: vec![0; n], vy: vec![0; n], neutral: vec![0; n], mist: vec![],
            flavor: vec![0; n], miasma: vec![0; n], brine: vec![0; n], ether: vec![0; n],
            steam: vec![0; n], flame: vec![0; n], gust: vec![0; n],
        };
        for a in &m.artificers {
            for i in 0..n {
                let x = (i % GAS_W as usize) as f32 + 0.5 - a.pos.x as f32 * GAS_W as f32 / w as f32;
                let y = (i / GAS_W as usize) as f32 + 0.5 - (a.pos.y as f32 - 5.) * GAS_H as f32 / h as f32;
                let d = ((30. - x*x - y*y) * 90.).clamp(0., 1900.) as u16;
                if d == 0 { continue; }
                let name = match film {
                    1 => {sample.flame[i] = d; "Fire"}
                    2 => {sample.brine[i] = d; "HexOoze"}
                    _ => {sample.miasma[i] = d; if (film == 3 && i % (GAS_W as usize) < GAS_W as usize / 2) || film == 4 {"Gunpowder"} else {"Brimstone"}}
                };
                sample.flavor[i] = data.tables.materials.iter().position(|v| v.name == name).unwrap() as u8;
            }
        }
        Some(&sample)
    } else {snap};
