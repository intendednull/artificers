//! Salvaged copper and enamel fittings for the Lab's instruments.
//! Original pixel art by GPT-6.3 Astra. Licensed MIT OR Apache-2.0.

mod enamel;

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    ui::VisualBox,
};

pub(super) use enamel::Finish;

#[derive(Clone, Debug)]
pub(super) struct Metalwork {
    plates: [Handle<Image>; Finish::ALL.len()],
    /// A 24px bezel with a quiet 16px well for the rune.
    pub(super) socket: Handle<Image>,
    /// Left finial, 24px square. Mirror horizontally on the right.
    pub(super) end: Handle<Image>,
}

impl Metalwork {
    pub(super) fn load(images: &mut Assets<Image>) -> Self {
        let mut add = |pixels: enamel::Pixels| {
            let mut image = Image::new(
                Extent3d {
                    width: pixels.side,
                    height: pixels.side,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                pixels.rgba,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = ImageSampler::nearest();
            images.add(image)
        };
        Self {
            plates: Finish::ALL.map(|style| add(style.paint())),
            socket: add(enamel::socket()),
            end: add(enamel::finial()),
        }
    }

    /// Paint through the node's padding. The quiet center stretches, while the
    /// patterned edges repeat at native scale and the corner hardware stays fixed.
    pub(super) fn plate(&self, style: Finish) -> ImageNode {
        ImageNode::new(self.plates[style as usize].clone())
            .with_visual_box(VisualBox::BorderBox)
            .with_mode(NodeImageMode::Sliced(TextureSlicer {
                border: BorderRect::all(style.corner() as f32),
                sides_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
                ..default()
            }))
    }
}

// The same recessed plate as the spell line, on the screen camera.
impl super::theme::Theme {
    pub(crate) fn shot_plate(&self, size: Vec2) -> Sprite {
        Sprite {
            image: self.metal.plates[Finish::Inset as usize].clone(),
            custom_size: Some(size),
            image_mode: bevy::sprite::SpriteImageMode::Sliced(TextureSlicer {
                border: BorderRect::all(Finish::Inset.corner() as f32),
                sides_scale_mode: SliceScaleMode::Tile { stretch_value: 1.0 },
                ..default()
            }),
            ..default()
        }
    }
}
