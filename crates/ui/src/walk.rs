//! Headless UI walking (tech §10.2–10.3): the suite interpreter, coverage (UI-2) and the
//! random crawler (UI-3, UI-4, UI-5, no panics).
//!
//! Suites are JSON files under `tests/ui/` (format in `tests/ui/README.md`). This module owns the
//! typed form ([`Suite`]); callers parse the text (`serde_json`), so the same structs serve the
//! `artificers-cli ui walk` CLI, the `ui` integration tests and, later, the wasm bridge's `coverage()`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ids::{self, Family, QaId};
use crate::shell::{HeadlessShell, PartyService, RoomService, SimService, Storage};
use crate::{CanvasOp, Role, UiAction, UiSnapshot};

/// Default wait timeout, in simulated milliseconds.
pub const WAIT_TIMEOUT_MS: u32 = 5000;
/// Simulated frame length while waiting.
pub const FRAME_MS: u32 = 16;

/// One suite file.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub setup: Setup,
    pub steps: Vec<Step>,
}

/// Service knobs for the headless shell.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    /// The fake relay refuses room creation.
    #[serde(default)]
    pub relay_down: bool,
    /// Layout the suite runs in (A–F: desktop, the default).
    #[serde(default)]
    pub layout: crate::LayoutMode,
    /// Browser viewport in CSS px for this suite, if not the walker's default.
    #[serde(default)]
    pub viewport: Option<(u32, u32)>,
}

/// One step: exactly one of `do`, `wait`, `expect` (or only a `note`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// `click`, `hover`, `type`, `select`, `key`, `capture`, `unbind`, `drag`, `canvas`, `hold`, `tick`, `reload`.
    #[serde(rename = "do", default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<QaId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `capture`: canonical input string (`"key:KeyV"`, `"mouse:0"`, `"key:Escape"`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<QaId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<QaId>,
    /// `drag` in the browser: held over this node until `to` comes into view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<QaId>,
    /// Canvas op: `click_at`, `tap_at` (a one-finger tap in the browser), `paint`, `drag_path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Vec<(i32, i32)>>,
    /// `hold`: press (`true`) or release (`false`) a `Role::Hold` node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<bool>,
    /// `tick`: simulated milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<Wait>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    /// Free text, ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Wait (by condition, never by sleep) until the shell is settled and/or a state holds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    #[serde(default)]
    pub settled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Expect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
}

/// Assertions on the current snapshot. Every given field must hold.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<QaId>,
    /// The exact modal stack, bottom to top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modals: Option<Vec<QaId>>,
    /// A node that must be visible; the fields below refine it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<QaId>,
    /// Nodes that must all be visible (and match `enabled`, if set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<QaId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_contains: Option<String>,
    /// `true`: `error_text` is set; `false`: it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_error: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_text_contains: Option<String>,
    /// Nodes that must not be visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absent: Option<Vec<QaId>>,
    /// An option of a select or slider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<OptionExpect>,
    /// UI-6: nothing leaked (no modal, room, match, running physics, pending request, stale
    /// error).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_leaks: Option<bool>,
    /// The last copied text contains this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard_contains: Option<String>,
    /// Persisted storage holds this key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionExpect {
    pub id: QaId,
    pub label: String,
    pub enabled: bool,
}

/// What a walk saw and touched (UI-2).
#[derive(Clone, Debug, Default)]
pub struct Coverage {
    pub visible: BTreeSet<QaId>,
    pub activated: BTreeSet<QaId>,
    /// Ids seen visible and enabled with an actionable role.
    pub actionable: BTreeSet<QaId>,
}

impl Coverage {
    pub fn observe(&mut self, snap: &UiSnapshot) {
        if !self.visible.contains(&snap.active_screen) {
            self.visible.insert(snap.active_screen.clone());
        }
        for (id, n) in &snap.nodes {
            if !self.visible.contains(id) {
                self.visible.insert(id.clone());
            }
            if n.enabled && is_actionable(id, n.role) && !self.actionable.contains(id) {
                self.actionable.insert(id.clone());
            }
        }
    }

    pub fn merge(&mut self, other: &Coverage) {
        self.visible.extend(other.visible.iter().cloned());
        self.activated.extend(other.activated.iter().cloned());
        self.actionable.extend(other.actionable.iter().cloned());
    }

    /// The UI-2 report for the default desktop layout (`Both + Desktop`).
    pub fn report(&self) -> CoverageReport {
        self.report_for(crate::LayoutMode::Desktop)
    }

    /// The UI-2 report for `layout` against per-id [`crate::Scope`] (mobile spec §7.1):
    /// `Desktop` owes `Both + Desktop`, `CompactTouch` owes `Both + CompactTouch`. Open families
    /// (ids that come from content) count the members a walk saw.
    pub fn report_for(&self, layout: crate::LayoutMode) -> CoverageReport {
        let exempt: BTreeSet<&str> = EXEMPT.iter().map(|(id, _)| *id).collect();
        let mut registry: BTreeSet<QaId> = ids::FIXED
            .iter()
            .filter(|f| f.scope().includes(layout))
            .map(|f| f.id())
            .collect();
        for fam in ids::FAMILIES {
            if fam.family != Family::Open {
                registry.extend(
                    fam.all()
                        .into_iter()
                        .filter(|id| id.scope().includes(layout)),
                );
            }
        }
        registry.extend(
            self.visible
                .iter()
                .filter(|id| {
                    id.scope().includes(layout)
                        && ids::FAMILIES.iter().any(|f| {
                            f.family == Family::Open
                                && id
                                    .as_str()
                                    .strip_prefix(f.prefix)
                                    .is_some_and(|r| r.starts_with('.'))
                        })
                })
                .cloned(),
        );
        let counted: Vec<&QaId> = registry
            .iter()
            .filter(|id| !exempt.contains(id.as_str()))
            .collect();
        let unseen: Vec<QaId> = counted
            .iter()
            .filter(|id| !self.visible.contains(**id))
            .map(|id| (*id).clone())
            .collect();
        let actionable: Vec<&QaId> = self
            .actionable
            .iter()
            .filter(|id| id.scope().includes(layout) && !exempt.contains(id.as_str()))
            .collect();
        let unactivated: Vec<QaId> = actionable
            .iter()
            .filter(|id| !self.activated.contains(**id))
            .map(|id| (*id).clone())
            .collect();
        CoverageReport {
            registry: counted.len(),
            exempt: registry.len() - counted.len(),
            visible: counted.len() - unseen.len(),
            actionable: actionable.len(),
            activated: actionable.len() - unactivated.len(),
            unseen,
            unactivated,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CoverageReport {
    /// Registered ids counted (exemptions excluded).
    pub registry: usize,
    pub exempt: usize,
    pub visible: usize,
    pub actionable: usize,
    pub activated: usize,
    pub unseen: Vec<QaId>,
    pub unactivated: Vec<QaId>,
}

impl core::fmt::Display for CoverageReport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let pct = |a: usize, b: usize| (a * 100).checked_div(b).unwrap_or(100);
        write!(
            f,
            "visible {}/{} registered ids ({}%), activated {}/{} actionable ({}%), {} exempt",
            self.visible,
            self.registry,
            pct(self.visible, self.registry),
            self.activated,
            self.actionable,
            pct(self.activated, self.actionable),
            self.exempt
        )
    }
}

/// UI-2 exemptions: ids the headless stubs cannot produce yet, with the reason.
pub const EXEMPT: &[(&str, &str)] = &[
    (
        "toast.lobby.unconfirmed",
        "return after a split Live Trial needs a relay (LIVE_RELOAD_SPLIT=1 in live-reload-e2e)",
    ),
    (
        "panel.seat.open",
        "the stub stores no seat; the_lab_offers_the_way_back_to_a_stored_seat runs in client tests, and lost-picture.sh tabs presses it",
    ),
    (
        "btn.seat.return",
        "the stub stores no seat; the_lab_offers_the_way_back_to_a_stored_seat runs in client tests, and lost-picture.sh tabs presses it",
    ),
    (
        "btn.page.reload",
        "only on an outdated page in a browser; an_outdated_page_offers_a_reload_and_nothing_that_cannot_work clicks it",
    ),
    (
        "toast.lobby.outdated",
        "the stub's rooms always speak the page's version; an_outdated_page_reads_that_it_must_reload runs in client tests",
    ),
    (
        "toast.lobby.late_return",
        "the stub has no stored-seat reload; only_a_late_seat_refusal_gives_one_notice runs in client tests, and LIVE_RELOAD_LATE=1 runs the real refusal in live-reload-e2e",
    ),
    (
        "toast.lobby.host_left",
        "needs a room-closed event from the transport (F1/D3)",
    ),
    (
        "badge.lobby.peer_dropped",
        "the stub lobby never drops a peer (F1 RoomCore)",
    ),
    (
        "readout.lobby.llm_token.0",
        "seat 0 is the admin's own human seat in stub rooms, never an LLM Harness Slot",
    ),
    (
        "btn.lobby.copy_llm_token.0",
        "seat 0 is the admin's own human seat in stub rooms, never an LLM Harness Slot",
    ),
    (
        "btn.lobby.kick.0",
        "seat 0 is the admin in stub rooms and an admin cannot kick itself; needs admin migration (F1)",
    ),
    (
        "err.lobby.invalid_spellbook",
        "the lobby only offers valid books; needs a room that hands back an invalid one (F1/B1)",
    ),
    (
        "badge.hud.cast_warn",
        "turn-start auto-selects the first ready spell (MF-P2-1); touch-only walks cannot select disabled CD slots",
    ),
    (
        "hud.artificer.0.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.1.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.2.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.3.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.4.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.5.stain",
        "scripted sim applies no stains (A2)",
    ),
    (
        "hud.artificer.0.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "hud.artificer.1.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "hud.artificer.2.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "hud.artificer.3.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "hud.artificer.4.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "hud.artificer.5.danger",
        "scripted sim raises no danger (A2)",
    ),
    (
        "palette.canvas.mat.17",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.18",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.19",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.20",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.21",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.22",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.23",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.24",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.25",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.26",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "palette.canvas.mat.27",
        "stub catalog has 16 paintable materials (B1)",
    ),
    (
        "btn.hud.touch.cancel_cast",
        "needs live slingshot charging in HudFacts (Mob-1)",
    ),
    (
        "btn.party.join_practice",
        "nobody practises in stub parties; a_friend_in_practice_can_be_joined_from_their_entry covers it",
    ),
    (
        "btn.party.kick.0",
        "slot 0 is the leader's own party slot in stub parties (CannotKickSelf)",
    ),
    (
        "btn.party.promote.0",
        "slot 0 is the leader's own party slot in stub parties",
    ),
    (
        "btn.party.kick.2",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.kick.3",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.kick.4",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.kick.5",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.kick.6",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.kick.7",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.2",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.3",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.4",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.5",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.6",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
    (
        "btn.party.promote.7",
        "stub 2-member party has slots 0..2; slots 2..8 require 3+ live relay peers",
    ),
];

/// Roles a walker activates (plus two clickable badges).
pub fn is_actionable(id: &QaId, role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Toggle
            | Role::Tab
            | Role::TextInput
            | Role::Select
            | Role::Slider
            | Role::Slot
            | Role::Card
            | Role::Swatch
            | Role::Tool
            | Role::Canvas
            | Role::Hold
    ) || matches!(
        id.as_str(),
        "badge.title.profile_preview" | "badge.canvas.validator"
    )
}

// ---------------------------------------------------------------------------------------------
// Suite interpreter

/// Result of one suite.
#[derive(Clone, Debug)]
pub struct SuiteResult {
    pub name: String,
    pub steps_run: usize,
    /// `(step index, message)` of the first failure.
    pub failure: Option<(usize, String)>,
    pub coverage: Coverage,
}

impl SuiteResult {
    pub fn passed(&self) -> bool {
        self.failure.is_none()
    }
}

/// Runs a suite on a fresh stub shell.
pub fn run_suite(suite: &Suite) -> SuiteResult {
    run_suite_on(suite, HeadlessShell::stub())
}

/// Exercise real boot states such as a fresh guest or an unaccepted invite
/// before playing the same input steps as a normal walk.
pub fn run_suite_on(suite: &Suite, mut shell: HeadlessShell) -> SuiteResult {
    shell.rooms.relay_up = !suite.setup.relay_down;
    shell.set_layout(suite.setup.layout);
    let mut cov = Coverage::default();
    cov.observe(&shell.snapshot());
    for (i, step) in suite.steps.iter().enumerate() {
        if let Err(msg) = run_step(&mut shell, step, &mut cov) {
            return SuiteResult {
                name: suite.name.clone(),
                steps_run: i + 1,
                failure: Some((i, msg)),
                coverage: cov,
            };
        }
        cov.observe(&shell.snapshot());
    }
    SuiteResult {
        name: suite.name.clone(),
        steps_run: suite.steps.len(),
        failure: None,
        coverage: cov,
    }
}

fn need<T: Clone>(v: &Option<T>, what: &str) -> Result<T, String> {
    v.clone().ok_or_else(|| format!("step needs `{what}`"))
}

fn usable(shell: &HeadlessShell, id: &QaId) -> Result<(), String> {
    match shell.snapshot().nodes.get(id) {
        None => Err(format!("{id} is not visible")),
        Some(n) if !n.enabled => Err(format!("{id} is disabled")),
        Some(_) => Ok(()),
    }
}

fn run_step(shell: &mut HeadlessShell, step: &Step, cov: &mut Coverage) -> Result<(), String> {
    let given = [
        step.action.is_some(),
        step.wait.is_some(),
        step.expect.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if given == 0 && step.note.is_some() {
        return Ok(());
    }
    if given != 1 {
        return Err("a step needs exactly one of `do`, `wait`, `expect`".into());
    }
    if let Some(e) = &step.expect {
        return check(shell, e);
    }
    if let Some(w) = &step.wait {
        let timeout = w.timeout_ms.unwrap_or(WAIT_TIMEOUT_MS);
        let mut waited = 0;
        loop {
            let settled_ok = !w.settled || shell.settled();
            let until_ok = w.until.as_ref().is_none_or(|u| check(shell, u).is_ok());
            if settled_ok && until_ok {
                return Ok(());
            }
            if waited >= timeout {
                let why = w
                    .until
                    .as_ref()
                    .and_then(|u| check(shell, u).err())
                    .unwrap_or_else(|| "not settled".into());
                return Err(format!("wait timed out after {timeout} ms: {why}"));
            }
            shell.tick(FRAME_MS);
            cov.observe(&shell.snapshot());
            waited += FRAME_MS;
        }
    }
    let action = need(&step.action, "do")?;
    let ui = match action.as_str() {
        "click" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            cov.activated.insert(id.clone());
            UiAction::Click(id)
        }
        // One tap on a card of the library, which only explains it.
        "ask" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            UiAction::Inspect(Some(id))
        }
        "hover" => {
            let id = need(&step.id, "id")?;
            if !shell.snapshot().nodes.contains_key(&id) {
                return Err(format!("{id} is not visible"));
            }
            UiAction::Hover(id)
        }
        "type" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            cov.activated.insert(id.clone());
            UiAction::Type {
                id,
                text: need(&step.text, "text")?,
            }
        }
        "select" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            let option = need(&step.option, "option")?;
            let opts = shell.model.options(&id);
            match opts.iter().find(|(o, _)| *o == option) {
                None => return Err(format!("{id} has no option {option:?} (has {opts:?})")),
                Some((_, false)) => return Err(format!("{id} option {option:?} is disabled")),
                Some(_) => {}
            }
            cov.activated.insert(id.clone());
            UiAction::Select { id, option }
        }
        "key" => {
            let key = need(&step.key, "key")?;
            if let Some(id) = shell.model.key_target(&key)
                && shell.snapshot().nodes.get(&id).is_some_and(|n| n.enabled)
            {
                cov.activated.insert(id);
            }
            UiAction::Key(key)
        }
        "capture" => {
            let input = need(&step.input, "input")?;
            UiAction::CaptureInput(input)
        }
        "unbind" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            let Some((action, slot)) = crate::keys::parse_bind_qa_id(id.as_str()) else {
                return Err(format!("{id} is not a keybind slot"));
            };
            cov.activated.insert(id);
            UiAction::Unbind { action, slot }
        }
        "drag" => {
            let from = need(&step.from, "from")?;
            let to = need(&step.to, "to")?;
            usable(shell, &from)?;
            if !shell.snapshot().nodes.contains_key(&to) {
                return Err(format!("{to} is not visible"));
            }
            cov.activated.insert(from.clone());
            UiAction::Drag { from, to }
        }
        "canvas" => {
            let id = need(&step.id, "id")?;
            usable(shell, &id)?;
            let op = match need(&step.op, "op")?.as_str() {
                // Headless has no fingers: a tap is a click at the same point.
                "click_at" | "tap_at" => CanvasOp::ClickAt {
                    x: need(&step.x, "x")?,
                    y: need(&step.y, "y")?,
                },
                "paint" => CanvasOp::Paint {
                    x: need(&step.x, "x")?,
                    y: need(&step.y, "y")?,
                },
                "drag_path" => CanvasOp::DragPath(need(&step.path, "path")?),
                other => return Err(format!("unknown canvas op {other}")),
            };
            cov.activated.insert(id.clone());
            UiAction::Canvas { id, op }
        }
        "hold" => {
            let id = need(&step.id, "id")?;
            let down = need(&step.down, "down")?;
            if down {
                usable(shell, &id)?;
                cov.activated.insert(id.clone());
            }
            UiAction::Hold { id, down }
        }
        "tick" => {
            let mut left = need(&step.ms, "ms")?;
            while left > 0 {
                let dt = left.min(FRAME_MS);
                shell.tick(dt);
                cov.observe(&shell.snapshot());
                left -= dt;
            }
            return Ok(());
        }
        "reload" => {
            let layout = shell.model.layout();
            *shell = shell.reload();
            shell.set_layout(layout);
            return Ok(());
        }
        other => return Err(format!("unknown action {other}")),
    };
    shell.act(ui);
    Ok(())
}

/// Checks an expectation against the current state.
pub fn check<R: RoomService, S: Storage, M: SimService, P: PartyService>(
    shell: &HeadlessShell<R, S, M, P>,
    e: &Expect,
) -> Result<(), String> {
    let snap = shell.snapshot();
    if let Some(s) = &e.screen
        && snap.active_screen != *s
    {
        return Err(format!("screen is {}, expected {s}", snap.active_screen));
    }
    if let Some(m) = &e.modals
        && snap.open_modals != *m
    {
        return Err(format!("modals are {:?}, expected {m:?}", snap.open_modals));
    }
    if let Some(list) = &e.nodes {
        for id in list {
            let Some(n) = snap.nodes.get(id) else {
                return Err(format!("{id} is not visible"));
            };
            if let Some(en) = e.enabled
                && n.enabled != en
            {
                return Err(format!("{id} enabled is {}, expected {en}", n.enabled));
            }
        }
    }
    if let Some(id) = &e.node {
        let Some(n) = snap.nodes.get(id) else {
            return Err(format!("{id} is not visible"));
        };
        let val = n.value.clone().unwrap_or_default();
        if let Some(en) = e.enabled
            && n.enabled != en
        {
            return Err(format!("{id} enabled is {}, expected {en}", n.enabled));
        }
        if let Some(sel) = e.selected
            && n.selected != sel
        {
            return Err(format!("{id} selected is {}, expected {sel}", n.selected));
        }
        if let Some(v) = &e.value
            && n.value.as_deref() != Some(v.as_str())
        {
            return Err(format!("{id} value is {:?}, expected {v:?}", n.value));
        }
        if let Some(v) = &e.value_contains
            && !val.contains(v.as_str())
        {
            return Err(format!("{id} value {val:?} does not contain {v:?}"));
        }
        if let Some(v) = &e.label_contains
            && !n.label.contains(v.as_str())
        {
            return Err(format!("{id} label {:?} does not contain {v:?}", n.label));
        }
        if let Some(h) = e.has_error
            && n.error_text.is_some() != h
        {
            return Err(format!("{id} error_text is {:?}", n.error_text));
        }
        if let Some(v) = &e.error_text_contains {
            let t = n.error_text.clone().unwrap_or_default();
            if !t.contains(v.as_str()) {
                return Err(format!("{id} error_text {t:?} does not contain {v:?}"));
            }
        }
    }
    if let Some(list) = &e.absent
        && let Some(id) = list.iter().find(|id| snap.nodes.contains_key(*id))
    {
        return Err(format!("{id} is visible, expected absent"));
    }
    if let Some(o) = &e.option {
        let opts = shell.model.options(&o.id);
        match opts.iter().find(|(l, _)| *l == o.label) {
            None => return Err(format!("{} has no option {:?}", o.id, o.label)),
            Some((_, en)) if *en != o.enabled => {
                return Err(format!(
                    "{} option {:?} enabled is {en}, expected {}",
                    o.id, o.label, o.enabled
                ));
            }
            Some(_) => {}
        }
    }
    if e.no_leaks == Some(true) {
        let leaks = shell.model.leaks();
        if !leaks.is_empty() {
            return Err(format!("leaked state: {leaks:?}"));
        }
    }
    if let Some(c) = &e.clipboard_contains {
        let got = shell.clipboard.clone().unwrap_or_default();
        if !got.contains(c.as_str()) {
            return Err(format!("clipboard {got:?} does not contain {c:?}"));
        }
    }
    if let Some(k) = &e.stored
        && shell.storage.load(k).is_none()
    {
        return Err(format!("storage has no key {k:?}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Crawler

/// Crawler result.
#[derive(Clone, Debug, Default)]
pub struct CrawlReport {
    pub steps: u32,
    pub violations: Vec<String>,
    pub coverage: Coverage,
    /// Distinct `(screen, top modal)` states visited.
    pub states: usize,
}

/// Texts the crawler types: empty, junk, and values that pass each form's validation.
const TEXTS: &[&str] = &[
    "",
    "x",
    "Morgana",
    "234567",
    "ffffff",
    "AB",
    "arp1-invite-1",
    "arp1-answer-1",
    "arp1-answer-ice",
    "bsb1.deadbeef",
    "not a code",
    "#00000000",
    "#c0ffee",
    "Forgot about the oil.",
    "a very long string that overflows every field in the interface",
];
const KEYS: &[&str] = &[
    "Escape",
    "Enter",
    "KeyR",
    "KeyE",
    "KeyQ",
    "Digit1",
    "Digit3",
    "Digit5",
    "Digit6",
    "Digit7",
    "Space",
    "KeyM",
    "KeyB",
    "KeyG",
    "BracketRight",
    "Ctrl+KeyZ",
];
/// UI-4 bound.
pub const TITLE_WITHIN: usize = 6;
/// UI-4 is checked every this many steps (it explores).
const UI4_EVERY: u32 = 20;

struct Rng(u64, u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.1 = self.1.wrapping_add(1);
        sim::rng::rng(self.0, self.1, 0, 0, 7)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { self.next() as usize % n }
    }
}

/// Every action the crawler could take from `snap`.
fn candidates(shell: &HeadlessShell, snap: &UiSnapshot, rng: &mut Rng) -> Vec<UiAction> {
    let mut out = Vec::new();
    for (id, n) in &snap.nodes {
        if !n.enabled || !is_actionable(id, n.role) {
            continue;
        }
        match n.role {
            Role::TextInput => out.push(UiAction::Type {
                id: id.clone(),
                text: TEXTS[rng.below(TEXTS.len())].to_owned(),
            }),
            Role::Select | Role::Slider => {
                let opts: Vec<String> = shell
                    .model
                    .options(id)
                    .into_iter()
                    .filter(|(_, e)| *e)
                    .map(|(o, _)| o)
                    .collect();
                if !opts.is_empty() {
                    out.push(UiAction::Select {
                        id: id.clone(),
                        option: opts[rng.below(opts.len())].clone(),
                    });
                }
            }
            Role::Canvas => {
                let (x, y) = (rng.below(160) as i32, rng.below(120) as i32);
                let op = match rng.below(3) {
                    0 => CanvasOp::ClickAt { x, y },
                    1 => CanvasOp::Paint { x, y },
                    _ => CanvasOp::DragPath(vec![(x, y), (x + 9, y + 3)]),
                };
                out.push(UiAction::Canvas { id: id.clone(), op });
            }
            Role::Slot | Role::Card => {
                out.push(UiAction::Click(id.clone()));
                if let Some(to) = ids::SLOT_CRAFT_RUNE.at(rng.below(5) as u16) {
                    out.push(UiAction::Drag {
                        from: id.clone(),
                        to,
                    });
                }
            }
            Role::Hold => out.push(UiAction::Hold {
                id: id.clone(),
                down: !n.selected,
            }),
            _ => out.push(UiAction::Click(id.clone())),
        }
    }
    out.push(UiAction::Key(KEYS[rng.below(KEYS.len())].to_owned()));
    out
}

/// Is `screen.title` (with no modal) reachable within [`TITLE_WITHIN`] actions (UI-4)?
/// Breadth-first over the "way out" actions: `Escape` and enabled back/cancel/close/leave/exit/
/// confirm controls, waiting for pending requests between actions as a player would.
pub fn title_reachable(shell: &HeadlessShell) -> bool {
    fn at_title(s: &HeadlessShell) -> bool {
        let snap = s.snapshot();
        snap.active_screen == ids::SCREEN_TITLE.id() && snap.open_modals.is_empty()
    }
    const OUT: &[&str] = &[
        "cancel",
        "close",
        "leave",
        "exit",
        "save_back",
        "main_menu",
        "resume",
        "forfeit",
        "forfeit.confirm",
        "discard.confirm",
    ];
    let mut frontier = vec![shell.clone()];
    for _ in 0..TITLE_WITHIN {
        if frontier.iter().any(at_title) {
            return true;
        }
        let mut next = Vec::new();
        for s in &frontier {
            let snap = s.snapshot();
            let mut moves = vec![UiAction::Key("Escape".into())];
            for (id, n) in &snap.nodes {
                if n.enabled
                    && n.role == Role::Button
                    && OUT.iter().any(|o| id.as_str().ends_with(o))
                {
                    moves.push(UiAction::Click(id.clone()));
                }
            }
            for m in moves {
                let mut c = s.clone();
                c.act(m);
                for _ in 0..50 {
                    if c.settled() {
                        break;
                    }
                    c.tick(250);
                }
                next.push(c);
            }
        }
        // Dedupe by visible state so the frontier stays small.
        let mut seen = BTreeSet::new();
        next.retain(|s| {
            let snap = s.snapshot();
            seen.insert((snap.active_screen, snap.open_modals))
        });
        frontier = next;
    }
    frontier.iter().any(at_title)
}

/// Random crawl from a fresh stub shell (tech §10.2 crawler) in the default desktop layout.
pub fn crawl(seed: u64, steps: u32) -> CrawlReport {
    crawl_layout(seed, steps, crate::LayoutMode::Desktop)
}

/// Random crawl from a fresh stub shell in `layout`.
pub fn crawl_layout(seed: u64, steps: u32, layout: crate::LayoutMode) -> CrawlReport {
    let mut shell = HeadlessShell::stub();
    shell.set_layout(layout);
    let mut rng = Rng(seed, 0);
    let mut report = CrawlReport::default();
    // Per clicked id: (activations, activations that changed state or emitted effects).
    let mut effect: BTreeMap<QaId, (u32, u32)> = BTreeMap::new();
    let mut states = BTreeSet::new();
    for step in 0..steps {
        let before = shell.snapshot();
        report.coverage.observe(&before);
        states.insert((
            before.active_screen.clone(),
            before.open_modals.last().cloned(),
        ));
        let action = if rng.below(8) == 0 {
            UiAction::Tick {
                dt_ms: 16 + rng.below(2000) as u32,
            }
        } else {
            let c = candidates(&shell, &before, &mut rng);
            c[rng.below(c.len())].clone()
        };
        match &action {
            UiAction::Click(id)
            | UiAction::Type { id, .. }
            | UiAction::Select { id, .. }
            | UiAction::Canvas { id, .. }
            | UiAction::Drag { from: id, .. }
            | UiAction::Hold { id, down: true } => {
                report.coverage.activated.insert(id.clone());
            }
            UiAction::Key(k) => {
                if let Some(id) = shell.model.key_target(k)
                    && before.nodes.get(&id).is_some_and(|n| n.enabled)
                {
                    report.coverage.activated.insert(id);
                }
            }
            _ => {}
        }
        let n_effects = shell.effects.len();
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match action.clone() {
                UiAction::Tick { dt_ms } => shell.tick(dt_ms),
                a => shell.act(a),
            }));
        if outcome.is_err() {
            report
                .violations
                .push(format!("step {step}: panic on {action:?}"));
            break;
        }
        let after = shell.snapshot();
        // UI-3: a rejection names an err/badge node that is now visible.
        if let Some(err) = shell.model.last_rejection() {
            let ok = (err.as_str().starts_with("err.") || err.as_str().starts_with("badge."))
                && after.nodes.contains_key(err);
            if !ok {
                report.violations.push(format!(
                    "UI-3 step {step}: {action:?} was rejected with {err}, which is not visible"
                ));
            }
        }
        // UI-5 bookkeeping (clicks only: retyping the same text is a legitimate no-op, and so is
        // clicking the tab, tool or option that is already selected).
        if let UiAction::Click(id) = &action
            && !before.nodes.get(id).is_some_and(|n| n.selected)
        {
            let changed = after != before
                || shell.effects.len() != n_effects
                || shell.model.last_rejection().is_some();
            let e = effect.entry(id.clone()).or_default();
            e.0 += 1;
            e.1 += u32::from(changed);
        }
        // UI-4.
        if step % UI4_EVERY == 0 && !title_reachable(&shell) {
            report.violations.push(format!(
                "UI-4 step {step}: screen.title not reachable within {TITLE_WITHIN} actions from {} {:?}",
                after.active_screen, after.open_modals
            ));
        }
        // Keep the effect log bounded on long crawls.
        if shell.effects.len() > 4096 {
            shell.effects.clear();
        }
        report.steps = step + 1;
    }
    report.coverage.observe(&shell.snapshot());
    for (id, (n, changed)) in effect {
        if n >= 3 && changed == 0 {
            report.violations.push(format!(
                "UI-5: {id} was activated {n} times and never changed state or emitted an effect"
            ));
        }
    }
    report.states = states.len();
    report
}
