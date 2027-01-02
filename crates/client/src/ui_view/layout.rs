//! Where nodes go (UA Part III "Visual Layout" lines), as data: each screen is a set of regions
//! and an ordered list of id rules. The renderer is generic by role; this table only decides
//! region, order and row grouping, so a new node lands somewhere sensible by its id prefix.

use ui::{LayoutMode, QaId};

/// How a region stacks its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Column,
    Row,
    /// Row that wraps (card libraries, swatch palettes).
    Wrap,
}

/// A region: an absolutely placed box in percent of the 1280×720 logical root.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub name: &'static str,
    /// `left, top, width, height` in percent; a negative height means "fit content".
    pub rect: [f32; 4],
    pub flow: Flow,
    /// Draw a framed panel behind it.
    pub panel: bool,
    /// Children are centred on the cross axis.
    pub center: bool,
}

const fn r(name: &'static str, rect: [f32; 4], flow: Flow, panel: bool) -> Region {
    Region {
        name,
        rect,
        flow,
        panel,
        center: false,
    }
}

const fn rc(name: &'static str, rect: [f32; 4], flow: Flow, panel: bool) -> Region {
    Region {
        name,
        rect,
        flow,
        panel,
        center: true,
    }
}

/// `pattern → region`. A pattern ending in `.` matches a prefix, `*` matches anything, anything
/// else matches exactly. `group` collects family members into one row per trailing index.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub pattern: &'static str,
    pub region: &'static str,
    pub group: bool,
}

const fn p(pattern: &'static str, region: &'static str) -> Rule {
    Rule {
        pattern,
        region,
        group: false,
    }
}

const fn g(pattern: &'static str, region: &'static str) -> Rule {
    Rule {
        pattern,
        region,
        group: true,
    }
}

/// How a screen's root is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The walkable Lab uses the whole world pass.
    World,
    /// Opaque midnight slate (editors, lobby).
    Slate,
    /// Fully transparent (match HUD over the battlefield).
    Clear,
}

pub struct ScreenLayout {
    pub regions: &'static [Region],
    pub rules: &'static [Rule],
    /// Region holding the screen's title (its `screen.*` label), and its pixel size.
    pub header: Option<(&'static str, f32)>,
    pub backdrop: Backdrop,
}

/// Every screen and the modal layout share these.
pub const TOASTS: Region = rc("toasts", [30.0, 84.0, 40.0, -1.0], Flow::Column, false);
pub const MISC: Region = r("misc", [1.0, 90.0, 60.0, -1.0], Flow::Wrap, false);

const TITLE: ScreenLayout = ScreenLayout {
    regions: &[
        r("brand", [6.0, 8.0, 40.0, -1.0], Flow::Column, false),
        r("rail", [6.0, 26.0, 29.0, -1.0], Flow::Column, true),
        r("corner", [66.0, 89.0, 32.0, -1.0], Flow::Row, false),
        r("topright", [54.0, 2.0, 44.0, -1.0], Flow::Row, false),
        r("party", [50.0, 10.5, 48.0, -1.0], Flow::Column, false),
        r(
            "party_follow",
            [50.0, 30.0, 48.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("station.hub.", "rail"),
        p("btn.hub.", "rail"),
        p("btn.title.quick_duel", "rail"),
        p("btn.title.create_room", "rail"),
        p("btn.title.join_room", "rail"),
        p("btn.title.spellcraft", "rail"),
        p("btn.title.world_canvas", "rail"),
        p("btn.title.wardrobe", "rail"),
        p("btn.title.sandbox", "rail"),
        p("badge.title.", "corner"),
        p("btn.party.open", "topright"),
        p("btn.title.replay_import", "topright"),
        p("btn.title.settings", "topright"),
        p("btn.global.mute", "topright"),
        p("badge.party.code", "party"),
        p("btn.party.copy_link", "party"),
        p("list.party.members", "party"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: Some(("brand", 48.0)),
    backdrop: Backdrop::World,
};

const LOBBY: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [2.0, 2.0, 96.0, -1.0], Flow::Wrap, true),
        r("players", [2.0, 12.0, 60.0, -1.0], Flow::Column, true),
        r("settings", [64.0, 12.0, 34.0, -1.0], Flow::Column, true),
        r(
            "party_follow",
            [64.0, 72.0, 34.0, -1.0],
            Flow::Column,
            false,
        ),
        r("bottom", [2.0, 85.0, 96.0, -1.0], Flow::Row, true),
        r("errors", [2.0, 77.0, 60.0, -1.0], Flow::Column, false),
    ],
    rules: &[
        p("badge.lobby.room_code", "top"),
        p("btn.lobby.copy_link", "top"),
        p("badge.lobby.transport", "top"),
        p("badge.lobby.map_syncing", "top"),
        p("badge.lobby.peer_dropped", "top"),
        p("btn.party.open", "top"),
        p("badge.party.code", "top"),
        p("btn.party.copy_link", "top"),
        p("list.party.members", "top"),
        p("list.lobby.players", "players"),
        g("btn.lobby.team.", "players"),
        g("select.lobby.spellbook.", "players"),
        g("badge.lobby.ready.", "players"),
        g("btn.lobby.kick.", "players"),
        // Neon: the claim-token pair wraps to a sub-line of the seat row.
        g("readout.lobby.llm_token.", "players"),
        g("btn.lobby.copy_llm_token.", "players"),
        p("btn.lobby.add_bot", "players"),
        p("readout.lobby.opening", "players"),
        p("select.lobby.play_style", "settings"),
        p("select.lobby.map", "settings"),
        p("select.lobby.llm_think", "settings"),
        p("btn.lobby.toggle_rules", "settings"),
        p("panel.lobby.arena", "settings"),
        p("select.lobby.turn_timer", "settings"),
        p("select.lobby.retreat_timer", "settings"),
        p("select.lobby.sudden_death", "settings"),
        p("select.lobby.sd_round", "settings"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
        p("btn.lobby.open_craft", "bottom"),
        p("btn.lobby.open_wardrobe", "bottom"),
        p("btn.lobby.toggle_ready", "bottom"),
        p("btn.lobby.start_match", "bottom"),
        p("btn.lobby.leave", "bottom"),
        p("err.lobby.", "errors"),
    ],
    header: Some(("top", 24.0)),
    backdrop: Backdrop::Slate,
};

const FORGE: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.5, 1.5, 97.0, -1.0], Flow::Row, true),
        r("books", [1.5, 13.0, 15.0, -1.0], Flow::Column, true),
        r("spells", [18.0, 13.0, 55.0, -1.0], Flow::Row, false),
        r("rail", [18.0, 19.5, 55.0, -1.0], Flow::Wrap, true),
        r("forge_extra", [18.0, 35.5, 55.0, -1.0], Flow::Wrap, false),
        r("filters", [18.0, 47.0, 55.0, -1.0], Flow::Row, false),
        r("library", [18.0, 53.5, 55.0, 44.5], Flow::Wrap, true),
        r("testbox", [74.5, 13.0, 24.0, -1.0], Flow::Column, true),
        r(
            "party_follow",
            [24.0, 86.0, 52.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("btn.craft.cancel", "top"),
        p("input.craft.book_name", "top"),
        p("input.craft.spell_name", "top"),
        p("btn.craft.combos", "top"),
        p("btn.craft.export", "top"),
        p("btn.craft.import", "top"),
        p("btn.party.open", "top"),
        p("btn.craft.duel", "top"),
        p("btn.craft.save_back", "top"),
        p("tab.craft.book.", "books"),
        p("btn.craft.add_book", "books"),
        p("btn.craft.books", "books"),
        p("readout.codex.kept", "books"),
        p("badge.party.code", "books"),
        p("btn.party.copy_link", "books"),
        p("list.party.members", "books"),
        p("tab.craft.spell.", "spells"),
        p("tab.craft.utility", "spells"),
        p("btn.craft.rail_prev", "rail"),
        p("slot.craft.rune.", "rail"),
        p("btn.craft.rail_next", "rail"),
        p("btn.craft.suggest", "rail"),
        p("btn.craft.rail_combos", "rail"),
        p("btn.craft.tune_down", "forge_extra"),
        p("btn.craft.tune_up", "forge_extra"),
        p("select.craft.mat_param", "forge_extra"),
        p("btn.craft.shape", "forge_extra"),
        p("btn.craft.util.", "rail"),
        p("btn.craft.clear_spell", "forge_extra"),
        p("btn.craft.try_swap", "forge_extra"),
        p("btn.craft.paint_item", "forge_extra"),
        p("err.craft.", "forge_extra"),
        p("err.import.", "forge_extra"),
        p("filter.craft.category.", "filters"),
        p("btn.craft.move_left", "filters"),
        p("btn.craft.move_right", "filters"),
        p("card.craft.rune.", "library"),
        p("canvas.craft.testbox", "testbox"),
        p("btn.craft.testbox_reset", "testbox"),
        p("meter.craft.", "testbox"),
        p("readout.craft.", "testbox"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: Some(("top", 36.0)),
    backdrop: Backdrop::Slate,
};

const CANVAS: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.5, 1.5, 97.0, -1.0], Flow::Row, true),
        r("tools", [1.5, 13.0, 14.5, -1.0], Flow::Column, true),
        r("palette", [1.5, 58.0, 14.5, -1.0], Flow::Wrap, true),
        r("map_view", [1.5, 88.5, 14.5, -1.0], Flow::Row, true),
        rc("canvas", [17.5, 13.0, 65.0, 66.0], Flow::Column, false),
        r("errors", [17.5, 80.0, 65.0, -1.0], Flow::Column, false),
        r("drawer", [84.0, 13.0, 14.5, -1.0], Flow::Column, true),
        r(
            "party_follow",
            [24.0, 86.0, 52.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("btn.canvas.library", "top"),
        p("btn.canvas.undo", "top"),
        p("btn.canvas.redo", "top"),
        p("toggle.canvas.mirror_x", "top"),
        p("btn.canvas.test_physics", "top"),
        p("btn.canvas.reset_blueprint", "top"),
        p("badge.canvas.validator", "top"),
        p("btn.party.open", "top"),
        p("badge.party.code", "top"),
        p("btn.party.copy_link", "top"),
        p("list.party.members", "top"),
        p("tool.canvas.pan", "map_view"),
        p("btn.canvas.zoom.", "map_view"),
        p("tool.canvas.", "tools"),
        p("slider.canvas.brush_size", "tools"),
        p("palette.canvas.mat.", "palette"),
        p("canvas.canvas.level", "canvas"),
        p("err.canvas.", "errors"),
        p("input.canvas.name", "drawer"),
        p("stamp.canvas.prefab.", "drawer"),
        p("select.canvas.", "drawer"),
        p("btn.canvas.save", "drawer"),
        p("btn.canvas.export", "drawer"),
        p("btn.canvas.import", "drawer"),
        p("btn.canvas.exit", "drawer"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: Some(("top", 36.0)),
    backdrop: Backdrop::Slate,
};

const WARDROBE: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.5, 1.5, 97.0, -1.0], Flow::Row, true),
        r("slots", [1.5, 13.0, 21.0, -1.0], Flow::Column, true),
        rc("grid", [24.0, 13.0, 26.0, 72.0], Flow::Column, false),
        r("preview", [51.0, 13.0, 19.5, 72.0], Flow::Column, true),
        r("errors", [24.0, 87.0, 46.5, -1.0], Flow::Column, false),
        r("side", [71.5, 13.0, 27.0, -1.0], Flow::Column, true),
        r("inks", [71.5, 78.0, 27.0, -1.0], Flow::Wrap, true),
        r("tools", [71.5, 51.0, 27.0, -1.0], Flow::Row, true),
        r("palette", [71.5, 60.0, 27.0, -1.0], Flow::Wrap, true),
        r(
            "party_follow",
            [24.0, 86.0, 52.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("btn.wardrobe.eraser", "tools"),
        p("btn.wardrobe.undo", "tools"),
        p("btn.wardrobe.redo", "tools"),
        p("btn.wardrobe.export", "top"),
        p("btn.wardrobe.import", "top"),
        p("btn.party.open", "top"),
        p("btn.wardrobe.cancel", "top"),
        p("btn.wardrobe.save_back", "top"),
        p("tab.wardrobe.slot.", "slots"),
        p("list.wardrobe.preset.", "slots"),
        p("badge.party.code", "slots"),
        p("btn.party.copy_link", "slots"),
        p("list.party.members", "slots"),
        p("canvas.wardrobe.grid", "grid"),
        p("canvas.wardrobe.preview", "preview"),
        p("err.wardrobe.", "errors"),
        p("toggle.wardrobe.preview_bg", "side"),
        p("badge.wardrobe.validator", "side"),
        p("input.wardrobe.", "side"),
        p("palette.wardrobe.color.", "palette"),
        p("readout.wardrobe.inks", "inks"),
        p("palette.wardrobe.custom.", "inks"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: Some(("top", 36.0)),
    backdrop: Backdrop::Slate,
};

/// Nodes kept in the QA snapshot for agents and walk suites but not drawn: players read the
/// same fact from a friendlier widget (`hud.retreat.remaining_ms` → the "Retreat 2.8s" bar,
/// `hud.world.aim_arc` / `hud.aim.*` → the world-space aim arc, `hud.selected_spell` → the
/// bronze-highlighted spell button in the dock, `hud.dock.spells` → the spell cards themselves).
pub const QA_ONLY: &[&str] = &[
    "hud.dock.spells",
    "hud.retreat.remaining_ms",
    "hud.world.aim_arc",
    "hud.aim.angle",
    "hud.aim.power",
    "hud.selected_spell",
];

const HUD: ScreenLayout = ScreenLayout {
    regions: &[
        r("world", [0.0, 0.0, 100.0, 100.0], Flow::Column, false),
        rc("top", [22.0, 1.0, 56.0, -1.0], Flow::Row, false),
        r("watch", [80.0, 9.0, 19.0, -1.0], Flow::Column, false),
        r("pause", [80.0, 1.0, 19.0, -1.0], Flow::Row, false),
        r("wizards", [1.0, 1.0, 20.0, -1.0], Flow::Column, true),
        rc("alerts", [30.0, 10.5, 40.0, -1.0], Flow::Column, false),
        rc("bars", [20.0, 84.5, 60.0, -1.0], Flow::Row, false),
        rc("dock", [1.0, 89.5, 98.0, -1.0], Flow::Row, false),
        r("sandbox", [82.0, 11.0, 17.0, -1.0], Flow::Column, true),
        r(
            "party_follow",
            [24.0, 11.5, 52.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("canvas.hud.world", "world"),
        p("hud.banner.turn", "top"),
        p("hud.phase", "top"),
        p("hud.bar.retreat", "top"),
        p("hud.timer.turn", "top"),
        p("hud.round.counter", "top"),
        p("hud.wind.vane", "top"),
        p("hud.net.transport", "pause"),
        p("btn.practice.return_lab", "pause"),
        p("btn.hud.watchers", "watch"),
        p("btn.hud.leave", "watch"),
        p("btn.hud.follow", "watch"),
        p("btn.hud.pause", "pause"),
        g("hud.artificer.", "wizards"),
        p("badge.hud.", "alerts"),
        p("hud.toast.callout", "alerts"),
        p("hud.world.aim_arc", "alerts"),
        p("hud.dock.spells", "dock"),
        p("btn.hud.spell.", "dock"),
        p("btn.hud.utility", "dock"),
        p("hud.selected_spell", "dock"),
        p("hud.bar.", "bars"),
        p("hud.retreat.", "bars"),
        p("hud.aim.", "bars"),
        p("hud.sandbox.toolbar", "sandbox"),
        p("toggle.sandbox.", "sandbox"),
        p("select.sandbox.", "sandbox"),
        p("btn.sandbox.", "sandbox"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: None,
    backdrop: Backdrop::Clear,
};

// ---------------------------------------------------------------------------------------------
// CompactTouch layouts (phone landscape 844×390 & 800×360, mobile spec §2–§3, §7).
// Exact CSS-px anchors/heights are refined in `view.rs` at UiScale(1.0) inside `SafeAreaInsets`.

const TITLE_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        r("rail", [1.5, 2.0, 46.0, 96.0], Flow::Column, false),
        r("topright", [48.5, 2.0, 50.0, -1.0], Flow::Row, false),
        r("party", [48.5, 16.5, 50.0, -1.0], Flow::Column, false),
        r(
            "party_follow",
            [48.5, 52.0, 50.0, -1.0],
            Flow::Column,
            false,
        ),
        r("corner", [56.0, 88.0, 42.5, -1.0], Flow::Row, false),
    ],
    rules: &[
        p("station.hub.", "rail"),
        p("btn.hub.", "rail"),
        p("btn.title.quick_duel", "rail"),
        p("btn.title.create_room", "rail"),
        p("btn.title.join_room", "rail"),
        p("btn.title.spellcraft", "rail"),
        p("btn.title.sandbox", "rail"),
        p("btn.title.world_canvas", "rail"),
        p("btn.title.wardrobe", "rail"),
        p("btn.party.open", "topright"),
        p("btn.title.replay_import", "topright"),
        p("btn.title.settings", "topright"),
        p("btn.global.mute", "topright"),
        p("badge.party.code", "party"),
        p("btn.party.copy_link", "party"),
        p("list.party.members", "party"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
        p("badge.title.", "corner"),
    ],
    header: Some(("rail", 32.0)),
    backdrop: Backdrop::World,
};

/// Percentage of the usable height shared by the two middle panels.
pub(super) const COMPACT_LOBBY_BODY_PCT: f32 = 65.5;

const LOBBY_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.0, 1.5, 98.0, -1.0], Flow::Row, true),
        r(
            "players",
            [1.0, 16.5, 57.5, COMPACT_LOBBY_BODY_PCT],
            Flow::Column,
            true,
        ),
        r(
            "settings",
            [59.5, 16.5, 39.5, COMPACT_LOBBY_BODY_PCT],
            Flow::Column,
            true,
        ),
        r(
            "party_follow",
            [18.0, 66.0, 64.0, -1.0],
            Flow::Column,
            false,
        ),
        r("bottom", [1.0, 83.5, 98.0, -1.0], Flow::Row, true),
    ],
    rules: &[
        p("badge.lobby.room_code", "top"),
        p("btn.lobby.copy_link", "top"),
        p("badge.lobby.transport", "top"),
        p("btn.party.open", "top"),
        p("btn.lobby.add_bot", "top"),
        p("list.lobby.players", "players"),
        p("badge.lobby.map_syncing", "players"),
        p("badge.lobby.peer_dropped", "players"),
        g("btn.lobby.team.", "players"),
        g("select.lobby.spellbook.", "players"),
        g("badge.lobby.ready.", "players"),
        g("btn.lobby.kick.", "players"),
        g("readout.lobby.llm_token.", "players"),
        g("btn.lobby.copy_llm_token.", "players"),
        p("err.lobby.", "players"),
        p("readout.lobby.opening", "players"),
        p("select.lobby.play_style", "settings"),
        p("select.lobby.map", "settings"),
        p("select.lobby.llm_think", "settings"),
        p("btn.lobby.toggle_rules", "settings"),
        p("panel.lobby.arena", "settings"),
        p("select.lobby.turn_timer", "settings"),
        p("select.lobby.retreat_timer", "settings"),
        p("select.lobby.sudden_death", "settings"),
        p("select.lobby.sd_round", "settings"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
        p("btn.lobby.open_craft", "bottom"),
        p("btn.lobby.open_wardrobe", "bottom"),
        p("btn.lobby.toggle_ready", "bottom"),
        p("btn.lobby.start_match", "bottom"),
        p("btn.lobby.leave", "bottom"),
    ],
    header: Some(("top", 24.0)),
    backdrop: Backdrop::Slate,
};

const FORGE_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.0, 1.0, 98.0, -1.0], Flow::Row, true),
        r("left", [1.0, 15.0, 48.0, 83.5], Flow::Column, true),
        r("right", [50.0, 15.0, 49.0, 83.5], Flow::Column, true),
        r(
            "party_follow",
            [18.0, 82.0, 64.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("btn.craft.cancel", "top"),
        p("input.craft.book_name", "top"),
        p("input.craft.spell_name", "top"),
        p("tab.craft.utility", "top"),
        p("btn.craft.clear_spell", "top"),
        p("btn.craft.testbox_reset", "top"),
        p("btn.craft.combos", "top"),
        p("btn.craft.export", "top"),
        p("btn.craft.import", "top"),
        p("select.craft.more", "top"),
        p("btn.party.open", "top"),
        p("btn.craft.duel", "top"),
        p("btn.craft.save_back", "top"),
        p("tab.craft.spell.", "left"),
        p("btn.craft.try_swap", "left"),
        p("btn.craft.paint_item", "left"),
        p("btn.craft.rail_prev", "left"),
        p("slot.craft.rune.", "left"),
        p("btn.craft.rail_next", "left"),
        p("btn.craft.suggest", "left"),
        p("btn.craft.rail_combos", "left"),
        p("btn.craft.move_left", "left"),
        p("btn.craft.move_right", "left"),
        p("btn.craft.tune_down", "left"),
        p("btn.craft.tune_up", "left"),
        p("btn.craft.shape", "left"),
        p("btn.craft.util.", "left"),
        p("meter.craft.", "left"),
        p("readout.craft.", "left"),
        p("err.craft.", "left"),
        p("err.import.", "left"),
        p("tab.craft.book.", "left"),
        p("btn.craft.add_book", "left"),
        p("btn.craft.books", "left"),
        p("canvas.craft.testbox", "left"),
        p("select.craft.mat_param", "left"),
        p("filter.craft.category.", "right"),
        p("card.craft.rune.", "right"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: None,
    backdrop: Backdrop::Slate,
};

const EDITOR_GATE_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        rc("gate", [0.0, 0.0, 100.0, 100.0], Flow::Column, false),
        r(
            "party_follow",
            [18.0, 82.0, 64.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("panel.mobile.editor_gate", "gate"),
        p("canvas.wardrobe.preview", "gate"),
        p("btn.party.open", "gate"),
        p("btn.canvas.exit", "gate"),
        p("btn.canvas.edit", "gate"),
        p("btn.canvas.library", "gate"),
        p("btn.wardrobe.edit", "gate"),
        p("btn.wardrobe.save_back", "gate"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: None,
    backdrop: Backdrop::Slate,
};

const HUD_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        r("world", [0.0, 0.0, 100.0, 100.0], Flow::Column, false),
        r("wizards", [0.8, 1.5, 20.0, -1.0], Flow::Column, true),
        rc("top", [21.5, 1.5, 57.0, -1.0], Flow::Row, false),
        r("watch", [79.0, 15.0, 20.0, -1.0], Flow::Column, false),
        r("pause", [79.0, 1.5, 20.0, -1.0], Flow::Row, false),
        rc("alerts", [26.0, 12.0, 48.0, -1.0], Flow::Column, false),
        r("pad", [1.0, 68.0, 16.0, -1.0], Flow::Column, false),
        rc("bars", [20.0, 79.0, 60.0, -1.0], Flow::Row, false),
        rc("dock", [17.0, 84.0, 66.0, -1.0], Flow::Row, false),
        r("actions", [86.0, 68.0, 13.0, -1.0], Flow::Column, false),
        r("sandbox", [69.0, 15.0, 30.0, -1.0], Flow::Wrap, true),
        r(
            "party_follow",
            [18.0, 14.0, 64.0, -1.0],
            Flow::Column,
            false,
        ),
    ],
    rules: &[
        p("canvas.hud.world", "world"),
        p("hud.banner.turn", "top"),
        p("hud.phase", "top"),
        p("hud.bar.retreat", "top"),
        p("hud.timer.turn", "top"),
        p("hud.round.counter", "top"),
        p("hud.wind.vane", "top"),
        p("hud.net.transport", "pause"),
        p("btn.practice.return_lab", "pause"),
        p("btn.hud.watchers", "watch"),
        p("btn.hud.leave", "watch"),
        p("btn.hud.follow", "watch"),
        p("btn.hud.pause", "pause"),
        g("hud.artificer.", "wizards"),
        p("btn.hud.touch.cancel_cast", "alerts"),
        p("badge.hud.", "alerts"),
        p("hud.toast.callout", "alerts"),
        p("hud.world.aim_arc", "alerts"),
        p("hold.hud.touch.hover", "pad"),
        p("hold.hud.touch.left", "pad"),
        p("hold.hud.touch.right", "pad"),
        p("hud.dock.spells", "dock"),
        p("btn.hud.spell.", "dock"),
        p("hud.selected_spell", "dock"),
        p("btn.hud.touch.pass", "actions"),
        p("btn.hud.utility", "actions"),
        p("hud.bar.", "bars"),
        p("hud.retreat.", "bars"),
        p("hud.aim.", "bars"),
        p("hud.sandbox.toolbar", "sandbox"),
        p("toggle.sandbox.", "sandbox"),
        p("select.sandbox.", "sandbox"),
        p("btn.sandbox.", "sandbox"),
        p("panel.party.follow", "party_follow"),
        p("btn.party.watch", "party_follow"),
        p("btn.party.follow_now", "party_follow"),
        p("btn.party.follow_cancel", "party_follow"),
    ],
    header: None,
    backdrop: Backdrop::Clear,
};

// Modals: a centred framed panel, tabs on top, a body column, a footer row of dismiss/confirm
// buttons (`place_modal`).

/// Button suffixes that belong in a modal's footer.
const FOOTER: &[&str] = &[
    "confirm",
    "cancel",
    "close",
    "save",
    "retry",
    "watch_replay",
    "export_replay",
    "rematch",
    "main_menu",
    "leave",
    "play",
];

pub fn screen_layout_for(screen: &str, mode: LayoutMode) -> &'static ScreenLayout {
    match (mode, screen) {
        (LayoutMode::CompactTouch, "screen.lobby_room") => &LOBBY_COMPACT,
        (LayoutMode::CompactTouch, "screen.spellcraft") => &FORGE_COMPACT,
        (LayoutMode::CompactTouch, "screen.world_canvas" | "screen.pixel_wardrobe") => {
            &EDITOR_GATE_COMPACT
        }
        (LayoutMode::CompactTouch, "screen.match_hud") => &HUD_COMPACT,
        (LayoutMode::CompactTouch, "screen.replay") => &super::replay::REPLAY_COMPACT,
        (LayoutMode::CompactTouch, _) => &TITLE_COMPACT,
        (LayoutMode::Desktop, "screen.lobby_room") => &LOBBY,
        (LayoutMode::Desktop, "screen.spellcraft") => &FORGE,
        (LayoutMode::Desktop, "screen.world_canvas") => &CANVAS,
        (LayoutMode::Desktop, "screen.pixel_wardrobe") => &WARDROBE,
        (LayoutMode::Desktop, "screen.match_hud") => &HUD,
        (LayoutMode::Desktop, "screen.replay") => &super::replay::REPLAY_DESKTOP,
        (LayoutMode::Desktop, _) => &TITLE,
    }
}

/// Modal panel width in logical px (desktop).
pub fn modal_width(modal: &str) -> f32 {
    match modal {
        "modal.anvil" => 1020.0,
        "modal.settings" => 680.0,
        "modal.post_match" => 720.0,
        "modal.party" => 620.0,
        "modal.share_code" | "modal.import_code" | "modal.p2p_host" | "modal.p2p_join" => 640.0,
        "modal.confirm_forfeit" | "modal.confirm_discard" => 440.0,
        _ => 520.0,
    }
}

/// Modal panel width for `mode` and usable viewport width `usable_w` (mobile spec §2.1).
pub fn modal_width_for(modal: &str, mode: LayoutMode, usable_w: f32) -> f32 {
    match mode {
        LayoutMode::Desktop => modal_width(modal),
        LayoutMode::CompactTouch => (usable_w - 32.0).clamp(280.0, 580.0),
    }
}

/// Where a node goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub region: &'static str,
    /// Rule index (spec order), then id.
    pub order: usize,
    /// Row key for grouped families (the trailing index).
    pub row: Option<u16>,
}

fn matches(pattern: &str, id: &str) -> bool {
    pattern == "*" || pattern == id || (pattern.ends_with('.') && id.starts_with(pattern))
}

/// The trailing index of a family member (`btn.lobby.team.3` → 3, `hud.artificer.1.hp` → 1).
fn family_index(id: &str) -> Option<u16> {
    id.split('.').find_map(|s| s.parse().ok())
}

/// Placement of a screen node. `None` for the screen node itself.
pub fn place_screen(layout: &ScreenLayout, id: &QaId) -> Placement {
    let s = id.as_str();
    if s.starts_with("toast.") {
        return Placement {
            region: TOASTS.name,
            order: 0,
            row: None,
        };
    }
    for (i, rule) in layout.rules.iter().enumerate() {
        if matches(rule.pattern, s) {
            return Placement {
                region: rule.region,
                order: i,
                row: if rule.group { family_index(s) } else { None },
            };
        }
    }
    Placement {
        region: MISC.name,
        order: usize::MAX,
        row: None,
    }
}

/// Placement of a node inside a modal.
pub fn place_modal(id: &QaId) -> Placement {
    let s = id.as_str();
    let last = s.rsplit('.').next().unwrap_or("");
    let (region, order) = if s.starts_with("toast.") {
        (TOASTS.name, 0)
    } else if s.starts_with("tab.") {
        ("tabs", 0)
    } else if s == "readout.settings.credits" {
        ("footer", 0)
    } else if s == "readout.settings.instant_movement" || s == "readout.create.mode" {
        ("body", 2) // under its toggle or list
    } else if s == "btn.party.leave" {
        ("footer", 2) // after Close, never beside the button that plays
    } else if s == "btn.party.follow_cancel" {
        ("footer", 0) // before Join room; the buttons after it keep their places
    } else if s.starts_with("btn.") && !s.starts_with("btn.profile.") && FOOTER.contains(&last) {
        ("footer", 1)
    } else {
        // Body order: read-outs first, then inputs, controls, errors last.
        let o = match s.split('.').next().unwrap_or("") {
            "readout" | "badge" | "list" | "panel" => 0,
            "input" => 1,
            "select" | "slider" | "toggle" => 2,
            "btn" => 3,
            "err" => 4,
            _ => 5,
        };
        ("body", o)
    };
    Placement {
        region,
        order,
        row: None,
    }
}

/// Declaration rank in the `ui::ids` registry (which follows UA Part III order); families rank
/// by their declaration too, then by slot.
fn registry_rank(id: &str) -> usize {
    if let Some(i) = ui::ids::FIXED.iter().position(|f| f.0 == id) {
        return i;
    }
    ui::ids::FAMILIES
        .iter()
        .position(|f| {
            id.strip_prefix(f.prefix).is_some_and(|r| {
                r.starts_with('.') && (f.suffix.is_empty() || r.ends_with(f.suffix))
            })
        })
        .map_or(usize::MAX, |i| ui::ids::FIXED.len() + i)
}

/// Display order of siblings: UA/registry order, then numeric-aware id order (`wand.10` after
/// `wand.9`).
pub fn id_order(a: &str, b: &str) -> core::cmp::Ordering {
    registry_rank(a)
        .cmp(&registry_rank(b))
        .then_with(|| natural(a, b))
}

fn natural(a: &str, b: &str) -> core::cmp::Ordering {
    // Keep the layer tabs in body order and the portraits in catalog order.
    // Their stable IDs predate the displayed outfit names.
    for (prefix, slots) in [
        (
            "filter.craft.category.",
            &["all", "delivery", "modifier", "trigger", "enhancement"][..],
        ),
        (
            "card.craft.rune.",
            &[
                "ball",
                "line",
                "gas",
                "brush",
                "liquid",
                "element",
                "dig",
                "create_terrain",
                "bounce",
                "explosive",
                "trail",
                "split",
                "straight",
                "black_hole",
                "shatter",
                "transmute",
                "sticky",
                "volcano",
                "homing_drift",
                "boomerang",
                "phase_step",
                "on_impact",
                "on_bounce",
                "short_fuse",
                "pulse",
                "airburst",
                "when_near",
                "on_expire",
                "range_up",
                "size_up",
                "duration_up",
                "cooldown_up",
                "power_up",
                "force_up",
            ][..],
        ),
        ("tab.wardrobe.slot.", ui::docs::SKIN_LAYERS),
        ("list.wardrobe.preset.", ui::docs::SKIN_PRESETS),
    ] {
        if let (Some(left), Some(right)) = (a.strip_prefix(prefix), b.strip_prefix(prefix)) {
            let rank = |id: &str| slots.iter().position(|&s| s == id).unwrap_or(slots.len());
            return rank(left).cmp(&rank(right)).then_with(|| left.cmp(right));
        }
    }
    let mut x = a.split('.');
    let mut y = b.split('.');
    loop {
        match (x.next(), y.next()) {
            (None, None) => return core::cmp::Ordering::Equal,
            (None, Some(_)) => return core::cmp::Ordering::Less,
            (Some(_), None) => return core::cmp::Ordering::Greater,
            (Some(p), Some(q)) => {
                let o = match (p.parse::<u32>(), q.parse::<u32>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    _ => p.cmp(q),
                };
                if o != core::cmp::Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use ui::shell::HeadlessShell;
    use ui::{Role, UiAction};

    /// Every node of every state reachable in a few clicks has a real region (not `misc`), and
    /// every rule names a region its screen declares.
    #[test]
    fn every_reachable_node_is_placed() {
        for mode in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            for screen in [
                "screen.title",
                "screen.lobby_room",
                "screen.spellcraft",
                "screen.world_canvas",
                "screen.pixel_wardrobe",
                "screen.match_hud",
                "screen.replay",
            ] {
                let l = screen_layout_for(screen, mode);
                for rule in l.rules {
                    assert!(
                        l.regions.iter().any(|r| r.name == rule.region),
                        "{mode:?} {screen}: rule {} names missing region {}",
                        rule.pattern,
                        rule.region
                    );
                }
            }
            let mut seen = BTreeSet::new();
            let mut unplaced = BTreeSet::new();
            let mut start = HeadlessShell::stub();
            start.set_layout(mode);
            let mut frontier = vec![start];
            for _ in 0..3 {
                let mut next = Vec::new();
                for sh in &frontier {
                    let snap = sh.snapshot();
                    for (id, n) in &snap.nodes {
                        if !n.enabled || !matches!(n.role, Role::Button | Role::Tab | Role::Toggle)
                        {
                            continue;
                        }
                        let mut c = sh.clone();
                        c.act(UiAction::Click(id.clone()));
                        for _ in 0..60 {
                            c.tick(16);
                        }
                        let s = c.snapshot();
                        let key = format!("{} {:?}", s.active_screen, s.open_modals);
                        if seen.insert(key) {
                            let layout = screen_layout_for(s.active_screen.as_str(), mode);
                            for nid in s.nodes.keys() {
                                let st = nid.as_str();
                                if st.starts_with("screen.")
                                    || st.starts_with("modal.")
                                    || *nid == ui::ids::BTN_FEEDBACK_OPEN.id()
                                {
                                    continue;
                                }
                                let pl = if s.open_modals.is_empty() {
                                    place_screen(layout, nid)
                                } else {
                                    place_modal(nid)
                                };
                                if pl.region == MISC.name {
                                    unplaced.insert(nid.to_string());
                                }
                            }
                            next.push(c);
                        }
                    }
                }
                frontier = next;
            }
            assert!(
                seen.len() >= 15,
                "{mode:?}: explored only {} states",
                seen.len()
            );
            assert!(
                unplaced.is_empty(),
                "{mode:?}: nodes with no region: {unplaced:?}"
            );
        }
    }

    #[test]
    fn editor_party_controls_cannot_push_save_out_of_the_header() {
        for name in [
            "badge.party.code",
            "btn.party.copy_link",
            "list.party.members",
        ] {
            let id = QaId::parse(name).unwrap();
            assert_eq!(place_screen(&FORGE, &id).region, "books", "{name}");
            assert_eq!(place_screen(&WARDROBE, &id).region, "slots", "{name}");
        }
        for name in [
            "btn.wardrobe.cancel",
            "btn.wardrobe.save_back",
            "btn.party.open",
        ] {
            let id = QaId::parse(name).unwrap();
            assert_eq!(place_screen(&WARDROBE, &id).region, "top", "{name}");
        }
        for name in [
            "btn.craft.save_back",
            "btn.craft.combos",
            "btn.craft.duel",
            "btn.party.open",
        ] {
            let id = QaId::parse(name).unwrap();
            assert_eq!(place_screen(&FORGE, &id).region, "top", "{name}");
        }
    }

    #[test]
    fn rules_match_and_group() {
        let id = QaId::parse("btn.lobby.team.3").unwrap();
        let pl = place_screen(&LOBBY, &id);
        assert_eq!((pl.region, pl.row), ("players", Some(3)));
        let hp = QaId::parse("hud.artificer.1.hp").unwrap();
        assert_eq!(place_screen(&HUD, &hp).row, Some(1));
        let c = QaId::parse("btn.create.confirm").unwrap();
        assert_eq!(place_modal(&c).region, "footer");
        let g = QaId::parse("btn.p2p.generate_invite").unwrap();
        assert_eq!(place_modal(&g).region, "body");
        // Close stands between Play together and Leave Party.
        let order = |id| {
            let p = place_modal(&QaId::parse(id).unwrap());
            (p.region, p.order)
        };
        assert_eq!(order("btn.party.play"), order("btn.party.close"));
        assert!(order("btn.party.close") < order("btn.party.leave"));
        assert!(order("btn.party.follow_cancel") < order("btn.party.play"));
        assert_eq!(order("btn.party.follow_cancel").0, "footer");
        assert_eq!(
            id_order("tab.craft.spell.10", "tab.craft.spell.9"),
            core::cmp::Ordering::Greater
        );
        // UA order, not alphabetical: Audio before Accessibility, Master before Ambience.
        assert_eq!(
            id_order("tab.settings.audio", "tab.settings.a11y"),
            core::cmp::Ordering::Less
        );
        // The line that explains a setting sits right under it.
        let (toggle, line) = (
            "toggle.settings.instant_movement",
            "readout.settings.instant_movement",
        );
        assert_eq!(id_order(toggle, line), core::cmp::Ordering::Less);
        assert_eq!(
            place_modal(&QaId::parse(toggle).unwrap()).order,
            place_modal(&QaId::parse(line).unwrap()).order
        );
        assert_eq!(
            id_order("slider.settings.master", "slider.settings.ambience"),
            core::cmp::Ordering::Less
        );
    }
}
