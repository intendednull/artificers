//! Workaround for a black-world / invisible-sprite bug on Qualcomm Adreno 650 under WebGL2 (P0,
//! 2026-12-12; Firefox and Chrome on Android).
//!
//! Bevy 0.20.1 draws every `Sprite` as a `Mesh2d` on one shared quad that `bevy_sprite_render`'s
//! `add_mesh` builds with `compressed_mesh(MeshCompressionArgs::regular())`: UVs become
//! `Unorm16x2` and the vertex shader unpacks them as `uv_min + uv_extent * compressed_uv`. On that
//! GPU the product comes out as 0, so every sprite samples only its corner texel (a flat colour, or
//! nothing when that texel is transparent). `Text2d`, `bevy_ui` and our own uncompressed `Mesh2d`s
//! are unaffected.
//!
//! The fix replaces the shared quad asset with the same geometry **uncompressed** (plain
//! `Float32x2` UVs), on every device; four vertices cost nothing. Every `Sprite` in the game is
//! repaired at once without touching the code that spawns them.

use bevy::asset::AssetEventSystems;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

pub struct SpriteQuadFixPlugin;

impl Plugin for SpriteQuadFixPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            uncompress_sprite_quads.before(AssetEventSystems),
        );
    }
}

/// The quad Bevy builds for sprites, before its `compressed_mesh` step.
pub fn uncompressed_sprite_quad() -> Mesh {
    Rectangle::from_size(Vec2::ONE)
        .mesh()
        .build()
        .with_removed_attribute(Mesh::ATTRIBUTE_NORMAL)
}

/// True when a mesh's UVs are anything but plain `Float32x2` (e.g. compressed `Unorm16x2`).
fn has_compressed_uvs(mesh: &Mesh) -> bool {
    mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        .is_some_and(|uv| !matches!(uv, VertexAttributeValues::Float32x2(_)))
}

/// Replaces every compressed quad a `Sprite` uses with the uncompressed one, once per mesh asset.
/// Bevy shares one quad between all sprites, so in practice this runs once.
fn uncompress_sprite_quads(
    sprites: Query<&Mesh2d, With<Sprite>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut checked: Local<Vec<AssetId<Mesh>>>,
) {
    for mesh2d in &sprites {
        let id = mesh2d.0.id();
        if checked.contains(&id) {
            continue;
        }
        let Some(mesh) = meshes.get(id) else {
            continue;
        };
        if has_compressed_uvs(mesh) {
            if let Err(e) = meshes.insert(id, uncompressed_sprite_quad()) {
                warn!("sprite_fix: could not replace the sprite quad: {e}");
                continue;
            }
            info!("sprite_fix: replaced the compressed sprite quad with an uncompressed one");
        }
        checked.push(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::MeshCompressionArgs;

    fn compressed_quad() -> Mesh {
        uncompressed_sprite_quad()
            .compressed_mesh(&MeshCompressionArgs::regular())
            .unwrap()
    }

    #[test]
    fn bevys_sprite_quad_is_compressed_and_ours_is_not() {
        assert!(has_compressed_uvs(&compressed_quad()));
        assert!(!has_compressed_uvs(&uncompressed_sprite_quad()));
    }

    #[test]
    fn sprite_quads_get_float32x2_uvs() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .add_plugins(SpriteQuadFixPlugin);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(compressed_quad());
        app.world_mut()
            .spawn((Sprite::default(), Mesh2d(handle.clone())));
        app.update();
        let meshes = app.world().resource::<Assets<Mesh>>();
        let mesh = meshes.get(&handle).expect("quad still exists");
        assert!(
            matches!(
                mesh.attribute(Mesh::ATTRIBUTE_UV_0),
                Some(VertexAttributeValues::Float32x2(_))
            ),
            "sprite quad UVs must be uncompressed Float32x2"
        );
        assert_eq!(mesh.count_vertices(), 4);
    }
}
