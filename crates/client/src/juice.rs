//! C3 game feel from `SimEvent`s (CD §5.4, §1.3, §5.2; Neon's C3 list). Cosmetic only:
//! nothing here reads back into the sim, and all randomness is a local presentation PRNG.
//! Tunables: `render.ron` `juice` / `lighting` (built-in defaults when absent).
//!
//! - **Particles** (ring buffer, `particle_cap`): blast embers on the `ember_ramp` plus a 1 px
//!   shockwave ring, debris in the tones of what ringed the blast, impact chips, projectile
//!   trails, hover motes (amber in Retreat), stain drips, footstep/landing dust, a KO poof in
//!   the seat colour. Cell-sized sprites in the world target, so they are pixels too.
//! - **Lights** for the post pass: explosion flashes (`explosion_frames` decay), projectiles,
//!   the active spell tip, artificer eyes, glowing sparks. `reduced_flash` caps flash strength.
//! - **Damage numbers:** Pixelify Sans with a 1 px ink outline over the artificer, coloured by
//!   kind (`Self` for the caster's own damage), rising and popping; hits within
//!   `number_batch_ms` on one artificer sum into one number.
//! - **Callouts** (`SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `ALCHEMICAL MASTERPIECE!`,
//!   `DOUBLE KO!`): Jacquard 12 banners, upper centre, once per turn each. Also sent as
//!   [`Callout`] messages, so the HUD can own the toast instead (see the C3 handoff).
//! - **Retreat countdown** (CD §5.2, diegetic): `Retreat 3` at the active artificer's feet
//!   (above the head is where damage numbers rise).
//! - **Aim arc:** `Sim::preview_shot` dots from the spell tip for the local active artificer.
//! - **Shake:** trauma model, offset = trauma² × `shake_px`, kicked away from the blast,
//!   pixel-aligned, screen camera only; scaled by the `shake` setting (0/50/100).
//! - **Hitstop, render side only:** sets [`SimClock::hold`]; the views, cell uploads and juice
//!   hold still for 25/45 ms while the sim keeps ticking on schedule.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::text::FontSize;
use content::present::{Juice as JuiceTuning, Lighting};
use sim::{ArtificerId, ArtificerView, DamageKind, Px, ShotPreview, SimEvent, TurnPhase};

use crate::camera::{CameraRig, SCREEN_LAYER, ScreenCamera};
use crate::config::Config;
use crate::game::{Actors, GameSet, SimClock, cell_to_world};
use crate::input::LocalInput;
use crate::palette::hex;
use crate::pointer::Pointer;
use crate::post::{Light, Lights, lighting, rain_blockers};
use crate::scene::{GameData, WorldSource};

const Z_PARTICLE: f32 = 12.0;
const Z_ARC: f32 = 13.0;
const Z_TEXT: f32 = 50.0;
const INK: &str = "#090A0F";
const ASH: &str = "#4A4D5C";
const BONE: &str = "#E6DEC8";
const AMBER: &str = "#F2D086";
const MOTE: &str = "#8F95A8";
const WARN: &str = "#D9483B";
/// Stain colours by `StatusKind` (Wet, Oiled, Burning, Corroding, Slimed, Choking, Chilled,
/// Shocked, Polymorphed), from the matching materials' glow/tones.
const STAINS: [&str; 9] = [
    "#5F8FC8", "#583E7A", "#FF8C24", "#80FF33", "#4AE3C6", "#5EDB4F", "#CFEFFA", "#7DF2FF",
    "#D99BFF",
];
/// Index of `Burning` in [`STAINS`]: its "drips" rise as embers.
const STAIN_BURNING: usize = 2;
const SHOCKWAVE_MS: f32 = 120.0;
/// Concentric identity ring pulse on match start and local TurnIntro (U1 §2).
const TURN_PULSE_S: f32 = 1.0;
const TURN_PULSE_FROM_PX: f32 = 10.0;
const TURN_PULSE_TO_PX: f32 = 28.0;
/// Persistent `▼ YOU` marker vertical bounce (U1 §2): ±2 cell-px at 2.5 Hz.
const YOU_BOUNCE_HZ: f32 = 2.5;
const YOU_BOUNCE_PX: f32 = 2.0;

/// The values Neon set in `render.ron`, for a `render.ron` without a `juice` block.
pub fn default_juice() -> JuiceTuning {
    let s = |v: &str| v.to_string();
    JuiceTuning {
        trauma_decay: 2.4,
        shake_px: 6.0,
        kick_impact: 0.18,
        kick_bomb: 0.45,
        kick_chain: 0.25,
        kick_knockout: 0.55,
        kick_sudden_death: 0.30,
        bomb_radius: 12,
        hitstop_ms: (25, 45),
        particle_cap: 512,
        embers: (12, 24),
        ember_ramp: vec![s("#FFD059"), s("#FF6A1A"), s("#2B2E3B")],
        number_px: 13,
        number_rise_px: 16,
        number_ms: 900,
        number_batch_ms: 250,
        number_colors: Vec::new(),
        callout_px: 36,
        callout_ms: 1800,
        callout_colors: (s(AMBER), s(WARN)),
        masterpiece_dmg: 45,
        arc_ms: 600,
        arc_every: 4,
        arc_color: s("#E4C07A"),
    }
}

/// Present when the UI view runs: its `hud.toast.callout` is the single callout renderer
/// (fed through `HudFacts.callout`), so juice draws no world-space banner.
#[derive(Resource, Clone, Copy, Debug)]
pub struct HudOwnsCallouts;

/// A highlight callout (CD §5.4) for the HUD toast (via `crate::play`) and audio stingers.
#[derive(Message, Clone, Debug)]
#[allow(dead_code)] // `at` / `self_inflicted`: for G2's stingers (backlog)
pub struct Callout {
    pub text: &'static str,
    /// Cell position it refers to.
    pub at: Vec2,
    pub self_inflicted: bool,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    /// Cells, y down.
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max: f32,
    color: Color,
    /// Fade along the ember ramp instead of holding `color`.
    ramp: bool,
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

#[derive(Clone, Copy, Debug)]
struct Ring {
    cell: Vec2,
    from: f32,
    to: f32,
    age: f32,
    max: f32,
    color: Color,
    alpha_from: f32,
    alpha_to: f32,
    /// Optional artificer to stay centred on while expanding (local turn pulse).
    follow: Option<ArtificerId>,
}

/// Persistent world-space `▼ YOU` marker above a living local artificer (U1 §2).
struct YouMarker {
    artificer: ArtificerId,
    root: Entity,
    text_group: Entity,
    texts: [Entity; 5],
    chevron: Entity,
}

/// A text with a 1 px ink outline: a parent plus five `Text2d` children (4 outline + face).
struct Floater {
    root: Entity,
    texts: [Entity; 5],
    /// Cells, y down; `None` for screen-anchored callouts.
    anchor: Option<Vec2>,
    age: f32,
    max: f32,
    /// Damage number: (artificer, running total, seconds since the last hit merged in).
    number: Option<(ArtificerId, u32, f32)>,
    pop: f32,
}

#[derive(Default)]
struct TurnStats {
    caster: Option<ArtificerId>,
    kinds: u8,
    shocked: u64,
    damage: u32,
    kos: u8,
    shown: u8,
}

const SHOWN_SELF_OWN: u8 = 1;
const SHOWN_CONDUCTED: u8 = 2;
const SHOWN_FLOOR: u8 = 4;
const SHOWN_MASTER: u8 = 8;
const SHOWN_DOUBLE_KO: u8 = 16;

#[derive(Resource)]
struct Juice {
    tune: JuiceTuning,
    light: Lighting,
    rng: u32,
    trauma: f32,
    dir: Vec2,
    frame: u32,
    parts: Vec<Particle>,
    /// Ring-buffer cursor once `parts` is full.
    next: usize,
    rings: Vec<Ring>,
    pool: Vec<Entity>,
    arc_pool: Vec<Entity>,
    preview: ShotPreview,
    flashes: Vec<Flash>,
    floaters: Vec<Floater>,
    turn: TurnStats,
    /// Last spell cast per artificer id (projectile colour).
    spell_of: [u8; 64],
    /// Projectile positions last frame (trails).
    trail: Vec<(sim::BodyId, Vec2)>,
    /// (artificer, grounded, pos) as of last frame, for FLOOR GONE!.
    last: Vec<(ArtificerId, bool, Px)>,
    /// Artificers under a blast that were standing: (artificer, seconds left to fall).
    floor_watch: Vec<(ArtificerId, f32)>,
    retreat: Option<Floater>,
    blocks: [bool; 256],
    tones: Vec<[Color; 3]>,
    seat_colors: Vec<Color>,
    ramp: Vec<Color>,
    body_font: Handle<Font>,
    head_font: Handle<Font>,
    /// The UI view's `hud.toast.callout` shows callouts; no world-space banner.
    hud_callouts: bool,
    /// Pixels per cell the number fonts were sized for.
    font_ppc: f32,
    /// Procedural `7×5` pixel-art downward chevron (`▼`) with 1 px ink outline.
    you_chevron: Handle<Image>,
    /// Live `▼ YOU` markers above living local artificer(s).
    you_markers: Vec<YouMarker>,
    /// Last seen `Actors::match_generation` (for tick-0 concentric ring pulse).
    last_match_gen: u64,
    /// Procedural `36×36` pixel ring (radius 16 CSS px) for the slingshot cancel deadzone (§3.3).
    slingshot_ring_img: Handle<Image>,
    slingshot_ring: Option<Entity>,
    slingshot_cancel: Option<Floater>,
    slingshot_power: Option<Floater>,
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

    fn push(&mut self, p: Particle) {
        let cap = usize::from(self.tune.particle_cap).max(16);
        if self.parts.len() < cap {
            self.parts.push(p);
        } else {
            let i = self.next % cap;
            self.parts[i] = p;
            self.next = i + 1;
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
            let a = self.rand() * std::f32::consts::TAU;
            let s = speed.0 + (speed.1 - speed.0) * self.rand();
            let l = life.0 + (life.1 - life.0) * self.rand();
            let color = colors[i % colors.len().max(1)];
            let jitter = Vec2::new(self.spread(), self.spread());
            self.push(Particle {
                pos: at + jitter,
                vel: Vec2::new(a.cos(), a.sin() - up) * s,
                life: l,
                max: l,
                color,
                ramp: false,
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

    fn number_color(&self, key: &str) -> Color {
        self.tune
            .number_colors
            .iter()
            .find(|(k, _)| k == key)
            .map_or(color_of(BONE), |(_, c)| color_of(c))
    }

    fn flash(&mut self, cell: Vec2, color: Vec3, strength: f32, radius: f32, reduced: bool) {
        let s = if reduced {
            strength.min(self.light.reduced_flash_max)
        } else {
            strength
        };
        let secs = f32::from(self.light.explosion_frames.max(1)) / 60.0;
        self.flashes.push(Flash {
            cell,
            color: color * s,
            radius,
            life: secs,
            max: secs,
        });
    }
}

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Callout>();
        let fx = app.world().resource::<Config>().fx;
        if !(fx.juice || fx.shake > 0.0 || fx.hitstop || fx.light) {
            return;
        }
        app.add_systems(Startup, setup).add_systems(
            Update,
            (events, simulate, aim_arc, shake)
                .chain()
                .in_set(GameSet::Sprites),
        );
    }
}

fn color_of(c: &str) -> Color {
    let [r, g, b] = hex(c);
    Color::srgb_u8(r, g, b)
}

fn linear(c: Color) -> Vec3 {
    c.to_linear().to_vec3()
}

fn setup(
    mut commands: Commands,
    data: Res<GameData>,
    fonts: Res<crate::fonts::Fonts>,
    mut images: ResMut<Assets<Image>>,
    hud: Option<Res<HudOwnsCallouts>>,
) {
    let r = &data.present.render;
    let mut tones = vec![[Color::BLACK; 3]; 256];
    for m in &data.set.materials {
        let p = &m.render.palette;
        let pick = |i: usize| color_of(p.get(i).or(p.last()).map_or("#444444", |s| s.as_str()));
        tones[usize::from(m.id)] = [pick(0), pick(1), pick(2)];
    }
    let tune = r.juice.clone().unwrap_or_else(default_juice);
    let ramp = tune.ember_ramp.iter().map(|c| color_of(c)).collect();
    commands.insert_resource(Juice {
        tune,
        light: lighting(r),
        rng: 0x9E37_79B9,
        trauma: 0.0,
        dir: Vec2::Y,
        frame: 0,
        parts: Vec::new(),
        next: 0,
        rings: Vec::new(),
        pool: Vec::new(),
        arc_pool: Vec::new(),
        preview: ShotPreview::default(),
        flashes: Vec::new(),
        floaters: Vec::new(),
        turn: TurnStats::default(),
        spell_of: [0; 64],
        trail: Vec::new(),
        last: Vec::new(),
        floor_watch: Vec::new(),
        retreat: None,
        blocks: rain_blockers(&data.set),
        tones,
        seat_colors: r.player_colors.iter().map(|c| color_of(c)).collect(),
        ramp,
        body_font: fonts.body.clone(),
        head_font: fonts.head.clone(),
        hud_callouts: hud.is_some(),
        font_ppc: 0.0,
        you_chevron: images.add(you_chevron_image()),
        you_markers: Vec::new(),
        last_match_gen: 0,
        slingshot_ring_img: images.add(slingshot_ring_image()),
        slingshot_ring: None,
        slingshot_cancel: None,
        slingshot_power: None,
    });
}

/// Builds a crisp `36×36` pixel circle of radius 16 CSS px with a 1 px `#090A0F` ink outline
/// (mobile spec §3.3 cancel deadzone ring). White ring pixels are tinted at draw time.
fn slingshot_ring_image() -> Image {
    const DIM: usize = 36;
    const CENTER: f32 = (DIM as f32 - 1.0) * 0.5;
    let [ir, ig, ib] = hex(INK);
    let ink = [ir, ig, ib, 220];
    let fill = [255, 255, 255, 255];
    let clear = [0, 0, 0, 0];
    let mut px = Vec::with_capacity(DIM * DIM * 4);
    for y in 0..DIM {
        for x in 0..DIM {
            let d = Vec2::new(x as f32 - CENTER, y as f32 - CENTER).length();
            let c = if (d - 16.0).abs() <= 0.85 {
                fill
            } else if (d - 16.0).abs() <= 1.85 {
                ink
            } else {
                clear
            };
            px.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: DIM as u32,
            height: DIM as u32,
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

/// Builds a crisp `7×5` pixel-art downward triangle chevron (`▼`) inside a `1 px #090A0F` ink
/// outline. White fill is tinted to `player_color` at draw time.
fn you_chevron_image() -> Image {
    let [ir, ig, ib] = hex(INK);
    let ink = [ir, ig, ib, 255];
    let fill = [255, 255, 255, 255];
    let clear = [0, 0, 0, 0];
    #[rustfmt::skip]
    let grid: [[[u8; 4]; 7]; 5] = [
        [ink,   ink,   ink,   ink,   ink,   ink,   ink  ],
        [ink,   fill,  fill,  fill,  fill,  fill,  ink  ],
        [clear, ink,   fill,  fill,  fill,  ink,   clear],
        [clear, clear, ink,   fill,  ink,   clear, clear],
        [clear, clear, clear, ink,   clear, clear, clear],
    ];
    let mut px = Vec::with_capacity(7 * 5 * 4);
    for row in grid {
        for c in row {
            px.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: 7,
            height: 5,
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

fn spawn_you_marker(
    commands: &mut Commands,
    artificer: ArtificerId,
    font: &Handle<Font>,
    chevron_img: &Handle<Image>,
    size: f32,
    color: Color,
    outline: f32,
) -> YouMarker {
    let root = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    let text_group = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            Visibility::Inherited,
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ))
        .id();
    let offs = [
        Vec2::new(-outline, 0.0),
        Vec2::new(outline, 0.0),
        Vec2::new(0.0, -outline),
        Vec2::new(0.0, outline),
        Vec2::ZERO,
    ];
    let texts = offs.map(|o| {
        let face = o == Vec2::ZERO;
        commands
            .spawn((
                Text2d::new("YOU"),
                TextFont::from_font_size(size).with_font(font.clone()),
                TextColor(if face { color } else { color_of(INK) }),
                Anchor::CENTER,
                Transform::from_xyz(o.x, o.y, if face { 0.1 } else { 0.0 }),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(text_group),
            ))
            .id()
    });
    let chevron = commands
        .spawn((
            Sprite {
                image: chevron_img.clone(),
                color,
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, 0.05),
            Visibility::Inherited,
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ))
        .id();
    YouMarker {
        artificer,
        root,
        text_group,
        texts,
        chevron,
    }
}

fn px(p: Px) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

fn kind_key(k: DamageKind) -> &'static str {
    match k {
        DamageKind::Impact => "Impact",
        DamageKind::Blast => "Blast",
        DamageKind::Burn => "Burn",
        DamageKind::Corrode => "Corrode",
        DamageKind::Shock => "Shock",
        DamageKind::Choke => "Choke",
    }
}

fn kind_bit(k: DamageKind) -> u8 {
    1 << (k as u8)
}

/// Spell-tip cell of a artificer: hand pivot 1.5 px above the hitbox centre, staff 10 px along `dir`
/// (world space, y up), as `sprites.rs` draws it.
fn focus_tip(w: &ArtificerView, dir: Vec2) -> Vec2 {
    px(w.pos) + Vec2::new(0.0, -1.5) + Vec2::new(dir.x, -dir.y) * 10.0
}

fn facing_dir(w: &ArtificerView) -> Vec2 {
    if w.facing == sim::view::Facing::Left {
        Vec2::new(-0.7, 0.7)
    } else {
        Vec2::new(0.7, 0.7)
    }
}

/// Spawns an outlined text: four ink copies offset by `outline` px, then the face.
fn spawn_text(
    commands: &mut Commands,
    text: &str,
    font: &Handle<Font>,
    size: f32,
    color: Color,
    outline: f32,
) -> (Entity, [Entity; 5]) {
    let root = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, Z_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    let offs = [
        Vec2::new(-outline, 0.0),
        Vec2::new(outline, 0.0),
        Vec2::new(0.0, -outline),
        Vec2::new(0.0, outline),
        Vec2::ZERO,
    ];
    let texts = offs.map(|o| {
        let face = o == Vec2::ZERO;
        commands
            .spawn((
                Text2d::new(text),
                TextFont::from_font_size(size).with_font(font.clone()),
                TextColor(if face { color } else { color_of(INK) }),
                Anchor::CENTER,
                Transform::from_xyz(o.x, o.y, if face { 0.1 } else { 0.0 }),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(root),
            ))
            .id()
    });
    (root, texts)
}

type TextQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text2d,
        &'static mut TextColor,
        &'static mut TextFont,
    ),
>;

fn set_text(texts: &mut TextQuery, f: &Floater, s: &str) {
    for e in f.texts {
        if let Ok((mut t, _, _)) = texts.get_mut(e)
            && t.0 != s
        {
            t.0 = s.to_string();
        }
    }
}

fn callout(
    commands: &mut Commands,
    j: &mut Juice,
    out: &mut MessageWriter<Callout>,
    text: &'static str,
    at: Vec2,
    self_inflicted: bool,
) {
    out.write(Callout {
        text,
        at,
        self_inflicted,
    });
    if j.hud_callouts {
        return;
    }
    let color = color_of(if self_inflicted {
        &j.tune.callout_colors.1
    } else {
        &j.tune.callout_colors.0
    });
    let size = f32::from(j.tune.callout_px);
    let font = j.head_font.clone();
    let (root, texts) = spawn_text(commands, text, &font, size, color, 2.0);
    j.floaters.push(Floater {
        root,
        texts,
        anchor: None,
        age: 0.0,
        max: f32::from(j.tune.callout_ms) / 1000.0,
        number: None,
        pop: 1.0,
    });
}

#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    cfg: Res<Config>,
    data: Res<GameData>,
    mut clock: ResMut<SimClock>,
    actors: Res<Actors>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut texts: TextQuery,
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
    let wiz = |id: ArtificerId| actors.artificers.iter().find(|w| w.id == id);
    let (heavy_ms, ko_ms) = j.tune.hitstop_ms;
    let mut hold_ms: u8 = 0;
    let mut frame_damage: u32 = 0;
    let mut frame_hit: u64 = 0;
    let ember0 = j.ramp.first().copied().unwrap_or(Color::WHITE);
    let seat_color = |seat: usize, cols: &[Color]| {
        cols.get(seat % cols.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
    };
    let mut pulsed: Vec<ArtificerId> = Vec::new();
    // Tick-0 match start concentric ring pulse on the local artificer (even if opponent moves first).
    if actors.match_generation == 0 {
        j.last_match_gen = 0;
    } else if actors.match_generation != j.last_match_gen {
        j.last_match_gen = actors.match_generation;
        if fx.juice
            && let Some(local_seat) = actors.local_seat
        {
            for w in actors
                .artificers
                .iter()
                .filter(|w| w.alive && w.seat == Some(local_seat))
            {
                let c = seat_color(usize::from(local_seat.0), &j.seat_colors);
                j.rings.push(Ring {
                    cell: px(w.pos),
                    from: TURN_PULSE_FROM_PX,
                    to: TURN_PULSE_TO_PX,
                    age: 0.0,
                    max: TURN_PULSE_S,
                    color: c,
                    alpha_from: 0.9,
                    alpha_to: 0.0,
                    follow: Some(w.id),
                });
                pulsed.push(w.id);
            }
        }
    }
    for e in &clock.frame_events {
        match *e {
            SimEvent::TurnBegan { seat, artificer } => {
                j.turn = TurnStats::default();
                if fx.juice
                    && actors.local_seat == Some(seat)
                    && !pulsed.contains(&artificer)
                    && let Some(w) = wiz(artificer).filter(|w| w.alive)
                {
                    let c = seat_color(usize::from(seat.0), &j.seat_colors);
                    j.rings.push(Ring {
                        cell: px(w.pos),
                        from: TURN_PULSE_FROM_PX,
                        to: TURN_PULSE_TO_PX,
                        age: 0.0,
                        max: TURN_PULSE_S,
                        color: c,
                        alpha_from: 0.9,
                        alpha_to: 0.0,
                        follow: Some(w.id),
                    });
                    pulsed.push(w.id);
                }
            }
            SimEvent::Cast {
                artificer, slot, ..
            } => {
                j.turn.caster = Some(artificer);
                j.spell_of[usize::from(artificer.0 % 64)] = slot;
                if fx.juice
                    && let Some(w) = wiz(artificer)
                {
                    let c = actors.spell_element(w, slot, &data.tables).tip_color();
                    let tip = focus_tip(w, facing_dir(w));
                    j.burst(
                        tip,
                        6,
                        (10.0, 35.0),
                        0.3,
                        (0.12, 0.3),
                        &[c, Color::WHITE],
                        true,
                        0.0,
                    );
                }
            }
            SimEvent::Explosion { at, radius } => {
                let at = px(at);
                let r = f32::from(radius);
                let bomb = radius >= u16::from(j.tune.bomb_radius);
                if fx.juice {
                    let (lo, hi) = j.tune.embers;
                    let n = usize::from(lo)
                        + ((r / 24.0).min(1.0) * f32::from(hi.saturating_sub(lo))) as usize;
                    for _ in 0..n {
                        let a = j.rand() * std::f32::consts::TAU;
                        let s = r * 2.5 + 20.0 + j.rand() * (r * 5.0 + 30.0);
                        let l = 0.35 + j.rand() * 0.35;
                        j.push(Particle {
                            pos: at,
                            vel: Vec2::new(a.cos(), a.sin() - 0.5) * s,
                            life: l,
                            max: l,
                            color: ember0,
                            ramp: true,
                            glow: true,
                            gravity: 140.0,
                            resting: false,
                        });
                    }
                    let shock_color = j.ramp.first().copied().unwrap_or(Color::WHITE);
                    j.rings.push(Ring {
                        cell: at,
                        from: 8.0,
                        to: r + 6.0,
                        age: 0.0,
                        max: SHOCKWAVE_MS / 1000.0,
                        color: shock_color,
                        alpha_from: 0.8,
                        alpha_to: 0.8,
                        follow: None,
                    });
                    // Debris in the tones of what ringed the blast.
                    let (w, h) = source.size();
                    let cells = source.cells();
                    for k in 0..10 {
                        let a = k as f32 / 10.0 * std::f32::consts::TAU;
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
                        j.burst(
                            q,
                            2,
                            (r * 2.0, r * 5.0 + 20.0),
                            0.7,
                            (0.8, 1.6),
                            &tones,
                            false,
                            220.0,
                        );
                    }
                    let ash = [color_of(ASH)];
                    let puffs = usize::from(radius).min(14);
                    j.burst(at, puffs, (5.0, 16.0), 0.9, (0.6, 1.2), &ash, false, -12.0);
                }
                if fx.light {
                    let (lo, hi) = j.light.explosion;
                    let span = f32::from(hi.saturating_sub(lo));
                    let radius_px = f32::from(lo) + (r / 24.0).min(1.0) * span;
                    j.flash(
                        at,
                        Vec3::new(1.0, 0.45, 0.12),
                        2.2,
                        radius_px,
                        fx.reduced_flash,
                    );
                }
                let kick = if bomb {
                    j.tune.kick_bomb
                } else {
                    j.tune.kick_chain
                };
                j.kick(kick, Some(at), center_cell);
                if bomb {
                    hold_ms = hold_ms.max(heavy_ms);
                }
                // FLOOR GONE!: a artificer standing within reach of the blast's lower half.
                for &(id, grounded, p) in &j.last {
                    let d = px(p) + Vec2::new(0.0, 7.0) - at;
                    if grounded && d.length() <= r + 4.0 && d.y >= -r * 0.5 {
                        j.floor_watch.push((id, 0.6));
                    }
                }
            }
            SimEvent::Impact { at, mat, .. } => {
                let at = px(at);
                let k = j.tune.kick_impact;
                j.kick(k, Some(at), center_cell);
                if fx.juice {
                    let tones = j.material_tones(mat.0);
                    j.burst(at, 5, (15.0, 45.0), 0.8, (0.4, 0.9), &tones, false, 220.0);
                    j.burst(at, 4, (20.0, 60.0), 0.4, (0.1, 0.25), &[ember0], true, 0.0);
                }
            }
            SimEvent::Damage {
                artificer,
                amount,
                kind,
                at,
                ..
            } => {
                j.turn.kinds |= kind_bit(kind);
                j.turn.damage += u32::from(amount);
                frame_damage += u32::from(amount);
                frame_hit |= 1u64 << (artificer.0 % 64);
                let self_hit = j.turn.caster == Some(artificer);
                let anchor = wiz(artificer).map_or(px(at), |w| px(w.pos));
                if fx.juice {
                    let batch = f32::from(j.tune.number_batch_ms) / 1000.0;
                    let merged = j.floaters.iter_mut().find(|f| {
                        f.number
                            .is_some_and(|(id, _, since)| id == artificer && since < batch)
                    });
                    if let Some(f) = merged {
                        let (id, total, _) = f.number.unwrap_or((artificer, 0, 0.0));
                        let total = total + u32::from(amount);
                        f.number = Some((id, total, 0.0));
                        f.age = f.age.min(0.1);
                        f.pop = 1.0;
                        let f: &Floater = f;
                        set_text(&mut texts, f, &format!("-{total}"));
                    } else {
                        let color = if self_hit {
                            j.number_color("Self")
                        } else {
                            j.number_color(kind_key(kind))
                        };
                        let ppc = rig.ppc.max(1.0);
                        let size = f32::from(j.tune.number_px) * ppc;
                        let font = j.body_font.clone();
                        let label = format!("-{amount}");
                        let (root, texts) =
                            spawn_text(&mut commands, &label, &font, size, color, ppc);
                        let off = j.spread() * 3.0;
                        j.floaters.push(Floater {
                            root,
                            texts,
                            anchor: Some(anchor + Vec2::new(off, -12.0)),
                            age: 0.0,
                            max: f32::from(j.tune.number_ms) / 1000.0,
                            number: Some((artificer, u32::from(amount), 0.0)),
                            pop: 1.0,
                        });
                    }
                    let shown = j.turn.shown;
                    if self_hit && shown & SHOWN_SELF_OWN == 0 {
                        j.turn.shown |= SHOWN_SELF_OWN;
                        callout(&mut commands, j, &mut out, "Self-Own!", anchor, true);
                    }
                    if kind == DamageKind::Shock {
                        j.turn.shocked |= 1u64 << (artificer.0 % 64);
                        if j.turn.shocked.count_ones() >= 2 && shown & SHOWN_CONDUCTED == 0 {
                            j.turn.shown |= SHOWN_CONDUCTED;
                            callout(&mut commands, j, &mut out, "Conducted!", anchor, false);
                            hold_ms = hold_ms.max(heavy_ms);
                        }
                    }
                    // A chain: three kinds, or two environmental kinds past the threshold.
                    let env = j.turn.kinds & !kind_bit(DamageKind::Impact);
                    let chain = j.turn.kinds.count_ones() >= 3
                        || (env.count_ones() >= 2
                            && j.turn.damage >= u32::from(j.tune.masterpiece_dmg));
                    if chain && j.turn.shown & SHOWN_MASTER == 0 {
                        j.turn.shown |= SHOWN_MASTER;
                        let text = "Alchemical Masterpiece!";
                        callout(&mut commands, j, &mut out, text, anchor, false);
                    }
                }
            }
            SimEvent::Knockout { artificer, at } | SimEvent::RingOut { artificer, at } => {
                let at = wiz(artificer).map_or(px(at), |w| px(w.pos));
                j.turn.kos += 1;
                if fx.juice {
                    let seat = wiz(artificer)
                        .and_then(|w| w.seat)
                        .map_or(0, |s| usize::from(s.0));
                    let c = j
                        .seat_colors
                        .get(seat % j.seat_colors.len().max(1))
                        .copied()
                        .unwrap_or(Color::WHITE);
                    let poof = [c, color_of(BONE)];
                    j.burst(at, 20, (20.0, 70.0), 0.6, (0.5, 1.1), &poof, true, 60.0);
                    j.burst(
                        at,
                        8,
                        (6.0, 20.0),
                        1.0,
                        (0.9, 1.6),
                        &[color_of(ASH)],
                        false,
                        -15.0,
                    );
                    if j.turn.kos >= 2 && j.turn.shown & SHOWN_DOUBLE_KO == 0 {
                        j.turn.shown |= SHOWN_DOUBLE_KO;
                        callout(&mut commands, j, &mut out, "Double KO!", at, false);
                    }
                }
                if fx.light {
                    j.flash(at, Vec3::new(0.9, 0.8, 1.0), 1.6, 40.0, fx.reduced_flash);
                }
                let k = j.tune.kick_knockout;
                j.kick(k, Some(at), center_cell);
                hold_ms = hold_ms.max(ko_ms);
            }
            SimEvent::SuddenDeath { .. } => {
                let k = j.tune.kick_sudden_death;
                j.kick(k, None, center_cell);
            }
            SimEvent::Footstep { mat, at, .. } if fx.juice => {
                let tones = j.material_tones(mat.0);
                j.burst(
                    px(at),
                    2,
                    (4.0, 10.0),
                    0.8,
                    (0.2, 0.4),
                    &tones[..2],
                    false,
                    60.0,
                );
            }
            SimEvent::Landed { mat, at, speed, .. } if fx.juice && speed > 384 => {
                let tones = j.material_tones(mat.0);
                j.burst(
                    px(at),
                    8,
                    (8.0, 24.0),
                    0.6,
                    (0.3, 0.6),
                    &tones,
                    false,
                    120.0,
                );
            }
            _ => {}
        }
    }
    // Multi-kill-sized hit: 30+ damage across two or more artificers in one frame.
    if frame_damage >= 30 && frame_hit.count_ones() >= 2 {
        hold_ms = hold_ms.max(ko_ms);
    }
    if fx.hitstop && hold_ms > 0 {
        clock.hold = clock.hold.max(f32::from(hold_ms) / 1000.0);
    }

    // FLOOR GONE!: a watched artificer is no longer standing.
    let mut i = 0;
    while i < j.floor_watch.len() {
        let (id, left) = j.floor_watch[i];
        let falling = wiz(id).is_some_and(|w| w.alive && !w.grounded);
        if falling && fx.juice && j.turn.shown & SHOWN_FLOOR == 0 {
            j.turn.shown |= SHOWN_FLOOR;
            let at = wiz(id).map_or(Vec2::ZERO, |w| px(w.pos));
            callout(&mut commands, j, &mut out, "Floor Gone!", at, false);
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
            .artificers
            .iter()
            .filter(|w| w.alive)
            .map(|w| (w.id, w.grounded, w.pos)),
    );
}

fn ramp_color(ramp: &[Color], t: f32) -> Color {
    match ramp.len() {
        0 => Color::WHITE,
        1 => ramp[0],
        n => {
            let x = t.clamp(0.0, 1.0) * (n - 1) as f32;
            let i = (x.floor() as usize).min(n - 2);
            ramp[i].mix(&ramp[i + 1], x - i as f32)
        }
    }
}

/// Emitters: projectile trails, hover motes, stain drips.
fn emit(j: &mut Juice, actors: &Actors, tables: &sim::Tables, retreat: bool) {
    let prev = std::mem::take(&mut j.trail);
    for b in &actors.bodies {
        let p = px(b.pos);
        let (el, _) = actors.body_style(b, tables);
        let c = el.tip_color();
        let from = prev
            .iter()
            .find(|(id, _)| *id == b.id)
            .map_or(p, |(_, q)| *q);
        let steps = ((p - from).length().ceil() as usize).clamp(1, 12);
        for k in 0..steps {
            let q = from + (p - from) * (k as f32 / steps as f32);
            let l = 0.07 + 0.02 * j.rand();
            j.push(Particle {
                pos: q,
                vel: Vec2::ZERO,
                life: l,
                max: l,
                color: c,
                ramp: false,
                glow: true,
                gravity: 0.0,
                resting: false,
            });
        }
        j.trail.push((b.id, p));
    }
    for wz in actors.artificers.iter().filter(|w| w.alive) {
        let feet = px(wz.pos) + Vec2::new(0.0, 7.0);
        if wz.hovering && j.frame.is_multiple_of(5) {
            let c = color_of(if retreat { AMBER } else { MOTE });
            let x = j.spread() * 3.0;
            j.burst(
                feet + Vec2::new(x, 0.0),
                1,
                (6.0, 14.0),
                -0.8,
                (0.3, 0.6),
                &[c],
                true,
                30.0,
            );
        }
        // A drip every 12–18 frames per stained artificer.
        let id = u32::from(wz.id.0);
        let period = 12 + (id * 7) % 7;
        if !(j.frame + id * 5).is_multiple_of(period) {
            continue;
        }
        if let Some(k) = wz.stains.iter().position(|&g| g > 0)
            && k < STAINS.len()
        {
            let c = color_of(STAINS[k]);
            let x = j.spread() * 3.0;
            let at = px(wz.pos) + Vec2::new(x, 2.0);
            let (up, glow, g) = if k == STAIN_BURNING {
                (1.0, true, -40.0)
            } else {
                (-0.5, false, 120.0)
            };
            j.burst(at, 1, (2.0, 6.0), up, (0.4, 0.8), &[c], glow, g);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn simulate(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    data: Res<GameData>,
    clock: Res<SimClock>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    pointer: Res<Pointer>,
    source: Res<WorldSource>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut lights: ResMut<Lights>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut roots: Query<(&mut Transform, &mut Visibility), (Without<Sprite>, Without<Text2d>)>,
    mut texts: TextQuery,
) {
    let fx = cfg.fx;
    let j = &mut *juice;
    let frozen = clock.hold > 0.0;
    let dt = if frozen {
        0.0
    } else {
        time.delta_secs().min(0.05)
    };
    if !frozen {
        j.frame = j.frame.wrapping_add(1);
    }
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
    let retreat = actors.turn.is_some_and(|t| t.phase == TurnPhase::Retreat);
    if fx.juice && !frozen {
        emit(j, &actors, &data.tables, retreat);
    }

    // Particles.
    let blocks = j.blocks;
    let ramp = j.ramp.clone();
    j.parts.retain_mut(|p| {
        p.life -= dt;
        if p.life <= 0.0 {
            return false;
        }
        if p.ramp {
            p.color = ramp_color(&ramp, 1.0 - p.life / p.max);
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
    if j.next > j.parts.len() {
        j.next = 0;
    }
    // Shockwave & identity pulse rings: 1 px expanding circles.
    let mut ring_px: Vec<(Vec2, Color)> = Vec::new();
    j.rings.retain_mut(|r| {
        r.age += dt;
        let t = (r.age / r.max.max(0.001)).clamp(0.0, 1.0);
        if r.age >= r.max {
            return false;
        }
        if let Some(wid) = r.follow
            && let Some(w) = actors.artificers.iter().find(|w| w.id == wid && w.alive)
        {
            r.cell = px(w.pos);
        }
        let rad = r.from + (r.to - r.from).max(0.0) * t;
        let alpha = (r.alpha_from + (r.alpha_to - r.alpha_from) * t).clamp(0.0, 1.0);
        let col = r.color.with_alpha(alpha);
        let n = ((rad * std::f32::consts::TAU) as usize).clamp(16, 200);
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            ring_px.push((r.cell + Vec2::new(a.cos(), a.sin()) * rad, col));
        }
        true
    });
    let want = j.parts.len() + ring_px.len();
    while j.pool.len() < want {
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
    let n_parts = j.parts.len();
    for (i, &e) in j.pool.iter().enumerate() {
        let Ok((mut s, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        let drawn = if let Some(p) = j.parts.get(i) {
            let fade = (p.life / p.max).clamp(0.0, 1.0);
            let a = if p.glow {
                fade.sqrt()
            } else {
                fade.min(0.3) / 0.3
            };
            Some((p.pos, p.color.with_alpha(a)))
        } else {
            ring_px.get(i - n_parts).copied()
        };
        let Some((pos, color)) = drawn else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        s.color = color;
        let c = cell_to_world(pos.floor() + Vec2::splat(0.5), actors.size);
        tf.translation = c.extend(Z_PARTICLE);
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }

    if fx.light {
        push_lights(j, &actors, &data.tables, &input, dt, &mut lights);
    }

    // Floating text.
    let ppc = rig.ppc.max(1.0);
    if (ppc - j.font_ppc).abs() > 0.01 {
        j.font_ppc = ppc;
        for f in j.floaters.iter().filter(|f| f.number.is_some()) {
            for e in f.texts {
                if let Ok((_, _, mut font)) = texts.get_mut(e) {
                    font.font_size = FontSize::Px(f32::from(j.tune.number_px) * ppc);
                }
            }
        }
    }
    let to_screen = |cell: Vec2| (cell_to_world(cell, actors.size) - rig.center) * rig.ppc;
    let rise_px = f32::from(j.tune.number_rise_px) * ppc;
    let line = f32::from(j.tune.callout_px) * 1.2;
    let top = rig.view.y / 2.0 - f32::from(j.tune.callout_px) * 1.8;
    let mut slot = 0.0;
    j.floaters.retain_mut(|f| {
        f.age += dt;
        f.pop = (f.pop - dt * 10.0).max(0.0); // 1.25 → 1.0 in 100 ms
        if let Some(n) = f.number.as_mut() {
            n.2 += dt;
        }
        if f.age >= f.max {
            commands.entity(f.root).despawn();
            return false;
        }
        let Ok((mut tf, mut vis)) = roots.get_mut(f.root) else {
            return true; // spawned this frame
        };
        let p = match f.anchor {
            Some(a) => {
                let k = (f.age / f.max).min(1.0);
                to_screen(a) + Vec2::new(0.0, rise_px * (1.0 - (1.0 - k) * (1.0 - k)))
            }
            None => {
                let y = top - slot;
                slot += line;
                Vec2::new(0.0, y)
            }
        };
        tf.translation = p.round().extend(Z_TEXT);
        tf.scale = Vec3::splat(1.0 + 0.25 * f.pop);
        let fade = ((f.max - f.age) / 0.3).clamp(0.0, 1.0);
        for e in f.texts {
            if let Ok((_, mut c, _)) = texts.get_mut(e) {
                c.0 = c.0.with_alpha(fade);
            }
        }
        *vis = Visibility::Inherited;
        true
    });

    // Retreat countdown at the active artificer's feet (CD §5.2).
    let countdown = actors
        .turn
        .filter(|t| fx.juice && t.phase == TurnPhase::Retreat)
        .and_then(|t| t.ticks_left)
        .zip(actors.active());
    match countdown {
        Some((ticks, wz)) => {
            if j.retreat.is_none() {
                let font = j.body_font.clone();
                let (root, texts) =
                    spawn_text(&mut commands, "", &font, 9.0 * ppc, color_of(AMBER), ppc);
                j.retreat = Some(Floater {
                    root,
                    texts,
                    anchor: None,
                    age: 0.0,
                    max: 0.0,
                    number: None,
                    pop: 0.0,
                });
            }
            if let Some(f) = &j.retreat {
                let secs = ticks.div_ceil(60);
                set_text(&mut texts, f, &format!("Retreat {secs}"));
                if let Ok((_, mut c, _)) = texts.get_mut(f.texts[4]) {
                    c.0 = color_of(if secs <= 1 { WARN } else { AMBER });
                }
                if let Ok((mut tf, mut vis)) = roots.get_mut(f.root) {
                    // Pulse as each second starts.
                    let frac = (ticks % 60) as f32 / 60.0;
                    tf.scale = Vec3::splat(1.0 + 0.2 * frac * frac * frac);
                    tf.translation = to_screen(px(wz.pos) + Vec2::new(0.0, 14.0))
                        .round()
                        .extend(Z_TEXT);
                    *vis = Visibility::Inherited;
                }
            }
        }
        None => {
            if let Some(f) = j.retreat.take() {
                commands.entity(f.root).despawn();
            }
        }
    }

    // Persistent world-space `▼ YOU` tag on every living local artificer (U1 §2).
    // Spectators (`local_seat == None`) and the title attract scene show no marker.
    let local_artificers: Vec<&ArtificerView> = if fx.juice {
        match actors.local_seat {
            Some(seat) => actors
                .artificers
                .iter()
                .filter(|w| w.alive && w.seat == Some(seat))
                .collect(),
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };
    j.you_markers.retain(|m| {
        let keep = local_artificers.iter().any(|w| w.id == m.artificer);
        if !keep {
            commands.entity(m.root).despawn();
        }
        keep
    });
    let you_font_px = (6.0 * ppc).max(11.0);
    let you_outline = (0.5 * ppc).max(1.0);
    for w in &local_artificers {
        if !j.you_markers.iter().any(|m| m.artificer == w.id) {
            let seat = w.seat.map_or(0, |s| usize::from(s.0));
            let c = j
                .seat_colors
                .get(seat % j.seat_colors.len().max(1))
                .copied()
                .unwrap_or(Color::WHITE);
            let font = j.body_font.clone();
            let chev = j.you_chevron.clone();
            j.you_markers.push(spawn_you_marker(
                &mut commands,
                w.id,
                &font,
                &chev,
                you_font_px,
                c,
                you_outline,
            ));
        }
    }
    let round = actors.turn.map_or(1, |t| t.round);
    let is_local_turn = actors.local_seat.is_some()
        && actors.turn.is_some_and(|t| {
            t.active_seat == actors.local_seat
                && matches!(t.phase, TurnPhase::TurnIntro | TurnPhase::Action)
        });
    let emphasized = round <= 1 || is_local_turn;
    let alpha = if emphasized { 1.0 } else { 0.55 };
    let bounce = if emphasized {
        (time.elapsed_secs() * YOU_BOUNCE_HZ * std::f32::consts::TAU).sin() * YOU_BOUNCE_PX
    } else {
        0.0
    };
    let chev_scale = ppc.round().max(1.0);
    for m in &j.you_markers {
        let Some(w) = local_artificers.iter().find(|w| w.id == m.artificer) else {
            continue;
        };
        let seat = w.seat.map_or(0, |s| usize::from(s.0));
        let face_col = j
            .seat_colors
            .get(seat % j.seat_colors.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
            .with_alpha(alpha);
        let ink_col = color_of(INK).with_alpha(alpha);
        // TeamPip top sits at `w.pos.y - 20.5`; anchor chevron 6 cell-px above pip.
        let anchor_cell = px(w.pos) + Vec2::new(0.0, -26.5 - bounce);
        if let Ok((mut tf, mut vis)) = roots.get_mut(m.root) {
            tf.translation = to_screen(anchor_cell).round().extend(Z_TEXT);
            *vis = Visibility::Inherited;
        }
        if let Ok((mut ttf, _)) = roots.get_mut(m.text_group) {
            ttf.translation = Vec3::new(
                0.0,
                if emphasized {
                    (6.5 * ppc).round()
                } else {
                    (1.5 * ppc).round()
                },
                0.0,
            );
        }
        for (idx, &e) in m.texts.iter().enumerate() {
            if let Ok((_, mut col, mut font)) = texts.get_mut(e) {
                col.0 = if idx == 4 { face_col } else { ink_col };
                font.font_size = FontSize::Px(you_font_px);
            }
        }
        if let Ok((mut spr, mut ctf, mut cvis)) = sprites.get_mut(m.chevron) {
            spr.color = face_col;
            ctf.scale = Vec3::splat(chev_scale);
            *cvis = if emphasized {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }

    // Touch pull-back slingshot HUD: 16 px ash deadzone ring + `Cancel` caption at anchor, and
    // brass power readout (`68%`) 24 CSS px above the active artificer (mobile spec §3.3).
    if fx.juice
        && let Some(sling) = pointer.slingshot
    {
        let ring_e = *j.slingshot_ring.get_or_insert_with(|| {
            commands
                .spawn((
                    Sprite {
                        image: j.slingshot_ring_img.clone(),
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.0, Z_TEXT - 0.5),
                    Visibility::Hidden,
                    RenderLayers::layer(SCREEN_LAYER),
                ))
                .id()
        });
        let anchor_scr = Vec2::new(
            sling.anchor.x - rig.view.x * 0.5,
            rig.view.y * 0.5 - sling.anchor.y,
        );
        if let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(ring_e) {
            spr.color = color_of(if sling.in_deadzone { MOTE } else { ASH })
                .with_alpha(if sling.in_deadzone { 0.85 } else { 0.35 });
            tf.translation = anchor_scr.round().extend(Z_TEXT - 0.5);
            *vis = Visibility::Inherited;
        }
        if sling.in_deadzone {
            let font = j.body_font.clone();
            let cancel = j.slingshot_cancel.get_or_insert_with(|| {
                let (root, ts) =
                    spawn_text(&mut commands, "Cancel", &font, 12.0, color_of(MOTE), 1.0);
                Floater {
                    root,
                    texts: ts,
                    anchor: None,
                    age: 0.0,
                    max: 0.0,
                    number: None,
                    pop: 0.0,
                }
            });
            if let Ok((mut tf, mut vis)) = roots.get_mut(cancel.root) {
                let cap_y = (anchor_scr.y + 24.0).min(rig.view.y * 0.5 - 14.0);
                tf.translation = Vec2::new(anchor_scr.x, cap_y).round().extend(Z_TEXT);
                *vis = Visibility::Inherited;
            }
            if let Some(p) = &j.slingshot_power
                && let Ok((_, mut vis)) = roots.get_mut(p.root)
            {
                *vis = Visibility::Hidden;
            }
        } else {
            if let Some(cancel) = &j.slingshot_cancel
                && let Ok((_, mut vis)) = roots.get_mut(cancel.root)
            {
                *vis = Visibility::Hidden;
            }
            if let (Some(pf), Some(w)) = (sling.power_frac, actors.active()) {
                let pct = crate::pointer::slingshot_power_u8(pf);
                let font = j.body_font.clone();
                let power = j.slingshot_power.get_or_insert_with(|| {
                    let (root, ts) =
                        spawn_text(&mut commands, "", &font, 14.0, color_of(AMBER), 1.0);
                    Floater {
                        root,
                        texts: ts,
                        anchor: None,
                        age: 0.0,
                        max: 0.0,
                        number: None,
                        pop: 0.0,
                    }
                });
                set_text(&mut texts, power, &format!("{pct}%"));
                if let Ok((mut tf, mut vis)) = roots.get_mut(power.root) {
                    let wiz_scr = to_screen(px(w.pos));
                    // Sit clearly above the artificer and `▼ YOU` marker (never under the finger).
                    let offset_y = (35.0 * ppc + 20.0).max(56.0);
                    let above = (wiz_scr.y + offset_y)
                        .clamp(-rig.view.y * 0.5 + 16.0, rig.view.y * 0.5 - 20.0);
                    let x = wiz_scr
                        .x
                        .clamp(-rig.view.x * 0.5 + 28.0, rig.view.x * 0.5 - 28.0);
                    tf.translation = Vec2::new(x, above).round().extend(Z_TEXT);
                    *vis = Visibility::Inherited;
                }
            }
        }
    } else {
        if let Some(ring_e) = j.slingshot_ring
            && let Ok((_, _, mut vis)) = sprites.get_mut(ring_e)
        {
            *vis = Visibility::Hidden;
        }
        if let Some(cancel) = &j.slingshot_cancel
            && let Ok((_, mut vis)) = roots.get_mut(cancel.root)
        {
            *vis = Visibility::Hidden;
        }
        if let Some(power) = &j.slingshot_power
            && let Ok((_, mut vis)) = roots.get_mut(power.root)
        {
            *vis = Visibility::Hidden;
        }
    }
}

/// Lights for the post pass: flashes, projectiles, the active spell tip, eyes, a few sparks.
fn push_lights(
    j: &mut Juice,
    actors: &Actors,
    tables: &sim::Tables,
    input: &LocalInput,
    dt: f32,
    lights: &mut Lights,
) {
    let l = &j.light;
    j.flashes.retain_mut(|f| {
        f.life -= dt;
        if f.life > 0.0 {
            lights.0.push(Light {
                cell: f.cell,
                color: f.color * (f.life / f.max),
                radius: f.radius,
            });
        }
        f.life > 0.0
    });
    let (rmin, rmax, ps) = l.projectile;
    for (i, b) in actors.bodies.iter().enumerate() {
        let (el, _) = actors.body_style(b, tables);
        let c = el.tip_color();
        let wob = ((j.frame as f32 * 0.4 + i as f32 * 1.7).sin() + 1.0) / 2.0;
        lights.0.push(Light {
            cell: px(b.pos),
            color: linear(c) * ps * 1.6,
            radius: f32::from(rmin) + (f32::from(rmax) - f32::from(rmin)) * wob,
        });
    }
    let active = actors.active().map(|w| w.id);
    let acting_phase = actors.turn.is_none_or(|t| {
        matches!(
            t.phase,
            TurnPhase::TurnIntro | TurnPhase::Action | TurnPhase::Retreat | TurnPhase::Sandbox
        )
    });
    let (tr, ts) = l.wand_tip;
    let (er, es) = l.eyes;
    let mut eyes = Vec::new();
    for wz in actors.artificers.iter().filter(|w| w.alive) {
        if active == Some(wz.id) {
            let charge = input.charge().unwrap_or(0.0);
            let c = actors.spell_element(wz, input.wand, tables).tip_color();
            lights.0.push(Light {
                cell: focus_tip(wz, input.aim_dir),
                color: linear(c) * ts * 1.6 * (1.0 + charge),
                radius: f32::from(tr),
            });
            if acting_phase {
                let seat = usize::from(wz.seat.map_or(wz.team.0, |s| s.0));
                let sc = j
                    .seat_colors
                    .get(seat % j.seat_colors.len().max(1))
                    .copied()
                    .unwrap_or(Color::WHITE);
                lights.0.push(Light {
                    cell: px(wz.pos) + Vec2::new(0.0, 6.0),
                    color: linear(sc) * 0.40,
                    radius: 14.0,
                });
            }
        }
        eyes.push(Light {
            cell: px(wz.pos) + Vec2::new(0.0, -5.0),
            color: Vec3::new(0.9, 0.75, 0.45) * es * 1.6,
            radius: f32::from(er),
        });
    }
    lights.0.extend(eyes);
    for p in j.parts.iter().filter(|p| p.glow).take(6) {
        lights.0.push(Light {
            cell: p.pos,
            color: linear(p.color) * 0.5 * (p.life / p.max),
            radius: 6.0,
        });
    }
}

/// The diegetic aim arc (Neon C3 P1): `Sim::preview_shot` for the local active artificer's
/// current spell, aim and charge, `arc_ms` of flight as 2×2 dots every `arc_every` ticks with
/// a 1 px ink outline.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn aim_arc(
    mut commands: Commands,
    cfg: Res<Config>,
    data: Res<GameData>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    pointer: Res<Pointer>,
    source: Res<WorldSource>,
    mut juice: ResMut<Juice>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    // Reads the lockstep sim in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let j = &mut *juice;
    let mut dots: Vec<(Vec2, bool)> = Vec::new();
    let in_match = matches!(&*source, WorldSource::Match(_));
    let deadzone_cancel = pointer.slingshot.is_some_and(|s| s.in_deadzone);
    let aiming = cfg.fx.juice
        && cfg.local_input
        && !actors.stand_in
        && !deadzone_cancel
        && (!in_match || crate::play::with_net(|n| n.human_turn()).unwrap_or(false))
        && actors
            .turn
            .is_some_and(|t| t.phase == TurnPhase::Action && !t.cast_this_turn);
    let mut arc = |sim: &sim::Sim, w: &sim::ArtificerView| {
        let power = input
            .charge()
            .map_or(100, |c| (c * 100.0).round().clamp(1.0, 100.0) as u8);
        let ticks = (u32::from(j.tune.arc_ms) * 60 / 1000) as u16;
        if sim
            .preview_shot(w.id, input.wand, input.aim, power, ticks, &mut j.preview)
            .is_ok()
        {
            let every = usize::from(j.tune.arc_every.max(1));
            let step = if j.preview.instant { every * 4 } else { every };
            for p in j.preview.path.iter().skip(step).step_by(step) {
                dots.push((px(*p), false));
            }
        }
    };
    if aiming && let Some(w) = actors.active() {
        match &*source {
            WorldSource::Sim { sim, .. } => arc(sim, w),
            WorldSource::Match(_) => {
                crate::play::with_net(|n| n.sim().map(|sim| arc(sim, w)));
            }
            WorldSource::Synthetic { .. } => {}
        }
    }
    // Two sprites per dot: an ink square one cell bigger each side, then the face.
    while j.arc_pool.len() < dots.len() * 2 {
        let e = commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::ONE),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_ARC),
                Visibility::Hidden,
            ))
            .id();
        j.arc_pool.push(e);
    }
    // During touch slingshot, tint the forward arc with `#FFF07A` / selected spell accent (§3.3).
    let face = if pointer.slingshot.is_some_and(|s| !s.in_deadzone)
        && let Some(w) = actors.active()
    {
        let tip = actors
            .spell_element(w, input.wand, &data.tables)
            .tip_color();
        let hi = color_of("#FFF07A");
        tip.mix(&hi, 0.45)
    } else {
        color_of(&j.tune.arc_color)
    };
    let ink = color_of(INK);
    for (i, &e) in j.arc_pool.iter().enumerate() {
        let Ok((mut s, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        let Some(&(p, bracket)) = dots.get(i / 2) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        let outline = i % 2 == 0;
        let size = if bracket { 1.0 } else { 2.0 };
        s.custom_size = Some(Vec2::splat(if outline { size + 2.0 } else { size }));
        s.color = if outline { ink } else { face };
        // 2×2 dots centre on a cell corner, 1×1 brackets on a cell centre.
        let c = cell_to_world(p.round(), actors.size)
            + if bracket {
                Vec2::new(0.5, -0.5)
            } else {
                Vec2::ZERO
            };
        tf.translation = c.extend(Z_ARC + if outline { 0.0 } else { 0.01 });
        *vis = Visibility::Inherited;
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
    let decay = juice.tune.trauma_decay;
    juice.trauma = (juice.trauma - decay * dt).max(0.0);
    let scale = cfg.fx.shake;
    if scale <= 0.0 || juice.trauma <= 0.0 {
        tf.translation.x = 0.0;
        tf.translation.y = 0.0;
        return;
    }
    let ppc = rig.ppc.max(1.0);
    let t = time.elapsed_secs();
    let amp = juice.trauma * juice.trauma * juice.tune.shake_px * scale;
    let n1 = (t * 47.0).sin() * 0.6 + (t * 83.0 + 1.3).sin() * 0.4;
    let n2 = (t * 59.0 + 0.7).sin() * 0.6 + (t * 97.0 + 2.1).sin() * 0.4;
    let d = juice.dir;
    let perp = Vec2::new(-d.y, d.x);
    // Whole sim pixels, no rotation.
    let off = ((d * n1 + perp * 0.35 * n2) * amp).round() * ppc;
    tf.translation.x = off.x;
    tf.translation.y = off.y;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_juice_defaults_match_render_ron() {
        let data = GameData::load().unwrap();
        let mut shipped = data.present.render.juice.clone().unwrap();
        // The built-in fallback leaves number colours to `BONE`; everything else must agree.
        shipped.number_colors.clear();
        assert_eq!(shipped, default_juice());
    }

    #[test]
    fn ember_ramp_runs_hot_to_ash() {
        let ramp: Vec<Color> = ["#FFD059", "#FF6A1A", "#2B2E3B"]
            .iter()
            .map(|c| color_of(c))
            .collect();
        assert_eq!(ramp_color(&ramp, 0.0), ramp[0]);
        assert_eq!(ramp_color(&ramp, 0.5), ramp[1]);
        assert_eq!(ramp_color(&ramp, 1.0), ramp[2]);
        assert_eq!(ramp_color(&ramp, 7.0), ramp[2]);
        assert_eq!(ramp_color(&[], 0.3), Color::WHITE);
    }

    #[test]
    fn particles_are_a_ring_buffer_at_the_cap() {
        let data = GameData::load().unwrap();
        let mut tune = default_juice();
        tune.particle_cap = 16;
        let mut j = Juice {
            tune,
            light: lighting(&data.present.render),
            rng: 1,
            trauma: 0.0,
            dir: Vec2::Y,
            frame: 0,
            parts: Vec::new(),
            next: 0,
            rings: Vec::new(),
            pool: Vec::new(),
            arc_pool: Vec::new(),
            preview: ShotPreview::default(),
            flashes: Vec::new(),
            floaters: Vec::new(),
            turn: TurnStats::default(),
            spell_of: [0; 64],
            trail: Vec::new(),
            last: Vec::new(),
            floor_watch: Vec::new(),
            retreat: None,
            blocks: [false; 256],
            tones: Vec::new(),
            seat_colors: Vec::new(),
            ramp: Vec::new(),
            body_font: Handle::default(),
            head_font: Handle::default(),
            hud_callouts: false,
            font_ppc: 0.0,
            you_chevron: Handle::default(),
            you_markers: Vec::new(),
            last_match_gen: 0,
            slingshot_ring_img: Handle::default(),
            slingshot_ring: None,
            slingshot_cancel: None,
            slingshot_power: None,
        };
        j.burst(
            Vec2::ZERO,
            40,
            (1.0, 2.0),
            0.0,
            (1.0, 1.0),
            &[Color::WHITE],
            false,
            0.0,
        );
        assert_eq!(j.parts.len(), 16);
        // The newest burst overwrote the oldest slots.
        j.burst(
            Vec2::splat(9.0),
            1,
            (0.0, 0.0),
            0.0,
            (1.0, 1.0),
            &[Color::BLACK],
            false,
            0.0,
        );
        assert_eq!(j.parts.len(), 16);
        assert!(j.parts.iter().filter(|p| p.color == Color::BLACK).count() == 1);
        // Kicks saturate at 1.
        j.kick(0.7, None, Vec2::ZERO);
        j.kick(0.7, Some(Vec2::new(10.0, 0.0)), Vec2::ZERO);
        assert_eq!(j.trauma, 1.0);
        assert_eq!(j.dir, Vec2::new(-1.0, 0.0));
    }

    #[test]
    fn you_chevron_has_ink_outline_and_triangle_fill() {
        let img = you_chevron_image();
        let data = img.data.as_ref().expect("image bytes");
        assert_eq!(data.len(), 7 * 5 * 4);
        let fill_px = data
            .chunks_exact(4)
            .filter(|c| *c == [255, 255, 255, 255])
            .count();
        assert_eq!(fill_px, 9); // 5 + 3 + 1 downward triangle
    }

    #[test]
    fn slingshot_ring_has_16px_radius_pixels() {
        let img = slingshot_ring_image();
        let data = img.data.as_ref().expect("image bytes");
        assert_eq!(data.len(), 36 * 36 * 4);
        let ring_px = data
            .chunks_exact(4)
            .filter(|c| *c == [255, 255, 255, 255])
            .count();
        assert!(
            ring_px > 60 && ring_px < 260,
            "expected crisp ring, got {ring_px} px"
        );
    }
}
