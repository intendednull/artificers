//! Artificers and projectiles mirrored from the sim views (tech §2.8 Sprites, UA §1.4, Neon V1 spec).
//!
//! - **Wardrobe:** seat-specific painted hat, robe and rotating Focus, baked per match.
//! - **4 Occult Noir artificer archetypes** (`seat % 4`): *The Lamplighter*, *The Plague Alchemist*,
//!   *The Cinder Friar*, and *The Wax-Seal Medium* — each `16×20` inside `18×22` with a mandatory
//!   1 px 4-neighbour `player_colors` rim, darkened 2 px collar sash, visible boots, 3-tone
//!   chiaroscuro cloak, dynamic state eye tints, and procedural `idle`/`walk`/`hover`/`charge`/
//!   `cast`/`hurt` animation frames.
//! - **Resting & active staffs:** `10×1` shaft with gloved hand, wood grain, tarnished brass
//!   ferrule and a `2×2` element-tinted tip. Inactive artificers hold their staff at `-35°` with a
//!   dimmed tip; the active artificer aims live along `aim_dir` with a bright charging tip and cast
//!   punch.
//! - **Team pip:** `3×3` diamond sigil with a `1 px #090A0F` outline, bobbing `±1 px` on the
//!   active turn artificer only.
//! - **Projectiles:** 4 tiny ink-rimmed pixel silhouettes (`Bolt` 5×5, `Flask` 5×6, `Bomb`/
//!   `Canister` 6×6 with flickering fuse spark, `Saw` 7×7 rotating star, `Mine` 5×5 pulsing rune)
//!   tinted by each spell's resolved [`crate::elements::ElementColors`].
//!
//! All built-in art is original procedural pixel data generated at runtime (no external binary assets).
//! Sprites sit on whole cells: one world unit is one cell and positions are integer pixels.

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sim::tables::StatusKind;
use sim::view::Facing;
use sim::{ArtificerId, ArtificerView, BodyId, SimEvent};

use crate::elements::{ElementColors, ProjectileShape};
use crate::game::{Actors, GameSet, SimClock, cell_to_world};
use crate::input::LocalInput;
use crate::palette::hex;
use crate::quad_batch::QuadBatch;
use crate::scene::GameData;

/// Artificer art incl. the 1 px rim margin on every side.
const WIZ_W: u32 = 18;
const WIZ_H: u32 = 22;
const Z_ARTIFICER: f32 = 10.0;

const Z_PROJECTILE: f32 = 11.0;
const HALO_DIAMETER: i32 = 19;

fn actor_art_center(pos: sim::Px, dial: bool) -> Vec2 {
    let offset = if dial {
        0.
    } else {
        7. - (WIZ_H as f32 - 1.) / 2.
    };
    Vec2::new(pos.x as f32, pos.y as f32 + offset)
}

/// Animation timings (seconds), per Neon V1 spec.
const IDLE_FRAME_S: f32 = 0.55;
const WALK_FRAME_S: f32 = 0.11;
const HOVER_FRAME_S: f32 = 0.09;
const CAST_TOTAL_S: f32 = 0.22;
const CAST_PUNCH_S: f32 = 0.09;
const HURT_TOTAL_S: f32 = 0.22;
const HURT_FLASH_S: f32 = 0.08;
/// Horizontal speed threshold (`Fx`, 256 = 1 px/tick) above which a grounded artificer plays `walk`.
const WALK_VX_THRESHOLD: i32 = 24;
/// Airborne `|vx| + |vy|` (`Fx`, 256 = 1 px/tick) threshold to trigger blast-knockback tumble.
const KNOCKBACK_TUMBLE_SPEED: i32 = 460;
/// Lower airborne speed threshold when also taking damage (`hurt_t > 0`).
const KNOCKBACK_HURT_TUMBLE_SPEED: i32 = 300;
/// A longer fall hurts (`FALL_SAFE_PX` in the sim), and how high a jump rises.
const HURTFUL_FALL_PX: i32 = 70;
const JUMP_RISE_PX: i32 = 35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Archetype {
    Lamplighter = 0,
    PlagueAlchemist = 1,
    CinderFriar = 2,
    WaxSealMedium = 3,
}

impl Archetype {
    fn from_seat(seat: usize) -> Self {
        match seat % 4 {
            0 => Self::Lamplighter,
            1 => Self::PlagueAlchemist,
            2 => Self::CinderFriar,
            _ => Self::WaxSealMedium,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pose {
    Idle0 = 0,
    Idle1 = 1,
    WalkA = 2,
    WalkPass = 3,
    WalkB = 4,
    Hover0 = 5,
    Hover1 = 6,
    Charge = 7,
    Cast = 8,
    Hurt = 9,
    HurtFlash = 10,
}

const POSE_COUNT: usize = 11;
const ALL_POSES: [Pose; POSE_COUNT] = [
    Pose::Idle0,
    Pose::Idle1,
    Pose::WalkA,
    Pose::WalkPass,
    Pose::WalkB,
    Pose::Hover0,
    Pose::Hover1,
    Pose::Charge,
    Pose::Cast,
    Pose::Hurt,
    Pose::HurtFlash,
];

#[derive(Clone, Copy)]
struct PoseSpec {
    body_dx: i32,
    body_dy: i32,
    head_dy: i32,
    hat_trail: i32,
    brim_lift: i32,
    brim_tilt: bool,
    boots: BootPose,
    hem: HemPose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BootPose {
    Neutral,
    StrideA,
    Pass,
    StrideB,
    Hover,
    Brace,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HemPose {
    Neutral,
    FlareBack,
    HoverOut,
    HoverIn,
}

fn pose_spec(pose: Pose) -> PoseSpec {
    match pose {
        Pose::Idle0 => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 0,
            hat_trail: 0,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::Neutral,
            hem: HemPose::Neutral,
        },
        Pose::Idle1 => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 1,
            hat_trail: 0,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::Neutral,
            hem: HemPose::Neutral,
        },
        Pose::WalkA => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 0,
            hat_trail: 0,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::StrideA,
            hem: HemPose::FlareBack,
        },
        Pose::WalkPass => PoseSpec {
            body_dx: 0,
            body_dy: -1,
            head_dy: -1,
            hat_trail: -1,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::Pass,
            hem: HemPose::Neutral,
        },
        Pose::WalkB => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 0,
            hat_trail: 0,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::StrideB,
            hem: HemPose::Neutral,
        },
        Pose::Hover0 => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 0,
            hat_trail: 0,
            brim_lift: -1,
            brim_tilt: false,
            boots: BootPose::Hover,
            hem: HemPose::HoverOut,
        },
        Pose::Hover1 => PoseSpec {
            body_dx: 0,
            body_dy: 0,
            head_dy: 0,
            hat_trail: -1,
            brim_lift: -1,
            brim_tilt: false,
            boots: BootPose::Hover,
            hem: HemPose::HoverIn,
        },
        Pose::Charge => PoseSpec {
            body_dx: -1,
            body_dy: 0,
            head_dy: 0,
            hat_trail: 0,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::Brace,
            hem: HemPose::Neutral,
        },
        Pose::Cast => PoseSpec {
            body_dx: -1,
            body_dy: 0,
            head_dy: 0,
            hat_trail: -1,
            brim_lift: 0,
            brim_tilt: false,
            boots: BootPose::Brace,
            hem: HemPose::FlareBack,
        },
        Pose::Hurt | Pose::HurtFlash => PoseSpec {
            body_dx: -1,
            body_dy: 0,
            head_dy: 0,
            hat_trail: -1,
            brim_lift: 0,
            brim_tilt: true,
            boots: BootPose::Neutral,
            hem: HemPose::FlareBack,
        },
    }
}

struct PaintedArt {
    frames: [Handle<Image>; POSE_COUNT],
    focus: Option<Handle<Image>>,
}

#[derive(Resource)]
struct SpriteArt {
    /// Pre-baked `[seat_slot][pose]` artificer frames (`20×24` at 1 px rim, `22×26` at 2 px rim).
    artificers: Vec<[Handle<Image>; POSE_COUNT]>,
    staff: Handle<Image>,
    match_generation: u64,
    lab_generation: u64,
    painted: Vec<Option<PaintedArt>>,
    tip: Handle<Image>,
    pip: Handle<Image>,
    crown: Handle<Image>,
    ally: Handle<Image>,
    eye_pair: Handle<Image>,
    /// 29×29 soft radial lantern glow (`radius 14 px`) beneath the active artificer's boots.
    footlight: Handle<Image>,
    /// 19×19 soft radial halo drawn through the single projectile layer.
    proj_glow: Handle<Image>,
    player_colors: Vec<Color>,
    /// Currently baked outline width (`1` or `2` px).
    outline_width: u8,
    /// Currently baked color-blind mode (`0..=3`).
    colorblind: u8,
    /// Cached tiny projectile textures keyed by `(shape, element_colors, anim_frame)`.
    projectiles: BTreeMap<(ProjectileShape, ElementColors, u8), Handle<Image>>,
}

#[derive(Component)]
struct ArtificerSprite(ArtificerId);

#[derive(Default, Clone, Copy, Debug)]
struct TumbleState {
    active: bool,
    angle: f32,
    dir: f32,
    /// Vertical speed last frame, whether that was in a jump, and the row a fall is measured from.
    vy: i32,
    jumping: bool,
    top: Option<i32>,
}

impl TumbleState {
    /// Pure client-only tumble stepper (zero sim hitbox effect). Something that throws the body
    /// sends it into a cartwheel, and so does a fall that is already deep enough to hurt. A jump
    /// or a harmless drop stays upright, as every landing does.
    fn step(&mut self, w: &ArtificerView, hurt: bool, dt: f32) {
        let (vx, vy) = (w.vx, w.vy);
        let kick = self.vy - vy;
        let leaps = w.jumping && !self.jumping;
        (self.vy, self.jumping) = (vy, w.jumping);
        if w.grounded || w.hovering {
            *self = TumbleState::default();
            return;
        }
        // The rise of a jump does not count towards its fall.
        let row = w.pos.y + if w.jumping { JUMP_RISE_PX } else { 0 };
        let top = self.top.unwrap_or(row).min(row);
        self.top = Some(top);
        let speed = vx.abs().saturating_add(vy.abs());
        let (fast, sudden) = if hurt {
            (KNOCKBACK_HURT_TUMBLE_SPEED, KNOCKBACK_HURT_TUMBLE_SPEED)
        } else {
            (KNOCKBACK_TUMBLE_SPEED, 600)
        };
        let thrown = speed >= fast && (vx.abs() >= 400 || (kick >= sudden && !leaps));
        if !self.active && (thrown || w.pos.y - top > HURTFUL_FALL_PX) {
            self.active = true;
            self.dir = if vx < 0 { 1.0 } else { -1.0 };
        }
        if self.active {
            let px_per_tick = speed as f32 / 256.0;
            let spin = (px_per_tick * 4.8).clamp(12.0, 26.0);
            self.angle = (self.angle + self.dir * spin * dt).rem_euclid(std::f32::consts::TAU);
        }
    }
}

#[derive(Component)]
struct ArtificerAnim {
    clock: f32,
    cast_t: f32,
    cast_dir: Vec2,
    cast_ultimate: bool,
    hurt_t: f32,
    tumble: TumbleState,
}

#[derive(Component)]
struct TeamPip;
#[derive(Component)]
struct Crown(ArtificerId);
#[derive(Component)]
struct Footlight;
#[derive(Component)]
struct EyeOverlay;
#[derive(Component)]
struct StaffPivot;
#[derive(Component)]
struct StaffTip;

/// Halos in one mesh, and the orbs of each picture in another: a cascade has hundreds of bodies,
/// and a sprite for each of them cost more than all of their marks.
/// Scratch vectors retain their capacity, even across a burst of bodies.
/// No idle mesh is created before there is a visible projectile.
#[derive(Default)]
struct ProjectileLayer {
    halos: Option<QuadBatch>,
    orbs: Vec<OrbLayer>,
    /// The age of each body, by ID, now and in the frame before.
    ages: Vec<(BodyId, f32)>,
    before: Vec<(BodyId, f32)>,
    generation: u64,
}

struct OrbLayer {
    picture: (ProjectileShape, ElementColors, u8),
    size: Vec2,
    batch: QuadBatch,
}

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_art).add_systems(
            Update,
            (sync_artificers, show_crowns, sync_projectiles)
                .chain()
                .in_set(GameSet::Sprites),
        );
    }
}

fn image(w: u32, h: u32, px: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

fn rgba(c: &str) -> [u8; 4] {
    let [r, g, b] = hex(c);
    [r, g, b, 255]
}

fn rgb_rgba(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn darken(c: [u8; 4], pct: u16) -> [u8; 4] {
    let k = 100u16.saturating_sub(pct);
    [
        ((u16::from(c[0]) * k) / 100) as u8,
        ((u16::from(c[1]) * k) / 100) as u8,
        ((u16::from(c[2]) * k) / 100) as u8,
        c[3],
    ]
}

/// Eye centre in silhouette coordinates `(x_mid_2x, y)` for the dynamic eye overlay.
/// `x_mid_2x` is twice the horizontal midpoint (so integer pixel centres stay exact).
fn eye_coords(arch: Archetype, pose: Pose) -> (i32, i32) {
    let sp = pose_spec(pose);
    let x0 = match arch {
        Archetype::PlagueAlchemist => 6 + sp.body_dx,
        _ => 7 + sp.body_dx,
    };
    let y = (7 + sp.head_dy).clamp(1, 16);
    (x0, y)
}

/// Renders one `18×22` occultist sprite (`16×20` silhouette + 1 px 4-neighbour `rim`).
/// Base orientation faces right (`+x`).
fn artificer_pixels(arch: Archetype, pose: Pose, rim: [u8; 4]) -> Vec<u8> {
    let (w, h) = (WIZ_W as i32, WIZ_H as i32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut set_sil = |x: i32, y: i32, c: [u8; 4]| {
        if !(0..16).contains(&x) || !(0..20).contains(&y) {
            return;
        }
        let ix = x + 1;
        let iy = y + 1;
        let i = ((iy * w + ix) * 4) as usize;
        px[i..i + 4].copy_from_slice(&c);
    };
    let span = |set: &mut dyn FnMut(i32, i32, [u8; 4]), x0: i32, x1: i32, y: i32, c: [u8; 4]| {
        for x in x0..=x1 {
            set(x, y, c);
        }
    };

    let sp = pose_spec(pose);
    let dx = sp.body_dx;
    let hdy = sp.head_dy;
    let bdy = sp.body_dy;

    let hat_dk = rgba("#0F111A");
    let hat_mid = rgba("#171B26");
    let hat_rim = rgba("#2D3347");
    let brass = rgba("#B89352");
    let brass_hi = rgba("#E4C07A");
    let wax = rgba("#C93636");
    let face = rgba("#090A0F");
    let boot = rgba("#0C0D12");
    let boot_toe = rgba("#262A38");
    let sash = darken(rim, 22);

    let (cloak_dk, cloak_mid, cloak_hi) = match arch {
        Archetype::Lamplighter => (rgba("#10131C"), rgba("#1C2130"), rgba("#32384D")),
        Archetype::PlagueAlchemist => (rgba("#141218"), rgba("#211E27"), rgba("#363140")),
        Archetype::CinderFriar => (rgba("#0D0E14"), rgba("#181A24"), rgba("#333747")),
        Archetype::WaxSealMedium => (rgba("#1B111A"), rgba("#2D1B29"), rgba("#472B3F")),
    };

    // --- 1. Boots (y = 18..19, planted unless hovering/striding) ---
    let draw_boot = |set: &mut dyn FnMut(i32, i32, [u8; 4]), bx: i32, by: i32| {
        set(bx, by, boot);
        set(bx + 1, by, boot);
        set(bx, by + 1, boot);
        set(bx + 1, by + 1, boot_toe);
    };
    match sp.boots {
        BootPose::Neutral => {
            draw_boot(&mut set_sil, 4 + dx, 18);
            draw_boot(&mut set_sil, 9 + dx, 18);
        }
        BootPose::StrideA => {
            draw_boot(&mut set_sil, 3 + dx, 18);
            draw_boot(&mut set_sil, 10 + dx, 18);
        }
        BootPose::Pass => {
            draw_boot(&mut set_sil, 6 + dx, 17);
            draw_boot(&mut set_sil, 8 + dx, 18);
        }
        BootPose::StrideB => {
            draw_boot(&mut set_sil, 5 + dx, 17);
            draw_boot(&mut set_sil, 8 + dx, 18);
        }
        BootPose::Hover => {
            // Boots tucked slightly inward and hanging down beneath the billowing hem.
            draw_boot(&mut set_sil, 5 + dx, 18);
            draw_boot(&mut set_sil, 8 + dx, 18);
        }
        BootPose::Brace => {
            draw_boot(&mut set_sil, 3 + dx, 18);
            draw_boot(&mut set_sil, 10 + dx, 18);
        }
    }

    // --- 2. Trench-cloak / mantle (y = 9..17, shifted by bdy) ---
    let collar_y = 9 + hdy.max(bdy);
    let hem_y = match sp.boots {
        BootPose::Hover => 16,
        _ => 17 + bdy,
    };
    for y in collar_y..=hem_y {
        let row = (y - collar_y).max(0);
        let spread = row / 3;
        let mut x0 = 4 - spread + dx;
        let mut x1 = 11 + spread + dx;
        // Hem animation beats.
        if y >= hem_y - 2 {
            match sp.hem {
                HemPose::Neutral => {}
                HemPose::FlareBack => x0 -= 1,
                HemPose::HoverOut => {
                    x0 -= 1;
                    x1 += 1;
                }
                HemPose::HoverIn => {
                    x0 += 1;
                    if y == hem_y {
                        x1 -= 1;
                    }
                }
            }
        }
        span(&mut set_sil, x0, x1, y, cloak_mid);
        // Chiaroscuro shading: dark trailing edge, lit leading edge & shoulder.
        set_sil(x0, y, cloak_dk);
        set_sil(x1, y, cloak_hi);
        if row <= 2 {
            set_sil(x1 - 1, y, cloak_hi);
        }
        // Centre trench-coat fold & hem split so boots read clearly.
        if row >= 3 {
            set_sil(7 + dx, y, cloak_dk);
        }
        if y == hem_y {
            set_sil(7 + dx, y, face);
            set_sil(8 + dx, y, face);
        }
    }

    // Darkened 2 px team-colour collar sash inside the silhouette.
    set_sil(7 + dx, collar_y, sash);
    set_sil(8 + dx, collar_y, sash);

    // Archetype torso details.
    match arch {
        Archetype::Lamplighter => {
            // High collar rim + 2 px tarnished brass chest clasp.
            set_sil(4 + dx, collar_y, cloak_hi);
            set_sil(11 + dx, collar_y, cloak_hi);
            set_sil(8 + dx, collar_y + 1, brass);
            set_sil(9 + dx, collar_y + 1, brass_hi);
        }
        Archetype::PlagueAlchemist => {
            // Diagonal leather/brass strap across chest to an acid-green hip vial glint.
            set_sil(5 + dx, collar_y + 1, brass);
            set_sil(6 + dx, collar_y + 2, brass);
            set_sil(7 + dx, collar_y + 3, brass);
            set_sil(8 + dx, collar_y + 4, brass);
            set_sil(9 + dx, collar_y + 5, rgba("#80FF33"));
            set_sil(9 + dx, collar_y + 6, rgba("#3A8C18"));
        }
        Archetype::CinderFriar => {
            // Jagged 1 px tattered shoulder fringe + iron belt clasp.
            set_sil(3 + dx, collar_y + 1, cloak_dk);
            set_sil(12 + dx, collar_y + 1, cloak_hi);
            set_sil(2 + dx, collar_y + 3, cloak_dk);
            set_sil(13 + dx, collar_y + 3, cloak_mid);
            let belt_y = collar_y + 4;
            span(&mut set_sil, 4 + dx, 11 + dx, belt_y, rgba("#2B3042"));
            set_sil(8 + dx, belt_y, rgba("#9CA3B8"));
            set_sil(9 + dx, belt_y, rgba("#E6DEC8"));
        }
        Archetype::WaxSealMedium => {
            // Structured mantle lapel + brass clasp.
            set_sil(8 + dx, collar_y + 1, brass);
            set_sil(9 + dx, collar_y + 1, brass_hi);
            set_sil(10 + dx, collar_y + 2, cloak_hi);
        }
    }

    // --- 3. Head, Face, Eyes & Headgear (y = 0..8, shifted by hdy) ---
    let (ex0, ey) = eye_coords(arch, pose);
    match arch {
        Archetype::Lamplighter => {
            // Shadowed face (7 px wide so leading eye has dark backing).
            for y in 6..=8 {
                span(&mut set_sil, 5 + dx, 11 + dx, y + hdy, face);
            }
            // Crooked pointed witch crown.
            let crown = [
                (6 + sp.hat_trail, 7 + sp.hat_trail),
                (6 + sp.hat_trail, 8),
                (6, 9),
                (5, 10),
            ];
            for (i, &(c0, c1)) in crown.iter().enumerate() {
                let y = i as i32 + hdy;
                span(&mut set_sil, c0 + dx, c1 + dx, y, hat_mid);
                set_sil(c0 + dx, y, hat_dk);
                set_sil(c1 + dx, y, hat_rim);
            }
            // Brass hatband + 1 px bright brass buckle.
            span(&mut set_sil, 5 + dx, 10 + dx, 4 + hdy, brass);
            set_sil(9 + dx, 4 + hdy, brass_hi);
            // Wide noir brim (lifts in hover, tilts on hurt).
            let by = 5 + hdy + sp.brim_lift;
            if sp.brim_tilt {
                span(&mut set_sil, 1 + dx, 7 + dx, by + 1, hat_dk);
                span(&mut set_sil, 8 + dx, 14 + dx, by, hat_mid);
                span(&mut set_sil, 12 + dx, 14 + dx, by, hat_rim);
            } else {
                span(&mut set_sil, 1 + dx, 14 + dx, by, hat_mid);
                span(&mut set_sil, 1 + dx, 4 + dx, by, hat_dk);
                span(&mut set_sil, 11 + dx, 14 + dx, by, hat_rim);
            }
            // Warm amber pinpoint eyes.
            let eye = rgba("#FFD059");
            set_sil(ex0, ey, eye);
            set_sil(ex0 + 3, ey, eye);
        }
        Archetype::PlagueAlchemist => {
            // Deep rounded hood (no wide brim).
            let hood = [
                (6 + sp.hat_trail, 9),
                (5 + sp.hat_trail, 10),
                (4, 10),
                (4, 11),
                (4, 11),
            ];
            for (i, &(c0, c1)) in hood.iter().enumerate() {
                let y = 1 + i as i32 + hdy + sp.brim_lift.min(0);
                span(&mut set_sil, c0 + dx, c1 + dx, y, hat_mid);
                set_sil(c0 + dx, y, hat_dk);
                set_sil(c1 + dx, y, hat_rim);
            }
            // Shadowed face under hood + trailing hood fold.
            for y in 6..=8 {
                span(&mut set_sil, 4 + dx, 10 + dx, y + hdy, face);
                set_sil(4 + dx, y + hdy, hat_mid);
            }
            // 3 px ivory porcelain plague beak jutting forward in facing direction.
            let beak_hi = rgba("#E6DEC8");
            let beak_sh = rgba("#9CA3B8");
            let tilt_y = i32::from(sp.brim_tilt);
            span(&mut set_sil, 10 + dx, 11 + dx, 6 + hdy - tilt_y, beak_hi);
            span(&mut set_sil, 10 + dx, 13 + dx, 7 + hdy - tilt_y, beak_hi);
            span(&mut set_sil, 10 + dx, 12 + dx, 8 + hdy - tilt_y, beak_sh);
            // Warm amber eyes peering past the mask.
            let eye = rgba("#FFD059");
            set_sil(ex0, ey, eye);
            set_sil(ex0 + 3, ey, eye);
        }
        Archetype::CinderFriar => {
            // Tall pointed brimless monk cowl.
            let cowl = [
                (7 + sp.hat_trail, 8 + sp.hat_trail),
                (6 + sp.hat_trail, 9),
                (5, 10),
                (4, 11),
                (4, 11),
                (4, 11),
            ];
            for (i, &(c0, c1)) in cowl.iter().enumerate() {
                let y = i as i32 + hdy + sp.brim_lift.min(0);
                span(&mut set_sil, c0 + dx, c1 + dx, y, hat_mid);
                set_sil(c0 + dx, y, hat_dk);
                set_sil(c1 + dx, y, hat_rim);
            }
            // Deep shadowed face framed by cowl drapes.
            for y in 6..=8 {
                span(&mut set_sil, 5 + dx, 11 + dx, y + hdy, face);
                set_sil(4 + dx, y + hdy, hat_dk);
                set_sil(11 + dx, y + hdy, hat_mid);
            }
            // Twin blazing ember eyes.
            let eye = rgba("#FF8C24");
            set_sil(ex0, ey, eye);
            set_sil(ex0 + 3, ey, eye);
        }
        Archetype::WaxSealMedium => {
            // Shadowed face.
            for y in 6..=8 {
                span(&mut set_sil, 5 + dx, 11 + dx, y + hdy, face);
            }
            // Tall structured occult fedora / tricorne crown with subtle top crease.
            for i in 0..4 {
                let y = i + hdy;
                let shift = if i == 0 { sp.hat_trail } else { 0 };
                span(&mut set_sil, 5 + dx + shift, 10 + dx + shift, y, hat_mid);
                set_sil(5 + dx + shift, y, hat_dk);
                set_sil(10 + dx + shift, y, hat_rim);
            }
            set_sil(7 + dx + sp.hat_trail, hdy, hat_dk);
            set_sil(8 + dx + sp.hat_trail, hdy, hat_dk);
            // Brass band + 1 px crimson wax seal on the leading side.
            span(&mut set_sil, 5 + dx, 10 + dx, 4 + hdy, brass);
            set_sil(9 + dx, 4 + hdy, wax);
            // Structured brim with upturned back curl.
            let by = 5 + hdy + sp.brim_lift;
            if sp.brim_tilt {
                span(&mut set_sil, 2 + dx, 7 + dx, by + 1, hat_dk);
                span(&mut set_sil, 8 + dx, 14 + dx, by, hat_mid);
                span(&mut set_sil, 12 + dx, 14 + dx, by, hat_rim);
            } else {
                set_sil(2 + dx, by - 1, hat_mid);
                span(&mut set_sil, 2 + dx, 14 + dx, by, hat_mid);
                span(&mut set_sil, 2 + dx, 4 + dx, by, hat_dk);
                span(&mut set_sil, 11 + dx, 14 + dx, by, hat_rim);
            }
            // Warm parchment trailing eye + bright brass monocle leading eye.
            set_sil(ex0, ey, rgba("#E6DEC8"));
            set_sil(ex0 + 3, ey, brass_hi);
            set_sil(ex0 + 3, ey + 1, brass);
        }
    }

    finish_body(px, pose, rim)
}

/// The same hit feedback and player rim apply to procedural and player-painted art.
fn finish_body(mut px: Vec<u8>, pose: Pose, rim: [u8; 4]) -> Vec<u8> {
    let (w, h) = (WIZ_W as i32, WIZ_H as i32);
    // HurtFlash converts every opaque body pixel to crisp white so `Sprite::color` can flash
    // pure white → crimson over dark robes.
    if pose == Pose::HurtFlash {
        let white = rgba("#F8FAFC");
        for chunk in px.chunks_exact_mut(4) {
            if chunk[3] == 255 {
                chunk.copy_from_slice(&white);
            }
        }
    }

    // --- 4. Mandatory 1 px player-colour 4-neighbour rim outline ---
    let opaque = |buf: &[u8], x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && buf[((y * w + x) * 4 + 3) as usize] == 255
    };
    let snapshot = px.clone();
    for y in 0..h {
        for x in 0..w {
            if !opaque(&snapshot, x, y)
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| opaque(&snapshot, x + dx, y + dy))
            {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&rim);
            }
        }
    }
    px
}

/// Builds an artificer sprite image with `outline_width` (`1` or `2` px) rim thickness.
/// A pixel of basalt ink outside the seat colour separates it from bright clouds.
/// On dark stone it recedes. Bake both rings once, centred on the same pixel grid.
fn artificer_image(arch: Archetype, pose: Pose, rim: [u8; 4], outline_width: u8) -> Image {
    outlined_image(artificer_pixels(arch, pose, rim), rim, outline_width)
}

fn outlined_image(base: Vec<u8>, rim: [u8; 4], outline_width: u8) -> Image {
    let (w, h, pixels) = if outline_width > 1 {
        bordered(WIZ_W, WIZ_H, &base, rim)
    } else {
        (WIZ_W, WIZ_H, base)
    };
    let (w, h, pixels) = bordered(w, h, &pixels, rgba("#0A0C10"));
    image(w, h, pixels)
}

/// Grow the silhouette by one four-neighbour ring, leaving the source intact.
fn bordered(w: u32, h: u32, pixels: &[u8], color: [u8; 4]) -> (u32, u32, Vec<u8>) {
    let stride = (w + 2) as usize * 4;
    let mut out = vec![0; stride * (h + 2) as usize];
    for (y, row) in pixels.chunks_exact(w as usize * 4).enumerate() {
        for (x, pixel) in row.chunks_exact(4).enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let i = (y + 1) * stride + (x + 1) * 4;
            out[i..i + 4].copy_from_slice(pixel);
            for j in [i - 4, i + 4, i - stride, i + stride] {
                if out[j + 3] == 0 {
                    out[j..j + 4].copy_from_slice(&color);
                }
            }
        }
    }
    (w + 2, h + 2, out)
}

/// Wardrobe coordinates: robe at (2,8), hat over it at (0,0). Move whole rows of
/// cloth so painted motifs survive the shuffle. Keep the outer pixel free for the rim.
fn painted_body(skin: &content::Skin, pose: Pose, rim: [u8; 4]) -> Vec<u8> {
    let sp = pose_spec(pose);
    let mut px = vec![0; (WIZ_W * WIZ_H * 4) as usize];
    let mut put = |x: i32, y: i32, index| {
        if let Some(rgb) = content::skin::resolve_pixel(index, &skin.custom) {
            let i = (((y + 1) * WIZ_W as i32 + x + 1) * 4) as usize;
            px[i..i + 4].copy_from_slice(&rgb_rgba(rgb));
        }
    };
    for (i, &index) in skin.robe.iter().enumerate() {
        let (x, y) = ((i % 12) as i32, (i / 12) as i32);
        let sway = if y < 9 {
            0
        } else {
            match pose {
                Pose::WalkA | Pose::Hover0 | Pose::Cast | Pose::Hurt | Pose::HurtFlash => -1,
                Pose::WalkB | Pose::Hover1 => 1,
                _ => 0,
            }
        };
        put(2 + x + sp.body_dx + sway, 8 + y + sp.body_dy, index);
    }
    // A wide brim touching the canvas edge has no room to trail.
    let dx = if skin.hat.iter().step_by(16).any(|&p| p != 0) {
        0
    } else {
        sp.hat_trail
    };
    let dy = if skin.hat[..16].iter().any(|&p| p != 0) {
        sp.head_dy.max(0)
    } else {
        sp.head_dy
    };
    for (i, &index) in skin.hat.iter().enumerate() {
        put((i % 16) as i32 + dx, (i / 16) as i32 + dy, index);
    }
    finish_body(px, pose, rim)
}

fn painted_focus(skin: &content::Skin) -> Option<Image> {
    // Keep the stock shaft for an erased Focus so aim remains legible.
    if skin.focus.iter().all(|&p| p == 0) {
        return None;
    }
    let px = skin
        .focus
        .iter()
        .flat_map(|&p| content::skin::resolve_pixel(p, &skin.custom).map_or([0; 4], rgb_rgba))
        .collect();
    Some(image(10, 4, px))
}

fn bake_painted(
    skins: &[Option<content::Skin>],
    hexes: &[String],
    outline_width: u8,
    images: &mut Assets<Image>,
) -> Vec<Option<PaintedArt>> {
    skins
        .iter()
        .enumerate()
        .map(|(seat, skin)| {
            let skin = skin.as_ref()?;
            let rim = rgba(hexes.get(seat)?);
            Some(PaintedArt {
                frames: ALL_POSES.map(|pose| {
                    images.add(outlined_image(
                        painted_body(skin, pose, rim),
                        rim,
                        outline_width,
                    ))
                }),
                focus: painted_focus(skin).map(|img| images.add(img)),
            })
        })
        .collect()
}

impl SpriteArt {
    /// A dummy has a team colour but no seat. Never use its team as a skin index.
    fn look(
        &self,
        seat: Option<sim::SeatId>,
        team: sim::TeamId,
    ) -> (&[Handle<Image>; POSE_COUNT], &Handle<Image>) {
        if let Some(art) = seat
            .and_then(|s| self.painted.get(usize::from(s.0)))
            .and_then(Option::as_ref)
        {
            return (&art.frames, art.focus.as_ref().unwrap_or(&self.staff));
        }
        let index = usize::from(seat.map_or(team.0, |s| s.0));
        (&self.artificers[index % self.artificers.len()], &self.staff)
    }
}

fn bake_artificers(
    hexes: &[String],
    outline_width: u8,
    images: &mut Assets<Image>,
) -> Vec<[Handle<Image>; POSE_COUNT]> {
    hexes
        .iter()
        .enumerate()
        .map(|(seat, c)| {
            let rim = rgba(c);
            let arch = Archetype::from_seat(seat);
            ALL_POSES.map(|pose| images.add(artificer_image(arch, pose, rim, outline_width)))
        })
        .collect()
}

/// Builds the `10×1` staff texture: gloved hand at pivot, wood shaft, tarnished brass ferrule.
fn staff_image() -> Image {
    let hand = rgba("#262A38");
    let wood = rgba("#805536");
    let grain = rgba("#634028");
    let ferrule = rgba("#B89352");
    let collar = rgba("#E4C07A");
    let row = [
        hand, wood, grain, wood, wood, grain, wood, wood, ferrule, collar,
    ];
    let mut px = Vec::with_capacity(10 * 4);
    for c in row {
        px.extend_from_slice(&c);
    }
    image(10, 1, px)
}

/// The crown of a Live Trial's leader, over the team sigil.
fn crown_image() -> Image {
    let mut px = Vec::with_capacity(9 * 6 * 4);
    for c in crate::juice::leader::CROWN.into_iter().flatten() {
        px.extend_from_slice(match c {
            b'i' => &[9, 10, 15, 255],
            b'g' => &[255, 214, 92, 255],
            b'b' => &[190, 128, 48, 255],
            _ => &[0, 0, 0, 0],
        });
    }
    image(9, 6, px)
}

/// Builds the `5×5` team diamond sigil (`3×3` white diamond inside `1 px #090A0F` ink outline).
fn pip_image() -> Image {
    let ink = rgba("#090A0F");
    let fill = [255, 255, 255, 255];
    let clear = [0, 0, 0, 0];
    let mut px = Vec::with_capacity(5 * 5 * 4);
    for y in 0..5i32 {
        for x in 0..5i32 {
            let d = (x - 2).abs() + (y - 2).abs();
            let c = match d {
                0..=1 => fill,
                2 => ink,
                _ => clear,
            };
            px.extend_from_slice(&c);
        }
    }
    image(5, 5, px)
}

/// The sign of a teammate: a cream shield, 7×8 in a `1 px` ink outline. Shape and size tell it from a
/// rival's small diamond without any colour.
pub(crate) fn ally_shield_image() -> Image {
    #[rustfmt::skip]
    let rows = [
        ".#######.",
        "#ooooooo#",
        "#ooooooo#",
        "#ooooooo#",
        "#ooooooo#",
        "#ooooooo#",
        ".#ooooo#.",
        "..#ooo#..",
        "...#o#...",
        "....#....",
    ];
    let px = rows.iter().flat_map(|r| r.bytes()).flat_map(|c| match c {
        b'#' => rgba("#090A0F"),
        b'o' => rgba("#FFF4D6"),
        _ => [0, 0, 0, 0],
    });
    image(9, 10, px.collect())
}

/// Whether `w` fights beside the player at this screen: another seat of the same team.
pub(crate) fn is_ally(
    w: &ArtificerView,
    local: Option<sim::SeatId>,
    all: &[ArtificerView],
) -> bool {
    local.is_some() && w.seat != local && all.iter().any(|me| me.seat == local && me.team == w.team)
}

/// Height of the middle of a shield over the middle of its Artificer, half its height, and the room
/// that two signs need beside each other.
const SHIELD_UP: f32 = 17.0;
const SHIELD_HALF: f32 = 5.0;
const SHIELD_ROOM: f32 = 10.0;

/// How far the shield of `w` moves up, so that teammates on one spot show one shield each: a pile, the
/// lowest id at the bottom.
fn shield_lift(w: &ArtificerView, local: Option<sim::SeatId>, all: &[ArtificerView]) -> f32 {
    let below = |o: &&ArtificerView| {
        o.id < w.id
            && o.alive
            && is_ally(o, local, all)
            && ((o.pos.x - w.pos.x).abs() as f32) < SHIELD_ROOM
            && ((o.pos.y - w.pos.y).abs() as f32) < SHIELD_ROOM
    };
    all.iter().filter(below).count() as f32 * (2.0 * SHIELD_HALF + 1.0)
}

fn show_crowns(actors: Res<Actors>, mut crowns: Query<(&Crown, &mut Visibility)>) {
    for (crown, mut vis) in &mut crowns {
        let want = if actors.leaders.contains(&crown.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
}

/// How far "YOU" over the player `me` moves up, to stand on the shields that would cover it.
pub(crate) fn you_lift(me: &ArtificerView, all: &[ArtificerView]) -> f32 {
    // The mark reaches from here over the middle of the player to there, half as wide as that.
    const YOU_FROM: f32 = 24.0;
    const YOU_TO: f32 = 38.0;
    const YOU_HALF: f32 = 9.0;
    let mut lift = 0.0f32;
    for w in all.iter().filter(|w| w.alive && is_ally(w, me.seat, all)) {
        let up = (me.pos.y - w.pos.y) as f32 + SHIELD_UP + shield_lift(w, me.seat, all);
        let (low, high) = (up - SHIELD_HALF, up + SHIELD_HALF);
        let beside = ((w.pos.x - me.pos.x).abs() as f32) >= YOU_HALF + SHIELD_HALF;
        if !beside && low < YOU_TO && high + 1.0 > YOU_FROM {
            lift = lift.max(high + 1.0 - YOU_FROM);
        }
    }
    lift
}

/// Builds the `4×1` dynamic eye-pair overlay (two bright pixels 2 px apart, tinted per state).
fn eye_pair_image() -> Image {
    let mut px = vec![0u8; 4 * 4];
    px[0..4].copy_from_slice(&[255, 255, 255, 255]);
    px[12..16].copy_from_slice(&[255, 255, 255, 255]);
    image(4, 1, px)
}

/// Builds a `29×29` (`radius 14 px`) soft radial lantern glow for the active caster's boots.
/// White RGB with smooth radial falloff, tinted to `player_color` at 25% alpha at draw time.
fn footlight_image() -> Image {
    const D: i32 = 29;
    const R: f32 = 14.0;
    let c = (D - 1) as f32 / 2.0;
    let mut px = Vec::with_capacity((D * D * 4) as usize);
    for y in 0..D {
        for x in 0..D {
            let dist = ((x as f32 - c).hypot(y as f32 - c) / R).min(1.0);
            let falloff = (1.0 - dist).powf(1.8);
            let a = (falloff * 255.0).round().clamp(0.0, 255.0) as u8;
            px.extend_from_slice(&[255, 255, 255, a]);
        }
    }
    image(D as u32, D as u32, px)
}

/// Builds a `19×19` (`radius 9 px`) blazing radial arcane glow halo for flying projectiles.
fn projectile_glow_image() -> Image {
    const D: i32 = HALO_DIAMETER;
    const R: f32 = 9.0;
    let c = (D - 1) as f32 / 2.0;
    let mut px = Vec::with_capacity((D * D * 4) as usize);
    for y in 0..D {
        for x in 0..D {
            let dist = ((x as f32 - c).hypot(y as f32 - c) / R).min(1.0);
            let falloff = (1.0 - dist).powf(1.35);
            let a = (falloff * 255.0).round().clamp(0.0, 255.0) as u8;
            px.extend_from_slice(&[255, 255, 255, a]);
        }
    }
    image(D as u32, D as u32, px)
}

/// Builds one of Neon's 4 tiny ink-rimmed projectile silhouettes for `(shape, el, frame)`.
fn projectile_image(shape: ProjectileShape, el: ElementColors, frame: u8) -> Image {
    let ink = rgba("#090A0F");
    let clear = [0, 0, 0, 0];
    let tip = rgb_rgba(el.tip);
    let ring = rgb_rgba(el.ring);
    let core = rgb_rgba(el.core);

    match shape {
        ProjectileShape::Bolt => {
            // 5×5 high-contrast diamond/orb: hot core, element ring, 1 px ink rim.
            let mut px = Vec::with_capacity(5 * 5 * 4);
            for y in 0..5i32 {
                for x in 0..5i32 {
                    let (ax, ay) = ((x - 2).abs(), (y - 2).abs());
                    let c = if ax == 2 && ay == 2 {
                        clear
                    } else if ax == 2 || ay == 2 {
                        ink
                    } else if ax == 0 && ay == 0 {
                        core
                    } else if ax + ay == 1 {
                        tip
                    } else {
                        ring
                    };
                    px.extend_from_slice(&c);
                }
            }
            image(5, 5, px)
        }
        ProjectileShape::Flask => {
            // 5×6 tiny apothecary bottle: cork, pale glass neck, glowing 3×3 liquid belly, ink rim.
            let cork = rgba("#805536");
            let glass = rgba("#CFEFFA");
            #[rustfmt::skip]
            let grid: [[ [u8; 4]; 5 ]; 6] = [
                [clear, ink,  cork,  ink,  clear],
                [clear, ink,  glass, ink,  clear],
                [ink,   ring, core,  ring, ink  ],
                [ink,   tip,  core,  ring, ink  ],
                [ink,   ring, ring,  ring, ink  ],
                [clear, ink,  ink,   ink,  clear],
            ];
            let mut px = Vec::with_capacity(5 * 6 * 4);
            for row in grid {
                for c in row {
                    px.extend_from_slice(&c);
                }
            }
            image(5, 6, px)
        }
        ProjectileShape::Bomb | ProjectileShape::Canister => {
            // 6×6 round dark-iron shell with flickering 2 px top fuse spark.
            let iron_dk = rgba("#2B2E3B");
            let iron_mid = rgba("#43485C");
            let iron_hi = rgba("#636A85");
            let (s0, s1) = if frame.is_multiple_of(2) {
                (core, tip)
            } else {
                (tip, core)
            };
            let (win_l, win_r) = if shape == ProjectileShape::Canister {
                (tip, core)
            } else {
                (iron_mid, iron_mid)
            };
            #[rustfmt::skip]
            let grid: [[ [u8; 4]; 6 ]; 6] = [
                [clear, clear, s0,      s1,      clear,    clear],
                [clear, ink,   ink,     ink,     ink,      clear],
                [ink,   iron_dk, iron_hi, iron_mid, iron_dk, ink],
                [ink,   iron_dk, win_l,   win_r,    iron_dk, ink],
                [ink,   iron_dk, iron_dk, iron_dk,  iron_dk, ink],
                [clear, ink,   ink,     ink,     ink,      clear],
            ];
            let mut px = Vec::with_capacity(6 * 6 * 4);
            for row in grid {
                for c in row {
                    px.extend_from_slice(&c);
                }
            }
            image(6, 6, px)
        }
        ProjectileShape::Saw => {
            // 7×7 spinning metallic 4-tooth star inside 1 px ink rim.
            let steel = rgba("#9CA3B8");
            let edge = rgba("#E6DEC8");
            let hub = rgba("#FFFFFF");
            #[rustfmt::skip]
            let grid: [[ [u8; 4]; 7 ]; 7] = [
                [clear, clear, ink,   ink,   ink,   clear, clear],
                [clear, clear, ink,   edge,  ink,   clear, clear],
                [ink,   ink,   steel, tip,   steel, ink,   ink  ],
                [ink,   edge,  tip,   hub,   tip,   edge,  ink  ],
                [ink,   ink,   steel, tip,   steel, ink,   ink  ],
                [clear, clear, ink,   edge,  ink,   clear, clear],
                [clear, clear, ink,   ink,   ink,   clear, clear],
            ];
            let mut px = Vec::with_capacity(7 * 7 * 4);
            for row in grid {
                for c in row {
                    px.extend_from_slice(&c);
                }
            }
            image(7, 7, px)
        }
        ProjectileShape::Mine => {
            // 5×5 dark brass diamond with pulsing crimson/element centre rune.
            let brass_dk = rgba("#473923");
            let brass = rgba("#B89352");
            let rune = if frame.is_multiple_of(2) {
                rgba("#C93636")
            } else {
                core
            };
            #[rustfmt::skip]
            let grid: [[ [u8; 4]; 5 ]; 5] = [
                [clear, ink,      ink,   ink,      clear],
                [ink,   brass_dk, brass, brass_dk, ink  ],
                [ink,   brass,    rune,  brass,    ink  ],
                [ink,   brass_dk, brass, brass_dk, ink  ],
                [clear, ink,      ink,   ink,      clear],
            ];
            let mut px = Vec::with_capacity(5 * 5 * 4);
            for row in grid {
                for c in row {
                    px.extend_from_slice(&c);
                }
            }
            image(5, 5, px)
        }
    }
}

fn make_art(
    mut commands: Commands,
    cfg: Res<crate::config::Config>,
    data: Res<GameData>,
    mut images: ResMut<Assets<Image>>,
) {
    let outline_width = cfg.fx.outline_width.clamp(1, 2);
    let colorblind = cfg.fx.colorblind.min(3);
    let hexes =
        crate::palette::colorblind_player_hexes(&data.present.render.player_colors, colorblind);
    let artificers = bake_artificers(&hexes, outline_width, &mut images);
    commands.insert_resource(SpriteArt {
        artificers,
        staff: images.add(staff_image()),
        match_generation: 0,
        lab_generation: 0,
        painted: Vec::new(),
        tip: images.add(image(2, 2, [255u8; 4].repeat(4))),
        pip: images.add(pip_image()),
        crown: images.add(crown_image()),
        ally: images.add(ally_shield_image()),
        eye_pair: images.add(eye_pair_image()),
        footlight: images.add(footlight_image()),
        proj_glow: images.add(projectile_glow_image()),
        player_colors: hexes.iter().map(|c| crate::palette::hex_color(c)).collect(),
        outline_width,
        colorblind,
        projectiles: BTreeMap::new(),
    });
}

#[derive(bevy::ecs::system::SystemParam)]
struct ArtSyncRes<'w> {
    lab: Option<Res<'w, crate::hub::Lab>>,
    cfg: Res<'w, crate::config::Config>,
    data: Res<'w, GameData>,
    clock: Res<'w, SimClock>,
    time_scale: Option<Res<'w, crate::juice::PresentationTimeScale>>,
    art: Option<ResMut<'w, SpriteArt>>,
    images: ResMut<'w, Assets<Image>>,
}

/// Returns `true` only when the active Artificer belongs to a locally controlled human seat in
/// an interactive aiming phase (`Action` or `Sandbox`), never on bot, LLM, or remote turns.
pub(crate) fn is_local_human_turn(actors: &Actors, live_human_turn: bool) -> bool {
    let Some(t) = actors.turn else {
        return actors.stand_in;
    };
    if !matches!(t.phase, sim::TurnPhase::Action | sim::TurnPhase::Sandbox) {
        return false;
    }
    if actors.match_generation > 0 {
        if !live_human_turn {
            return false;
        }
        match (actors.local_seat, t.active_seat) {
            (Some(local), Some(active)) => local == active,
            (Some(_), None) => t.phase == sim::TurnPhase::Sandbox,
            (None, _) => false,
        }
    } else {
        true
    }
}

/// Pure presentation resolver for one Artificer's facing, staff angle, charge, and spell slot.
/// Local mouse/charge/wand state ONLY affects the active Artificer when `is_local_active == true`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArtificerAimView {
    pub facing_left: bool,
    pub staff_angle: f32,
    pub charge: Option<f32>,
    pub spell_slot: u8,
}

pub(crate) fn resolve_artificer_aim(
    is_local_active: bool,
    sim_facing: Facing,
    cast_t: f32,
    cast_dir: Vec2,
    last_cast_slot: u8,
    input: &LocalInput,
) -> ArtificerAimView {
    let facing_left = if is_local_active {
        input.aim_dir.x < 0.0
    } else {
        sim_facing == Facing::Left
    };
    let charge = if is_local_active {
        input.charge()
    } else {
        None
    };
    let spell_slot = if is_local_active {
        input.wand
    } else {
        last_cast_slot
    };
    let staff_angle = if is_local_active {
        input.aim_dir.to_angle()
    } else if cast_t > 0.0 && cast_dir.length_squared() > 0.01 {
        cast_dir.to_angle()
    } else if facing_left {
        (-145.0f32).to_radians()
    } else {
        (-35.0f32).to_radians()
    };
    ArtificerAimView {
        facing_left,
        staff_angle,
        charge,
        spell_slot,
    }
}

fn angle_to_world_dir(aim: sim::Angle) -> Vec2 {
    let rad = f32::from(aim) * std::f32::consts::TAU / 65536.0;
    Vec2::new(rad.cos(), rad.sin())
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync_artificers(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut res: ArtSyncRes,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    mut artificers: Query<(
        Entity,
        &ArtificerSprite,
        &mut ArtificerAnim,
        &mut Transform,
        &mut Sprite,
        &mut Visibility,
        &Children,
    )>,
    mut staffs: Query<
        (&mut Transform, &mut Visibility, &mut Sprite),
        (
            With<StaffPivot>,
            Without<ArtificerSprite>,
            Without<StaffTip>,
            Without<TeamPip>,
            Without<EyeOverlay>,
            Without<Footlight>,
        ),
    >,
    mut tips: Query<
        (&mut Sprite, &mut Transform),
        (
            With<StaffTip>,
            Without<ArtificerSprite>,
            Without<StaffPivot>,
            Without<TeamPip>,
            Without<EyeOverlay>,
            Without<Footlight>,
        ),
    >,
    mut pips: Query<
        (&mut Transform, &mut Sprite),
        (
            With<TeamPip>,
            Without<ArtificerSprite>,
            Without<StaffPivot>,
            Without<StaffTip>,
            Without<EyeOverlay>,
            Without<Footlight>,
        ),
    >,
    mut eyes: Query<
        (&mut Transform, &mut Sprite, &mut Visibility),
        (
            With<EyeOverlay>,
            Without<ArtificerSprite>,
            Without<StaffPivot>,
            Without<StaffTip>,
            Without<TeamPip>,
            Without<Footlight>,
        ),
    >,
    mut footlights: Query<
        (&mut Sprite, &mut Visibility),
        (
            With<Footlight>,
            Without<ArtificerSprite>,
            Without<StaffPivot>,
            Without<StaffTip>,
            Without<TeamPip>,
            Without<EyeOverlay>,
        ),
    >,
    staff_children: Query<&Children, With<StaffPivot>>,
    // Reads `crate::play`'s thread-local turn ownership & publishes rendered wand snapshots.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let Some(art) = res.art.as_deref_mut() else {
        return;
    };
    let cfg = &res.cfg;
    let data = &res.data;
    let clock = &res.clock;
    let time_scale = res.time_scale.as_deref();
    let images = &mut res.images;
    let want_outline = cfg.fx.outline_width.clamp(1, 2);
    let want_cb = cfg.fx.colorblind.min(3);
    let settings_changed = art.outline_width != want_outline || art.colorblind != want_cb;
    let practice = res.lab.as_deref().filter(|l| l.practice);
    let lab = res.lab.as_deref().filter(|l| l.visible);
    let lab_generation = lab.map_or(0, |l| l.art_revision);
    let changed_world =
        art.match_generation != actors.match_generation || art.lab_generation != lab_generation;
    if settings_changed || changed_world {
        let hexes =
            crate::palette::colorblind_player_hexes(&data.present.render.player_colors, want_cb);
        if settings_changed {
            art.artificers = bake_artificers(&hexes, want_outline, images);
        }
        art.match_generation = actors.match_generation;
        let mut baked =
            |skins: &[Option<content::Skin>]| bake_painted(skins, &hexes, want_outline, images);
        art.lab_generation = lab_generation;
        art.painted = if let Some(lab) = lab {
            if lab.shared {
                baked(&lab.shared_skins)
            } else {
                baked(std::slice::from_ref(&lab.skin))
            }
        } else {
            crate::replay::with_skins(actors.match_generation, baked)
                .or_else(|| {
                    crate::play::with_net(|n| {
                        if n.generation == actors.match_generation && n.generation != 0 {
                            bake_painted(&n.skins, &hexes, want_outline, images)
                        } else {
                            Vec::new()
                        }
                    })
                })
                .unwrap_or_default()
        };
        art.player_colors = hexes.iter().map(|c| crate::palette::hex_color(c)).collect();
        art.outline_width = want_outline;
        art.colorblind = want_cb;
    }
    let frozen = clock.hold > 0.0;
    let slow = time_scale.map_or(1.0, |ts| ts.scale);
    let dt = if frozen {
        0.0
    } else {
        time.delta_secs().min(0.05) * slow
    };
    let color = |i: usize| {
        art.player_colors
            .get(i % art.player_colors.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
    };
    let active = actors.active().map(|w| w.id);

    // Spawn missing artificers.
    for w in &actors.artificers {
        if artificers.iter().any(|(_, s, ..)| s.0 == w.id) {
            continue;
        }
        let seat = usize::from(w.seat.map_or(w.team.0, |s| s.0));
        let (frames, focus) = art.look(w.seat, w.team);
        let spawn_target = practice.is_some() && w.seat.is_none();
        commands
            .spawn((
                ArtificerSprite(w.id),
                ArtificerAnim {
                    clock: f32::from(w.id.0) * 0.37,
                    cast_t: 0.0,
                    cast_dir: Vec2::X,
                    cast_ultimate: false,
                    hurt_t: 0.0,
                    tumble: TumbleState::default(),
                },
                Sprite::from_image(frames[Pose::Idle0 as usize].clone()),
                Transform::from_xyz(0.0, 0.0, Z_ARTIFICER),
                if spawn_target {
                    Visibility::Hidden
                } else {
                    Visibility::Visible
                },
            ))
            .with_children(|p| {
                // Subtle radial lantern glow beneath the active artificer's boots (29×29, r=14 px).
                p.spawn((
                    Footlight,
                    Sprite {
                        image: art.footlight.clone(),
                        color: color(seat).with_alpha(0.25),
                        ..default()
                    },
                    Transform::from_xyz(0.5, -10.5, -0.1),
                    Visibility::Hidden,
                ));
                // Diamond team sigil above the hat (5×5 odd×odd → +0.5 aligns to cell grid).
                p.spawn((
                    TeamPip,
                    Sprite {
                        image: art.pip.clone(),
                        color: color(usize::from(w.team.0)),
                        ..default()
                    },
                    Transform::from_xyz(0.5, 14.5, 0.2),
                ));
                // Over the sigil, under "YOU".
                p.spawn((
                    Crown(w.id),
                    Sprite::from_image(art.crown.clone()),
                    Transform::from_xyz(0.5, 20.0, 0.21),
                    Visibility::Hidden,
                ));
                // Dynamic eye tint overlay (hidden when neutral so base archetype eyes show).
                p.spawn((
                    EyeOverlay,
                    Sprite::from_image(art.eye_pair.clone()),
                    Transform::from_xyz(1.0, 2.5, 0.15),
                    Visibility::Hidden,
                ));
                // Staff from the gloved hand, rotated by aim (active) or held at rest (inactive).
                p.spawn((
                    StaffPivot,
                    Sprite::from_image(focus.clone()),
                    bevy::sprite::Anchor::CENTER_LEFT,
                    Transform::from_xyz(0.0, -2.0, 0.05),
                    Visibility::Inherited,
                ))
                .with_children(|s| {
                    s.spawn((
                        StaffTip,
                        Sprite::from_image(art.tip.clone()),
                        Transform::from_xyz(10.0, 0.0, 0.1),
                    ));
                });
            });
    }

    // Collect cast & hurt triggers from this frame's sim events (preserving synced cast aim).
    let mut cast_ids: Vec<(ArtificerId, bool, Option<Vec2>)> = Vec::new();
    let mut hurt_ids: Vec<ArtificerId> = Vec::new();
    for e in &clock.frame_events {
        match *e {
            SimEvent::Cast {
                artificer,
                slot,
                aim,
                ..
            } => {
                cast_ids.push((
                    artificer,
                    actors.ultimate_cast(artificer, slot, &data.tables),
                    Some(angle_to_world_dir(aim)),
                ));
            }
            SimEvent::SwiftCast { artificer, .. } => {
                cast_ids.push((artificer, false, None));
            }
            SimEvent::Damage {
                artificer, amount, ..
            } if amount > 0 => {
                hurt_ids.push(artificer);
            }
            _ => {}
        }
    }

    // The Lab has no aim input. Movement turns the body on the first
    // directional step, even if the mouse in Practice last pointed away.
    let local_human_turn = lab.is_none()
        && is_local_human_turn(
            &actors,
            actors.match_generation == 0
                || crate::play::with_net(|n| n.human_turn()).unwrap_or(false),
        );
    let mut rendered_wands: Vec<crate::play::RenderedWand> = Vec::new();

    for (entity, ws, mut anim, mut tf, mut sprite, mut vis, kids) in &mut artificers {
        let Some(w) = actors.artificers.iter().find(|w| w.id == ws.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        *vis = if w.alive {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if !w.alive {
            continue;
        }
        let is_active = active == Some(w.id);
        let is_local_active = is_active && local_human_turn;

        if changed_world {
            anim.clock = f32::from(w.id.0) * 0.37;
            anim.tumble = TumbleState::default();
            anim.cast_t = 0.0;
            anim.cast_dir = Vec2::X;
            anim.cast_ultimate = false;
            anim.hurt_t = 0.0;
        }

        // Update animation timers.
        anim.clock += dt;
        anim.cast_t = (anim.cast_t - dt).max(0.0);
        if anim.cast_t == 0.0 {
            anim.cast_ultimate = false;
        }
        anim.hurt_t = (anim.hurt_t - dt).max(0.0);
        if let Some(&(_, is_ult, ev_dir)) = cast_ids.iter().find(|(id, _, _)| *id == w.id) {
            anim.cast_t = CAST_TOTAL_S;
            anim.cast_ultimate = is_ult;
            anim.cast_dir = if is_local_active {
                input.aim_dir.normalize_or_zero()
            } else if let Some(d) = ev_dir {
                d.normalize_or_zero()
            } else if w.facing == Facing::Left {
                Vec2::new(-0.85, 0.52)
            } else {
                Vec2::new(0.85, 0.52)
            };
        }
        let aim_view = resolve_artificer_aim(
            is_local_active,
            w.facing,
            anim.cast_t,
            anim.cast_dir,
            actors.cast_spell[usize::from(w.id.0 % 64)],
            &input,
        );
        let facing_left = aim_view.facing_left;
        if hurt_ids.contains(&w.id) {
            anim.hurt_t = HURT_TOTAL_S;
        }
        let hurt = anim.hurt_t > 0.0;
        anim.tumble.step(w, hurt, dt);

        // The Sluice's practice dial is the actual seatless actor. Put the
        // bullseye on its centre, even after a blast moves it off the sand.
        let dial = practice.filter(|_| w.seat.is_none()).map(|room| {
            &room.practice_target[(anim.clock * 7.) as usize % room.practice_target.len()]
        });
        let centre = actor_art_center(w.pos, dial.is_some());
        let p = cell_to_world(centre, actors.size);
        tf.translation = Vec3::new(p.x.round(), p.y.round(), Z_ARTIFICER);
        tf.rotation = if anim.tumble.active {
            Quat::from_rotation_z(anim.tumble.angle)
        } else {
            Quat::IDENTITY
        };
        let flip = dial.is_none() && facing_left;
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }

        let charge = aim_view.charge;
        let spell_slot = aim_view.spell_slot;
        let element = actors.spell_element(w, spell_slot, &data.tables);
        rendered_wands.push(crate::play::RenderedWand {
            id: w.id,
            seat: w.seat,
            facing_left,
            staff_angle_deg: aim_view.staff_angle.to_degrees(),
            local_controlled: is_local_active,
        });

        // Select pose and hurt flash tint.
        let (pose, body_tint) = if anim.hurt_t > 0.0 {
            let elapsed = HURT_TOTAL_S - anim.hurt_t;
            if elapsed < HURT_FLASH_S * 0.5 {
                (Pose::HurtFlash, Color::WHITE)
            } else if elapsed < HURT_FLASH_S {
                (Pose::HurtFlash, Color::srgb_u8(201, 54, 54))
            } else {
                (Pose::Hurt, Color::WHITE)
            }
        } else if anim.cast_t > 0.0 {
            (Pose::Cast, Color::WHITE)
        } else if w.hovering || (!w.grounded && w.vy < 0) {
            let f = ((anim.clock / HOVER_FRAME_S) as u32) % 2;
            (
                if f == 0 { Pose::Hover0 } else { Pose::Hover1 },
                Color::WHITE,
            )
        } else if w.grounded && w.vx.abs() > WALK_VX_THRESHOLD {
            let step = ((anim.clock / WALK_FRAME_S) as u32) % 4;
            let p = match step {
                0 => Pose::WalkA,
                1 | 3 => Pose::WalkPass,
                _ => Pose::WalkB,
            };
            (p, Color::WHITE)
        } else if charge.is_some() {
            (Pose::Charge, Color::WHITE)
        } else {
            let f = ((anim.clock / IDLE_FRAME_S) as u32) % 2;
            (if f == 0 { Pose::Idle0 } else { Pose::Idle1 }, Color::WHITE)
        };

        // Artificer IDs can survive a match change with a different seat or skin.
        let seat = usize::from(w.seat.map_or(w.team.0, |s| s.0));
        let (frames, focus) = art.look(w.seat, w.team);
        let frame = dial.unwrap_or(&frames[pose as usize]);
        if sprite.image != *frame {
            sprite.image = frame.clone();
        }
        if sprite.color != body_tint {
            sprite.color = body_tint;
        }

        // Dynamic eye tint priority: Hurt > Charging > Burning > Corroding > neutral (hidden).
        let arch = Archetype::from_seat(seat);
        let burning = w.stains[StatusKind::Burning as usize] > 0;
        let corroding = w.stains[StatusKind::Corroding as usize] > 0;
        let eye_tint = if anim.hurt_t > 0.0 {
            let elapsed = HURT_TOTAL_S - anim.hurt_t;
            Some(if elapsed < HURT_FLASH_S * 0.5 {
                Color::WHITE
            } else {
                Color::srgb_u8(201, 54, 54)
            })
        } else if let Some(ch) = charge {
            let pulse = 0.5 + 0.5 * (anim.clock * 14.0).sin();
            Some(
                element
                    .tip_color()
                    .mix(&Color::WHITE, (ch * 0.65 + pulse * 0.25).clamp(0.0, 1.0)),
            )
        } else if burning {
            let f = ((anim.clock * 12.0) as u32) % 2;
            Some(if f == 0 {
                Color::srgb_u8(255, 106, 26)
            } else {
                Color::srgb_u8(255, 208, 89)
            })
        } else if corroding {
            Some(Color::srgb_u8(128, 255, 51))
        } else {
            None
        };

        // Update children: active footlight, team pip, eye overlay, staff + glowing tip.
        let acting_phase = actors.turn.is_none_or(|t| {
            matches!(
                t.phase,
                sim::TurnPhase::TurnIntro
                    | sim::TurnPhase::Action
                    | sim::TurnPhase::Retreat
                    | sim::TurnPhase::Sandbox
            )
        });
        let (ex0, ey) = eye_coords(arch, pose);
        // 4×1 overlay spans image px `[ex0+1 ..= ex0+4]`, centred at `ex0 + 3.0 - 9.0`.
        let eye_x = (ex0 as f32 + 3.0) - (WIZ_W as f32 / 2.0);
        let eye_y = (WIZ_H as f32 / 2.0) - (ey as f32 + 1.5);
        for kid in kids.iter() {
            if let Ok((mut fspr, mut fvis)) = footlights.get_mut(kid) {
                if is_active && acting_phase && !anim.tumble.active {
                    let next = color(seat).with_alpha(0.25);
                    if fspr.color != next {
                        fspr.color = next;
                    }
                    *fvis = Visibility::Inherited;
                } else {
                    *fvis = Visibility::Hidden;
                }
                continue;
            }
            if let Ok((mut pip_tf, mut pip_spr)) = pips.get_mut(kid) {
                let ally = is_ally(w, actors.local_seat, &actors.artificers);
                let sign = if ally { &art.ally } else { &art.pip };
                if pip_spr.image != *sign {
                    pip_spr.image = sign.clone();
                }
                pip_spr.color = if dial.is_some() {
                    Color::NONE
                } else if ally {
                    Color::WHITE.with_alpha(if w.alive { 1.0 } else { 0.4 })
                } else {
                    color(usize::from(w.team.0))
                };
                let bob = if is_active && !anim.tumble.active {
                    (anim.clock * 5.0).sin().round()
                } else {
                    0.0
                };
                let up = if ally {
                    SHIELD_UP + shield_lift(w, actors.local_seat, &actors.artificers)
                } else {
                    14.5
                };
                pip_tf.translation = Vec3::new(0.5, up + bob, 0.2);
                pip_tf.rotation = if anim.tumble.active {
                    Quat::from_rotation_z(-anim.tumble.angle)
                } else {
                    Quat::IDENTITY
                };
                continue;
            }
            if let Ok((mut etf, mut espr, mut evis)) = eyes.get_mut(kid) {
                match eye_tint.filter(|_| dial.is_none()) {
                    Some(c) => {
                        if espr.color != c {
                            espr.color = c;
                        }
                        etf.translation =
                            Vec3::new(if facing_left { -eye_x } else { eye_x }, eye_y, 0.15);
                        *evis = Visibility::Inherited;
                    }
                    None => *evis = Visibility::Hidden,
                }
                continue;
            }
            if let Ok((mut stf, mut svis, mut shaft)) = staffs.get_mut(kid) {
                if dial.is_some() {
                    *svis = Visibility::Hidden;
                    continue;
                }
                if shaft.image != *focus {
                    shaft.image = focus.clone();
                }
                // Aim already rotates the grip to the left. Undo the resulting vertical
                // inversion so an asymmetric Focus mirrors along with the body.
                if shaft.flip_y != facing_left {
                    shaft.flip_y = facing_left;
                }
                *svis = Visibility::Inherited;
                let base_offset = Vec2::new(if facing_left { -1.0 } else { 1.0 }, -2.0);
                // Cast punch (+3 px, or +4 px on Ultimates, along cast_dir during the punch).
                let cast_k = if anim.cast_t > 0.0 {
                    let elapsed = CAST_TOTAL_S - anim.cast_t;
                    if elapsed < CAST_PUNCH_S {
                        1.0
                    } else {
                        (1.0 - (elapsed - CAST_PUNCH_S) / (CAST_TOTAL_S - CAST_PUNCH_S))
                            .clamp(0.0, 1.0)
                    }
                } else {
                    0.0
                };
                let punch_px = if anim.cast_ultimate { 4.0 } else { 3.0 };
                let punch = (anim.cast_dir * punch_px * cast_k).round();
                // Subtle ±1 px jitter above 75% charge.
                let jitter = if let Some(ch) = charge
                    && ch > 0.75
                {
                    let jx = if ((anim.clock * 40.0) as u32).is_multiple_of(2) {
                        1.0
                    } else {
                        0.0
                    };
                    Vec2::new(jx, 0.0)
                } else {
                    Vec2::ZERO
                };
                let angle = aim_view.staff_angle;
                let pos = base_offset + punch + jitter;
                stf.translation = Vec3::new(pos.x, pos.y, 0.05);
                stf.rotation = Quat::from_rotation_z(angle);

                if let Ok(tip_kids) = staff_children.get(kid) {
                    for t in tip_kids.iter() {
                        if let Ok((mut tip, mut tip_tf)) = tips.get_mut(t) {
                            let base = element.tip_color();
                            let ch = charge.unwrap_or(0.0);
                            if cast_k > 0.0 {
                                let flare = if anim.cast_ultimate {
                                    Color::srgb_u8(255, 224, 110)
                                } else {
                                    Color::WHITE
                                };
                                tip.color =
                                    base.mix(&flare, (0.55 + 0.45 * cast_k).clamp(0.0, 1.0));
                                let max_scale = if anim.cast_ultimate { 4.2 } else { 3.0 };
                                tip_tf.scale = Vec3::splat(1.0 + (max_scale - 1.0) * cast_k);
                            } else if is_local_active {
                                let pulse = 0.5 + 0.5 * (anim.clock * 14.0).sin();
                                tip.color = base
                                    .mix(&Color::WHITE, (ch * 0.65 + pulse * 0.15).clamp(0.0, 1.0));
                                tip_tf.scale = Vec3::splat(1.0 + ch * 0.7 + pulse * 0.15);
                            } else {
                                // Resting staff tip dimmed to ~45% brightness (no point light).
                                tip.color = base.mix(&Color::srgb_u8(15, 17, 26), 0.55);
                                tip_tf.scale = Vec3::ONE;
                            }
                        }
                    }
                }
            }
        }
    }
    crate::play::set_rendered_wands(rendered_wands);
}

/// Resolve each existing or newly visible projectile exactly once. A new
/// sprite starts on its actual cell, including its first rendered frame.
fn projectile_frame(
    body: &sim::BodyView,
    size: (u16, u16),
    shape: ProjectileShape,
    el: ElementColors,
    age: f32,
    batch: &mut QuadBatch,
) -> (u8, Transform) {
    let anim = match shape {
        ProjectileShape::Bomb | ProjectileShape::Canister => ((age * 12.0) as u32 % 2) as u8,
        ProjectileShape::Mine => ((age * 4.0) as u32 % 2) as u8,
        _ => 0,
    };
    let p = cell_to_world(Vec2::new(body.pos.x as f32, body.pos.y as f32), size);
    let offset = match shape {
        ProjectileShape::Bolt | ProjectileShape::Saw | ProjectileShape::Mine => Vec2::splat(0.5),
        ProjectileShape::Flask => Vec2::new(0.5, 0.),
        ProjectileShape::Bomb | ProjectileShape::Canister => Vec2::ZERO,
    };
    let center = p.round() + offset;
    let pulse = 0.5 + 0.5 * (age * 26.).sin();
    let scale = 1.16 + 0.12 * pulse;
    let rot = if shape == ProjectileShape::Saw {
        -age * 20.
    } else {
        0.
    };
    let transform = Transform {
        translation: center.extend(Z_PROJECTILE),
        rotation: Quat::from_rotation_z(rot),
        scale: Vec3::splat(scale),
    };
    let halo_scale = match shape {
        ProjectileShape::Bomb | ProjectileShape::Canister | ProjectileShape::Saw => {
            1.55 + 0.35 * pulse
        }
        _ => 1.30 + 0.28 * pulse,
    };
    let color = el
        .tip_color()
        .mix(&Color::WHITE, 0.38 * pulse)
        .with_alpha(0.72 + 0.24 * pulse);
    // The old child sprite inherited both scale and rotation from its
    // parent. Preserve those transforms in the mesh's world coordinates.
    batch.push(
        center,
        Vec2::splat(HALO_DIAMETER as f32 * scale * halo_scale),
        rot,
        color,
    );
    (anim, transform)
}

#[allow(clippy::too_many_arguments)]
fn sync_projectiles(
    mut commands: Commands,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    clock: Res<SimClock>,
    time_scale: Option<Res<crate::juice::PresentationTimeScale>>,
    art: Option<ResMut<SpriteArt>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    actors: Res<Actors>,
    source: Option<Res<crate::scene::WorldSource>>,
    mut layer: Local<ProjectileLayer>,
) {
    let Some(mut art) = art else { return };
    let ProjectileLayer {
        halos,
        orbs,
        ages,
        before,
        generation,
    } = &mut *layer;
    if actors.bodies.is_empty() {
        ages.clear();
        if let Some(halos) = halos {
            halos.clear();
            halos.commit_small(&mut meshes);
        }
        for orb in orbs.drain(..) {
            commands.entity(orb.batch.entity).despawn();
        }
        return;
    }
    let halos = halos.get_or_insert_with(|| {
        QuadBatch::spawn(
            &mut commands,
            &mut meshes,
            &mut materials,
            Some(art.proj_glow.clone()),
            Z_PROJECTILE - 0.06,
        )
    });
    halos.clear();
    for orb in orbs.iter_mut() {
        orb.batch.clear();
    }
    // Body IDs can be sparse and body order can change during rollback.
    std::mem::swap(ages, before);
    ages.clear();
    if *generation != actors.match_generation {
        *generation = actors.match_generation;
        before.clear();
    }
    let slow = time_scale.as_deref().map_or(1.0, |ts| ts.scale);
    let dt = if clock.hold > 0.0 {
        0.0
    } else {
        time.delta_secs().min(0.05) * slow
    };
    for b in &actors.bodies {
        let age = before
            .binary_search_by_key(&b.id, |&(id, _)| id)
            .map_or(0., |i| before[i].1 + dt);
        ages.push((b.id, age));
        let (el, shape) = actors.body_style(b, &data.tables);
        let (anim, transform) = projectile_frame(b, actors.size, shape, el, age, halos);
        let tip = source.as_ref().and_then(|s| s.emitter(b.id));
        if tip.is_some_and(|tip| crate::spell_fx::hides_orb(&tip)) {
            continue;
        }
        let picture = (shape, el, anim);
        let at = orbs.iter().position(|orb| orb.picture == picture);
        let at = at.unwrap_or_else(|| {
            let image = art
                .projectiles
                .entry(picture)
                .or_insert_with(|| images.add(projectile_image(shape, el, anim)));
            let size = images.get(&*image).map_or(Vec2::ONE, Image::size_f32);
            let texture = Some(image.clone());
            let batch = QuadBatch::spawn(
                &mut commands,
                &mut meshes,
                &mut materials,
                texture,
                Z_PROJECTILE,
            );
            orbs.push(OrbLayer {
                picture,
                size,
                batch,
            });
            orbs.len() - 1
        });
        let orb = &mut orbs[at];
        orb.batch.push(
            transform.translation.truncate(),
            orb.size * transform.scale.truncate(),
            transform.rotation.to_euler(EulerRot::ZYX).0,
            Color::WHITE,
        );
    }
    ages.sort_unstable_by_key(|&(id, _)| id);
    halos.commit_small(&mut meshes);
    for orb in orbs {
        orb.batch.commit_small(&mut meshes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_teammates_of_the_player_here_wear_the_shield() {
        let tables = sim::Tables::phase1_stub();
        let mut init = sim::MatchInit::duel(1, &tables);
        let seat = init.seats[0].clone();
        init.seats = vec![seat; 4];
        for (i, s) in init.seats.iter_mut().enumerate() {
            s.team = sim::TeamId((i % 2) as u8);
        }
        init.config.mode = sim::MatchMode::Squad;
        let (w, h) = (init.level.w, init.level.h);
        init.level.spawns = (1..5).map(|i| (w / 5 * i, h / 2)).collect();
        let sim = sim::Sim::new(std::sync::Arc::new(tables), &init).unwrap();
        let all = sim.artificers().to_vec();
        let allies = |me: Option<u8>| {
            let me = me.map(sim::SeatId);
            all.iter().map(|w| is_ally(w, me, &all)).collect::<Vec<_>>()
        };
        assert_eq!(allies(Some(0)), [false, false, true, false]);
        assert_eq!(allies(Some(3)), [false, true, false, false]);
        assert_eq!(allies(None), [false; 4], "a spectator has no side");

        // On one spot: a pile of shields, and "YOU" on top of it.
        let mut close = all.clone();
        close[1].team = close[0].team;
        let me = Some(sim::SeatId(0));
        for w in &mut close[..3] {
            w.pos = sim::Px { x: 200, y: 100 };
        }
        assert_eq!(
            [1, 2, 3].map(|i| shield_lift(&close[i], me, &close)),
            [0.0, 11.0, 0.0]
        );
        assert_eq!(you_lift(&close[0], &close), 10.0);
        close[1].pos.x += 30;
        assert_eq!(shield_lift(&close[2], me, &close), 0.0);
        assert_eq!(you_lift(&close[0], &close), 0.0, "one shield fits under it");
        close[2].pos.y -= 10; // one that hovers beside my head
        assert_eq!(you_lift(&close[0], &close), 9.0);
        let img = ally_shield_image();
        assert_eq!((img.width(), img.height()), (9, 10));
    }

    #[test]
    fn workshop_bullseye_stays_at_the_real_dummys_center() {
        for pos in [
            sim::Px { x: 458, y: 235 },
            sim::Px { x: 443, y: 211 },
            sim::Px { x: 470, y: 247 },
        ] {
            let actual = actor_art_center(pos, true);
            assert_eq!(actual, Vec2::new(pos.x as f32, pos.y as f32));
            let robe = actor_art_center(pos, false);
            assert_eq!(robe.y + (WIZ_H as f32 - 1.) * 0.5, pos.y as f32 + 7.);
        }
    }

    fn projectile_app() -> App {
        let mut app = App::new();
        app.insert_resource(GameData::load().unwrap())
            .insert_resource(crate::config::Config::defaults())
            .init_resource::<Actors>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<ColorMaterial>>()
            .init_resource::<Time<Real>>()
            .init_resource::<LocalInput>()
            .init_resource::<SimClock>()
            .add_plugins(SpritePlugin);
        app.world_mut().resource_mut::<Actors>().size = (512, 288);
        app
    }

    fn sample(id: u32, module: u8) -> sim::BodyView {
        sim::BodyView {
            id: BodyId(id),
            kind: sim::view::BodyKind::Projectile { module },
            owner: ArtificerId(0),
            pos: sim::Px {
                x: 100 + (id % 200) as i32,
                y: 76,
            },
            vx: 0,
            vy: 0,
            burrowing: false,
        }
    }

    fn module(app: &App, id: &str) -> u8 {
        let tables = &app.world().resource::<GameData>().tables;
        tables.modules.iter().position(|m| m.id == id).unwrap() as u8
    }

    /// The corners of the halos, or of all orbs, without the padding.
    fn drawn(world: &mut World, halos: bool) -> Vec<Vec3> {
        use bevy::mesh::VertexAttributeValues::{Float32x3, Float32x4};
        let mut q = world.query::<(&Mesh2d, &Transform)>();
        let ids: Vec<_> = q
            .iter(world)
            .filter(|(_, t)| (t.translation.z < Z_PROJECTILE) == halos)
            .map(|(m, _)| m.0.id())
            .collect();
        let meshes = world.resource::<Assets<Mesh>>();
        let mut out = Vec::new();
        for mesh in ids.into_iter().map(|id| meshes.get(id).unwrap()) {
            let (Some(Float32x3(at)), Some(Float32x4(colour))) = (
                mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                mesh.attribute(Mesh::ATTRIBUTE_COLOR),
            ) else {
                panic!("missing position or colour")
            };
            let seen = at.iter().zip(colour).filter(|(_, c)| c[3] > 0.);
            out.extend(seen.map(|(p, _)| Vec3::from(*p)));
        }
        out
    }

    #[test]
    fn projectiles_use_two_layers_however_many_bodies_there_are() {
        let mut app = projectile_app();
        app.update();
        assert!(app.world().resource::<Assets<Mesh>>().is_empty());
        let bolt = module(&app, "spark_bolt");
        for count in [1, 5, 64, 256, 65, 3, 0, 0, 1] {
            let actors = &mut *app.world_mut().resource_mut::<Actors>();
            actors.bodies = (0..count).rev().map(|i| sample(i * 31 + 3, bolt)).collect();
            app.update();
            let world = app.world_mut();
            let layers = if count == 0 { 1 } else { 2 };
            assert_eq!(world.query::<&Mesh2d>().iter(world).count(), layers);
            assert_eq!(drawn(world, true).len(), count as usize * 4);
            assert_eq!(drawn(world, false).len(), count as usize * 4);
        }
    }

    /// The orb of a sprite of 5x5 pixels at the same place, size and turn as before the layers.
    #[test]
    fn a_projectile_is_drawn_at_its_cell_from_its_first_frame() {
        let mut app = projectile_app();
        let bolt = module(&app, "spark_bolt");
        app.world_mut().resource_mut::<Actors>().bodies = vec![sample(7, bolt)];
        app.update();
        let world = app.world_mut();
        for (halos, width) in [
            (false, 5. * (1.16 + 0.12 * 0.5)),
            (
                true,
                HALO_DIAMETER as f32 * (1.16 + 0.12 * 0.5) * (1.30 + 0.28 * 0.5),
            ),
        ] {
            let at = drawn(world, halos);
            let middle = (at[0] + at[2]) / 2.;
            assert!(middle.distance(Vec3::new(-148.5, 68.5, 0.)) < 0.001);
            assert!((at[1].x - at[0].x - width).abs() < 0.001);
            assert!((at[2].y - at[1].y - width).abs() < 0.001);
        }
        // A new match starts over: an orb pulses with its age.
        let first = drawn(world, false);
        let pass = |app: &mut App| {
            let mut time = app.world_mut().resource_mut::<Time<Real>>();
            time.advance_by(std::time::Duration::from_millis(20));
            app.update();
            drawn(app.world_mut(), false)
        };
        assert_ne!(pass(&mut app), first);
        app.world_mut().resource_mut::<Actors>().match_generation += 1;
        assert_eq!(pass(&mut app), first);
    }

    /// Reads the orb's picture around the middle of a Ball. Its middle is one row higher.
    #[test]
    fn an_orb_is_left_out_only_where_the_glass_covers_all_of_it() {
        let el = ElementColors::from_hex("#80FF33", "#6CE026", "#C7FF66");
        let orb = projectile_image(ProjectileShape::Bolt, el, 0).data.unwrap();
        for size_pct in (10..=1_000).step_by(10) {
            let ball = sim::view::BodyAdornments {
                size_pct,
                ..Default::default()
            };
            let radius = i32::from(sim::enhancement::ball_radius_hundredths(size_pct));
            let radius = (radius + 99) / 100;
            let mut shows = false;
            for scale in [1.16f32, 1.22, 1.28] {
                for (x, y) in (-6i32..=6).flat_map(|y| (-6i32..=6).map(move |x| (x, y))) {
                    let texel = |v: i32| (v as f32 + 2.5 * scale) / scale;
                    let (tx, ty) = (texel(x), texel(y + 1));
                    let inside = (0. ..5.).contains(&tx) && (0. ..5.).contains(&ty);
                    if !inside || orb[(ty as usize * 5 + tx as usize) * 4 + 3] == 0 {
                        continue;
                    }
                    let glass = y.abs() <= radius
                        && crate::spell_fx::glass::row(radius, y)[0]
                            .is_some_and(|(from, wide)| (from..from + wide).contains(&x));
                    shows |= !glass;
                }
            }
            assert_eq!(crate::spell_fx::hides_orb(&ball), !shows, "{size_pct}%");
        }
    }

    #[test]
    fn a_large_ball_has_a_halo_but_no_orb_and_the_small_ones_of_a_split_have_both() {
        for (spell, orb) in [("ball size_up size_up", false), ("ball split", true)] {
            let mut app = projectile_app();
            let tables = app.world().resource::<GameData>().tables.clone();
            let mut init = sim::MatchInit::duel(33, &tables);
            init.config.mode = sim::MatchMode::Sandbox;
            init.level = sim::Level::flat(512, 288);
            init.level.spawns = vec![(32, 180)];
            init.seats.truncate(1);
            init.seats[0].spellbook.spells[0] =
                content::starter::recipe(&tables, 0, spell).unwrap();
            let mut sim = sim::Sim::new(tables, &init).unwrap();
            for tick in 0..8 {
                let input = sim::TickInput {
                    aim: agent::angle_from_decideg(450),
                    act: (tick == 0).then_some(sim::Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..Default::default()
                };
                sim.tick(input, &mut vec![]);
                let view = crate::scene::MatchView::new(1, &sim, vec![], None);
                app.world_mut().resource_mut::<Actors>().bodies = sim.bodies();
                app.insert_resource(crate::scene::WorldSource::Match(Box::new(view)));
                app.update();
                let world = app.world_mut();
                let balls = sim.bodies().len();
                assert!(balls > 0, "{spell}, tick {tick}");
                assert_eq!(drawn(world, true).len(), balls * 4);
                let orbs = if orb { balls * 4 } else { 0 };
                assert_eq!(drawn(world, false).len(), orbs, "{spell}");
            }
        }
    }

    #[test]
    fn painted_skin_live_sprites_mirror_and_clear_on_generation_change() {
        use crate::config::Config;
        use ui::shell::Storage;

        let mut shell = crate::ui_view::core::new_shell(crate::play::Mode::Real, true);
        shell.storage.save(
            ui::model::keys::SKIN,
            &ui::docs::SkinDoc::preset(1).to_bytes(),
        );
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_SIMULATOR.id()));
        shell.act(ui::UiAction::Click(
            ui::QaId::parse("btn.title.sandbox").unwrap(),
        ));
        let mut actors = Actors::default();
        crate::play::with_net(|n| {
            actors.match_generation = n.generation;
            actors.artificers = n.sim().unwrap().artificers();
        })
        .unwrap();
        actors.artificers.retain(|w| w.seat == Some(sim::SeatId(0)));
        actors.artificers[0].facing = Facing::Left;

        let mut app = App::new();
        app.insert_resource(GameData::load().unwrap())
            .insert_resource(Config::defaults())
            .insert_resource(actors)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<ColorMaterial>>()
            .init_resource::<Time<Real>>()
            .init_resource::<LocalInput>()
            .init_resource::<SimClock>()
            .add_plugins(SpritePlugin);
        app.update();
        app.update();
        let world = app.world_mut();
        let mut bodies = world.query_filtered::<&Sprite, With<ArtificerSprite>>();
        let mut grips = world.query_filtered::<&Sprite, With<StaffPivot>>();
        let body = bodies.single(world).unwrap();
        let grip = grips.single(world).unwrap();
        let art = world.resource::<SpriteArt>();
        let painted = art.painted[0].as_ref().unwrap();
        assert!(painted.frames.contains(&body.image));
        assert_eq!(painted.focus.as_ref(), Some(&grip.image));
        assert!(body.flip_x && grip.flip_y);

        world.resource_mut::<Config>().fx.outline_width = 2;
        app.update();
        let world = app.world_mut();
        let body = bodies.single(world).unwrap();
        let images = world.resource::<Assets<Image>>();
        assert_eq!(images.get(&body.image).unwrap().size(), UVec2::new(22, 26));
        world.resource_mut::<Actors>().match_generation = 0;
        app.update();
        let world = app.world();
        let art = world.resource::<SpriteArt>();
        assert!(art.artificers[0].contains(&bodies.single(world).unwrap().image));
        assert_eq!(grips.single(world).unwrap().image, art.staff);
    }

    #[test]
    fn painted_skin_layers_animation_focus_and_accessible_rims() {
        let mut skin = content::Skin::blank();
        skin.robe.fill(25);
        skin.custom[0] = [11, 22, 33];
        skin.custom[6] = [44, 55, 66];
        skin.hat[8 * 16 + 5] = 31;
        skin.hat[0] = 31;
        assert!(painted_focus(&skin).is_none());
        skin.focus[9] = 31;
        let focus = painted_focus(&skin).unwrap();
        assert_eq!(focus.size(), UVec2::new(10, 4));
        assert_eq!(&focus.data.unwrap()[36..40], &[44, 55, 66, 255]);

        let rim = [17, 27, 37, 255];
        let idle = painted_body(&skin, Pose::Idle0, rim);
        let at = |x: usize, y: usize| {
            let i = ((y + 1) * WIZ_W as usize + x + 1) * 4;
            &idle[i..i + 4]
        };
        assert_eq!(at(5, 8), [44, 55, 66, 255]);
        assert_eq!(at(6, 8), [11, 22, 33, 255]);
        assert_eq!(at(1, 8), rim);
        assert_ne!(
            painted_body(&skin, Pose::WalkA, rim),
            painted_body(&skin, Pose::WalkB, rim)
        );
        for pose in ALL_POSES {
            let px = painted_body(&skin, pose, rim);
            // Idle1 lowers the hat by one row.
            let row = usize::from(pose == Pose::Idle1);
            let edge = (row * WIZ_W as usize + 1) * 4;
            assert_eq!(&px[edge..edge + 4], rim);
            let wide = outlined_image(px, rim, 2);
            let stride = wide.width() as usize * 4;
            let outer = (row + 1) * stride + 3 * 4;
            let pixels = wide.data.unwrap();
            assert_eq!(&pixels[outer..outer + 4], rim);
            assert_eq!(&pixels[outer - stride..outer - stride + 4], rgba("#0A0C10"));
        }
    }

    #[test]
    fn all_archetypes_and_poses_render_valid_rim_outlined_sprites() {
        let rim = rgba("#46E0D8");
        for seat in 0..4 {
            let arch = Archetype::from_seat(seat);
            for pose in ALL_POSES {
                let px = artificer_pixels(arch, pose, rim);
                assert_eq!(px.len(), (WIZ_W * WIZ_H * 4) as usize);
                let rim_count = px.chunks_exact(4).filter(|c| *c == rim).count();
                assert!(
                    rim_count >= 30,
                    "seat {seat} pose {pose:?} has too few rim pixels ({rim_count})"
                );
            }
        }
    }

    #[test]
    fn archetypes_have_distinct_silhouettes() {
        let rim = rgba("#46E0D8");
        let imgs: Vec<Vec<u8>> = (0..4)
            .map(|s| artificer_pixels(Archetype::from_seat(s), Pose::Idle0, rim))
            .collect();
        for i in 0..4 {
            for j in (i + 1)..4 {
                assert_ne!(imgs[i], imgs[j], "archetypes {i} and {j} must differ");
            }
        }
    }

    #[test]
    fn projectile_silhouettes_all_carry_ink_rim() {
        let ink = rgba("#090A0F");
        let el = ElementColors::from_hex("#80FF33", "#6CE026", "#C7FF66");
        for shape in [
            ProjectileShape::Bolt,
            ProjectileShape::Flask,
            ProjectileShape::Bomb,
            ProjectileShape::Canister,
            ProjectileShape::Saw,
            ProjectileShape::Mine,
        ] {
            for frame in 0..2 {
                let img = projectile_image(shape, el, frame);
                let data = img.data.as_ref().expect("image bytes");
                let ink_px = data.chunks_exact(4).filter(|c| *c == ink).count();
                assert!(
                    ink_px >= 10,
                    "shape {shape:?} frame {frame} missing ink rim ({ink_px})"
                );
            }
        }
    }

    #[test]
    fn footlight_has_radial_falloff_radius_14() {
        let img = footlight_image();
        let data = img.data.as_ref().expect("image bytes");
        assert_eq!(data.len(), 29 * 29 * 4);
        // Centre pixel is fully opaque white; corners outside r=14 are transparent.
        let center = (14 * 29 + 14) * 4;
        assert_eq!(data[center + 3], 255);
        assert_eq!(data[3], 0);
    }

    #[test]
    fn a_throw_or_a_hurtful_fall_tumbles_and_a_jump_stays_upright() {
        let base = crate::game::stand_ins(&[(100, 80)])[0];
        let at = |vx, vy, y| ArtificerView {
            vx,
            vy,
            pos: sim::Px { x: 100, y },
            grounded: false,
            ..base
        };
        // A whole jump, and then on down past its start.
        let mut tumble = TumbleState::default();
        tumble.step(&base, false, 0.05);
        let (mut y, mut vy, mut upright) = (80 * 256, -960, true);
        while y < 230 * 256 {
            vy += 48;
            y += vy;
            let w = ArtificerView {
                jumping: true,
                ..at(256, vy, y / 256)
            };
            tumble.step(&w, false, 0.016);
            let fell = y / 256 - 80;
            assert_eq!(tumble.active, fell > 71, "{fell} px below the start");
            upright &= !tumble.active || fell > 71;
        }
        assert!(upright && tumble.active);
        tumble.step(&base, false, 0.05);
        assert!(!tumble.active && tumble.angle == 0.0, "landed");

        // A blast in the middle of a jump throws it, to the right and to the left.
        for vx in [700, -700] {
            let mut tumble = TumbleState::default();
            let jump = ArtificerView {
                jumping: true,
                ..at(0, -400, 60)
            };
            tumble.step(&jump, false, 0.016);
            assert!(!tumble.active);
            tumble.step(&ArtificerView { vx, ..jump }, true, 0.016);
            assert!(tumble.active);
            assert_eq!(tumble.dir, if vx < 0 { 1.0 } else { -1.0 });
            // Hover steadies it.
            let hover = ArtificerView {
                hovering: true,
                ..jump
            };
            tumble.step(&hover, false, 0.016);
            assert!(!tumble.active);
        }
        // Straight up from standing, without a jump.
        let mut tumble = TumbleState::default();
        tumble.step(&base, false, 0.016);
        tumble.step(&at(0, -900, 70), true, 0.016);
        assert!(tumble.active);
    }

    #[test]
    fn every_player_rim_has_ink_against_matching_clouds() {
        let data = GameData::load().unwrap();
        let luma = |hex: &str| {
            crate::palette::hex_linear(hex)
                .truncate()
                .dot(Vec3::new(0.2126, 0.7152, 0.0722))
                + 0.05
        };
        let ink = rgba("#0A0C10");
        for mode in 0..=3 {
            let colors =
                crate::palette::colorblind_player_hexes(&data.present.render.player_colors, mode);
            for (seat, color) in colors.iter().enumerate() {
                assert!(luma(color) / luma("#0A0C10") >= 3.);
                let rim = rgba(color);
                let arch = Archetype::from_seat(seat);
                for pose in ALL_POSES {
                    for width in [1, 2] {
                        let frame = artificer_image(arch, pose, rim, width);
                        let stride = frame.width() as usize * 4;
                        for row in frame.data.unwrap().chunks_exact(stride) {
                            let mut line = row.chunks_exact(4).filter(|p| p[3] != 0);
                            let Some(first) = line.next() else { continue };
                            assert_eq!(first, ink);
                            if let Some(last) = line.next_back() {
                                assert_eq!(last, ink);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn outline_width_two_expands_silhouette_rim_without_clipping() {
        let rim = rgba("#3EEAD8");
        let img1 = artificer_image(Archetype::Lamplighter, Pose::Idle0, rim, 1);
        let img2 = artificer_image(Archetype::Lamplighter, Pose::Idle0, rim, 2);
        assert_eq!(img1.size(), UVec2::new(WIZ_W + 2, WIZ_H + 2));
        assert_eq!(img2.size(), UVec2::new(WIZ_W + 4, WIZ_H + 4));
        let count_rim = |img: &Image| {
            img.data
                .as_ref()
                .unwrap()
                .chunks_exact(4)
                .filter(|px| *px == rim)
                .count()
        };
        assert!(count_rim(&img2) > count_rim(&img1));
    }

    #[test]
    fn opponent_wand_does_not_track_local_mouse() {
        let mut actors = Actors::default();
        actors.match_generation = 1;
        actors.local_seat = Some(sim::SeatId(0));
        actors.turn = Some(sim::TurnView {
            phase: sim::TurnPhase::Action,
            turn: 2,
            round: 1,
            ticks_left: Some(600),
            ticks_in_phase: 0,
            wind: 0,
            active_seat: Some(sim::SeatId(1)), // Bot / remote seat
            active_artificer: Some(ArtificerId(1)),
            swift_used: false,
            cast_this_turn: false,
            sudden_death: false,
            outcome: None,
        });

        // Bot / remote seat turn: `is_local_human_turn` MUST be false even if live_human_turn is
        // false OR mistakenly true, because `active_seat != local_seat`.
        assert!(!is_local_human_turn(&actors, false));
        assert!(!is_local_human_turn(&actors, true));

        let mut input = LocalInput::default();
        input.aim_dir = Vec2::new(-0.9, 0.4359).normalize(); // mouse pointing up-left
        input.wand = 5;
        input.charging = Some(0.8);

        // Bot facing right, not currently casting: ignores local mouse, charge, and wand slot!
        let bot_left_mouse =
            resolve_artificer_aim(false, Facing::Right, 0.0, Vec2::ZERO, 2, &input);
        assert!(!bot_left_mouse.facing_left);
        assert!((bot_left_mouse.staff_angle - (-35.0f32).to_radians()).abs() < 1e-4);
        assert_eq!(bot_left_mouse.charge, None);
        assert_eq!(bot_left_mouse.spell_slot, 2);

        // Sweep mouse to far right: bot facing & staff angle stay completely invariant!
        input.aim_dir = Vec2::new(0.95, 0.3122).normalize();
        let bot_right_mouse =
            resolve_artificer_aim(false, Facing::Right, 0.0, Vec2::ZERO, 2, &input);
        assert_eq!(bot_left_mouse, bot_right_mouse);

        // Bot actively casting along a synced sim cast direction aims along cast_dir, NOT mouse.
        let bot_cast_dir = Vec2::new(-0.7, 0.714).normalize();
        let bot_casting = resolve_artificer_aim(false, Facing::Left, 0.12, bot_cast_dir, 3, &input);
        assert!(bot_casting.facing_left);
        assert!((bot_casting.staff_angle - bot_cast_dir.to_angle()).abs() < 1e-4);
        assert_eq!(bot_casting.charge, None);
        assert_eq!(bot_casting.spell_slot, 3);

        // Local human turn: `is_local_human_turn` is true and local artificer tracks mouse & charge.
        actors.turn.as_mut().unwrap().active_seat = Some(sim::SeatId(0));
        assert!(is_local_human_turn(&actors, true));
        assert!(!is_local_human_turn(&actors, false)); // LLM driving seat 0 -> false

        input.aim_dir = Vec2::new(-0.8, 0.6).normalize();
        let local_view = resolve_artificer_aim(true, Facing::Right, 0.0, Vec2::ZERO, 0, &input);
        assert!(local_view.facing_left);
        assert!((local_view.staff_angle - input.aim_dir.to_angle()).abs() < 1e-4);
        assert!(local_view.charge.is_some());
        assert_eq!(local_view.spell_slot, 5);
    }
}
