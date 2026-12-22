//! One `Mesh2d` per effect layer instead of one `Sprite` per particle (P1-2, 2026-12-14).
//!
//! Bevy 0.20.1 draws every `Sprite` through `SpriteMeshPlugin`, which caches one
//! `SpriteMeshMaterial` per distinct `(color, custom_size, ...)` bucket key. A particle that fades
//! or shrinks has a new float colour/size every frame, so each frame it misses the cache and
//! creates a new material: a new 144-byte uniform buffer, a new bind group and its own draw call.
//! With ~2,800 pooled particle/ring sprites in Ultimate chaos that was ~100k GL buffer
//! create/delete cycles in 25 s and a permanent +33..39 MiB jump in WASM linear memory.
//!
//! A [`QuadBatch`] writes every quad of a layer into one mesh with per-vertex colour, drawn with
//! one shared, never-changing `ColorMaterial`: one entity, one material, one draw call per layer,
//! whatever the particle count. The quads look the same as the sprites did (same centre, size,
//! rotation, linear colour, alpha blend, texture and z layer); only the CPU/GPU bookkeeping goes.
//! Our own mesh has plain `Float32x2` UVs, so the Adreno compressed-UV bug (`sprite_fix.rs`) does
//! not apply.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::sprite_render::AlphaMode2d;

/// A layer of coloured (optionally textured) quads rebuilt every frame into one mesh.
pub struct QuadBatch {
    mesh: Handle<Mesh>,
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
    /// The mesh holds only the degenerate placeholder quad (nothing to draw).
    mesh_empty: bool,
}

/// Smallest padded size, in quads, of a non-empty layer.
const MIN_BUCKET: usize = 64;

/// UVs for the corners `(-x,-y)`, `(+x,-y)`, `(+x,+y)`, `(-x,+y)` with the image's top row at
/// the top of the quad (world y up), as a `Sprite` samples it.
const QUAD_UV: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

impl QuadBatch {
    /// Spawns the layer's entity at depth `z` (the z the per-particle sprites used).
    pub fn spawn(
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mats: &mut Assets<ColorMaterial>,
        texture: Option<Handle<Image>>,
        z: f32,
    ) -> Self {
        let mut b = Self {
            mesh: Handle::default(),
            pos: Vec::new(),
            uv: Vec::new(),
            col: Vec::new(),
            idx: Vec::new(),
            mesh_empty: true,
        };
        b.push_placeholder();
        let mesh = meshes.add(b.build_mesh());
        b.clear();
        let mat = mats.add(ColorMaterial {
            color: Color::WHITE,
            texture,
            alpha_mode: AlphaMode2d::Blend,
            ..default()
        });
        commands.spawn((
            Mesh2d(mesh.clone()),
            MeshMaterial2d(mat),
            Transform::from_xyz(0.0, 0.0, z),
            // The mesh's bounds change every frame; the batch spans the whole world anyway.
            NoFrustumCulling,
        ));
        b.mesh = mesh;
        b
    }

    /// The colour of every quad pushed since the last clear.
    #[cfg(test)]
    pub(crate) fn colors(&self) -> Vec<[f32; 4]> {
        self.col.iter().step_by(4).copied().collect()
    }

    pub fn clear(&mut self) {
        self.pos.clear();
        self.uv.clear();
        self.col.clear();
        self.idx.clear();
    }

    /// Adds a `size` quad centred on `center` (world units), rotated by `rot` radians about its
    /// centre. Later quads draw over earlier ones.
    pub fn push(&mut self, center: Vec2, size: Vec2, rot: f32, color: Color) {
        let base = self.pos.len() as u32;
        let h = size * 0.5;
        let (s, c) = if rot == 0.0 {
            (0.0, 1.0)
        } else {
            rot.sin_cos()
        };
        let mut corners = [[0.0f32; 3]; 4];
        for (dst, (dx, dy)) in
            corners
                .iter_mut()
                .zip([(-h.x, -h.y), (h.x, -h.y), (h.x, h.y), (-h.x, h.y)])
        {
            *dst = [center.x + dx * c - dy * s, center.y + dx * s + dy * c, 0.0];
        }
        self.pos.extend_from_slice(&corners);
        self.uv.extend_from_slice(&QUAD_UV);
        let linear = color.to_linear().to_f32_array();
        self.col.extend_from_slice(&[linear; 4]);
        self.idx
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// One zero-area, transparent quad: keeps the mesh valid (never zero vertices) while it
    /// draws nothing.
    fn push_placeholder(&mut self) {
        self.push(Vec2::ZERO, Vec2::ZERO, 0.0, Color::NONE);
    }

    fn build_mesh(&self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col.clone())
        .with_inserted_indices(Indices::U32(self.idx.clone()))
    }

    /// Uploads this frame's quads. An empty layer that was already empty touches nothing, so an
    /// idle layer costs no upload at all.
    pub fn commit(&mut self, meshes: &mut Assets<Mesh>) {
        self.commit_with_minimum(meshes, MIN_BUCKET);
    }

    /// Small layers such as projectile halos usually contain just one
    /// or two quads. Keep the particle layers' larger bucket unchanged.
    pub fn commit_small(&mut self, meshes: &mut Assets<Mesh>) {
        self.commit_with_minimum(meshes, 4);
    }

    fn commit_with_minimum(&mut self, meshes: &mut Assets<Mesh>, minimum: usize) {
        if self.idx.is_empty() {
            if self.mesh_empty {
                return;
            }
            self.push_placeholder();
            self.mesh_empty = true;
        } else {
            // Pad to a power-of-two quad count with zero-area quads (no pixels drawn) so the mesh
            // keeps the same size for most frames and Bevy's mesh allocator can rewrite it in
            // place instead of reallocating (a new GL buffer) whenever the particle count moves.
            let quads = self.pos.len() / 4;
            for _ in quads..quads.next_power_of_two().max(minimum) {
                self.push_placeholder();
            }
            self.mesh_empty = false;
        }
        let Some(mut m) = meshes.get_mut(&self.mesh) else {
            return;
        };
        if !self.write_into(&mut m) {
            *m = self.build_mesh();
        }
    }

    /// Copies the scratch buffers into the mesh's own, reusing their capacity. False when the
    /// mesh no longer has the expected layout (then the caller rebuilds it).
    fn write_into(&self, m: &mut Mesh) -> bool {
        macro_rules! copy_attr {
            ($id:expr, $variant:ident, $src:expr) => {
                match m.try_attribute_mut($id) {
                    Ok(VertexAttributeValues::$variant(v)) => {
                        v.clear();
                        v.extend_from_slice($src);
                    }
                    _ => return false,
                }
            };
        }
        copy_attr!(Mesh::ATTRIBUTE_POSITION, Float32x3, &self.pos);
        copy_attr!(Mesh::ATTRIBUTE_UV_0, Float32x2, &self.uv);
        copy_attr!(Mesh::ATTRIBUTE_COLOR, Float32x4, &self.col);
        match m.try_indices_mut() {
            Ok(Indices::U32(v)) => {
                v.clear();
                v.extend_from_slice(&self.idx);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<ColorMaterial>();
        app
    }

    fn spawn(app: &mut App, tex: bool) -> QuadBatch {
        let world = app.world_mut();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<ColorMaterial>>| {
                let mut commands = world.commands();
                let tex = tex.then(Handle::default);
                QuadBatch::spawn(&mut commands, &mut meshes, &mut mats, tex, 12.0)
            })
        })
    }

    fn positions(m: &Mesh) -> &[[f32; 3]] {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v,
            _ => panic!("positions"),
        }
    }

    #[test]
    fn one_entity_and_one_material_however_many_quads() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        app.world_mut().flush();
        for frame in 0..30 {
            b.clear();
            for i in 0..2_736 {
                let fade = (i + frame) as f32 / 3_000.0;
                b.push(
                    Vec2::new(i as f32, 0.0),
                    Vec2::splat(1.0 + fade),
                    0.0,
                    Color::srgba(1.0, 0.5, 0.2, fade),
                );
            }
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        }
        let w = app.world_mut();
        assert_eq!(w.resource::<Assets<ColorMaterial>>().len(), 1);
        assert_eq!(w.resource::<Assets<Mesh>>().len(), 1);
        assert_eq!(w.query::<&Mesh2d>().iter(w).count(), 1);
        let m = w.resource::<Assets<Mesh>>().get(&b.mesh).unwrap();
        // 2,736 quads padded to the 4,096 bucket.
        assert_eq!(positions(m).len(), 4_096 * 4);
        assert_eq!(m.indices().unwrap().len(), 4_096 * 6);
    }

    #[test]
    fn quad_matches_sprite_geometry_and_uvs() {
        let mut app = app();
        let mut b = spawn(&mut app, true);
        b.push(
            Vec2::new(10.0, 20.0),
            Vec2::new(4.0, 2.0),
            0.0,
            Color::WHITE,
        );
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        let meshes = app.world().resource::<Assets<Mesh>>();
        let m = meshes.get(&b.mesh).unwrap();
        // The real quad first; the rest is zero-area bucket padding.
        assert_eq!(
            &positions(m)[..4],
            &[
                [8.0, 19.0, 0.0],
                [12.0, 19.0, 0.0],
                [12.0, 21.0, 0.0],
                [8.0, 21.0, 0.0]
            ]
        );
        let Some(VertexAttributeValues::Float32x2(uv)) = m.attribute(Mesh::ATTRIBUTE_UV_0) else {
            panic!("uvs");
        };
        // Image top row (v = 0) on the quad's top edge (larger world y), as a Sprite draws it.
        assert_eq!(uv[2], [1.0, 0.0]);
        assert_eq!(uv[0], [0.0, 1.0]);
        // Counter-clockwise triangles (front faces under Mesh2d's back-face culling).
        let p = positions(m);
        let idx: Vec<usize> = match m.indices().unwrap() {
            Indices::U32(v) => v.iter().map(|&i| i as usize).collect(),
            Indices::U16(_) => panic!("u32"),
        };
        for t in idx[..6].chunks(3) {
            let (a, b2, c) = (p[t[0]], p[t[1]], p[t[2]]);
            let cross = (b2[0] - a[0]) * (c[1] - a[1]) - (b2[1] - a[1]) * (c[0] - a[0]);
            assert!(cross > 0.0, "triangle {t:?} is clockwise");
        }
    }

    #[test]
    fn vertex_count_holds_steady_while_the_quad_count_moves_within_a_bucket() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let mut sizes = Vec::new();
        for n in [70, 90, 128, 100, 65] {
            b.clear();
            for i in 0..n {
                b.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
            }
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
            let meshes = app.world().resource::<Assets<Mesh>>();
            sizes.push(positions(meshes.get(&b.mesh).unwrap()).len());
        }
        assert_eq!(sizes, vec![128 * 4; 5]);
        // The padding draws nothing: zero-area quads.
        let meshes = app.world().resource::<Assets<Mesh>>();
        let p = positions(meshes.get(&b.mesh).unwrap());
        assert!(p[65 * 4..].iter().all(|v| *v == [0.0, 0.0, 0.0]));
    }

    #[test]
    fn rotation_turns_about_the_centre() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        b.push(
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            Color::WHITE,
        );
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        let meshes = app.world().resource::<Assets<Mesh>>();
        let p = positions(meshes.get(&b.mesh).unwrap());
        // (-1, 0) rotated 90° is (0, -1).
        assert!(
            p[0][0].abs() < 1e-6 && (p[0][1] + 1.0).abs() < 1e-6,
            "{:?}",
            p[0]
        );
    }

    /// `Modified` events for `mesh` caused by `f`. Message buffers are rotated by hand first:
    /// under `MinimalPlugins` Bevy only rotates them after `FixedMain` runs.
    fn modified_by(app: &mut App, mesh: &Handle<Mesh>, f: impl FnOnce(&mut Assets<Mesh>)) -> usize {
        app.update();
        {
            let mut msgs = app.world_mut().resource_mut::<Messages<AssetEvent<Mesh>>>();
            msgs.update();
            msgs.update();
        }
        f(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        app.update();
        let id = mesh.id();
        app.world()
            .resource::<Messages<AssetEvent<Mesh>>>()
            .iter_current_update_messages()
            .filter(|e| matches!(e, AssetEvent::Modified { id: m } if *m == id))
            .count()
    }

    #[test]
    fn empty_layer_keeps_a_placeholder_and_stops_uploading() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let mesh = b.mesh.clone();
        let busy = modified_by(&mut app, &mesh, |m| {
            b.push(Vec2::ONE, Vec2::ONE, 0.0, Color::WHITE);
            b.commit(m);
        });
        assert_eq!(busy, 1, "a frame with quads uploads once");
        let emptied = modified_by(&mut app, &mesh, |m| {
            b.clear();
            b.commit(m);
        });
        assert_eq!(emptied, 1, "going empty uploads the placeholder once");
        {
            let meshes = app.world().resource::<Assets<Mesh>>();
            let m = meshes.get(&mesh).unwrap();
            assert_eq!(positions(m).len(), 4, "one degenerate placeholder quad");
            assert!(positions(m).iter().all(|v| *v == [0.0, 0.0, 0.0]));
        }
        let idle = modified_by(&mut app, &mesh, |m| {
            b.clear();
            b.commit(m);
        });
        assert_eq!(idle, 0, "an idle layer must not re-upload");
    }
}
