//! The occult-noir theme (UA Part I §1.2 A, tech §11.1): `theme.ron` colour tokens and frames
//! resolved to Bevy colours, the embedded OFL fonts, and type sizes.

use bevy::prelude::*;
use bevy::text::{FontSmoothing, FontSource};

/// Header font: Jacquard 12, a pixel blackletter (OFL, `content/fonts/`).
const HEADER_TTF: &[u8] = include_bytes!("../../../../content/fonts/Jacquard12-Regular.ttf");
/// Body font: Pixelify Sans (OFL).
const BODY_TTF: &[u8] = include_bytes!("../../../../content/fonts/PixelifySans-Variable.ttf");

/// Header sizes (px) at which Jacquard 12 is pixel-crisp.
pub const HEADER_SIZES: [f32; 3] = [24.0, 36.0, 48.0];
/// Secondary captions: the smallest text the view draws.
pub const CAPTION_PX: f32 = 12.0;

/// Colour tokens by role, resolved from `theme.ron`.
#[derive(Resource, Clone, Debug)]
pub struct Theme {
    pub void: Color,
    pub slate_bg: Color,
    pub slate_panel: Color,
    pub ink_border: Color,
    pub brass: Color,
    pub brass_bright: Color,
    pub parchment: Color,
    pub ash: Color,
    pub crimson: Color,
    pub cyan: Color,
    pub acid: Color,
    pub amber: Color,
    pub header: Handle<Font>,
    pub body: Handle<Font>,
    /// Base body size in logical px (`theme.ron` `fonts.size` × 2: the file's size is the pixel
    /// grid, the view draws at 2× so it reads at 1280×720).
    pub body_px: f32,
    /// Material id → swatch colour (mid tone of the `materials.ron` ramp), by name.
    pub materials: Vec<(String, Color)>,
}

/// Parses `#RRGGBB`.
pub fn hex(s: &str) -> Option<Color> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    let [_, r, g, b] = v.to_be_bytes();
    Some(Color::srgb_u8(r, g, b))
}

impl Theme {
    pub fn load(fonts: &mut Assets<Font>) -> Theme {
        let files = content::builtin::files();
        let set = content::load(&files).ok();
        let pres = set
            .as_ref()
            .and_then(|s| content::load_presentation(&files, s).ok());
        let t = pres.as_ref().map(|p| &p.theme);
        let tok = |name: &str, fallback: &str| {
            t.and_then(|t| t.color(name))
                .and_then(hex)
                .or_else(|| hex(fallback))
                .unwrap_or(Color::WHITE)
        };
        let materials = set
            .as_ref()
            .map(|s| {
                s.materials
                    .iter()
                    .map(|m| {
                        let mid = m
                            .render
                            .palette
                            .get(1)
                            .or_else(|| m.render.palette.first())
                            .and_then(|c| hex(c))
                            .unwrap_or(Color::NONE);
                        (m.name.clone(), mid)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let size = t.map_or(8, |t| t.fonts.size);
        Theme {
            void: tok("noir.void", "#090A0F"),
            slate_bg: tok("noir.slate_bg", "#12151E"),
            slate_panel: tok("noir.slate_panel", "#1A1E2B"),
            ink_border: tok("noir.ink_border", "#2B3042"),
            brass: tok("noir.brass", "#B89352"),
            brass_bright: tok("noir.brass_bright", "#E4C07A"),
            parchment: tok("noir.parchment", "#E6DEC8"),
            ash: tok("noir.ash_text", "#8F95A8"),
            crimson: tok("noir.crimson_wax", "#C93636"),
            cyan: tok("noir.sigil_cyan", "#46E0D8"),
            acid: tok("noir.acid_ok", "#84E84B"),
            amber: tok("noir.amber_warn", "#F0A53A"),
            header: fonts.add(Font::from_bytes(HEADER_TTF.to_vec())),
            body: fonts.add(Font::from_bytes(BODY_TTF.to_vec())),
            body_px: f32::from(size) * 2.0,
            materials,
        }
    }

    pub fn material(&self, name: &str) -> Color {
        self.materials
            .iter()
            .find(|(n, _)| n == name)
            .map_or(self.ash, |(_, c)| *c)
    }

    /// Pixelify Sans for everything else: `scale` 1.0 is body (buttons, readouts, inputs:
    /// 16 px), anything smaller is a caption at the 12 px floor (Neon's guardrail).
    pub fn body_font(&self, scale: f32) -> TextFont {
        let px = if scale < 1.0 {
            CAPTION_PX
        } else {
            self.body_px
        };
        TextFont {
            font: FontSource::Handle(self.body.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::None,
            ..default()
        }
    }

    /// Jacquard 12 for display headers, screen/modal titles and big callouts only, snapped to
    /// the crisp sizes Neon approved (24/36/48 px). Never small labels or paragraphs.
    pub fn header_font(&self, px: f32) -> TextFont {
        let px = HEADER_SIZES
            .iter()
            .copied()
            .min_by(|a, b| (a - px).abs().total_cmp(&(b - px).abs()))
            .unwrap_or(36.0);
        TextFont {
            font: FontSource::Handle(self.header.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::None,
            ..default()
        }
    }

    /// The curated 24-colour wardrobe palette (UA §3.7 `palette.wardrobe.color.<idx>`).
    /// TUNE(neon): provisional, built from the chrome tokens and material ramps until the
    /// palette is data (backlog: move into `theme.ron` / the skin format).
    pub fn wardrobe_palette(&self) -> [Color; 24] {
        const HEX: [&str; 24] = [
            "#090A0F", "#1A1E2B", "#2B3042", "#52586E", "#8F95A8", "#E6DEC8", "#F2F7FC", "#B89352",
            "#E4C07A", "#7A5C32", "#472D1C", "#634028", "#C93636", "#7A1F5C", "#C93898", "#F06418",
            "#FFD059", "#84E84B", "#3B6B2E", "#46E0D8", "#285D8A", "#1A3B5C", "#BA8CE0", "#38284D",
        ];
        HEX.map(|h| hex(h).unwrap_or(Color::WHITE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses() {
        assert_eq!(hex("#FF0000"), Some(Color::srgb_u8(255, 0, 0)));
        assert_eq!(hex("FF0000"), None);
        assert_eq!(hex("#FFF"), None);
    }

    #[test]
    fn theme_reads_shipped_tokens() {
        let mut fonts = Assets::<Font>::default();
        let t = Theme::load(&mut fonts);
        assert_eq!(t.brass, Color::srgb_u8(0xB8, 0x93, 0x52));
        assert!(t.materials.iter().any(|(n, _)| n == "Stone"));
        assert_eq!(t.body_px, 16.0);
        assert_eq!(t.header_font(96.0).font_size, 48.0.into());
        assert_eq!(t.header_font(33.0).font_size, 36.0.into());
        assert_eq!(t.body_font(0.75).font_size, 12.0.into());
        assert_eq!(t.body_font(1.25).font_size, 16.0.into());
    }
}
