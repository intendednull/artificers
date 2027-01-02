//! Every control of Practice on a small phone is under the finger that goes for it.
use super::*;

#[test]
fn a_finger_in_practice_hits_what_it_goes_for_on_every_phone() {
    let mut faults = Vec::new();
    for (size, safe) in anvil_phones() {
        let at = format!("{size} cut {}", safe.left);
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.safe_area = safe;
        c.act(UiAction::Click(ids::STATION_HUB_PRACTICE.id()));
        c.tick(16);
        core::with(|slot| *slot = c);
        let mut app = phone(size, safe);
        for _ in 0..4 {
            app.update();
        }
        let bounds = core::with(|c| {
            assert_eq!(c.shell.snapshot().active_screen, ids::SCREEN_MATCH_HUD.id());
            c.bounds.clone()
        });
        // No turns, so nothing to pass.
        assert!(!bounds.contains_key(&ids::BTN_HUD_TOUCH_PASS.id()), "{at}");
        let controls: Vec<_> = (bounds.iter())
            .filter(|(id, _)| {
                let id = id.as_str();
                let practice = ["btn.sandbox.", "toggle.sandbox.", "select.sandbox."]
                    .iter()
                    .any(|p| id.starts_with(p));
                practice || id.starts_with("btn.")
            })
            .collect();
        for id in [
            ids::SELECT_SANDBOX_PAINT_MAT,
            ids::BTN_HUD_UTILITY,
            ids::BTN_HUD_PAUSE,
        ] {
            assert!(bounds.contains_key(&id.id()), "{at}: no {}", id.id());
        }
        for (i, (id, r)) in controls.iter().enumerate() {
            let whole = r.x as f32 >= safe.left
                && (r.x + r.w) as f32 <= size.x - safe.right
                && r.y >= 0
                && (r.y + r.h) as f32 <= size.y - safe.bottom;
            if !whole || r.h < 44 {
                faults.push(format!("{at}: {id} {r:?} is cut or too low"));
            }
            for (other, b) in &controls[i + 1..] {
                if overlap(**r, **b) {
                    faults.push(format!("{at}: {id} {r:?} overlaps {other} {b:?}"));
                }
            }
            // The corners, too: the button underneath covered only a part of the choice.
            let hits = app.world().resource::<HitList>();
            for (x, y) in [(0.5, 0.5), (0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
                let finger = Vec2::new(r.x as f32 + x * r.w as f32, r.y as f32 + y * r.h as f32);
                let hit = hits.at(finger).map(|(_, h)| h);
                if !matches!(hit, Some(Hit::Node(got)) if got == *id) {
                    faults.push(format!("{at}: {id} at {finger} hits {hit:?}"));
                }
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
