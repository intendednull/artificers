//! Screen-space labels for the world's half-second hits. Process sim ticks
//! individually even when several arrived in one frame.
use super::*;
use crate::damage::SIGNS;

#[derive(Default)]
pub(super) struct Labels {
    tick: u32,
    elapsed: u32,
    rows: Vec<Row>,
}

struct Row {
    victim: ArtificerId,
    tick: u32,
    at: Vec2,
    age: f32,
    total: u32,
    kinds: u8,
    ko: bool,
    dirty: bool,
    sprite: Option<Entity>,
}

impl Labels {
    pub fn clear(&mut self, mut remove: impl FnMut(Entity)) {
        self.elapsed = 0;
        for row in self.rows.drain(..) {
            if let Some(e) = row.sprite {
                remove(e);
            }
        }
    }

    fn collect(&mut self, clock: &SimClock, juice: bool) {
        for (stats, events) in &clock.frame_ticks {
            // While aiming the world clock stops, but walking through hazards still hurts.
            if stats.damage_tick || self.elapsed >= sim::DAMAGE_TICK {
                self.tick = self.tick.wrapping_add(1);
                self.elapsed = 0;
            }
            self.elapsed += 1;
            for event in events {
                match *event {
                    // Action begins on the next step, with its own walking clock.
                    SimEvent::PhaseChanged {
                        phase: TurnPhase::Action,
                        ..
                    } => self.elapsed = sim::DAMAGE_TICK,
                    SimEvent::Damage {
                        artificer,
                        amount,
                        kind,
                        at,
                        ticked: true,
                        ..
                    } if amount > 0 && juice => {
                        let row = if let Some(row) =
                            self.rows.iter_mut().find(|r| r.victim == artificer)
                        {
                            row
                        } else {
                            self.rows.push(Row {
                                victim: artificer,
                                tick: self.tick,
                                at: px(at),
                                age: 0.,
                                total: 0,
                                kinds: 0,
                                ko: false,
                                dirty: true,
                                sprite: None,
                            });
                            self.rows.last_mut().unwrap()
                        };
                        // A new tick replaces the amount in place. Only a second hit
                        // within this same tick adds to the visible number.
                        let previous = (row.total, row.kinds, row.ko);
                        if row.tick != self.tick {
                            row.tick = self.tick;
                            row.total = 0;
                            row.kinds = 0;
                            row.ko = false;
                        }
                        // A stronger hit of the same kind is already just the difference.
                        row.total += u32::from(amount);
                        row.kinds |= kind_bit(kind);
                        row.at = px(at);
                        row.age = 0.;
                        row.dirty |= previous != (row.total, row.kinds, row.ko);
                    }
                    SimEvent::Knockout { artificer, .. }
                        if events.iter().rev().find_map(|e| match e {
                            SimEvent::Damage {
                                artificer: a,
                                ticked,
                                ..
                            } if *a == artificer => Some(*ticked),
                            _ => None,
                        }) == Some(true) =>
                    {
                        if let Some(row) = self
                            .rows
                            .iter_mut()
                            .rev()
                            .find(|r| r.victim == artificer && r.tick == self.tick)
                        {
                            row.ko = true;
                            row.dirty = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

// Use the fuse digits, so labels stay pixel sharp even at whole-arena zoom.
impl Row {
    fn dimensions(&self) -> (usize, usize) {
        let digits = 4 * (self.total.ilog10() as usize + 2 + if self.ko { 4 } else { 0 }) - 1;
        let count = self.kinds.count_ones() as usize;
        if count > 1 {
            ((8 * count - 1).max(digits) + 4, 17)
        } else {
            (digits + 13, 11)
        }
    }
    fn image(&self) -> Image {
        let signs: Vec<_> = SIGNS
            .iter()
            .filter(|s| self.kinds & kind_bit(s.kind) != 0)
            .collect();
        let label = format!("-{}{}", self.total, if self.ko { " KO!" } else { "" });
        let digits = 4 * label.len() - 1;
        let mixed = signs.len() > 1;
        let icons = 8 * signs.len() - 1;
        let (w, h) = self.dimensions();
        let mut pixels = vec![0u8; 4 * w * h];
        let mut put = |x: usize, y: usize, ink: [u8; 4]| {
            let offset = 4 * (y * w + x);
            pixels[offset..offset + 4].copy_from_slice(&ink);
        };
        for y in 0..h {
            for x in 0..w {
                let edge = x == 0 || x == w - 1;
                let rim = y == 0 || y == h - 1;
                if edge && rim {
                    continue;
                }
                put(
                    x,
                    y,
                    if rim || edge {
                        [139, 102, 56, 255]
                    } else {
                        [10, 12, 16, 255]
                    },
                );
            }
        }
        for (i, sign) in signs.iter().enumerate() {
            sign.pixels(|x, y, c| {
                put(
                    x + 8 * i + if mixed { (w - icons) / 2 } else { 2 },
                    y + if mixed { 8 } else { 2 },
                    c,
                )
            });
        }
        let [r, g, b] = if mixed { [255, 241, 209] } else { signs[0].rgb };
        for (i, c) in label.bytes().enumerate() {
            let rows = match c {
                b'0'..=b'9' => crate::fuse::DIGITS[usize::from(c - b'0')],
                b'-' => [0, 0, 7, 0, 0],
                b'K' => [5, 5, 6, 5, 5],
                b'O' => [7, 5, 5, 5, 7],
                b'!' => [2, 2, 2, 0, 2],
                _ => continue,
            };
            for (y, row) in rows.into_iter().enumerate() {
                for x in 0..3 {
                    if row & (4 >> x) != 0 {
                        put(
                            x + 4 * i + if mixed { (w - digits) / 2 } else { 11 },
                            y + if mixed { 2 } else { 3 },
                            if self.ko && i >= label.len() - 3 {
                                [255, 125, 116, 255]
                            } else {
                                [r, g, b, 255]
                            },
                        );
                    }
                }
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::nearest();
        image
    }
}

/// Prefer the space above the YOU marker, then above the first-cast hint.
/// Use the space below the feet near the ceiling or under a busy HUD.
fn place(
    start: Vec2,
    size: Vec2,
    view: Vec2,
    ppc: f32,
    age: f32,
    underfoot: bool,
    occupied: &[Rect],
) -> Option<(Vec2, Rect)> {
    let edge = ((view.x - size.x) * 0.5).max(0.);
    let x = start.x.clamp(-edge, edge);
    let above = start.y + 42. * ppc + (age - 0.5).max(0.) * 32. + size.y * 0.5;
    let gap = if underfoot {
        footing::clearance(ppc) + 4.
    } else {
        18. * ppc
    };
    let below = start.y - gap - size.y * 0.5;
    for (base, dir) in [(above, 1.), (below, -1.)] {
        for step in 0..5 {
            let dy = step as f32 * (size.y + 4.);
            let center = Vec2::new(x, base + dir * dy).round();
            let rect = Rect::from_center_size(center, size + Vec2::splat(3.));
            if rect.max.y < view.y * 0.5 - 42.
                && rect.min.y > -view.y * 0.5 + 54.
                && occupied.iter().all(|r| r.intersect(rect).is_empty())
            {
                return Some((center, rect));
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    mut commands: Commands,
    mut j: ResMut<Juice>,
    clock: Res<SimClock>,
    cfg: Res<Config>,
    actors: Res<Actors>,
    rig: Res<CameraRig>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: Query<(&mut Sprite, &mut Transform)>,
    frames: Query<
        (&bevy::ui::ComputedNode, &bevy::ui::UiGlobalTransform),
        With<crate::ui_view::roster::Frame>,
    >,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    // The cast hint rectangle lives on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
) {
    j.damage.collect(&clock, cfg.fx.juice);
    if j.damage.rows.is_empty() {
        return;
    }
    let screen = |at| (cell_to_world(at, actors.size) - rig.center) * rig.ppc;
    let mut occupied: Vec<_> = actors
        .artificers
        .iter()
        .filter(|a| a.alive)
        .map(|a| {
            Rect::from_center_size(
                screen(px(a.pos)) + Vec2::Y * 10. * rig.ppc,
                Vec2::new(24., 48.) * rig.ppc,
            )
        })
        .collect();
    let scale = window.single().map_or(1., Window::scale_factor);
    let mut panels = crate::ui_view::roster::frames(frames.iter(), scale);
    if let Some((_, hint)) = crate::cast_hint::said() {
        panels.push(hint);
    }
    occupied.extend(crate::respawn_pick::on_screen(
        &panels,
        rig.view,
        Vec2::ZERO,
    ));
    let plates = j.plates();
    occupied.extend(&plates);
    // Reserve the direct hits' moving faces, especially their larger KO text.
    for f in &j.floaters {
        if let (Some(at), Some((_, total, _))) = (f.anchor, f.number) {
            let k = (f.age / f.max).min(1.);
            let ppc = rig.ppc.max(1.);
            let center = screen(at)
                + Vec2::new(
                    f.vel_x * (1. - (1. - k).powi(2)),
                    f32::from(j.tune.number_rise_px) * ppc * 1.65 * damage_rise_curve(k),
                );
            let height =
                f32::from(j.tune.number_px) * ppc * 1.28 * damage_pop_scale(f.pop, f.base_scale);
            // Where a plate has moved it.
            let size = leader::number_size(total, f.ko, height);
            let center = leader::beside(center, size, rig.view, &plates);
            occupied.push(Rect::from_center_size(
                center,
                Vec2::new(if f.ko { 5. } else { 2.5 }, 1.) * height,
            ));
        }
    }
    let tick = j.damage.tick;
    j.damage.rows.retain_mut(|row| {
        row.age += time.delta_secs().min(0.05);
        let life = if row.ko { 1.35 } else { 0.75 };
        if row.age >= life {
            if let Some(e) = row.sprite.take() {
                commands.entity(e).despawn();
            }
            return row.tick == tick;
        }
        let scale = if rig.view.y >= 600. { 3. } else { 2. };
        let (w, h) = row.dimensions();
        let size = Vec2::new(w as f32, h as f32) * scale;
        // Follow a moving victim until the hit fades. A KO belongs to
        // the place where it happened, even after a quick respawn.
        if !row.ko
            && let Some(a) = actors
                .artificers
                .iter()
                .find(|a| a.alive && a.id == row.victim)
        {
            row.at = px(a.pos);
        }
        let start = screen(row.at);
        if (start.abs() - rig.view * 0.5).max_element() > 0. {
            if let Some(e) = row.sprite.take() {
                commands.entity(e).despawn();
            }
            return true;
        }
        let underfoot = footing::aiming(&actors).is_some_and(|(a, _)| a.id == row.victim);
        let chosen = place(
            start, size, rig.view, rig.ppc, row.age, underfoot, &occupied,
        );
        let Some((center, rect)) = chosen else {
            if let Some(e) = row.sprite.take() {
                commands.entity(e).despawn();
            }
            return true;
        };
        occupied.push(rect);
        let transform =
            Transform::from_translation(center.extend(Z_TEXT - 1.)).with_scale(Vec3::splat(scale));
        if let Some(e) = row.sprite
            && let Ok((mut sprite, mut tf)) = sprites.get_mut(e)
        {
            if row.dirty {
                sprite.image = images.add(row.image());
            }
            sprite.color = Color::WHITE.with_alpha(((life - row.age) / 0.16).min(1.));
            *tf = transform;
        } else {
            row.sprite = Some(
                commands
                    .spawn((
                        Sprite::from_image(images.add(row.image())),
                        transform,
                        RenderLayers::layer(SCREEN_LAYER),
                    ))
                    .id(),
            );
        }
        row.dirty = false;
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damage_keeps_the_first_cast_hint_and_adjacent_players_clear() {
        for (width, height, x, y) in [(844., 390., 206., 211.), (667., 375., 118., 206.)] {
            let view = Vec2::new(width, height);
            let start = Vec2::new(x - width / 2., height / 2. - y);
            let size = Vec2::new(86., 34.);
            let hint = Rect::from_center_size(start + Vec2::Y * 66., Vec2::new(172., 48.));
            let body = Rect::from_center_size(start + Vec2::Y * 10., Vec2::new(64., 48.));
            let (_, one) = place(start, size, view, 1., 0.12, false, &[body, hint]).unwrap();
            let (_, two) = place(
                start + Vec2::X * 16.,
                size,
                view,
                1.,
                0.12,
                false,
                &[body, hint, one],
            )
            .unwrap();
            assert!(one.intersect(two).is_empty());
            for r in [one, two] {
                assert!(r.intersect(hint).is_empty() && r.intersect(body).is_empty());
            }
        }
    }

    #[test]
    fn phone_damage_below_the_cast_hint_clears_the_paused_boots() {
        let view = Vec2::new(667., 375.);
        let at = Vec2::new(118. - view.x / 2., view.y / 2. - 206.);
        let hint = Rect::from_center_size(at + Vec2::Y * 66., Vec2::new(172., 48.));
        let roster = Rect::new(-333., 72., -178., 188.);
        let (_, label) = place(
            at,
            Vec2::new(40., 22.),
            view,
            1.,
            0.1,
            true,
            &[hint, roster],
        )
        .unwrap();
        assert!(label.max.y < at.y - footing::clearance(1.));
        assert!(label.min.y > view.y / 2. - 266.);
    }

    #[test]
    fn type_deltas_stack_by_victim_and_sim_tick_only() {
        let mut labels = Labels::default();
        let mut clock = SimClock::default();
        let hit = |id, kind, amount, ticked| SimEvent::Damage {
            artificer: ArtificerId(id),
            kind,
            amount,
            ticked,
            at: Px { x: 0, y: 0 },
            by: None,
            cause: sim::DamageCause::Blast,
        };
        use DamageKind::*;
        clock.frame_ticks.push((
            default(),
            vec![
                hit(0, Burn, 3, true),
                hit(0, Blast, 18, false),
                hit(1, Burn, 2, true),
            ],
        ));
        labels.collect(&clock, true);
        assert_eq!(labels.rows.len(), 2);
        assert_eq!(labels.rows[0].total, 3);
        assert_eq!(labels.rows[0].image().height(), 11);
        let mut next = sim::TickStats::default();
        next.damage_tick = true;
        clock.frame_ticks = vec![(
            default(),
            vec![hit(0, Burn, 5, true), hit(0, Shock, 10, true)],
        )];
        labels.collect(&clock, true);
        assert_eq!(labels.rows.len(), 2);
        assert_eq!(labels.rows[0].total, 18);
        assert_eq!(labels.rows[0].kinds, kind_bit(Burn) | kind_bit(Shock));
        assert_eq!(labels.rows[0].image().height(), 17);
        let old = Entity::PLACEHOLDER;
        labels.rows[0].sprite = Some(old);
        clock.frame_ticks = vec![(next, vec![hit(0, Burn, 1, true)]); 5];
        labels.collect(&clock, true);
        assert_eq!(labels.rows.len(), 2);
        assert_eq!(labels.rows[0].total, 1);
        assert_eq!(labels.rows[0].kinds, kind_bit(Burn));
        assert_eq!(labels.rows[0].sprite, Some(old));
        clock.frame_ticks = vec![(default(), vec![]); sim::DAMAGE_TICK as usize - 1];
        clock.frame_ticks.push((
            default(),
            vec![
                hit(0, Blast, 30, true),
                hit(0, Burn, 8, true),
                hit(0, Corrode, 4, true),
                hit(0, Shock, 10, true),
                hit(0, Choke, 4, true),
                SimEvent::Knockout {
                    artificer: ArtificerId(0),
                    at: Px { x: 0, y: 0 },
                },
            ],
        ));
        labels.collect(&clock, true);
        assert_eq!(labels.rows.len(), 2);
        let five = &labels.rows[0];
        assert!(five.ko);
        assert_eq!(five.total, 56);
        assert_eq!(five.kinds.count_ones(), 5);
        assert_eq!(five.image().width(), 43);
    }
}
