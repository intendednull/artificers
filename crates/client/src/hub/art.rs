//! The Artificers' observatory. Original pixel art by GPT-6.3 Astra, MIT OR Apache-2.0.
//!
//! Draw once at native resolution. All layers use straight-alpha sRGB RGBA8,
//! top row first. The distant sky can drift independently behind the windows.

mod atelier;
mod canopy;
mod heartwood;
mod range;
pub mod signals;
mod sky;
mod stations;

pub use atelier::{architecture, foundation};
pub use sky::backdrop;
pub use stations::station;

pub const W: usize = 512;
pub const H: usize = 288;

type Rgb = u32;
const INK: Rgb = 0x0c101c;
const IRON: Rgb = 0x242639;
const STEEL: Rgb = 0x48506a;
const RUST: Rgb = 0x50313a;
const COPPER: Rgb = 0x9d5740;
const BRASS: Rgb = 0xd99150;
const GOLD: Rgb = 0xffda86;
const CYAN: Rgb = 0x3eead8;
const ICE: Rgb = 0xe0fff6;

fn mix(a: Rgb, b: Rgb, n: i32, steps: i32) -> Rgb {
    let n = n.clamp(0, steps) as u32;
    let t = steps as u32;
    let channel = |s| (((a >> s) & 255u32) * (t - n) + ((b >> s) & 255u32) * n) / t;
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// Coordinate-based flecks keep the details independent of drawing order.
fn fleck(x: i32, y: i32, count: i32) -> i32 {
    let v = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0x85ebca6b);
    let h = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    ((h ^ (h >> 15)) % count as u32) as i32
}

struct Canvas {
    w: i32,
    h: i32,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            rgba: vec![0; (w * h * 4) as usize],
        }
    }

    fn scene() -> Self {
        Self::new(W as i32, H as i32)
    }

    fn dot(&mut self, x: i32, y: i32, c: Rgb) {
        self.tint(x, y, c, 255);
    }

    fn tint(&mut self, x: i32, y: i32, c: Rgb, alpha: i32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || alpha <= 0 {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let p = &mut self.rgba[i..i + 4];
        let behind = i32::from(p[3]) * (255 - alpha) / 255;
        let combined = alpha + behind;
        let color = if behind == 0 {
            c
        } else {
            mix(
                u32::from_be_bytes([0, p[0], p[1], p[2]]),
                c,
                alpha,
                combined,
            )
        };
        let [_, r, g, b] = color.to_be_bytes();
        p.copy_from_slice(&[r, g, b, combined as u8]);
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for j in y..y + h {
            for i in x..x + w {
                self.dot(i, j, c);
            }
        }
    }

    fn line(&mut self, x: i32, y: i32, u: i32, v: i32, c: Rgb) {
        let steps = (u - x).abs().max((v - y).abs()).max(1);
        for j in 0..=steps {
            let lerp = |a, b| (a * (steps - j) + b * j + steps / 2) / steps;
            self.dot(lerp(x, u), lerp(y, v), c);
        }
    }

    fn path(&mut self, points: &[(i32, i32)], c: Rgb) {
        for pair in points.windows(2) {
            self.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1, c);
        }
    }

    fn oval(&mut self, x: i32, y: i32, rx: i32, ry: i32, c: Rgb) {
        for j in -ry..=ry {
            let m = (rx * rx * (ry * ry - j * j)).isqrt() / ry;
            self.rect(x - m, y + j, 2 * m + 1, 1, c);
        }
    }

    fn jewel(&mut self, x: i32, y: i32, r: i32, c: Rgb) {
        for j in -r..=r {
            let m = r - j.abs();
            self.rect(x - m, y + j, 2 * m + 1, 1, c);
        }
    }

    fn glint(&mut self, x: i32, y: i32, r: i32, c: Rgb) {
        self.rect(x - r, y, r * 2 + 1, 1, c);
        self.rect(x, y - r - 1, 1, r * 2 + 3, c);
    }

    fn glow(&mut self, x: i32, y: i32, r: i32, c: Rgb, alpha: i32) {
        for j in -r..=r {
            for i in -r..=r {
                let q = (r * r - i * i - j * j).max(0) * 255 / (r * r);
                self.tint(x + i, y + j, c, alpha * q * q / (255 * 255));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_layers_keep_the_sky_opaque_and_the_east_floor_level() {
        let sky = backdrop();
        let arch = architecture();
        let floor = foundation();
        for layer in [&sky, &arch, &floor] {
            assert_eq!(layer.len(), W * H * 4);
        }
        assert!(sky.chunks_exact(4).all(|p| p[3] == 255));
        assert_eq!(arch[(76 * W + 258) * 4 + 3], 0, "window over the moon");
        for (i, pixel) in floor.chunks_exact(4).enumerate() {
            let stone = i / W >= 236;
            assert_eq!(pixel[3], if stone { 255 } else { 0 });
        }
    }

    #[test]
    fn practice_target_tracks_the_centre_and_lab_door_opens_over_the_sill() {
        let wall = architecture();
        // The doorway is a hole in the wall, so Practice shows through it. The arch round it
        // is solid, so nothing of that view leaks into the window above.
        let alpha = |x: usize, y: usize| wall[(y * W + x) * 4 + 3];
        for (x, y) in [(479, 180), (468, 211), (490, 211), (479, 228)] {
            assert_eq!(alpha(x, y), 0, "doorway is walled up at {x},{y}");
        }
        let [left, right, top, bottom] = super::super::sluice::DOORWAY;
        for y in top..bottom {
            for x in [left, right - 1] {
                assert_eq!(alpha(x, y), 255, "view leaks out at {x},{y}");
            }
        }
        for x in left..right {
            assert_eq!(alpha(x, top), 255, "view leaks out at {x},{top}");
        }
        for f in 0..8 {
            let (w, h, art) = station("dummy", f);
            assert_eq!((w, h), (28, 28));
            let center = ((h / 2 * w + w / 2) * 4) as usize;
            assert_eq!(art[center], 255);
            assert_eq!(art[center + 3], 255);
            assert!(art[center + 1] >= 210);
        }
    }

    #[test]
    fn gold_threads_keep_an_open_sky_and_connect_to_the_moving_portal() {
        let mut growth = Canvas::scene();
        heartwood::draw(&mut growth);
        canopy::roof(&mut growth);
        canopy::ledges(&mut growth);
        let opacity = |x: usize, y: usize| growth.rgba[(y * W + x) * 4 + 3];
        // The two colonies stay small. The space behind the crescent is
        // reserved for the separate, drifting sky layer.
        assert!((121..149).any(|x| opacity(x, 90) == 255));
        assert_eq!(opacity(373, 99), 255);
        assert_eq!(opacity(382, 106), 255);
        for y in 56..128 {
            // The moon spans x=236..276. Keep six clear cells at its sides.
            for x in 230..283 {
                assert_eq!(opacity(x, y), 0, "growth covered sky at {x},{y}");
            }
        }
        assert_eq!(opacity(222, 199), 255);
        for phase in 0..8 {
            let (w, h, portal) = station("simulator", phase);
            let left = 256 - w / 2;
            let top = 236 - h;
            let idx = ((199 - top) * w + 222 - left) as usize * 4;
            assert_eq!(portal[idx + 3], 255, "exposed sap joint at frame {phase}");
        }
    }

    #[test]
    fn stations_loop_through_eight_distinct_frames_on_fixed_canvases() {
        for id in ["customize", "crafting", "simulator", "worlds", "dummy"] {
            let mut frames = Vec::new();
            for f in 0..8 {
                let frame = station(id, f);
                assert_eq!(frame.2.len(), (frame.0 * frame.1 * 4) as usize);
                assert!(!frames.contains(&frame), "{id} frame {f} repeated early");
                frames.push(frame);
                assert_eq!(
                    (frames[0].0, frames[0].1),
                    (frames[f as usize].0, frames[f as usize].1)
                );
            }
            assert_eq!(station(id, 8), frames[0]);
        }
    }
}
