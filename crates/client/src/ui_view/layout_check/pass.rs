//! "Tap again" on the Pass button of a phone, and the border that runs out with it.
use super::*;
use bevy::text::TextLayoutInfo;

#[test]
fn tap_again_fits_its_button_and_its_border_runs_out() {
    for (w, h, side) in [
        (568., 320., 0.),
        (568., 320., 44.),
        (640., 360., 59.),
        (844., 390., 59.),
    ] {
        let size = Vec2::new(w, h);
        let at = format!("{size} cut {side}");
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        crate::play::tests::quick_duel(&mut c, 0);
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.safe_area = safe;
        core::with(|slot| *slot = c);
        let mut app = phone(size, safe);
        let pass = ids::BTN_HUD_TOUCH_PASS.id();
        for _ in 0..600 {
            let ready = core::with(|c| {
                c.tick(16);
                c.shell
                    .snapshot()
                    .nodes
                    .get(&pass)
                    .is_some_and(|n| n.enabled)
            });
            if ready {
                break;
            }
        }
        core::with(|c| c.act(UiAction::Click(pass.clone())));
        // The lengths of the top, right, bottom and left side in pixels, as drawn.
        let sides = |app: &mut App| -> Vec<f32> {
            for _ in 0..3 {
                app.update();
            }
            let world = app.world_mut();
            let mut sides = world.query::<(&view::PassEdge, &ComputedNode)>();
            let mut all: Vec<_> = (sides.iter(world))
                .map(|(side, node)| (side.0, node.size.x.max(node.size.y)))
                .collect();
            all.sort_by_key(|(side, _)| *side);
            all.into_iter().map(|(_, length)| length).collect()
        };
        let whole = sides(&mut app);
        assert!(
            whole.len() == 4 && whole.iter().all(|l| *l > 35.),
            "{at}: {whole:?}"
        );
        let button = core::with(|c| c.bounds[&pass]);
        let world = app.world_mut();
        let mut texts =
            world.query::<(&Text, &TextLayoutInfo, &ComputedNode, &UiGlobalTransform)>();
        let (info, x) = texts
            .iter(world)
            .find(|(t, ..)| t.0 == "Tap again")
            .map(|(_, info, node, xf)| (info.size, rect_of(node, xf).min.x))
            .unwrap_or_else(|| panic!("{at}: no words"));
        let free = (
            x - button.x as f32,
            (button.x + button.w) as f32 - x - info.x,
        );
        assert!(
            free.0 >= 3. && free.1 >= 3. && info.y < 20.,
            "{at}: {free:?}, {info}"
        );
        core::with(|c| c.tick(900));
        let half = sides(&mut app);
        // Half the time: the way round is gone to the corner opposite its start.
        assert!(half[0] < 4. && half[1] < 4., "{at}: {half:?}");
        assert!(half[2] > 35. && half[3] > 35., "{at}: {half:?}");
        core::with(|c| c.tick(950));
        assert!(sides(&mut app).is_empty(), "{at}");
        core::with(|c| c.shell.rooms.leave());
    }
}
