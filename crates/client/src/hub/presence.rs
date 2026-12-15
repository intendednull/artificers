//! Local projections for party visitors. These sprites never occupy a seat,
//! change terrain or travel in a replay.
use super::{Lab, art, core, texture};
use crate::game::{Actors, cell_to_world};
use bevy::prelude::*;
use proto::{MAX_PARTY_MEMBERS, MemberId, PartyState, Presence};

const SEATS: usize = proto::MAX_SEATS as usize;
const PARTY: usize = MAX_PARTY_MEMBERS as usize;
const FLASH_TIME: f32 = 0.56;

#[derive(Component)]
pub(super) enum Mark {
    Portal(usize),
    Craft(usize),
    Arrival(usize),
}

pub(super) fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut add = |mark, image| {
        commands.spawn((
            mark,
            Sprite::from_image(image),
            Transform::from_xyz(0., 0., 6.),
            Visibility::Hidden,
        ));
    };
    let echo = texture(20, 28, art::signals::echo(), &mut images);
    let glyph = texture(22, 26, art::signals::crafting(), &mut images);
    let light = texture(28, 58, art::signals::arrival(), &mut images);
    for i in 0..PARTY {
        add(Mark::Portal(i), echo.clone());
        add(Mark::Craft(i), glyph.clone());
    }
    for i in 0..SEATS {
        add(Mark::Arrival(i), light.clone());
    }
}

#[derive(Clone, Copy)]
struct Projection {
    pos: Vec2,
    color: Color,
}

#[derive(Default)]
pub(super) struct Memory {
    generation: u64,
    feet: [Option<(MemberId, Vec2)>; PARTY],
    arrived: [Option<(Vec2, f32)>; SEATS],
    present: u8,
}

impl Memory {
    fn update(&mut self, generation: u64, actors: &Actors, dt: f32) {
        if generation != self.generation {
            *self = Self {
                generation,
                ..default()
            };
        }
        let mut present = 0;
        for a in &actors.artificers {
            let Some(seat) = a.seat else { continue };
            let i = usize::from(seat.0);
            if i >= SEATS {
                continue;
            }
            present |= 1 << i;
            if self.present & (1 << i) == 0 {
                self.arrived[i] =
                    Some((Vec2::new(a.pos.x as f32, a.pos.y as f32 + 6.), FLASH_TIME));
            }
        }
        self.present = present;
        for (i, arrival) in self.arrived.iter_mut().enumerate() {
            if let Some((_, time)) = arrival {
                *time -= dt.min(0.15);
                if *time <= 0. || present & (1 << i) == 0 {
                    *arrival = None;
                }
            }
        }
    }

    fn crafting(
        &mut self,
        party: &PartyState,
        names: &[String],
        actors: &Actors,
    ) -> [Option<Vec2>; PARTY] {
        let mut marks = [None; PARTY];
        for (i, m) in party.members.iter().take(PARTY).enumerate() {
            // No guess for duplicate names. Keep a position only for a
            // unique, still-current member and the current room generation.
            if !m.online
                || party.members.iter().filter(|v| v.name == m.name).count() != 1
                || names.iter().filter(|name| **name == m.name).count() > 1
            {
                self.feet[i] = None;
                continue;
            }
            let body = actors
                .artificers
                .iter()
                .find(|a| a.seat.and_then(|s| names.get(usize::from(s.0))) == Some(&m.name));
            if let Some(a) = body {
                self.feet[i] = Some((m.id, Vec2::new(a.pos.x as f32, a.pos.y as f32 + 6.)));
            } else if let Some((id, spot)) = self.feet[i] {
                if m.id != id
                    || !matches!(
                        m.presence,
                        Presence::InPractice | Presence::AtStation(Presence::STATION_CRAFTING)
                    )
                {
                    self.feet[i] = None;
                } else if m.presence == Presence::AtStation(Presence::STATION_CRAFTING) {
                    marks[i] = Some(spot);
                }
            }
        }
        marks
    }
}

fn portal_positions(party: &PartyState, me: Option<MemberId>) -> [Option<Projection>; PARTY] {
    let mut projections = [None; PARTY];
    let mut k = 0usize;
    for m in party.members.iter().take(PARTY) {
        if Some(m.id) == me {
            continue;
        }
        let color = match (m.online, m.presence) {
            (false, _) | (_, Presence::Away) => Color::srgba(0.6, 0.68, 0.9, 0.52),
            (_, Presence::InPractice) => Color::srgba(0.44, 1., 0.96, 0.84),
            (_, Presence::InMatch) => Color::srgba(1., 0.69, 0.34, 0.9),
            _ => continue,
        };
        let offset = if k.is_multiple_of(2) { -1. } else { 1. } * (24. + 18. * (k / 2) as f32);
        let pos = Vec2::new(256. + offset, 196. - ((k / 2) % 2) as f32 * 9.);
        projections[k] = Some(Projection { pos, color });
        k += 1;
    }
    projections
}

pub(super) fn animate(
    time: Res<Time<Real>>,
    cfg: Res<crate::config::Config>,
    actors: Res<Actors>,
    lab: Res<Lab>,
    mut memory: Local<Memory>,
    mut marks: Query<(&Mark, &mut Sprite, &mut Transform, &mut Visibility)>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let mut portals = [None; PARTY];
    let mut crafting = [None; PARTY];
    let mut active = false;
    core::with(|c| {
        let Some(party) = c.shell.model.party() else {
            return;
        };
        if lab.shared && lab.visible {
            active = true;
            memory.update(actors.match_generation, &actors, time.delta_secs());
            portals = portal_positions(party, c.shell.model.party_member_id());
        } else {
            crate::play::practice::with_roster(|generation, names| {
                active = true;
                memory.update(generation, &actors, time.delta_secs());
                crafting = memory.crafting(party, names, &actors);
            });
        }
    });
    if !active && memory.generation != 0 {
        *memory = default();
    }
    let bob = |i: usize| {
        if cfg.fx.reduced_flash {
            0.
        } else {
            (time.elapsed_secs() * 2. + i as f32 * 1.6).sin() * 1.35
        }
    };
    for (kind, mut sprite, mut transform, mut visibility) in &mut marks {
        let projection = match *kind {
            Mark::Portal(i) => portals[i].map(|mut echo| {
                echo.pos.y += bob(i);
                echo
            }),
            Mark::Craft(i) => crafting[i].map(|spot| Projection {
                pos: spot + Vec2::new(0., -13. + bob(i)),
                color: Color::srgba(1., 0.8, 0.36, 0.95),
            }),
            Mark::Arrival(i) if active && !cfg.fx.reduced_flash => {
                memory.arrived[i].map(|(spot, remaining)| Projection {
                    pos: spot - Vec2::Y * 26.,
                    color: Color::srgba(0.45, 1., 0.95, remaining / FLASH_TIME),
                })
            }
            _ => None,
        };
        if let Some(p) = projection {
            let pos = cell_to_world(p.pos, actors.size).round();
            transform.translation = pos.extend(6.);
            sprite.color = p.color;
            *visibility = Visibility::Visible;
        } else if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
    }
}
