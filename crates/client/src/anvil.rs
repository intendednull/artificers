//! Client-side 16×16 Anvil pixel-painter texture rasterizer & cache (`Items-2`).
//!
//! Renders the live `16×16` editable grid (with a subtle transparency checkerboard) and a crisp
//! alpha-transparent preview texture shared by the `1×` / `2×` / `4×` preview boxes inside
//! `modal.anvil`. Both textures use `ImageSampler::nearest()` so every pixel stays razor-sharp.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use content::items::{ITEM_HEIGHT, ITEM_PIXEL_COUNT, ITEM_WIDTH};
use content::pixel::{CustomPalette, resolve_pixel};
use ui::{UiModel, UiSnapshot};

/// Registers the Anvil texture cache resource.
pub struct AnvilPlugin;

impl Plugin for AnvilPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AnvilTextures>();
    }
}

/// Nearest-sampled `16×16` textures for `modal.anvil` (`canvas.anvil.grid` and live previews).
#[derive(Resource, Default)]
pub struct AnvilTextures {
    grid: Option<Handle<Image>>,
    preview: Option<Handle<Image>>,
    key: Option<(u32, [u8; ITEM_PIXEL_COUNT], CustomPalette)>,
}

impl AnvilTextures {
    /// Editable `16×16` canvas texture (subtle checkerboard on transparent pixels).
    pub fn grid_handle(&self) -> Option<Handle<Image>> {
        self.grid.clone()
    }

    /// Alpha-transparent `16×16` icon texture for live `1×` / `2×` / `4×` previews.
    pub fn preview_handle(&self) -> Option<Handle<Image>> {
        self.preview.clone()
    }

    /// Updates textures when `modal.anvil` is open and its pixel buffer or custom palette changed.
    /// Returns `true` when a handle was newly allocated so `ui_view::sync` rebuilds the UI tree.
    pub fn update(
        &mut self,
        model: &UiModel,
        snap: &UiSnapshot,
        images: &mut Assets<Image>,
    ) -> bool {
        let open = snap.open_modals.iter().any(|m| m.as_str() == "modal.anvil");
        if !open {
            return false;
        }
        let st = model.anvil_state();
        let key = (st.rev, st.pixels, st.custom);
        if self.key.as_ref() == Some(&key) && self.grid.is_some() && self.preview.is_some() {
            return false;
        }
        self.key = Some(key);
        let grid_rgba = rasterize_anvil_rgba(&st.pixels, &st.custom, true);
        let preview_rgba = rasterize_anvil_rgba(&st.pixels, &st.custom, false);
        let mut created = false;
        created |= put_image(
            &mut self.grid,
            images,
            ITEM_WIDTH as u32,
            ITEM_HEIGHT as u32,
            grid_rgba,
        );
        created |= put_image(
            &mut self.preview,
            images,
            ITEM_WIDTH as u32,
            ITEM_HEIGHT as u32,
            preview_rgba,
        );
        created
    }
}

/// Converts a `16×16` Codec-1 indexed buffer (`0..=31`) into `Rgba8UnormSrgb` bytes.
/// When `checker` is `true`, transparent (`0`) pixels draw a dark slate drafting checkerboard.
pub fn rasterize_anvil_rgba(
    pixels: &[u8; ITEM_PIXEL_COUNT],
    custom: &CustomPalette,
    checker: bool,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(ITEM_PIXEL_COUNT * 4);
    for (i, &idx) in pixels.iter().enumerate() {
        let rgba = match resolve_pixel(idx, custom) {
            Some([r, g, b]) => [r, g, b, 255],
            None if checker => {
                let x = i % ITEM_WIDTH;
                let y = i / ITEM_WIDTH;
                if (x + y).is_multiple_of(2) {
                    [0x1C, 0x20, 0x2E, 255]
                } else {
                    [0x13, 0x16, 0x22, 255]
                }
            }
            None => [0, 0, 0, 0],
        };
        out.extend_from_slice(&rgba);
    }
    out
}

fn put_image(
    slot: &mut Option<Handle<Image>>,
    images: &mut Assets<Image>,
    w: u32,
    h: u32,
    px: Vec<u8>,
) -> bool {
    if let Some(hd) = slot
        && let Some(mut img) = images.get_mut(hd.id())
        && img.width() == w
        && img.height() == h
    {
        img.data = Some(px);
        return false;
    }
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    *slot = Some(images.add(img));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::pixel::{CURATED_PALETTE, CUSTOM_SLOT_START};

    #[test]
    fn rasterizer_maps_transparent_curated_and_custom_pixels() {
        let mut pixels = [0u8; ITEM_PIXEL_COUNT];
        pixels[0] = 0; // transparent
        pixels[1] = 16; // curated Forge Ember
        pixels[2] = CUSTOM_SLOT_START + 3; // custom slot 3
        let mut custom = [[0u8; 3]; 7];
        custom[3] = [0x11, 0x22, 0x33];

        let preview = rasterize_anvil_rgba(&pixels, &custom, false);
        assert_eq!(preview.len(), ITEM_PIXEL_COUNT * 4);
        assert_eq!(&preview[0..4], &[0, 0, 0, 0]);
        let ember = CURATED_PALETTE[15];
        assert_eq!(&preview[4..8], &[ember[0], ember[1], ember[2], 255]);
        assert_eq!(&preview[8..12], &[0x11, 0x22, 0x33, 255]);

        let grid = rasterize_anvil_rgba(&pixels, &custom, true);
        assert_eq!(grid[3], 255, "checkerboard pixel is opaque");
        assert_eq!(&grid[4..8], &[ember[0], ember[1], ember[2], 255]);
        assert_eq!(&grid[8..12], &[0x11, 0x22, 0x33, 255]);
    }
}
