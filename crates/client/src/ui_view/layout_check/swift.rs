//! "Gust Wave · Push · still your turn" is over the dock for as long as it is true, and no longer.
use super::*;
use sim::TurnPhase;
use ui::HudFacts;

fn says_it(app: &mut App) -> bool {
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    let mut texts = world.query::<(&Text, &InheritedVisibility)>();
    (texts.iter(world)).any(|(t, seen)| seen.get() && t.0.contains("still your turn"))
}

/// The player's first turn with Gust Wave in hand.
fn in_hand(layout: LayoutMode) -> App {
    let size = match layout {
        LayoutMode::CompactTouch => Vec2::new(800., 360.),
        _ => Vec2::new(1280., 720.),
    };
    let mut c = core::Core::with_mode(Mode::Real);
    c.manual_clock = true;
    crate::play::tests::quick_duel(&mut c, 0);
    c.layout_override = Some(layout);
    core::with(|slot| *slot = c);
    let mut app = phone(size, default());
    for _ in 0..600 {
        let ready = core::with(|c| {
            c.tick(16);
            let model = &c.shell.model;
            model.my_turn() && model.hud_facts().phase == Some(TurnPhase::Action)
        });
        if ready {
            break;
        }
    }
    app.update();
    core::with(|c| c.act(UiAction::Click(ids::BTN_HUD_UTILITY.id())));
    assert!(says_it(&mut app), "{layout:?}: with Gust Wave in hand");
    app
}

fn facts() -> HudFacts {
    core::with(|c| c.shell.model.hud_facts().clone())
}

fn phase() -> Option<TurnPhase> {
    facts().phase
}

#[test]
fn the_line_of_a_swift_spell_goes_with_the_turn() {
    for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
        // What the game reports after a cast, a pass or a clock that ran out, after a knockout, and when
        // the turn is the rival's.
        type Ending = (&'static str, fn(&mut HudFacts));
        let endings: [Ending; 4] = [
            ("cast", |f| f.phase = Some(TurnPhase::Retreat)),
            ("resolving", |f| f.phase = Some(TurnPhase::TurnResolve)),
            ("knocked out", |f| {
                for w in f.artificers.iter_mut().filter(|w| w.is_active) {
                    w.hp = 0;
                }
            }),
            ("handed over", |f| {
                let rival = f.artificers.iter().find(|w| !w.is_local).unwrap();
                let (seat, id) = (rival.seat, rival.id);
                f.active_seat = seat;
                f.active_artificer = Some(id);
                for w in &mut f.artificers {
                    w.is_active = w.id == id;
                }
            }),
        ];
        let mut app = in_hand(layout);
        let turn = facts();
        for (what, end) in endings {
            let mut ended = turn.clone();
            end(&mut ended);
            core::with(|c| c.act(UiAction::HudFacts(Box::new(ended))));
            assert!(!says_it(&mut app), "{layout:?}: {what}");
            core::with(|c| c.act(UiAction::HudFacts(Box::new(turn.clone()))));
            assert!(
                says_it(&mut app),
                "{layout:?}: the turn is back after {what}"
            );
        }
    }
}

/// The same with the real game: a pass on a phone, and a clock that runs out on both.
#[test]
fn the_line_goes_after_a_real_pass_and_when_time_is_up() {
    for (layout, passes) in [
        (LayoutMode::CompactTouch, true),
        (LayoutMode::CompactTouch, false),
        (LayoutMode::Desktop, false),
    ] {
        let mut app = in_hand(layout);
        if passes {
            for _ in 0..2 {
                core::with(|c| c.act(UiAction::Click(ids::BTN_HUD_TOUCH_PASS.id())));
            }
        }
        let mut ticks = 0;
        while phase() == Some(TurnPhase::Action) {
            core::with(|c| c.tick(16));
            ticks += 1;
            assert!(ticks < 4_000, "the turn never ended");
        }
        assert_eq!(passes, ticks < 30);
        assert!(!says_it(&mut app), "{layout:?}, passes {passes}");
    }
}

/// Practice has no turns. And Gust Wave can still be in hand from the turn before, cooling down.
#[test]
fn the_line_promises_no_turn_where_there_is_none() {
    let whole = |app: &mut App| {
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut texts = world.query::<(&Text, &InheritedVisibility)>();
        (texts.iter(world)).any(|(t, seen)| seen.get() && t.0 == "Gust Wave · Push")
    };
    for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
        let mut app = in_hand(layout);
        let ready = facts();
        let mut later = ready.clone();
        later.turn += 2;
        later.swift_cooldown = 1;
        core::with(|c| c.act(UiAction::HudFacts(Box::new(later))));
        assert!(
            !says_it(&mut app) && whole(&mut app),
            "{layout:?}: cooling down"
        );
        // Just used, with the whole turn still ahead.
        let mut used = ready.clone();
        used.swift_cooldown = 2;
        used.swift_used = true;
        core::with(|c| c.act(UiAction::HudFacts(Box::new(used))));
        assert!(says_it(&mut app), "{layout:?}: just used");

        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.act(UiAction::Click(ids::STATION_HUB_PRACTICE.id()));
        c.tick(16);
        core::with(|slot| *slot = c);
        let mut app = phone(Vec2::new(1000., 480.), default());
        app.update();
        core::with(|c| c.act(UiAction::Click(ids::BTN_HUD_UTILITY.id())));
        assert!(
            !says_it(&mut app) && whole(&mut app),
            "{layout:?}: Practice"
        );
    }
}
