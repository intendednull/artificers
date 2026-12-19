//! Keybind registry and default binding table (`Keys-0`, `docs/handoff/seats-and-keys-spec.md` §2).
//!
//! Bevy-free: `ui` owns the action registry, contexts, conflict rules, and active binding table;
//! `client` only translates Bevy `KeyCode` / `MouseButton` to W3C input strings (`key:KeyQ`,
//! `mouse:0`) and queries this table. No hardcoded match keys live in `client`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Device-local `localStorage` key for user keybind overrides (seats-and-keys-spec §2.1).
pub const STORAGE_KEY: &str = "artificers.keys.v1";
/// Maximum byte length accepted when loading persisted keybinds.
pub const MAX_STORAGE_BYTES: usize = 8192;
/// Current JSON schema version for `artificers.keys.v1`.
pub const FORMAT_VERSION: u32 = 1;

/// Input context. Contexts that can be active at the same time are checked against each other for
/// conflicts: `Match` with `CameraUi`, and `Editors` with `CameraUi`. `Match` and `Editors` never
/// conflict (seats-and-keys-spec §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyContext {
    Match,
    CameraUi,
    Editors,
}

impl KeyContext {
    /// Human-readable section heading for Settings → Controls.
    pub const fn label(self) -> &'static str {
        match self {
            KeyContext::Match => "Match",
            KeyContext::CameraUi => "Camera & UI",
            KeyContext::Editors => "Editors",
        }
    }

    /// Whether two actions in these contexts can be active simultaneously and therefore conflict.
    pub const fn conflicts_with(self, other: KeyContext) -> bool {
        !matches!(
            (self, other),
            (KeyContext::Match, KeyContext::Editors) | (KeyContext::Editors, KeyContext::Match)
        )
    }
}

/// Every bindable gameplay / camera / UI action (`Keys-0`, seats-and-keys-spec §2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum KeyAction {
    MoveLeft,
    MoveRight,
    Hover,
    Down,
    Spell1,
    Spell2,
    Spell3,
    Spell4,
    Spell5,
    Ultimate1,
    Ultimate2,
    Swift,
    Cast,
    CancelOrPan,
    PassTurn,
    CenterCamera,
    Overview,
    CastLog,
    PinInspect,
    Pause,
}

impl KeyAction {
    /// Stable serialized id (`seats-and-keys-spec.md` §2.1).
    pub const fn id(self) -> &'static str {
        self.spec().id
    }

    pub const fn spec(self) -> &'static ActionSpec {
        let mut i = 0;
        while i < ACTION_REGISTRY.len() {
            if ACTION_REGISTRY[i].action as u8 == self as u8 {
                return &ACTION_REGISTRY[i];
            }
            i += 1;
        }
        &ACTION_REGISTRY[0]
    }

    /// Flat spell slot `0..=6` for spell-select actions, else `None`.
    pub const fn spell_slot(self) -> Option<u8> {
        match self {
            KeyAction::Spell1 => Some(0),
            KeyAction::Spell2 => Some(1),
            KeyAction::Spell3 => Some(2),
            KeyAction::Spell4 => Some(3),
            KeyAction::Spell5 => Some(4),
            KeyAction::Ultimate1 => Some(5),
            KeyAction::Ultimate2 => Some(6),
            _ => None,
        }
    }

    /// The `KeyAction` for flat spell slot `0..=6`.
    pub const fn for_spell_slot(slot: u8) -> Option<KeyAction> {
        match slot {
            0 => Some(KeyAction::Spell1),
            1 => Some(KeyAction::Spell2),
            2 => Some(KeyAction::Spell3),
            3 => Some(KeyAction::Spell4),
            4 => Some(KeyAction::Spell5),
            5 => Some(KeyAction::Ultimate1),
            6 => Some(KeyAction::Ultimate2),
            _ => None,
        }
    }

    /// Look up an action by its stable string id.
    pub fn from_id(id: &str) -> Option<KeyAction> {
        ACTION_REGISTRY
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.action)
    }
}

/// Static descriptor of one action in [`ACTION_REGISTRY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionSpec {
    pub action: KeyAction,
    pub id: &'static str,
    pub label: &'static str,
    pub context: KeyContext,
    pub defaults: [Option<&'static str>; 2],
    pub rebindable: bool,
}

/// Canonical action table in registry order (seats-and-keys-spec §2.3).
pub const ACTION_REGISTRY: &[ActionSpec] = &[
    ActionSpec {
        action: KeyAction::MoveLeft,
        id: "match.move_left",
        label: "Move Left",
        context: KeyContext::Match,
        defaults: [Some("key:KeyA"), Some("key:ArrowLeft")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::MoveRight,
        id: "match.move_right",
        label: "Move Right",
        context: KeyContext::Match,
        defaults: [Some("key:KeyD"), Some("key:ArrowRight")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Hover,
        id: "match.hover",
        label: "Hover / Jump",
        context: KeyContext::Match,
        defaults: [Some("key:KeyW"), Some("key:Space")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Down,
        id: "match.down",
        label: "Down",
        context: KeyContext::Match,
        defaults: [Some("key:KeyS"), Some("key:ArrowDown")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Spell1,
        id: "match.slot.1",
        label: "Spell 1",
        context: KeyContext::Match,
        defaults: [Some("key:Digit1"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Spell2,
        id: "match.slot.2",
        label: "Spell 2",
        context: KeyContext::Match,
        defaults: [Some("key:Digit2"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Spell3,
        id: "match.slot.3",
        label: "Spell 3",
        context: KeyContext::Match,
        defaults: [Some("key:Digit3"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Spell4,
        id: "match.slot.4",
        label: "Spell 4",
        context: KeyContext::Match,
        defaults: [Some("key:Digit4"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Spell5,
        id: "match.slot.5",
        label: "Spell 5",
        context: KeyContext::Match,
        defaults: [Some("key:Digit5"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Ultimate1,
        id: "match.slot.6",
        label: "Spell 6",
        context: KeyContext::Match,
        defaults: [Some("key:Digit6"), Some("key:KeyE")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Ultimate2,
        id: "match.slot.7",
        label: "Spell 7",
        context: KeyContext::Match,
        defaults: [Some("key:Digit7"), Some("key:KeyR")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Swift,
        id: "match.swift",
        label: "Swift Utility",
        context: KeyContext::Match,
        defaults: [Some("key:KeyQ"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Cast,
        id: "match.cast",
        label: "Cast / Drop",
        context: KeyContext::Match,
        defaults: [Some("mouse:0"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::CancelOrPan,
        id: "camera.cancel_pan",
        label: "Cancel Cast / Pan Camera",
        context: KeyContext::CameraUi,
        defaults: [Some("mouse:2"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::PassTurn,
        id: "match.pass",
        label: "Pass Turn",
        context: KeyContext::Match,
        defaults: [Some("key:Enter"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::CenterCamera,
        id: "camera.center",
        label: "Center Camera",
        context: KeyContext::CameraUi,
        defaults: [Some("key:KeyF"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Overview,
        id: "camera.overview",
        label: "Overview",
        context: KeyContext::CameraUi,
        defaults: [Some("key:KeyM"), Some("key:Tab")],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::CastLog,
        id: "ui.cast_log",
        label: "Cast Log",
        context: KeyContext::CameraUi,
        defaults: [Some("key:KeyL"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::PinInspect,
        id: "ui.pin_inspect",
        label: "Pin Inspect",
        context: KeyContext::CameraUi,
        defaults: [Some("key:KeyI"), None],
        rebindable: true,
    },
    ActionSpec {
        action: KeyAction::Pause,
        id: "ui.pause",
        label: "Pause / Cancel",
        context: KeyContext::CameraUi,
        defaults: [Some("key:Escape"), None],
        rebindable: false,
    },
];

/// Every rebindable action id in [`ACTION_REGISTRY`] order, used by the `btn.controls.bind.<action>.<0|1>`
/// QA id families.
pub const REBINDABLE_ACTION_IDS: &[&str] = &[
    "match.move_left",
    "match.move_right",
    "match.hover",
    "match.down",
    "match.slot.1",
    "match.slot.2",
    "match.slot.3",
    "match.slot.4",
    "match.slot.5",
    "match.slot.6",
    "match.slot.7",
    "match.swift",
    "match.cast",
    "camera.cancel_pan",
    "match.pass",
    "camera.center",
    "camera.overview",
    "ui.cast_log",
    "ui.pin_inspect",
];

/// Parses `"btn.controls.bind.<action>.<0|1>"` into `(KeyAction, slot)` for rebindable actions.
pub fn parse_bind_qa_id(id: &str) -> Option<(KeyAction, u8)> {
    let rest = id.strip_prefix("btn.controls.bind.")?;
    let (action_id, slot_str) = rest.rsplit_once('.')?;
    let slot = match slot_str {
        "0" => 0,
        "1" => 1,
        _ => return None,
    };
    let action = KeyAction::from_id(action_id)?;
    action.spec().rebindable.then_some((action, slot))
}

/// Known W3C physical `KeyboardEvent.code` names (bindable and reserved).
pub fn is_known_key_code(code: &str) -> bool {
    if let Some(rest) = code.strip_prefix("Key") {
        return rest.len() == 1 && rest.as_bytes()[0].is_ascii_uppercase();
    }
    if let Some(rest) = code.strip_prefix("Digit") {
        return rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit();
    }
    if let Some(rest) = code.strip_prefix("Numpad") {
        return matches!(
            rest,
            "0" | "1"
                | "2"
                | "3"
                | "4"
                | "5"
                | "6"
                | "7"
                | "8"
                | "9"
                | "Add"
                | "Subtract"
                | "Multiply"
                | "Divide"
                | "Decimal"
                | "Enter"
        );
    }
    matches!(
        code,
        "ArrowLeft"
            | "ArrowRight"
            | "ArrowUp"
            | "ArrowDown"
            | "Space"
            | "Enter"
            | "Tab"
            | "Escape"
            | "Backspace"
            | "Delete"
            | "Insert"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "Minus"
            | "Equal"
            | "BracketLeft"
            | "BracketRight"
            | "Backslash"
            | "IntlBackslash"
            | "Semicolon"
            | "Quote"
            | "Backquote"
            | "Comma"
            | "Period"
            | "Slash"
            | "ShiftLeft"
            | "ShiftRight"
            | "CapsLock"
            | "ControlLeft"
            | "ControlRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
            | "MetaRight"
            | "SuperLeft"
            | "SuperRight"
            | "F1"
            | "F2"
            | "F3"
            | "F4"
            | "F5"
            | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "F11"
            | "F12"
    )
}

/// Reserved inputs that can never be bound (`Escape`, `Ctrl`, `Alt`, `Meta`, `F1`–`F12`, chords).
/// `ShiftLeft` / `ShiftRight` alone are bindable (seats-and-keys-spec §2.2).
pub fn is_reserved_input(input: &str) -> bool {
    if input.contains('+') {
        return true;
    }
    let Some(code) = input.strip_prefix("key:") else {
        return false;
    };
    matches!(
        code,
        "Escape"
            | "ControlLeft"
            | "ControlRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
            | "MetaRight"
            | "SuperLeft"
            | "SuperRight"
            | "F1"
            | "F2"
            | "F3"
            | "F4"
            | "F5"
            | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "F11"
            | "F12"
    )
}

/// Validates a binding string: `key:<code>`, `mouse:<0..=4>`, `pad:<button>`, or `axis:<name><+|->`.
pub fn is_valid_input(input: &str) -> bool {
    if input.is_empty() || input.len() > 32 || input.contains('+') {
        return false;
    }
    if let Some(code) = input.strip_prefix("key:") {
        return is_known_key_code(code);
    }
    if let Some(btn) = input.strip_prefix("mouse:") {
        return matches!(btn, "0" | "1" | "2" | "3" | "4");
    }
    if let Some(pad) = input.strip_prefix("pad:") {
        return !pad.is_empty() && pad.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    if let Some(axis) = input.strip_prefix("axis:") {
        let Some(name) = axis.strip_suffix('+').or_else(|| axis.strip_suffix('-')) else {
            return false;
        };
        return !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    false
}

/// Formats a single input token for compact UI badges (`key:Digit6` -> `6`, `key:KeyE` -> `E`,
/// `mouse:0` -> `LMB`).
pub fn short_input_label(input: &str) -> String {
    if let Some(code) = input.strip_prefix("key:") {
        if let Some(d) = code.strip_prefix("Digit") {
            return d.to_owned();
        }
        if let Some(k) = code.strip_prefix("Key") {
            return k.to_owned();
        }
        if let Some(n) = code.strip_prefix("Numpad") {
            return match n {
                "Add" => "Num+".into(),
                "Subtract" => "Num-".into(),
                "Multiply" => "Num*".into(),
                "Divide" => "Num/".into(),
                "Decimal" => "Num.".into(),
                "Enter" => "NumEnt".into(),
                other => format!("Num{other}"),
            };
        }
        return match code {
            "ArrowLeft" => "Left".into(),
            "ArrowRight" => "Right".into(),
            "ArrowUp" => "Up".into(),
            "ArrowDown" => "Down".into(),
            "Space" => "Space".into(),
            "Enter" => "Enter".into(),
            "Tab" => "Tab".into(),
            "Escape" => "Esc".into(),
            "Backspace" => "Bksp".into(),
            "Delete" => "Del".into(),
            "Insert" => "Ins".into(),
            "PageUp" => "PgUp".into(),
            "PageDown" => "PgDn".into(),
            "Minus" => "-".into(),
            "Equal" => "=".into(),
            "BracketLeft" => "[".into(),
            "BracketRight" => "]".into(),
            "Backslash" | "IntlBackslash" => "\\".into(),
            "Semicolon" => ";".into(),
            "Quote" => "'".into(),
            "Backquote" => "`".into(),
            "Comma" => ",".into(),
            "Period" => ".".into(),
            "Slash" => "/".into(),
            "ShiftLeft" => "LShift".into(),
            "ShiftRight" => "RShift".into(),
            "ControlLeft" | "ControlRight" => "Ctrl".into(),
            "AltLeft" | "AltRight" => "Alt".into(),
            "MetaLeft" | "MetaRight" | "SuperLeft" | "SuperRight" => "Meta".into(),
            "CapsLock" => "Caps".into(),
            other => other.to_owned(),
        };
    }
    if let Some(btn) = input.strip_prefix("mouse:") {
        return match btn {
            "0" => "LMB".into(),
            "1" => "MMB".into(),
            "2" => "RMB".into(),
            other => format!("M{other}"),
        };
    }
    input.to_owned()
}

/// Errors returned by [`KeyBinds::rebind`] / [`KeyBinds::unbind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindError {
    NotRebindable,
    BadSlot,
    InvalidInput,
    ReservedInput,
}

/// Active keybinding table (2 slots per action; `None` = unbound).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBinds {
    binds: BTreeMap<KeyAction, [Option<String>; 2]>,
}

impl Default for KeyBinds {
    fn default() -> Self {
        Self::defaults()
    }
}

impl KeyBinds {
    /// Builds the default binding table from [`ACTION_REGISTRY`].
    pub fn defaults() -> KeyBinds {
        let mut binds = BTreeMap::new();
        for spec in ACTION_REGISTRY {
            binds.insert(
                spec.action,
                [
                    spec.defaults[0].map(str::to_owned),
                    spec.defaults[1].map(str::to_owned),
                ],
            );
        }
        KeyBinds { binds }
    }

    /// Resets every action back to its registry default.
    pub fn reset(&mut self) {
        *self = Self::defaults();
    }

    /// The two binding slots of `action`.
    pub fn slots(&self, action: KeyAction) -> [Option<&str>; 2] {
        match self.binds.get(&action) {
            Some([a, b]) => [a.as_deref(), b.as_deref()],
            None => action.spec().defaults,
        }
    }

    /// Whether `input` (`"key:KeyQ"`, `"mouse:0"`, …) is bound to `action`.
    pub fn matches_input(&self, action: KeyAction, input: &str) -> bool {
        let [a, b] = self.slots(action);
        a == Some(input) || b == Some(input)
    }

    /// Whether a DOM `KeyboardEvent.code` (`"KeyQ"`, `"Digit1"`, `"Space"`, …) triggers `action`.
    pub fn matches_key(&self, action: KeyAction, dom_code: &str) -> bool {
        let [a, b] = self.slots(action);
        let eq = |slot: Option<&str>| {
            slot.and_then(|s| s.strip_prefix("key:"))
                .is_some_and(|c| c == dom_code)
        };
        eq(a) || eq(b)
    }

    /// Whether mouse button `0..=4` triggers `action`.
    pub fn matches_mouse(&self, action: KeyAction, button: u8) -> bool {
        let [a, b] = self.slots(action);
        let eq = |slot: Option<&str>| {
            slot.and_then(|s| s.strip_prefix("mouse:"))
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| n == button)
        };
        eq(a) || eq(b)
    }

    /// Whether `dom_code` (a W3C `KeyboardEvent.code` such as `"KeyE"` or `"KeyF"`) is currently
    /// bound to movement (`MoveLeft`, `MoveRight`, `Hover`, or `Down`). Used by the walkable Lab
    /// so custom movement layouts (such as ESDF) never accidentally open stations or shortcuts.
    pub fn is_movement_key(&self, dom_code: &str) -> bool {
        self.matches_key(KeyAction::MoveLeft, dom_code)
            || self.matches_key(KeyAction::MoveRight, dom_code)
            || self.matches_key(KeyAction::Hover, dom_code)
            || self.matches_key(KeyAction::Down, dom_code)
    }

    /// Returns the flat spell slot (`0..=6`) bound to `dom_code`, if any.
    pub fn spell_slot_for_key(&self, dom_code: &str) -> Option<u8> {
        for slot in 0..sim::SLOTS as u8 {
            if let Some(action) = KeyAction::for_spell_slot(slot)
                && self.matches_key(action, dom_code)
            {
                return Some(slot);
            }
        }
        None
    }

    /// Returns the flat spell slot (`0..=6`) bound to mouse button `0..=4`, if any.
    pub fn spell_slot_for_mouse(&self, button: u8) -> Option<u8> {
        for slot in 0..sim::SLOTS as u8 {
            if let Some(action) = KeyAction::for_spell_slot(slot)
                && self.matches_mouse(action, button)
            {
                return Some(slot);
            }
        }
        None
    }

    /// First action in `ctx` (in registry order) bound to `dom_code`.
    pub fn action_for_key(&self, ctx: KeyContext, dom_code: &str) -> Option<KeyAction> {
        ACTION_REGISTRY
            .iter()
            .filter(|s| s.context == ctx)
            .find(|s| self.matches_key(s.action, dom_code))
            .map(|s| s.action)
    }

    /// Compact key hint for HUD labels (e.g. `"1"`, `"6/E"`, `"7/R"`, `"Q"`).
    pub fn hint(&self, action: KeyAction) -> String {
        let [a, b] = self.slots(action);
        match (a, b) {
            (Some(x), Some(y)) => format!("{}/{}", short_input_label(x), short_input_label(y)),
            (Some(x), None) | (None, Some(x)) => short_input_label(x),
            (None, None) => "—".into(),
        }
    }

    /// Rebinds `action` slot `slot` (`0` or `1`) to `input`. If another action in a conflicting
    /// context already holds `input`, performs a true two-way swap (placing the edited slot's
    /// previous binding into the displaced slot when conflict-free, otherwise clearing it) and
    /// returns the displaced action so the UI can show an info notice (`err.controls.conflict`).
    pub fn rebind(
        &mut self,
        action: KeyAction,
        slot: usize,
        input: String,
    ) -> Result<Option<KeyAction>, BindError> {
        let spec = action.spec();
        if !spec.rebindable {
            return Err(BindError::NotRebindable);
        }
        if slot >= 2 {
            return Err(BindError::BadSlot);
        }
        if !is_valid_input(&input) {
            return Err(BindError::InvalidInput);
        }
        if is_reserved_input(&input) {
            return Err(BindError::ReservedInput);
        }
        let prev = self.binds.get(&action).and_then(|arr| arr[slot].clone());
        if prev.as_deref() == Some(input.as_str()) {
            return Ok(None);
        }
        let other_slot = 1 - slot;
        if self
            .binds
            .get(&action)
            .and_then(|arr| arr[other_slot].as_deref())
            == Some(input.as_str())
        {
            let entry = self.binds.entry(action).or_insert([None, None]);
            entry[other_slot] = prev;
            entry[slot] = Some(input);
            return Ok(None);
        }
        let mut displaced: Option<(KeyAction, usize)> = None;
        for other in ACTION_REGISTRY {
            if !spec.context.conflicts_with(other.context) {
                continue;
            }
            if let Some(arr) = self.binds.get_mut(&other.action) {
                for (i, existing) in arr.iter_mut().enumerate() {
                    if other.action == action && i == slot {
                        continue;
                    }
                    if existing.as_deref() == Some(input.as_str()) {
                        *existing = None;
                        if other.action != action && displaced.is_none() {
                            displaced = Some((other.action, i));
                        }
                    }
                }
            }
        }
        let entry = self.binds.entry(action).or_insert([None, None]);
        entry[slot] = Some(input);

        if let (Some((other_action, other_idx)), Some(prev_key)) = (displaced, prev)
            && other_action.spec().rebindable
        {
            let other_ctx = other_action.spec().context;
            let prev_conflicts = ACTION_REGISTRY.iter().any(|s| {
                (s.action == other_action || other_ctx.conflicts_with(s.context))
                    && self
                        .binds
                        .get(&s.action)
                        .is_some_and(|arr| arr.iter().any(|k| k.as_deref() == Some(&prev_key)))
            });
            if !prev_conflicts {
                let other_entry = self.binds.entry(other_action).or_insert([None, None]);
                other_entry[other_idx] = Some(prev_key);
            }
        }
        Ok(displaced.map(|(a, _)| a))
    }

    /// Clears `action` slot `slot` (`0` or `1`).
    pub fn unbind(&mut self, action: KeyAction, slot: usize) -> Result<(), BindError> {
        if !action.spec().rebindable {
            return Err(BindError::NotRebindable);
        }
        if slot >= 2 {
            return Err(BindError::BadSlot);
        }
        if let Some(entry) = self.binds.get_mut(&action) {
            entry[slot] = None;
        }
        Ok(())
    }

    /// Returns only overrides (diff against [`KeyBinds::defaults`]) in the persisted schema
    /// (`{ "v": 1, "binds": { ... } }`, seats-and-keys-spec §2.1).
    pub fn to_overrides(&self) -> StoredBinds {
        let mut overrides: BTreeMap<String, [Option<String>; 2]> = BTreeMap::new();
        for spec in ACTION_REGISTRY {
            let cur = self.slots(spec.action);
            if cur != spec.defaults {
                overrides.insert(
                    spec.id.to_owned(),
                    [cur[0].map(str::to_owned), cur[1].map(str::to_owned)],
                );
            }
        }
        StoredBinds {
            v: FORMAT_VERSION,
            binds: overrides,
        }
    }

    /// Loads persisted overrides from a decoded [`StoredBinds`]. Never fails: wrong version yields
    /// defaults; unknown actions are dropped; invalid or reserved inputs fall back to default;
    /// conflicts keep the first action in registry order and unbind the other, returning any
    /// notices (seats-and-keys-spec §2.1).
    pub fn from_overrides(file: StoredBinds) -> (KeyBinds, Vec<String>) {
        if file.v != FORMAT_VERSION {
            return (Self::defaults(), Vec::new());
        }
        let mut table = Self::defaults();
        for (id, slots) in file.binds {
            let Some(action) = KeyAction::from_id(&id) else {
                continue;
            };
            let spec = action.spec();
            if !spec.rebindable {
                continue;
            }
            let cleaned = core::array::from_fn(|i| match &slots[i] {
                None => None,
                Some(s) if is_valid_input(s) && !is_reserved_input(s) => Some(s.clone()),
                Some(_) => spec.defaults[i].map(str::to_owned),
            });
            table.binds.insert(action, cleaned);
        }
        // Resolve conflicts in registry order: keep the earlier action, unbind the later one.
        let mut notices = Vec::new();
        let mut claimed: Vec<(KeyContext, KeyAction, String)> = Vec::new();
        for spec in ACTION_REGISTRY {
            let Some(arr) = table.binds.get_mut(&spec.action) else {
                continue;
            };
            for slot in arr.iter_mut() {
                let Some(code) = slot.clone() else {
                    continue;
                };
                let clash = claimed.iter().find(|(ctx, act, c)| {
                    c == &code && (*act == spec.action || ctx.conflicts_with(spec.context))
                });
                if let Some((_, winner, _)) = clash {
                    *slot = None;
                    notices.push(format!(
                        "Unbound {} from {} (already bound to {})",
                        short_input_label(&code),
                        spec.label,
                        winner.spec().label,
                    ));
                } else {
                    claimed.push((spec.context, spec.action, code));
                }
            }
        }
        (table, notices)
    }

    /// Serializes only overrides (diff against [`KeyBinds::defaults`]) as JSON
    /// (`{"v":1,"binds":{...}}`, seats-and-keys-spec §2.1).
    pub fn to_json_overrides(&self) -> String {
        let file = self.to_overrides();
        let mut out = format!("{{\"v\":{},\"binds\":{{", file.v);
        for (i, (id, slots)) in file.binds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(id);
            out.push_str("\":[");
            for (j, slot) in slots.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                match slot {
                    Some(code) => {
                        out.push('"');
                        out.push_str(code);
                        out.push('"');
                    }
                    None => out.push_str("null"),
                }
            }
            out.push(']');
        }
        out.push_str("}}");
        out
    }

    /// Parses persisted JSON overrides (`{"v":1,"binds":{...}}`) without requiring `serde_json` in
    /// `crates/ui`. Never fails: bad JSON, oversize payload, or wrong version yields defaults.
    pub fn from_json_overrides(raw: &str) -> (KeyBinds, Vec<String>) {
        if raw.len() > MAX_STORAGE_BYTES {
            return (Self::defaults(), Vec::new());
        }
        match parse_stored_binds_json(raw) {
            Some(file) => Self::from_overrides(file),
            None => (Self::defaults(), Vec::new()),
        }
    }
}

/// Persisted keybind override schema (`{ "v": 1, "binds": { "<id>": [slot0, slot1] } }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredBinds {
    pub v: u32,
    #[serde(default)]
    pub binds: BTreeMap<String, [Option<String>; 2]>,
}

/// Minimal strict JSON parser for [`StoredBinds`] (`{"v":1,"binds":{"id":["KeyX",null]}}`).
fn parse_stored_binds_json(raw: &str) -> Option<StoredBinds> {
    struct Json<'a>(&'a [u8]);
    impl<'a> Json<'a> {
        fn ws(&mut self) {
            while let Some(&b) = self.0.first() {
                if b.is_ascii_whitespace() {
                    self.0 = &self.0[1..];
                } else {
                    break;
                }
            }
        }
        fn eat(&mut self, ch: u8) -> bool {
            self.ws();
            if self.0.first() == Some(&ch) {
                self.0 = &self.0[1..];
                true
            } else {
                false
            }
        }
        fn str(&mut self) -> Option<String> {
            if !self.eat(b'"') {
                return None;
            }
            let mut s = String::new();
            while let Some(&b) = self.0.first() {
                self.0 = &self.0[1..];
                match b {
                    b'"' => return Some(s),
                    b'\\' => {
                        let esc = *self.0.first()?;
                        self.0 = &self.0[1..];
                        match esc {
                            b'"' | b'\\' | b'/' => s.push(char::from(esc)),
                            _ => return None,
                        }
                    }
                    0x20..=0x7E => s.push(char::from(b)),
                    _ => return None,
                }
            }
            None
        }
        fn opt_str(&mut self) -> Option<Option<String>> {
            self.ws();
            if self.0.starts_with(b"null") {
                self.0 = &self.0[4..];
                Some(None)
            } else {
                self.str().map(Some)
            }
        }
        fn u32(&mut self) -> Option<u32> {
            self.ws();
            let n = self.0.iter().take_while(|b| b.is_ascii_digit()).count();
            if n == 0 {
                return None;
            }
            let val = core::str::from_utf8(&self.0[..n]).ok()?.parse().ok()?;
            self.0 = &self.0[n..];
            Some(val)
        }
    }

    let mut j = Json(raw.as_bytes());
    if !j.eat(b'{') {
        return None;
    }
    let mut v: Option<u32> = None;
    let mut binds: BTreeMap<String, [Option<String>; 2]> = BTreeMap::new();
    let mut first = true;
    loop {
        if j.eat(b'}') {
            break;
        }
        if !first && !j.eat(b',') {
            return None;
        }
        first = false;
        let key = j.str()?;
        if !j.eat(b':') {
            return None;
        }
        match key.as_str() {
            "v" => v = Some(j.u32()?),
            "binds" => {
                if !j.eat(b'{') {
                    return None;
                }
                let mut bfirst = true;
                loop {
                    if j.eat(b'}') {
                        break;
                    }
                    if !bfirst && !j.eat(b',') {
                        return None;
                    }
                    bfirst = false;
                    let act = j.str()?;
                    if !j.eat(b':') || !j.eat(b'[') {
                        return None;
                    }
                    let s0 = j.opt_str()?;
                    if !j.eat(b',') {
                        return None;
                    }
                    let s1 = j.opt_str()?;
                    if !j.eat(b']') {
                        return None;
                    }
                    binds.insert(act, [s0, s1]);
                }
            }
            _ => return None,
        }
    }
    j.ws();
    if !j.0.is_empty() {
        return None;
    }
    Some(StoredBinds { v: v?, binds })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec_and_have_no_conflicts() {
        let binds = KeyBinds::defaults();
        // Spells 1-5, 6/E & 7/R, Swift Q.
        assert_eq!(binds.spell_slot_for_key("Digit1"), Some(0));
        assert_eq!(binds.spell_slot_for_key("Digit5"), Some(4));
        assert_eq!(binds.spell_slot_for_key("Digit6"), Some(5));
        assert_eq!(binds.spell_slot_for_key("KeyE"), Some(5));
        assert_eq!(binds.spell_slot_for_key("Digit7"), Some(6));
        assert_eq!(binds.spell_slot_for_key("KeyR"), Some(6));
        assert!(binds.matches_key(KeyAction::Swift, "KeyQ"));
        assert!(binds.matches_key(KeyAction::MoveLeft, "KeyA"));
        assert!(binds.matches_key(KeyAction::MoveLeft, "ArrowLeft"));
        assert!(binds.matches_key(KeyAction::Hover, "KeyW"));
        assert!(binds.matches_key(KeyAction::Hover, "Space"));
        assert!(binds.matches_key(KeyAction::PassTurn, "Enter"));
        assert!(binds.matches_key(KeyAction::CenterCamera, "KeyF"));
        assert!(binds.matches_mouse(KeyAction::Cast, 0));
        assert!(binds.matches_mouse(KeyAction::CancelOrPan, 2));

        assert_eq!(binds.hint(KeyAction::Ultimate1), "6/E");
        assert_eq!(binds.hint(KeyAction::Ultimate2), "7/R");
        assert_eq!(binds.hint(KeyAction::Swift), "Q");

        // Verify zero default conflicts between any two actions in conflicting contexts.
        let json = binds.to_json_overrides();
        assert_eq!(json, r#"{"v":1,"binds":{}}"#);
        let (loaded, notices) = KeyBinds::from_json_overrides(&json);
        assert!(notices.is_empty(), "default conflict: {notices:?}");
        assert_eq!(loaded, binds);
    }

    #[test]
    fn rebind_swaps_conflicts_rejects_reserved_and_resets() {
        let mut binds = KeyBinds::defaults();
        assert_eq!(
            binds.rebind(KeyAction::Swift, 0, "key:Escape".into()),
            Err(BindError::ReservedInput)
        );
        assert_eq!(
            binds.rebind(KeyAction::Swift, 0, "key:F5".into()),
            Err(BindError::ReservedInput)
        );
        assert_eq!(
            binds.rebind(KeyAction::Swift, 0, "key:ControlLeft".into()),
            Err(BindError::ReservedInput)
        );
        // Shift alone is bindable.
        assert_eq!(
            binds.rebind(KeyAction::Swift, 1, "key:ShiftLeft".into()),
            Ok(None)
        );
        // Rebinding Swift (KeyQ) to KeyE performs a true two-way swap with Ultimate1 (KeyE -> KeyQ).
        assert_eq!(
            binds.rebind(KeyAction::Swift, 0, "key:KeyE".into()),
            Ok(Some(KeyAction::Ultimate1))
        );
        assert!(binds.matches_key(KeyAction::Swift, "KeyE"));
        assert!(!binds.matches_key(KeyAction::Ultimate1, "KeyE"));
        assert!(binds.matches_key(KeyAction::Ultimate1, "KeyQ"));
        assert!(binds.matches_key(KeyAction::Ultimate1, "Digit6"));

        // Rebinding Match action (KeyE) to KeyF performs a two-way swap with single-slot CenterCamera (KeyF -> KeyE).
        assert_eq!(
            binds.rebind(KeyAction::Swift, 0, "key:KeyF".into()),
            Ok(Some(KeyAction::CenterCamera))
        );
        assert!(binds.matches_key(KeyAction::Swift, "KeyF"));
        assert!(!binds.matches_key(KeyAction::CenterCamera, "KeyF"));
        assert!(binds.matches_key(KeyAction::CenterCamera, "KeyE"));

        // Round-trip overrides only.
        let json = binds.to_json_overrides();
        let (reloaded, notices) = KeyBinds::from_json_overrides(&json);
        assert!(notices.is_empty());
        assert_eq!(reloaded, binds);

        binds.reset();
        assert_eq!(binds, KeyBinds::defaults());
    }

    #[test]
    fn two_way_swap_preserves_single_slot_actions_and_handles_unbound_source() {
        let mut binds = KeyBinds::defaults();
        // MoveRight (D) -> L (CastLog's sole slot): CastLog receives D instead of becoming unbound.
        assert_eq!(
            binds.rebind(KeyAction::MoveRight, 0, "key:KeyL".into()),
            Ok(Some(KeyAction::CastLog))
        );
        assert!(binds.matches_key(KeyAction::MoveRight, "KeyL"));
        assert!(binds.matches_key(KeyAction::CastLog, "KeyD"));
        // Unbound source slot (Swift slot 1 = None) binding to PinInspect (I) cleanly moves without error.
        assert_eq!(
            binds.rebind(KeyAction::Swift, 1, "key:KeyI".into()),
            Ok(Some(KeyAction::PinInspect))
        );
        assert!(binds.matches_key(KeyAction::Swift, "KeyI"));
        assert_eq!(binds.slots(KeyAction::PinInspect), [None, None]);
    }

    #[test]
    fn loading_corrupt_unknown_reserved_and_conflicting_files_never_fails() {
        // Corrupt / wrong version -> defaults.
        let (b, _) = KeyBinds::from_json_overrides("{not json");
        assert_eq!(b, KeyBinds::defaults());
        let (b, _) = KeyBinds::from_json_overrides(r#"{"v":99,"binds":{}}"#);
        assert_eq!(b, KeyBinds::defaults());

        // Unknown action dropped, reserved slot falls back to default, conflict keeps earlier action.
        let raw = r#"{
            "v": 1,
            "binds": {
                "unknown.action": ["key:KeyZ", null],
                "match.swift": ["key:Escape", "key:KeyA"],
                "match.slot.6": ["key:Digit6", "key:KeyE"]
            }
        }"#;
        let (loaded, notices) = KeyBinds::from_json_overrides(raw);
        // Slot 0 of match.swift was reserved -> restored to default KeyQ.
        assert!(loaded.matches_key(KeyAction::Swift, "KeyQ"));
        // Slot 1 of match.swift conflicted with MoveLeft (earlier in registry) -> unbound with notice.
        assert!(loaded.matches_key(KeyAction::MoveLeft, "KeyA"));
        assert!(!loaded.matches_key(KeyAction::Swift, "KeyA"));
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn context_conflict_matrix_matches_spec() {
        assert!(KeyContext::Match.conflicts_with(KeyContext::Match));
        assert!(KeyContext::Match.conflicts_with(KeyContext::CameraUi));
        assert!(KeyContext::CameraUi.conflicts_with(KeyContext::Match));
        assert!(KeyContext::Editors.conflicts_with(KeyContext::CameraUi));
        assert!(KeyContext::CameraUi.conflicts_with(KeyContext::Editors));
        assert!(!KeyContext::Match.conflicts_with(KeyContext::Editors));
        assert!(!KeyContext::Editors.conflicts_with(KeyContext::Match));
    }

    #[test]
    fn rebindable_action_ids_match_registry_and_parse_qa_ids() {
        let from_reg: Vec<&str> = ACTION_REGISTRY
            .iter()
            .filter(|s| s.rebindable)
            .map(|s| s.id)
            .collect();
        assert_eq!(REBINDABLE_ACTION_IDS, from_reg.as_slice());
        assert_eq!(
            parse_bind_qa_id("btn.controls.bind.match.swift.0"),
            Some((KeyAction::Swift, 0))
        );
        assert_eq!(
            parse_bind_qa_id("btn.controls.bind.match.slot.6.1"),
            Some((KeyAction::Ultimate1, 1))
        );
        assert_eq!(parse_bind_qa_id("btn.controls.bind.ui.pause.0"), None);
        assert_eq!(parse_bind_qa_id("btn.controls.bind.match.swift.2"), None);
    }

    #[test]
    fn unknown_key_code_falls_back_to_default() {
        let raw = r#"{"v":1,"binds":{"match.swift":["key:NotARealKey","key:KeyV"]}}"#;
        let (loaded, notices) = KeyBinds::from_json_overrides(raw);
        assert!(notices.is_empty());
        assert_eq!(
            loaded.slots(KeyAction::Swift),
            [Some("key:KeyQ"), Some("key:KeyV")]
        );
    }

    #[test]
    fn is_movement_key_tracks_default_and_esdf_remaps() {
        let mut binds = KeyBinds::default();
        assert!(binds.is_movement_key("KeyW"));
        assert!(binds.is_movement_key("KeyA"));
        assert!(binds.is_movement_key("KeyS"));
        assert!(binds.is_movement_key("KeyD"));
        assert!(!binds.is_movement_key("KeyE"));
        assert!(!binds.is_movement_key("KeyF"));

        binds
            .rebind(KeyAction::Hover, 0, "key:KeyE".into())
            .unwrap();
        binds
            .rebind(KeyAction::MoveRight, 0, "key:KeyF".into())
            .unwrap();
        assert!(binds.is_movement_key("KeyE"));
        assert!(binds.is_movement_key("KeyF"));
        assert!(!binds.is_movement_key("KeyW"));
        assert!(!binds.is_movement_key("KeyD"));
    }
}
