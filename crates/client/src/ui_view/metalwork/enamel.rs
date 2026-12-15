//! Original Artificers pixel art by GPT-6.3 Astra. MIT OR Apache-2.0.
//! Keep seams flat at the cut lines. The long center strips of the four
//! edges tile independently, so latches and rivets belong in the corners.

type Ink = u32;
const VOID: Ink = 0x080c16;
const IRON: Ink = 0x202637;
const STEEL: Ink = 0x46566a;
const OXIDE: Ink = 0x573039;
const COPPER: Ink = 0xa45739;
const HONEY: Ink = 0xdd9050;
const GOLD: Ink = 0xffcf77;
const GLEAM: Ink = 0xffefae;
const PATINA: Ink = 0x398681;
const SEA: Ink = 0x137c80;
const JADE: Ink = 0x3eead8;
const ICE: Ink = 0xb4fff1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Ready,
    Selected,
    Cooling,
    Card,
    CardSelected,
    Apex,
    ApexSelected,
    Inset,
    Panel,
    Rail,
    Keycap,
    Action,
}
use Finish::*;

pub(super) struct Pixels {
    pub(super) side: u32,
    pub(super) rgba: Vec<u8>,
}

fn blend(a: Ink, b: Ink, n: i32, total: i32) -> Ink {
    let m = n as u32;
    let t = total as u32;
    let part = |s| (((a >> s) & 255u32) * (t - m) + ((b >> s) & 255u32) * m) / t;
    (part(16) << 16) | (part(8) << 8) | part(0)
}

impl Pixels {
    fn new(n: i32) -> Self {
        Self {
            side: n as u32,
            rgba: vec![0; (4 * n * n) as usize],
        }
    }

    fn dot(&mut self, x: i32, y: i32, color: Ink) {
        let i = (y as u32 * self.side + x as u32) as usize * 4;
        let [_, r, g, b] = color.to_be_bytes();
        self.rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
    }

    fn jewel(&mut self, x: i32, y: i32, r: i32, light: Ink, dark: Ink) {
        for dy in -r..=r {
            for dx in dy.abs() - r..=r - dy.abs() {
                let d = dx.abs() + dy.abs();
                let c = if d == r {
                    VOID
                } else if dy < 0 {
                    light
                } else if dy == 0 && dx <= 0 {
                    if light == JADE { ICE } else { GLEAM }
                } else {
                    dark
                };
                self.dot(x + dx, y + dy, c);
            }
        }
    }
}

impl Finish {
    pub(super) const ALL: [Self; 12] = [
        Ready,
        Selected,
        Cooling,
        Card,
        CardSelected,
        Apex,
        ApexSelected,
        Inset,
        Panel,
        Rail,
        Keycap,
        Action,
    ];

    // Texture size and protected corner width. The center strip also sets
    // the pitch of tooling marks on the long rails.
    fn dimensions(self) -> (i32, i32) {
        match self {
            Keycap => (12, 4),
            Inset => (16, 5),
            Action => (28, 8),
            Card | CardSelected => (32, 8),
            Panel | Rail => (48, 14),
            _ => (36, 11),
        }
    }

    pub(super) fn corner(self) -> i32 {
        self.dimensions().1
    }

    pub(super) fn paint(self) -> Pixels {
        let (n, corner) = self.dimensions();
        let mut p = Pixels::new(n);
        let cut = match self {
            Keycap | Inset => 2,
            Card | Rail => 3,
            Ready | CardSelected | Action => 4,
            Cooling | Panel => 6,
            Apex => 4,
            Selected | ApexSelected => 7,
        };
        for y in 0..n {
            for x in 0..n {
                let u = x.min(n - 1 - x);
                let v = y.min(n - 1 - y);
                let bevel = u + v - cut;
                if bevel < 0 {
                    continue;
                }
                let depth = u.min(v).min(bevel * 2 / 3);
                let horizontal = v <= u;
                let light = if horizontal { y == v } else { x == u };
                let along = if horizontal { x } else { y };
                let run = (along - corner).rem_euclid(n - 2 * corner);
                let rim = self.edge(depth, light, run);
                p.dot(x, y, rim.unwrap_or_else(|| self.face(u, v, y == v)));
            }
        }
        hardware(&mut p, self);
        // Reserve bright metal for a single selected object or the Save key.
        // A grid of fifty polished corners competes with the glyphs inside.
        let patina = match self {
            Apex | Ready => 4,
            Panel | Rail => 3,
            Card => 5,
            _ => 0,
        };
        if patina > 0 {
            for px in p.rgba.chunks_exact_mut(4) {
                if px[3] != 0 && px[0] > 79 {
                    let c = u32::from_be_bytes([0, px[0], px[1], px[2]]);
                    let faded = blend(c, IRON, patina, 10).to_be_bytes();
                    px[..3].copy_from_slice(&faded[1..]);
                }
            }
        }
        p
    }

    // A narrow light catch on the upper lip and the shadow of the frame
    // just inside it. The middle of every finish has one constant color.
    fn face(self, u: i32, v: i32, top: bool) -> Ink {
        let depth = u.min(v);
        let bands = match self {
            Inset => [0x070f19, 0x0c1421, 0x101b29],
            Keycap => [0x354257, 0x263449, 0x1a2639],
            Card => [0x172337, 0x223248, 0x1a293c],
            CardSelected => [0x13636c, 0x134452, 0x103241],
            Ready => [0x33475a, 0x24364b, 0x19273b],
            Selected => [0x16767b, 0x175565, 0x103644],
            Cooling => [0x101421, 0x141c2b, 0x101724],
            Apex => [0x663e39, 0x442c31, 0x2a212b],
            ApexSelected => [0x96552b, 0x60381f, 0x3c2723],
            Panel => [0x0e1928, 0x1b2a3d, 0x142033],
            Rail => [0x0a111e, 0x13202f, 0x0d1624],
            Action => [0xffdc87, 0xffcc79, 0xf8b65a],
        };
        let d = match self {
            Inset | Keycap => 2,
            Card | CardSelected => 3,
            Panel | Rail => 7,
            _ => 5,
        };
        if depth <= d {
            bands[0]
        } else if v < self.corner() && top {
            blend(bands[1], bands[2], depth - d - 1, self.corner() - d)
        } else {
            bands[2]
        }
    }

    fn edge(self, d: i32, bright: bool, run: i32) -> Option<Ink> {
        let light = |a, b| if bright { a } else { b };
        let copper = match run {
            2 | 9 => light(0x8b4b3a, 0x653436),
            12 | 16 => light(0x63877a, 0x3c6661),
            4..=6 => light(0xe4924c, 0x9c523b),
            _ => light(0xb5704d, 0x80443a),
        };
        let color = match self {
            Inset => match d {
                0 => light(0x070d18, 0x405165),
                1 => light(0x0a111c, 0x253648),
                _ => return None,
            },
            Keycap => match d {
                0 => VOID,
                1 => light(0xc28c60, 0x734338),
                _ => return None,
            },
            Card => match d {
                0 => VOID,
                1 => light(0x547184, 0x344352),
                2 => light(0x2e4056, 0x121b27),
                _ => return None,
            },
            CardSelected => match d {
                0 => 0x07505e,
                1 => light(ICE, JADE),
                2 => light(JADE, 0x16939a),
                _ => return None,
            },
            Ready => match d {
                0 => VOID,
                1 => {
                    if run == 5 {
                        light(0xf5b25c, 0xb65f3b)
                    } else {
                        light(0xce8756, 0x7f4130)
                    }
                }
                2 => copper,
                3 => VOID,
                4 => light(0x40516b, 0x273445),
                _ => return None,
            },
            Cooling => match d {
                0 => VOID,
                1 => light(0x445163, 0x303745),
                2 | 3 if (run + d) % 5 <= 1 => 0x32394a,
                2 | 3 => IRON,
                4 => 0x080e19,
                _ => return None,
            },
            Selected => match d {
                0 => 0x095461,
                1 => light(ICE, JADE),
                2 => JADE,
                3 => SEA,
                4 => 0x153446,
                _ => return None,
            },
            Apex => match d {
                0 => VOID,
                1 => light(GOLD, 0xb5663b),
                2 => light(0x985535, 0x552c2d),
                3 => 0x452a32,
                _ => return None,
            },
            ApexSelected => match d {
                0 => 0x9e531f,
                1 => light(0xffffda, GLEAM),
                2 => 0xffdc62,
                3 => 0xff9c21,
                4 => 0x733024,
                _ => return None,
            },
            Panel => match d {
                0 => VOID,
                1 => {
                    if run < 3 || run == 10 {
                        light(GOLD, HONEY)
                    } else {
                        light(HONEY, COPPER)
                    }
                }
                2 => copper,
                3 => light(COPPER, OXIDE),
                4 => VOID,
                5 => light(0x256163, 0x1d454d),
                6 => light(0x4b8682, 0x294854),
                _ => return None,
            },
            Rail => match d {
                0 => VOID,
                1 => light(0x965837, 0x553332),
                2 => copper,
                3 => OXIDE,
                4 => 0x0c1721,
                5 => match run {
                    0..=3 => 0x19323d,
                    4 => 0x7edebf,
                    5..=8 => 0x2bb7a5,
                    _ => 0x22757a,
                },
                6 => 0x142b3c,
                _ => return None,
            },
            Action => match d {
                0 => 0x351d27,
                1 => light(GLEAM, 0x915032),
                2 => light(0xffd97c, 0xc26c30),
                3 => light(0xffce68, 0xe18a39),
                4 => light(0xffcd72, 0xf2a348),
                _ => return None,
            },
        };
        Some(color)
    }
}

// Each stamp is one corner, with '.' exposing the enamel or underlying
// structure. Parts end at the protected slice boundary, never in a repeat.
const CLASP: &[u8] = b"\
    ......#####\
    .....#Gggoc\
    ....#Gcooo#\
    ...#Gco#cc#\
    ..#GcG###o#\
    .#GcG##.###\
    #Gco##..#g.\
    #gc#.#.#g..\
    #oo##.#g...\
    #coc##g....\
    #cc#.......";

const STUD: &[u8] = b"\
    ....######.\
    ...#Ggggc#.\
    ..#Gggccooo\
    .#Ggccc####\
    #Ggc###....\
    #ggc#..v...\
    #gcc#.v....\
    #c##.v.....\
    #oo#.......\
    ###........";

const COLLAR: &[u8] = b"\
    ....#########.\
    ...#GGgggggco#\
    ..#Ggccccccco#\
    .#Ggoooooo##co\
    #Ggo######.##o\
    #gco#....##.##\
    #gco#.....#..v\
    #gco#....#g.v.\
    #gco#...#g.v..\
    #gco##.#g.v...\
    #gc#.#g..v....\
    #co##...v.....\
    #coo##.v......\
    .##co#v.......";

const CRIMP: &[u8] = b"\
    ..#######.....\
    .#Ggggggo##...\
    #Ggcccoo#c##..\
    #gco##oc#co##.\
    #gc#..###oc#..\
    #gc#...##..#tt\
    #go#...#tt##..\
    #goc####......\
    #o###.t.......\
    .#cc#ot.......\
    .#co#.#.......\
    ..#co##.......\
    ...#tt........";

const SOCKET_PIN: &[u8] = b"\
    ...####.\
    ..#Gggc#\
    .#Ggoco#\
    #Gg#o##.\
    #goo#...\
    #cc#....\
    #o##....\
    .##.....";

fn hardware(p: &mut Pixels, style: Finish) {
    let n = p.side as i32;
    let rare = matches!(style, Apex | ApexSelected);
    let lit = matches!(style, Selected | CardSelected);
    for vx in [-1, 1] {
        for vy in [-1, 1] {
            let x = |u| if vx < 0 { u } else { n - 1 - u };
            let y = |v| if vy < 0 { v } else { n - 1 - v };
            let stamp = match style {
                Keycap => {
                    p.dot(x(2), y(2), if vy < 0 { GOLD } else { COPPER });
                    continue;
                }
                Card | Apex if vy > 0 || vx < 0 => continue,
                Ready | Apex => STUD,
                Card | CardSelected => SOCKET_PIN,
                Selected | ApexSelected => CLASP,
                Panel => COLLAR,
                Rail => CRIMP,
                Action => {
                    for i in 2..=6 {
                        p.dot(x(i), y(8 - i), 0xb06a34);
                        p.dot(x(i), y(9 - i), 0xffe08a);
                    }
                    p.dot(x(4), y(4), 0x7d412c);
                    p.dot(x(4), y(3), GLEAM);
                    continue;
                }
                Cooling => {
                    for i in 2..=7 {
                        p.dot(x(i), y(9 - i), STEEL);
                        p.dot(x(i), y(10 - i), IRON);
                        p.dot(x(i), y(11 - i), VOID);
                    }
                    continue;
                }
                Inset => return,
            };
            for (j, row) in stamp.chunks_exact(style.corner() as usize).enumerate() {
                for (i, px) in row.iter().copied().enumerate() {
                    let bright = if i > j { vy < 0 } else { vx < 0 };
                    let c = match px {
                        b'#' => VOID,
                        b'G' if rare => GLEAM,
                        b'G' => {
                            if bright {
                                GOLD
                            } else {
                                HONEY
                            }
                        }
                        b'g' if rare => GOLD,
                        b'g' => {
                            if bright {
                                HONEY
                            } else {
                                COPPER
                            }
                        }
                        b'c' => {
                            if rare {
                                HONEY
                            } else {
                                COPPER
                            }
                        }
                        b'o' => OXIDE,
                        b'v' => PATINA,
                        b't' => JADE,
                        _ => continue,
                    };
                    p.dot(x(i as i32), y(j as i32), c);
                }
            }
            match style {
                Selected | ApexSelected | Panel => {
                    let (at, r) = if style == Panel { (6, 4) } else { (5, 3) };
                    let (a, b) = (x(at), y(at));
                    let (light, dark) = match style {
                        Panel => (0x4ea6a7, 0x174f59),
                        Selected => (JADE, SEA),
                        ApexSelected => (0xffffcf, 0xf68821),
                        _ => (0xffc74c, 0xc65223),
                    };
                    p.jewel(a, b, r, light, dark);
                    for i in 0..=r {
                        p.dot(a - i, b - r + i, if lit { ICE } else { GOLD });
                    }
                }
                _ => {
                    let at = if style == Rail { 4 } else { 3 };
                    let (a, b) = (x(at), y(at));
                    p.dot(a - 1, b, OXIDE);
                    p.dot(a, b - 1, if lit { ICE } else { GOLD });
                    p.dot(a, b, if lit { JADE } else { GLEAM });
                    p.dot(a + 1, b, OXIDE);
                    p.dot(a, b + 1, VOID);
                }
            }
        }
    }
}

pub(super) fn socket() -> Pixels {
    let mut p = Pixels::new(24);
    for y in 0..24 {
        for x in 0..24 {
            let u = x.min(23 - x);
            let v = y.min(23 - y);
            let edge = u.min(v);
            let bevel = u + v - 6;
            if bevel < 0 {
                continue;
            }
            let bright = x + y <= 22;
            let col = if edge >= 4 {
                0x0b1523
            } else {
                match edge.min(bevel * 2 / 3) {
                    0 => VOID,
                    1 => {
                        if bright {
                            GOLD
                        } else {
                            COPPER
                        }
                    }
                    2 => {
                        if bright {
                            COPPER
                        } else {
                            OXIDE
                        }
                    }
                    _ => {
                        if bright {
                            0x050e19
                        } else {
                            0x486174
                        }
                    }
                }
            };
            p.dot(x, y, col);
        }
    }
    for i in [0, 21] {
        for j in 9..15 {
            p.dot(i, j, IRON);
            p.dot(i + 1, j, PATINA);
            p.dot(i + 2, j, 0x175058);
        }
        p.dot(i + 1, 11, GOLD);
        p.dot(i + 1, 12, HONEY);
    }
    for x in 10..14 {
        p.dot(x, 1, GLEAM);
        p.dot(x, 2, HONEY);
        p.dot(x, 21, PATINA);
    }
    p
}

// A folded leaf of verdigris under a crimped band. The lower half is the
// same relief, in shadow. The final two columns join the body of the rail.
const LEAF: &[u8] = b"\
    .............####.......\
    ...........##Gggo#......\
    .........##Ggco##.......\
    ........#Ggco##...###...\
    .......#Gco##...##Ggc#..\
    ......#Gco#gtv##Gggco#..\
    .....#Ggo#gvv#Ggco###...\
    ....#Ggo#gvv#gco##gg####\
    ...#Ggo#gvv#gco#o#Gg#Ggg\
    ..#Ggc#gvv#gc##vo#gc#cco\
    .#Ggc#ggg#g##ovt#Ggc####\
    #Gggc#gc#go#ovvt#Ggo#ttt";

pub(super) fn finial() -> Pixels {
    let mut p = Pixels::new(24);
    for (y, row) in LEAF.chunks_exact(24).enumerate() {
        for (x, part) in row.iter().copied().enumerate() {
            let (top, under) = match part {
                b'#' => (VOID, VOID),
                b'G' => (GLEAM, HONEY),
                b'g' => (HONEY, COPPER),
                b'c' => (COPPER, OXIDE),
                b'o' => (OXIDE, 0x392533),
                b'v' => (PATINA, 0x225a61),
                b't' => (JADE, SEA),
                _ => continue,
            };
            p.dot(x as i32, y as i32, top);
            p.dot(x as i32, 23 - y as i32, under);
        }
    }
    p.jewel(10, 11, 7, HONEY, OXIDE);
    p.jewel(10, 11, 5, JADE, SEA);
    for i in 0..4 {
        p.dot(10 - i, 7 + i, ICE);
        p.dot(10 + i, 15 - i, 0x0a4553);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet_center(p: &Pixels, cut: usize) {
        let n = p.side as usize;
        assert!(n > 2 * cut);
        assert_eq!(p.rgba.len(), n * n * 4);
        assert_eq!(p.rgba[3], 0);
        let center = (n / 2 * n + n / 2) * 4;
        let ink = &p.rgba[center..center + 4];
        assert_eq!(ink[3], 255);
        for row in p.rgba.chunks_exact(4 * n).skip(cut).take(n - 2 * cut) {
            assert!(
                row[4 * cut..4 * (n - cut)]
                    .chunks_exact(4)
                    .all(|c| c == ink)
            );
        }
    }

    #[test]
    fn atlas_indices_and_interior_slices_are_stable() {
        for (i, finish) in Finish::ALL.into_iter().enumerate() {
            assert_eq!(finish as usize, i);
            quiet_center(&finish.paint(), finish.corner() as usize);
        }
        quiet_center(&socket(), 4);
        for (stamp, side, height) in [
            (STUD, 11, 10),
            (SOCKET_PIN, 8, 8),
            (CLASP, 11, 11),
            (CRIMP, 14, 13),
            (COLLAR, 14, 14),
            (LEAF, 24, 12),
        ] {
            assert_eq!(stamp.len(), side * height);
        }
        assert_eq!(finial().rgba.len(), 24 * 24 * 4);
    }
}
