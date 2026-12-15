//! The engraver's bench. Original first-party Artificers pixel art by GPT-6 Codex.
//! MIT OR Apache-2.0. Drawn once at 640 × 360 in opaque sRGB, top row first.

mod codex;
mod still;
mod surface;

const WIDTH: i32 = 640;
const HEIGHT: i32 = 360;
type Color = u32;
type Point = (i32, i32);

const INK: Color = 0x0b0e19;
const IRON: Color = 0x1c2030;
const STEEL: Color = 0x43495b;
const BRONZE: Color = 0x6b3930;
const COPPER: Color = 0xa95e3c;
const HONEY: Color = 0xd79048;
const GOLD: Color = 0xffda86;
const WARM: Color = 0xfff3b0;
const PATINA: Color = 0x295055;
const GLASS: Color = 0x5c9999;
const MINT: Color = 0x63e1ca;
const ICE: Color = 0xd8fff2;

fn fleck(x: i32, y: i32, range: i32) -> i32 {
    let n = (x as u32).wrapping_mul(0x9e3779b1) ^ (y as u32).wrapping_mul(0x85ebca77);
    let n = (n ^ (n >> 15)).wrapping_mul(0x7feb352d);
    ((n ^ (n >> 16)) % range as u32) as i32
}

fn mix(a: Color, b: Color, alpha: i32) -> Color {
    let t = alpha.clamp(0, 255) as u32;
    let channel = |n: u32| (((a >> n) & 255) * (255 - t) + ((b >> n) & 255) * t + 127) / 255;
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn shade(color: Color, amount: i32) -> Color {
    let channel = |n| (((color >> n) & 255u32) as i32 + amount).clamp(0, 255) as u32;
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

struct Canvas(Vec<Color>);

impl Canvas {
    fn put(&mut self, x: i32, y: i32, color: Color) {
        if (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y) {
            self.0[(y * WIDTH + x) as usize] = color;
        }
    }

    fn tint(&mut self, x: i32, y: i32, color: Color, alpha: i32) {
        if (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y) && alpha > 0 {
            let pixel = &mut self.0[(y * WIDTH + x) as usize];
            *pixel = mix(*pixel, color, alpha);
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        for j in y..y + h {
            for i in x..x + w {
                self.put(i, j, color);
            }
        }
    }

    fn line(&mut self, (x, y): Point, (u, v): Point, color: Color) {
        let distance = (u - x).abs().max((v - y).abs()).max(1);
        for i in 0..=distance {
            let at = |a, b| (a * (distance - i) + b * i + distance / 2) / distance;
            self.put(at(x, u), at(y, v), color);
        }
    }

    fn path(&mut self, points: &[Point], color: Color) {
        for edge in points.windows(2) {
            self.line(edge[0], edge[1], color);
        }
    }

    /// Convex facets, with a crisp one-pixel silhouette.
    fn facet(&mut self, points: &[Point], color: Color) {
        let mut min_y = HEIGHT;
        let mut max_y = 0;
        for &(_, y) in points {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        for y in min_y..=max_y {
            let (mut left, mut right) = (WIDTH, 0);
            for (&(x, a), &(u, b)) in points.iter().zip(points.iter().cycle().skip(1)) {
                if (a.min(b)..=a.max(b)).contains(&y) && a != b {
                    let edge = x + (u - x) * (y - a) / (b - a);
                    left = left.min(edge);
                    right = right.max(edge);
                }
            }
            self.rect(left, y, right - left + 1, 1, color);
        }
    }

    fn oval(&mut self, x: i32, y: i32, rx: i32, ry: i32, color: Color) {
        for v in -ry..=ry {
            let w = (rx * rx * (ry * ry - v * v)).isqrt() / ry;
            self.rect(x - w, y + v, 2 * w + 1, 1, color);
        }
    }

    fn jewel(&mut self, x: i32, y: i32, r: i32, color: Color) {
        for v in -r..=r {
            let width = r - v.abs();
            self.rect(x - width, y + v, width * 2 + 1, 1, color);
        }
    }

    fn gleam(&mut self, x: i32, y: i32, r: i32, color: Color) {
        self.rect(x - r, y, r * 2 + 1, 1, color);
        self.rect(x, y - r - 1, 1, r * 2 + 3, color);
    }

    /// Local pools of reflected light or contact shadow. Dither the outer
    /// transition into the existing surface instead of blurring its texture.
    fn pool(&mut self, x: i32, y: i32, rx: i32, ry: i32, color: Color, intensity: i32) {
        for j in -ry..=ry {
            for i in -rx..=rx {
                let radial = 256 - i * i * 256 / (rx * rx) - j * j * 256 / (ry * ry);
                if radial > 0 {
                    let edge = (radial + fleck(i, j, 7) - 3).min(256);
                    self.tint(x + i, y + j, color, intensity * edge * edge / 65536);
                }
            }
        }
    }
}

pub(super) fn backdrop() -> Vec<u8> {
    let mut canvas = Canvas(vec![INK; (WIDTH * HEIGHT) as usize]);
    surface::draw(&mut canvas);
    codex::draw(&mut canvas);
    still::draw(&mut canvas);
    let mut rgba = Vec::with_capacity(canvas.0.len() * 4);
    for color in canvas.0 {
        let [_, r, g, b] = color.to_be_bytes();
        rgba.extend_from_slice(&[r, g, b, 255]);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_is_opaque_and_highlights_stay_in_the_two_open_corners() {
        let bytes = backdrop();
        assert_eq!(bytes.len(), (WIDTH * HEIGHT * 4) as usize);
        assert!(bytes.chunks_exact(4).all(|pixel| pixel[3] == 255));
        let mut candle = 0;
        let mut liquid = 0;
        for (index, p) in bytes.chunks_exact(4).enumerate() {
            let (x, y) = (index as i32 % WIDTH, index as i32 / WIDTH);
            let book = (10..=104).contains(&x) && (235..=348).contains(&y);
            let still = (480..=627).contains(&x) && (265..=349).contains(&y);
            if !book && !still {
                assert!(p[..3].iter().all(|&v| v < 200), "bright detail at {x},{y}");
            }
            if book && p[0] > 160 && p[1] > 90 {
                candle += 1;
            }
            if still && p[1] > 130 && p[2] > 120 {
                liquid += 1;
            }
        }
        assert!(candle > 30 && liquid > 30);
    }
}
