//! The two signs of a first visit, over the arch and over the anvil.
use super::*;
use bevy::text::TextLayoutInfo;
use ui::model::LabSign;

const SIGNS: [ids::FixedId; 2] = [ids::BTN_HUB_PRACTICE, ids::BTN_HUB_COMBOS];

/// Without a name the first page asks for one, and the signs wait behind that.
fn named() -> core::Core {
    use ui::shell::Storage;
    let mut c = core::Core::with_mode(Mode::Real);
    c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
    c
}

#[test]
fn the_signs_of_the_lab_stand_whole_and_clear_of_each_prompt() {
    let phones = [
        (568., 320., 0.),
        (640., 360., 59.),
        (667., 375., 44.),
        (844., 390., 59.),
        (932., 430., 0.),
    ]
    .map(|(w, h, side)| (Vec2::new(w, h), side, LayoutMode::CompactTouch));
    let desktops = [(1024., 600.), (1280., 720.), (1920., 1080.)]
        .map(|(w, h)| (Vec2::new(w, h), 0., LayoutMode::Desktop));
    let mut faults = Vec::new();
    for (size, side, layout) in phones.into_iter().chain(desktops) {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        let stations = crate::hub::STATIONS.map(|s| Some(s.id));
        for nearest in [None].into_iter().chain(stations) {
            for sign in [LabSign::Words, LabSign::Icon] {
                let at = format!("{size} cut {side}, {nearest:?}, {sign:?}");
                let mut c = named();
                c.manual_clock = true;
                c.layout_override = Some(layout);
                c.safe_area = safe;
                c.hub.active = true;
                c.hub.lab_loaded = true;
                c.hub.nearest = nearest;
                c.shell.model.set_lab_signs([sign; 2]);
                core::with(|slot| *slot = c);
                let mut app = phone(size, safe);
                for _ in 0..4 {
                    app.update();
                }
                let (bounds, prompt) = core::with(|c| (c.bounds.clone(), c.station_prompt));
                assert_eq!(prompt.is_some(), nearest.is_some(), "{at}");
                let [a, b] = SIGNS.map(|id| bounds[&id.id()]);
                if overlap(a, b) {
                    faults.push(format!("{at}: both signs in one place"));
                }
                let least = if layout == LayoutMode::CompactTouch {
                    44
                } else {
                    24
                };
                for r in [a, b] {
                    if r.w < least || r.h < least {
                        faults.push(format!("{at}: too small to press, {r:?}"));
                    }
                    if r.x < side as i32 || (r.x + r.w) as f32 > size.x - side || r.y < 0 {
                        faults.push(format!("{at}: leaves the screen, {r:?}"));
                    }
                    if let Some((_, p)) = prompt
                        && overlap(r, p)
                    {
                        faults.push(format!("{at}: {r:?} covers the prompt {p:?}"));
                    }
                }
                let world = app.world_mut();
                let mut texts =
                    world.query::<(&Text, &TextLayoutInfo, &ComputedNode, &UiGlobalTransform)>();
                let mut words = 0;
                for (text, info, node, xf) in texts.iter(world) {
                    let Some(i) = ["Practice", "Try combos"].iter().position(|t| *t == text.0)
                    else {
                        continue;
                    };
                    words += 1;
                    let sign = [a, b][i];
                    let start = rect_of(node, xf).min.x;
                    if start < sign.x as f32 + 30.
                        || start + info.size.x > (sign.x + sign.w) as f32 - 3.
                    {
                        faults.push(format!(
                            "{at}: {:?} at {start} + {} in {sign:?}",
                            text.0, info.size.x
                        ));
                    }
                }
                assert_eq!(words, if sign == LabSign::Words { 2 } else { 0 }, "{at}");
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// A press on a sign is a press on that sign, not on the station beneath it.
#[test]
fn a_tap_on_a_sign_goes_where_it_says() {
    let size = Vec2::new(568., 320.);
    for id in SIGNS {
        let mut c = named();
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.shell.model.set_lab_signs([LabSign::Words; 2]);
        core::with(|slot| *slot = c);
        let mut app = phone(size, default());
        for _ in 0..4 {
            app.update();
        }
        let r = core::with(|c| c.bounds[&id.id()]);
        let middle = Vec2::new((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        let hits = app.world().resource::<HitList>();
        assert_eq!(hits.at(middle).map(|(_, h)| h), Some(&Hit::Node(id.id())));
    }
}
