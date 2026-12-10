//! C3 game feel from `SimEvent`s (CD §5.4, §1.3, §5.2). Cosmetic only: nothing here reads back
//! into the sim, and all randomness is a local presentation PRNG.
//!
//! - **Particles:** sparks (glowing, feed [`Lights`]) and debris in the struck material's
//!   tones on explosions and impacts, dust on footsteps and hard landings, a death poof in the
//!   seat colour on KO / ring-out. Cell-sized sprites in the world target, so they are pixels
//!   like everything else; debris settles on terrain.
//! - **Damage numbers:** chunky screen-res `Text2d` over the wizard, coloured by damage kind;
//!   hits within [`MERGE_SECS`] on one wizard sum into one popping number (DoT stays readable).
//! - **Callouts** (`SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `ALCHEMICAL MASTERPIECE!`, KO /
//!   ring-out) as world-anchored noir badges, once per turn each. Also published as
//!   [`Callout`] messages so the HUD toast (D2, `hud.toast.callout`) can show them instead.
//! - **Retreat countdown** (CD §5.2, diegetic): `RETREAT 3` over the active wizard.
//! - **Screen shake:** trauma model (shake = trauma²), kicked away from the blast, decaying
//!   [`TRAUMA_DECAY`]/s, applied to the screen camera only.
//! - **Hitstop:** 25–45 ms on heavy explosions and KOs. It sets [`SimClock::hold`]: real time
//!   stops accruing to the *local* tick clock and particles/text freeze. Ticks and inputs are
//!   untouched, so the sim stays bit-identical; in lockstep it is indistinguishable from a
//!   40 ms frame hitch, which the catch-up clock already absorbs.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::sprite::Text2dShadow;
use sim::{DamageKind, Px, SimEvent, TurnPhase, WizardId};

use crate::camera::{CameraRig, SCREEN_LAYER, ScreenCamera};
use crate::config::Config;
use crate::game::{Actors, GameSet, SimClock, cell_to_world};
use crate::palette::{hex, hex_linear};
use crate::post::{Light, Lights, rain_blockers};
use crate::scene::{GameData, WorldSource};

const MAX_PARTICLES: usize = 600;
/// Hits on one wizard closer together than this merge into one number.
const MERGE_SECS: f32 = 0.45;
const NUMBER_SECS: f32 = 1.3;
const BADGE_SECS: f32 = 1.8;
const TRAUMA_DECAY: f32 = 1.4;
/// Peak shake at trauma 1, in cells (scaled to screen pixels by the zoom).
const SHAKE_CELLS: f32 = 3.5;
/// Explosions at least this big get hitstop.
const HITSTOP_RADIUS: u16 = 10;
const Z_PARTICLE: f32 = 12.0;
const Z_TEXT: f32 = 50.0;

/// Fire spark ramp (CD §5.1 ember palette).
const SPARKS: [&str; 3] = ["#FFF07A", "#FF771A", "#CC2914"];
const ASH: &str = "#4A4D5C";
const BONE: &str = "#F2E6D0";
const BADGE: &str = "#E4C07A";

/// A highlight callout (CD §5.4), for the HUD toast or anything else that wants it.
#[derive(Message, Clone, Debug)]
#[allow(dead_code)] // `at` is for the D2 toast / G2 stingers at integration
pub struct Callout {
    pub text: &'static str,
    /// Cell position it refers to.
    pub at: Vec2,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    /// Cells, y down.
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max: f32,
    color: Color,
    glow: bool,
    gravity: f32,
    resting: bool,
}

#[derive(Clone, Copy, Debug)]
struct Flash {
    cell: Vec2,
    color: Vec3,
    radius: f32,
    life: f32,
    max: f32,
}

struct Floater {
    entity: Entity,
    /// Cells, y down.
    anchor: Vec2,
    age: f32,
    max: f32,
    /// Damage number: (wizard, running total).
    number: Option<(WizardId, u32)>,
    pop: f32,
}

#[derive(Default)]
struct TurnStats {
    caster: Option<WizardId>,
    kinds: u8,
    shocked: u64,
    damage: u32,
    shown: u8,
}

#[derive(Resource)]
struct Juice {
    rng: u32,
    trauma: f32,
    dir: Vec2,
    t: f32,
    parts: Vec<Particle>,
    pool: Vec<Entity>,
    flashes: Vec<Flash>,
    floaters: Vec<Floater>,
    turn: TurnStats,
    /// (wizard, grounded, pos) as of last frame, for FLOOR GONE!.
    last: Vec<(WizardId, bool, Px)>,
    /// Wizards under a blast that were standing: (wizard, seconds left to fall).
    floor_watch: Vec<(WizardId, f32)>,
    retreat: Option<Entity>,
    blocks: [bool; 256],
    tones: Vec<[Color; 3]>,
    seat_colors: Vec<Color>,
}

impl Juice {
    fn rand(&mut self) -> f32 {
        // xorshift32: presentation-only noise.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn spread(&mut self) -> f32 {
        self.rand() * 2.0 - 1.0
    }

    fn kick(&mut self, amount: f32, from: Option<Vec2>, center: Vec2) {
        self.trauma = (self.trauma + amount).min(1.0);
        if let Some(f) = from {
            let d = center - f;
            if d.length_squared() > 1.0 {
                // Screen space is y up; cells are y down.
                self.dir = Vec2::new(d.x, -d.y).normalize();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn burst(
        &mut self,
        at: Vec2,
        n: usize,
        speed: (f32, f32),
        up: f32,
        life: (f32, f32),
        colors: &[Color],
        glow: bool,
        gravity: f32,
    ) {
        for i in 0..n {
            if self.parts.len() >= MAX_PARTICLES {
                break;
            }
            let a = self.rand() * std::f32::consts::TAU;
            let s = speed.0 + (speed.1 - speed.0) * self.rand();
            let l = life.0 + (life.1 - life.0) * self.rand();
            let color = colors[i % colors.len().max(1)];
            let jitter = Vec2::new(self.spread(), self.spread());
            self.parts.push(Particle {
                pos: at + jitter,
                vel: Vec2::new(a.cos(), a.sin() - up) * s,
                life: l,
                max: l,
                color,
                glow,
                gravity,
                resting: false,
            });
        }
    }

    fn material_tones(&self, mat: u8) -> [Color; 3] {
        self.tones
            .get(usize::from(mat))
            .copied()
            .unwrap_or([Color::srgb(0.3, 0.3, 0.3); 3])
    }
}

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Callout>();
        let fx = app.world().resource::<Config>().fx;
        if !(fx.juice || fx.shake || fx.hitstop) {
            return;
        }
        app.add_systems(Startup, setup).add_systems(
            Update,
            (events, simulate, shake)
                .chain()
                .in_set(GameSet::Sprites),
        );
    }
}

fn color_of(c: &str) -> Color {
    let [r, g, b] = hex(c);
    Color::srgb_u8(r, g, b)
}

fn setup(mut commands: Commands, data: Res<GameData>) {
    let r = &data.present.render;
    let mut tones = vec![[Color::BLACK; 3]; 256];
    for m in &data.set.materials {
        let p = &m.render.palette;
        let pick = |i: usize| color_of(p.get(i).or(p.last()).map_or("#444444", |s| s.as_str()));
        tones[usize::from(m.id)] = [pick(0), pick(1), pick(2)];
    }
    let retreat = commands
        .spawn((
            Text2d::new(""),
            TextFont::from_font_size(20.0),
            TextColor(color_of(BADGE)),
            Text2dShadow {
                offset: Vec2::new(2.0, -2.0),
                color: Color::BLACK,
            },
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    commands.insert_resource(Juice {
        rng: 0x9E37_79B9,
        trauma: 0.0,
        dir: Vec2::Y,
        t: 0.0,
        parts: Vec::new(),
        pool: Vec::new(),
        flashes: Vec::new(),
        floaters: Vec::new(),
        turn: TurnStats::default(),
        last: Vec::new(),
        floor_watch: Vec::new(),
        retreat: Some(retreat),
        blocks: rain_blockers(&data.set),
        tones,
        seat_colors: r.player_colors.iter().map(|c| color_of(c)).collect(),
    });
}

fn px(p: Px) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

fn kind_color(k: DamageKind) -> &'static str {
    match k {
        DamageKind::Burn => "#FF8C24",
        DamageKind::Shock => "#7DF2FF",
        DamageKind::Corrode => "#80FF33",
        DamageKind::Choke => "#5EDB4F",
        DamageKind::Backfire => "#E85D75",
        DamageKind::Impact | DamageKind::Blast => BONE,
    }
}

fn kind_bit(k: DamageKind) -> u8 {
    1 << (k as u8)
}

const SHOWN_SELF_OWN: u8 = 1;
const SHOWN_CONDUCTED: u8 = 2;
const SHOWN_FLOOR: u8 = 4;
const SHOWN_MASTER: u8 = 8;

fn spawn_text(commands: &mut Commands, text: String, size: f32, color: Color) -> Entity {
    commands
        .spawn((
            Text2d::new(text),
            TextFont::from_font_size(size),
            TextColor(color),
            Text2dShadow {
                offset: Vec2::new(2.0, -2.0),
                color: Color::BLACK,
            },
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id()
}

fn badge(
    commands: &mut Commands,
    juice: &mut Juice,
    out: &mut MessageWriter<Callout>,
    text: &'static str,
    at: Vec2,
) {
    out.write(Callout { text, at });
    let e = spawn_text(commands, text.to_string(), 26.0, color_of(BADGE));
    juice.floaters.push(Floater {
        entity: e,
        anchor: at - Vec2::new(0.0, 26.0),
        age: 0.0,
        max: BADGE_SECS,
        number: None,
        pop: 1.0,
    });
}

#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    cfg: Res<Config>,
    mut clock: ResMut<SimClock>,
    actors: Res<Actors>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut text: Query<&mut Text2d>,
    mut out: MessageWriter<Callout>,
) {
    let fx = cfg.fx;
    let center_cell = {
        let (w, h) = actors.size;
        Vec2::new(
            rig.center.x + f32::from(w) / 2.0,
            f32::from(h) / 2.0 - rig.center.y,
        )
    };
    let j = &mut *juice;
    let wiz = |id: WizardId| actors.wizards.iter().find(|w| w.id == id);
    let mut hold: f32 = 0.0;
    let sparks: Vec<Color> = SPARKS.iter().map(|c| color_of(c)).collect();
    for e in &clock.frame_events {
        match *e {
            SimEvent::TurnBegan { .. } => {
                j.turn = TurnStats::default();
            }
            SimEvent::Cast { wizard, .. } => {
                j.turn.caster = Some(wizard);
                if fx.juice
                    && let Some(w) = wiz(wizard)
                {
                    j.burst(px(w.pos), 6, (10.0, 35.0), 0.6, (0.12, 0.3), &sparks, true, 0.0);
                }
                if fx.shake {
                    j.kick(0.12, None, center_cell);
                }
            }
            SimEvent::Explosion { at, radius } => {
                let at = px(at);
                let r = f32::from(radius);
                if fx.juice {
                    let n = (radius as usize * 4).min(90);
                    j.burst(at, n, (r * 3.0, r * 9.0 + 30.0), 0.5, (0.25, 0.8), &sparks, true, 140.0);
                    // Debris in the tones of what ringed the blast.
                    let (w, h) = source.size();
                    let cells = source.cells();
                    for k in 0..12 {
                        let a = k as f32 / 12.0 * std::f32::consts::TAU;
                        let q = at + Vec2::new(a.cos(), a.sin()) * (r + 2.0);
                        let (x, y) = (q.x as i32, q.y as i32);
                        if x < 0 || y < 0 || x >= i32::from(w) || y >= i32::from(h) {
                            continue;
                        }
                        let m = cells[y as usize * usize::from(w) + x as usize].mat.0;
                        if m == 0 || !j.blocks[usize::from(m)] {
                            continue;
                        }
                        let tones = j.material_tones(m);
                        j.burst(q, 3, (r * 2.0, r * 6.0 + 20.0), 0.7, (0.8, 1.6), &tones, false, 220.0);
                    }
                    let ash = [color_of(ASH)];
                    j.burst(at, (radius as usize).min(20), (5.0, 18.0), 0.9, (0.6, 1.2), &ash, false, -12.0);
                }
                if fx.light {
                    j.flashes.push(Flash {
                        cell: at,
                        color: hex_linear("#FF9A3D").truncate() * 3.0,
                        radius: r * 3.5 + 12.0,
                        life: 0.35,
                        max: 0.35,
                    });
                }
                if fx.shake {
                    j.kick((r / 28.0).clamp(0.15, 0.8), Some(at), center_cell);
                }
                if radius >= HITSTOP_RADIUS {
                    hold = hold.max(0.025 + (r - f32::from(HITSTOP_RADIUS)).min(20.0) * 0.001);
                }
                // FLOOR GONE!: a wizard standing within reach of the blast's lower half.
                for &(id, grounded, p) in &j.last {
                    let d = px(p) + Vec2::new(0.0, 7.0) - at;
                    if grounded && d.length() <= r + 4.0 && d.y >= -r * 0.5 {
                        j.floor_watch.push((id, 0.6));
                    }
                }
            }
            SimEvent::Impact { at, mat, .. } if fx.juice => {
                let tones = j.material_tones(mat.0);
                let at = px(at);
                j.burst(at, 6, (15.0, 45.0), 0.8, (0.4, 0.9), &tones, false, 220.0);
                j.burst(at, 5, (20.0, 60.0), 0.4, (0.1, 0.25), &sparks, true, 0.0);
            }
            SimEvent::Damage {
                wizard,
                amount,
                kind,
                at,
            } => {
                j.turn.kinds |= kind_bit(kind);
                j.turn.damage += u32::from(amount);
                if fx.shake {
                    j.kick((f32::from(amount) / 120.0).min(0.3), None, center_cell);
                }
                if fx.juice {
                    let anchor = wiz(wizard).map_or(px(at), |w| px(w.pos));
                    let merged = j.floaters.iter_mut().find(|f| {
                        f.number.is_some_and(|(id, _)| id == wizard) && f.age < MERGE_SECS
                    });
                    if let Some(f) = merged {
                        let (id, total) = f.number.unwrap_or((wizard, 0));
                        let total = total + u32::from(amount);
                        f.number = Some((id, total));
                        f.age = 0.0;
                        f.pop = 1.0;
                        if let Ok(mut t) = text.get_mut(f.entity) {
                            t.0 = format!("-{total}");
                        }
                    } else {
                        let size = 22.0 + (f32::from(amount) / 5.0).min(14.0);
                        let e = spawn_text(
                            &mut commands,
                            format!("-{amount}"),
                            size,
                            color_of(kind_color(kind)),
                        );
                        let off = j.spread() * 4.0;
                        j.floaters.push(Floater {
                            entity: e,
                            anchor: anchor + Vec2::new(off, -12.0),
                            age: 0.0,
                            max: NUMBER_SECS,
                            number: Some((wizard, u32::from(amount))),
                            pop: 1.0,
                        });
                    }
                    let shown = j.turn.shown;
                    if j.turn.caster == Some(wizard) && shown & SHOWN_SELF_OWN == 0 {
                        j.turn.shown |= SHOWN_SELF_OWN;
                        badge(&mut commands, j, &mut out, "SELF-OWN!", anchor);
                    }
                    if kind == DamageKind::Shock {
                        j.turn.shocked |= 1u64 << (wizard.0 % 64);
                        if j.turn.shocked.count_ones() >= 2 && shown & SHOWN_CONDUCTED == 0 {
                            j.turn.shown |= SHOWN_CONDUCTED;
                            badge(&mut commands, j, &mut out, "CONDUCTED!", anchor);
                        }
                    }
                    // Environmental chain: three kinds, or two kinds past 60 damage.
                    let env = j.turn.kinds
                        & !(kind_bit(DamageKind::Impact) | kind_bit(DamageKind::Backfire));
                    let kinds = j.turn.kinds.count_ones();
                    if (kinds >= 3 || (env.count_ones() >= 2 && j.turn.damage >= 60))
                        && j.turn.shown & SHOWN_MASTER == 0
                    {
                        j.turn.shown |= SHOWN_MASTER;
                        badge(&mut commands, j, &mut out, "ALCHEMICAL MASTERPIECE!", anchor);
                    }
                }
            }
            SimEvent::Knockout { wizard, at } | SimEvent::RingOut { wizard, at } => {
                let ring_out = matches!(e, SimEvent::RingOut { .. });
                let at = wiz(wizard).map_or(px(at), |w| px(w.pos));
                if fx.juice {
                    let seat = wiz(wizard)
                        .and_then(|w| w.seat)
                        .map_or(0, |s| usize::from(s.0));
                    let c = j
                        .seat_colors
                        .get(seat % j.seat_colors.len().max(1))
                        .copied()
                        .unwrap_or(Color::WHITE);
                    j.burst(at, 40, (20.0, 70.0), 0.6, (0.5, 1.1), &[c, color_of(BONE)], true, 60.0);
                    j.burst(at, 24, (6.0, 20.0), 1.0, (0.9, 1.6), &[color_of(ASH)], false, -15.0);
                    badge(
                        &mut commands,
                        j,
                        &mut out,
                        if ring_out { "RING OUT!" } else { "BANISHED!" },
                        at,
                    );
                }
                if fx.light {
                    j.flashes.push(Flash {
                        cell: at,
                        color: Vec3::new(1.2, 1.0, 1.4),
                        radius: 40.0,
                        life: 0.5,
                        max: 0.5,
                    });
                }
                if fx.shake {
                    j.kick(0.5, Some(at), center_cell);
                }
                hold = hold.max(0.045);
            }
            SimEvent::Footstep { mat, at, .. } if fx.juice => {
                let tones = j.material_tones(mat.0);
                j.burst(px(at), 2, (4.0, 10.0), 0.8, (0.2, 0.4), &tones[..2], false, 60.0);
            }
            SimEvent::Landed { mat, at, speed, .. } if fx.juice && speed > 384 => {
                let tones = j.material_tones(mat.0);
                j.burst(px(at), 8, (8.0, 24.0), 0.6, (0.3, 0.6), &tones, false, 120.0);
                if fx.shake {
                    j.kick(0.1, None, center_cell);
                }
            }
            _ => {}
        }
    }
    if fx.hitstop && hold > 0.0 {
        clock.hold = clock.hold.max(hold);
    }

    // FLOOR GONE!: a watched wizard is no longer standing.
    let mut i = 0;
    while i < j.floor_watch.len() {
        let (id, left) = j.floor_watch[i];
        let falling = wiz(id).is_some_and(|w| w.alive && !w.grounded);
        if falling && fx.juice && j.turn.shown & SHOWN_FLOOR == 0 {
            j.turn.shown |= SHOWN_FLOOR;
            let at = wiz(id).map_or(Vec2::ZERO, |w| px(w.pos));
            badge(&mut commands, j, &mut out, "FLOOR GONE!", at);
            j.floor_watch.swap_remove(i);
        } else if left <= 0.0 || falling {
            j.floor_watch.swap_remove(i);
        } else {
            j.floor_watch[i].1 = left - 1.0 / 60.0;
            i += 1;
        }
    }
    j.last.clear();
    j.last.extend(
        actors
            .wizards
            .iter()
            .filter(|w| w.alive)
            .map(|w| (w.id, w.grounded, w.pos)),
    );
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn simulate(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    clock: Res<SimClock>,
    actors: Res<Actors>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut lights: ResMut<Lights>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut texts: Query<
        (&mut Transform, &mut Visibility, &mut TextColor, &mut Text2d),
        Without<Sprite>,
    >,
) {
    let j = &mut *juice;
    let frozen = clock.hold > 0.0;
    let dt = if frozen {
        0.0
    } else {
        time.delta_secs().min(0.05)
    };
    j.t += dt;
    let (w, h) = source.size();
    let cells = source.cells();
    let blocked = |p: Vec2, blocks: &[bool; 256]| {
        let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
        x >= 0
            && y >= 0
            && x < i32::from(w)
            && y < i32::from(h)
            && blocks[usize::from(cells[y as usize * usize::from(w) + x as usize].mat.0)]
    };

    // Particles.
    let blocks = j.blocks;
    j.parts.retain_mut(|p| {
        p.life -= dt;
        if p.life <= 0.0 {
            return false;
        }
        if !p.resting {
            p.vel.y += p.gravity * dt;
            p.vel *= 1.0 - (1.5 * dt).min(0.5);
            let next = p.pos + p.vel * dt;
            if p.gravity > 0.0 && !p.glow && blocked(next, &blocks) {
                if p.vel.y > 0.0 && !blocked(Vec2::new(next.x, p.pos.y), &blocks) {
                    p.resting = true;
                    p.pos.x = next.x;
                } else {
                    p.vel = Vec2::ZERO;
                }
            } else {
                p.pos = next;
            }
        } else if !blocked(p.pos + Vec2::Y, &blocks) {
            p.resting = false;
        }
        true
    });
    while j.pool.len() < j.parts.len() {
        let e = commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::ONE),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PARTICLE),
                Visibility::Hidden,
            ))
            .id();
        j.pool.push(e);
    }
    for (i, &e) in j.pool.iter().enumerate() {
        let Ok((mut s, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        match j.parts.get(i) {
            Some(p) => {
                let fade = (p.life / p.max).clamp(0.0, 1.0);
                let a = if p.glow { fade.sqrt() } else { fade.min(0.3) / 0.3 };
                s.color = p.color.with_alpha(a);
                let c = cell_to_world(p.pos.floor() + Vec2::splat(0.5), actors.size);
                tf.translation = c.extend(Z_PARTICLE);
                if *vis != Visibility::Inherited {
                    *vis = Visibility::Inherited;
                }
            }
            None => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }

    // Lights: flashes, projectiles, sparks (in that priority; post caps the count).
    if cfg.fx.light {
        j.flashes.retain_mut(|f| {
            f.life -= dt;
            if f.life > 0.0 {
                let k = f.life / f.max;
                lights.0.push(Light {
                    cell: f.cell,
                    color: f.color * k * k,
                    radius: f.radius,
                });
            }
            f.life > 0.0
        });
        for b in &actors.bodies {
            lights.0.push(Light {
                cell: px(b.pos),
                color: hex_linear("#FF8C24").truncate() * 1.4,
                radius: 22.0,
            });
        }
        for p in j.parts.iter().filter(|p| p.glow).take(8) {
            let k = p.life / p.max;
            lights.0.push(Light {
                cell: p.pos,
                color: p.color.to_linear().to_vec3() * 0.6 * k,
                radius: 8.0,
            });
        }
    }

    // Floating text.
    let to_screen = |cell: Vec2| (cell_to_world(cell, actors.size) - rig.center) * rig.ppc;
    let s = (rig.ppc / 3.0).clamp(0.6, 1.4);
    j.floaters.retain_mut(|f| {
        f.age += dt;
        f.pop = (f.pop - dt * 6.0).max(0.0);
        let Ok((mut tf, mut vis, mut color, _)) = texts.get_mut(f.entity) else {
            return false;
        };
        if f.age >= f.max {
            commands.entity(f.entity).despawn();
            return false;
        }
        let rise = if f.number.is_some() {
            40.0 * (1.0 - (1.0 - f.age / f.max).powi(2))
        } else {
            12.0 * f.age
        };
        let p = to_screen(f.anchor) + Vec2::new(0.0, rise);
        tf.translation = p.round().extend(Z_TEXT);
        tf.scale = Vec3::splat(s * (1.0 + 0.35 * f.pop * f.pop));
        let fade = ((f.max - f.age) / 0.35).clamp(0.0, 1.0);
        color.0 = color.0.with_alpha(fade);
        *vis = Visibility::Inherited;
        true
    });

    // Retreat countdown over the active wizard (CD §5.2).
    if let Some(e) = j.retreat
        && let Ok((mut tf, mut vis, mut color, mut text)) = texts.get_mut(e)
    {
        let retreat = actors
            .turn
            .filter(|t| cfg.fx.juice && t.phase == TurnPhase::Retreat)
            .and_then(|t| t.ticks_left)
            .zip(actors.active());
        match retreat {
            Some((ticks, w)) => {
                let secs = ticks.div_ceil(60);
                let label = format!("RETREAT {secs}");
                if text.0 != label {
                    text.0 = label;
                }
                // Pulse on each second.
                let frac = (ticks % 60) as f32 / 60.0;
                tf.scale = Vec3::splat(s * (1.0 + 0.25 * frac * frac));
                tf.translation = (to_screen(px(w.pos) - Vec2::new(0.0, 20.0)))
                    .round()
                    .extend(Z_TEXT);
                let urgent = secs <= 1;
                color.0 = if urgent {
                    color_of("#E85D75")
                } else {
                    color_of(BADGE)
                };
                *vis = Visibility::Inherited;
            }
            None => *vis = Visibility::Hidden,
        }
    }
}

fn shake(
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut cam: Query<&mut Transform, With<ScreenCamera>>,
) {
    let Ok(mut tf) = cam.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    juice.trauma = (juice.trauma - TRAUMA_DECAY * dt).max(0.0);
    if !cfg.fx.shake || juice.trauma <= 0.0 {
        tf.translation.x = 0.0;
        tf.translation.y = 0.0;
        return;
    }
    let t = time.elapsed_secs();
    let amp = juice.trauma * juice.trauma * SHAKE_CELLS * rig.ppc;
    let n1 = (t * 47.0).sin() * 0.6 + (t * 83.0 + 1.3).sin() * 0.4;
    let n2 = (t * 59.0 + 0.7).sin() * 0.6 + (t * 97.0 + 2.1).sin() * 0.4;
    let d = juice.dir;
    let perp = Vec2::new(-d.y, d.x);
    let mut off = d * amp * n1 + perp * amp * 0.35 * n2;
    if cfg.int_scale {
        off = off.round();
    }
    tf.translation.x = off.x;
    tf.translation.y = off.y;
}
