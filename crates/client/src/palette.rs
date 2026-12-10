//! Material LUT for the world shader (tech §2.8, §11.1).
//!
//! C1 spike: the 28 ramps of UA §1.2 B are hard-coded here. The real source is the `render:`
//! block of `materials.ron` (track B), compiled into the same texture layout.
//!
//! Layout: an `Rgba8UnormSrgb` texture, [`LUT_W`] columns (one per material id) × [`LUT_H`] rows.
//! Rows 0–2 are the dark, mid and highlight tones; a cell's `shade` byte picks one. Row 3 holds
//! per-material render parameters: R = alpha (UA §1.2), G = 255 if the material takes terrain
//! auto-shading (solid or powder), B = emissive strength, A = animation class (0 none, 1 liquid
//! shimmer, 2 flicker).

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

/// LUT width: one column per material id (tech §2.3 sizes tables for 64).
pub const LUT_W: u32 = 64;
/// Three tone rows and one parameter row.
pub const LUT_H: u32 = 4;

/// Animation classes in parameter row byte A.
const STILL: u8 = 0;
const LIQUID: u8 = 1;
const FLICKER: u8 = 2;

/// `(ramp dark/mid/highlight, alpha %, auto-shaded, emissive %, animation)` per UA §1.2 B.
#[rustfmt::skip]
const RAMPS: [([u32; 3], u8, bool, u8, u8); 28] = [
    ([0x000000, 0x000000, 0x000000],   0, false,   0, STILL),   //  0 Air
    ([0x0F0D15, 0x181422, 0x262036], 100, true,    0, STILL),   //  1 Bedrock
    ([0x2B2E3B, 0x3B3F50, 0x52586E], 100, true,    0, STILL),   //  2 Stone
    ([0x362820, 0x4A372B, 0x614A3B], 100, true,    0, STILL),   //  3 Dirt
    ([0x472D1C, 0x634028, 0x805536], 100, true,    0, STILL),   //  4 Wood
    ([0x3C4148, 0x5A5E63, 0x8A7B64], 100, true,    0, STILL),   //  5 Metal
    ([0x5F8FA8, 0x8CC2DC, 0xCFEFFA], 100, true,   15, STILL),   //  6 Ice
    ([0x7A528F, 0xBA8CE0, 0xF3E6FF], 100, true,   30, STILL),   //  7 Crystal
    ([0x235252, 0x369188, 0xD658A4], 100, true,   25, STILL),   //  8 BouncyShroom
    ([0x7A6648, 0x9E865F, 0xBFA67A], 100, true,    0, STILL),   //  9 Sand
    ([0x1C1B21, 0x2A2830, 0x45404E], 100, true,    0, STILL),   // 10 Gunpowder
    ([0xB83214, 0xF06418, 0xFFD059], 100, false,  75, FLICKER), // 11 Ember
    ([0xA6B4C7, 0xCFDCEB, 0xF2F7FC], 100, true,    0, STILL),   // 12 Snow
    ([0x8C7719, 0xC9B022, 0xF5DF4D], 100, true,   35, STILL),   // 13 Brimstone
    ([0x444752, 0x5D616E, 0x7C808F], 100, true,    0, STILL),   // 14 Ash
    ([0x1A3B5C, 0x285D8A, 0x5BA4CF],  78, false,   0, LIQUID),  // 15 Water
    ([0x110D17, 0x1E1729, 0x38284D], 100, false,   0, LIQUID),  // 16 Oil
    ([0x3A8C18, 0x6CE026, 0xC7FF66], 100, false,  85, LIQUID),  // 17 Acid
    ([0xA31B0B, 0xE84C14, 0xFFBF36], 100, false, 100, LIQUID),  // 18 Lava
    ([0x3B6B2E, 0x649E3C, 0xA862C9], 100, false,  40, LIQUID),  // 19 Slime
    ([0x2B6CB8, 0x46E0D8, 0xD658FF], 100, false,  90, LIQUID),  // 20 ArcaneFlux
    ([0x7A1F5C, 0xC93898, 0xFF85D4], 100, false,  80, LIQUID),  // 21 HexOoze
    ([0x1E2029, 0x2E3240, 0x43485C],  55, false,   0, STILL),   // 22 Smoke
    ([0x8896AB, 0xB8C7DB, 0xE3EEFA],  50, false,   0, STILL),   // 23 Steam
    ([0x244F27, 0x43943E, 0x8CE063],  60, false,  45, STILL),   // 24 ToxicGas
    ([0x473620, 0x7A5C32, 0xB88C4B],  35, false,   0, STILL),   // 25 OilVapor
    ([0xCC2914, 0xFF771A, 0xFFF07A], 100, false, 100, FLICKER), // 26 Fire
    ([0x2EA8FF, 0x99F0FF, 0xFFFFFF], 100, false, 100, FLICKER), // 27 Electricity
];

/// Material ids the churn generator uses by name.
pub mod mat {
    pub const AIR: u8 = 0;
    pub const BEDROCK: u8 = 1;
    pub const STONE: u8 = 2;
    pub const DIRT: u8 = 3;
    pub const WOOD: u8 = 4;
    pub const METAL: u8 = 5;
    pub const CRYSTAL: u8 = 7;
    pub const SAND: u8 = 9;
    pub const SNOW: u8 = 12;
    pub const BRIMSTONE: u8 = 13;
    pub const WATER: u8 = 15;
    pub const ACID: u8 = 17;
    pub const LAVA: u8 = 18;
    pub const SMOKE: u8 = 22;
    pub const FIRE: u8 = 26;
}

/// Builds the LUT image. Main-world data is dropped after upload; the LUT never changes in C1.
pub fn lut_image() -> Image {
    let mut data = vec![0u8; (LUT_W * LUT_H * 4) as usize];
    let px = |x: usize, y: usize| (y * LUT_W as usize + x) * 4;
    for (id, (ramp, alpha, shaded, emissive, anim)) in RAMPS.iter().enumerate() {
        for (tone, rgb) in ramp.iter().enumerate() {
            let i = px(id, tone);
            data[i..i + 4].copy_from_slice(&[(rgb >> 16) as u8, (rgb >> 8) as u8, *rgb as u8, 255]);
        }
        let i = px(id, 3);
        data[i..i + 4].copy_from_slice(&[
            pct(*alpha),
            if *shaded { 255 } else { 0 },
            pct(*emissive),
            *anim,
        ]);
    }
    let mut image = Image::new(
        Extent3d {
            width: LUT_W,
            height: LUT_H,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        // Linear (not sRGB) so the parameter row reads back exactly; the shader decodes the
        // tone rows itself.
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

fn pct(p: u8) -> u8 {
    (u16::from(p) * 255 / 100) as u8
}
