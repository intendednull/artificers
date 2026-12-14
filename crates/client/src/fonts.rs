//! The two OFL fonts (`content/fonts/`), embedded once and shared by the UI view (D2) and the
//! world juice (C3) as one [`Fonts`] resource.

use bevy::prelude::*;

/// Jacquard 12, a pixel blackletter: headers, banners (Title Case only, never all caps).
const HEAD_TTF: &[u8] = include_bytes!("../../../content/fonts/Jacquard12-Regular.ttf");
/// Pixelify Sans: body text, numbers.
const BODY_TTF: &[u8] = include_bytes!("../../../content/fonts/PixelifySans-Variable.ttf");

#[derive(Resource, Clone, Debug)]
pub struct Fonts {
    pub head: Handle<Font>,
    pub body: Handle<Font>,
}

impl Fonts {
    pub fn add(fonts: &mut Assets<Font>) -> Fonts {
        Fonts {
            head: fonts.add(Font::from_bytes(HEAD_TTF.to_vec())),
            body: fonts.add(Font::from_bytes(BODY_TTF.to_vec())),
        }
    }
}

impl FromWorld for Fonts {
    fn from_world(world: &mut World) -> Fonts {
        Fonts::add(&mut world.resource_mut::<Assets<Font>>())
    }
}

/// Printable ASCII plus the UI's few non-ASCII marks: what a first visit to a text-heavy screen
/// (Spellcraft's 38 rune cards) would otherwise rasterize all at once.
const WARM_GLYPHS: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~·—–…×▼";
/// Seconds after the UI theme loads before warming (the Title is up by then). Wall time, not
/// frames: a slow phone at 15 fps must still finish before the player's first click.
const WARM_AFTER_S: f32 = 0.5;

/// Warms the UI glyph atlases while the Title sits idle (P1-4).
///
/// Glyphs are rasterized and uploaded to a font atlas the first time a (font, size) pair shows
/// them. Opening Spellcraft cold did that for ~90 glyphs at several sizes in one frame: three
/// 512×512 atlas uploads and ~40-55 ms of a 93 ms transition frame. This lays out each common
/// UI text style once, one style per frame, as invisible off-screen text, so the atlases are
/// already filled when the player clicks. Same fonts and sizes as [`Theme`]'s helpers, so the
/// atlas keys match; nothing is drawn (transparent, far off-screen).
///
/// [`Theme`]: crate::ui_view::theme::Theme
pub fn prewarm_glyph_atlases(
    mut commands: Commands,
    theme: Option<Res<crate::ui_view::theme::Theme>>,
    time: Res<Time<Real>>,
    mut since: Local<f32>,
    mut step: Local<usize>,
    mut last: Local<Option<Entity>>,
) {
    let Some(theme) = theme else {
        return;
    };
    if *since < WARM_AFTER_S {
        *since += time.delta_secs();
        return;
    }
    if let Some(e) = last.take() {
        commands.entity(e).despawn();
    }
    let styles = [
        theme.body_font(1.0),
        theme.body_font(0.75),
        theme.body_font_px(10.0),
        theme.body_font_px(11.0),
        theme.body_font_px(13.0),
        theme.body_font_px(14.0),
        theme.body_font_px(11.5),
        theme.body_font_px(12.5),
        theme.body_font_px(20.0),
        theme.mono_font(13.0),
        theme.mono_font(12.0),
        theme.mono_font(10.5),
        theme.header_font(24.0),
        theme.header_font(36.0),
        theme.header_font(48.0),
    ];
    let Some(font) = styles.into_iter().nth(*step) else {
        return;
    };
    *step += 1;
    *last = Some(
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(-10_000.0),
                    top: Val::Px(-10_000.0),
                    ..default()
                },
                Text::new(WARM_GLYPHS),
                font,
                TextColor(Color::NONE),
                GlobalZIndex(i32::MIN),
            ))
            .id(),
    );
}
