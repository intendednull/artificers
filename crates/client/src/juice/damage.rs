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
                    SimEvent::Damage {
                        artificer,
                        amount,
                        kind,
                        at,
                        ticked: true,
                        ..
                    } if amount > 0 && juice => {
                        let row = if let Some(row) = self
                            .rows
                            .iter_mut()
                            .find(|r| r.victim == artificer && r.tick == self.tick)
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
                        // A stronger hit of the same kind is already just the difference.
                        row.total += u32::from(amount);
                        row.kinds |= kind_bit(kind);
                        row.at = px(at);
                        row.age = 0.;
                        row.dirty = true;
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
) {
    // Picture fixture only. Hold a single group at each living player's position.
    if actors.match_generation>0 && j.damage.rows.is_empty() && !actors.artificers.is_empty() {
        let mut fixture=SimClock::default();
        let mut events=Vec::new();
        for (i,a) in actors.artificers.iter().enumerate() {
            for (s,amount) in SIGNS.iter().zip([30,8,4,10,4]).take(if i==0{5}else{1}){
                events.push(SimEvent::Damage{artificer:a.id,at:a.pos,amount,kind:s.kind,cause:sim::DamageCause::Blast,by:None,ticked:true});
            }
            if i==1 {events.push(SimEvent::Knockout{artificer:a.id,at:a.pos});}
        }
        fixture.frame_ticks.push((default(),events));
        j.damage.collect(&fixture,true);
    }
    for row in &mut j.damage.rows{
        row.age=0.12;
        if let Some(a)=actors.artificers.iter().find(|a|a.id==row.victim){row.at=px(a.pos);}
    }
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
        let start = screen(row.at);
        let lift = 42. * rig.ppc + row.age * 32.;
        let edge = (rig.view.x - size.x) * 0.5;
        let x = start.x.clamp(-edge.max(0.), edge.max(0.));
        let mut chosen = None;
        for step in 0..5 {
            for y in [
                start.y + lift + size.y * 0.5 + step as f32 * (size.y + 3.),
                start.y - 18. * rig.ppc - size.y * 0.5 - step as f32 * (size.y + 3.),
            ] {
                let center = Vec2::new(x, y).round();
                let rect = Rect::from_center_size(center, size + Vec2::splat(3.));
                if rect.max.y < rig.view.y * 0.5 - 42.
                    && rect.min.y > -rig.view.y * 0.5 + 54.
                    && !occupied.iter().any(|r| !r.intersect(rect).is_empty())
                {
                    chosen = Some((center, rect));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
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
        clock.frame_ticks = vec![
            (
                default(),
                vec![hit(0, Burn, 5, true), hit(0, Shock, 10, true)],
            ),
            (next, vec![hit(0, Burn, 1, true)]),
        ];
        labels.collect(&clock, true);
        assert_eq!(labels.rows.len(), 3);
        assert_eq!(labels.rows[0].total, 18);
        assert_eq!(labels.rows[0].kinds, kind_bit(Burn) | kind_bit(Shock));
        assert_eq!(labels.rows[0].image().height(), 17);
        assert_eq!(labels.rows[2].total, 1);
    }
}
