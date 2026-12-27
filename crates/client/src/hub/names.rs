//! Who stands where in the party's shared Lab: a name over every friend's head, what a busy one is
//! doing, and a named ghost by the portal for each member without a body in the room.
//!
//! Drawn here only. Names come from other players: they are cut to length and drawn as plain text.
use super::{core, presence};
use crate::camera::{CameraRig, SCREEN_LAYER};
use crate::game::{Actors, cell_to_world};
use crate::ui_view::theme::Theme;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::TextLayoutInfo;
use proto::{MAX_PARTY_MEMBERS, MemberId, PartyState, Presence};
use ui::model::status::Status;

/// Six bodies, or up to seven ghosts, never more than the party plus a body whose owner just left.
const TAGS: usize = MAX_PARTY_MEMBERS as usize + proto::MAX_SEATS as usize;
/// Room for a name, in Latin letters. Names have at most 16 characters. A guest's "Artificer-1234"
/// has to fit: only the number tells two guests apart.
const NAME_CHARS: usize = 14;
/// A friend who arrives, changes books or walks in from Practice has no body for a moment.
const PATIENCE: f32 = 1.5;
/// Over the hat and the team's mark, in cells above the middle of the body.
const OVER_HEAD: f32 = 23.;
/// Hardly anything shines through, not even the bright portal.
const PLATE_ALPHA: f32 = 0.97;
/// WCAG's figure for small text.
const CONTRAST: f32 = 7.;

/// Letters of East Asian scripts and most pictures are twice as wide as Latin ones.
fn width(c: char) -> usize {
    match c {
        '\u{200d}' | '\u{fe00}'..='\u{fe0f}' => 0,
        '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' => 2,
        '\u{ff00}'..='\u{ff60}' | '\u{1f000}'..='\u{3ffff}' => 2,
        _ => 1,
    }
}

/// Without its last characters if it is long. No joiner is left dangling before the "…".
pub(crate) fn short(name: &str) -> String {
    if name.chars().map(width).sum::<usize>() <= NAME_CHARS {
        return name.to_owned();
    }
    let mut used = 1; // the "…"
    let cut: String = name
        .chars()
        .take_while(|&c| {
            used += width(c);
            used <= NAME_CHARS
        })
        .collect();
    let cut = cut.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{200d}');
    format!("{cut}…")
}

/// A member without a body here. `member` is the index in the party.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ghost {
    pub member: usize,
    pub name: String,
    pub note: Status,
}

/// A friend's body: its seat, name and what they are busy with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Body {
    pub seat: usize,
    pub name: String,
    pub note: Option<Status>,
}

fn may_stand(online: bool, presence: Presence) -> bool {
    online && matches!(presence, Presence::InLab | Presence::AtStation(_))
}

/// Sorts the party into bodies and ghosts. `seats` holds the seat and name of each friend's body
/// in the room. The room and the party share no id, only the name, so two members with one name
/// are told apart by count: every one of them is drawn, and a status only where it is certain.
pub(super) fn sort(
    party: &PartyState,
    me: Option<MemberId>,
    seats: &[(usize, &str)],
) -> (Vec<Body>, Vec<Ghost>) {
    let friends = || {
        let all = party.members.iter().enumerate();
        all.filter(move |(_, m)| Some(m.id) != me)
    };
    let bodies = seats
        .iter()
        .map(|&(seat, name)| {
            let mut doing = friends()
                .filter(|(_, m)| m.name == name && may_stand(m.online, m.presence))
                .map(|(_, m)| Status::of(m));
            let note = doing
                .next()
                .filter(|&s| s != Status::Lab && doing.all(|o| o == s));
            Body {
                seat,
                name: name.to_owned(),
                note,
            }
        })
        .collect();
    let mut ghosts = Vec::new();
    for (i, m) in friends() {
        let bodies = seats.iter().filter(|(_, n)| *n == m.name).count();
        // The bodies go to those who can have one, in the party's order, then to the others.
        let standing = may_stand(m.online, m.presence);
        let before = friends()
            .filter(|(k, o)| {
                let theirs = may_stand(o.online, o.presence);
                o.name == m.name && ((theirs && !standing) || (theirs == standing && *k < i))
            })
            .count();
        if before < bodies {
            continue;
        }
        let note = match Status::of(m) {
            // Here, says the party, but without a body: no free place, or the tab is hidden.
            Status::Lab if seats.len() + 1 >= usize::from(proto::MAX_SEATS) => Status::Waiting,
            Status::Lab => Status::Away,
            s => s,
        };
        ghosts.push(Ghost {
            member: i,
            name: m.name.clone(),
            note,
        });
    }
    (bodies, ghosts)
}

/// Leaves out ghosts of members who should have a body and lost it only just now.
#[derive(Default)]
pub(super) struct Patience(Vec<(MemberId, f32)>);

impl Patience {
    pub fn filter(&mut self, party: &PartyState, ghosts: &mut Vec<Ghost>, dt: f32) {
        let old = std::mem::take(&mut self.0);
        ghosts.retain(|g| {
            let Some(m) = party.members.get(g.member) else {
                return false;
            };
            if !may_stand(m.online, m.presence) {
                return true;
            }
            let since = old.iter().find(|(id, _)| *id == m.id).map_or(0., |s| s.1) + dt;
            self.0.push((m.id, since));
            since >= PATIENCE
        });
    }
}

/// One label as wanted: the middle of its foot in cells, and its text.
#[derive(Clone, Debug)]
pub(super) struct Tag {
    pub foot: Vec2,
    pub name: String,
    pub note: Option<Status>,
    pub color: Color,
    pub ghost: bool,
}

/// What [`presence::animate`] found this frame. Empty outside the shared Lab.
#[derive(Resource, Default)]
pub(super) struct Tags(pub Vec<Tag>);

pub(super) fn over(body: Vec2) -> Vec2 {
    body - Vec2::Y * OVER_HEAD
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.to_linear().luminance(), b.to_linear().luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color`, lighter if need be until it reads on `plate`.
pub(super) fn legible(color: Color, plate: Color) -> Color {
    (0..=10)
        .map(|k| color.mix(&Color::WHITE, k as f32 / 10.))
        .find(|c| contrast(*c, plate) >= CONTRAST)
        .unwrap_or(Color::WHITE)
}

/// The prompt is measured from the top left in logical pixels. Nameplates
/// use the same pixels, with the origin at the centre and y pointing up.
fn simulator_sign(prompt: Option<(&str, ui::Rect)>, view: Vec2) -> Option<Rect> {
    let ("simulator", r) = prompt? else {
        return None;
    };
    let corner = vec2(r.x as f32 - view.x / 2., view.y / 2. - r.y as f32);
    Some(Rect::from_corners(
        corner,
        corner + vec2(r.w as f32, -(r.h as f32)),
    ))
}

/// Stack above earlier names and the own mark. If the edge of the
/// Simulator prompt covers a name, slide it just beside the sign.
fn arrange(labels: &[(Vec2, Vec2)], taken: &[Rect], view: Vec2, sign: Option<Rect>) -> Vec<Rect> {
    const GAP: f32 = 2.;
    let mut taken = taken.to_vec();
    let mut out = Vec::with_capacity(labels.len());
    for &(foot, size) in labels {
        let room = ((view.x - size.x) / 2. - 4.).max(0.);
        let x = foot.x.clamp(-room, room);
        let stack = |x: f32, mut y: f32| {
            let at =
                |y| Rect::from_corners(vec2(x - size.x / 2., y), vec2(x + size.x / 2., y + size.y));
            // Each step clears one more rectangle, so this ends.
            while let Some(hit) = taken
                .iter()
                .find(|r| !at(y).intersect(r.inflate(GAP)).is_empty())
            {
                y = hit.max.y + GAP;
            }
            at(y)
        };
        let mut plate = stack(x, foot.y);
        if let Some(sign) = sign.filter(|s| !plate.intersect(s.inflate(GAP)).is_empty()) {
            let beside = if x < sign.center().x {
                sign.min.x - size.x / 2. - GAP
            } else {
                sign.max.x + size.x / 2. + GAP
            };
            // Avoid sending a name across the room or off the edge.
            plate = if beside.abs() <= room && (x - beside).abs() <= size.x {
                stack(beside, plate.min.y)
            } else {
                stack(x, sign.max.y + GAP)
            };
        }
        taken.push(plate);
        out.push(plate);
    }
    out
}

#[derive(Component)]
pub(super) struct Label {
    slot: usize,
    name: Entity,
    note: Entity,
    sign: Entity,
    /// Height above its own head, so that labels glide past each other.
    lift: Option<f32>,
    /// Frames since it came into view, up to [`FRESH`].
    age: u8,
}

/// Bevy lays a `Text2d` out only if its camera saw one in the frame before, and forgets a change that comes
/// earlier. What changed while the Lab was out of sight would never show, so a label that comes back asks for
/// its layout again until its own lines have been seen.
const FRESH: u8 = 3;

pub(super) fn spawn(mut commands: Commands) {
    let layer = RenderLayers::layer(SCREEN_LAYER);
    for slot in 0..TAGS {
        let mut line = |anchor| {
            commands
                .spawn((
                    Text2d::default(),
                    TextLayout::no_wrap(),
                    anchor,
                    Transform::from_xyz(0., 0., 0.1),
                    layer.clone(),
                ))
                .id()
        };
        let (name, note) = (line(Anchor::CENTER), line(Anchor::CENTER));
        let sign = commands
            .spawn((
                Sprite::default(),
                Transform::default(),
                Visibility::Hidden,
                layer.clone(),
            ))
            .id();
        commands
            .spawn((
                Label {
                    slot,
                    name,
                    note,
                    sign,
                    lift: None,
                    age: 0,
                },
                Sprite::from_color(Color::NONE, Vec2::ONE),
                Transform::default(),
                Visibility::Hidden,
                layer.clone(),
            ))
            .add_children(&[name, note, sign]);
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn draw(
    time: Res<Time<Real>>,
    tags: Res<Tags>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    theme: Option<Res<Theme>>,
    mut labels: Query<(&mut Label, &mut Sprite, &mut Transform, &mut Visibility)>,
    mut lines: Query<
        (
            &mut Text2d,
            &mut TextFont,
            &mut TextColor,
            &TextLayoutInfo,
            &mut Transform,
        ),
        Without<Label>,
    >,
    mut signs: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (Without<Label>, Without<Text2d>),
    >,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let mut report = Vec::new();
    let Some(theme) = theme else { return };
    let ppc = rig.ppc.max(0.01);
    // As large as "YOU" over the own head (`juice.rs`).
    let name_px = (6. * ppc).max(11.).round();
    let note_px = (4.6 * ppc).max(10.).round();
    // Whole pixels, and a little air before the word.
    let sign_px = 9. * (note_px / 9.).round().max(1.);
    let sign_room = sign_px + (sign_px / 3.).round();
    let to_screen = |cell: Vec2| (cell_to_world(cell, actors.size) - rig.center) * rig.ppc;

    // The own mark keeps its place, and so do the friends' labels nearest the left.
    let mut taken = Vec::new();
    let me = actors.local_seat.filter(|_| !tags.0.is_empty());
    for a in actors
        .artificers
        .iter()
        .filter(|a| a.alive && a.seat == me && me.is_some())
    {
        let foot = to_screen(vec2(a.pos.x as f32, a.pos.y as f32 - 20.));
        let size = vec2(name_px * 2.4, 13. * ppc + name_px);
        taken.push(Rect::from_corners(
            foot - vec2(size.x / 2., 0.),
            foot + vec2(size.x / 2., size.y),
        ));
    }

    let mut wanted: Vec<(usize, Vec2, Vec2)> = Vec::new();
    for (label, ..) in &labels {
        let Some(tag) = tags.0.get(label.slot) else {
            continue;
        };
        let mut size = Vec2::ZERO;
        for (entity, text, px, color) in [
            (
                label.name,
                short(&tag.name),
                name_px,
                legible(tag.color, theme.void),
            ),
            (
                label.note,
                tag.note.map_or("", Status::word).to_owned(),
                note_px,
                theme.parchment,
            ),
        ] {
            let Ok((mut line, mut font, mut paint, info, _)) = lines.get_mut(entity) else {
                continue;
            };
            let measured = line.0 == text;
            if !measured {
                line.0 = text.clone();
            } else if label.age < FRESH {
                line.set_changed();
            }
            let want = theme.body_font_px(px);
            if *font != want {
                *font = want;
            }
            if paint.0 != color {
                paint.0 = color;
            }
            if text.is_empty() {
                continue;
            }
            // The layout of a new text comes a frame later. Guess wide until then.
            let width = if measured && info.size.x > 0. {
                info.size.x / info.scale_factor.max(0.01)
            } else {
                text.chars().count() as f32 * px * 0.7
            };
            let sign = if entity == label.note { sign_room } else { 0. };
            size = vec2(size.x.max(width + sign), size.y + px + 1.);
        }
        wanted.push((label.slot, to_screen(tag.foot), size + vec2(8., 4.)));
    }
    wanted.sort_by_key(|w| w.0);
    let boxes: Vec<_> = wanted.iter().map(|w| (w.1, w.2)).collect();
    let sign = core::with(|c| simulator_sign(c.station_prompt, rig.view));
    let placed = arrange(&boxes, &taken, rig.view, sign);

    for (mut label, mut plate, mut at, mut shown) in &mut labels {
        let found = wanted.iter().position(|w| w.0 == label.slot);
        let (Some(i), Some(tag)) = (found, tags.0.get(label.slot)) else {
            label.lift = None;
            label.age = 0;
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (foot, rect) = (wanted[i].1, placed[i]);
        let goal = rect.min.y - foot.y;
        let lift = label
            .lift
            .map_or(goal, |y| y + (goal - y) * (time.delta_secs() * 14.).min(1.));
        label.lift = Some(lift);
        label.age = (label.age + 1).min(FRESH);
        let size = rect.size();
        let mid = vec2(rect.center().x, foot.y + lift + size.y / 2.).round();
        at.translation = mid.extend(49. - label.slot as f32 * 0.2);
        plate.custom_size = Some(size.round());
        plate.color = theme.void.with_alpha(PLATE_ALPHA);
        shown.set_if_neq(Visibility::Visible);
        let two = tag.note.is_some();
        let name_y = if two {
            size.y / 2. - 2. - name_px / 2.
        } else {
            0.
        };
        let note_y = -size.y / 2. + 2. + note_px / 2.;
        let mut word = 0.;
        for (entity, x, y) in [
            (label.name, 0., name_y),
            (label.note, sign_room / 2., note_y),
        ] {
            if let Ok((.., info, mut line)) = lines.get_mut(entity) {
                line.translation = vec2(x, y).round().extend(0.1);
                word = info.size.x / info.scale_factor.max(0.01);
            }
        }
        if let Ok((mut sprite, mut line, mut shown)) = signs.get_mut(label.sign) {
            if let Some(status) = tag.note {
                sprite.image = theme.status_icon(status).clone();
                sprite.color = theme.parchment;
                sprite.custom_size = Some(Vec2::splat(sign_px));
                let corner = vec2(-(word + sign_room) / 2., note_y - sign_px / 2.);
                line.translation = (on_pixels(corner, rig.view) + sign_px / 2.).extend(0.1);
            }
            shown.set_if_neq(if tag.note.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        report.push(serde_json::json!({
            "ghost": tag.ghost, "note": tag.note.map(Status::word), "cut": short(&tag.name) != tag.name,
            "x": rect.min.x + rig.view.x / 2., "y": rig.view.y / 2. - rect.max.y,
            "w": size.x, "h": size.y,
        }));
    }
    core::with(|c| c.hub_friends = report);
}

/// The nearest corner on whole pixels of the screen. They are counted from its middle, which lies
/// between two pixels where a side is even and on half a pixel where it is odd.
fn on_pixels(corner: Vec2, view: Vec2) -> Vec2 {
    let half = (view / 2.).fract();
    (corner - half).round() + half
}

/// The places of the ghosts beside the portal, in cells: left and right in turn.
pub(super) fn ghost_place(k: usize) -> Vec2 {
    let side = if k.is_multiple_of(2) { -1. } else { 1. };
    vec2(
        256. + side * (47. + 17. * (k / 2) as f32),
        196. - ((k / 2) % 2) as f32 * 9.,
    )
}

pub(super) fn ghost_foot(place: Vec2) -> Vec2 {
    place - Vec2::Y * presence::GHOST_HEAD
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{PartyCode, PartyMember};

    fn party(members: &[(&str, Presence, bool)]) -> PartyState {
        PartyState {
            watchable: false,
            live_watch: None,
            code: PartyCode("0123456789ABC".into()),
            leader: MemberId(1),
            members: members
                .iter()
                .zip(1..)
                .map(|(&(name, presence, online), id)| PartyMember {
                    id: MemberId(id),
                    name: name.into(),
                    presence,
                    online,
                })
                .collect(),
            open: true,
            members_can_launch: true,
            lab: None,
            practice: None,
            game: None,
        }
    }
    const ME: Option<MemberId> = Some(MemberId(1));
    const CRAFT: Presence = Presence::AtStation(Presence::STATION_CRAFTING);

    #[test]
    fn every_friend_is_a_body_or_a_named_ghost() {
        use Presence::*;
        let p = party(&[
            ("Me", InLab, true),
            ("Mira", CRAFT, true),
            ("Tom", InLab, true),
            ("Ana", InMatch, true),
            ("Ben", Away, false),
            ("Hid", InLab, true),
        ]);
        let (bodies, ghosts) = sort(&p, ME, &[(1, "Mira"), (2, "Tom")]);
        let b: Vec<_> = bodies.iter().map(|b| (b.seat, &*b.name, b.note)).collect();
        assert_eq!(b, [(1, "Mira", Some(Status::Anvil)), (2, "Tom", None)]);
        let g: Vec<_> = ghosts.iter().map(|g| (&*g.name, g.note)).collect();
        assert_eq!(
            g,
            [
                ("Ana", Status::Match),
                ("Ben", Status::Offline),
                ("Hid", Status::Away)
            ]
        );
    }

    /// Friends were in a lobby when the match began. Back in the Lab the names were right, but the lines under
    /// them still said that, or nothing.
    #[test]
    fn what_changed_while_the_lab_was_out_of_sight_is_drawn() {
        use crate::camera::SCREEN_LAYER;
        use bevy::camera::{RenderTargetInfo, visibility::RenderLayers};
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            bevy::window::WindowPlugin::default(),
            bevy::image::ImagePlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::camera::CameraPlugin,
            bevy::text::TextPlugin,
            bevy::sprite::SpritePlugin,
        ))
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<Tags>()
        .insert_resource(CameraRig::from_view(Vec2::ZERO, 1., vec2(800., 360.)))
        .init_resource::<Actors>()
        .add_systems(Startup, spawn)
        .add_systems(Update, draw);
        let fonts = crate::fonts::Fonts::add(&mut app.world_mut().resource_mut::<Assets<Font>>());
        let theme = Theme::load(&fonts, &mut app.world_mut().resource_mut::<Assets<Image>>());
        app.insert_resource(theme);
        app.world_mut().resource_mut::<Actors>().size = (512, 288);
        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                RenderLayers::layer(SCREEN_LAYER),
                // Without a window nothing else tells the camera how far it sees.
                Projection::Orthographic(OrthographicProjection {
                    area: Rect::from_center_size(Vec2::ZERO, vec2(800., 360.)),
                    ..OrthographicProjection::default_2d()
                }),
            ))
            .id();
        app.update();
        app.world_mut()
            .get_mut::<Camera>(camera)
            .unwrap()
            .computed
            .target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(800, 360),
            scale_factor: 1.,
        });
        let widths = |app: &mut App, note: Option<Status>| {
            app.world_mut().resource_mut::<Tags>().0 = note
                .map(|note| Tag {
                    foot: ghost_foot(ghost_place(0)),
                    name: "Mira".into(),
                    note: Some(note),
                    color: Color::WHITE,
                    ghost: true,
                })
                .into_iter()
                .collect();
            for _ in 0..8 {
                app.update();
            }
            let mut labels = app.world_mut().query::<&Label>();
            let line = labels.iter(app.world()).find(|l| l.slot == 0).unwrap().note;
            app.world().get::<TextLayoutInfo>(line).unwrap().size.x
        };
        // The words as they are when nothing hides them in between.
        let lobby = widths(&mut app, Some(Status::Lobby));
        let waiting = widths(&mut app, Some(Status::Waiting));
        let short = widths(&mut app, Some(Status::Away));
        assert!(
            short > 0. && short < lobby && waiting != short,
            "{lobby} {waiting} {short}"
        );
        // The match covers the Lab, and somebody goes away meanwhile.
        widths(&mut app, Some(Status::Lobby));
        widths(&mut app, None);
        assert_eq!(widths(&mut app, Some(Status::Away)), short);
        widths(&mut app, None);
        assert_eq!(widths(&mut app, Some(Status::Lobby)), lobby);
    }

    #[test]
    fn a_friend_at_the_summary_is_not_in_a_match() {
        let p = party(&[
            ("Me", Presence::InLab, true),
            ("Mira", Presence::ReadingSummary, true),
            ("Hid", Presence::InLab, true),
            ("Off", Presence::InLab, false),
        ]);
        let ghosts = sort(&p, ME, &[]).1;
        let g: Vec<_> = ghosts.iter().map(|g| (&*g.name, g.note)).collect();
        assert_eq!(
            g,
            [
                ("Mira", Status::Summary),
                ("Hid", Status::Away),
                ("Off", Status::Offline)
            ]
        );
    }

    #[test]
    fn members_seven_and_eight_watch_as_ghosts() {
        let names = ["Me", "A", "B", "C", "D", "E", "F", "G"];
        let p = party(&names.map(|n| (n, Presence::InLab, true)));
        let seats: Vec<_> = names[1..6].iter().copied().enumerate().collect();
        let (bodies, ghosts) = sort(&p, ME, &seats);
        assert_eq!(bodies.len(), 5);
        let g: Vec<_> = ghosts.iter().map(|g| (&*g.name, g.note)).collect();
        assert_eq!(g, [("F", Status::Waiting), ("G", Status::Waiting)]);
    }

    #[test]
    fn members_with_one_name_are_all_drawn() {
        use Presence::*;
        // My namesake is not me, and the one in a match is the ghost.
        let p = party(&[
            ("Sam", InLab, true),
            ("Sam", InMatch, true),
            ("Sam", InLab, true),
            ("Sam", CRAFT, true),
        ]);
        let (bodies, ghosts) = sort(&p, ME, &[(1, "Sam"), (2, "Sam")]);
        assert_eq!(
            bodies.iter().map(|b| b.note).collect::<Vec<_>>(),
            [None, None],
            "either may be crafting"
        );
        assert_eq!(ghosts.len(), 1);
        assert_eq!((ghosts[0].member, ghosts[0].note), (1, Status::Match));
        let (bodies, ghosts) = sort(&p, ME, &[(1, "Sam")]);
        assert_eq!((bodies.len(), ghosts.len()), (1, 2));
        // A body whose owner has just left the party keeps its name and shows no status.
        let (bodies, ghosts) = sort(&party(&[("Me", InLab, true)]), ME, &[(1, "Gone")]);
        assert_eq!((bodies[0].note, ghosts.len()), (None, 0));
    }

    #[test]
    fn a_ghost_waits_for_a_body_that_may_still_come() {
        let p = party(&[
            ("Me", Presence::InLab, true),
            ("New", Presence::InLab, true),
            ("Ana", Presence::InMatch, true),
        ]);
        let mut patience = Patience::default();
        let mut step = |dt: f32| {
            let mut g = sort(&p, ME, &[]).1;
            patience.filter(&p, &mut g, dt);
            g.iter().map(|g| g.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(step(0.1), ["Ana"]);
        assert_eq!(step(PATIENCE - 0.2), ["Ana"]);
        assert_eq!(step(0.2), ["New", "Ana"]);
    }

    #[test]
    fn a_sign_keeps_all_its_pixels_on_a_screen_of_odd_size() {
        for view in [vec2(667., 375.), vec2(844., 390.), vec2(1280., 720.)] {
            for corner in [vec2(-31.3, -7.), vec2(12.5, 4.49)] {
                let at = on_pixels(corner, view);
                assert_eq!((at + view / 2.).fract(), Vec2::ZERO, "{view}");
                assert!((at - corner).abs().max_element() <= 0.5);
            }
        }
    }

    #[test]
    fn long_names_are_cut_and_markup_stays_text() {
        assert_eq!(short("Ada"), "Ada");
        assert_eq!(short("Artificer-1049"), "Artificer-1049");
        assert_eq!(short("Sixteen letters!"), "Sixteen lette…");
        assert_eq!(short("Twelve chars  no"), "Twelve chars…");
        assert_eq!(short("<b>[x](y)</b>..."), "<b>[x](y)</b>…");
        assert_eq!(short("ÄÖÜßÄÖÜßÄÖÜßÄÖÜß").chars().count(), NAME_CHARS);
        assert_eq!(short("魔法使いの弟子"), "魔法使いの弟子");
        assert_eq!(short("魔法使いの弟子たち"), "魔法使いの弟…");
        assert_eq!(
            short("abcdefghijkl\u{200d}mno"),
            "abcdefghijklm…".replace('m', "\u{200d}m")
        );
        assert_eq!(short("abcdefghijklm\u{200d}no"), "abcdefghijklm…");
    }

    #[test]
    fn every_colour_reads_on_the_plate() {
        let plate = Color::srgb_u8(9, 10, 15);
        for rgb in [
            [0, 0, 0],
            [20, 20, 60],
            [120, 0, 0],
            [62, 234, 216],
            [90, 60, 200],
            [255, 255, 255],
        ] {
            let c = legible(Color::srgb_u8(rgb[0], rgb[1], rgb[2]), plate);
            assert!(contrast(c, plate) >= CONTRAST, "{rgb:?}");
        }
        let cyan = Color::srgb_u8(62, 234, 216);
        assert_eq!(
            legible(cyan, plate).to_srgba().to_u8_array(),
            cyan.to_srgba().to_u8_array()
        );
    }

    #[test]
    fn the_third_friend_clears_the_simulator_prompt() {
        // Returning alone to the Lab while three friends are still in the match.
        let view = vec2(667., 375.);
        let prompt = ui::Rect {
            x: 253,
            y: 157,
            w: 162,
            h: 29,
        };
        let sign = simulator_sign(Some(("simulator", prompt)), view).unwrap();
        let guests = [0, 1, 2].map(|i| {
            let foot =
                cell_to_world(ghost_foot(ghost_place(i)), (512, 288)) * super::super::fit(view);
            (foot, vec2(52., 27.))
        });
        let plain = arrange(&guests, &[], view, None);
        assert!(
            !plain[2].intersect(sign).is_empty(),
            "fixture misses the prompt"
        );
        let shown = arrange(&guests, &[], view, Some(sign));
        assert_eq!(shown[..2], plain[..2]);
        assert_eq!(shown[2].min.y, plain[2].min.y);
        for (i, plate) in shown.iter().enumerate() {
            assert!(plate.intersect(sign.inflate(1.)).is_empty(), "{plate:?}");
            assert!(shown[..i].iter().all(|r| plate.intersect(*r).is_empty()));
        }
        assert!(simulator_sign(Some(("crafting", prompt)), view).is_none());
    }

    #[test]
    fn labels_never_cover_each_other_or_leave_the_sides() {
        let view = vec2(800., 360.);
        // Six friends on one spot, at the left edge, over the own mark.
        let one = (vec2(-398., 0.), vec2(90., 28.));
        let own = Rect::from_corners(vec2(-410., 0.), vec2(-380., 30.));
        let mut all = arrange(&[one; 7], &[own], view, None);
        assert!(all.iter().all(|r| r.min.x >= -400. && r.max.x <= 400.));
        all.push(own);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(a.intersect(*b).is_empty(), "{a:?} {b:?}");
            }
        }
        // Apart, both stay at their own heads.
        let two = arrange(
            &[
                (vec2(-100., 5.), vec2(80., 20.)),
                (vec2(100., 5.), vec2(80., 20.)),
            ],
            &[],
            view,
            None,
        );
        assert!(two.iter().all(|r| r.min.y == 5.));
    }
}
