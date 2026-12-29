//! Presentation IDs for the material that moves with each cloud cell.
//! Keep in sync with gas.wesl. Uninfused vapor uses the identity of its channel.
use bevy::math::Vec2;

#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Flavor {
    #[default]
    Plain,
    Acid,
    Slime,
    Hex,
    Electricity,
    Oil,
    Powder,
    Brimstone,
    Water,
    Flux,
    Fire,
    Lava,
    Ice,
    Snow,
}

const NEUTRAL: usize = 0;
const STEAM: usize = 1;
const BRINE: usize = 2;
const ETHER: usize = 3;
const MIASMA: usize = 4;
const FLAME: usize = 5;

/// The up to eight neighbours of a cell in a row-major grid.
fn around(i: usize, width: usize, len: usize, mut visit: impl FnMut(usize)) {
    let (x, y) = (i % width, i / width);
    for yy in y.saturating_sub(1)..=(y + 1).min(len / width - 1) {
        for xx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
            let j = yy * width + xx;
            if j != i {
                visit(j);
            }
        }
    }
}

/// The position hash of `gas.wesl`.
pub(crate) fn hash2(ix: i32, iy: i32) -> f32 {
    let mut h = (ix as u32)
        .wrapping_mul(747_796_405)
        .wrapping_add((iy as u32).wrapping_mul(2_891_336_453))
        .wrapping_add(1_442_695_041);
    h = ((h >> ((h >> 28) + 4)) ^ h).wrapping_mul(277_803_737);
    h ^= h >> 22;
    (h & 0xffff) as f32 / 65536.0
}

impl Flavor {
    pub(crate) fn named(name: &str) -> Self {
        match name {
            "Acid" => Self::Acid,
            "Slime" => Self::Slime,
            "HexOoze" => Self::Hex,
            "Electricity" => Self::Electricity,
            "Oil" => Self::Oil,
            "Gunpowder" => Self::Powder,
            "Brimstone" => Self::Brimstone,
            "Water" => Self::Water,
            "ArcaneFlux" => Self::Flux,
            "Fire" => Self::Fire,
            "Lava" => Self::Lava,
            "Ice" => Self::Ice,
            "Snow" => Self::Snow,
            _ => Self::Plain,
        }
    }

    /// The simulation labels the dominant plume, and drifting gas runs ahead of
    /// that label. Carry the nearest Element's look through the rest of its own
    /// connected cloud, so no part falls back to the look of its channel.
    pub(crate) fn field(tables: &sim::Tables, gas: &sim::GasSnapshot) -> Vec<Self> {
        let mut palette = [Self::Plain; 256];
        for (slot, m) in palette.iter_mut().zip(&tables.materials) {
            *slot = Self::named(&m.name);
        }
        let n = gas.flavor.len();
        let channels = [
            &gas.neutral[..n],
            &gas.steam[..n],
            &gas.brine[..n],
            &gas.ether[..n],
            &gas.miasma[..n],
            &gas.flame[..n],
        ];
        // Density and channel of the thickest gas in each cell.
        let mut dense = vec![(0, 0); n];
        let mut out = vec![Self::Plain; n];
        let mut cloud = Vec::new();
        let mut unnamed = false;
        for i in 0..n {
            let here = channels.map(|field| field[i]);
            if here == [0; 6] {
                out[i] = palette[usize::from(gas.flavor[i])];
                continue;
            }
            let mut most = (0, 0);
            for (c, &amount) in here.iter().enumerate() {
                if amount > most.0 {
                    most = (amount, c);
                }
            }
            // The converted fraction of a dense cloud can overtake the
            // remaining source before its moving residue is exhausted.
            // Tie goes to the typed source. A trace never retints the plume.
            let mut tone = palette[usize::from(gas.flavor[i])];
            let leads = |c: usize| here.iter().enumerate().all(|(k, &d)| k == c || d < here[c]);
            if here[STEAM] == most.0 && (tone == Self::Plain || leads(STEAM)) {
                tone = Self::Water;
            } else if tone != Self::Plain && tone != Self::Lava && leads(FLAME) {
                tone = Self::Fire;
            }
            unnamed |= tone == Self::Plain;
            dense[i] = most;
            out[i] = tone;
            cloud.push(i);
        }
        let width = usize::from(gas.w);
        if unnamed {
            Self::spread(&mut out, &dense, &channels, &cloud, width);
            for &i in &cloud {
                if out[i] == Self::Plain {
                    out[i] = match dense[i].1 {
                        MIASMA => Self::Oil,
                        FLAME => Self::Fire,
                        _ => Self::Plain,
                    };
                }
            }
        }
        Self::rim(&mut out, &dense, &cloud, width);
        out
    }

    /// The look of each gas in each cell on its own: neutral, brine, miasma and
    /// flame. Several gases can share a cell that is named for the thickest, and
    /// the others must not fall back to the color of their channel. Each takes
    /// the look of the nearest cloud it is connected to.
    pub(crate) fn layers(tables: &sim::Tables, gas: &sim::GasSnapshot) -> Vec<[Self; 4]> {
        let looks = Self::field(tables, gas);
        let mut out = vec![[Self::Plain; 4]; looks.len()];
        let layers = [
            (NEUTRAL, &gas.neutral),
            (BRINE, &gas.brine),
            (MIASMA, &gas.miasma),
            (FLAME, &gas.flame),
        ];
        let mut queue = Vec::new();
        for (layer, (channel, amount)) in layers.into_iter().enumerate() {
            queue.clear();
            for (i, look) in looks.iter().enumerate() {
                if look.channel() == Some(channel) {
                    out[i][layer] = *look;
                    if amount[i] > 0 {
                        queue.push(i);
                    }
                }
            }
            let mut next = 0;
            while next < queue.len() {
                let i = queue[next];
                next += 1;
                let look = out[i][layer];
                around(i, usize::from(gas.w), looks.len(), |j| {
                    // Smoke with no look of its own stays white beside frost.
                    let smoke = channel == NEUTRAL && looks[j] == Self::Plain;
                    if out[j][layer] != Self::Plain || smoke {
                        return;
                    }
                    // The renderer blends density into the next cell as well.
                    out[j][layer] = look;
                    if amount[j] > 0 {
                        queue.push(j);
                    }
                });
            }
        }
        out
    }

    /// This look in the byte that `gas.wesl` reads. Each layer has its own bits.
    pub(crate) fn bits(self) -> u8 {
        match self {
            Self::Plain | Self::Water | Self::Flux | Self::Fire => 0,
            Self::Acid => 1,
            Self::Slime => 2,
            Self::Hex => 3,
            Self::Electricity => 4,
            Self::Oil => 1 << 3,
            Self::Powder => 2 << 3,
            Self::Brimstone => 3 << 3,
            Self::Ice => 1 << 5,
            Self::Snow => 2 << 5,
            Self::Lava => 1 << 7,
        }
    }

    /// The channel whose density draws this look.
    fn channel(self) -> Option<usize> {
        Some(match self {
            Self::Plain => return None,
            Self::Ice | Self::Snow => NEUTRAL,
            Self::Water => STEAM,
            Self::Acid | Self::Slime | Self::Hex | Self::Electricity => BRINE,
            Self::Flux => ETHER,
            Self::Oil | Self::Powder | Self::Brimstone => MIASMA,
            Self::Fire | Self::Lava => FLAME,
        })
    }

    /// Breadth first from every labelled cell, so a cell takes the nearest
    /// label. Each step stays inside one channel's gas.
    fn spread(
        out: &mut [Self],
        dense: &[(u16, usize)],
        channels: &[&[u16]; 6],
        cloud: &[usize],
        width: usize,
    ) {
        // An uninfused cast shares the neutral channel with Ice and Snow. It has
        // no label to defend it, so a passing frost cloud must not claim it all.
        const NEUTRAL_REACH: u8 = 12;
        let mut queue: Vec<(usize, u8)> = cloud
            .iter()
            .filter(|&&i| out[i].channel().is_some_and(|c| channels[c][i] > 0))
            .map(|&i| (i, 0))
            .collect();
        let mut next = 0;
        while next < queue.len() {
            let (i, steps) = queue[next];
            next += 1;
            let tone = out[i];
            let Some(c) = tone.channel() else { continue };
            if c == NEUTRAL && steps >= NEUTRAL_REACH {
                continue;
            }
            around(i, width, out.len(), |j| {
                if out[j] == Self::Plain && dense[j].0 > 0 && dense[j].1 == c {
                    out[j] = tone;
                    queue.push((j, steps.saturating_add(1)));
                }
            });
        }
    }

    /// The renderer blends density into the empty cell beside a cloud. Name that
    /// cell too, or the cloud keeps a thin border in its channel's color.
    fn rim(out: &mut [Self], dense: &[(u16, usize)], cloud: &[usize], width: usize) {
        let mut best = vec![0; out.len()];
        for &i in cloud {
            let (tone, amount) = (out[i], dense[i].0);
            around(i, width, out.len(), |j| {
                if dense[j].0 == 0 && amount > best[j] && (best[j] > 0 || out[j] == Self::Plain) {
                    best[j] = amount;
                    out[j] = tone;
                }
            });
        }
    }

    /// One mark carried by the cloud: the offset from its center, then its
    /// radius. The position hash scatters them, sizes them from half to full and
    /// leaves about a third of the places empty. Every property belongs to its
    /// place, so a mark never pulses or pops.
    fn mark(flow: Vec2) -> Option<(Vec2, f32)> {
        let row = flow.y.floor();
        let at = Vec2::new(flow.x + row * 0.38, flow.y);
        let seed = hash2(at.x.floor() as i32, row as i32);
        let radius = 0.18 + 0.18 * (seed * 7.).fract();
        let spread = Vec2::new((seed * 41.).fract(), (seed * 237.).fract()) * 2. - Vec2::ONE;
        let p = at - at.floor() - Vec2::splat(0.5) - spread * (0.43 - radius);
        (seed >= 0.33).then_some((p.abs(), radius))
    }

    fn bubble(flow: Vec2, distance: impl Fn(Vec2) -> f32) -> f32 {
        Self::mark(flow).map_or(0., |(p, radius)| {
            (1. - (distance(p) - radius).abs() / 0.075).clamp(0., 1.)
        })
    }

    fn star(flow: Vec2) -> f32 {
        Self::mark(flow).map_or(0., |(p, radius)| {
            (1. - p.min_element() / 0.10).clamp(0., 1.)
                * (1.5 - (p.x + p.y) / (radius * 0.95)).clamp(0., 1.)
        })
    }

    /// Short jagged arcs, two places long.
    fn bolt(flow: Vec2) -> f32 {
        let row = flow.y.floor();
        let along = flow.x * 0.5 + row * 0.38;
        let seed = hash2(along.floor() as i32, row as i32);
        if seed < 0.33 {
            return 0.;
        }
        let x = along * 2.;
        let zig = ((x - x.floor() - 0.5).abs() - 0.25) * 0.9;
        let zig = if (seed * 7.).fract() > 0.5 { zig } else { -zig };
        let y = flow.y - row - 0.5 - 0.2 * ((seed * 41.).fract() * 2. - 1.);
        (1. - (y - zig).abs() / 0.10).clamp(0., 1.)
    }

    /// The billow shading supplies the underlying volume. Marks use the
    /// same flow coordinates as the plume, so they follow its moving folds.
    pub(crate) fn shade(
        self,
        base: [f32; 3],
        alpha: f32,
        uv: Vec2,
        flow: Vec2,
        fine: f32,
        time: f32,
    ) -> [f32; 3] {
        if self == Self::Plain {
            return base;
        }
        let light = base[0].max(base[1]).max(base[2]);
        let tile = uv + Vec2::new(time * 0.14, time * 0.16);
        let v = (tile - tile.floor() - Vec2::splat(0.5)).abs();
        // Marks go when the cloud behind them goes.
        let body = ((alpha - 0.15) / 0.55).clamp(0., 1.);
        let fade = body * body * (3. - 2. * body);
        let rim = |dist: f32, width: f32| (1. - dist.abs() / width).clamp(0., 1.);
        let tone = |rgb: [f32; 3]| rgb.map(|c| c * light);
        let (color, mark, amount) = match self {
            Self::Plain => return base,
            Self::Acid => (base, [0.93, 1., 0.24], rim(fine - 0.78, 0.055) * 0.58),
            Self::Slime => {
                let ring = Self::bubble(flow, |p| p.length());
                (tone([0.14, 0.68, 0.42]), [0.86, 0.55, 1.], ring * 0.90)
            }
            Self::Hex => (
                tone([1.10, 0.12, 0.73]),
                [1., 0.76, 1.],
                Self::bubble(flow, |p| p.x + p.y),
            ),
            Self::Electricity => {
                let bolt = Self::bolt(flow);
                (tone([0.18, 0.50, 1.10]), [0.92, 1., 1.], bolt)
            }
            Self::Oil => (
                tone([0.52, 0.32, 0.86]),
                [0.36, 0.80, 0.82],
                rim(fine - 0.5, 0.07) * 0.72,
            ),
            Self::Powder => (
                tone([0.60, 0.40, 0.35]),
                [1., 0.65, 0.16],
                Self::mark(flow).map_or(0., |(p, radius)| rim(p.x + p.y, radius)),
            ),
            Self::Brimstone => (
                tone([1., 0.90, 0.13]),
                [0.43, 0.29, 0.08],
                Self::mark(flow).map_or(0., |(p, radius)| {
                    let ends = ((radius - p.max_element()) / 0.09).clamp(0., 1.);
                    rim(p.x - p.y, 0.095) * ends * 0.85
                }),
            ),
            Self::Water => {
                // Three rising wisps per tile, the usual sign for steam.
                let (p, q) = ((tile.x * 3.).rem_euclid(1.), tile.y.rem_euclid(1.));
                let wave = p - 0.5 + 0.17 * (std::f32::consts::TAU * q).sin();
                (
                    base,
                    [0.30, 0.55, 0.78],
                    rim(wave, 0.20) * rim(v.y, 0.44) * 0.80,
                )
            }
            Self::Flux => (base, [0.98, 0.78, 1.], Self::star(flow)),
            Self::Fire => return base,
            Self::Lava => (
                [base[0] * 0.95, base[1] * 0.36, base[2] * 0.48],
                [1., 0.56, 0.04],
                rim(fine - 0.45, 0.055),
            ),
            Self::Ice => (
                tone([0.31, 0.85, 1.]),
                [0.90, 1., 1.],
                Self::bubble(flow, |p| p.x + p.y) * 0.89,
            ),
            Self::Snow => (tone([0.78, 0.76, 1.]), [1., 1., 1.], Self::star(flow)),
        };
        std::array::from_fn(|i| color[i] + (mark[i] - color[i]) * amount * fade)
    }
}
