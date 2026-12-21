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

    /// Diffusion can carry physical density one cell past a discrete
    /// material label. Extend only a matching gas family into that fringe.
    pub(crate) fn field(tables: &sim::Tables, gas: &sim::GasSnapshot) -> Vec<Self> {
        let mut palette = [Self::Plain; 256];
        for (slot, m) in palette.iter_mut().zip(&tables.materials) {
            *slot = Self::named(&m.name);
        }
        let width = usize::from(gas.w);
        let height = usize::from(gas.h);
        let mut out = Vec::with_capacity(gas.flavor.len());
        for (i, &mat) in gas.flavor.iter().enumerate() {
            let mut tone = palette[usize::from(mat)];
            // The converted fraction of a dense cloud can overtake the
            // remaining source before its moving residue is exhausted.
            // Tie goes to the typed source. A trace never retints the plume.
            let dominant = gas.steam[i]
                .max(gas.miasma[i])
                .max(gas.neutral[i])
                .max(gas.flame[i])
                .max(gas.ether[i])
                .max(gas.brine[i]);
            if dominant > 0
                && gas.steam[i] == dominant
                && (tone == Self::Plain
                    || dominant
                        > gas.brine[i]
                            .max(gas.miasma[i])
                            .max(gas.neutral[i])
                            .max(gas.flame[i])
                            .max(gas.ether[i]))
            {
                tone = Self::Water;
            } else if gas.flame[i]
                > gas.brine[i]
                    .max(gas.miasma[i])
                    .max(gas.neutral[i])
                    .max(gas.steam[i])
                    .max(gas.ether[i])
                && tone != Self::Lava
            {
                tone = Self::Fire;
            }
            if tone == Self::Plain && (gas.brine[i] > 0 || gas.miasma[i] > 0) {
                let (x, y) = (i % width, i / width);
                let mut best = 0;
                for yy in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for xx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let j = yy * width + xx;
                        let candidate = palette[usize::from(gas.flavor[j])];
                        let weight = match candidate {
                            Self::Acid | Self::Slime | Self::Hex | Self::Electricity
                                if gas.brine[i] > 0 =>
                            {
                                gas.brine[j]
                            }
                            Self::Oil | Self::Powder | Self::Brimstone if gas.miasma[i] > 0 => {
                                gas.miasma[j]
                            }
                            _ => 0,
                        };
                        if weight > best {
                            best = weight;
                            tone = candidate;
                        }
                    }
                }
            }
            if tone == Self::Plain && dominant > 0 && gas.miasma[i] == dominant {
                tone = Self::Oil;
            }
            out.push(tone);
        }
        out
    }

    /// The billow shading supplies the underlying volume. Marks use the
    /// same flow coordinates as the plume, so they follow its moving folds.
    pub(crate) fn shade(self, base: [f32; 3], uv: Vec2, fine: f32, time: f32) -> [f32; 3] {
        if self == Self::Plain {
            return base;
        }
        let light = base[0].max(base[1]).max(base[2]);
        let tile = uv + Vec2::new(time * 0.14, time * 0.16);
        let v = (tile - tile.floor() - Vec2::splat(0.5)).abs();
        let diamond = v.x + v.y;
        let cross = v.x.min(v.y);
        let rim = |dist: f32, width: f32| (1. - dist.abs() / width).clamp(0., 1.);
        let tone = |rgb: [f32; 3]| rgb.map(|c| c * light);
        let (color, mark, amount) = match self {
            Self::Plain => return base,
            Self::Acid => (base, [0.93, 1., 0.24], rim(fine - 0.78, 0.055) * 0.58),
            Self::Slime => {
                let ring = rim(v.length() - 0.30, 0.09);
                (tone([0.13, 1.05, 0.80]), [0.74, 1., 0.83], ring * 0.83)
            }
            Self::Hex => (
                tone([1.10, 0.12, 0.73]),
                [1., 0.76, 1.],
                rim(diamond - 0.32, 0.09),
            ),
            Self::Electricity => {
                let bolt = rim(v.y - 0.45 * v.x, 0.105);
                (tone([0.38, 0.42, 1.10]), [0.94, 1., 0.52], bolt)
            }
            Self::Oil => (base, [1., 0.86, 0.30], rim(fine - 0.5, 0.05) * 0.32),
            Self::Powder => (
                tone([0.60, 0.40, 0.35]),
                [1., 0.65, 0.16],
                rim(diamond, 0.25),
            ),
            Self::Brimstone => (
                tone([1., 0.90, 0.13]),
                [1., 1., 0.62],
                rim(v.x - v.y, 0.095) * 0.63,
            ),
            Self::Water => (base, [1., 0.96, 0.86], rim(fine - 0.68, 0.075) * 0.26),
            Self::Flux => (base, [0.7, 1., 1.], rim(cross, 0.07) * rim(diamond, 0.45)),
            Self::Fire => return base,
            Self::Lava => (
                [base[0] * 0.95, base[1] * 0.36, base[2] * 0.48],
                [1., 0.56, 0.04],
                rim(fine - 0.45, 0.055),
            ),
            Self::Ice => (
                tone([0.31, 0.85, 1.]),
                [0.90, 1., 1.],
                rim(diamond - 0.40, 0.10) * 0.89,
            ),
            Self::Snow => (
                tone([0.78, 0.76, 1.]),
                [1., 1., 1.],
                rim(cross, 0.11) * rim(diamond, 0.52),
            ),
        };
        std::array::from_fn(|i| color[i] + (mark[i] - color[i]) * amount)
    }
}
