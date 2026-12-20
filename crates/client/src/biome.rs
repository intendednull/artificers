//! Original procedural pixel scenery and terrain pigments by GPT-6,
//! MIT OR Apache-2.0. Shared by the still preview and live world pass.
//! Cosmetic only. Never used to resolve a map or decide collision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skyline {
    Pines,
    Aurora,
    Grove,
    Kilns,
    Rail,
    Glass,
    Peaks,
    Spires,
    Vault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Biome {
    scene: Skyline,
    // sRGB inks: sky, haze, light source, rock, soil, surface, metal.
    inks: [u32; 7],
    sun: i32,
}
pub const WIDTH: usize = 512;
pub const HEIGHT: usize = 288;

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}
fn blend(a: [u8; 3], b: [u8; 3], k: i32) -> [u8; 3] {
    let k = k.clamp(0, 256);
    std::array::from_fn(|i| ((i32::from(a[i]) * (256 - k) + i32::from(b[i]) * k) >> 8) as u8)
}
fn roll(x: i32, y: i32) -> i32 {
    let n = (x as u32).wrapping_mul(2654435761) ^ (y as u32).wrapping_mul(2246822519);
    ((n ^ (n >> 16)).wrapping_mul(3266489917) >> 24) as i32
}

impl Biome {
    pub fn new(name: &str, theme: u8) -> Self {
        use Skyline::*;
        // World Canvas gives a new copy a different title. Preserve the
        // source palette until its author picks another theme or name.
        let source = name.trim_start_matches("Copy of ");
        let name = if source != name
            && crate::play::real_catalog()
                .arenas
                .iter()
                .any(|(_, doc)| doc.name == source && doc.theme == theme)
        {
            source
        } else {
            name
        };
        let (scene, sun, inks) = match name {
            "The Drowned Apothecary" => (
                Vault,
                176,
                [
                    0x10152c, 0x246673, 0x62c3b6, 0x577784, 0x876456, 0xa1bc93, 0xb29269,
                ],
            ),
            "Gallows Bridges" => (
                Spires,
                334,
                [
                    0x241d40, 0x9d4e55, 0xffb470, 0x896975, 0xa15940, 0xe8ac61, 0xb5836a,
                ],
            ),
            "The Powder Mill" => (
                Kilns,
                131,
                [
                    0x242038, 0x9a5e39, 0xffba51, 0x826457, 0x975436, 0xe2a353, 0xbe8152,
                ],
            ),
            "Crystal Conduit" => (
                Peaks,
                232,
                [
                    0x130d3b, 0x6c4099, 0xe69bff, 0x7b69a8, 0x8f5875, 0xcbb6ff, 0x9bb0d2,
                ],
            ),
            "Alchemist's Cistern" => (
                Glass,
                139,
                [
                    0x111c2b, 0x256360, 0xc6e977, 0x58807b, 0x8f6743, 0xcaab67, 0xba9d5e,
                ],
            ),
            "Volcanic Forge" => (
                Peaks,
                307,
                [
                    0x250d23, 0xb63520, 0xff9043, 0x794756, 0xaa4731, 0xff8240, 0xca8256,
                ],
            ),
            "Frozen Reliquary" => (
                Aurora,
                154,
                [
                    0x102043, 0x427baa, 0xc4f7ff, 0x6288b3, 0x806683, 0xc8fbff, 0x83a6c2,
                ],
            ),
            "The Acid Catacombs" => (
                Vault,
                335,
                [
                    0x161321, 0x526724, 0xc1ed55, 0x768052, 0x765735, 0xc6be51, 0xa09354,
                ],
            ),
            "Skyforge Aqueducts" => (
                Spires,
                198,
                [
                    0x192857, 0x437fab, 0xffdfa3, 0x988c8b, 0xb97a4f, 0xffce83, 0xd9a35e,
                ],
            ),
            "Obsidian Spire" => (
                Spires,
                269,
                [
                    0x110923, 0x772955, 0xff668b, 0x674d81, 0x88506e, 0xe985a5, 0x976896,
                ],
            ),
            "The Belltower Foundry" => (
                Spires,
                102,
                [
                    0x161f38, 0x9e6339, 0xffcb76, 0x947157, 0xa06038, 0xeaaa61, 0xc48e48,
                ],
            ),
            "Mossfall Vale" => (
                Pines,
                307,
                [
                    0x0b3046, 0x478868, 0xffeb8d, 0x657970, 0x805737, 0x99ec4f, 0xc8a867,
                ],
            ),
            "Helix Laboratory" => (
                Glass,
                256,
                [
                    0x071329, 0x195b85, 0x54fcff, 0x5d7ca1, 0x775867, 0x93ffff, 0xbdd0db,
                ],
            ),
            "Cinder Rail" => (
                Rail,
                275,
                [
                    0x30213a, 0xc64b24, 0xffbd60, 0x765260, 0xa24f39, 0xffac39, 0x9ca2b4,
                ],
            ),
            "Sunken Orchard" => (
                Grove,
                210,
                [
                    0x241635, 0x187470, 0xffcca1, 0x42676c, 0x387b43, 0xbfef6c, 0xbd885a,
                ],
            ),
            _ => {
                return Self::new(
                    match theme {
                        1 => "The Powder Mill",
                        2 => "Obsidian Spire",
                        3 => "Gallows Bridges",
                        4 => "Frozen Reliquary",
                        5 => "The Belltower Foundry",
                        _ => "The Drowned Apothecary",
                    },
                    0,
                );
            }
        };
        Self { scene, sun, inks }
    }

    pub fn pigments(self) -> [[u8; 3]; 4] {
        std::array::from_fn(|i| rgb(self.inks[3 + i]))
    }

    // A fixed-size matte, generated once when the board changes. Three
    // ridges of diminishing contrast frame a light well in the sky.
    pub fn sky(self) -> Vec<u8> {
        use Skyline::*;
        let [top, haze, light, ..] = self.inks.map(rgb);
        let mut out = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for y in 0..HEIGHT as i32 {
            for x in 0..WIDTH as i32 {
                let dx = x - self.sun;
                let dy = y - 66;
                let rr = dx * dx + dy * dy;
                let mut col = blend(top, haze, y * 2 - 12);
                let dust = roll(x, y);
                if !matches!(self.scene, Glass | Vault) {
                    col = blend(col, light, 65 - rr / 163);
                    match self.scene {
                        Aurora => {
                            // Folds of polar light, with fine vertical striations.
                            let fold = (x % 142 - 71).abs();
                            let bottom = 45 + fold * fold / 144 + roll(x / 2, 13) / 29;
                            if y < bottom {
                                col = blend(col, rgb(0x60ffd9), (y - bottom + 40) * 2);
                            }
                        }
                        Rail => {
                            // Exhaust drifting across the red sky in three plumes.
                            let u = (x + 2 * y) % 162 - 81;
                            if y < 80 && u.abs() < 37 - y / 3 + roll(x / 6, y / 4) / 20 {
                                col = blend(col, top, 63 + y);
                            }
                        }
                        Kilns => {
                            // Bands split the disc behind drifting furnace smoke.
                            if rr < 36 * 36 && (dy < 0 || y % 6 > dy / 9) {
                                col = blend(col, light, 123 - dy);
                            }
                        }
                        Peaks => {
                            if (22 * 22..26 * 26).contains(&rr) || (32 * 32..33 * 33).contains(&rr)
                            {
                                col = blend(col, light, 106);
                            } else if rr < 22 * 22 {
                                col = blend(top, haze, 57);
                            }
                        }
                        Grove | Spires => {
                            if rr < 25 * 25 && (dx + 9) * (dx + 9) + (dy + 7) * (dy + 7) > 23 * 23 {
                                col = blend(col, light, 157);
                            }
                        }
                        _ => {
                            if rr < 20 * 20 || (768..828).contains(&rr) {
                                col = blend(col, light, if rr < 400 { 146 } else { 57 });
                            }
                        }
                    }
                    if y < 82 && dust == 1 {
                        col = blend(col, light, 91);
                    }
                    // Wind-sheared banks of cloud.
                    if roll((x + y / 3) / 27, y / 3) > 212 && y > 38 {
                        col = blend(col, haze, 42);
                    }
                }
                for layer in 0..3 {
                    let step = 42 - layer * 10;
                    let u = x + layer * 117;
                    let block = u / step;
                    let a = roll(block, self.sun) / 4;
                    let b = roll(block + 1, self.sun) / 4;
                    let ridge = 80 + layer * 55 + (a * (step - u % step) + b * (u % step)) / step;
                    let ink = blend(top, haze, 146 - layer * 59);
                    let d = (u % step - step / 2).abs();
                    let above = ridge - y;
                    let height = 18 + a;
                    let lit = blend(ink, light, 72);
                    let mut solid = above <= 0;
                    let mut lamp = false;
                    match self.scene {
                        Grove => {
                            let crown = above - height;
                            let r = step / 2;
                            solid |= d < 3 && crown < 0
                                || d * d + crown * crown < r * r + roll(u / 3, y / 3) / 4;
                            lamp = solid && crown > 0 && dust < 11;
                        }
                        Pines | Aurora => {
                            let j = u % 17 - 8;
                            let h = height + roll(u / 17, layer) / 9;
                            let tip = h - above;
                            solid |= tip > 0 && (j == 0 || j.abs() * 7 < tip % 19 + tip / 3);
                        }
                        Peaks => {
                            solid |= above < height - 3 * d;
                            lamp = solid && above > 0 && u % step < step / 2;
                        }
                        Spires => {
                            solid |= d < step / 3 && above < height - 2 * d
                                || d == 0 && above < height + 10;
                            lamp = solid && x % 4 == 1 && y % 7 < 2 && roll(x, y / 7) > 192;
                        }
                        Rail => {
                            let stack = (x + layer * 53) % 162 - 81;
                            solid |= above < height / 3 || stack.abs() < 6 && above < height + 11;
                            lamp = solid && stack.abs() < 6 && (height - above) % 12 == 0;
                        }
                        Kilns => {
                            solid |= d < step / 3 && above < height / 2 || d < 4 && above < height;
                            lamp = solid
                                && (above == height - 5 || y % 9 == 1 && x % 5 < 2 && dust < 40);
                        }
                        Glass | Vault => {}
                    }
                    if solid {
                        col = if lamp {
                            blend(ink, lit, if self.scene == Peaks { 72 } else { 225 })
                        } else {
                            ink
                        };
                    }
                }
                if self.scene == Rail {
                    // Riveted gantry cranes. The crossbeam, trolley and hook
                    // sit well behind the playable line and never get a rim.
                    let u = (x + 27) % 178 - 89;
                    let v = y - 32 - ((x + 27) / 178 % 2) * 13;
                    let mast = (u + 42).abs();
                    let boom = (-71..66).contains(&u);
                    let steel = blend(top, haze, 40);
                    if mast < 10
                        && v >= -26
                        && (mast >= 7 || (v + 30) % 18 == mast + 1 || (v + 30) % 18 == 17 - mast)
                        || boom
                            && (0..9).contains(&v)
                            && (!(2..=6).contains(&v) || (u + v) % 9 == 0)
                        || (0..56).contains(&v) && (u == 39 || u == 46)
                        || (55..60).contains(&v) && (37..49).contains(&u)
                        || boom && v < 0 && (v + 24 - mast / 4).abs() < 1
                    {
                        col = steel;
                    }
                    if (-6..10).contains(&u) && (-8..12).contains(&v) {
                        col = if v < 0 && u % 4 != 0 {
                            blend(steel, light, 87)
                        } else {
                            steel
                        };
                    }
                }
                if matches!(self.scene, Glass | Vault) {
                    let bay = x / 64;
                    let u = (x % 64 - 32).abs();
                    let j = y - 76 - roll(bay, self.sun) / 6;
                    let beam = blend(top, haze, 61);
                    if self.scene == Glass {
                        if u > 27 || y % 58 < 3 {
                            col = beam;
                        }
                        if u < 17 && j.abs() < 61 {
                            col = blend(top, haze, 87 - u * 3);
                            if j.abs() > 51 {
                                col = beam;
                            }
                            if j.abs() == 50 || u == 14 || (u == 8 && dust > 243) {
                                col = blend(col, light, 85);
                            }
                        }
                        if (y - 31 - (x % 128 - 64).abs() / 3).abs() < 2 {
                            col = beam;
                        }
                    } else {
                        if u > 25 || (y < 76 && u * u + (76 - y) * (76 - y) > 26 * 26) {
                            col = beam;
                        }
                        if u == 24 && y % 23 < 17 {
                            col = blend(col, light, 44);
                        }
                        if y < 14 + roll(x / 6, 17) / 5 {
                            col = top;
                        }
                    }
                }
                let shaft = (x + y / 3) % 107;
                if shaft < 15 || shaft == 18 {
                    col = blend(col, light, (180 - y) / 13);
                }
                out.extend(col);
                out.push(255);
            }
        }
        out
    }
}

impl Biome {
    pub fn terrain(self, x: usize, y: usize, m: u8, depth: usize, base: [u8; 4]) -> [u8; 4] {
        let [stone, soil, rim, metal] = self.pigments();
        let mut color = match m {
            2 => stone,
            3 => soil,
            5 => metal,
            _ => [base[0], base[1], base[2]],
        };
        let grain = roll(x as i32 / 4, y as i32 / 2);
        let mut shade = grain / 7 - 18;
        if m == 2 && (y.is_multiple_of(8) || (x + 7 * (y / 8 % 2)).is_multiple_of(17)) {
            shade -= 15;
        }
        if m == 5 {
            shade = if x % 16 == 2 && y % 12 == 2 {
                50
            } else if y % 12 == 1 && (x + y) % 8 < 3 {
                color = blend(metal, rim, 143);
                0
            } else if x.is_multiple_of(16) || y.is_multiple_of(12) {
                -40
            } else {
                0
            };
        }
        if m == 3 && depth < 3 + grain as usize % 3 {
            color = blend(soil, rim, 256 - depth as i32 * 36);
            if matches!(self.scene, Skyline::Pines | Skyline::Grove)
                && depth < 2
                && roll(x as i32, y as i32) < 21
            {
                color = rgb(0xffdfa6);
            }
        } else if depth == 0 {
            if m == 2 || m == 5 {
                color = blend(color, rim, 124);
            }
            shade += 27;
        }
        let [r, g, b] = color.map(|v| (i32::from(v) + shade).clamp(0, 255) as u8);
        [r, g, b, 255]
    }
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn new_copies_keep_the_art_until_the_player_changes_theme_or_title() {
        for (_, doc) in &crate::play::real_catalog().arenas {
            let copy = format!("Copy of {}", doc.name);
            let original = Biome::new(&doc.name, doc.theme);
            assert_eq!(Biome::new(&copy, doc.theme), original);
            let theme = (doc.theme + 1) % 6;
            assert_eq!(Biome::new(&copy, theme), Biome::new("Custom", theme));
        }
    }
}
