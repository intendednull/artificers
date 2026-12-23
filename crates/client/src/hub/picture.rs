//! Practice's picture in the browser: decoded by the page (`picture.js`), so the game file needs no
//! picture reader, and copied straight into its texture.
use std::cell::RefCell;

use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::{asset::RenderAssetUsages, image::ImageSampler};
use wasm_bindgen::prelude::*;
use web_sys::ImageBitmap;
use wgpu_types::{
    CopyExternalImageDestInfo, CopyExternalImageSourceInfo, ExternalImageSource, Origin2d,
    Origin3d, PredefinedColorSpace, TextureAspect,
};

#[wasm_bindgen(module = "/src/hub/picture.js")]
extern "C" {
    fn picture_load(arrived: JsValue, failed: JsValue);
}

thread_local! {
    /// Decoded, and not yet an image of the game.
    static ARRIVED: RefCell<Option<ImageBitmap>> = const { RefCell::new(None) };
    /// An image of the game whose texture is still empty.
    static WAITING: RefCell<Option<(AssetId<Image>, ImageBitmap)>> = const { RefCell::new(None) };
    /// Handed over, but the graphics side reads it only at the end of that frame.
    static HANDED_OVER: RefCell<Option<ImageBitmap>> = const { RefCell::new(None) };
}

#[derive(Resource)]
struct Picture(Handle<Image>);

/// The picture's place. It holds no image until the download has arrived, or for good if it failed.
pub(super) fn plate(images: &mut Assets<Image>, commands: &mut Commands) -> Handle<Image> {
    let handle = images.reserve_handle();
    commands.insert_resource(Picture(handle.clone()));
    let arrived = Closure::once_into_js(|b: ImageBitmap| ARRIVED.set(Some(b)));
    let failed = Closure::once_into_js(|why: String| error!("the Lab's picture: {why}"));
    picture_load(arrived, failed);
    handle
}

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, arrive);
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(Render, copy.in_set(RenderSystems::PrepareResources));
    }
}

/// Makes an image without pixels. This frame's [`copy`] fills its texture before anything draws it.
fn arrive(
    place: Option<Res<Picture>>,
    mut images: ResMut<Assets<Image>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let Some((place, bitmap)) = place.and_then(|p| Some((p, ARRIVED.take()?))) else {
        return;
    };
    let size = Extent3d {
        width: bitmap.width(),
        height: bitmap.height(),
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    if images.insert(place.0.id(), image).is_ok() {
        WAITING.set(Some((place.0.id(), bitmap)));
    }
}

fn copy(
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if let Some(bitmap) = HANDED_OVER.take() {
        bitmap.close();
    }
    WAITING.with_borrow_mut(|waiting| {
        let Some(image) = waiting.as_ref().and_then(|(id, _)| images.get(*id)) else {
            return;
        };
        let Some((_, bitmap)) = waiting.take() else {
            return;
        };
        queue.copy_external_image_to_texture(
            &CopyExternalImageSourceInfo {
                source: ExternalImageSource::ImageBitmap(bitmap.clone()),
                origin: Origin2d::ZERO,
                flip_y: false,
            },
            CopyExternalImageDestInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
                color_space: PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            image.texture_descriptor.size,
        );
        HANDED_OVER.set(Some(bitmap));
    });
}
