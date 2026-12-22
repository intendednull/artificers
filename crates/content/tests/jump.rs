//! A jump that always works: the first press on the ground jumps and burns nothing, a second one
//! in the air hovers, and an empty tank never leaves an Artificer without a way up.
use std::sync::{Arc, OnceLock};

use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::{
    ArtificerId, ArtificerView, Level, MatId, MatchInit, MatchMode, Phase, Sim, SimEvent, Tables,
    TickInput, TurnPhase, WindPreset,
};

const W: usize = 512;
const H: usize = 288;
/// Row of the floor's top cell. Feet stand one above it.
const FLOOR: usize = 240;
const ME: ArtificerId = ArtificerId(0);

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

fn mat(name: &str) -> MatId {
    let t = tables();
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

struct Lab {
    sim: Sim,
    ev: Vec<SimEvent>,
}

impl Lab {
    /// A stone floor with `paint` over it. Player 1 starts at `x`, on the ground.
    fn new(
        mode: MatchMode,
        x: u16,
        paint: impl Fn(&mut dyn FnMut(usize, usize, usize, usize, &str)),
    ) -> Lab {
        let t = tables();
        let mut init = MatchInit::duel(77, &t);
        init.level = Level::flat(W as u16, H as u16);
        init.level.cells.fill(MatId::AIR);
        let cells = &mut init.level.cells;
        let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, name: &str| {
            for y in y0..=y1 {
                cells[y * W + x0..=y * W + x1].fill(mat(name));
            }
        };
        fill(0, FLOOR, W - 1, H - 1, "Bedrock");
        paint(&mut fill);
        let feet = (0..=FLOOR)
            .rev()
            .find(|&y| (y - 13..=y).all(|r| cells[r * W + usize::from(x)] != mat("Bedrock")));
        init.level.spawns = vec![(x, feet.unwrap() as u16), (500, FLOOR as u16 - 1)];
        init.config.mode = mode;
        init.config.wind = WindPreset::Calm;
        // The seed also draws who goes first.
        let sim = (0..64).find_map(|seed| {
            init.seed = seed;
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            sim.tick(TickInput::default(), &mut Vec::new());
            (mode == MatchMode::Live || sim.turn().active_artificer == Some(ME)).then_some(sim)
        });
        let mut lab = Lab {
            sim: sim.expect("a seed where player 1 starts"),
            ev: Vec::new(),
        };
        if mode != MatchMode::Live {
            while lab.sim.turn().phase != TurnPhase::Action {
                lab.step(0);
            }
        }
        lab.go(5, 0);
        assert!(lab.me().grounded);
        lab
    }

    fn duel(paint: impl Fn(&mut dyn FnMut(usize, usize, usize, usize, &str))) -> Lab {
        Lab::new(MatchMode::Duel, 120, paint)
    }

    fn open() -> Lab {
        Lab::duel(|_| {})
    }

    fn step(&mut self, buttons: u8) -> ArtificerView {
        let input = TickInput {
            buttons,
            ..TickInput::default()
        };
        if self.sim.is_live() {
            self.sim
                .tick_multi(&[input, TickInput::default()], &mut self.ev);
        } else {
            self.sim.tick(input, &mut self.ev);
        }
        self.sim.check_actors().expect("bounds");
        self.me()
    }

    fn go(&mut self, ticks: usize, buttons: u8) {
        for _ in 0..ticks {
            self.step(buttons);
        }
    }

    fn me(&self) -> ArtificerView {
        self.sim.artificers()[0]
    }

    /// Steps until the feet are down again. Returns the most it rose and the ticks it took.
    fn land(&mut self, buttons: u8) -> (i32, usize) {
        let from = self.me().pos.y;
        let mut top = from;
        for t in 1..400 {
            let w = self.step(buttons);
            top = top.min(w.pos.y);
            if w.grounded {
                return (from - top, t);
            }
        }
        panic!("never landed: {:?}", self.me());
    }

    /// Hovers the tank dry and lands, without the hard landing.
    fn empty(&mut self) {
        while self.me().hover > 0 {
            self.go(6, HOVER);
            self.go(4, 0);
        }
        if !self.me().grounded {
            self.land(0);
        }
        self.go(8, 0);
        assert_eq!((self.me().hover, self.me().grounded), (0, true));
    }
}

/// A tap: `n` ticks down, then up until it lands. Returns the rise.
fn tap(lab: &mut Lab, n: usize) -> i32 {
    let from = lab.me().pos.y;
    let mut top = from;
    for _ in 0..n {
        top = top.min(lab.step(HOVER).pos.y);
    }
    let here = lab.me().pos.y;
    let (more, _) = lab.land(0);
    from - top.min(here - more)
}

#[test]
fn an_empty_tank_still_jumps_as_high_as_a_full_one() {
    let mut lab = Lab::open();
    let full = tap(&mut lab, 5);
    lab.empty();
    let hp = lab.me().hp;
    for _ in 0..3 {
        // Within the fraction of a pixel a landing leaves.
        assert!((tap(&mut lab, 5) - full).abs() <= 1);
        lab.go(3, 0);
    }
    assert!((33..=36).contains(&full), "rose {full} px");
    assert_eq!((lab.me().hover, lab.me().hp), (0, hp));
}

#[test]
fn a_short_press_burns_no_fuel_and_a_held_one_flies() {
    for (ticks, most) in [(1, 0), (5, 0), (10, 0), (15, 0), (20, 6)] {
        let mut lab = Lab::open();
        tap(&mut lab, ticks);
        let used = 100 - lab.me().hover;
        println!("FUEL a {ticks}-tick press uses {used} of 100");
        assert!(used <= most, "a {ticks}-tick press used {used}");
    }
    // Held, it is never lower than hover alone was: 9, 27, 45, 99 and 206 px.
    let mut lab = Lab::open();
    let from = lab.me().pos.y;
    let mut last = from;
    for t in 1..=119 {
        let y = lab.step(HOVER).pos.y;
        assert!(y <= last, "a held press never sinks (tick {t})");
        last = y;
        for (at, old) in [(10, 9), (20, 27), (30, 45), (60, 99), (119, 206)] {
            assert!(t != at || from - y >= old, "{} px at tick {t}", from - y);
        }
    }
}

#[test]
fn a_second_press_hovers_at_once_and_does_not_slow_the_jump() {
    let mut once = Lab::open();
    let mut twice = Lab::open();
    once.go(3, HOVER);
    twice.go(3, HOVER);
    once.step(0);
    twice.step(0);
    for _ in 0..30 {
        let (a, b) = (once.step(0), twice.step(HOVER));
        assert!(b.hovering && b.pos.y <= a.pos.y, "{a:?} {b:?}");
    }
    assert!(twice.me().hover < 100 && once.me().hover == 100);
}

#[test]
fn holding_through_a_landing_does_not_jump_again() {
    let mut lab = Lab::open();
    lab.empty();
    lab.land(HOVER);
    for _ in 0..60 {
        let w = lab.step(HOVER);
        assert!(w.grounded, "{w:?}");
    }
    lab.step(0);
    assert!(!lab.step(HOVER).grounded, "a new press jumps");
}

#[test]
fn a_press_just_past_a_ledge_or_just_before_landing_still_jumps() {
    let ledge = || {
        let mut lab = Lab::duel(|fill| fill(60, FLOOR - 60, 132, FLOOR - 1, "Bedrock"));
        assert_eq!(lab.me().pos.y, FLOOR as i32 - 60 - 7);
        lab.empty();
        while lab.me().grounded {
            lab.step(RIGHT);
        }
        lab
    };
    for (late, jumps) in [(0, true), (4, true), (12, false)] {
        let mut lab = ledge();
        lab.go(late, RIGHT);
        let y = lab.me().pos.y;
        lab.go(8, HOVER | RIGHT);
        assert_eq!(lab.me().pos.y < y, jumps, "{late} ticks past the ledge");
    }
    // Falling onto the floor with an empty tank: a press this many ticks early.
    let falls = {
        let mut lab = Lab::open();
        lab.empty();
        lab.step(HOVER);
        lab.land(0).1
    };
    for (early, jumps) in [(2, true), (5, true), (14, false)] {
        let mut lab = Lab::open();
        lab.empty();
        lab.step(HOVER);
        lab.go(falls - early, 0);
        assert!(!lab.me().grounded);
        lab.go(2, HOVER);
        lab.go(early - 2, 0);
        let mut top = lab.me().pos.y;
        for _ in 0..14 {
            top = top.min(lab.step(0).pos.y);
        }
        assert_eq!(top < FLOOR as i32 - 30, jumps, "{early} ticks early: {top}");
    }
}

#[test]
fn the_rise_of_a_jump_is_not_part_of_the_fall() {
    // 68 px down: safe to walk off, and as safe to jump off.
    let hurt = |jump: bool, depth: usize| {
        let mut lab = Lab::duel(|fill| fill(60, FLOOR - depth, 132, FLOOR - 1, "Bedrock"));
        lab.empty();
        while lab.me().pos.x < 128 {
            lab.step(RIGHT);
        }
        let hp = lab.me().hp;
        if jump {
            lab.go(4, HOVER | RIGHT);
        }
        for _ in 0..150 {
            lab.step(RIGHT);
        }
        assert_eq!(lab.me().pos.y, FLOOR as i32 - 7);
        hp - lab.me().hp
    };
    assert_eq!((hurt(false, 68), hurt(true, 68)), (0, 0));
    assert!((88..94).all(|d| hurt(false, d) > 0 && hurt(true, d) > 0));
}

/// A fall whose last tick ended exactly on the ground left the next one to find the Artificer
/// standing already, so there was no landing and no damage.
#[test]
fn a_fall_that_ends_exactly_on_the_ground_is_a_landing_too() {
    for depth in 20..130 {
        let mut lab = Lab::duel(|fill| fill(60, FLOOR - depth, 132, FLOOR - 1, "Bedrock"));
        while lab.me().grounded {
            lab.step(RIGHT);
        }
        lab.ev.clear();
        while !lab.me().grounded {
            lab.step(0);
        }
        let landed = lab
            .ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Landed { .. }));
        assert_eq!(landed.count(), 1, "{depth} px");
        let hurt = lab.ev.iter().any(
            |e| matches!(e, SimEvent::Damage { cause, .. } if *cause == sim::DamageCause::Fall),
        );
        assert_eq!(hurt, depth > 70, "{depth} px");
        assert_eq!((lab.me().pos.y, lab.me().vy), (FLOOR as i32 - 7, 0));
        // Standing still afterwards is not a second landing.
        lab.ev.clear();
        lab.go(5, 0);
        assert!(!lab.ev.iter().any(|e| matches!(e, SimEvent::Landed { .. })));
    }
}

#[test]
fn an_empty_tank_swims_up_from_the_bottom() {
    let mut lab = Lab::duel(|fill| {
        fill(60, FLOOR - 90, 79, FLOOR - 1, "Bedrock");
        fill(161, FLOOR - 90, 180, FLOOR - 1, "Bedrock");
        fill(80, FLOOR - 70, 160, FLOOR - 1, "Water");
    });
    lab.empty();
    let deep = lab.me().pos.y;
    for _ in 0..12 {
        lab.go(5, HOVER);
        lab.go(5, 0);
    }
    assert_eq!(lab.me().hover, 0);
    assert!(deep - lab.me().pos.y > 45, "{deep} -> {:?}", lab.me().pos);
}

#[test]
fn a_press_at_the_foot_of_a_rope_jumps_and_then_climbs() {
    let mut lab = Lab::duel(|fill| fill(120, FLOOR - 160, 121, FLOOR - 1, "Wood"));
    let y = lab.me().pos.y;
    lab.go(8, HOVER);
    assert!(y - lab.me().pos.y > 20, "jumped");
    lab.go(40, HOVER);
    assert!(y - lab.me().pos.y > 80, "climbed");
    assert_eq!(lab.me().hover, 100, "for nothing");
}

#[test]
fn the_top_of_the_map_stops_a_jump_and_a_flight() {
    let mut lab = Lab::duel(|fill| fill(60, 30, 180, FLOOR - 1, "Bedrock"));
    lab.go(130, HOVER);
    assert!(lab.me().pos.y >= 7 && lab.me().hp > 0, "{:?}", lab.me());
}

#[test]
fn a_restored_match_goes_on_with_the_same_jump() {
    for cut in [2, 8, 16, 30] {
        let mut lab = Lab::open();
        lab.go(cut, HOVER);
        let mut copy = Sim::restore(tables(), &lab.sim.snapshot()).unwrap();
        assert_eq!(copy.state_hash(), lab.sim.state_hash());
        for t in 0..80u32 {
            let b = if t % 9 < 6 { HOVER | LEFT } else { 0 };
            lab.step(b);
            let input = TickInput {
                buttons: b,
                ..TickInput::default()
            };
            copy.tick(input, &mut Vec::new());
            assert_eq!(
                copy.state_hash(),
                lab.sim.state_hash(),
                "cut {cut}, tick {t}"
            );
        }
    }
}

/// Up to eight ledges per shipped map, 5 to 30 px high with room above, are cleared by a short
/// press: no fuel at all.
#[test]
fn short_presses_clear_the_ledges_of_every_shipped_map() {
    let t = tables();
    let (mut tried, mut cleared) = (0, 0);
    for (name, level) in content::builtin::levels().unwrap() {
        let level = level.to_sim();
        let (w, h) = (i32::from(level.w), i32::from(level.h));
        let solid = |x: i32, y: i32| {
            x < 0
                || x >= w
                || (0..h).contains(&y)
                    && matches!(
                        t.materials[usize::from(level.cells[(y * w + x) as usize].0)].phase,
                        Phase::Solid | Phase::Powder
                    )
        };
        // Feet at (x, y), in a box 8 wide and 14 high.
        let air = |x: i32, y: i32| {
            (0..w).contains(&x)
                && (0..h).contains(&y)
                && level.cells[(y * w + x) as usize] == MatId::AIR
        };
        let free = |x: i32, y: i32| (y - 13..=y).all(|r| (x - 4..x + 4).all(|c| air(c, r)));
        let mut spots = Vec::new();
        for y in 60..h - 20 {
            for x in 12..w - 12 {
                for side in [-1, 1] {
                    if !free(x, y) || !(x - 4..x + 4).all(|c| solid(c, y + 1)) {
                        continue;
                    }
                    let rise = (0..=30).find(|k| free(x + side, y - k));
                    if let Some(rise @ 5..=30) = rise
                        && (0..=36).all(|k| free(x, y - k))
                        && (0..=8).all(|k| (rise..=36).all(|r| free(x + side * k, y - r)))
                    {
                        spots.push((x, y, side, rise));
                    }
                }
            }
        }
        let every = spots.len().div_ceil(8).max(1);
        for &(x, y, side, rise) in spots.iter().step_by(every) {
            let mut init = MatchInit::duel(5, &t);
            init.level = level.clone();
            init.level.spawns = vec![(x as u16, y as u16), level.spawns[0]];
            init.config.mode = MatchMode::Live;
            let sim = Sim::new(t.clone(), &init).unwrap();
            let way = if side < 0 { LEFT } else { RIGHT };
            let mut plan = [way; 34];
            plan[..12].fill(way | HOVER);
            let walked = |n: usize| sim.predict_walk(ME, &plan[..n]).unwrap();
            tried += 1;
            // Over the lip: past it, and at least as high.
            let up = (12..=34)
                .map(|n| walked(n).pos)
                .filter(|p| (p.x - x) * side >= 1)
                .map(|p| y - 6 - p.y)
                .max()
                .unwrap_or(0);
            if up >= rise && walked(34).hover == 100 {
                cleared += 1;
            } else {
                println!("{name}: ({x}, {y}) {rise} px, reached {up} px");
            }
        }
    }
    println!("LEDGES {cleared} of {tried}");
    assert!(tried >= 30 && cleared == tried, "{cleared} of {tried}");
}
