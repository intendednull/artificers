//! Material LUT and world-pass constants, compiled from content (tech §11.1).
//!
//! The LUT is an `Rgba8Unorm` texture, one column per material id ([`LUT_W`]) and these rows:
//!
//! | Row | R | G | B | A |
//! | :-: | :--- | :--- | :--- | :--- |
//! | 0–3 | tone 0–3 (sRGB bytes, dark → highlight; short ramps repeat their last tone) | | | |
//! | 4 | alpha | flags ([`flag`]) | emissive % | anim code ([`anim`]) |
//! | 5 | pattern code ([`pattern`]) | rim kind (0 cool, 1 warm) | top style ([`top`]) | tone count |
//! | 6 | glow colour (sRGB bytes) | | | edge style ([`edge`]) |
//! | 7 | wet-sheen tint this material lends the solids it touches (sRGB bytes) | | | 255 = tinted |
//!
//! Names come from the `materials.ron` `render:` blocks (`anim`, `pattern`) and `render.ron`.

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, ShaderType, TextureDimension, TextureFormat, TextureUsages,
};
use content::present::RenderConsts;
use content::schema::{ContentSet, Name};
use sim::Phase;

pub const LUT_W: u32 = 64;
pub const LUT_H: u32 = 8;

/// Row 4 G bits.
pub mod flag {
    /// Solid or powder: takes rims, shadows and occlusion.
    pub const SHADED: u8 = 1;
    /// Wets the solids it touches (`render.ron` `wet_sheen_with`).
    pub const WETTING: u8 = 2;
    pub const LIQUID: u8 = 4;
    pub const GAS: u8 = 8;
}

/// Row 4 A codes, from `render.anim`.
pub mod anim {
    pub const NONE: u8 = 0;
    pub const FLICKER: u8 = 1;
    pub const LIQUID: u8 = 2;
    pub const WISP: u8 = 3;
    pub const GLINT: u8 = 4;
}

/// Row 5 R codes, from `render.pattern`.
pub mod pattern {
    pub const GRAIN: u8 = 0;
    pub const COARSE: u8 = 1;
    pub const PLANKS: u8 = 2;
    pub const PANELS: u8 = 3;
    pub const RIPPLE: u8 = 4;
    pub const CLUMPS: u8 = 5;
}

/// Row 6 A codes, from `render.edge` (Neon C3 P2).
pub mod edge {
    /// No style: the plain UA §1.3 rim.
    pub const NONE: u8 = 0;
    /// Crisp full rim (Stone, Wood, Metal, Ice, Crystal).
    pub const HARD: u8 = 1;
    /// Soft broken rim (Dirt, Sand, Snow).
    pub const SOFT: u8 = 2;
    /// Sparse 1 px rune flecks (Bedrock).
    pub const RUNES: u8 = 3;
}

fn edge_code(name: Option<&Name>) -> u8 {
    match name.map(|n| n.0.as_str()) {
        Some("Hard") => edge::HARD,
        Some("Soft") => edge::SOFT,
        Some("Runes") => edge::RUNES,
        _ => edge::NONE,
    }
}

/// Row 5 B codes: what a liquid's exposed top row does, from `render.anim`.
pub mod top {
    pub const NONE: u8 = 0;
    /// 1 px highlight-tone meniscus (Water).
    pub const MENISCUS: u8 = 1;
    /// Dark crust over a hot core (Lava).
    pub const CRUST: u8 = 2;
    /// Bright bubbles rising through the body (Acid, HexOoze).
    pub const BUBBLES: u8 = 3;
    /// 1 px iridescent petrol sheen: highlight tone shimmering to teal (Oil, Neon C2 note).
    pub const SHEEN: u8 = 4;
}

pub(crate) fn top_code(name: Option<&Name>) -> u8 {
    match name.map(|n| n.0.as_str()) {
        Some("Meniscus") => top::MENISCUS,
        Some("Sheen") => top::SHEEN,
        Some("Crust") => top::CRUST,
        Some("Bubble") => top::BUBBLES,
        _ => top::NONE,
    }
}

fn anim_code(name: Option<&Name>) -> u8 {
    match name.map(|n| n.0.as_str()) {
        Some("Flicker" | "Arc") => anim::FLICKER,
        Some("Meniscus" | "Sheen" | "Bubble" | "Crust" | "Marble" | "Static") => anim::LIQUID,
        Some("Wisp" | "Shimmer" | "Haze") => anim::WISP,
        Some("Glint" | "Facets") => anim::GLINT,
        _ => anim::NONE,
    }
}

fn pattern_code(name: Option<&Name>) -> u8 {
    match name.map(|n| n.0.as_str()) {
        Some("Coarse") => pattern::COARSE,
        Some("Planks") => pattern::PLANKS,
        Some("Panels") => pattern::PANELS,
        Some("Ripple") => pattern::RIPPLE,
        Some("Clumps") => pattern::CLUMPS,
        _ => pattern::GRAIN,
    }
}

/// `#RRGGBB` → bytes. Content validated the format, so a bad value only yields black.
pub fn hex(c: &str) -> [u8; 3] {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// `#RRGGBB` → Bevy colour.
pub fn hex_color(c: &str) -> Color {
    let [r, g, b] = hex(c);
    Color::srgb_u8(r, g, b)
}

/// `#RRGGBB` → linear RGB in a `Vec4` (alpha 1), for uniforms.
pub fn hex_linear(c: &str) -> Vec4 {
    let l = hex_color(c).to_linear();
    Vec4::new(l.red, l.green, l.blue, 1.0)
}

fn pct(p: u8) -> u8 {
    (u16::from(p.min(100)) * 255 / 100) as u8
}

pub fn lut_image(set: &ContentSet, render: &RenderConsts) -> Image {
    let mut data = vec![0u8; (LUT_W * LUT_H * 4) as usize];
    let mut put = |x: usize, y: usize, px: [u8; 4]| {
        let i = (y * LUT_W as usize + x) * 4;
        data[i..i + 4].copy_from_slice(&px);
    };
    let named = |list: &[Name], n: &str| list.iter().any(|m| m.0 == n);
    for m in &set.materials {
        let id = usize::from(m.id);
        if id >= LUT_W as usize {
            continue;
        }
        let r = &m.render;
        let tones: Vec<[u8; 3]> = r.palette.iter().map(|c| hex(c)).collect();
        for row in 0..4 {
            let t = tones.get(row).or(tones.last()).copied().unwrap_or([0; 3]);
            put(id, row, [t[0], t[1], t[2], 255]);
        }
        let mut flags = 0;
        if matches!(m.phase, Phase::Solid | Phase::Powder) && m.id != 0 {
            flags |= flag::SHADED;
        }
        if named(&render.wet_sheen_with, &m.name) {
            flags |= flag::WETTING;
        }
        if m.phase == Phase::Liquid {
            flags |= flag::LIQUID;
        }
        if m.phase == Phase::Gas {
            flags |= flag::GAS;
        }
        put(
            id,
            4,
            [
                pct(r.alpha),
                flags,
                pct(r.emissive),
                anim_code(r.anim.as_ref()),
            ],
        );
        let warm = render
            .warm_rim
            .as_ref()
            .is_some_and(|w| named(&w.with, &m.name));
        put(
            id,
            5,
            [
                pattern_code(r.pattern.as_ref()),
                u8::from(warm),
                top_code(r.anim.as_ref()),
                tones.len().min(4) as u8,
            ],
        );
        let g = r.glow.as_deref().map_or([0; 3], hex);
        put(id, 6, [g[0], g[1], g[2], edge_code(r.edge.as_ref())]);
        if let Some((_, c)) = render.wet_sheen_tints.iter().find(|(n, _)| n.0 == m.name) {
            let t = hex(c);
            put(id, 7, [t[0], t[1], t[2], 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: LUT_W,
            height: LUT_H,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        // Linear storage so the parameter rows read back exactly; the shader decodes tones.
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// World-pass uniforms (UA §1.3 via `render.ron`). Percentages are fractions here.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct WorldParams {
    /// x top rim (cool), y under-shadow row 1, z under-shadow row 2, w wet sheen.
    pub edges: Vec4,
    /// x warm rim, y warm tint mix, z feature bits ([`WorldParams::SHADING`] …), w is the sand id in the Lab and zero elsewhere.
    pub misc: Vec4,
    /// Occlusion step depths in px (ascending; unused steps 255) and their darkening.
    pub occl_depth: Vec4,
    pub occl_pct: Vec4,
    /// Linear colours.
    pub warm_tint: Vec4,
    pub zenith: Vec4,
    pub mid: Vec4,
    pub horizon: Vec4,
    /// The 1 px arena border (theme `noir.ink_border`).
    pub border: Vec4,
    /// Linear stone, dirt, surface and metal. Zero alpha selects the stock LUT.
    pub pigments: [Vec4; 4],
}

impl WorldParams {
    pub const SHADING: u32 = 1;
    pub const BACKDROP: u32 = 2;
    pub const REDUCED_FLASH: u32 = 4;
    pub const FULL_TIDE: u32 = 8;
    /// The world stands while somebody aims, and something burns: the shader moves the flames.
    pub const WAITING_FIRE: u32 = 16;

    pub fn new(render: &RenderConsts, border: &str, features: u32) -> WorldParams {
        let f = |p: u8| f32::from(p) / 100.0;
        let mut steps = render.occlusion_steps.clone();
        if steps.is_empty() && render.inner_occlusion_pct > 0 {
            steps.push((render.inner_occlusion_depth, render.inner_occlusion_pct));
        }
        steps.sort_unstable();
        let (mut depth, mut amount) = ([255.0; 4], [0.0; 4]);
        for (i, (d, p)) in steps.iter().take(4).enumerate() {
            depth[i] = f32::from(*d);
            amount[i] = f(*p);
        }
        let warm = render.warm_rim.as_ref();
        let bd = render.backdrop.as_ref();
        WorldParams {
            edges: Vec4::new(
                f(render.top_rim_pct),
                f(render.under_shadow_pct),
                f(render.under_shadow_2_pct),
                f(render.wet_sheen_pct),
            ),
            misc: Vec4::new(
                warm.map_or(0.0, |w| f(w.pct)),
                warm.map_or(0.0, |w| f(w.tint_pct)),
                features as f32,
                0.0,
            ),
            occl_depth: Vec4::from_array(depth),
            occl_pct: Vec4::from_array(amount),
            warm_tint: hex_linear(warm.map_or("#E4C07A", |w| w.tint.as_str())),
            zenith: hex_linear(bd.map_or("#0A0C12", |b| b.zenith.as_str())),
            mid: hex_linear(bd.map_or("#141824", |b| b.mid.as_str())),
            horizon: hex_linear(bd.map_or("#1B2030", |b| b.horizon.as_str())),
            border: hex_linear(border),
            pigments: Default::default(),
        }
    }
}

/// High-contrast Okabe-Ito / Tol color-blind-safe seat palettes for `mode`:
/// `0` = Default (shipped `render.ron` `player_colors`),
/// `1` = Deuteranopia (red-green safe: sky blue, amber-gold, magenta, cobalt, bright yellow, white),
/// `2` = Protanopia (red-deficit safe: cobalt, yellow, sky cyan, orange-gold, lavender, white),
/// `3` = Tritanopia (blue-yellow safe: vermilion, bluish-green, magenta, ice cyan, coral, white).
pub fn colorblind_player_hexes(base: &[String], mode: u8) -> Vec<String> {
    let slice: &[&str] = match mode {
        1 => &[
            "#56B4E9", "#E69F00", "#CC79A7", "#0072B2", "#F0E442", "#F8FAFC",
        ],
        2 => &[
            "#0072B2", "#F0E442", "#56B4E9", "#E69F00", "#CC79A7", "#F8FAFC",
        ],
        3 => &[
            "#D55E00", "#009E73", "#CC79A7", "#56B4E9", "#E85D75", "#F8FAFC",
        ],
        _ => return base.to_vec(),
    };
    slice.iter().map(|s| (*s).to_owned()).collect()
}

/// Resolves `colorblind_player_hexes` into Bevy sRGB `Color`s.
pub fn colorblind_player_colors(base: &[String], mode: u8) -> Vec<Color> {
    colorblind_player_hexes(base, mode)
        .iter()
        .map(|h| hex_color(h))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::GameData;

    fn texel(img: &Image, x: usize, y: usize) -> [u8; 4] {
        let d = img.data.as_ref().unwrap();
        let i = (y * LUT_W as usize + x) * 4;
        [d[i], d[i + 1], d[i + 2], d[i + 3]]
    }

    #[test]
    fn lut_from_shipped_content() {
        let data = GameData::load().unwrap();
        let lut = lut_image(&data.set, &data.present.render);
        let id = |n: &str| usize::from(data.mat(n).0);
        // Stone: ramp from materials.ron, shaded, Coarse pattern, cool rim.
        assert_eq!(texel(&lut, id("Stone"), 0), [0x2B, 0x2E, 0x3B, 255]);
        assert_eq!(texel(&lut, id("Stone"), 4)[1] & flag::SHADED, flag::SHADED);
        assert_eq!(texel(&lut, id("Stone"), 5)[0], pattern::COARSE);
        assert_eq!(texel(&lut, id("Stone"), 5)[1], 0);
        // Wood takes the warm rim; Dirt too.
        assert_eq!(texel(&lut, id("Wood"), 5)[1], 1);
        assert_eq!(texel(&lut, id("Dirt"), 5)[1], 1);
        // Water: liquid, wetting, 78 % alpha, meniscus top, not shaded.
        let w = texel(&lut, id("Water"), 4);
        assert_eq!(
            w[1] & (flag::LIQUID | flag::WETTING | flag::SHADED),
            flag::LIQUID | flag::WETTING
        );
        assert_eq!(w[0], (78u16 * 255 / 100) as u8);
        assert_eq!(texel(&lut, id("Water"), 5)[2], top::MENISCUS);
        // Oil lends a violet tint; Water none.
        assert_eq!(texel(&lut, id("Oil"), 7), [0x38, 0x28, 0x4D, 255]);
        assert_eq!(texel(&lut, id("Water"), 7)[3], 0);
        // Edge styles (Neon C3 P2): Bedrock runes, Stone hard, Sand soft, Air none.
        assert_eq!(texel(&lut, id("Bedrock"), 6)[3], edge::RUNES);
        assert_eq!(texel(&lut, id("Stone"), 6)[3], edge::HARD);
        assert_eq!(texel(&lut, id("Sand"), 6)[3], edge::SOFT);
        assert_eq!(texel(&lut, 0, 6)[3], edge::NONE);
        // Air is never shaded and fully transparent.
        let air = texel(&lut, 0, 4);
        assert_eq!((air[0], air[1] & flag::SHADED), (0, 0));
    }

    #[test]
    fn params_from_render_ron() {
        let data = GameData::load().unwrap();
        let p = WorldParams::new(&data.present.render, "#2B3042", WorldParams::SHADING);
        assert_eq!(p.occl_depth, Vec4::new(2.0, 5.0, 10.0, 255.0));
        assert!((p.occl_pct.z - 0.35).abs() < 1e-6);
        assert!((p.edges.y - 0.28).abs() < 1e-6);
        assert_eq!(p.misc.z, 1.0);
        // Backdrop colours stay inside the luminance ceiling (≤ 20 %).
        for c in [p.zenith, p.mid, p.horizon] {
            let l = 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z;
            assert!(l < 0.2, "{c:?}");
        }
    }
}
