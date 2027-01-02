//! "+ Explode" beside the first spell of a new book, and the corners round its card.
use super::*;
use bevy::text::TextLayoutInfo;

#[test]
fn the_suggestion_of_a_new_book_is_whole_and_clear_of_its_neighbours() {
    let desktops = [(1024., 600.), (1280., 720.), (1920., 1080.)].map(|(w, h)| {
        (
            Vec2::new(w, h),
            SafeAreaInsets::default(),
            LayoutMode::Desktop,
        )
    });
    let phones = anvil_phones().map(|(size, safe)| (size, safe, LayoutMode::CompactTouch));
    let suggest = ids::BTN_CRAFT_SUGGEST.id();
    let mut faults = Vec::new();
    for (size, safe, layout) in phones.chain(desktops) {
        let at = format!("{size} cut {}", safe.left);
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = safe;
        c.shell.model.set_newcomer(true);
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        core::with(|slot| *slot = c);
        let mut app = phone(size, safe);
        for _ in 0..4 {
            app.update();
        }
        let (bounds, target) = core::with(|c| {
            let target = c.shell.snapshot().nodes[&suggest].target.clone();
            (c.bounds.clone(), target)
        });
        let r = bounds[&suggest];
        let compact = layout == LayoutMode::CompactTouch;
        // A mouse needs less, and a small desktop window scales everything down.
        let least = if compact { 44 } else { 32 };
        if r.h < least || r.w < least {
            faults.push(format!("{at}: too small, {r:?}"));
        }
        let card = target.and_then(|t| QaId::parse(&t)).unwrap();
        if !bounds.contains_key(&card) && !compact {
            faults.push(format!("{at}: its card is not in sight"));
        }
        for (id, b) in &bounds {
            let s = id.as_str();
            let control = [
                "btn.", "slot.", "tab.", "card.", "canvas.", "meter.", "input.",
            ]
            .iter()
            .any(|p| s.starts_with(p));
            if control && *id != suggest && overlap(r, *b) {
                faults.push(format!("{at}: {r:?} lies on {id} {b:?}"));
            }
            let beside = s == "btn.craft.rail_combos" || s.starts_with("slot.craft.rune.");
            if beside && ((b.x + b.w) as f32 > size.x - safe.right || b.w < 40) {
                faults.push(format!("{at}: {id} was pushed away, {b:?}"));
            }
        }
        // Whatever the library begins with, it is not under the rail.
        if compact
            && let Some(first) = (bounds.iter())
                .filter(|(id, _)| id.as_str().starts_with("card.craft.rune."))
                .map(|(_, b)| b.x)
                .min()
            && let Some(combos) = bounds.get(&ids::BTN_CRAFT_RAIL_COMBOS.id())
            && combos.x + combos.w > first
        {
            faults.push(format!(
                "{at}: {combos:?} reaches into the library at {first}"
            ));
        }
        let world = app.world_mut();
        let mut texts =
            world.query::<(&Text, &TextLayoutInfo, &ComputedNode, &UiGlobalTransform)>();
        let mut seen = 0;
        for (text, info, node, xf) in texts.iter(world) {
            if !matches!(text.0.as_str(), "+ Explode" | "3 pts") {
                continue;
            }
            seen += 1;
            let x = rect_of(node, xf).min.x;
            if x < r.x as f32 + 2. || x + info.size.x > (r.x + r.w) as f32 - 2. {
                faults.push(format!(
                    "{at}: {:?} at {x} + {} in {r:?}",
                    text.0, info.size.x
                ));
            }
        }
        if seen != 2 {
            faults.push(format!("{at}: {seen} of 2 lines"));
        }
        let spend = (world.query::<&Text>().iter(world))
            .any(|t| t.0 == "64 pts to spend" || t.0 == "To spend: 64 / 100");
        if !spend {
            faults.push(format!("{at}: does not say what is left"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
