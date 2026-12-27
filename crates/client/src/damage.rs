//! Original 7×7 damage signs by GPT-6.3 Astra (MIT OR Apache-2.0).
//! One silhouette and ink per world damage kind, at every zoom.
use bevy::prelude::*;
use sim::DamageKind::{self, *};

#[derive(Clone, Copy)]
pub struct Sign {
    pub kind: DamageKind,
    pub name: &'static str,
    pub rgb: [u8; 3],
    pub rows: [u8; 7],
}

pub const SIGNS: [Sign; 5] = [
    Sign {
        kind: Blast,
        name: "Blast",
        rgb: [255, 219, 105],
        rows: [
            0b1001001, 0b0101010, 0b0011100, 0b1111111, 0b0011100, 0b0101010, 0b1001001,
        ],
    },
    Sign {
        kind: Burn,
        name: "Burn",
        rgb: [255, 139, 84],
        rows: [
            0b0001000, 0b0011000, 0b0011101, 0b1011111, 0b1110111, 0b1100011, 0b0111110,
        ],
    },
    Sign {
        kind: Corrode,
        name: "Corrode",
        rgb: [173, 246, 81],
        rows: [
            0b0010000, 0b0111000, 0b0111010, 0b0010111, 0b0000010, 0b1101101, 0b1111111,
        ],
    },
    Sign {
        kind: Shock,
        name: "Shock",
        rgb: [104, 229, 255],
        rows: [
            0b0001110, 0b0011100, 0b0111000, 0b1111111, 0b0001110, 0b0011100, 0b0110000,
        ],
    },
    Sign {
        kind: Choke,
        name: "Choke",
        rgb: [231, 158, 255],
        rows: [
            0b0011100, 0b0111110, 0b1111111, 0b1111111, 0b0000000, 0b0010110, 0b0101100,
        ],
    },
];

impl Sign {
    pub fn color(self) -> Color {
        let [r, g, b] = self.rgb;
        Color::srgb_u8(r, g, b)
    }
    pub fn pixels(self, mut plot: impl FnMut(usize, usize, [u8; 4])) {
        let [r, g, b] = self.rgb;
        for (y, row) in self.rows.into_iter().enumerate() {
            for x in 0..7 {
                if row & (64 >> x) != 0 {
                    plot(x, y, [r, g, b, 255]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_inks_and_silhouettes_on_slate() {
        for (i, s) in SIGNS.iter().enumerate() {
            assert_eq!(format!("{:?}", s.kind), s.name);
            assert!(
                SIGNS[..i]
                    .iter()
                    .all(|o| o.rows != s.rows && o.rgb != s.rgb && o.kind != s.kind)
            );
        }
    }

    /// Machado, Oliveira & Fernandes (2009), severity 1.0, linear RGB.
    /// Report projected sRGB inks and contrast against both painted surfaces.
    #[test]
    fn damage_contrast() {
        for (mode, matrix) in [
            ("original", [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
            (
                "protan",
                [
                    [0.152286, 1.052583, -0.204868],
                    [0.114503, 0.786281, 0.099216],
                    [-0.003882, -0.048116, 1.051998],
                ],
            ),
            (
                "deutan",
                [
                    [0.367322, 0.860646, -0.227968],
                    [0.280085, 0.672501, 0.047413],
                    [-0.011820, 0.042940, 0.968881],
                ],
            ),
            (
                "tritan",
                [
                    [1.255528, -0.076749, -0.178779],
                    [-0.078411, 0.930809, 0.147602],
                    [0.004733, 0.691367, 0.303900],
                ],
            ),
        ] {
            let project = |c: Color| {
                matrix.map(|row| {
                    Vec3::from_array(row)
                        .dot(c.to_linear().to_vec3())
                        .clamp(0., 1.)
                })
            };
            let luma =
                |c| Vec3::from_array(project(c)).dot(Vec3::new(0.2126, 0.7152, 0.0722)) + 0.05;
            for sign in SIGNS {
                let [r, g, b] = project(sign.color()).map(|x| {
                    let y = if x <= 0.0031308 {
                        12.92 * x
                    } else {
                        1.055 * x.powf(1. / 2.4) - 0.055
                    };
                    (y * 255.).round() as u8
                });
                let fg = luma(sign.color());
                let slate = fg / luma(Color::srgb_u8(28, 35, 44));
                let ink = fg / luma(Color::srgb_u8(10, 12, 16));
                println!(
                    "damage ink {mode} {} #{r:02X}{g:02X}{b:02X} slate {slate:.2} ink {ink:.2}",
                    sign.name
                );
                assert!(slate >= 4.5 && ink >= 4.5);
            }
        }
    }
}
