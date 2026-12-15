//! Inner-loop measurement for World Canvas. Use the same build profile for both runs.
//! cargo run -p ui --example canvas_cost
use std::{hint::black_box, sync::Arc, time::Instant};
use ui::{CanvasOp, Catalog, UiAction, UiModel, docs::LevelDoc, ids};

fn start(w: u16, h: u16) -> UiModel {
    let cat = Arc::new(Catalog::stub());
    let stone = cat.mat("Stone").unwrap().0;
    let mut doc = LevelDoc::empty();
    doc.w = w;
    doc.h = h;
    let mut cells = vec![0; usize::from(w) * usize::from(h)];
    let top = h * 3 / 4;
    cells[usize::from(top) * usize::from(w)..].fill(stone);
    doc.cells = Arc::new(cells);
    doc.spawns = vec![(w / 4, top - 1), (w * 3 / 4, top - 1)];
    assert!(doc.validate_tables(&cat.tables).is_empty());
    let mut m = UiModel::new(cat, 11);
    m.update(UiAction::Click(ids::BTN_TITLE_WORLD_CANVAS.id()));
    m.update(UiAction::Click(ids::BTN_CANVAS_IMPORT.id()));
    m.update(UiAction::Type {
        id: ids::INPUT_IMPORT_CODE.id(),
        text: doc
            .to_level_data()
            .to_share_code()
            .expect("benchmark level"),
    });
    m.update(UiAction::Click(ids::BTN_IMPORT_CONFIRM.id()));
    assert_eq!(m.level_doc(), &doc);
    m
}

fn median_us(times: u32, mut update: impl FnMut(u32)) -> u128 {
    let mut sets = [0; 7];
    for (i, us) in sets.iter_mut().enumerate() {
        let start = Instant::now();
        for j in 0..times {
            update(i as u32 * times + j);
        }
        *us = start.elapsed().as_nanos() / u128::from(times) / 100;
    }
    sets.sort();
    sets[3]
}

fn main() {
    for (w, h) in [(512, 288), (1024, 576)] {
        let mut m = start(w, h);
        for _ in 0..5 {
            black_box(m.view());
        }
        let idle = median_us(64, |_| {
            black_box(m.view());
        });
        let paint = median_us(18, |i| {
            let x = 16 + (i as i32 % 32) * 13;
            let y = 26 + (i as i32 / 32) * 16;
            black_box(m.update(UiAction::Canvas {
                id: ids::CANVAS_CANVAS_LEVEL.id(),
                op: CanvasOp::Paint { x, y },
            }));
            black_box(m.view());
        });
        let physics = m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(physics.contains(&ui::UiEffect::LevelPhysics { running: true }));
        let held = median_us(64, |_| {
            black_box(m.view());
        });
        println!(
            "{w}x{h}: idle {:.1} us · paint + view {:.1} us · preview UI {:.1} us",
            idle as f64 / 10.,
            paint as f64 / 10.,
            held as f64 / 10.
        );
    }
}
