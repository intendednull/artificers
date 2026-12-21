//! Same-frame render targets: what a camera or a material is pointed at this frame draws this
//! frame.
//!
//! Zooming, the respawn pick view, a resized window and a new map all swap the textures the
//! world passes draw into and read from. Bevy 0.20 leaves two gaps in such a frame, and each
//! showed for one frame:
//!
//! - It does not order a [`Material2d`]'s preparation after its images'. A material bound to an
//!   image made this frame could be prepared first, which drops its bind group until the next
//!   frame. The composite then drew nothing: a black arena. [`after_images`] adds the order.
//! - `camera_system` hears of a new target image's size a frame late, unless the camera's
//!   projection changed. [`retarget`] marks it, so the view has the new size at once instead of
//!   the old zoom for a frame.

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::erased_render_asset::prepare_erased_assets;
use bevy::render::render_asset::prepare_assets;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp};
use bevy::sprite_render::Material2d;

/// Prepares `M`'s materials after the frame's images.
pub(crate) fn after_images<M: Material2d>(app: &mut App)
where
    M::Data: PartialEq + Eq + std::hash::Hash + Clone,
{
    // No renderer in unit tests.
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    // Both systems are Bevy's, so an empty one between them carries the order.
    render.add_systems(
        Render,
        images_prepared
            .after(prepare_assets::<GpuImage>)
            .before(prepare_erased_assets::<MeshMaterial2d<M>>),
    );
}

fn images_prepared() {}

/// Points a camera at `image` and has its size read this frame.
pub(crate) fn retarget(
    target: &mut RenderTarget,
    projection: &mut Mut<Projection>,
    image: Handle<Image>,
) {
    *target = RenderTarget::Image(image.into());
    projection.set_changed();
}
