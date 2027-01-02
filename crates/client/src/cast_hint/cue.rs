//! Two small moving pictures for a first visit: that a longer hold (or pull) throws farther, and that
//! some spells are painted. Each goes for good once the player has done it. Drawing only.
use super::*;
use crate::camera::SCREEN_LAYER;
use crate::ui_view::notices::Region;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::ui::{ComputedNode, UiGlobalTransform};

/// Set after a throw that was clearly farther on purpose.
const FAR_KEY: &str = "artificers.threw_far.v1";
/// Set after the first painted stroke.
const PAINTED_KEY: &str = "artificers.has_painted.v1";
/// A throw of at least this power is a long one.
const LONG: u8 = 50;
/// And it is clearly longer than an earlier one from here on.
const LONGER: u8 = 20;
/// A press without dragging leaves one blob of a few cells.
const STROKE_CELLS: usize = 12;

/// What this player still has to find out about casting.
#[derive(Resource)]
pub(crate) struct ThrowLesson {
    far: bool,
    painted: bool,
    /// Whether the guide on screen is that of a throw. A beam or a drill has a fixed reach.
    pub thrown: bool,
    /// The last shortcut in hand that throws.
    slot: Option<u8>,
    /// The weakest throw so far.
    least: Option<u8>,
    /// The shortcut and length of the last stroke, until it is cast.
    stroke: Option<(u8, usize)>,
}

impl Default for ThrowLesson {
    fn default() -> Self {
        Self {
            far: device_knows(FAR_KEY),
            painted: device_knows(PAINTED_KEY),
            thrown: false,
            slot: None,
            least: None,
            stroke: None,
        }
    }
}

impl ThrowLesson {
    /// Whether the player may still take the short guide for the landing place.
    pub fn on(&self) -> bool {
        crate::first_visit::newcomer() && !self.far
    }

    /// The first long throw may be luck. One that is longer than an earlier throw, or the second long one,
    /// is not.
    fn threw(&mut self, power: u8) {
        if let Some(least) = self.least
            && power >= LONG
            && (least >= LONG || power >= least + LONGER)
        {
            self.far = true;
        }
        self.least = Some(self.least.map_or(power, |l| l.min(power)));
    }

    /// The player's own cast. `held`: the power came from holding or pulling.
    fn cast(&mut self, slot: u8, power: u8, held: bool) {
        if let Some((of, cells)) = self.stroke.take()
            && of == slot
        {
            self.painted |= cells >= STROKE_CELLS;
        } else if held && self.slot == Some(slot) {
            self.threw(power);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picture {
    Mouse,
    Key,
    Finger,
    /// With the finger or the cursor, in the colour of the material.
    Paint {
        finger: bool,
        rgb: [u8; 3],
    },
}

const W: usize = 30;
const H: usize = 20;
const FRAMES: usize = 8;
const FRAMES_PER_SEC: f32 = 5.;

const CYAN: [u8; 3] = [0x3E, 0xEA, 0xD8];
const AMBER: [u8; 3] = [0xF2, 0xD0, 0x86];
const PARCHMENT: [u8; 3] = [0xED, 0xE5, 0xD2];
const ASH: [u8; 3] = [0x4A, 0x4D, 0x5C];
const INK: [u8; 3] = [0x09, 0x0A, 0x0F];

struct Canvas(Vec<u8>);

impl Canvas {
    fn dot(&mut self, x: i32, y: i32, [r, g, b]: [u8; 3]) {
        if (0..W as i32).contains(&x) && (0..H as i32).contains(&y) {
            let at = (y as usize * W + x as usize) * 4;
            self.0[at..at + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }

    fn block(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        for dy in 0..h {
            for dx in 0..w {
                self.dot(x + dx, y + dy, c);
            }
        }
    }

    fn rows(&mut self, x: i32, y: i32, rows: &[&str], ink: [u8; 3], fill: [u8; 3]) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, cell) in row.bytes().enumerate() {
                let c = match cell {
                    b'#' => ink,
                    b'o' => fill,
                    _ => continue,
                };
                self.dot(x + dx as i32, y + dy as i32, c);
            }
        }
    }
}

#[rustfmt::skip]
const MOUSE: [&str; 13] = [
    "..#####..",
    ".#ooo#.#.",
    "#oooo#..#",
    "#oooo#..#",
    "#oooo#..#",
    "#########",
    "#.......#",
    "#.......#",
    "#.......#",
    "#.......#",
    "#.......#",
    ".#.....#.",
    "..#####..",
];
#[rustfmt::skip]
const KEYCAP: [&str; 11] = [
    ".#########.",
    "#.........#",
    "#.ooooooo.#",
    "#.ooooooo.#",
    "#.ooooooo.#",
    "#.ooooooo.#",
    "#.ooooooo.#",
    "#.........#",
    "#.........#",
    "###########",
    ".#########.",
];
#[rustfmt::skip]
const FINGERTIP: [&str; 7] = [
    "..###..",
    ".#ooo#.",
    "#ooooo#",
    "#ooooo#",
    "#ooooo#",
    ".#ooo#.",
    "..###..",
];
#[rustfmt::skip]
const CURSOR: [&str; 9] = [
    "#......",
    "##.....",
    "#o#....",
    "#oo#...",
    "#ooo#..",
    "#oooo#.",
    "#oo###.",
    "#o#....",
    "##.....",
];

/// One of [`FRAMES`] pictures: more hold or pull, more dots. The last frames rest on the whole of it.
fn draw(picture: Picture, frame: usize) -> Vec<u8> {
    let mut c = Canvas(vec![0; W * H * 4]);
    let step = frame.min(5) as i32;
    if let Picture::Paint { finger, rgb } = picture {
        let at = |i: i32| (1 + 4 * i, 14 - 2 * i);
        let dark = rgb.map(|v| (u16::from(v) * 3 / 5) as u8);
        for i in 0..=step {
            let (x, y) = at(i);
            c.block(x, y, 4, 4, dark);
            c.block(x, y, 3, 3, rgb);
        }
        let (x, y) = at(step);
        if finger {
            c.rows(x - 1, y - 3, &FINGERTIP, CYAN, PARCHMENT);
        } else {
            c.rows(x + 2, y + 1, &CURSOR, INK, PARCHMENT);
        }
        return c.0;
    }
    let from = match picture {
        Picture::Mouse => {
            c.rows(0, 1, &MOUSE, PARCHMENT, CYAN);
            11
        }
        Picture::Key => {
            c.rows(0, 2, &KEYCAP, PARCHMENT, CYAN);
            13
        }
        _ => {
            // Pulled back from where the throw starts.
            let x = 7 - step * 7 / 5;
            c.block(x + 6, 7, 13 - x - 6, 1, CYAN);
            c.rows(x, 4, &FINGERTIP, CYAN, PARCHMENT);
            14
        }
    };
    for i in 0..=step {
        let x = from + i * (W as i32 - 3 - from) / 5;
        c.block(x, 9 - i * (5 - i), 2, 2, AMBER);
    }
    for i in 0..6 {
        c.block(5 * i, 17, 4, 3, if i <= step { CYAN } else { ASH });
    }
    c.0
}

fn images(picture: Picture, images: &mut Assets<Image>) -> Vec<Handle<Image>> {
    (0..FRAMES)
        .map(|frame| {
            let mut image = Image::new(
                Extent3d {
                    width: W as u32,
                    height: H as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                draw(picture, frame),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = ImageSampler::nearest();
            images.add(image)
        })
        .collect()
}

/// What the card says and how big it is.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    picture: Picture,
    text: String,
    /// The font, and the size of one pixel of the picture.
    font: f32,
    pixel: f32,
    /// Around the picture. A phone has no room to give away above its player.
    pad: f32,
}

const PAD: f32 = 8.;
const SMALL_PAD: f32 = 4.;

impl Look {
    fn new(picture: Picture, text: String, view: Vec2) -> Self {
        Self {
            picture,
            text,
            font: (font_px(view) * 0.85).round().clamp(14., 26.),
            pixel: if view.y < 900. { 2. } else { 3. },
            pad: if view.y <= 480. { SMALL_PAD } else { PAD },
        }
    }

    fn picture_size(&self) -> Vec2 {
        Vec2::new(W as f32, H as f32) * self.pixel
    }

    fn half(&self) -> Vec2 {
        let lines = self.text.lines().count() as f32;
        let text = Vec2::new(
            half_size(&self.text, self.font).x * 2.,
            lines * self.font * 1.25,
        );
        let picture = self.picture_size();
        let inner = Vec2::new(picture.x + PAD + text.x, picture.y.max(text.y));
        ((inner + self.pad * 2.) * 0.5).ceil()
    }
}

struct Card {
    look: Look,
    root: Entity,
    face: Entity,
    frames: Vec<Handle<Image>>,
    since: f32,
    /// Everything that is drawn, and how solid it is when nobody presses.
    parts: Vec<(Entity, f32)>,
    solid: f32,
}

/// How long the card takes to go while a finger or button is down, and to come back.
const FADE_SECS: f32 = 0.15;

/// The player is aiming a throw: the card lay over the flight of a high one.
fn faded(solid: f32, pressed: bool, dt: f32) -> f32 {
    let step = dt / FADE_SECS;
    (solid + if pressed { -step } else { step }).clamp(0., 1.)
}

thread_local! {
    static PAINT_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The card names the material and its ink, so the gauge over the head waits for the first stroke.
pub(crate) fn shows_painting() -> bool {
    PAINT_SHOWN.with(std::cell::Cell::get)
}

fn spawn(
    commands: &mut Commands,
    look: Look,
    font: &Handle<Font>,
    all: &mut Assets<Image>,
) -> Card {
    let frames = images(look.picture, all);
    let layer = || RenderLayers::layer(SCREEN_LAYER);
    let half = look.half();
    let root = commands
        .spawn((Transform::default(), Visibility::Hidden, layer()))
        .id();
    let amber = Color::srgb_u8(AMBER[0], AMBER[1], AMBER[2]);
    let ink = Color::srgb_u8(INK[0], INK[1], INK[2]);
    let mut parts = Vec::new();
    for (z, color, size) in [
        (0., ink, half * 2. + 4.),
        (0.01, amber.with_alpha(0.75), half * 2. + 2.),
        (0.02, ink, half * 2.),
    ] {
        let part = commands
            .spawn((
                Sprite::from_color(color, size),
                Transform::from_xyz(0., 0., z),
                layer(),
                ChildOf(root),
            ))
            .id();
        parts.push((part, color.alpha()));
    }
    let picture = look.picture_size();
    let face = commands
        .spawn((
            Sprite {
                custom_size: Some(picture),
                ..Sprite::from_image(frames[0].clone())
            },
            Transform::from_xyz((-half.x + look.pad + picture.x * 0.5).round(), 0., 0.03),
            layer(),
            ChildOf(root),
        ))
        .id();
    parts.push((face, 1.));
    let left = -half.x + look.pad + PAD + picture.x;
    let text = commands.spawn((
        Text2d::new(look.text.clone()),
        TextLayout::justify(Justify::Left),
        TextFont::from_font_size(look.font).with_font(font.clone()),
        TextColor(amber),
        Anchor::CENTER_LEFT,
        Transform::from_xyz(left.round(), 0., 0.03),
        layer(),
        ChildOf(root),
    ));
    parts.push((text.id(), 1.));
    if let Picture::Paint { .. } = look.picture {
        // The full ink, behind the name of the material.
        let name = look.text.lines().last().map_or(0, |l| l.chars().count());
        let x = left + name as f32 * look.font * 0.575 + PAD;
        let width = half.x - PAD - x;
        if width > 4. {
            let bar = commands.spawn((
                Sprite::from_color(amber, Vec2::new(width, 4.)),
                Transform::from_xyz((x + width * 0.5).round(), (-look.font * 0.62).round(), 0.03),
                layer(),
                ChildOf(root),
            ));
            parts.push((bar.id(), 1.));
        }
    }
    Card {
        look,
        root,
        face,
        frames,
        since: 0.,
        parts,
        solid: 1.,
    }
}

#[derive(Default)]
pub(super) struct Shown {
    card: Option<Card>,
    /// The view and the place in it. The card stays there while its player walks, until something
    /// reaches it.
    stood: Option<((Vec2, f32), Vec2)>,
}

type Frames<'w, 's> = Query<
    'w,
    's,
    (&'static ComputedNode, &'static UiGlobalTransform),
    With<crate::ui_view::roster::Frame>,
>;
type Regions<'w, 's> = Query<
    'w,
    's,
    (
        &'static Region,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static InheritedVisibility,
    ),
>;

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    mut commands: Commands,
    mut lesson: ResMut<ThrowLesson>,
    mut shown: Local<Shown>,
    (known, time, clock): (Res<CastHint>, Res<Time<Real>>, Res<SimClock>),
    (cfg, data): (Res<crate::config::Config>, Res<crate::scene::GameData>),
    actors: Res<Actors>,
    rig: Res<CameraRig>,
    pointer: Res<Pointer>,
    (input, gate): (Res<LocalInput>, Res<InputGate>),
    paint: Option<Res<crate::paint::PaintState>>,
    fonts: Res<crate::fonts::Fonts>,
    mut all: ResMut<Assets<Image>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    (frames, regions): (Frames, Regions),
    (mut sprites, mut colors): (Query<&mut Sprite>, Query<&mut TextColor>),
    // Reads `crate::play`'s thread-local match.
    _main: bevy::ecs::system::NonSendMarker,
) {
    // Returning players pay nothing for any of this.
    if !crate::first_visit::newcomer() || (lesson.far && lesson.painted) {
        PAINT_SHOWN.with(|p| p.set(false));
        if let Some(card) = shown.card.take() {
            commands.entity(card.root).despawn();
        }
        return;
    }
    let hand = hand(&pointer);
    learn(
        &mut lesson,
        hand.as_ref(),
        &input,
        paint.as_deref(),
        &actors,
        &clock,
    );
    let wanted = (|| {
        if gate.feedback_captured
            || said().is_some()
            || crate::ui_view::core::with(|c| !c.shell.model.modals().is_empty())
        {
            return None;
        }
        let finger = hand == Some(Hand::Finger);
        if let Some(p) = paint.as_ref().filter(|p| p.paint_mode) {
            let spec = p.spec.filter(|_| !p.drawing && !lesson.painted)?;
            let name = data.tables.mat(spec.mat)?.name.as_str();
            let rgb = crate::elements::material_colors(name).tip;
            let text = format!("Drag to paint\n{}", ui::keywords::material_display(name));
            return Some((Picture::Paint { finger, rgb }, text));
        }
        // First how to cast at all.
        if !known.known || !lesson.thrown || lesson.far {
            return None;
        }
        let picture = match hand? {
            Hand::Finger => Picture::Finger,
            Hand::Hold(None) => Picture::Mouse,
            Hand::Hold(Some(_)) => Picture::Key,
            // The cursor already says how far.
            Hand::Click(_) => return None,
        };
        let verb = if finger {
            "Pull back farther"
        } else {
            "Hold longer"
        };
        Some((picture, format!("{verb}\nto throw farther")))
    })();
    let me = own_index(&actors);
    PAINT_SHOWN.with(|p| p.set(matches!(wanted, Some((Picture::Paint { .. }, _)) if me.is_some())));
    let Some(((picture, text), me)) = wanted.zip(me) else {
        if let Some(card) = &shown.card {
            commands.entity(card.root).insert(Visibility::Hidden);
        }
        return;
    };
    let look = Look::new(picture, text, rig.view);
    let half = look.half();
    if shown.card.as_ref().is_none_or(|c| c.look != look) {
        if let Some(old) = shown.card.take() {
            commands.entity(old.root).despawn();
        }
        shown.card = Some(spawn(&mut commands, look, &fonts.body, &mut all));
        shown.stood = None;
    }
    let aim = crate::juice::aim_runs();
    let scale = window.single().map_or(1., Window::scale_factor);
    let mut hud = hud_panels(false);
    hud.extend(crate::ui_view::roster::frames(frames.iter(), scale));
    // The stick and the row with the power and the spell's line are no controls with an id.
    let beside = regions
        .iter()
        .filter(|(r, _, _, seen)| matches!(r.0, "joystick" | "bars") && seen.get())
        .map(|(_, node, xf, _)| (node, xf));
    hud.extend(crate::ui_view::roster::frames(beside, scale));
    let at = stand(
        shown.stood,
        me,
        &actors,
        &rig,
        half,
        &hud,
        &aim,
        input.charge().is_some(),
    );
    shown.stood = Some(((rig.center, rig.ppc), at));
    let Some(card) = &mut shown.card else { return };
    card.since += time.delta_secs();
    let frame = if cfg.fx.reduced_flash {
        FRAMES - 1
    } else {
        (card.since * FRAMES_PER_SEC) as usize % FRAMES
    };
    if let Ok(mut face) = sprites.get_mut(card.face)
        && face.image != card.frames[frame]
    {
        face.image = card.frames[frame].clone();
    }
    let pressed = input.charge().is_some() || pointer.slingshot.is_some();
    let solid = faded(card.solid, pressed, time.delta_secs());
    if solid != card.solid {
        card.solid = solid;
        for &(part, alpha) in &card.parts {
            if let Ok(mut sprite) = sprites.get_mut(part) {
                sprite.color.set_alpha(alpha * solid);
            } else if let Ok(mut color) = colors.get_mut(part) {
                color.0.set_alpha(alpha * solid);
            }
        }
    }
    commands.entity(card.root).insert((
        Transform::from_translation(at.round().extend(Z)),
        Visibility::Inherited,
    ));
    let middle = Vec2::new(rig.view.x / 2. + at.x, rig.view.y / 2. - at.y);
    let area = Rect::from_center_half_size(middle, half);
    SAID.with(|s| s.replace(Some((card.look.text.clone(), area))));
}

/// What the card keeps clear around itself when it looks for a place, in pixels.
const STEPS: f32 = 12.;

/// Touching is not covering.
fn on_somebody(at: Vec2, actors: &Actors, rig: &CameraRig, half: Vec2) -> bool {
    bodies(actors, rig, half).any(|r| at.cmpgt(r.min).all() && at.cmplt(r.max).all())
}

/// Where it stood before, as long as nothing has come there.
#[allow(clippy::too_many_arguments)]
fn stand(
    stood: Option<((Vec2, f32), Vec2)>,
    me: usize,
    actors: &Actors,
    rig: &CameraRig,
    half: Vec2,
    hud: &[Rect],
    aim: &[Rect],
    pulling: bool,
) -> Vec2 {
    let free =
        |at: Vec2| still_free(at, half, rig, aim, hud) && !on_somebody(at, actors, rig, half);
    match stood {
        Some((of, at)) if of == (rig.center, rig.ppc) && free(at) => at,
        _ => {
            // With room to walk in, if there is any: right beside the player it would hop with each step.
            let roomy = place(me, actors, rig, half + STEPS, hud, aim, pulling);
            if free(roomy) {
                roomy
            } else {
                place(me, actors, rig, half, hud, aim, pulling)
            }
        }
    }
}

fn learn(
    lesson: &mut ThrowLesson,
    hand: Option<&Hand>,
    input: &LocalInput,
    paint: Option<&crate::paint::PaintState>,
    actors: &Actors,
    clock: &SimClock,
) {
    if lesson.thrown {
        lesson.slot = input.armed_slot();
    }
    if let Some(p) = paint.filter(|p| p.drawing)
        && let Some(plan) = &p.planned
    {
        lesson.stroke = Some((p.slot, plan.pixels.len()));
    }
    let before = (lesson.far, lesson.painted);
    for e in &clock.frame_events {
        if let sim::SimEvent::Cast {
            artificer,
            slot,
            power,
            ..
        } = *e
            && actors.local_seat.is_some()
            && (actors.artificers.iter()).any(|w| w.id == artificer && w.seat == actors.local_seat)
        {
            lesson.cast(slot, power, !matches!(hand, None | Some(Hand::Click(_))));
        }
    }
    if lesson.far && !before.0 {
        device_learns(FAR_KEY);
    }
    if lesson.painted && !before.1 {
        device_learns(PAINTED_KEY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson() -> ThrowLesson {
        ThrowLesson {
            slot: Some(0),
            ..default()
        }
    }

    #[test]
    fn a_throw_that_is_clearly_farther_on_purpose_ends_the_lesson() {
        for (powers, learned) in [
            (&[100][..], false),
            (&[4, 9, 20, 30], false),
            (&[20, 45], false),
            (&[20, 100], true),
            (&[35, 55], true),
            (&[40, 50], false),
            // Long from the start, and again.
            (&[90, 60], true),
            (&[90, 10], false),
        ] {
            let mut l = lesson();
            assert!(l.on());
            for &p in powers {
                l.cast(0, p, true);
            }
            assert_eq!(l.far, learned, "{powers:?}");
            assert_eq!(l.on(), !learned);
        }
        // Neither a drill nor a click whose distance is the power.
        let mut l = lesson();
        for (slot, held) in [(1, true), (1, true), (0, false), (0, false)] {
            l.cast(slot, 100, held);
        }
        assert!(l.on());
    }

    #[test]
    fn a_stroke_ends_the_painting_hint_and_a_blob_does_not() {
        let mut l = lesson();
        l.stroke = Some((1, 3));
        l.cast(1, 20, true);
        assert!(!l.painted && l.stroke.is_none());
        l.stroke = Some((1, 60));
        l.cast(2, 100, true);
        assert!(!l.painted, "another spell");
        l.stroke = Some((1, 60));
        l.cast(1, 100, true);
        assert!(l.painted && l.on(), "throwing is another matter");
    }

    #[test]
    fn after_five_matches_there_is_nothing_left_to_learn() {
        device_learns(CAST_KEY);
        for _ in 0..5 {
            crate::first_visit::count_match();
        }
        assert!(!ThrowLesson::default().on());
    }

    #[test]
    fn the_card_is_gone_while_a_finger_or_button_is_down() {
        let mut solid = 1.;
        for _ in 0..12 {
            solid = faded(solid, true, 1. / 60.);
        }
        assert_eq!(solid, 0.);
        for _ in 0..12 {
            solid = faded(solid, false, 1. / 60.);
        }
        assert_eq!(solid, 1.);
    }

    #[test]
    fn the_pictures_grow_and_rest_and_keep_their_rows_whole() {
        for rows in [&MOUSE[..], &KEYCAP, &FINGERTIP, &CURSOR] {
            assert!(rows.iter().all(|r| r.len() == rows[0].len()));
        }
        let rgb = [120; 3];
        for picture in [
            Picture::Mouse,
            Picture::Key,
            Picture::Finger,
            Picture::Paint { finger: true, rgb },
            Picture::Paint { finger: false, rgb },
        ] {
            let frames: Vec<_> = (0..FRAMES).map(|f| draw(picture, f)).collect();
            assert!((0..5).all(|i| frames[i] != frames[i + 1]), "{picture:?}");
            assert_eq!(frames[5], frames[FRAMES - 1]);
        }
    }

    #[test]
    fn the_cards_fit_beside_the_display_of_the_smallest_phone() {
        for text in [
            "Hold longer\nto throw farther",
            "Pull back farther\nto throw farther",
            "Drag to paint\nObsidian",
        ] {
            let look = Look::new(Picture::Finger, text.into(), Vec2::new(568., 320.));
            let size = look.half() * 2.;
            assert!(size.x <= 232. && size.y <= 48., "{text:?}: {size}");
        }
    }

    /// 568x320 with a cutout: the card lay under the stick and the spell's line, and jumped with every step.
    #[test]
    fn on_the_smallest_phone_the_card_finds_room_and_stays_there() {
        let view = Vec2::new(568., 320.);
        let mut actors = Actors::default();
        actors.size = (480, 270);
        actors.artificers = crate::game::stand_ins(&[(44, 159), (452, 159)]);
        let rig = CameraRig::for_test(Vec2::ZERO, 1.1, view);
        // Scores, banner, buttons, stick, the spell's line, the row of spells and both actions.
        let hud = [
            (53., 9., 199., 93.),
            (222., 8., 353., 40.),
            (384., 9., 520., 52.),
            (62., 190., 158., 288.),
            (168., 198., 428., 232.),
            (165., 235., 445., 290.),
            (446., 190., 518., 290.),
        ]
        .map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1, y1));
        let look = Look::new(
            Picture::Finger,
            "Pull back farther\nto throw farther".into(),
            view,
        );
        let half = look.half();
        let mut stood = None;
        let mut places = Vec::new();
        for step in 0..12 {
            actors.artificers[0].pos.x = 44 + step;
            let at = stand(stood, 0, &actors, &rig, half, &hud, &[], false);
            let card = Rect::from_center_half_size(at, half);
            for r in on_screen(&hud, view, Vec2::ZERO) {
                assert!(card.intersect(r).is_empty(), "{card:?} on {r:?}");
            }
            assert!(!on_somebody(at, &actors, &rig, half), "{card:?}");
            assert!((at.abs() + half).cmple(view * 0.5).all(), "{card:?}");
            stood = Some(((rig.center, rig.ppc), at));
            places.push(at);
        }
        places.dedup();
        assert!(places.len() <= 3, "jumps with the steps: {places:?}");
    }
}
