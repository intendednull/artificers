//! Local projections for party visitors. These sprites never occupy a seat,
//! change terrain or travel in a replay.
use super::names::{self, Tag, Tags};
use super::{Lab, art, core, texture};
use crate::game::{Actors, cell_to_world};
use bevy::prelude::*;
use proto::{MAX_PARTY_MEMBERS, MemberId, PartyState, Presence};

const SEATS: usize = proto::MAX_SEATS as usize;
const PARTY: usize = MAX_PARTY_MEMBERS as usize;
const FLASH_TIME: f32 = 0.56;
/// From the middle of a ghost to just over its hat, in cells.
pub(super) const GHOST_HEAD: f32 = 14.;

#[derive(Component)]
pub(super) enum Mark {
    Portal(usize),
    Craft(usize),
    Arrival(usize),
    /// Soft light behind a friend, so that a dark outfit stands out from the dark wall.
    Halo(usize),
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
    let halo = texture(44, 44, art::signals::halo(), &mut images);
    let light = texture(28, 58, art::signals::arrival(), &mut images);
    for i in 0..PARTY {
        add(Mark::Portal(i), echo.clone());
        add(Mark::Craft(i), glyph.clone());
    }
    for i in 0..SEATS {
        add(Mark::Arrival(i), light.clone());
        add(Mark::Halo(i), halo.clone());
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

/// The ghosts beside the portal and the labels of everybody, friends' bodies included.
#[allow(clippy::too_many_arguments)]
fn party_marks(
    party: &PartyState,
    me: Option<MemberId>,
    roster: &[String],
    actors: &Actors,
    patience: &mut names::Patience,
    reads_summary: impl Fn(MemberId) -> bool,
    seat_color: impl Fn(usize) -> Color,
    dt: f32,
) -> ([Option<Projection>; PARTY], Vec<Tag>, Vec<MemberId>) {
    let standing: Vec<(usize, Vec2, &str)> = actors
        .artificers
        .iter()
        .filter(|a| a.alive && a.seat.is_some() && a.seat != actors.local_seat)
        .filter_map(|a| {
            let seat = usize::from(a.seat?.0);
            let name = roster.get(seat).filter(|n| !n.is_empty())?;
            Some((
                seat,
                Vec2::new(a.pos.x as f32, a.pos.y as f32),
                name.as_str(),
            ))
        })
        .collect();
    let seats: Vec<_> = standing
        .iter()
        .map(|&(seat, _, name)| (seat, name))
        .collect();
    let (bodies, mut ghosts) = names::sort(party, me, &seats);
    // Whoever has a body here has left the summary.
    let back = party
        .members
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            let here = m.online && m.presence == Presence::InLab && Some(m.id) != me;
            here && ghosts.iter().all(|g| g.member != *i)
        })
        .map(|(_, m)| m.id)
        .collect();
    patience.filter(party, &mut ghosts, dt);
    names::still_at_the_summary(party, &mut ghosts, reads_summary);
    let mut tags: Vec<Tag> = bodies
        .into_iter()
        .zip(&standing)
        .map(|(b, &(_, pos, _))| Tag {
            foot: names::over(pos),
            color: seat_color(b.seat),
            name: b.name,
            note: b.note,
            ghost: false,
        })
        .collect();
    let mut projections = [None; PARTY];
    for (k, g) in ghosts.into_iter().take(PARTY).enumerate() {
        let m = &party.members[g.member];
        let color = match (m.online, m.presence) {
            (true, Presence::InPractice) => Color::srgba(0.44, 1., 0.96, 0.84),
            (true, Presence::InMatch) => Color::srgba(1., 0.69, 0.34, 0.9),
            _ => Color::srgba(0.66, 0.74, 0.95, 0.78),
        };
        let pos = names::ghost_place(k);
        projections[k] = Some(Projection { pos, color });
        tags.push(Tag {
            foot: names::ghost_foot(pos),
            name: g.name,
            note: Some(g.note),
            color: color.with_alpha(1.),
            ghost: true,
        });
    }
    (projections, tags, back)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn animate(
    time: Res<Time<Real>>,
    cfg: Res<crate::config::Config>,
    actors: Res<Actors>,
    lab: Res<Lab>,
    mut memory: Local<Memory>,
    mut patience: Local<names::Patience>,
    mut tags: ResMut<Tags>,
    theme: Option<Res<crate::ui_view::theme::Theme>>,
    mut marks: Query<(&Mark, &mut Sprite, &mut Transform, &mut Visibility)>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let mut portals = [None; PARTY];
    let mut crafting = [None; PARTY];
    let mut active = false;
    let seat_color = |seat| {
        theme
            .as_ref()
            .map_or(Color::WHITE, |t| t.player_color(seat))
    };
    tags.0.clear();
    let mut back = Vec::new();
    core::with(|c| {
        let Some(party) = c.shell.model.party() else {
            return;
        };
        if lab.shared && lab.visible {
            active = true;
            memory.update(actors.match_generation, &actors, time.delta_secs());
            super::shared::with_names(|roster| {
                (portals, tags.0, back) = party_marks(
                    party,
                    c.shell.model.party_member_id(),
                    roster,
                    &actors,
                    &mut patience,
                    |id| c.shell.model.party_reads_summary(id),
                    seat_color,
                    time.delta_secs(),
                );
            });
            // An open panel or editor covers the room.
            if !lab.active() {
                tags.0.clear();
            }
        } else {
            crate::play::practice::with_roster(|generation, names| {
                active = true;
                memory.update(generation, &actors, time.delta_secs());
                crafting = memory.crafting(party, names, &actors);
            });
        }
    });
    if !back.is_empty() {
        core::with(|c| {
            for id in back {
                c.shell.model.party_is_back(id);
            }
        });
    }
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
            Mark::Halo(i) if active && lab.shared && lab.visible => actors
                .artificers
                .iter()
                .find(|a| {
                    a.alive
                        && a.seat != actors.local_seat
                        && a.seat.is_some_and(|s| usize::from(s.0) == i)
                })
                .map(|a| Projection {
                    pos: Vec2::new(a.pos.x as f32, a.pos.y as f32 - 3.),
                    color: seat_color(i).with_alpha(0.55),
                }),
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
