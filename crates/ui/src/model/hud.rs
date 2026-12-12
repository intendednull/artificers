//! `screen.match_hud` (UA §3.8), the sandbox bar, and the match modals (pause, forfeit,
//! post-match, UA §3.9). The HUD is drawn from [`HudFacts`] the shell derives from the sim.

use sim::{Act, MatchConfig, MatchMode, MatchStart, SeatStart, TeamId, TurnPhase};

use super::{Modal, NodeExt, Pending, Screen, UiModel, View};
use crate::ids::{self, QaId};
use crate::{
    CanvasOp, HudFacts, PaintedCell, PostMatchFacts, Role, SandboxOp, TransportState, UiEffect,
    UiNode,
};

/// How far short of mana an overcast may be (CD §3.3).
const OVERCAST_MAX_DEFICIT: u16 = 20;

#[derive(Clone, Debug, Default)]
pub struct HudState {
    pub(super) active: bool,
    sandbox: bool,
    pub(super) facts: HudFacts,
    pub(super) net: Option<TransportState>,
    pub selected_wand: u8,
    cheatsheet: bool,
    post: Option<PostMatchFacts>,
    pub(super) readout: Option<String>,
    inf_mana: bool,
    paint_mat: u8,
    /// Why the last cast was refused (shown on `badge.hud.overcast_warn`).
    warn: Option<String>,
}

impl HudState {
    pub(super) fn begin(&mut self, sandbox: bool) {
        *self = HudState {
            active: true,
            sandbox,
            net: self.net,
            paint_mat: 2,
            ..HudState::default()
        };
    }
}

/// `ember_dart` becomes "Ember Dart".
fn pretty_id(id: &str) -> String {
    id.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn phase_name(p: Option<TurnPhase>) -> &'static str {
    match p {
        Some(TurnPhase::TurnIntro) => "turn_intro",
        Some(TurnPhase::Action) => "action",
        Some(TurnPhase::Retreat) => "retreat",
        Some(TurnPhase::Chaos) => "chaos_resolution",
        Some(TurnPhase::TurnResolve) => "turn_resolve",
        Some(TurnPhase::Sandbox) => "sandbox",
        None => "waiting",
    }
}

impl UiModel {
    pub(super) fn start_sandbox(&mut self) -> Vec<UiEffect> {
        let Some((_, arena)) = self.cat.arenas.first() else {
            return Vec::new();
        };
        let blob = arena.to_bytes();
        let start = MatchStart {
            seed: 1,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: sim::BlobHash::of(&blob),
            seats: vec![SeatStart {
                team: TeamId(0),
                wizards: 1,
                spellbook: self.books[0].clone(),
                tombstone: self.skin.tombstone_mask(),
                skin: None,
            }],
        };
        self.screen = Screen::Match { sandbox: true };
        self.hud.begin(true);
        vec![UiEffect::StartLocal {
            start: Box::new(start),
            blobs: vec![blob],
        }]
    }

    /// The seat the HUD speaks for: the active seat when it is a human seat this client owns
    /// (hot-seat: control passes on each turn), else this client's own seat.
    pub fn hud_seat(&self) -> Option<sim::SeatId> {
        let r = self.room.as_ref()?;
        let me = r.seat?;
        let owner = r.lobby.seats.get(usize::from(me.0))?.owner;
        let active = self.hud.facts.active_seat.filter(|a| {
            r.lobby.seats.get(usize::from(a.0)).is_some_and(|s| {
                s.kind == proto::SeatKind::Human && owner.is_some() && s.owner == owner
            })
        });
        Some(active.unwrap_or(me))
    }

    fn hud_book(&self) -> sim::Spellbook {
        self.room
            .as_ref()
            .and_then(|r| {
                self.hud_seat()
                    .and_then(|s| r.lobby.seats.get(usize::from(s.0)))
            })
            .and_then(|s| s.spellbook.clone())
            .unwrap_or_else(|| self.books[0].clone())
    }

    fn wand_mana(&self, w: u8) -> u16 {
        let book = self.hud_book();
        book.wands.get(usize::from(w)).map_or(0, |wand| {
            wand.0
                .iter()
                .filter_map(|r| self.cat.tables.modules.get(usize::from(r.module)))
                .map(|m| u16::from(m.mana))
                .sum()
        })
    }

    /// Display name of wand `w` in the HUD seat's spellbook: its first delivery module (else its
    /// first module), prettified (`ember_dart` becomes "Ember Dart").
    fn wand_name(&self, w: u8) -> Option<String> {
        let book = self.hud_book();
        let wand = book.wands.get(usize::from(w))?;
        if let Some(name) = self.cat.wand_name(wand) {
            return Some(name.to_owned());
        }
        let mods = &self.cat.tables.modules;
        let pick = wand
            .0
            .iter()
            .filter_map(|r| mods.get(usize::from(r.module)))
            .find(|m| matches!(m.kind, sim::tables::ModuleKind::Delivery(_)))
            .or_else(|| wand.0.first().and_then(|r| mods.get(usize::from(r.module))))?;
        Some(pretty_id(&pick.id))
    }

    fn swift_name(&self) -> Option<String> {
        let book = self.hud_book();
        self.cat
            .tables
            .utilities
            .get(usize::from(book.swift.0))
            .map(|u| pretty_id(&u.id))
    }

    pub fn my_turn(&self) -> bool {
        if self.hud.sandbox {
            return true;
        }
        let me = self.hud_seat();
        me.is_some() && self.hud.facts.active_seat == me
    }

    /// "Your Turn"; otherwise "<ActiveName>'s Turn" (falling back to "Enemy Turn" when the active
    /// seat has no name). The Sandbox has no turns.
    fn turn_banner(&self, phase: Option<TurnPhase>, mine: bool) -> String {
        if phase == Some(TurnPhase::Sandbox) {
            return "Alchemy Lab".into();
        }
        if mine {
            return "Your Turn".into();
        }
        let active_name = self
            .hud
            .facts
            .active_seat
            .and_then(|s| {
                self.room
                    .as_ref()
                    .and_then(|r| r.lobby.seats.get(usize::from(s.0)))
                    .map(|seat| seat.name.as_str())
                    .or_else(|| {
                        self.hud
                            .facts
                            .wizards
                            .iter()
                            .find(|w| w.seat == Some(s))
                            .map(|w| w.name.as_str())
                    })
            })
            .filter(|n| !n.is_empty());
        match active_name {
            Some(name) => format!("{name}'s Turn"),
            None => "Enemy Turn".into(),
        }
    }

    fn active_mana(&self) -> (u16, u8) {
        let f = &self.hud.facts;
        f.active_wizard
            .and_then(|id| f.wizards.iter().find(|w| w.id == id))
            .map_or((0, 0), |w| (u16::from(w.mana), w.hover))
    }

    fn can_act(&self) -> bool {
        self.my_turn()
            && matches!(
                self.hud.facts.phase,
                Some(TurnPhase::Action | TurnPhase::Sandbox)
            )
    }

    pub(super) fn hud_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        (id.as_str() == "select.sandbox.paint_mat").then(|| {
            (1..self.cat.material_count())
                .filter_map(|m| self.cat.tables.mat(sim::MatId(m)))
                .map(|p| (p.name.clone(), true))
                .collect()
        })
    }

    pub(super) fn sandbox_select(&mut self, option: &str) -> Vec<UiEffect> {
        match self.cat.mat(option) {
            Some(m) => {
                self.hud.paint_mat = m.0;
                vec![UiEffect::Sandbox(SandboxOp::PaintMaterial(m))]
            }
            None => Vec::new(),
        }
    }

    pub(super) fn hud_key(&self, key: &str) -> Option<QaId> {
        match key {
            "Digit1" | "Digit2" | "Digit3" | "Digit4" => {
                ids::BTN_HUD_WAND.at(u16::from(key.as_bytes()[5] - b'1'))
            }
            "KeyQ" => Some(ids::BTN_HUD_UTILITY.id()),
            _ => None,
        }
    }

    pub(super) fn hud_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        if let Some(i) = s
            .strip_prefix("btn.hud.wand.")
            .and_then(|i| i.parse::<u8>().ok())
        {
            self.hud.selected_wand = i;
            self.hud.warn = None;
            return Vec::new();
        }
        match s {
            "btn.hud.pause" => self.open(Modal::Pause),
            "btn.hud.utility" => {
                return vec![UiEffect::MatchAct {
                    act: Act::Swift { power: 100 },
                    target: None,
                }];
            }
            "toggle.sandbox.inf_mana" => {
                self.hud.inf_mana = !self.hud.inf_mana;
                return vec![UiEffect::Sandbox(SandboxOp::InfiniteMana(
                    self.hud.inf_mana,
                ))];
            }
            "btn.sandbox.spawn_dummy" => return vec![UiEffect::Sandbox(SandboxOp::SpawnDummy)],
            "btn.sandbox.reset" => return vec![UiEffect::Sandbox(SandboxOp::Reset)],
            "btn.sandbox.forge" => return self.open_forge(Screen::Match { sandbox: true }),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn hud_modal_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.pause.resume" => self.close(Modal::Pause),
            "btn.pause.controls" => self.hud.cheatsheet = !self.hud.cheatsheet,
            "btn.pause.settings" => self.open(Modal::Settings),
            "btn.pause.forfeit" => self.open(Modal::ConfirmForfeit),
            "btn.forfeit.cancel" => self.close(Modal::ConfirmForfeit),
            "btn.forfeit.confirm" => {
                if self.hud.sandbox {
                    return self.go_title();
                }
                self.modals.clear();
                self.set_pending(Pending::Concede);
                return vec![UiEffect::Concede];
            }
            "btn.post.rematch" => {
                self.modals.clear();
                self.hud = HudState {
                    net: self.hud.net,
                    ..HudState::default()
                };
                self.screen = Screen::LobbyRoom;
                if let Some(r) = &mut self.room {
                    r.lobby.started = false;
                }
            }
            "btn.post.main_menu" => return self.go_title(),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn match_over(&mut self, facts: PostMatchFacts) -> Vec<UiEffect> {
        if !matches!(self.screen, Screen::Match { sandbox: false }) {
            return Vec::new();
        }
        if self.pending() == Some(Pending::Concede) {
            self.pending = None;
        }
        self.hud.post = Some(facts);
        self.hud.active = false;
        self.modals = vec![Modal::PostMatch];
        Vec::new()
    }

    pub(super) fn world_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        match op {
            CanvasOp::ClickAt { x, y } => {
                if !self.can_act() {
                    return Vec::new();
                }
                let w = self.hud.selected_wand.min(3);
                let cd = self.hud.facts.wand_cooldowns[usize::from(w)];
                let cost = self.wand_mana(w);
                let (mana, _) = self.active_mana();
                let mana = if self.hud.inf_mana { u16::MAX } else { mana };
                if cd > 0 {
                    self.hud.warn = Some(format!("Wand {} is on cooldown for {cd} turns", w + 1));
                    self.reject_derived(ids::BADGE_HUD_OVERCAST_WARN.id());
                    return Vec::new();
                }
                if cost > mana.saturating_add(OVERCAST_MAX_DEFICIT) {
                    self.hud.warn = Some(format!(
                        "Not enough mana: {cost} needed, {mana} available (overcast covers 20)"
                    ));
                    self.reject_derived(ids::BADGE_HUD_OVERCAST_WARN.id());
                    return Vec::new();
                }
                self.hud.warn = None;
                vec![UiEffect::MatchAct {
                    act: Act::Cast {
                        wand: w,
                        power: 100,
                        overcast: cost > mana,
                    },
                    target: Some((x, y)),
                }]
            }
            CanvasOp::Paint { x, y } => self.world_paint(&[(x, y)]),
            CanvasOp::DragPath(p) => {
                let p: Vec<_> = p.into_iter().take(1024).collect();
                self.world_paint(&p)
            }
        }
    }

    fn world_paint(&mut self, pts: &[(i32, i32)]) -> Vec<UiEffect> {
        if !self.hud.sandbox {
            return Vec::new();
        }
        let mut cells = Vec::new();
        for &(x, y) in pts {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if let (Ok(x), Ok(y)) = (u16::try_from(x + dx), u16::try_from(y + dy)) {
                        cells.push(PaintedCell {
                            x,
                            y,
                            v: self.hud.paint_mat,
                        });
                    }
                }
            }
        }
        if cells.is_empty() {
            return Vec::new();
        }
        vec![UiEffect::Painted {
            canvas: ids::CANVAS_HUD_WORLD.id(),
            cells,
        }]
    }

    pub(super) fn view_hud(&self, v: &mut View, sandbox: bool) {
        let h = &self.hud;
        let f = &h.facts;
        let phase = f.phase;
        let mut world = UiNode::new(Role::Canvas, "World");
        if let Some(r) = &h.readout {
            world = world.val(r.clone());
        }
        v.put(ids::CANVAS_HUD_WORLD, world);
        v.put(
            ids::HUD_PHASE,
            UiNode::new(Role::Hud, "Phase").val(phase_name(phase)),
        );
        let mine = self.my_turn();
        // Whose turn it is, in every phase; `hud.phase` owns the phase label.
        v.put(
            ids::HUD_BANNER_TURN,
            UiNode::new(Role::Hud, "Turn").val(self.turn_banner(phase, mine)),
        );
        let secs = f.ticks_left.map(|t| t.div_ceil(sim::TICKS_PER_SECOND));
        v.put(
            ids::HUD_TIMER_TURN,
            UiNode::new(Role::Hud, "Timer").val(secs.map_or("∞".to_owned(), |s| s.to_string())),
        );
        let wind = i32::from(f.wind_pct);
        v.put(
            ids::HUD_WIND_VANE,
            UiNode::new(Role::Hud, "Wind").val(format!(
                "{}{}.{:02}",
                if wind < 0 { "-" } else { "+" },
                wind.abs() / 100,
                wind.abs() % 100
            )),
        );
        v.put(
            ids::HUD_ROUND_COUNTER,
            UiNode::new(Role::Hud, "Round").val(format!("Round {}", f.round)),
        );
        let net = match h.net {
            Some(TransportState::Relay { rtt_ms }) if rtt_ms == u16::MAX => "Relay —".to_owned(),
            Some(TransportState::Relay { rtt_ms }) => format!("Relay {rtt_ms}ms"),
            Some(TransportState::P2p { rtt_ms }) if rtt_ms == u16::MAX => "P2P —".to_owned(),
            Some(TransportState::P2p { rtt_ms }) => format!("P2P {rtt_ms}ms"),
            Some(TransportState::Reconnecting) => "Syncing...".to_owned(),
            Some(TransportState::Local) | None => "Local".to_owned(),
        };
        v.put(
            ids::HUD_NET_TRANSPORT,
            UiNode::new(Role::Hud, "Network").val(net),
        );
        v.put(ids::BTN_HUD_PAUSE, UiNode::new(Role::Button, "Pause"));
        v.put(ids::HUD_DOCK_WANDS, UiNode::new(Role::Panel, "Wands"));
        let act = self.can_act();
        let (mana, hover) = self.active_mana();
        for w in 0..4u8 {
            let cd = f.wand_cooldowns[usize::from(w)];
            let cost = self.wand_mana(w);
            v.fam(
                ids::BTN_HUD_WAND,
                usize::from(w),
                UiNode::new(
                    Role::Button,
                    match self.wand_name(w) {
                        Some(n) => format!("[{}] {n}", w + 1),
                        None => format!("[{}] Wand {}", w + 1, w + 1),
                    },
                )
                .on(act && cd == 0)
                .sel(h.selected_wand == w)
                .val(if cd > 0 {
                    format!("{cost}m · CD: {cd}")
                } else {
                    format!("{cost}m")
                }),
            );
        }
        v.put(
            ids::BTN_HUD_UTILITY,
            UiNode::new(
                Role::Button,
                format!(
                    "[Q] {}",
                    self.swift_name().unwrap_or_else(|| "Swift".into())
                ),
            )
            .on(act && !f.swift_used && f.swift_cooldown == 0)
            .val(if f.swift_used {
                "USED".to_owned()
            } else if f.swift_cooldown > 0 {
                format!("CD: {}", f.swift_cooldown)
            } else {
                "ready".to_owned()
            }),
        );
        let sel_cost = self.wand_mana(h.selected_wand);
        let overcast = phase == Some(TurnPhase::Action) && mine && sel_cost > mana && !h.inf_mana;
        v.put(
            ids::HUD_BAR_MANA,
            UiNode::new(Role::Meter, "Mana").val(if h.inf_mana {
                "∞".to_owned()
            } else {
                format!(
                    "{mana}/100 (after cast {})",
                    i32::from(mana) - i32::from(sel_cost)
                )
            }),
        );
        v.put(
            ids::HUD_BAR_HOVER,
            UiNode::new(Role::Meter, "Hover").val(format!("{hover}/100")),
        );
        if let Some(c) = &f.callout {
            v.put(ids::HUD_TOAST_CALLOUT, UiNode::new(Role::Toast, c.clone()));
        }
        match phase {
            Some(TurnPhase::Action | TurnPhase::Sandbox) => {
                v.put(ids::HUD_WORLD_AIM_ARC, UiNode::new(Role::Hud, "Aim Arc"));
                let aim = f.aim.unwrap_or(crate::HudAim { angle: 0, power: 0 });
                v.put(
                    ids::HUD_AIM_ANGLE,
                    UiNode::new(Role::Hud, "Aim Angle").val(aim.angle.to_string()),
                );
                v.put(
                    ids::HUD_AIM_POWER,
                    UiNode::new(Role::Hud, "Aim Power").val(aim.power.to_string()),
                );
                v.put(
                    ids::HUD_SELECTED_WAND,
                    UiNode::new(Role::Hud, "Selected Wand").val((h.selected_wand + 1).to_string()),
                );
            }
            Some(TurnPhase::Retreat) => {
                let ms = f.ticks_left.unwrap_or(0) * 1000 / sim::TICKS_PER_SECOND;
                v.put(
                    ids::HUD_BAR_RETREAT,
                    UiNode::new(Role::Meter, "Retreat!").val(format!(
                        "{}.{}s",
                        ms / 1000,
                        ms % 1000 / 100
                    )),
                );
                v.put(
                    ids::HUD_RETREAT_REMAINING_MS,
                    UiNode::new(Role::Hud, "Retreat ms").val(ms.to_string()),
                );
            }
            Some(TurnPhase::Chaos) => {
                v.put(
                    ids::BADGE_HUD_CAMERA_DIRECTOR,
                    UiNode::new(Role::Badge, "Camera Director"),
                );
            }
            _ => {}
        }
        let hovered_wand = self
            .hovered
            .as_ref()
            .and_then(|id| id.as_str().strip_prefix("btn.hud.wand."))
            .and_then(|i| i.parse::<u8>().ok());
        let hover_overcast = hovered_wand.is_some_and(|w| self.wand_mana(w) > mana) && mine;
        if let Some(w) = &h.warn {
            let mut n = UiNode::new(Role::Badge, "Cannot cast");
            n.error_text = Some(w.clone());
            v.put(ids::BADGE_HUD_OVERCAST_WARN, n);
        } else if overcast || hover_overcast {
            v.put(
                ids::BADGE_HUD_OVERCAST_WARN,
                UiNode::new(Role::Badge, "Overcast: -10 HP + ±15° Wobble!"),
            );
        }
        for wz in &f.wizards {
            let i = usize::from(wz.id.0);
            let base_name = if !wz.name.is_empty() {
                wz.name.as_str()
            } else {
                wz.seat
                    .and_then(|s| {
                        self.room
                            .as_ref()
                            .and_then(|r| r.lobby.seats.get(usize::from(s.0)))
                            .map(|seat| seat.name.as_str())
                    })
                    .filter(|n| !n.is_empty())
                    .unwrap_or("")
            };
            let label = if base_name.is_empty() {
                format!("Wizard {}", i + 1)
            } else if wz.is_local {
                format!("{base_name} (You)")
            } else {
                base_name.to_owned()
            };
            v.fam(
                ids::HUD_WIZARD_HP,
                i,
                UiNode::new(Role::Hud, label).val(wz.hp.to_string()),
            );
            if let Some((kind, _)) = wz.stain {
                v.fam(
                    ids::HUD_WIZARD_STAIN,
                    i,
                    UiNode::new(Role::Hud, "Stain").val(format!("{kind:?}")),
                );
            }
            if wz.danger {
                v.fam(ids::HUD_WIZARD_DANGER, i, UiNode::new(Role::Hud, "!"));
            }
        }
        if sandbox {
            v.put(
                ids::HUD_SANDBOX_TOOLBAR,
                UiNode::new(Role::Panel, "Alchemy Lab"),
            );
            v.put(
                ids::TOGGLE_SANDBOX_INF_MANA,
                UiNode::new(Role::Toggle, "Infinite Mana").sel(h.inf_mana),
            );
            let mat = self
                .cat
                .tables
                .mat(sim::MatId(h.paint_mat))
                .map_or(String::new(), |p| p.name.clone());
            v.put(
                ids::SELECT_SANDBOX_PAINT_MAT,
                UiNode::new(Role::Select, "Live Paint Material").val(mat),
            );
            v.put(
                ids::BTN_SANDBOX_SPAWN_DUMMY,
                UiNode::new(Role::Button, "Spawn Dummy"),
            );
            v.put(
                ids::BTN_SANDBOX_RESET,
                UiNode::new(Role::Button, "Reset Arena"),
            );
            v.put(
                ids::BTN_SANDBOX_FORGE,
                UiNode::new(Role::Button, "Open Spellforge"),
            );
        }
    }

    pub(super) fn view_hud_modal(&self, v: &mut View, m: Modal) {
        let h = &self.hud;
        match m {
            Modal::Pause => {
                v.put(ids::BTN_PAUSE_RESUME, UiNode::new(Role::Button, "Resume"));
                let online = self
                    .room
                    .as_ref()
                    .is_some_and(|r| r.kind != super::lobby::RoomKind::Local);
                if online && !h.sandbox {
                    v.put(
                        ids::BADGE_PAUSE_LIVE_CLOCK,
                        UiNode::new(Role::Badge, "The turn timer keeps running online"),
                    );
                }
                v.put(
                    ids::BTN_PAUSE_CONTROLS,
                    UiNode::new(Role::Button, "Controls").sel(h.cheatsheet),
                );
                if h.cheatsheet {
                    v.put(
                        ids::PANEL_PAUSE_CHEATSHEET,
                        UiNode::new(
                            Role::Panel,
                            "A/D walk · W/Space hover · 1–4 wands · Q swift · Esc pause",
                        ),
                    );
                }
                v.put(
                    ids::BTN_PAUSE_SETTINGS,
                    UiNode::new(Role::Button, "Settings"),
                );
                v.put(
                    ids::BTN_PAUSE_FORFEIT,
                    UiNode::new(
                        Role::Button,
                        if h.sandbox {
                            "Exit Alchemy Lab"
                        } else {
                            "Forfeit"
                        },
                    ),
                );
            }
            Modal::ConfirmForfeit => {
                v.put(
                    ids::BTN_FORFEIT_CONFIRM,
                    UiNode::new(Role::Button, "Confirm"),
                );
                v.put(ids::BTN_FORFEIT_CANCEL, UiNode::new(Role::Button, "Cancel"));
            }
            Modal::PostMatch => {
                let post = h.post.as_ref();
                let winner = match post.and_then(|p| p.outcome) {
                    Some(sim::Outcome::Win(team)) => {
                        let names: Vec<String> = post
                            .map(|p| {
                                p.rows
                                    .iter()
                                    .filter(|r| r.team == team)
                                    .map(|r| r.name.clone())
                                    .collect()
                            })
                            .unwrap_or_default();
                        format!("{} — Last Occultist Standing", names.join(" & "))
                    }
                    Some(sim::Outcome::Draw) => "Mutual Annihilation — Draw".to_owned(),
                    None => "No Contest".to_owned(),
                };
                v.put(
                    ids::READOUT_POST_WINNER,
                    UiNode::new(Role::Readout, "Winner").val(winner),
                );
                let rows = post.map_or(0, |p| p.rows.len());
                let table = post
                    .map(|p| {
                        p.rows
                            .iter()
                            .map(|r| {
                                format!(
                                    "{}: survived {}s, dealt {}, env {}, self {}, KOs {}",
                                    r.name,
                                    r.survived_ticks / sim::TICKS_PER_SECOND,
                                    r.damage_dealt,
                                    r.env_damage,
                                    r.self_damage,
                                    r.kos
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                v.put(
                    ids::LIST_POST_STATS,
                    UiNode::new(Role::List, format!("{rows} wizards")).val(table),
                );
                if let Some(hl) = post.and_then(|p| p.highlight.clone()) {
                    v.put(ids::BADGE_POST_HIGHLIGHT, UiNode::new(Role::Badge, hl));
                }
                v.put(
                    ids::BTN_POST_REMATCH,
                    UiNode::new(Role::Button, "Rematch").on(self.room.is_some()),
                );
                v.put(
                    ids::BTN_POST_MAIN_MENU,
                    UiNode::new(Role::Button, "Main Menu"),
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use proto::{ConnId, LevelAck, LobbySeat, LobbyState, RoomCode, SeatKind};
    use sim::{MatchConfig, SeatId, TeamId, TombstoneMask, TurnPhase, WizardId};

    use crate::{Catalog, HudFacts, HudWizard, UiAction, UiModel, ids};

    fn two_player_lobby() -> LobbyState {
        LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![
                LobbySeat {
                    name: "Morgana".into(),
                    kind: SeatKind::Human,
                    team: TeamId(0),
                    ready: true,
                    spellbook: None,
                    skin: None,
                    tombstone: TombstoneMask::SOLID,
                    owner: Some(ConnId(1)),
                    level_ack: LevelAck::Ok,
                },
                LobbySeat {
                    name: "Hecate".into(),
                    kind: SeatKind::Human,
                    team: TeamId(1),
                    ready: true,
                    spellbook: None,
                    skin: None,
                    tombstone: TombstoneMask::SOLID,
                    owner: Some(ConnId(2)),
                    level_ack: LevelAck::Ok,
                },
            ],
            started: true,
        }
    }

    #[test]
    fn enemy_turn_banner_and_roster_use_real_names_and_you_tag() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
            phase: Some(TurnPhase::Action),
            round: 1,
            active_seat: Some(SeatId(1)),
            active_wizard: Some(WizardId(1)),
            wizards: vec![
                HudWizard {
                    id: WizardId(0),
                    team: TeamId(0),
                    hp: 120,
                    mana: 100,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: "Morgana".into(),
                    seat: Some(SeatId(0)),
                    is_local: true,
                    is_active: false,
                },
                HudWizard {
                    id: WizardId(1),
                    team: TeamId(1),
                    hp: 95,
                    mana: 100,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: "Hecate".into(),
                    seat: Some(SeatId(1)),
                    is_local: false,
                    is_active: true,
                },
            ],
            ..HudFacts::default()
        })));
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Hecate's Turn")
        );
        assert_eq!(
            s.nodes[&ids::HUD_WIZARD_HP.at(0).unwrap()].label,
            "Morgana (You)"
        );
        assert_eq!(s.nodes[&ids::HUD_WIZARD_HP.at(1).unwrap()].label, "Hecate");
        assert!(!m.my_turn());
    }
}
