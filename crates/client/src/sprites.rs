//! Wizards and projectiles mirrored from the sim views (tech §2.8 Sprites, UA §1.4).
//!
//! Placeholder art until the Pixel Wardrobe skins: a procedural 16×20 occultist (wide-brim
//! hat, charcoal cloak, 2 px bright eyes) with the mandatory 1 px player rim outline baked in
//! the seat's `render.ron` `player_colors` entry, a team pip above the hat, a staff that
//! follows the aim on the active wizard with a glowing 2×2 tip tinted by the selected wand,
//! and 5×5 high-contrast projectile cores with a dark ink rim.
//!
//! Sprites sit on whole cells: one world unit is one cell and positions are integer pixels.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sim::view::Facing;
use sim::{BodyId, WizardId};

use crate::game::{Actors, GameSet, cell_to_world};
use crate::input::LocalInput;
use crate::palette::hex;
use crate::scene::GameData;

/// Wizard art incl. the 1 px rim margin on every side.
const WIZ_W: u32 = 18;
const WIZ_H: u32 = 22;
const Z_WIZARD: f32 = 10.0;
const Z_PROJECTILE: f32 = 11.0;

/// Wand tip glow per wand slot until wands carry an element colour for the client
/// (placeholder: fire, lightning, acid, arcane).
pub const WAND_TIPS: [&str; 4] = ["#FF8C24", "#7DF2FF", "#80FF33", "#D99BFF"];

#[derive(Resource)]
struct SpriteArt {
    /// One wizard image per player colour.
    wizards: Vec<Handle<Image>>,
    staff: Handle<Image>,
    tip: Handle<Image>,
    pip: Handle<Image>,
    projectile: Handle<Image>,
    player_colors: Vec<Color>,
}

#[derive(Component)]
struct WizardSprite(WizardId);
#[derive(Component)]
struct StaffPivot;
#[derive(Component)]
struct StaffTip;
#[derive(Component)]
struct ProjectileSprite(BodyId);

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_art).add_systems(
            Update,
            (sync_wizards, sync_projectiles).in_set(GameSet::Sprites),
        );
    }
}

fn image(w: u32, h: u32, px: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

fn rgba(c: &str) -> [u8; 4] {
    let [r, g, b] = hex(c);
    [r, g, b, 255]
}

/// The occultist silhouette (16×20 inside a 1 px margin), rim-outlined in `rim`.
fn wizard_pixels(rim: [u8; 4]) -> Vec<u8> {
    let (w, h) = (WIZ_W as i32, WIZ_H as i32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut set = |x: i32, y: i32, c: [u8; 4]| {
        let i = ((y * w + x) * 4) as usize;
        px[i..i + 4].copy_from_slice(&c);
    };
    let hat = rgba("#12151E");
    let band = rgba("#2B3042");
    let face = rgba("#0B0C11");
    let eye = rgba("#FFD059");
    let cloak = rgba("#1A1E2B");
    let fold = rgba("#12151E");
    let edge = rgba("#2B3042");
    // Body rows in silhouette space (16×20), offset by the 1 px margin.
    let body = |set: &mut dyn FnMut(i32, i32, [u8; 4]), x0: i32, x1: i32, y: i32, c: [u8; 4]| {
        for x in x0..=x1 {
            set(x + 1, y + 1, c);
        }
    };
    // Pointed crown, then the wide noir brim.
    for (y, (x0, x1)) in [(7, 8), (6, 8), (6, 9), (5, 9), (5, 10)].iter().enumerate() {
        body(&mut set, *x0, *x1, y as i32, hat);
    }
    body(&mut set, 5, 10, 4, band); // hat band
    body(&mut set, 1, 14, 5, hat); // brim
    // Shadowed face with two bright eyes.
    for y in 6..9 {
        body(&mut set, 5, 10, y, face);
    }
    body(&mut set, 6, 6, 7, eye);
    body(&mut set, 9, 9, 7, eye);
    // Trench-cut cloak widening to the hem.
    for y in 9..20 {
        let spread = (y - 9) / 3;
        let (x0, x1) = (4 - spread, 11 + spread);
        body(&mut set, x0, x1, y, cloak);
        body(&mut set, x0, x0, y, edge);
        if y > 11 {
            body(&mut set, 7, 8, y, fold); // centre fold
        }
    }
    // 1 px player rim around every opaque pixel (4-neighbourhood).
    let opaque = |px: &[u8], x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && px[((y * w + x) * 4 + 3) as usize] == 255
    };
    let snapshot = px.clone();
    for y in 0..h {
        for x in 0..w {
            if !opaque(&snapshot, x, y)
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| opaque(&snapshot, x + dx, y + dy))
            {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&rim);
            }
        }
    }
    px
}

fn make_art(mut commands: Commands, data: Res<GameData>, mut images: ResMut<Assets<Image>>) {
    let colors = &data.present.render.player_colors;
    let wizards = colors
        .iter()
        .map(|c| images.add(image(WIZ_W, WIZ_H, wizard_pixels(rgba(c)))))
        .collect();
    // Staff: 1×9 wood shaft (pivot at the hand), drawn along +x; highlight tone so it reads.
    let staff = images.add(image(9, 1, rgba("#805536").repeat(9)));
    let tip = images.add(image(2, 2, [255u8; 4].repeat(4)));
    let pip = images.add(image(3, 3, [255u8; 4].repeat(9)));
    // Projectile: white core, hot-yellow ring, dark ink rim.
    let mut proj = Vec::with_capacity(5 * 5 * 4);
    for y in 0..5i32 {
        for x in 0..5i32 {
            let d = (x - 2).abs().max((y - 2).abs());
            let corner = (x - 2).abs() == 2 && (y - 2).abs() == 2;
            proj.extend_from_slice(&match (d, corner) {
                (_, true) => [0, 0, 0, 0],
                (0, _) => rgba("#FFFFFF"),
                (1, _) => rgba("#FFF07A"),
                _ => rgba("#090A0F"),
            });
        }
    }
    let projectile = images.add(image(5, 5, proj));
    commands.insert_resource(SpriteArt {
        wizards,
        staff,
        tip,
        pip,
        projectile,
        player_colors: colors
            .iter()
            .map(|c| crate::palette::hex_color(c))
            .collect(),
    });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync_wizards(
    mut commands: Commands,
    art: Option<Res<SpriteArt>>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    mut wizards: Query<(
        Entity,
        &WizardSprite,
        &mut Transform,
        &mut Sprite,
        &mut Visibility,
        &Children,
    )>,
    mut staffs: Query<
        (&mut Transform, &mut Visibility),
        (With<StaffPivot>, Without<WizardSprite>, Without<StaffTip>),
    >,
    mut tips: Query<&mut Sprite, (With<StaffTip>, Without<WizardSprite>)>,
    children: Query<&Children, With<StaffPivot>>,
) {
    let Some(art) = art else {
        return;
    };
    let pick = |v: &[Handle<Image>], i: usize| v[i % v.len().max(1)].clone();
    let color = |i: usize| {
        art.player_colors
            .get(i % art.player_colors.len().max(1))
            .copied()
            .unwrap_or(Color::WHITE)
    };
    // Spawn missing wizards.
    for w in &actors.wizards {
        if wizards.iter().any(|(_, s, ..)| s.0 == w.id) {
            continue;
        }
        let seat = usize::from(w.seat.map_or(w.team.0, |s| s.0));
        commands
            .spawn((
                WizardSprite(w.id),
                Sprite::from_image(pick(&art.wizards, seat)),
                Transform::from_xyz(0.0, 0.0, Z_WIZARD),
                Visibility::Visible,
            ))
            .with_children(|p| {
                // Team pip above the hat.
                p.spawn((
                    Sprite {
                        image: art.pip.clone(),
                        color: color(usize::from(w.team.0)),
                        ..default()
                    },
                    Transform::from_xyz(0.0, 14.0, 0.2),
                ));
                // Staff from the hand, rotated by the aim.
                p.spawn((
                    StaffPivot,
                    Transform::from_xyz(0.0, -2.0, -0.1),
                    Visibility::Hidden,
                ))
                .with_children(|s| {
                    s.spawn((
                        Sprite::from_image(art.staff.clone()),
                        Transform::from_xyz(4.5, 0.0, 0.0),
                    ));
                    s.spawn((
                        StaffTip,
                        Sprite::from_image(art.tip.clone()),
                        Transform::from_xyz(9.0, 0.0, 0.1),
                    ));
                });
            });
    }
    let active = actors.active().map(|w| w.id);
    for (entity, ws, mut tf, mut sprite, mut vis, kids) in &mut wizards {
        let Some(w) = actors.wizards.iter().find(|w| w.id == ws.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        *vis = if w.alive {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        // Hitbox centre (8×14) → art centre: the art's feet line up with the hitbox bottom.
        let feet_y = w.pos.y as f32 + 7.0;
        let centre = Vec2::new(w.pos.x as f32, feet_y - (WIZ_H as f32 - 1.0) / 2.0);
        let p = cell_to_world(centre, actors.size);
        tf.translation = Vec3::new(p.x.round(), p.y.round(), Z_WIZARD);
        let is_active = active == Some(w.id);
        let facing_left = if is_active {
            input.aim_dir.x < 0.0
        } else {
            w.facing == Facing::Left
        };
        sprite.flip_x = facing_left;
        for kid in kids.iter() {
            let Ok((mut stf, mut svis)) = staffs.get_mut(kid) else {
                continue;
            };
            *svis = if is_active {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            stf.rotation = Quat::from_rotation_z(input.aim_dir.to_angle());
            if let Ok(tip_kids) = children.get(kid) {
                for t in tip_kids.iter() {
                    if let Ok(mut tip) = tips.get_mut(t) {
                        let [r, g, b] = hex(WAND_TIPS[usize::from(input.wand) % 4]);
                        // Charging brightens the tip.
                        let k = 1.0 + input.charge().unwrap_or(0.0) * 1.5;
                        tip.color = Color::srgb_u8(r, g, b).mix(&Color::WHITE, (k - 1.0) / 3.0);
                    }
                }
            }
        }
    }
}

fn sync_projectiles(
    mut commands: Commands,
    art: Option<Res<SpriteArt>>,
    actors: Res<Actors>,
    mut sprites: Query<(Entity, &ProjectileSprite, &mut Transform)>,
) {
    let Some(art) = art else {
        return;
    };
    for b in &actors.bodies {
        if !sprites.iter().any(|(_, s, _)| s.0 == b.id) {
            commands.spawn((
                ProjectileSprite(b.id),
                Sprite::from_image(art.projectile.clone()),
                Transform::from_xyz(0.0, 0.0, Z_PROJECTILE),
            ));
        }
    }
    for (e, ps, mut tf) in &mut sprites {
        match actors.bodies.iter().find(|b| b.id == ps.0) {
            Some(b) => {
                let p = cell_to_world(Vec2::new(b.pos.x as f32, b.pos.y as f32), actors.size);
                tf.translation = Vec3::new(p.x.round(), p.y.round(), Z_PROJECTILE);
            }
            None => commands.entity(e).despawn(),
        }
    }
}
