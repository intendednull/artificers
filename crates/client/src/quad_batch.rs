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
use std::sync::LazyLock;

/// A layer of coloured (optionally textured) quads rebuilt every frame into one mesh.
pub struct QuadBatch {
    /// Draws the layer; despawn it to end the layer.
    pub entity: Entity,
    mesh: Handle<Mesh>,
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
    /// Colours already converted: thousands of particles repeat a few of them in every frame.
    known: Box<[([f32; 3], [f32; 3]); KNOWN]>,
    /// The mesh holds only the degenerate placeholder quad (nothing to draw).
    mesh_empty: bool,
}

/// Converted colours that a layer remembers.
const KNOWN: usize = 256;

/// Smallest padded size, in quads, of a non-empty layer.
const MIN_BUCKET: usize = 64;

/// UVs for the corners `(-x,-y)`, `(+x,-y)`, `(+x,+y)`, `(-x,+y)` with the image's top row at
/// the top of the quad (world y up), as a `Sprite` samples it.
const QUAD_UV: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

/// Linear light for each byte of an sRGB channel, by Bevy's own conversion.
static LINEAR: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| Srgba::gamma_function(i as f32 / 255.0)));

/// The same as `Color::srgba_u8(r, g, b, a).to_linear()`, without its three calls to `powf`.
fn linear([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let t = &*LINEAR;
    let at = |c: u8| t[usize::from(c)];
    [at(r), at(g), at(b), f32::from(a) / 255.0]
}

/// Two triangles for each quad.
fn indices(quads: usize) -> Vec<u32> {
    (0..quads as u32)
        .flat_map(|q| [0, 1, 2, 0, 2, 3].map(|corner| q * 4 + corner))
        .collect()
}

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
            entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
            pos: Vec::new(),
            uv: Vec::new(),
            col: Vec::new(),
            known: Box::new([Default::default(); KNOWN]),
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
        let layer = commands.spawn((
            Mesh2d(mesh.clone()),
            MeshMaterial2d(mat),
            Transform::from_xyz(0.0, 0.0, z),
            // The mesh's bounds change every frame; the batch spans the whole world anyway.
            NoFrustumCulling,
        ));
        b.entity = layer.id();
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
    }

    /// Adds a `size` quad centred on `center` (world units), rotated by `rot` radians about its
    /// centre. Later quads draw over earlier ones.
    pub fn push(&mut self, center: Vec2, size: Vec2, rot: f32, color: Color) {
        let linear = match color {
            Color::Srgba(c) => {
                let srgb = [c.red, c.green, c.blue];
                let mixed = srgb.iter().fold(0u32, |h, v| {
                    (h ^ v.to_bits()).wrapping_mul(0x9E37_79B1).rotate_left(15)
                });
                let known = &mut self.known[mixed as usize % KNOWN];
                if known.0 != srgb {
                    let l = LinearRgba::from(c);
                    *known = (srgb, [l.red, l.green, l.blue]);
                }
                let [r, g, b] = known.1;
                [r, g, b, c.alpha]
            }
            _ => color.to_linear().to_f32_array(),
        };
        self.push_quad(center, size, rot, &QUAD_UV, linear);
    }

    /// Adds an upright quad in an 8-bit colour.
    pub fn push_rgba(&mut self, center: Vec2, size: Vec2, color: [u8; 4]) {
        self.push_quad(center, size, 0.0, &QUAD_UV, linear(color));
    }

    /// The same with the part `[left, top, right, bottom]` of the layer's texture.
    pub fn push_stamp(
        &mut self,
        center: Vec2,
        size: Vec2,
        [left, top, right, bottom]: [f32; 4],
        color: [u8; 4],
    ) {
        let uv = [[left, bottom], [right, bottom], [right, top], [left, top]];
        self.push_quad(center, size, 0.0, &uv, linear(color));
    }

    fn push_quad(
        &mut self,
        center: Vec2,
        size: Vec2,
        rot: f32,
        uv: &[[f32; 2]; 4],
        linear: [f32; 4],
    ) {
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
        self.uv.extend_from_slice(uv);
        self.col.extend_from_slice(&[linear; 4]);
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
        .with_inserted_indices(Indices::U32(indices(self.pos.len() / 4)))
    }

    /// Uploads this frame's quads. A layer with the same quads as last time touches nothing, so an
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
        if self.pos.is_empty() {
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
        if meshes.get(&self.mesh).is_some_and(|m| self.is_in(m)) {
            return;
        }
        let Some(mut m) = meshes.get_mut(&self.mesh) else {
            return;
        };
        if !self.write_into(&mut m) {
            *m = self.build_mesh();
        }
    }

    /// Whether the mesh holds exactly these quads already.
    fn is_in(&self, m: &Mesh) -> bool {
        use VertexAttributeValues::{Float32x2, Float32x3, Float32x4};
        matches!(m.attribute(Mesh::ATTRIBUTE_POSITION), Some(Float32x3(v)) if *v == self.pos)
            && matches!(m.attribute(Mesh::ATTRIBUTE_COLOR), Some(Float32x4(v)) if *v == self.col)
            && matches!(m.attribute(Mesh::ATTRIBUTE_UV_0), Some(Float32x2(v)) if *v == self.uv)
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
            // They depend only on the number of quads.
            Ok(Indices::U32(v)) => {
                if v.len() != self.pos.len() / 4 * 6 {
                    *v = indices(self.pos.len() / 4);
                }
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
    fn a_layer_with_the_same_quads_as_last_time_is_not_uploaded_again() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let mesh = b.mesh.clone();
        let frame = |b: &mut QuadBatch, app: &mut App, x: f32, uv: f32, blue: u8| {
            modified_by(app, &mesh, |m| {
                b.clear();
                b.push_rgba(Vec2::new(x, 1.0), Vec2::ONE, [1, 2, blue, 255]);
                b.push_stamp(Vec2::ONE, Vec2::ONE, [0.0, 0.0, uv, 1.0], [9; 4]);
                b.commit(m);
            })
        };
        assert_eq!(frame(&mut b, &mut app, 1.0, 0.5, 3), 1);
        assert_eq!(frame(&mut b, &mut app, 1.0, 0.5, 3), 0, "nothing changed");
        assert_eq!(frame(&mut b, &mut app, 2.0, 0.5, 3), 1, "a quad moved");
        assert_eq!(frame(&mut b, &mut app, 2.0, 0.25, 3), 1, "another stamp");
        assert_eq!(frame(&mut b, &mut app, 2.0, 0.25, 4), 1, "another colour");
    }

    #[test]
    fn colours_are_the_ones_bevy_computes() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        for i in 0..=255u8 {
            let [r, g, blue, a] = [i, 255 - i, i / 2, i];
            b.clear();
            b.push_rgba(Vec2::ZERO, Vec2::ONE, [r, g, blue, a]);
            // Twice each: the second takes the remembered colour, and only the alpha is new.
            for alpha in [a, 255 - a] {
                b.push(
                    Vec2::ZERO,
                    Vec2::ONE,
                    0.0,
                    Color::srgba_u8(r, g, blue, alpha),
                );
            }
            let want = |alpha| {
                Color::srgba_u8(r, g, blue, alpha)
                    .to_linear()
                    .to_f32_array()
            };
            assert_eq!(b.colors(), [want(a), want(a), want(255 - a)]);
        }
    }

    #[test]
    fn remembered_colours_are_right_when_they_share_a_place() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let colour = |i: u32| {
            let part = |k: u32| ((i * k) % 1_009) as f32 / 1_008.0;
            Color::srgba(part(7), part(31), part(113), part(3))
        };
        for i in (0..3_000).chain((0..3_000).rev().step_by(7)) {
            b.clear();
            b.push(Vec2::ZERO, Vec2::ONE, 0.0, colour(i));
            assert_eq!(b.colors(), [colour(i).to_linear().to_f32_array()], "{i}");
        }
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
