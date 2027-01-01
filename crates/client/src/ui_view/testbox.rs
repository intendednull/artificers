//! Live Spellcraft testbox (`canvas.craft.testbox`, UX-2): runs a real `160×120` `sim::Sim` in
//! `MatchMode::Sandbox` with a caster on the left and a training dummy on the right so players see
//! their edited spell's trajectory, bounces, triggers, craters, and material floods live while
//! crafting. Silent by design (never emits audio cues while editing).

pub(super) mod liquid;
mod stage;
mod trap;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use bevy::prelude::*;
use sim::tables::{DeliveryKind, ModuleKind};
use sim::{
    Act, ArtificerId, BodyId, CellFlags, Level, MatId, MatchConfig, MatchInit, MatchMode,
    ModuleRef, Px, SandboxOp, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, Tables,
    TeamId, TickInput, TombstoneMask, UtilityId,
};

use super::theme::Theme;

pub const W: u16 = 160;
pub const H: u16 = 120;
const CASTER_X: u16 = 24;
const DUMMY_X: u16 = 118;
const FLOOR_Y: u16 = 92;
const DUMMY_HP: u16 = 200;
// Stop spending frame time once the reaction has had six seconds to play out.
const SETTLE_TICKS: u32 = 360;
const TRAIL_LEN: usize = 20;

/// Expanding blast / impact ring visual in testbox coordinates.
#[derive(Clone, Copy, Debug)]
struct FxRing {
    x: i32,
    y: i32,
    max_r: i32,
    age: u8,
    max_age: u8,
    color: [u8; 4],
}

/// Hold these conditions constant when switching rows. A single shared
/// recipe and the destination need not contain the same ingredients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Comparison {
    launch: (u8, u8),
    short_range: bool,
    knockback_room: bool,
}

/// Give terrain effects something to hit, including on a horizontal brush
/// stroke. An Idle surface rune must not change the practice scene.
fn needs_surface(tables: &Tables, spell: &SpellRef) -> bool {
    let mut activity = None;
    spell.0.iter().enumerate().any(|(i, rune)| {
        let Some(props) = tables.modules.get(usize::from(rune.module)) else {
            return false;
        };
        matches!(props.id.as_str(), "dig" | "transmute" | "shatter")
            && activity
                .get_or_insert_with(|| sim::rune_activity(tables, &spell.0))
                .get(i)
                .copied()
                .unwrap_or(false)
    })
}

impl Comparison {
    fn for_model(model: &ui::UiModel) -> Option<Self> {
        let pair = model.combo()?;
        let launch = pair.launch;
        let tables = &model.catalog().tables;
        let spells = model.comparison_spells()?;
        let short_range = spells.iter().any(|spell| {
            let parts = || {
                spell
                    .0
                    .iter()
                    .filter_map(|r| tables.modules.get(usize::from(r.module)))
            };
            // A demonstration of movement needs a runway. Keep the slab for
            // terrain lessons that actually rely on it.
            needs_surface(tables, spell)
                || (parts().any(|m| m.kind == ModuleKind::Delivery(DeliveryKind::Drill))
                    && !parts().any(|m| matches!(m.id.as_str(), "carry" | "warp")))
        });
        // The backstop normally sits just behind the dummy. Leave space
        // for different impulses to produce different travel distances.
        let has = |id: &str| pair.recipes.iter().flatten().any(|r| !r.idle && r.id == id);
        let knockback_room = has("force_up") && has("power_up");
        Some(Self {
            launch,
            short_range,
            knockback_room,
        })
    }
}

/// Every click on the same spell keeps the ground, so a pool from an
/// earlier shot can still hurt the dummy. Measure HP lost since the cast.
struct Shot {
    start_hp: u16,
    previous: Vec<u32>,
}

impl Shot {
    fn before_cast(sim: &Sim, start_hp: u16) -> Self {
        // A carrier still in flight can land and arm after the next shot.
        let previous = sim
            .bodies()
            .into_iter()
            .map(|b| b.id.0)
            .chain(sim.pending_triggers().map(|t| t.id))
            .collect();
        Self { start_hp, previous }
    }

    fn result(&self, hp: u16, waiting: bool, settled: bool) -> String {
        let lost = self.start_hp.saturating_sub(hp);
        if lost > 0 {
            format!("Since this shot: {lost}")
        } else if waiting {
            "Lying in wait".into()
        } else if settled {
            "No damage".into()
        } else {
            "No damage yet".into()
        }
    }
}

/// Active live testbox simulation and CPU pixel renderer.
#[derive(Default)]
pub struct LiveTestbox {
    sim: Option<Sim>,
    tables: Option<Arc<Tables>>,
    spell_key: Option<(u8, SpellRef)>,
    active_slot: u8,
    spell_valid: bool,
    element_rgb: [u8; 3],
    image: Option<Handle<Image>>,
    tick_acc: f32,
    ticks_since_fire: u32,
    walk: trap::Walk,
    /// Long fuses, sustained fields and triggers keep the cavern awake until they settle.
    settle_until: u32,
    reduced_flash: bool,
    last_aim: u16,
    last_power: u8,
    /// Course identity. A manual aim should persist while flipping A/B or
    /// stepping through the orders of a custom spell.
    comparison: Option<Comparison>,
    caster: Option<stage::Caster>,
    /// Rolling trail history per live body id.
    trails: BTreeMap<BodyId, VecDeque<(i32, i32)>>,
    sweeps: crate::spell_fx::Sweeps,
    discharge: crate::spell_fx::discharge::Discharges,
    rings: Vec<FxRing>,
    /// Dummy damage flash countdown (ticks).
    dummy_flash: u8,
    shot: Option<Shot>,
    opening_preview: bool,
    /// Last recorded dummy HP (`0..=DUMMY_HP`).
    dummy_hp: u16,
    /// Reusable event buffer.
    events: Vec<SimEvent>,
    /// Reusable shot preview buffer.
    preview: ShotPreview,
    /// True when the pixel buffer needs uploading to `self.image`.
    dirty_image: bool,
    /// Player-facing compact status text rendered under `canvas.craft.testbox`.
    status: String,
}

impl LiveTestbox {
    pub fn image(&self) -> Option<Handle<Image>> {
        self.image.clone()
    }

    pub fn status(&self) -> &str {
        // The first automatic shot can look like a passive animation. Use the
        // existing caption until a result arrives or the player takes over.
        if self.opening_preview && self.status == "No damage yet" {
            "Click to fire"
        } else {
            &self.status
        }
    }

    pub fn target(&self) -> String {
        if self.shot.is_none() {
            "Practice".into()
        } else if self.dummy_hp == 0 {
            "Dummy KO".into()
        } else {
            format!("Dummy {}/{DUMMY_HP} HP", self.dummy_hp)
        }
    }

    /// Preview changes once. Explicit reset leaves a clean target for a manual shot.
    pub fn update(
        &mut self,
        model: &ui::UiModel,
        op: Option<ui::TestboxOp>,
        dt: f32,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        let tables = &model.catalog().tables;
        let (book, slot) = model.forge_preview();
        self.reduced_flash = model.settings().reduced_flash;
        let skin = model.saved_skin_doc();
        if !self.caster.as_ref().is_some_and(|c| c.matches(skin)) {
            self.caster = Some(stage::Caster::new(skin));
            self.dirty_image = true;
        }
        let course = Comparison::for_model(model);
        let entering = course != self.comparison;
        self.comparison = course;
        let changed = entering
            || self.spell_key.as_ref().is_none_or(|(old_slot, old)| {
                *old_slot != slot || book.slot(slot).is_none_or(|(spell, _)| spell != old)
            })
            || self
                .tables
                .as_ref()
                .is_none_or(|prev| !Arc::ptr_eq(prev, tables));
        if changed || op.is_some() {
            self.opening_preview = self.image.is_none() && course.is_none() && op.is_none();
        }
        let retry = matches!(op, Some(ui::TestboxOp::Retry));
        let adopt = matches!(op, Some(ui::TestboxOp::Adopt));
        let previous = (self.last_aim, self.last_power);
        if changed || retry || adopt || matches!(op, Some(ui::TestboxOp::Reset)) {
            self.reset(tables, book, slot);
            if (adopt || (course.is_some() && !entering)) && previous.1 > 0 {
                (self.last_aim, self.last_power) = previous;
            } else if let Some(Comparison {
                launch: (degrees, power),
                ..
            }) = course
            {
                self.last_aim = ((u32::from(degrees) * 65536 + 180) / 360) as u16;
                self.last_power = power;
            }
            let automatic = adopt || (changed && op.is_none());
            if self.spell_valid && (retry || (automatic && !self.reduced_flash)) {
                self.cast_now(self.last_aim, self.last_power);
            } else if self.spell_valid {
                self.refresh_guide();
            }
        }
        if let Some(ui::TestboxOp::Fire { x, y, .. }) = op {
            self.fire_at(tables, book, slot, x, y);
        }
        if self.spell_valid && self.ticks_since_fire < self.settle_until {
            self.tick_acc = (self.tick_acc + dt).min(0.05);
            let step = 1.0 / (sim::TICKS_PER_SECOND as f32);
            while self.tick_acc >= step && self.ticks_since_fire < self.settle_until {
                self.tick_acc -= step;
                self.step_one_tick();
            }
        }
        let mut created = false;
        if self.image.is_none() || self.dirty_image {
            let px = self.render_rgba(theme);
            created = super::canvas::put(&mut self.image, images, u32::from(W), u32::from(H), px);
            self.dirty_image = false;
        }
        created
    }

    /// Aim in testbox pixels. A shot after a knockout gets a fresh cavern.
    fn fire_at(&mut self, tables: &Arc<Tables>, book: &Spellbook, slot: u8, x: i32, y: i32) {
        if !self.spell_valid {
            return;
        }
        // Compare against the same undamaged test arena, also when aiming
        // manually. The ordinary testbox still allows repeated shots at a wall.
        let need_reset = self.comparison.is_some()
            || self.sim.as_ref().is_none_or(|sim| {
                let arts = sim.artificers();
                arts.first().is_none_or(|c| !c.alive) || arts.get(1).is_none_or(|d| !d.alive)
            });
        if need_reset {
            self.rebuild(tables, book, slot);
        }
        let (aim, power) = self.aim_toward_point(x, y);
        self.cast_now(aim, power);
        self.dirty_image = true;
    }

    /// Resets the testbox cavern, clears craters/liquids, and respawns a fresh target dummy.
    fn reset(&mut self, tables: &Arc<Tables>, book: &Spellbook, slot: u8) {
        self.tables = Some(tables.clone());
        self.active_slot = slot;
        let active_ref = book
            .slot(slot)
            .map(|(s, _)| s.clone())
            .unwrap_or_else(|| SpellRef(Vec::new()));
        self.spell_key = Some((slot, active_ref));
        self.rebuild(tables, book, slot);
    }

    fn rebuild(&mut self, tables: &Arc<Tables>, book: &Spellbook, slot: u8) {
        self.walk = default();
        self.trails.clear();
        self.sweeps.clear();
        self.discharge = default();
        self.rings.clear();
        self.dummy_flash = 0;
        self.shot = None;
        self.dummy_hp = DUMMY_HP;
        self.tick_acc = 0.0;
        self.ticks_since_fire = SETTLE_TICKS;
        self.settle_until = SETTLE_TICKS;
        self.preview = ShotPreview::default();
        self.element_rgb = crate::elements::spell_element(tables, book, slot).tip;
        self.dirty_image = true;

        let Some(test_book) = build_isolated_testbook(tables, book, slot) else {
            self.sim = None;
            self.spell_valid = false;
            self.status = "Fix spell error to preview".to_owned();
            return;
        };

        // A comparison keeps the same obstacle and target when switching rows.
        let slab = self.comparison.map_or_else(
            || {
                primary_delivery_kind(tables, &test_book, slot) == Some(DeliveryKind::Drill)
                    || test_book
                        .slot(slot)
                        .is_some_and(|(spell, _)| needs_surface(tables, spell))
            },
            |course| course.short_range,
        );
        let level = build_testbox_level(tables, slab);
        let init = MatchInit {
            seed: 0x5EED_0000,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                hp: DUMMY_HP,
                ..MatchConfig::duel()
            },
            level,
            seats: vec![SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: test_book.clone(),
                tombstone: TombstoneMask::SOLID,
            }],
        };

        let Ok(mut sim) = Sim::new(tables.clone(), &init) else {
            self.sim = None;
            self.spell_valid = false;
            self.status = "Testbox unavailable".to_owned();
            return;
        };

        let mut ev = Vec::new();
        // Tick 0: disable cooldowns in sandbox so rapid clicks always fire.
        sim.tick(
            TickInput {
                buttons: 0,
                aim: 0,
                act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            },
            &mut ev,
        );
        // Tick 1: spawn the training dummy on the right ledge (closer for short-range drills).
        let dummy_x = if slab || self.comparison.is_some_and(|c| c.knockback_room) {
            68
        } else {
            DUMMY_X
        };
        sim.tick(
            TickInput {
                buttons: 0,
                aim: 0,
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                    x: dummy_x,
                    y: FLOOR_Y - 1,
                })),
            },
            &mut ev,
        );
        // Settle 4 ticks so both caster & dummy ground cleanly on the stone floor.
        for _ in 0..4 {
            sim.tick(TickInput::default(), &mut ev);
        }

        let (aim, power) = self.default_aim(tables, &test_book, slot, &sim);
        self.last_aim = aim;
        self.last_power = power;
        self.sim = Some(sim);
        self.spell_valid = true;
        self.status = "Click to fire".to_owned();
    }

    fn step_one_tick(&mut self) {
        self.ticks_since_fire = self.ticks_since_fire.saturating_add(1);
        if let Some(sim) = &self.sim {
            let input = self.walk.input(sim, self.ticks_since_fire, self.last_aim);
            self.step_sim_only(input);
        }
        self.dirty_image = true;
    }

    fn cast_now(&mut self, aim: u16, power: u8) {
        // A click can interrupt the walk. Control and Cast are separate actions.
        if let Some(input) = self
            .sim
            .as_ref()
            .and_then(|s| trap::return_control(s, self.last_aim))
        {
            self.step_sim_only(input);
        }
        self.walk = self
            .sim
            .as_ref()
            .map(trap::Walk::before_cast)
            .unwrap_or_default();
        self.last_aim = aim;
        self.last_power = power;
        self.ticks_since_fire = 0;
        self.settle_until = SETTLE_TICKS;
        let slot = self.active_slot;
        self.step_sim_only(TickInput {
            buttons: 0,
            aim,
            act: Some(Act::Cast { slot, power }),
        });
    }

    fn step_sim_only(&mut self, input: TickInput) {
        let Some(sim) = self.sim.as_mut() else {
            return;
        };
        let start = matches!(input.act, Some(Act::Cast { .. }))
            .then(|| Shot::before_cast(sim, self.dummy_hp));
        self.events.clear();
        sim.tick(input, &mut self.events);
        if let Some(start) = start
            && self
                .events
                .iter()
                .any(|e| matches!(e, SimEvent::Cast { .. }))
        {
            self.shot = Some(start);
        }
        let new_trap = |id| {
            self.shot
                .as_ref()
                .is_some_and(|s| !s.previous.contains(&id))
        };
        let mut waiting = false;
        if let Some(left) = sim
            .pending_fuses()
            .map(|(_, left, _)| left)
            .chain(sim.pending_triggers().map(|t| {
                waiting |= !t.on_expire && new_trap(t.id);
                t.left
            }))
            .chain(sim.active_phenomena().map(|field| field.left))
            .chain(sim.plume_sustain_left())
            .max()
        {
            // A naturally decaying cloud has zero clock. Each tick that it
            // persists renews the settling window for the eventual payload.
            self.settle_until = self.settle_until.max(
                self.ticks_since_fire
                    .saturating_add(u32::from(left))
                    .saturating_add(SETTLE_TICKS),
            );
        }

        let elem = [
            self.element_rgb[0],
            self.element_rgb[1],
            self.element_rgb[2],
            255,
        ];
        self.discharge.preview(sim, self.reduced_flash);
        self.sweeps.step(1. / 60.);
        self.sweeps.observe(
            &self.events,
            sim.tables(),
            |id| sim.recent_lines().find(|l| l.body == id),
            |_, slot| {
                self.spell_key
                    .as_ref()
                    .filter(|(key, _)| *key == slot)
                    .map(|(_, spell)| spell)
            },
        );
        self.sweeps
            .dye
            .step(sim.cells(), (W, H), sim.tables(), 1, sim.body_adornments());
        for ev in &self.events {
            match *ev {
                SimEvent::Stamp {
                    kind: sim::StampKind::Erase,
                    at,
                    to,
                    size,
                    ..
                } => {
                    self.sweeps.push(at, to, size);
                }
                SimEvent::Explosion { at, radius } => {
                    self.rings.push(FxRing {
                        x: at.x,
                        y: at.y,
                        max_r: i32::from(radius).max(6),
                        age: 0,
                        max_age: 16,
                        color: [255, 200, 96, 255],
                    });
                }
                SimEvent::Impact { at, .. } => {
                    self.rings.push(FxRing {
                        x: at.x,
                        y: at.y,
                        max_r: 8,
                        age: 0,
                        max_age: 10,
                        color: elem,
                    });
                }
                SimEvent::Damage {
                    artificer,
                    amount,
                    at,
                    ..
                } => {
                    if artificer.0 != 0 && amount > 0 {
                        self.dummy_flash = 10;
                        self.rings.push(FxRing {
                            x: at.x,
                            y: at.y,
                            max_r: 10,
                            age: 0,
                            max_age: 12,
                            color: [232, 90, 90, 255],
                        });
                    }
                }
                SimEvent::Knockout { artificer, at } | SimEvent::RingOut { artificer, at }
                    if artificer.0 != 0 =>
                {
                    self.dummy_hp = 0;
                    self.rings.push(FxRing {
                        x: at.x.clamp(4, i32::from(W) - 5),
                        y: at.y.clamp(4, i32::from(H) - 5),
                        max_r: 18,
                        age: 0,
                        max_age: 18,
                        color: [242, 208, 134, 255],
                    });
                }
                _ => {}
            }
        }

        if self.reduced_flash {
            self.rings.clear();
            self.dummy_flash = 0;
        }

        // Update projectile trail history.
        let bodies = sim.bodies();
        self.trails
            .retain(|id, _| bodies.iter().any(|b| b.id == *id));
        for b in &bodies {
            let entry = self.trails.entry(b.id).or_default();
            entry.push_back((b.pos.x, b.pos.y));
            if entry.len() > TRAIL_LEN {
                entry.pop_front();
            }
        }

        // Advance visual rings & damage flash.
        for r in &mut self.rings {
            r.age = r.age.saturating_add(1);
        }
        self.rings.retain(|r| r.age <= r.max_age);
        self.dummy_flash = self.dummy_flash.saturating_sub(1);

        let arts = sim.artificers();
        if let Some(dummy) = arts.iter().find(|a| a.id.0 != 0) {
            self.dummy_hp = if dummy.alive { dummy.hp } else { 0 };
        }
        if let Some(shot) = &self.shot {
            waiting |= sim
                .body_adornments()
                .any(|b| b.mine && b.planted && new_trap(b.id));
            self.status = shot.result(
                self.dummy_hp,
                waiting,
                self.ticks_since_fire >= self.settle_until,
            );
        }

        // Refresh aim-arc preview when no active projectiles are flying (keeps view crisp).
        if bodies.is_empty() && arts.first().is_some_and(|a| a.alive) {
            self.refresh_guide();
        } else {
            self.preview.path.clear();
            self.preview.extra_paths.clear();
        }
    }

    fn refresh_guide(&mut self) {
        if let Some(sim) = &self.sim {
            // A refused preview leaves an empty path.
            let _ = sim.preview_guide(
                ArtificerId(0),
                self.active_slot,
                self.last_aim,
                self.last_power,
                36,
                &mut self.preview,
            );
        }
    }

    /// Screen Y grows downwards but world angles are positive upwards.
    /// A shallow rise keeps the default shot out of the caster's footing.
    fn default_aim(&self, tables: &Tables, book: &Spellbook, slot: u8, sim: &Sim) -> (u16, u8) {
        // A new mine should land on the floor between the two actors. Keep
        // manual shots and paired lessons at the player's or lesson's aim.
        if self.comparison.is_none()
            && let Some((spell, _)) = book.slot(slot)
            && let Some(launch) = trap::mine_launch(sim, spell, slot)
        {
            return launch;
        }
        let (rise, power) = match primary_delivery_kind(tables, book, slot) {
            Some(DeliveryKind::Lob | DeliveryKind::Flask | DeliveryKind::Mine) => (0.28, 79),
            Some(DeliveryKind::Brush | DeliveryKind::Drill) => (0.0, 92),
            Some(DeliveryKind::Transmute) => (0.26, 84),
            _ => (0.026, 88),
        };
        let aim = crate::input::angle_of(Vec2::new(1.0, rise));
        // Aim a new draft at open floor if the usual dummy shot would
        // block Warp. The real guide decides. A manual shot, a comparison
        // and any shot with no predictable landing keep their own aim.
        if self.comparison.is_none()
            && sim
                .warp_guide(ArtificerId(0), slot, aim, power, None)
                .is_some_and(|w| w.centre.is_none())
        {
            for (slope, strength) in [(0.16, 47), (-0.14, 60)] {
                let candidate = crate::input::angle_of(Vec2::new(1.0, slope));
                if sim
                    .warp_guide(ArtificerId(0), slot, candidate, strength, None)
                    .is_some_and(|w| w.centre.is_some())
                {
                    return (candidate, strength);
                }
            }
        }
        (aim, power)
    }

    fn aim_toward_point(&self, tx: i32, ty: i32) -> (u16, u8) {
        let origin = self
            .sim
            .as_ref()
            .and_then(|s| s.artificers().into_iter().next())
            .map_or(
                Px {
                    x: i32::from(CASTER_X),
                    y: i32::from(FLOOR_Y) - 8,
                },
                |a| a.pos,
            );
        let delta = Vec2::new((tx - origin.x) as f32, (origin.y - ty) as f32);
        if delta.length_squared() < 16.0 {
            return (crate::input::angle_of(Vec2::new(1.0, 0.18)), 80);
        }
        let aim = crate::input::angle_of(delta);
        let power = ((delta.length() / 108.0) * 100.0).clamp(38.0, 100.0) as u8;
        (aim, power)
    }

    fn render_rgba(&self, theme: &Theme) -> Vec<u8> {
        let w = usize::from(W);
        let h = usize::from(H);
        let mut px = stage::backdrop().to_vec();

        let Some(sim) = self.sim.as_ref() else {
            // Static fallback cavern when the currently edited spell has a validation error.
            let stone = rgba(theme.material("Stone"), 1.0);
            let bed = rgba(theme.material("Bedrock"), 1.0);
            for y in 0..h {
                for x in 0..w {
                    let col = if x < 3 || x >= w - 3 || y < 3 || y >= h - 3 {
                        bed
                    } else if y >= usize::from(FLOOR_Y) {
                        stage::terrain(stone, x, y, false, y == usize::from(FLOOR_Y))
                    } else {
                        continue;
                    };
                    plot(&mut px, x as i32, y as i32, col);
                }
            }
            if let Some(c) = &self.caster {
                c.draw(
                    &mut px,
                    i32::from(CASTER_X),
                    i32::from(FLOOR_Y) - 7,
                    0,
                    SETTLE_TICKS,
                    true,
                );
            }
            stage::dummy(&mut px, i32::from(DUMMY_X), i32::from(FLOOR_Y) - 7, false);
            return px;
        };

        // 2. Material color LUT from theme + real falling-sand CA cells.
        let tables = sim.tables();
        let lut: Vec<[u8; 4]> = tables
            .materials
            .iter()
            .enumerate()
            .map(|(i, m)| {
                if i == 0 {
                    [0, 0, 0, 0]
                } else {
                    rgba(theme.material(&m.name), 1.0)
                }
            })
            .collect();
        let fire_col = [255, 168, 56, 255];
        let spark_col = [110, 238, 255, 255];
        let stone = mat_id(tables, "Stone", MatId::AIR);
        let crystal = mat_id(tables, "Crystal", MatId::AIR);
        let wood = mat_id(tables, "Wood", MatId::AIR);
        let powder = mat_id(tables, "Gunpowder", MatId::AIR);
        let liquid_time = if self.reduced_flash {
            0.
        } else {
            sim.tick_count() as f32 / 60.
        };
        for (i, cell) in sim.cells().iter().enumerate() {
            if cell.mat == MatId::AIR {
                continue;
            }
            let mut col = lut
                .get(usize::from(cell.mat.0))
                .copied()
                .unwrap_or([200, 120, 220, 255]);
            // Subtle deterministic shade variation per cell (same look as arena renderer).
            let delta = (i32::from(cell.shade & 0x1F) - 16) / 2;
            col[0] = (i32::from(col[0]) + delta).clamp(0, 255) as u8;
            col[1] = (i32::from(col[1]) + delta).clamp(0, 255) as u8;
            col[2] = (i32::from(col[2]) + delta).clamp(0, 255) as u8;
            if let Some(Some(ramp)) = theme.liquids.get(usize::from(cell.mat.0)) {
                col = ramp.shade(sim.cells(), i, liquid_time);
            } else if cell.mat == powder && cell.shade % 8 == 3 {
                // The brass specks of the match's four-tone powder.
                col = [168, 119, 63, 255];
            } else if cell.mat == stone || cell.mat == crystal || cell.mat == wood {
                let above = i < w || sim.cells()[i - w].mat == MatId::AIR;
                col = if cell.mat == wood {
                    stage::wood(col, i % w, i / w, above)
                } else {
                    stage::terrain(col, i % w, i / w, cell.mat == crystal, above)
                };
            }
            if cell.flags.contains(CellFlags::BURNING) {
                col = blend(col, fire_col, 0.55);
            } else if cell.flags.contains(CellFlags::CHARGED) {
                col = blend(col, spark_col, 0.65);
            }
            let o = i * 4;
            px[o..o + 4].copy_from_slice(&col);
        }

        self.sweeps
            .dye
            .draw(W, tables, self.reduced_flash, &mut |x, y, w, h, color| {
                fill_rect(&mut px, x, y, w, h, color);
            });

        // 2b. Reactive gas/fluid overlay clipped against solid CA cells (mirrors `gas.wesl`).
        let mut cloud_kinds = Vec::new();
        if let Some(gas) = sim.gas_snapshot() {
            cloud_kinds = draw_gas_overlay(&mut px, sim.cells(), tables, &gas);
            crate::phenomena::boundary::cloud(
                &gas,
                (W, H),
                self.reduced_flash,
                &mut |x, y, w, h, [r, g, b]| {
                    fill_rect(&mut px, x, y, w, h, [r, g, b, 255]);
                },
            );
        }

        if !self.reduced_flash
            && let Some(ring) = self
                .rings
                .iter()
                .max_by_key(|r| r.max_r * i32::from(r.max_age.saturating_sub(r.age)))
        {
            stage::light(&mut px, ring);
        }

        // 3. Subtle dotted trajectory preview arc between shots.
        let arc_col = [
            self.element_rgb[0],
            self.element_rgb[1],
            self.element_rgb[2],
            140,
        ];
        for (idx, pt) in self.preview.path.iter().enumerate() {
            if idx % 2 == 0 {
                plot_blend(&mut px, pt.x, pt.y, arc_col);
            }
        }
        for path in &self.preview.extra_paths {
            for (idx, pt) in path.iter().enumerate() {
                if idx % 2 == 0 {
                    plot_blend(&mut px, pt.x, pt.y, arc_col);
                }
            }
        }

        // 4. Caster (left) and Target Dummy (right) sprites + dummy overhead HP bar.
        let crimson = rgba(theme.crimson, 1.0);
        let acid = rgba(theme.acid, 1.0);
        let amber = rgba(theme.amber, 1.0);
        for a in sim.artificers() {
            if !a.alive {
                continue;
            }
            let cx = a.pos.x;
            let cy = a.pos.y;
            if a.id.0 == 0 {
                if let Some(caster) = &self.caster {
                    caster.draw(
                        &mut px,
                        cx,
                        cy,
                        self.last_aim,
                        self.ticks_since_fire,
                        self.reduced_flash,
                    );
                }
            } else {
                stage::dummy(&mut px, cx, cy, self.dummy_flash > 0 && !self.reduced_flash);

                // Overhead HP bar (`18×3 px` framed above dummy head).
                let bar_x = cx - 9;
                let bar_y = cy - 13;
                fill_rect(&mut px, bar_x - 1, bar_y - 1, 20, 5, [14, 16, 22, 230]);
                let fill_w = ((u32::from(a.hp) * 18) / u32::from(a.max_hp.max(1))) as i32;
                let bar_col = if a.hp * 2 > a.max_hp {
                    acid
                } else if a.hp * 4 > a.max_hp {
                    amber
                } else {
                    crimson
                };
                if fill_w > 0 {
                    fill_rect(&mut px, bar_x, bar_y, fill_w, 3, bar_col);
                }
            }
        }

        // 5. Glowing projectile trails & live bodies.
        let mut stroke = |a: Vec2, b: Vec2, width: f32, color| {
            let steps = (b - a).abs().max_element().ceil() as i32;
            let width = width.round().max(1.) as i32;
            for i in 0..=steps {
                let p = a.lerp(b, i as f32 / steps.max(1) as f32).round().as_ivec2();
                fill_rect(
                    &mut px,
                    p.x - width / 2,
                    p.y - width / 2,
                    width,
                    width,
                    color,
                );
            }
        };
        for trace in sim.recent_ball_traces() {
            crate::spell_fx::tracer::draw(trace, tables, self.reduced_flash, &mut stroke);
        }
        self.discharge.draw(self.reduced_flash, true, stroke);
        let mut bindings = sim.body_materials().peekable();
        let mut tips = sim.body_adornments().peekable();
        for b in sim.bodies() {
            let [r, g, blue] = bindings
                .next_if(|(id, _)| *id == b.id)
                .and_then(|(_, m)| tables.mat(m))
                .map_or(self.element_rgb, |m| {
                    crate::elements::material_colors(&m.name).tip
                });
            let [r, g, blue] = tips
                .next_if(|tip| tip.id == b.id.0)
                .and_then(|tip| crate::elements::gas_tip(tip, tables))
                .map_or([r, g, blue], |c| c.tip);
            let elem = [r, g, blue, 255];
            if let Some(trail) = self.trails.get(&b.id) {
                let len = trail.len().max(1);
                for (idx, &(tx, ty)) in trail.iter().enumerate() {
                    let alpha = (((idx + 1) * 190) / len) as u8;
                    let c = [elem[0], elem[1], elem[2], alpha];
                    plot_blend(&mut px, tx, ty, c);
                    if idx + 4 >= len {
                        plot_blend(&mut px, tx + 1, ty, [elem[0], elem[1], elem[2], alpha / 2]);
                        plot_blend(&mut px, tx, ty + 1, [elem[0], elem[1], elem[2], alpha / 2]);
                    }
                }
            }
            let (bx, by) = (b.pos.x, b.pos.y);
            // Soft outer halo + bright core.
            let halo = [elem[0], elem[1], elem[2], 120];
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if dx * dx + dy * dy <= 5 {
                        plot_blend(&mut px, bx + dx, by + dy, halo);
                    }
                }
            }
            let sim::BodyKind::Projectile { module } = b.kind;
            let props = tables.modules.get(usize::from(module));
            if !props.is_some_and(|m| matches!(m.id.as_str(), "ball" | "brush" | "gas" | "liquid"))
            {
                stage::shot(&mut px, bx, by, props, elem);
            }
        }

        let mut rect = |x, y, w, h, color| fill_rect(&mut px, x, y, w, h, color);
        self.sweeps.draw(self.reduced_flash, &mut rect);
        use crate::spell_fx::travel;
        for (a, b) in sim.carry_links() {
            travel::tether(a, b, &mut rect);
        }
        for (a, b, age) in sim.recent_warps() {
            travel::arrival(a, b, age, (W, H), self.reduced_flash, &mut rect);
        }
        let landing = if !self.preview.path.is_empty() {
            sim.warp_guide(
                ArtificerId(0),
                self.active_slot,
                self.last_aim,
                self.last_power,
                None,
            )
        } else {
            sim.flying_warp_guide(ArtificerId(0))
        };
        if let Some(target) = landing {
            travel::guide(target, (W, H), self.reduced_flash, &mut rect);
        }
        for tip in sim.body_adornments() {
            crate::spell_fx::draw_tip(tip, tables, (W, H), self.reduced_flash, None, &mut rect);
        }

        // 6. Expanding explosion / impact shockwave rings.
        for r in &self.rings {
            let frac = f32::from(r.age) / f32::from(r.max_age.max(1));
            let rad = ((r.max_r as f32) * (0.25 + 0.75 * frac)).round() as i32;
            let alpha = ((1.0 - frac) * 235.0).clamp(0.0, 255.0) as u8;
            let c = [r.color[0], r.color[1], r.color[2], alpha];
            draw_ring(&mut px, r.x, r.y, rad.max(2), c);
        }

        for field in sim.active_phenomena() {
            crate::phenomena::draw(
                field,
                (W, H),
                self.reduced_flash,
                |x, y, w, h, [r, g, b]| {
                    fill_rect(&mut px, x, y, w, h, [r, g, b, 255]);
                },
            );
        }
        for trigger in crate::phenomena::pending(sim) {
            trigger.draw((W, H), self.reduced_flash, |x, y, w, h, [r, g, b]| {
                fill_rect(&mut px, x, y, w, h, [r, g, b, 255]);
            });
        }
        let mut labels = crate::fuse::Labels::default();
        for (at, left, total) in sim.pending_fuses() {
            labels.draw(at, left, total, false, (W, H), |x, y, w, h, [r, g, b]| {
                fill_rect(&mut px, x, y, w, h, [r, g, b, 255]);
            });
        }
        // A single key in the corner leaves the changing plume and dummy visible.
        for (i, sign) in crate::damage::SIGNS
            .iter()
            .filter(|s| cloud_kinds.contains(&s.kind))
            .enumerate()
        {
            let left = 2 + i as i32 * 10;
            fill_rect(&mut px, left, 2, 9, 9, [10, 12, 16, 255]);
            sign.pixels(|x, y, c| plot(&mut px, left + 1 + x as i32, 3 + y as i32, c));
        }
        px
    }
}

/// Empty companion shortcuts cost nothing. Even a spell consuming the full
/// book budget can be previewed in isolation from an invalid draft.
fn build_isolated_testbook(tables: &Tables, book: &Spellbook, slot: u8) -> Option<Spellbook> {
    let active = book.slot(slot)?.0.clone();
    let mut tb = tables.default_spellbook.clone();
    for s in tb.spells.iter_mut().chain(&mut tb.ultimates) {
        s.0.clear();
    }
    let target = tb.slot_mut(slot)?.0;
    if active.0.is_empty() {
        let module = tables.modules.iter().position(|m| m.id == "ball")?;
        target.0.push(ModuleRef {
            module: module.try_into().ok()?,
            material: None,
        });
    } else {
        *target = active;
    }
    if usize::from(book.swift.0) < tables.utilities.len() {
        tb.swift = book.swift;
    } else {
        tb.swift = UtilityId(0);
    }
    sim::validate_spellbook(tables, &tb).ok()?;
    Some(tb)
}

fn primary_delivery_kind(tables: &Tables, book: &Spellbook, slot: u8) -> Option<DeliveryKind> {
    let (spell, _) = book.slot(slot)?;
    for r in &spell.0 {
        if let Some(m) = tables.modules.get(usize::from(r.module))
            && let ModuleKind::Delivery(dk) = m.kind
        {
            return Some(dk);
        }
    }
    None
}

fn mat_id(tables: &Tables, name: &str, fallback: MatId) -> MatId {
    tables
        .materials
        .iter()
        .position(|m| m.name == name)
        .and_then(|i| u8::try_from(i).ok())
        .map_or(fallback, MatId)
}

/// Builds the destructible `160×120` testbox cavern with Bedrock shell, sculptable Stone floor
/// (with a slight basin under the dummy so liquids pool visibly), and a wooden crate behind the
/// dummy (or a thin Stone wall for Tunnel Drill spells to bore right through).
fn build_testbox_level(tables: &Tables, slab: bool) -> Level {
    let bedrock = mat_id(tables, "Bedrock", MatId(1));
    let stone = mat_id(tables, "Stone", bedrock);
    let wood = mat_id(tables, "Wood", stone);
    let w = usize::from(W);
    let h = usize::from(H);
    let mut cells = vec![MatId::AIR; w * h];

    for y in 0..h {
        for x in 0..w {
            let mut m = MatId::AIR;
            if x < 3 || x >= w - 3 || y < 3 || y >= h - 3 {
                m = bedrock;
            } else {
                // One-pixel basin at the far dummy. The optional slab rises
                // twenty pixels from the near platform into the firing lane.
                let floor = usize::from(FLOOR_Y) + usize::from((96..=138).contains(&x));
                if y >= floor || slab && (44..=54).contains(&x) && y >= 72 {
                    m = stone;
                } else if !slab && (136..=142).contains(&x) && (78..floor).contains(&y) {
                    // Destructible Wood backstop behind the dummy so fire/explosions visibly burn & shatter it.
                    m = wood;
                }
            }
            cells[y * w + x] = m;
        }
    }

    Level {
        piece_set: None,
        w: W,
        h: H,
        cells,
        spawns: vec![(CASTER_X, FLOOR_Y - 1)],
    }
}

// Reuse the four texels and weights across all density and velocity channels.
struct GasTap {
    indices: [usize; 4],
    fx: f32,
    fy: f32,
}

impl GasTap {
    fn sample<T: Copy + Into<f32>>(&self, field: &[T]) -> f32 {
        let [a, b, c, d] = self.indices.map(|i| field[i].into());
        let top = a * (1.0 - self.fx) + b * self.fx;
        let bottom = c * (1.0 - self.fx) + d * self.fx;
        top * (1.0 - self.fy) + bottom * self.fy
    }

    fn density(&self, field: &[u16]) -> f32 {
        self.sample(field) / f32::from(sim::GAS_DENS_MAX)
    }

    /// The cell that names this point, read up to half a cell away along `shift`.
    fn cell(&self, shift: Vec2) -> usize {
        self.indices
            [usize::from(self.fx + shift.x >= 0.5) + 2 * usize::from(self.fy + shift.y >= 0.5)]
    }
}

fn draw_gas_overlay(
    px: &mut [u8],
    cells: &[sim::Cell],
    tables: &Tables,
    gas: &sim::GasSnapshot,
) -> Vec<sim::DamageKind> {
    let w = usize::from(W);
    let h = usize::from(H);
    let gw = i32::from(gas.w);
    let gh = i32::from(gas.h);
    let tap = |gx: f32, gy: f32| {
        let cx = gx.clamp(0.0, (gw - 1) as f32);
        let cy = gy.clamp(0.0, (gh - 1) as f32);
        let x0 = cx as i32;
        let y0 = cy as i32;
        let x1 = (x0 + 1).min(gw - 1);
        let y1 = (y0 + 1).min(gh - 1);
        GasTap {
            indices: [y0 * gw + x0, y0 * gw + x1, y1 * gw + x0, y1 * gw + x1].map(|i| i as usize),
            fx: cx - x0 as f32,
            fy: cy - y0 as f32,
        }
    };
    let smooth = |lo: f32, hi: f32, x: f32| -> f32 {
        let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    use crate::gas_render::flavor::hash2;
    let vnoise = |px_: f32, py_: f32| -> f32 {
        let ix = px_.floor() as i32;
        let iy = py_.floor() as i32;
        let fx = px_ - ix as f32;
        let fy = py_ - iy as f32;
        let ux = fx * fx * (3.0 - 2.0 * fx);
        let uy = fy * fy * (3.0 - 2.0 * fy);
        let a = hash2(ix, iy);
        let b = hash2(ix + 1, iy);
        let c = hash2(ix, iy + 1);
        let d = hash2(ix + 1, iy + 1);
        let top = a + (b - a) * ux;
        let bot = c + (d - c) * ux;
        top + (bot - top) * uy
    };
    // Mirror gas.wesl's warped surface and shadow at the smaller practice scale.
    let billow = |p: Vec2| {
        let cell = p.floor();
        let local = p - cell;
        let (mut nearest, mut second, mut slope) = (8.0f32, 8.0f32, 0.0);
        for y in -1..=1 {
            for x in -1..=1 {
                let seed = hash2(cell.x as i32 + x, cell.y as i32 + y);
                let center = Vec2::new(x as f32, y as f32)
                    + Vec2::splat(0.03)
                    + Vec2::new(seed, (seed * 237.0).fract()) * 0.94;
                let v = local - center;
                let d = v.length_squared() + seed * 0.27;
                second = second.min(d.max(nearest));
                if d < nearest {
                    nearest = d;
                    slope = v.dot(Vec2::new(-0.6, -0.8));
                }
            }
        }
        let seam = smooth(0.0, 0.44, second - nearest);
        (
            1.0 - smooth(0.03, 0.64, nearest),
            slope * seam + 0.08 * (seam - 1.0),
        )
    };
    let t = gas.tick as f32 / 60.0;
    use crate::gas_render::flavor::Flavor;
    let looks = Flavor::layers(tables, gas);

    for y in 0..h {
        let gy_base = (y as f32 + 0.5) * (gh as f32 / h as f32) - 0.5;
        for x in 0..w {
            let idx = y * w + x;
            let mat = cells[idx].mat;
            if mat != MatId::AIR {
                let info = &tables.materials[usize::from(mat.0)];
                if info.phase == sim::Phase::Solid
                    || info.phase == sim::Phase::Powder
                    || info.phase == sim::Phase::Liquid
                {
                    continue;
                }
            }
            let gx_base = (x as f32 + 0.5) * (gw as f32 / w as f32) - 0.5;
            let base = tap(gx_base, gy_base);
            let vx = base.sample(&gas.vx) / 256.0;
            let vy = base.sample(&gas.vy) / 256.0;
            let speed = (vx * vx + vy * vy).sqrt();
            let dmax = base
                .density(&gas.miasma)
                .max(base.density(&gas.neutral))
                .max(base.density(&gas.brine))
                .max(base.density(&gas.ether))
                .max(base.density(&gas.steam))
                .max(base.density(&gas.flame))
                .max(base.density(&gas.gust));
            if dmax < 0.008 && speed < 0.5 {
                continue;
            }

            let pos = Vec2::new(x as f32, y as f32);
            let vel = Vec2::new(vx, vy);
            let drift = vel / (1.0 + speed * 0.7);
            let noise_uv = pos * 0.084 - drift * 0.24 + Vec2::new(-0.38, 0.32) * t;
            let warp = Vec2::new(
                vnoise(noise_uv.x, noise_uv.y),
                vnoise(noise_uv.x + 19.2, noise_uv.y + 7.4),
            ) - Vec2::splat(0.5);
            let gx = gx_base + warp.x * 0.95;
            let gy = gy_base + warp.y * 0.95;
            let warped = tap(gx, gy);
            let gust = warped.density(&gas.gust);
            let mut col = [0.0f32; 3];
            let mut alpha = 0.0f32;
            if speed > 0.12 && (gust > 0.04 || speed > 0.48) {
                let lane = (pos / 7.0).floor();
                let seed = hash2(lane.x as i32, lane.y as i32);
                let dir = vel / speed;
                let jitter = Vec2::new((seed * 13.0).fract(), (seed * 41.0).fract());
                let v = pos - (lane + Vec2::splat(0.25) + jitter * 0.5) * 7.0;
                let across = v.dot(dir.perp()) + (seed - 0.5) * 2.0;
                let along = v.dot(dir) - ((seed * 7.0 + t * 2.0).fract() - 0.5) * 6.0;
                let dash =
                    (1.0 - smooth(0.1, 0.82, across.abs())) * (1.0 - smooth(0.6, 2.5, along.abs()));
                alpha = dash
                    * smooth(0.48, 0.85, seed)
                    * smooth(0.12, 0.85, speed)
                    * (gust + 0.08).min(0.67);
                if alpha > 0.04 {
                    col = [0.78, 0.94, 1.0];
                }
            }

            let uv = pos * 0.097 - drift * 0.32 + warp * 0.96 + Vec2::new(0.15, 0.34) * t;
            let (height, slope) = billow(uv);
            let detail = uv * 2.7 - warp * 1.6;
            let fine = vnoise(detail.x, detail.y + t * 0.78);
            let fold = 1.0 - (2.0 * fine - 1.0).abs();
            let lobe = height * 0.54 + (fold - 0.2) * 0.46;
            let lit = slope * 0.72 + (fine - 0.5) * 0.52;
            let shape = 0.69 + lobe * 0.64;
            // The wavy seam of `gas.wesl`.
            let seam = |v: f32| ((v - 0.5) * 2.).clamp(-0.5, 0.5);
            let [white, heavy, oil, hot] = looks[warped.cell(Vec2::new(seam(fine), seam(height)))];
            let pattern = pos * 0.084 - drift * 0.18 + warp * 0.24;
            let flow = pos * 0.084 - drift * 0.32 + warp * 0.50 + Vec2::new(0.15, 0.34) * t;
            let m = warped.density(&gas.miasma);
            let flame = warped.density(&gas.flame);
            let light_tap = tap(gx - 0.29, gy - 0.39);
            // Divide the cloud as `gas.wesl` does: a set part for each gas that can
            // hurt, and the rest by density.
            let fire = flame * shape;
            let fire_cover = if flame > 0.015 {
                smooth(0.026, 0.22, fire) * 0.99
            } else {
                0.0
            };
            // Color, weight and kept share of the flame, heavy gas and steam. The
            // gases that do no harm are one blend.
            let mut hurting = [([0.0f32; 3], 0.0f32, 0.0f32); 3];
            let (mut mild, mut mild_weight, mut cover) = ([0.0f32; 3], 0.0f32, 0.0f32);
            let keep = |raw: f32, hurts: f32| {
                let hurts = hurts / f32::from(sim::GAS_DENS_MAX);
                0.25 * smooth(hurts * 0.7, hurts, raw)
            };
            let shade = |raw: f32, field: &[u16]| raw - light_tap.density(field);
            // sRGB ramps, back to front as in the linear GPU pass.
            for (look, field, raw, ambient, shadow, mid, crest) in [
                (
                    white,
                    &gas.neutral,
                    warped.density(&gas.neutral),
                    0.48,
                    [0.42, 0.45, 0.49],
                    [0.84, 0.87, 0.91],
                    [1.0, 1.0, 1.0],
                ),
                (
                    Flavor::Water,
                    &gas.steam,
                    warped.density(&gas.steam),
                    0.42,
                    [0.24, 0.32, 0.41],
                    [0.67, 0.78, 0.87],
                    [0.95, 0.99, 1.0],
                ),
                (
                    heavy,
                    &gas.brine,
                    warped.density(&gas.brine),
                    0.35,
                    [0.04, 0.25, 0.07],
                    [0.38, 0.82, 0.13],
                    [0.80, 1.0, 0.51],
                ),
                (
                    Flavor::Flux,
                    &gas.ether,
                    warped.density(&gas.ether),
                    0.35,
                    [0.29, 0.11, 0.45],
                    [0.21, 0.78, 0.79],
                    [0.89, 0.76, 1.0],
                ),
                (
                    oil,
                    &gas.miasma,
                    m,
                    0.35,
                    [0.25, 0.14, 0.42],
                    [0.58, 0.36, 0.95],
                    [0.80, 0.67, 1.0],
                ),
            ] {
                if raw < 0.018 {
                    continue;
                }
                let light = ambient
                    + (lobe - 0.5) * 0.64
                    + lit * 0.72
                    + (shade(raw, field) * 1.65).clamp(-0.25, 0.28);
                let color = if light < 0.5 {
                    mix(shadow, mid, (light * 2.0).max(0.0))
                } else {
                    mix(mid, crest, (light * 2.0 - 1.0).min(1.0))
                };
                let opacity = smooth(0.018, 0.32, raw * shape) * 0.95;
                let color = look.shade(color, opacity, pattern, flow, fine, t);
                cover = cover.max(opacity);
                // Where contact starts to hurt, as in `sim/gas.rs`.
                let weight = (raw * shape).powi(2);
                if std::ptr::eq(field, &gas.brine) {
                    hurting[1] = (color, weight, keep(raw, 900.0));
                } else if std::ptr::eq(field, &gas.steam) {
                    hurting[2] = (color, weight, keep(raw, 1100.0));
                } else {
                    let weight = weight * (1.0 - fire_cover);
                    mild_weight += weight;
                    for i in 0..3 {
                        mild[i] += color[i] * weight;
                    }
                }
            }

            if flame > 0.015 {
                let f = fire;
                let heat = smooth(0.04, 0.55, f);
                let front = (f * m * shape * 8.0).min(1.0);
                let rim = smooth(0.08, 0.30, shade(flame, &gas.flame).abs());
                let boil = (fold - 0.15) * 0.33 + fine * 0.32 + height * 0.54 + lit * 0.68;
                let temp = heat * 0.44 + boil * 1.04 + front * 0.21 + rim * 0.18 - 0.51;
                let mut fc = mix(
                    [0.24, 0.02, 0.06],
                    [0.73, 0.12, 0.01],
                    smooth(0.04, 0.32, temp),
                );
                fc = mix(fc, [1.0, 0.46, 0.04], smooth(0.30, 0.55, temp));
                fc = mix(fc, [1.0, 0.86, 0.28], smooth(0.53, 0.78, temp));
                let spark = hash2(x as i32, y as i32 + (t * 24.0) as i32);
                fc = mix(
                    fc,
                    [1.0, 0.98, 0.87],
                    smooth(0.73, 0.91, temp).max(smooth(0.95, 0.999, spark) * heat),
                );
                let fc = hot.shade(fc, fire_cover, pattern, flow, fine, t);
                cover = cover.max(fire_cover);
                hurting[0] = (fc, f * f, keep(flame, 900.0));
            }
            let total = mild_weight + hurting.iter().map(|gas| gas.1).sum::<f32>();
            if total > 0.0 {
                let rest = (1.0 - hurting.iter().map(|gas| gas.2).sum::<f32>()) / total;
                let share = hurting.map(|(_, weight, keep)| keep + weight * rest);
                // Fire just hot enough to burn is dark. Among other gases it glows,
                // or it would only look like a shadow in them.
                hurting[0].0 = mix(hurting[0].0, [1.0, 0.46, 0.04], (1.0 - share[0]) * 0.7);
                // Patches that drift with the cloud, each in the color of one gas:
                // blended, fire and steam would be beige and name neither.
                let at = flow * 1.4 + Vec2::splat(5.3);
                let patch = 0.06 + 0.88 * smooth(0.1, 0.9, vnoise(at.x, at.y));
                let below = |edge: f32| smooth(patch - 0.06, patch + 0.06, edge);
                let flames = below(share[0]);
                let heavies = below(share[0] + share[1]);
                let milds = below(1.0 - share[2]);
                let mild_part = (milds - heavies) / mild_weight.max(f32::MIN_POSITIVE);
                let shared = std::array::from_fn(|i| {
                    hurting[0].0[i] * flames
                        + hurting[1].0[i] * (heavies - flames)
                        + mild[i] * mild_part
                        + hurting[2].0[i] * (1.0 - milds)
                });
                col = mix(col, shared, cover);
                alpha = alpha.max(cover);
            }
            if alpha < 0.01 {
                continue;
            }
            let o = idx * 4;
            let inv = 1.0 - alpha;
            px[o] = (f32::from(px[o]) * inv + col[0] * 255.0 * alpha).clamp(0.0, 255.0) as u8;
            px[o + 1] =
                (f32::from(px[o + 1]) * inv + col[1] * 255.0 * alpha).clamp(0.0, 255.0) as u8;
            px[o + 2] =
                (f32::from(px[o + 2]) * inv + col[2] * 255.0 * alpha).clamp(0.0, 255.0) as u8;
            px[o + 3] = 255;
        }
    }
    // Mirror the contact thresholds used for the cloud silhouette above.
    use sim::DamageKind::*;
    let mut kinds = Vec::new();
    for (i, look) in looks.iter().enumerate() {
        if !gas.cloud_contact(i).1 {
            continue;
        }
        if (gas.flame[i] >= 900 || gas.steam[i] >= 1100) && !kinds.contains(&Burn) {
            kinds.push(Burn);
        }
        if gas.brine[i] >= 900 {
            let kind = match look[1] {
                Flavor::Acid => Corrode,
                Flavor::Electricity => Shock,
                _ => Choke,
            };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    kinds
}

fn rgba(c: Color, alpha: f32) -> [u8; 4] {
    let mut s = c.to_srgba();
    s.alpha *= alpha;
    s.to_u8_array()
}

fn blend(dst: [u8; 4], src: [u8; 4], t: f32) -> [u8; 4] {
    let inv = 1.0 - t;
    [
        (f32::from(dst[0]) * inv + f32::from(src[0]) * t).round() as u8,
        (f32::from(dst[1]) * inv + f32::from(src[1]) * t).round() as u8,
        (f32::from(dst[2]) * inv + f32::from(src[2]) * t).round() as u8,
        255,
    ]
}

fn plot(px: &mut [u8], x: i32, y: i32, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= i32::from(W) || y >= i32::from(H) {
        return;
    }
    let o = (y as usize * usize::from(W) + x as usize) * 4;
    px[o..o + 4].copy_from_slice(&c);
}

fn plot_blend(px: &mut [u8], x: i32, y: i32, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= i32::from(W) || y >= i32::from(H) {
        return;
    }
    let o = (y as usize * usize::from(W) + x as usize) * 4;
    let a = f32::from(c[3]) / 255.0;
    let inv = 1.0 - a;
    px[o] = (f32::from(px[o]) * inv + f32::from(c[0]) * a).round() as u8;
    px[o + 1] = (f32::from(px[o + 1]) * inv + f32::from(c[1]) * a).round() as u8;
    px[o + 2] = (f32::from(px[o + 2]) * inv + f32::from(c[2]) * a).round() as u8;
    px[o + 3] = 255;
}

fn fill_rect(px: &mut [u8], x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
    for dy in 0..h {
        for dx in 0..w {
            plot_blend(px, x + dx, y + dy, c);
        }
    }
}

fn draw_ring(px: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 4]) {
    let steps = (r * 8).max(16);
    for i in 0..steps {
        let ang = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let x = cx + (ang.cos() * r as f32).round() as i32;
        let y = cy + (ang.sin() * r as f32).round() as i32;
        plot_blend(px, x, y, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hurting yourself is part of the game, so the cavern shows the path of a shot that falls
    /// back on its caster and says nothing about it.
    #[test]
    fn a_shot_straight_up_shows_its_guide_and_no_warning() {
        let cat = crate::play::real_catalog();
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut book = cat.tables.default_spellbook.clone();
        book.spells[0] = content::starter::recipe(&cat.tables, 0, "ball explosive").unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(&cat.tables, &book, 0);
        tb.last_aim = 16384;
        tb.last_power = 40;
        tb.refresh_guide();
        // The league's check still says this shot can hurt its caster.
        let sim = tb.sim.as_ref().unwrap();
        let mut path = ShotPreview::default();
        let risks = sim.guide_warnings(ArtificerId(0), 0, 16384, 40, 36, &mut path);
        assert!(!risks.unwrap().is_empty());
        assert!(!tb.preview.path.is_empty());
        for reduced in [false, true] {
            tb.reduced_flash = reduced;
            let guided = tb.render_rgba(&theme);
            let preview = std::mem::take(&mut tb.preview);
            let bare = tb.render_rgba(&theme);
            tb.preview = preview;
            let has = |frame: &[u8], ink: [u8; 4]| frame.chunks_exact(4).any(|p| p == ink);
            assert!(guided != bare, "the guide is drawn");
            for ink in [[255, 102, 69, 255], [228, 143, 93, 255]] {
                assert!(!has(&guided, ink), "a warning mark");
            }
            // The label sat along the top edge.
            let top = usize::from(W) * 13 * 4;
            assert!(
                !has(&guided[..top], [255, 249, 210, 255]),
                "a warning label"
            );
        }
    }

    #[test]
    fn spell_fx_render_composable_emitters_in_the_cavern() {
        use std::io::Write;
        let cat = crate::play::real_catalog();
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let capture = std::env::var_os("SPELL_FX_FRAMES").map(std::path::PathBuf::from);
        let mut frames = Vec::new();
        for (name, recipe, age) in [
            ("ball", "ball", 7),
            ("acid", "ball element:Acid trail", 7),
            ("dig", "ball dig element:Acid trail", 7),
            (
                "stack",
                "ball dig element:Acid trail bounce size_up size_up explosive range_up cooldown_up on_impact gas element:Acid duration_up",
                7,
            ),
            ("mine", "ball explosive range_up when_near line", 33),
            (
                "sticky",
                "ball straight sticky duration_up duration_up timed_fuse line",
                24,
            ),
            ("water", "liquid:Water range_up size_up size_up", 16),
            ("gas", "gas", 15),
            ("acid-mist", "gas element:Acid", 15),
            ("fuel", "gas element:Oil", 15),
            ("steam", "gas element:Water", 15),
            ("aether", "gas element:ArcaneFlux", 15),
            ("flame", "gas element:Fire", 15),
            ("frost", "gas element:Ice", 15),
            ("shock", "gas element:Electricity", 15),
            ("slime", "gas element:Slime", 15),
            ("hex", "gas element:HexOoze", 15),
            ("powder", "gas element:Gunpowder", 15),
            ("sulfur", "gas element:Brimstone", 15),
            ("snow", "gas element:Snow", 15),
            ("lava", "gas element:Lava", 15),
            ("brush", "brush:Ice size_up size_up", 4),
            ("line", "line", 3),
            ("bore", "line dig", 4),
            (
                "volt",
                "line dig element:Electricity size_up cooldown_up",
                4,
            ),
            ("break", "line shatter size_up", 4),
            ("turn", "ball transmute:Crystal element:Water", 7),
            ("charge", "ball shatter when_near ball", 7),
            ("cool", "ball explosive cooldown_up", 7),
            ("range", "ball range_up", 7),
            ("size", "ball size_up", 7),
            ("time", "ball black_hole duration_up", 7),
            ("rail", "ball straight", 7),
            ("heavy", "ball lob", 7),
            ("light", "ball weightless", 7),
            ("echo", "ball phase_step weightless pulse ball", 5),
            ("power", "ball power_up power_up", 7),
            ("force", "ball force_up force_up", 7),
            ("beat", "ball pulse ball", 7),
            ("inward", "line dig black_hole duration_up", 20),
            ("outward", "line dig repulsion duration_up", 20),
            ("repel", "ball repulsion", 7),
            (
                "burst",
                "ball element:Water pulse ball power_up force_up",
                7,
            ),
        ] {
            let mut book = cat.tables.default_spellbook.clone();
            book.spells[0].0 = recipe
                .split_whitespace()
                .map(|item| {
                    let (id, material) = item
                        .split_once(':')
                        .map_or((item, None), |(id, m)| (id, Some(cat.mat(m).unwrap())));
                    ModuleRef {
                        module: cat.module(id).unwrap(),
                        material,
                    }
                })
                .collect();
            let mut tb = LiveTestbox {
                caster: Some(stage::Caster::new(&ui::docs::SkinDoc::preset(0))),
                ..Default::default()
            };
            tb.reset(&cat.tables, &book, 0);
            assert!(tb.spell_valid, "{recipe}");
            tb.cast_now(tb.last_aim, tb.last_power);
            for _ in 1..age {
                tb.step_one_tick();
            }
            let pixels = tb.render_rgba(&theme);
            // The match mirrors the exact compiled layers the cavern draws,
            // including stacked effects and the armed mine's sensing radius.
            let sim = tb.sim.as_ref().unwrap();
            let expected: Vec<_> = sim.body_adornments().collect();
            let view = crate::scene::MatchView::new(1, sim, vec![book], None);
            let source = crate::scene::WorldSource::Match(Box::new(view));
            let mut mirrored = Vec::new();
            source.for_each_emitter(|tip| mirrored.push(tip));
            assert_eq!(mirrored, expected);
            if name == "stack" {
                let tip = mirrored.first().unwrap();
                assert!(tip.drill && tip.explosive && tip.trail);
                assert!(tip.bounces > 0 && tip.range_pct > 100 && tip.size_pct > 100);
            }
            if name == "mine" {
                assert!(mirrored.iter().any(|tip| tip.planted && tip.range > 22));
            }
            if name == "sticky" {
                assert!(
                    mirrored
                        .iter()
                        .any(|tip| tip.sticky && tip.contact.is_some())
                );
                assert!(tb.settle_until > SETTLE_TICKS + 600);
                assert_eq!(
                    sim.pending_fuses()
                        .next()
                        .map(|(_, left, total)| (left, total)),
                    Some((666, 690))
                );
                assert!(pixels.chunks_exact(4).any(|px| px == [245, 98, 147, 255]));
            }
            if recipe.starts_with("gas") {
                let tip = mirrored.first().copied().unwrap();
                let color = crate::elements::gas_tip(tip, sim.tables()).unwrap();
                assert_eq!(
                    color.tip, tb.element_rgb,
                    "{recipe} focus and plume disagree"
                );
                // Only sample the vapor itself. The wand and UI have their own accents.
                let mut overlay = vec![0; usize::from(W) * usize::from(H) * 4];
                let gas = sim.gas_snapshot().unwrap();
                draw_gas_overlay(&mut overlay, sim.cells(), sim.tables(), &gas);
                let visible = overlay
                    .chunks_exact(4)
                    .filter(|p| {
                        let [r, g, b] = [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
                        match name {
                            "gas" => r > 145 && (b - r).abs() < 24,
                            "frost" => g > r + 55 && b > g + 12,
                            "acid-mist" => g > r + 45 && g > b + 65,
                            "shock" => b > g + 50 && b > r + 50,
                            "slime" => g > r + 40 && b > r + 12,
                            "hex" => r > b + 20 && b > g + 35,
                            "powder" => r > b + 16 && g < 115,
                            "sulfur" => g > b + 80 && r > g,
                            "snow" => b > r + 18 && r > 90,
                            "lava" => r > 130 && g < r / 2,
                            "fuel" => b > r + 30 && r > g + 18,
                            "steam" => r > 110 && b > g + 6 && g > r + 6,
                            "aether" => g > r + 60 && b > r + 60,
                            "flame" => r > 120 && r > g + 70,
                            _ => false,
                        }
                    })
                    .count();
                assert!(visible >= 24, "{recipe} has only {visible} distinct pixels");
            }
            assert!(
                frames.iter().all(|prev| prev != &pixels),
                "indistinguishable effect for {name}"
            );
            if let Some(dir) = &capture {
                std::fs::File::create_new(dir.join(format!("{name}.rgba")))
                    .unwrap()
                    .write_all(&pixels)
                    .unwrap();
            }
            frames.push(pixels);
            tb.reduced_flash = true;
            let tick = tb.sim.as_ref().unwrap().tick_count();
            assert_eq!(
                tb.render_rgba(&theme).len(),
                usize::from(W) * usize::from(H) * 4
            );
            assert_eq!(tb.sim.as_ref().unwrap().tick_count(), tick);
        }
    }

    #[test]
    fn saved_wardrobe_changes_the_practice_pixels_without_recasting() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let mut tb = LiveTestbox::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        tb.update(&shell.model, None, 0.05, &theme, &mut images);
        let pixels = tb.render_rgba(&theme);
        let hash = tb.sim.as_mut().unwrap().state_hash();
        let tick = tb.ticks_since_fire;
        let changed = ui::docs::SkinDoc::preset(3);
        shell.act(UiAction::Loaded {
            key: ui::model::keys::SKIN.into(),
            bytes: Some(changed.to_bytes()),
        });
        tb.update(&shell.model, None, 0., &theme, &mut images);
        assert!(tb.caster.as_ref().unwrap().matches(&changed));
        assert_ne!(tick, 0);
        assert_eq!(tick, tb.ticks_since_fire);
        assert!(pixels != tb.render_rgba(&theme));
        assert_eq!(tb.sim.as_mut().unwrap().state_hash(), hash);
    }

    #[test]
    fn long_effects_finish_in_practice_without_a_trigger() {
        let cat = crate::play::real_catalog();
        for root in ["line black_hole", "line volcano", "gas"] {
            let mut book = cat.tables.default_spellbook.clone();
            let recipe = format!("{root} duration_up duration_up");
            book.spells[0] = content::starter::recipe(&cat.tables, 0, &recipe).unwrap();
            let mut tb = LiveTestbox::default();
            tb.reset(&cat.tables, &book, 0);
            tb.cast_now(tb.last_aim, tb.last_power);
            let sim = tb.sim.as_ref().unwrap();
            assert!(sim.pending_triggers().next().is_none());
            assert!(sim.pending_fuses().next().is_none());
            if root != "gas" {
                assert_eq!(sim.active_phenomena().next().unwrap().total, 900);
            }
            // Respect the same sleep gate as update(). Without the field
            // clock a long effect would be left frozen on screen at tick 360.
            while tb.ticks_since_fire < tb.settle_until && tb.ticks_since_fire < 1500 {
                tb.step_one_tick();
            }
            let lifetime = if root == "gas" { 600 } else { 900 };
            assert!(
                tb.ticks_since_fire >= lifetime,
                "{recipe} went to sleep at {}",
                tb.ticks_since_fire
            );
            assert!(tb.ticks_since_fire < 1500, "{recipe} never settled");
            assert!(tb.sim.as_ref().unwrap().active_phenomena().next().is_none());
            assert_eq!(tb.sim.as_ref().unwrap().plume_sustain_left(), None);
        }
    }

    #[test]
    fn preview_sums_the_blast_and_later_acid_then_counts_from_the_next_shot() {
        let cat = crate::play::real_catalog();
        let t = &cat.tables;
        let mut book = t.default_spellbook.clone();
        book.spells[0] =
            content::starter::recipe(t, 0, "ball on_impact liquid:Acid explosive").unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        tb.cast_now(tb.last_aim, tb.last_power);
        let mut hits = Vec::new();
        for _ in 0..SETTLE_TICKS {
            let before = tb.dummy_hp;
            tb.step_one_tick();
            if before > tb.dummy_hp {
                hits.push(before - tb.dummy_hp);
                assert_eq!(
                    tb.status(),
                    format!("Since this shot: {}", DUMMY_HP - tb.dummy_hp)
                );
            }
        }
        assert!(hits.len() > 1 && tb.dummy_hp > 0, "{hits:?}");
        let hp = tb.dummy_hp;
        let tick = tb.sim.as_ref().unwrap().tick_count();
        tb.fire_at(t, &book, 0, 118, 82);
        assert_eq!(tb.sim.as_ref().unwrap().tick_count(), tick + 1);
        assert_eq!(tb.shot.as_ref().unwrap().start_hp, hp);
        for _ in 0..SETTLE_TICKS {
            tb.step_one_tick();
        }
        assert!(tb.dummy_hp < hp);
        assert_eq!(
            tb.status(),
            format!("Since this shot: {}", hp - tb.dummy_hp)
        );

        // Same shortcut, different runes. The opening cast after the
        // edit must have a fresh dummy even if an old pool was active.
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let (draft, slot) = shell.model.forge_preview();
        assert_eq!(slot, 0);
        assert_ne!(draft.spells[0], book.spells[0]);
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        tb.update(&shell.model, None, 0., &theme, &mut images);
        assert_eq!(tb.shot.as_ref().unwrap().start_hp, DUMMY_HP);
        assert_eq!(tb.dummy_hp, DUMMY_HP);
        assert!(tb.sim.as_ref().unwrap().tick_count() < tick);
    }

    #[test]
    fn a_live_trap_is_waiting_but_an_old_one_cannot_answer_for_a_new_shot() {
        let cat = crate::play::real_catalog();
        let t = &cat.tables;
        let mut book = t.default_spellbook.clone();
        book.spells[0] = content::starter::recipe(t, 0, "ball when_near gas explosive").unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        tb.fire_at(t, &book, 0, 66, 92);
        // Hold the dummy still to inspect the armed sensor.
        for _ in 0..45 {
            tb.step_sim_only(TickInput::default());
        }
        assert_eq!(tb.status(), "Lying in wait");
        tb.fire_at(t, &book, 0, 110, 30);
        assert_eq!(tb.status(), "No damage yet");
        tb.reset(t, &book, 0);
        assert_eq!(tb.status(), "Click to fire");
        book.spells[0] = content::starter::recipe(t, 0, "gas").unwrap();
        tb.reset(t, &book, 0);
        tb.cast_now(tb.last_aim, tb.last_power);
        for _ in 0..SETTLE_TICKS {
            tb.step_one_tick();
        }
        assert_eq!(tb.status(), "No damage");
    }

    #[test]
    fn only_the_opening_preview_trades_a_pending_result_for_a_cast_hint() {
        let mut tb = LiveTestbox {
            opening_preview: true,
            status: "No damage yet".into(),
            ..default()
        };
        assert_eq!(tb.status(), "Click to fire");
        tb.status = "Since this shot: 14".into();
        assert_eq!(tb.status(), "Since this shot: 14");
        tb.opening_preview = false;
        tb.status = "No damage yet".into();
        assert_eq!(tb.status(), "No damage yet");
    }

    #[test]
    fn live_testbox_fires_at_dummy_and_resets_cleanly() {
        let cat = crate::play::real_catalog();
        let tables = &cat.tables;
        let book = &cat.presets[0]; // Ignis
        let mut tb = LiveTestbox::default();
        tb.reset(tables, book, 0);
        tb.cast_now(tb.last_aim, tb.last_power);
        assert!(tb.spell_valid);
        assert!(tb.sim.is_some());
        assert_eq!(tb.sim.as_ref().unwrap().artificers().len(), 2);

        // Step forward so the opening shot flies across the cavern and hits/interacts.
        let mut saw_body_or_event = false;
        for _ in 0..90 {
            tb.step_one_tick();
            if !tb.trails.is_empty() || !tb.rings.is_empty() || tb.dummy_hp < DUMMY_HP {
                saw_body_or_event = true;
            }
        }
        assert!(
            saw_body_or_event,
            "expected live testbox shot to spawn projectiles/events"
        );

        // Manual click aims and fires cleanly, then reset restores 200 HP dummy.
        tb.fire_at(tables, book, 0, 118, 82);
        assert!(tb.sim.is_some());
        tb.reset(tables, book, 0);
        assert_eq!(tb.dummy_hp, DUMMY_HP);
        assert!(tb.shot.is_none());
    }

    #[test]
    fn testbox_real_tap_changes_pixels_and_reset_waits_for_input() {
        use crate::play::Mode;
        use ui::{UiAction, ids};

        let mut shell = super::super::core::new_shell(Mode::Real, false);
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let mut tb = LiveTestbox::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let pixels = |tb: &LiveTestbox, images: &Assets<Image>| {
            images
                .get(tb.image().unwrap().id())
                .unwrap()
                .data
                .clone()
                .unwrap()
        };
        assert!(tb.update(&shell.model, None, 0.0, &theme, &mut images));
        let first = pixels(&tb, &images);
        assert_eq!(tb.ticks_since_fire, 0);
        shell.act(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("bounce").unwrap(),
        ));
        tb.update(&shell.model, None, 0.05, &theme, &mut images);
        assert!(tb.spell_valid);
        assert!(first != pixels(&tb, &images));
        shell.act(UiAction::Click(ids::BTN_CRAFT_TESTBOX_RESET.id()));
        let reset = shell.sim.preview_op.take();
        assert!(matches!(reset, Some(ui::TestboxOp::Reset)));
        tb.update(&shell.model, reset, 0.05, &theme, &mut images);
        let clean = pixels(&tb, &images);
        let tick = tb.sim.as_ref().unwrap().tick_count();
        tb.update(&shell.model, None, 0.05, &theme, &mut images);
        assert_eq!(tb.sim.as_ref().unwrap().tick_count(), tick);
        shell.act(UiAction::Canvas {
            id: ids::CANVAS_CRAFT_TESTBOX.id(),
            op: ui::CanvasOp::ClickAt { x: 115, y: 80 },
        });
        let fire = shell.sim.preview_op.take();
        assert!(matches!(fire, Some(ui::TestboxOp::Fire { .. })));
        tb.update(&shell.model, fire, 0.05, &theme, &mut images);
        assert!(clean != pixels(&tb, &images));
    }

    #[test]
    fn testbox_reduced_flash_waits_for_manual_cast() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Key("Escape".into()));
        for id in [
            ids::BTN_TITLE_SETTINGS,
            ids::TAB_SETTINGS_A11Y,
            ids::TOGGLE_SETTINGS_REDUCED_FLASH,
            ids::BTN_SETTINGS_CLOSE,
            ids::STATION_HUB_CRAFTING,
        ] {
            shell.act(UiAction::Click(id.id()));
        }
        assert!(shell.model.settings().reduced_flash);
        let mut tb = LiveTestbox::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        tb.update(&shell.model, None, 0.05, &theme, &mut images);
        assert!(tb.spell_valid);
        assert_eq!(tb.ticks_since_fire, SETTLE_TICKS);
        shell.act(UiAction::Canvas {
            id: ids::CANVAS_CRAFT_TESTBOX.id(),
            op: ui::CanvasOp::ClickAt { x: 118, y: 83 },
        });
        tb.update(
            &shell.model,
            shell.sim.preview_op.take(),
            0.05,
            &theme,
            &mut images,
        );
        assert!(tb.ticks_since_fire < SETTLE_TICKS);
        for _ in 0..90 {
            tb.step_one_tick();
            assert!(tb.rings.is_empty());
            assert_eq!(tb.dummy_flash, 0);
        }
    }

    #[test]
    fn mixed_flasks_share_a_delivery_but_keep_distinct_materials() {
        let cat = crate::play::real_catalog();
        let t = &cat.tables;
        let mut book = cat.presets[0].clone();
        let module = |name| t.modules.iter().position(|m| m.id == name).unwrap() as u8;
        let oil = mat_id(t, "Oil", MatId::AIR);
        let water = mat_id(t, "Water", MatId::AIR);
        book.spells[0] = SpellRef(vec![
            ModuleRef {
                module: module("twin_fork"),
                material: None,
            },
            ModuleRef {
                module: module("flask"),
                material: Some(oil),
            },
            ModuleRef {
                module: module("flask"),
                material: Some(water),
            },
        ]);
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        tb.cast_now(0, 90);
        let sim = tb.sim.as_mut().unwrap();
        let ids = sim.bodies();
        assert_eq!(ids.len(), 2);
        let before = sim.state_hash();
        assert_eq!(
            sim.body_materials().collect::<Vec<_>>(),
            [(ids[0].id, oil), (ids[1].id, water)]
        );
        assert_eq!(sim.state_hash(), before);
    }

    #[test]
    fn practice_taps_follow_the_same_vertical_axis_as_the_match() {
        let cat = crate::play::real_catalog();
        let tables = &cat.tables;
        let mut book = tables.default_spellbook.clone();
        let mut tb = LiveTestbox::default();
        for name in ["spark_bolt", "lobbed_bomb", "canister"] {
            let module = tables.modules.iter().position(|m| m.id == name).unwrap() as u8;
            book.spells[0] = SpellRef(vec![ModuleRef {
                module,
                material: None,
            }]);
            tb.reset(tables, &book, 0);
            let y = tb.sim.as_ref().unwrap().artificers()[0].pos.y;
            for target in [y - 46, y + 28] {
                let (aim, power) = tb.aim_toward_point(118, target);
                let mut preview = ShotPreview::default();
                tb.sim
                    .as_ref()
                    .unwrap()
                    .preview_shot(ArtificerId(0), 0, aim, power, 20, &mut preview)
                    .unwrap();
                let dy = preview.path.first().unwrap().y - y;
                assert_eq!(dy.signum(), (target - y).signum(), "{name} toward {target}");
            }
            tb.cast_now(tb.last_aim, tb.last_power);
            for _ in 0..70 {
                tb.step_one_tick();
            }
            println!("{name} at rest, dummy hp {}", tb.dummy_hp);
            if name != "canister" {
                assert!(tb.dummy_hp < DUMMY_HP, "default {name} missed the dummy");
            }
        }
    }

    #[test]
    fn examples_respect_reduced_flash_and_run_only_the_chosen_row() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Key("Escape".into()));
        for id in [
            ids::BTN_TITLE_SETTINGS,
            ids::TAB_SETTINGS_A11Y,
            ids::TOGGLE_SETTINGS_REDUCED_FLASH,
            ids::BTN_SETTINGS_CLOSE,
            ids::STATION_HUB_CRAFTING,
            ids::BTN_CRAFT_COMBOS,
        ] {
            shell.act(UiAction::Click(id.id()));
        }
        let mut tb = LiveTestbox::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        tb.update(&shell.model, None, 0.01, &theme, &mut images);
        assert_eq!(tb.ticks_since_fire, SETTLE_TICKS);
        shell.act(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        tb.update(&shell.model, None, 0.01, &theme, &mut images);
        assert_eq!(tb.ticks_since_fire, SETTLE_TICKS);
        for _ in 0..2 {
            shell.act(UiAction::Click(ids::BTN_COMBO_B.id()));
            tb.update(
                &shell.model,
                shell.sim.preview_op.take(),
                0.,
                &theme,
                &mut images,
            );
            assert_eq!(tb.ticks_since_fire, 0);
            assert_eq!(tb.sim.as_ref().unwrap().bodies().len(), 1);
            for _ in 0..90 {
                tb.step_one_tick();
                assert!(tb.rings.is_empty());
            }
        }
    }

    #[test]
    fn each_dig_emitter_removes_stone_from_the_practice_slab() {
        let cat = crate::play::real_catalog();
        let t = &cat.tables;
        let stone = mat_id(t, "Stone", MatId::AIR);
        let remaining = |tb: &LiveTestbox| {
            tb.sim
                .as_ref()
                .unwrap()
                .cells()
                .chunks_exact(usize::from(W))
                .take(usize::from(FLOOR_Y))
                .skip(72)
                .flat_map(|row| &row[44..=54])
                .filter(|cell| cell.mat == stone)
                .count()
        };
        let mut book = t.default_spellbook.clone();
        for emitter in ["ball", "line", "brush:Ice", "gas", "liquid:Water"] {
            book.spells[0] = content::starter::recipe(t, 0, &format!("{emitter} dig")).unwrap();
            let mut tb = LiveTestbox::default();
            tb.reset(t, &book, 0);
            assert_eq!(remaining(&tb), 220, "missing slab for {emitter}");
            tb.cast_now(tb.last_aim, tb.last_power);
            for _ in 0..100 {
                tb.step_one_tick();
            }
            assert!(remaining(&tb) < 220, "{emitter} missed the slab");
        }
        book.spells[0] = content::starter::recipe(t, 0, "ball dig sticky").unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        assert_eq!(remaining(&tb), 0, "Idle Dig changed the practice scene");
    }

    #[test]
    fn drill_comparisons_keep_the_slab_and_dummy_in_both_orders() {
        let cat = crate::play::real_catalog();
        let tables = &cat.tables;
        let mut book = cat.presets[0].clone();
        let module = |name| ModuleRef {
            module: tables.modules.iter().position(|m| m.id == name).unwrap() as u8,
            material: None,
        };
        book.spells[0] = SpellRef(vec![module("spark_bolt"), module("tunnel_drill")]);
        let mut tb = LiveTestbox {
            comparison: Some(Comparison {
                launch: (4, 90),
                short_range: true,
                knockback_room: false,
            }),
            ..default()
        };
        let stone = mat_id(tables, "Stone", MatId::AIR);
        assert_ne!(stone, MatId::AIR);
        for _ in 0..2 {
            tb.reset(tables, &book, 0);
            let sim = tb.sim.as_ref().unwrap();
            assert_eq!(sim.artificers()[1].pos.x, 68);
            assert_eq!(sim.cells()[80 * usize::from(W) + 49].mat, stone);
            book.spells[0].0.reverse();
        }
        tb.comparison = None;
        tb.reset(tables, &book, 0);
        let sim = tb.sim.as_ref().unwrap();
        assert_eq!(sim.artificers()[1].pos.x, i32::from(DUMMY_X));
        assert_eq!(sim.cells()[80 * usize::from(W) + 49].mat, MatId::AIR);
    }

    #[test]
    fn linked_drill_uses_one_range_for_both_rows() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::TrySpell("#spell=1.tunnel_drill".into()));
        let start = Comparison::for_model(&shell.model).unwrap();
        assert!(start.short_range);
        shell.act(UiAction::Click(ids::BTN_COMBO_B.id()));
        assert_eq!(Comparison::for_model(&shell.model), Some(start));
        let (local, slot) = shell.model.forge_preview();
        assert_ne!(
            primary_delivery_kind(&shell.model.catalog().tables, local, slot),
            Some(DeliveryKind::Drill)
        );
    }

    #[test]
    fn a_warp_draft_offers_a_landing_without_overriding_manual_aim() {
        let t = &crate::play::real_catalog().tables;
        let mut book = t.default_spellbook.clone();
        // Straight removes the Ball's drop, so a manual shot at the
        // dummy is a real impact even at the far end of the cavern.
        book.spells[0] = content::starter::recipe(t, 0, "ball straight warp").unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        let standard = crate::input::angle_of(Vec2::new(1.0, 0.026));
        let ordinary = tb
            .sim
            .as_ref()
            .unwrap()
            .warp_guide(ArtificerId(0), 0, standard, 88, None);
        assert!(
            ordinary.unwrap().centre.is_none(),
            "the initial aim is blocked"
        );
        let guide = tb.sim.as_ref().unwrap().warp_guide(
            ArtificerId(0),
            0,
            tb.last_aim,
            tb.last_power,
            None,
        );
        assert!(guide.unwrap().centre.is_some());
        let target = tb.sim.as_ref().unwrap().artificers()[1].pos;
        let aimed = tb.aim_toward_point(target.x, target.y);
        tb.fire_at(t, &book, 0, target.x, target.y);
        assert_eq!((tb.last_aim, tb.last_power), aimed);
        for _ in 0..90 {
            tb.step_one_tick();
            if let Some((_, arrival, _)) = tb.sim.as_ref().unwrap().recent_warps().next() {
                assert!(
                    arrival.centre.is_none(),
                    "the dummy should block a direct shot"
                );
                return;
            }
        }
        panic!("missing Warp result");
    }

    #[test]
    fn shared_warp_and_lift_lands_on_clear_ground_and_rises_on_first_play() {
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::TrySpell(
            "#spell=1.ball.warp.on_impact.gas.carry".into(),
        ));
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut tb = LiveTestbox::default();
        tb.update(
            &shell.model,
            shell.sim.preview_op.take(),
            0.,
            &theme,
            &mut images,
        );
        let origin = tb.sim.as_ref().unwrap().artificers()[0].pos;
        let mut landing = None;
        let mut rise = 0;
        for _ in 0..100 {
            tb.step_one_tick();
            let sim = tb.sim.as_ref().unwrap();
            if let Some((_, arrival, _)) = sim.recent_warps().next() {
                landing = Some(
                    arrival
                        .centre
                        .expect("the first shot must miss the dummy and land"),
                );
            }
            if let Some(centre) = landing {
                let pos = sim.artificers()[0].pos;
                rise = rise.max(centre.y - pos.y);
            }
        }
        let placed = landing.expect("the shared comparison must fire");
        assert!(placed.x > origin.x + 15, "a remote landing at {placed:?}");
        assert!(rise >= 4, "the cloud must lift the caster, rose {rise}px");
    }

    #[test]
    fn custom_pair_fires_the_actual_unsaved_spell_and_preserves_aim() {
        use ui::{TestboxOp, UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        shell.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        shell.act(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        for id in ["ball", "ball", "split"] {
            shell.act(UiAction::Click(ids::CARD_CRAFT_RUNE.named(id).unwrap()));
        }
        shell.act(UiAction::Select {
            id: ids::SELECT_CRAFT_MAT_PARAM.id(),
            option: "split".into(),
        });
        shell.act(UiAction::Click(ids::BTN_CRAFT_TUNE_UP.id()));
        let (book, slot) = shell.model.forge_preview();
        let original = book.clone();
        shell.act(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        shell.act(UiAction::Click(ids::BTN_COMBO_MINE.id()));
        assert!(shell.model.combo().unwrap().personal);
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut tb = LiveTestbox::default();
        tb.update(&shell.model, None, 0., &theme, &mut images);
        // The fan follows one emitter. Reordering changes which Ball
        // gets three rays, while its companion always keeps its own ray.
        assert_eq!(tb.sim.as_ref().unwrap().bodies().len(), 4);
        let op = TestboxOp::Fire {
            spellbook: Box::new(shell.model.forge_preview().0.clone()),
            slot,
            x: 107,
            y: 32,
        };
        tb.update(&shell.model, Some(op), 0., &theme, &mut images);
        let aim = (tb.last_aim, tb.last_power);
        let clean = tb.sim.as_mut().unwrap().state_hash();
        for (key, expected) in [(ids::BTN_COMBO_A, [1, 3]), (ids::BTN_COMBO_B, [3, 1])] {
            for _ in 0..55 {
                tb.step_one_tick();
            }
            shell.act(UiAction::Click(key.id()));
            tb.update(
                &shell.model,
                shell.sim.preview_op.take(),
                0.,
                &theme,
                &mut images,
            );
            let (book, active) = shell.model.forge_preview();
            let rail = &book.slot(active).unwrap().0.0;
            let counts = sim::spell_shot_counts(&shell.model.catalog().tables, rail);
            let launches: Vec<_> = counts.into_iter().filter(|&n| n > 0).collect();
            assert_eq!(launches, expected);
            assert_eq!(tb.sim.as_ref().unwrap().bodies().len(), 4);
            assert_eq!((tb.last_aim, tb.last_power), aim);
        }
        assert_eq!(tb.sim.as_mut().unwrap().state_hash(), clean);
        shell.act(UiAction::Click(ids::BTN_COMBO_BACK.id()));
        assert_eq!(*shell.model.forge_preview().0, original);
    }

    /// Compare the rendered cavern only, so a different name, price or
    /// selected card cannot make two identical shots pass.
    #[test]
    fn the_first_swap_looks_different_on_every_starter_shortcut() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut weak = Vec::new();
        for book in 0..shell.model.catalog().presets.len() as u16 {
            shell.act(UiAction::Click(ids::TAB_CRAFT_BOOK.at(book).unwrap()));
            for slot in 0..sim::SLOTS as u16 {
                shell.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(slot).unwrap()));
                let mut tb = LiveTestbox::default();
                tb.update(
                    &shell.model,
                    shell.sim.preview_op.take(),
                    0.,
                    &theme,
                    &mut images,
                );
                let source = shell.model.forge_preview().0.name.clone();
                shell.act(UiAction::Click(ids::BTN_CRAFT_TRY_SWAP.id()));
                let offer = shell.model.combo().unwrap().recipes[1]
                    .iter()
                    .map(|g| g.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut draw = |model: &ui::UiModel, op| {
                    tb.update(model, op, 0., &theme, &mut images);
                    assert!(tb.spell_valid);
                    assert!(tb.events.iter().any(|e| matches!(e, SimEvent::Cast { .. })));
                    let mut frames = Vec::new();
                    for tick in 1..=120 {
                        tb.step_one_tick();
                        if [2, 5, 10, 15, 20, 30, 45, 60, 90, 120].contains(&tick) {
                            frames.push(tb.render_rgba(&theme));
                        }
                    }
                    (tb.last_aim, tb.last_power, frames)
                };
                let (aim, power, b) = draw(&shell.model, shell.sim.preview_op.take());
                shell.act(UiAction::Click(ids::BTN_COMBO_A.id()));
                let (a_aim, a_power, a) = draw(&shell.model, shell.sim.preview_op.take());
                assert_eq!((aim, power), (a_aim, a_power));
                let changes: Vec<_> = a
                    .iter()
                    .zip(&b)
                    .map(|(a, b)| {
                        a.chunks_exact(4)
                            .zip(b.chunks_exact(4))
                            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) >= 48))
                            .count()
                    })
                    .collect();
                println!("SWAP {source} {} {changes:?} {offer}", slot + 1);
                // Two samples at or beyond half a second must show more
                // than a few differently coloured pixels on the way out.
                if changes[5..].iter().filter(|&&n| n >= 32).count() < 2 {
                    weak.push((source, slot + 1, offer));
                }
                shell.act(UiAction::Click(ids::BTN_COMBO_BACK.id()));
            }
        }
        assert!(weak.is_empty(), "indistinguishable starter swaps: {weak:?}");
    }

    #[test]
    fn emitter_lessons_fire_two_distinct_casts_from_the_same_aim() {
        use ui::{UiAction, ids};
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        shell.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        let original = shell.model.forge_preview().0.clone();
        shell.act(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut tb = LiveTestbox::default();
        // Optional visual QA. Capture the real cavern framebuffer, one
        // RGBA frame per tick, for side-by-side scrubbing of both orders.
        // The directory must already exist. Never overwrite an older run.
        use std::io::Write;
        let capture = std::env::var_os("SPELL_PAIR_FRAMES").map(std::path::PathBuf::from);
        let mut seen = std::collections::BTreeSet::new();
        // Check the initial body counts for the first four delivery lessons.
        // Compare actual rendered frames for every lesson, including delayed releases.
        let launch_counts = [[0, 1], [1, 1], [2, 1], [2, 1]];
        let choices = shell.model.options(&ids::SELECT_COMBO_LESSON.id());
        assert_eq!(choices.len(), 27);
        for (index, (title, enabled)) in choices.into_iter().enumerate() {
            let pair = shell.model.combo().unwrap().clone();
            assert!(enabled);
            assert_eq!(pair.title, title);
            let mut stats = Vec::new();
            assert!(
                seen.insert(pair.title.clone()),
                "repeated lesson {}",
                pair.title
            );
            let mut bag = Vec::new();
            let mut traces = Vec::new();
            let mut launches = Vec::new();
            for (side, id) in [ids::BTN_COMBO_A, ids::BTN_COMBO_B].into_iter().enumerate() {
                shell.act(UiAction::Click(id.id()));
                let (book, slot) = shell.model.forge_preview();
                assert_eq!(slot, 6);
                let rail = &book.slot(slot).unwrap().0.0;
                let mut ingredients = rail
                    .iter()
                    .map(|r| (r.module, r.material.map(|m| m.0)))
                    .collect::<Vec<_>>();
                ingredients.sort();
                let targets = sim::rune_targets(t, rail);
                assert!(targets.iter().take(rail.len()).all(Option::is_some));
                if side == 0 {
                    bag = ingredients;
                } else if pair.title == "Move Split" {
                    assert_eq!(ingredients, bag);
                }
                assert_eq!(shell.sim.preview_op, Some(ui::TestboxOp::Retry));
                tb.update(
                    &shell.model,
                    shell.sim.preview_op.take(),
                    0.,
                    &theme,
                    &mut images,
                );
                launches.push((tb.last_aim, tb.last_power));
                assert!(tb.spell_valid);
                assert!(tb.events.iter().any(|e| matches!(e, SimEvent::Cast { .. })));
                if let Some(counts) = launch_counts.get(index) {
                    assert_eq!(
                        tb.sim.as_ref().unwrap().bodies().len(),
                        counts[side],
                        "{} {}",
                        pair.title,
                        side
                    );
                }
                if pair.title == "Ball speed" {
                    let fired = tb.sim.as_ref().unwrap();
                    assert_eq!(fired.bodies().is_empty(), side == 1);
                    assert_eq!(
                        fired.recent_ball_traces().any(|l| l.contact && l.launch),
                        side == 1
                    );
                    if side == 1 {
                        assert!(tb.dummy_hp < DUMMY_HP);
                    }
                }
                let mut frames = Vec::new();
                let mut stream = capture.as_ref().map(|dir| {
                    let file =
                        std::fs::File::create_new(dir.join(format!("pair-{index}-{side}.rgba")))
                            .unwrap();
                    let mut stream = std::io::BufWriter::new(file);
                    stream.write_all(&tb.render_rgba(&theme)).unwrap();
                    stream
                });
                let mut max_material = 0;
                let mut first_water = None;
                let material = mat_id(t, "Water", MatId::AIR);
                let end = match pair.title.as_str() {
                    "On expiry" | "Longer fuse" | "Hold the vortex" => 360,
                    _ => 140,
                };
                for tick in 1..=end {
                    tb.step_one_tick();
                    if let Some(writer) = &mut stream {
                        writer.write_all(&tb.render_rgba(&theme)).unwrap();
                    }
                    if [4, 12, 25, 34, 52, 90, 140, 290, 318, 337, 360].contains(&tick) {
                        frames.push(tb.render_rgba(&theme));
                        let cells = tb.sim.as_ref().unwrap().cells();
                        let water = cells.iter().filter(|c| c.mat == material).count();
                        max_material = max_material.max(water);
                        if water > 0 {
                            first_water.get_or_insert(tick);
                        }
                    }
                }
                println!(
                    "{} {side}   peak material cells {max_material}   dummy hp {}",
                    pair.title, tb.dummy_hp
                );
                if pair.title == "Move Split" {
                    assert!(max_material > 0, "{} {side} lacks its material", pair.title);
                }
                if matches!(pair.title.as_str(), "Set a trap" | "Longer fuse") {
                    let expected = match (pair.title.as_str(), side) {
                        ("Set a trap", 0) => 1..=25,
                        ("Set a trap", _) => 60..=90,
                        (_, 0) => 30..=52,
                        (_, _) => 330..=360,
                    };
                    assert!(
                        first_water.is_some_and(|tick| expected.contains(&tick)),
                        "{} {side} first showed water at {first_water:?}",
                        pair.title
                    );
                }
                if pair.title == "Build or carve" {
                    let cells = tb.sim.as_ref().unwrap().cells();
                    let slab = cells
                        .chunks_exact(usize::from(W))
                        .take(usize::from(FLOOR_Y))
                        .skip(72)
                        .flat_map(|row| &row[44..=54]);
                    let stone = mat_id(t, "Stone", MatId::AIR);
                    let remaining = slab.filter(|c| c.mat == stone).count();
                    if side == 0 {
                        let ice = mat_id(t, "Ice", MatId::AIR);
                        assert!(remaining > 0, "the painted bridge needs the same slab");
                        assert!(cells.iter().any(|c| c.mat == ice));
                    } else {
                        assert!((1..220).contains(&remaining), "Dig must carve the slab");
                    }
                }
                let world = tb.sim.as_ref().unwrap();
                if pair.title == "Power or Force" {
                    stats.push((tb.dummy_hp, world.artificers()[1].pos.x));
                }
                if pair.title == "Range or Size" {
                    let ice = mat_id(t, "Ice", MatId::AIR);
                    let tiles: Vec<_> = world
                        .cells()
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.mat == ice)
                        .map(|(i, _)| i % usize::from(W))
                        .collect();
                    let far = *tiles.iter().max().expect("visible bridge");
                    let width = tiles.iter().filter(|&&x| x == 55).count();
                    stats.push((width as u16, far as i32));
                }
                if let Some(mut writer) = stream {
                    writer.flush().unwrap();
                }
                traces.push(frames);
            }
            if pair.title == "Power or Force" {
                assert!(
                    stats[0].0 < stats[1].0 && stats[0].1 < stats[1].1,
                    "target hp and position {stats:?}"
                );
            } else if pair.title == "Range or Size" {
                assert!(
                    stats[0].0 < stats[1].0 && stats[0].1 > stats[1].1,
                    "width and length {stats:?}"
                );
            }
            assert_eq!(launches[0], launches[1]);
            assert!(traces[0] != traces[1], "{} looks identical", pair.title);
            shell.act(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        }
        assert_eq!(shell.model.combo().unwrap().title, "Through the wall");
        shell.act(UiAction::Click(ids::BTN_COMBO_BACK.id()));
        assert_eq!(shell.model.forge_preview().0, &original);
    }

    /// Films any list of spells in the practice cavern for a visual review.
    /// Each `SPELL_SHEET` line is `name|recipe|degrees|power|flash|ticks`, where
    /// `-` keeps the default aim, `flash` is `full` or `reduced` and ticks are
    /// comma separated. `SPELL_SHEET_FRAMES` must be an existing directory. Each
    /// cast writes its 160 x 120 RGBA frames in order to `name.rgba`.
    #[test]
    #[ignore = "needs SPELL_SHEET and SPELL_SHEET_FRAMES"]
    fn spell_sheet_films_a_recipe_list_in_the_cavern() {
        let list = std::fs::read_to_string(std::env::var_os("SPELL_SHEET").unwrap()).unwrap();
        let dir = std::path::PathBuf::from(std::env::var_os("SPELL_SHEET_FRAMES").unwrap());
        let cat = crate::play::real_catalog();
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        for line in list.lines().filter(|l| !l.trim().is_empty()) {
            let part: Vec<_> = line.split('|').map(str::trim).collect();
            let [name, recipe, degrees, power, flash, ticks] = part[..] else {
                panic!("expected six fields: {line}");
            };
            let mut book = cat.tables.default_spellbook.clone();
            book.spells[0].0 = recipe
                .split_whitespace()
                .map(|item| {
                    let (id, material) = item
                        .split_once(':')
                        .map_or((item, None), |(id, m)| (id, Some(cat.mat(m).unwrap())));
                    ModuleRef {
                        module: cat.module(id).unwrap(),
                        material,
                    }
                })
                .collect();
            let mut tb = LiveTestbox {
                caster: Some(stage::Caster::new(&ui::docs::SkinDoc::preset(0))),
                reduced_flash: flash == "reduced",
                ..Default::default()
            };
            tb.reset(&cat.tables, &book, 0);
            assert!(tb.spell_valid, "{recipe}");
            if degrees != "-" {
                let degrees: i32 = degrees.parse().unwrap();
                tb.last_aim = (degrees.rem_euclid(360) * 65536 / 360) as u16;
            }
            if power != "-" {
                tb.last_power = power.parse().unwrap();
            }
            tb.cast_now(tb.last_aim, tb.last_power);
            let mut now = 1;
            let mut frames = Vec::new();
            for tick in ticks.split(',').map(|t| t.trim().parse::<u32>().unwrap()) {
                while now < tick {
                    tb.step_one_tick();
                    now += 1;
                }
                frames.extend(tb.render_rgba(&theme));
            }
            std::fs::write(dir.join(format!("{name}.rgba")), frames).unwrap();
        }
    }

    #[test]
    fn testbox_all_starter_slots_fire_in_isolation() {
        let cat = crate::play::real_catalog();
        for book in &cat.presets {
            for slot in 0..sim::SLOTS as u8 {
                let mut tb = LiveTestbox::default();
                tb.reset(&cat.tables, book, slot);
                assert!(tb.spell_valid, "{} slot {slot}", book.name);
                tb.cast_now(tb.last_aim, tb.last_power);
                assert!(
                    tb.events.iter().any(|e| matches!(e, SimEvent::Cast { .. })),
                    "{} slot {slot}",
                    book.name
                );
            }
        }
    }

    /// Leaning clouds of one Element, each with a second gas along one side. The
    /// Element has drifted two cells into the other gas, which is the thicker.
    fn mixed_clouds(t: &Tables, name: &str, other: &str, tick: u32) -> sim::GasSnapshot {
        let (w, h) = (usize::from(sim::GAS_W), usize::from(sim::GAS_H));
        let empty = || vec![0u16; w * h];
        let mut gas = sim::GasSnapshot {
            w: w as u16,
            h: h as u16,
            tick,
            vx: vec![0; w * h],
            vy: vec![0; w * h],
            mist: vec![],
            flavor: vec![0; w * h],
            neutral: empty(),
            miasma: empty(),
            brine: empty(),
            ether: empty(),
            steam: empty(),
            flame: empty(),
            gust: empty(),
        };
        for y in 2..h - 2 {
            for x in [6 + y / 4, 26, 52 - y / 3] {
                for step in 0..7 {
                    let i = y * w + x + step;
                    let mut pour = |name: &str, amount: u16| {
                        match name {
                            "Slime" | "HexOoze" | "Electricity" => gas.brine[i] = amount,
                            "Gunpowder" | "Brimstone" => gas.miasma[i] = amount,
                            "Water" => gas.steam[i] = amount,
                            "ArcaneFlux" => gas.ether[i] = amount,
                            "Fire" => gas.flame[i] = amount,
                            _ => gas.neutral[i] = amount,
                        }
                        mat_id(t, name, MatId::AIR).0
                    };
                    let own = pour(name, [3500, 3500, 3500, 1200, 600, 0, 0][step]);
                    // Plain smoke has no material, so its cells have no label.
                    gas.flavor[i] = if step < 3 { own } else { pour(other, 2500) };
                }
            }
        }
        gas
    }

    #[test]
    fn a_cloud_keeps_its_own_look_where_it_mixes_with_another() {
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        let cells = vec![sim::Cell::default(); usize::from(W) * usize::from(H)];
        // The plain color of each channel: Acid green, or Oil violet.
        type Stray = fn(&[u8]) -> bool;
        let green: Stray = |p| p[1] > p[0].max(p[2]).saturating_add(12);
        let lime: Stray = |p| p[1] > p[0] && p[0] > p[2].saturating_add(12);
        let violet: Stray = |p| p[2] > p[0].saturating_add(30);
        let mut found = Vec::new();
        for (name, stray, others) in [
            (
                "Electricity",
                green,
                &["smoke", "Gunpowder", "Water", "ArcaneFlux", "Fire"][..],
            ),
            (
                "HexOoze",
                green,
                &["smoke", "Gunpowder", "Water", "ArcaneFlux", "Fire"],
            ),
            ("Slime", lime, &["smoke", "Water", "ArcaneFlux"]),
            ("Gunpowder", violet, &["smoke", "Fire"]),
            ("Brimstone", violet, &["smoke", "Fire"]),
        ] {
            for other in others {
                let mut pixels = 0;
                for tick in (0..240).step_by(20) {
                    let mut px = vec![0u8; cells.len() * 4];
                    draw_gas_overlay(&mut px, &cells, t, &mixed_clouds(t, name, other, tick));
                    let drawn = px
                        .chunks(4)
                        .filter(|p| p[..3].iter().any(|&c| c > 40))
                        .count();
                    assert!(drawn > 1000, "{name} is drawn: {drawn}");
                    pixels += px.chunks(4).filter(|p| stray(p)).count();
                }
                if pixels > 0 {
                    found.push(format!("{name} in {other}: {pixels}"));
                }
            }
        }
        assert!(found.is_empty(), "pixels in the plain color: {found:?}");
    }

    /// Two still gases that fill the cavern. A density of zero leaves one out.
    /// Each has the cavern to itself in the outer column on its side, as a real
    /// cloud has at its edge, so both have a cell that carries their name.
    fn two_gases(t: &Tables, a: (&str, u16), b: (&str, u16)) -> sim::GasSnapshot {
        let n = usize::from(sim::GAS_W) * usize::from(sim::GAS_H);
        let mut gas = sim::GasSnapshot {
            w: sim::GAS_W,
            h: sim::GAS_H,
            tick: 0,
            vx: vec![0; n],
            vy: vec![0; n],
            mist: vec![],
            flavor: vec![0; n],
            neutral: vec![0; n],
            miasma: vec![0; n],
            brine: vec![0; n],
            ether: vec![0; n],
            steam: vec![0; n],
            flame: vec![0; n],
            gust: vec![0; n],
        };
        let w = usize::from(sim::GAS_W);
        for ((name, amount), alone, empty) in [(a, 0, w - 1), (b, w - 1, 0)] {
            let field = match name {
                "Acid" | "Slime" | "Electricity" | "HexOoze" => &mut gas.brine,
                "Oil" => &mut gas.miasma,
                "Water" => &mut gas.steam,
                "ArcaneFlux" => &mut gas.ether,
                "Fire" => &mut gas.flame,
                "smoke" => &mut gas.neutral,
                _ => panic!("{name}"),
            };
            let label = mat_id(t, name, MatId::AIR).0;
            let thicker = amount >= a.1.max(b.1);
            for (i, d) in field.iter_mut().enumerate() {
                if i % w != empty || a.0 == b.0 {
                    *d = amount;
                }
                if i % w == alone || (i % w != empty && thicker) {
                    gas.flavor[i] = label;
                }
            }
        }
        gas
    }

    #[test]
    fn preview_damage_signs_follow_the_heavy_cloud_and_heat() {
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        let cells = vec![sim::Cell::default(); usize::from(W) * usize::from(H)];
        let mut px = vec![0; cells.len() * 4];
        use sim::DamageKind::*;
        for (element, kind) in [("Slime", Choke), ("Acid", Corrode), ("Electricity", Shock)] {
            let gas = two_gases(t, (element, 2500), ("Fire", 1600));
            let signs = draw_gas_overlay(&mut px, &cells, t, &gas);
            assert!(
                signs.contains(&Burn) && signs.contains(&kind),
                "{element} {signs:?}"
            );
            assert_eq!(signs.len(), 2);
        }
    }

    /// The pixels where both gases of `two_gases` are present.
    fn shared(px: &[u8]) -> impl Iterator<Item = &[u8]> {
        px.chunks(4)
            .enumerate()
            .filter(|(i, _)| (8..usize::from(W) - 8).contains(&(i % usize::from(W))))
            .map(|(_, p)| p)
    }

    /// The share of the cloud, in percent, that looks more like the first gas
    /// alone than like the second alone, among pixels where the two differ.
    /// `alone` holds how dense each is when it is alone.
    fn owned(t: &Tables, a: (&str, u16), b: (&str, u16), alone: (u16, u16)) -> u32 {
        let cells = vec![sim::Cell::default(); usize::from(W) * usize::from(H)];
        let draw = |a, b| {
            let mut px = vec![0u8; cells.len() * 4];
            draw_gas_overlay(&mut px, &cells, t, &two_gases(t, a, b));
            px
        };
        let apart = |a: &[u8], b: &[u8]| -> u32 {
            let d = |i: usize| u32::from(a[i].abs_diff(b[i]));
            d(0) + d(1) + d(2)
        };
        let own = draw((a.0, alone.0), (a.0, alone.0));
        let other = draw((b.0, alone.1), (b.0, alone.1));
        let both = draw(a, b);
        let (mut near, mut clear) = (0u32, 0u32);
        for ((o, v), p) in shared(&own).zip(shared(&other)).zip(shared(&both)) {
            if apart(o, v) > 90 {
                clear += 1;
                near += u32::from(apart(o, p) < apart(v, p));
            }
        }
        assert!(clear > 200, "{} and {} look alike: {clear}", a.0, b.0);
        near * 100 / clear
    }

    const HARMFUL: [&str; 6] = ["HexOoze", "Acid", "Slime", "Electricity", "Water", "Fire"];

    /// Every harmful gas with every other gas that can share its cell. The four
    /// heavy gases are one field in the simulation, so two of them never mix.
    fn harmful_pairs() -> impl Iterator<Item = (&'static str, &'static str)> {
        let heavy = |n: &str| HARMFUL[..4].contains(&n);
        HARMFUL.into_iter().flat_map(move |own| {
            HARMFUL
                .into_iter()
                .chain(["Oil", "ArcaneFlux", "smoke"])
                .filter(move |other| own != *other && !(heavy(own) && heavy(other)))
                .map(move |other| (own, other))
        })
    }

    #[test]
    fn a_harmful_gas_is_never_hidden_under_a_thinner_one() {
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        let mut hidden = Vec::new();
        for (own, other) in harmful_pairs() {
            for (thick, thin) in [(3600, 2600), (1800, 1200), (900, 600)] {
                let share = owned(t, (own, thick), (other, thin), (thick, thin));
                if share <= 50 {
                    hidden.push(format!("{own} {thick} with {other} {thin}: {share}%"));
                }
            }
        }
        assert!(hidden.is_empty(), "{hidden:#?}");
    }

    #[test]
    fn a_gas_that_can_hurt_shows_through_any_other() {
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        let mut lost = Vec::new();
        for (own, other) in harmful_pairs() {
            // The simulation says where this gas starts to hurt.
            let hurts = (1..sim::GAS_DENS_MAX)
                .find(|&d| two_gases(t, (own, d), (own, d)).cloud_contact(0).1)
                .unwrap();
            for thick in [1200, 2400, sim::GAS_DENS_MAX] {
                // Against full clouds, as a player knows them.
                let share = owned(t, (own, hurts), (other, thick), (3600, 3600));
                if share < 18 {
                    lost.push(format!("{own} {hurts} in {other} {thick}: {share}%"));
                }
            }
        }
        assert!(lost.is_empty(), "{lost:#?}");
    }

    #[test]
    fn a_gas_near_the_density_that_hurts_does_not_blink() {
        let catalog = crate::play::real_catalog();
        let t = &catalog.tables;
        for (own, other, hurts) in [
            ("HexOoze", "Oil", 900),
            ("Fire", "Water", 900),
            ("Water", "Fire", 1100),
        ] {
            // Steps of 2% of the limit, from well below it to above it.
            let shares: Vec<u32> = (30..=55)
                .map(|k| {
                    let thick = sim::GAS_DENS_MAX;
                    owned(t, (own, hurts / 50 * k), (other, thick), (3600, 3600))
                })
                .collect();
            let jump = shares.windows(2).map(|s| s[1].abs_diff(s[0])).max();
            // Switched on at the limit, it would jump by about 25.
            assert!(jump <= Some(8), "{own} in {other} jumps: {shares:?}");
            // Whole at the limit: more gas adds next to nothing.
            let (limit, above) = (shares[20], shares[25]);
            assert!(above <= limit + 2, "{own} in {other}: {shares:?}");
        }
    }

    #[test]
    fn testbox_renders_gas_clouds_and_fuse_eruption() {
        use std::io::Write;
        let capture = std::env::var_os("GAS_TESTBOX_FRAMES").map(std::path::PathBuf::from);
        let cat = crate::play::real_catalog();
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        // Keep the old species fixtures and exercise the new composable
        // plume with a delayed spark, independent of the current starters.
        for (name, slot) in [
            ("miasma_vent", 0),
            ("brine_sinker", 1),
            ("aether_plume", 2),
            ("tempest_burst", 5),
            ("fuse", 0),
        ] {
            let mut book = cat.tables.default_spellbook.clone();
            let recipe: &[&str] = if name == "fuse" {
                &["gas", "element", "timed_fuse", "spark_bolt"]
            } else {
                &[name]
            };
            book.slot_mut(slot).unwrap().0.0 = recipe
                .iter()
                .map(|id| ModuleRef {
                    module: cat.module(id).unwrap(),
                    material: (*id == "element").then(|| cat.mat("Oil").unwrap()),
                })
                .collect();
            let mut tb = LiveTestbox {
                caster: Some(stage::Caster::new(&ui::docs::SkinDoc::preset(0))),
                ..Default::default()
            };
            tb.reset(&cat.tables, &book, slot);
            assert!(tb.spell_valid, "{name}");
            tb.cast_now(tb.last_aim, tb.last_power);
            let mut stream = capture.as_ref().map(|dir| {
                let file = std::fs::File::create_new(dir.join(format!("{name}.rgba"))).unwrap();
                std::io::BufWriter::new(file)
            });
            let mut peak = 0;
            for _ in 1..=140 {
                tb.step_one_tick();
                if let Some(writer) = &mut stream {
                    writer.write_all(&tb.render_rgba(&theme)).unwrap();
                }
                if peak >= 120 {
                    if stream.is_none() {
                        break;
                    }
                    continue;
                }
                let sim = tb.sim.as_ref().unwrap();
                let Some(gas) = sim.gas_snapshot() else {
                    continue;
                };
                let field = match name {
                    "miasma_vent" => &gas.miasma,
                    "brine_sinker" => &gas.brine,
                    "aether_plume" => &gas.ether,
                    "tempest_burst" => &gas.steam,
                    _ => &gas.flame,
                };
                if field.iter().all(|&v| v < 600) {
                    continue;
                }
                let mut overlay = stage::backdrop().to_vec();
                draw_gas_overlay(&mut overlay, sim.cells(), sim.tables(), &gas);
                let mut changed = 0;
                for (i, (before, after)) in stage::backdrop()
                    .chunks_exact(4)
                    .zip(overlay.chunks_exact(4))
                    .enumerate()
                {
                    if before != after {
                        let phase = sim.tables().materials[usize::from(sim.cells()[i].mat.0)].phase;
                        assert!(!matches!(
                            phase,
                            sim::Phase::Solid | sim::Phase::Powder | sim::Phase::Liquid
                        ));
                        changed += 1;
                    }
                }
                peak = peak.max(changed);
                if peak >= 120 {
                    assert_eq!(tb.render_rgba(&theme).len(), overlay.len());
                    // Put water beneath a visible part of the plume, then redraw. The
                    // live cell mask must win even before a coarse obstacle refresh.
                    let i = stage::backdrop()
                        .chunks_exact(4)
                        .zip(overlay.chunks_exact(4))
                        .position(|(before, after)| before != after)
                        .unwrap();
                    let mut cells = sim.cells().to_vec();
                    cells[i].mat = mat_id(sim.tables(), "Water", MatId::AIR);
                    let mut wet = stage::backdrop().to_vec();
                    draw_gas_overlay(&mut wet, &cells, sim.tables(), &gas);
                    let pixel = 4 * i..4 * i + 4;
                    assert_eq!(wet[pixel.clone()], stage::backdrop()[pixel]);
                }
            }
            assert!(peak >= 120, "{name} visibly tinted just {peak} pixels");
        }
    }

    #[test]
    fn a_full_price_spell_and_a_free_ball_both_preview() {
        let cat = crate::play::real_catalog();
        let tables = &cat.tables;
        let rune = |name| ModuleRef {
            module: tables.modules.iter().position(|m| m.id == name).unwrap() as u8,
            material: None,
        };
        let mut book = cat.presets[0].clone();
        let mut rail = vec![rune("ball")];
        rail.resize(usize::from(sim::BOOK_MAX_PTS) - 1, rune("bounce"));
        book.spells[0] = SpellRef(rail);
        book.spells[1].0.clear();
        let isolated = build_isolated_testbook(tables, &book, 0).unwrap();
        assert_eq!(sim::book_points(tables, &isolated), sim::BOOK_MAX_PTS);
        let empty = build_isolated_testbook(tables, &book, 1).unwrap();
        assert_eq!(empty.spells[1].0, vec![rune("ball")]);
    }

    #[test]
    fn live_testbox_isolates_valid_active_spell_even_if_other_slot_is_invalid() {
        let cat = crate::play::real_catalog();
        let tables = &cat.tables;
        let mut book = cat.presets[0].clone();
        // Break slot 1 with an unknown module while keeping slot 0 valid.
        book.spells[1] = SpellRef(vec![ModuleRef {
            module: u8::MAX,
            material: None,
        }]);
        assert!(sim::validate_spellbook(tables, &book).is_err());

        let isolated = build_isolated_testbook(tables, &book, 0);
        assert!(
            isolated.is_some(),
            "valid slot 0 should still preview even when slot 1 is invalid"
        );
        assert!(
            build_isolated_testbook(tables, &book, 1).is_none(),
            "invalid active slot 1 should not preview"
        );
    }
}
