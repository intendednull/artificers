//! The round glass body of a Ball, as three stamps instead of three rectangles for each of its
//! rows. A cascade can have 600 Balls of 33 rows, which came to 60,000 rectangles a frame.
//!
//! The world is drawn one pixel per cell and scaled up afterwards, so a texture with one texel per
//! cell gives exactly the pixels the rows gave. The last texel is plain white: every other mark
//! uses it, so a Ball and its marks stay in one mesh, in the order they were drawn.

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::Rgba;

/// Radii with a stamp. Larger Balls are drawn row by row.
pub(super) const LARGEST: i32 = 28;
const WIDE: i32 = 512;
const HIGH: i32 = 256;

/// The spans of row `y`: (offset from the centre, width) of the outline, the glass and the shade
/// on its lower right. The last two are absent at the poles.
pub(crate) fn row(radius: i32, y: i32) -> [Option<(i32, i32)>; 3] {
    let r = radius as f32;
    let w = ((r + 0.35).powi(2) - (y * y) as f32).sqrt() as i32;
    let inside = w > 0 && y.abs() < radius;
    let rim = (1 + y).clamp(1, (2 * w - 1).max(1));
    [
        Some((-w, w * 2 + 1)),
        inside.then_some((1 - w, w * 2 - 1)),
        inside.then_some((w - rim, rim)),
    ]
}

/// Where the stamps of `radius` start: outline, glass and shade side by side, in shelves.
fn corner(radius: i32) -> (i32, i32) {
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    for r in (radius..=LARGEST).rev() {
        let side = 2 * r + 1;
        if x + 3 * side > WIDE {
            (x, y, shelf) = (0, y + shelf, 0);
        }
        shelf = shelf.max(side);
        if r == radius {
            break;
        }
        x += 3 * side;
    }
    (x, y)
}

/// Texture corners `(left, top, right, bottom)` of one of the three stamps, in `0..=1`.
pub(super) fn stamp(radius: i32, part: i32) -> [f32; 4] {
    let (x, y) = corner(radius);
    let side = 2 * radius + 1;
    let x = x + part * side;
    let (w, h) = (WIDE as f32, HIGH as f32);
    [
        x as f32 / w,
        y as f32 / h,
        (x + side) as f32 / w,
        (y + side) as f32 / h,
    ]
}

/// The middle of the white texel, for a plain rectangle.
pub(crate) const WHITE: [f32; 2] = [
    (WIDE as f32 - 0.5) / WIDE as f32,
    (HIGH as f32 - 0.5) / HIGH as f32,
];

pub(crate) fn image() -> Image {
    let mut px = vec![0u8; (WIDE * HIGH * 4) as usize];
    let mut set = |x: i32, y: i32| {
        let i = ((y * WIDE + x) * 4) as usize;
        px[i..i + 4].fill(255);
    };
    for radius in 0..=LARGEST {
        let (x0, y0) = corner(radius);
        let side = 2 * radius + 1;
        for y in -radius..=radius {
            for (part, span) in row(radius, y).into_iter().enumerate() {
                let Some((from, wide)) = span else { continue };
                for x in from..from + wide {
                    set(x0 + part as i32 * side + radius + x, y0 + radius + y);
                }
            }
        }
    }
    set(WIDE - 1, HIGH - 1);
    let mut img = Image::new(
        Extent3d {
            width: WIDE as u32,
            height: HIGH as u32,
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

/// One of the three layers of a Ball: a square of `side` cells with its top left at `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stamp {
    pub at: (i32, i32),
    pub side: i32,
    pub uv: [f32; 4],
    pub colour: Rgba,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads each stamp out of the texture and compares it with the rows, for every radius. This
    /// also fails if two stamps overlap or one leaves the texture.
    #[test]
    fn every_stamp_has_exactly_the_cells_of_its_rows() {
        let img = image();
        let data = img.data.as_ref().unwrap();
        let mut filled = 0;
        for radius in 0..=LARGEST {
            for part in 0..3 {
                let [left, top, right, bottom] = stamp(radius, part);
                let (x0, y0) = (left * WIDE as f32, top * HIGH as f32);
                let side = 2 * radius + 1;
                assert_eq!(right * WIDE as f32 - x0, side as f32);
                assert_eq!(bottom * HIGH as f32 - y0, side as f32);
                assert!(right <= 1. && bottom <= 1., "radius {radius}");
                for y in 0..side {
                    let span = row(radius, y - radius)[part as usize];
                    for x in 0..side {
                        let want = span.is_some_and(|(from, wide)| {
                            (from..from + wide).contains(&(x - radius))
                        });
                        let i = ((y0 as i32 + y) * WIDE + x0 as i32 + x) as usize * 4;
                        let want = if want { 255 } else { 0 };
                        assert_eq!(data[i..i + 4], [want; 4], "{radius} {part} {x} {y}");
                        filled += usize::from(want > 0);
                    }
                }
            }
        }
        // Nothing else is in the texture except the white texel.
        assert_eq!(data.iter().filter(|b| **b > 0).count(), (filled + 1) * 4);
        assert_eq!(data[data.len() - 4..], [255; 4]);
    }
}
