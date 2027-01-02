//! UI-1 (headless): suites A, C, D, E pass; UI-2 coverage report; UI-3/4/5 via the crawler.

use ui::LayoutMode;
use ui::walk::{self, Coverage, Suite};

fn suites_in(rel: &str) -> Vec<(String, Suite)> {
    let dir = format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("suite_") && n.ends_with(".json"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let suite: Suite =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (p.display().to_string(), suite)
        })
        .collect()
}

fn suites() -> Vec<(String, Suite)> {
    suites_in("tests/ui")
}

fn first_visits(layout: LayoutMode) -> Coverage {
    let mut coverage = Coverage::default();
    for (invitation, steps) in [
        (
            false,
            r#"[{"expect":{"modals":["modal.welcome"]}},
                   {"do":"type","id":"input.welcome.name","text":"Vesper"},
                   {"do":"click","id":"btn.welcome.enter"},
                   {"expect":{"screen":"screen.title","modals":[],"node":"btn.feedback.open","enabled":true}},
                   {"do":"click","id":"station.hub.simulator"},
                   {"do":"click","id":"btn.hub.menu"},
                   {"expect":{"modals":["modal.hub_menu"],"node":"btn.feedback.open","enabled":true}},
                   {"do":"click","id":"btn.feedback.open"},
                   {"expect":{"modals":["modal.hub_menu"]}},
                   {"do":"click","id":"btn.hub.back"},
                   {"expect":{"screen":"screen.title","modals":[],"node":"btn.hub.combos","enabled":true}},
                   {"do":"click","id":"btn.hub.combos"},
                   {"expect":{"screen":"screen.spellcraft","node":"btn.combo.use","enabled":true}},
                   {"do":"click","id":"btn.combo.back"},
                   {"do":"click","id":"btn.craft.cancel"},
                   {"do":"click","id":"btn.hub.practice"},
                   {"expect":{"screen":"screen.match_hud"}}]"#,
        ),
        (
            true,
            r#"[{"expect":{"modals":["modal.welcome"]}},
                  {"do":"click","id":"btn.welcome.solo"},
                  {"do":"click","id":"btn.welcome.guest"},
                  {"expect":{"screen":"screen.title","modals":[]}}]"#,
        ),
    ] {
        let mut shell = ui::shell::HeadlessShell::stub();
        shell.set_layout(layout);
        shell.model.begin_visit(false, invitation);
        shell.model.set_lab_signs([ui::model::LabSign::Words; 2]);
        let suite = Suite {
            name: "First visit".into(),
            description: String::new(),
            setup: walk::Setup {
                layout,
                ..Default::default()
            },
            steps: serde_json::from_str(steps).unwrap(),
        };
        let result = walk::run_suite_on(&suite, shell);
        assert!(result.passed(), "{:?}", result.failure);
        coverage.merge(&result.coverage);
    }
    coverage
}

/// Exercise the shipped palette and the entire over-budget editing window.
/// Walking backwards by removing the tail proves that even an oversized
/// draft can be repaired without discarding its first ingredient.
fn emitter_workshop(layout: LayoutMode) -> Coverage {
    use ui::ids::*;
    let mut cat = ui::Catalog::stub();
    let set = content::load(&content::builtin::files()).unwrap();
    cat.tables = std::sync::Arc::new(content::compile(&set).unwrap());
    cat.presets = content::spellbooks(&set, &cat.tables).unwrap();
    let mut shell = ui::shell::HeadlessShell::with_catalog(std::sync::Arc::new(cat));
    shell.set_layout(layout);
    let mut cov = Coverage::default();
    let act = |shell: &mut ui::shell::HeadlessShell, cov: &mut Coverage, id: QaId| {
        let snap = shell.snapshot_arc();
        cov.observe(&snap);
        let node = &snap.nodes[&id];
        assert!(node.enabled, "disabled {id}");
        let action = if node.role == ui::Role::Canvas {
            ui::UiAction::Canvas {
                id: id.clone(),
                op: ui::CanvasOp::ClickAt { x: 3, y: 4 },
            }
        } else {
            ui::UiAction::Click(id.clone())
        };
        shell.act(action);
        cov.activated.insert(id);
    };
    act(&mut shell, &mut cov, STATION_HUB_CRAFTING.id());
    if layout == LayoutMode::CompactTouch {
        shell.model.fold_tools(4);
        act(&mut shell, &mut cov, SELECT_CRAFT_MORE.id());
        shell.model.fold_tools(0);
    }
    act(&mut shell, &mut cov, BTN_CRAFT_ADD_BOOK.id());
    let original = shell.model.forge_preview().0.clone();
    act(&mut shell, &mut cov, BTN_CRAFT_TRY_SWAP.id());
    let rune = SELECT_COMBO_RUNE.id();
    let option = shell.model.options(&rune)[0].0.clone();
    cov.observe(&shell.snapshot_arc());
    shell.act(ui::UiAction::Select {
        id: rune.clone(),
        option,
    });
    cov.activated.insert(rune);
    shell.act(ui::UiAction::Select {
        id: SELECT_COMBO_LESSON.id(),
        option: "Gas".into(),
    });
    assert_ne!(shell.model.forge_preview().0.spells[0], original.spells[0]);
    act(&mut shell, &mut cov, BTN_COMBO_USE.id());
    assert_eq!(
        shell.snapshot_arc().nodes[&BTN_CRAFT_CLEAR_SPELL.id()].label,
        "Undo swap"
    );
    act(&mut shell, &mut cov, BTN_CRAFT_CLEAR_SPELL.id());
    assert_eq!(shell.model.forge_preview().0, &original);
    let cards = shell.snapshot_arc();
    for (id, n) in &cards.nodes {
        if n.role == ui::Role::Card {
            act(&mut shell, &mut cov, id.clone());
            let snap = shell.snapshot_arc();
            let slot = &snap.nodes[&SLOT_CRAFT_RUNE.at(1).unwrap()];
            assert!(slot.selected);
            let rail = &shell.model.forge_preview().0.spells[0].0;
            let rune = &shell.model.catalog().tables.modules[usize::from(rail[1].module)];
            assert_eq!(id.as_str(), format!("card.craft.rune.{}", rune.id));
            act(&mut shell, &mut cov, SLOT_CRAFT_RUNE.at(1).unwrap());
        }
    }
    let mut click = |id| act(&mut shell, &mut cov, id);
    click(CARD_CRAFT_RUNE.named("create_terrain").unwrap());
    click(BTN_CRAFT_SHAPE.id());
    click(BTN_STAMP_CANCEL.id());
    click(BTN_CRAFT_SHAPE.id());
    for id in BTN_STAMP_PRESET.all() {
        click(id)
    }
    click(BTN_STAMP_CLEAR.id());
    click(CANVAS_STAMP_GRID.id());
    click(BTN_STAMP_APPLY.id());
    click(SLOT_CRAFT_RUNE.at(1).unwrap());
    click(CARD_CRAFT_RUNE.named("range_up").unwrap());
    click(BTN_CRAFT_TUNE_UP.id());
    click(BTN_CRAFT_TUNE_DOWN.id());
    click(BTN_CRAFT_MOVE_LEFT.id());
    click(BTN_CRAFT_MOVE_RIGHT.id());
    for _ in 2..sim::SPELL_MAX_MODULES {
        // Ordinary modifiers remain separate, unlike enhancement levels.
        click(CARD_CRAFT_RUNE.named("bounce").unwrap());
    }
    click(BTN_CRAFT_RAIL_PREV.id());
    click(BTN_CRAFT_RAIL_NEXT.id());
    for i in (1..sim::SPELL_MAX_MODULES).rev() {
        let id = SLOT_CRAFT_RUNE.at(i as u16).unwrap();
        click(id.clone());
        click(id);
    }
    // One piece is left: the examples are offered beside it.
    click(BTN_CRAFT_RAIL_COMBOS.id());
    click(BTN_COMBO_BACK.id());
    assert!(cov.visible.contains(&ERR_CRAFT_BUDGET.id()));
    assert!(shell.snapshot_arc().nodes[&BTN_CRAFT_SAVE_BACK.id()].enabled);
    assert_eq!(shell.model.forge_preview().0.spells[0].0.len(), 1);
    cov
}

/// The one rune that a new book suggests to somebody new, taken and given back.
fn new_book(layout: LayoutMode) -> Coverage {
    use ui::ids::*;
    let mut cat = ui::Catalog::stub();
    let set = content::load(&content::builtin::files()).unwrap();
    cat.tables = std::sync::Arc::new(content::compile(&set).unwrap());
    cat.presets = content::spellbooks(&set, &cat.tables).unwrap();
    let mut shell = ui::shell::HeadlessShell::with_catalog(std::sync::Arc::new(cat));
    shell.set_layout(layout);
    shell.model.set_newcomer(true);
    let mut cov = Coverage::default();
    for id in [
        STATION_HUB_CRAFTING,
        BTN_CRAFT_ADD_BOOK,
        BTN_CRAFT_SUGGEST,
        BTN_CRAFT_CLEAR_SPELL,
        BTN_CRAFT_SUGGEST,
    ] {
        let snap = shell.snapshot_arc();
        cov.observe(&snap);
        assert!(snap.nodes[&id.id()].enabled, "{}", id.id());
        shell.act(ui::UiAction::Click(id.id()));
        cov.activated.insert(id.id());
    }
    cov
}

/// Every place in the longest list of books, beside the editor and in the full list.
fn long_codex(layout: LayoutMode) -> Coverage {
    use ui::ids::*;
    use ui::shell::HeadlessShell;
    let mut shell = HeadlessShell::stub();
    shell.set_layout(layout);
    let mut book = shell.model.catalog().presets[0].clone();
    let places = TAB_CODEX_BOOK.all().len();
    let entries = (0..places - shell.model.catalog().presets.len())
        .map(|i| {
            book.name = format!("Book {i}");
            ui::codex::WireEntry {
                handle: Some(i as u32),
                book: proto::encode(&book),
                ..Default::default()
            }
        })
        .collect();
    let wire = ui::codex::Wire {
        entries,
        hidden: 2,
        ..Default::default()
    };
    shell.act(ui::UiAction::Loaded {
        key: ui::model::keys::CODEX.into(),
        bytes: Some(proto::encode(&wire)),
    });
    let mut cov = Coverage::default();
    let mut click = |shell: &mut HeadlessShell, id: QaId| {
        cov.observe(&shell.snapshot());
        assert!(shell.snapshot_arc().nodes[&id].enabled, "{id}");
        shell.act(ui::UiAction::Click(id.clone()));
        cov.activated.insert(id);
        cov.observe(&shell.snapshot());
    };
    click(&mut shell, STATION_HUB_CRAFTING.id());
    for i in 0..places as u16 {
        click(&mut shell, BTN_CRAFT_BOOKS.id());
        click(&mut shell, TAB_CODEX_BOOK.at(i).unwrap());
        click(&mut shell, BTN_CODEX_CLOSE.id());
        click(&mut shell, TAB_CRAFT_BOOK.at(i).unwrap());
        assert_eq!(shell.model.open_book(), Some(usize::from(i)));
    }
    // Take every ready-made book out and add each one again.
    click(&mut shell, BTN_CRAFT_BOOKS.id());
    click(&mut shell, BTN_CODEX_SORT.id());
    click(&mut shell, BTN_CODEX_UNDO.id());
    shell.act(ui::UiAction::Type {
        id: INPUT_CODEX_FIND.id(),
        text: "book 7".into(),
    });
    click(&mut shell, BTN_CODEX_FIND_CLEAR.id());
    let again = BTN_CODEX_AGAIN.all();
    for _ in &again {
        click(&mut shell, TAB_CODEX_BOOK.at(0).unwrap());
        click(&mut shell, BTN_CODEX_REMOVE.id());
    }
    // From the last button on, because the ones behind it move up.
    for id in again.into_iter().rev() {
        click(&mut shell, id);
    }
    cov.activated.insert(INPUT_CODEX_FIND.id());
    cov
}

#[test]
fn watching_controls_work_in_both_layouts() {
    for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
        watching(layout);
    }
}

/// The end of a trial by the leader's rules, which says how it was decided.
fn a_decided_trial(layout: LayoutMode) -> Coverage {
    use ui::UiAction;
    use ui::shell::RoomService;
    let mut shell = ui::shell::HeadlessShell::stub();
    shell.set_layout(layout);
    let mut cov = Coverage::default();
    let m = &mut shell.model;
    let mut rooms = ui::shell::LoopbackRooms::new(proto::BlobHash(1));
    let mut lobby = rooms
        .join(&proto::RoomCode("234567".into()), "Bo")
        .into_iter()
        .find_map(|a| match a {
            UiAction::RoomJoined { lobby, .. } => Some(lobby),
            _ => None,
        })
        .unwrap();
    lobby.started = true;
    let seat = Some(sim::SeatId(0));
    m.update(UiAction::RoomJoined { lobby, seat });
    let why = "The Art of Waiting: Mara hit nobody, and Nina fell last at 1:59";
    m.update(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
        outcome: Some(sim::Outcome::Win(sim::TeamId(0))),
        gave_up: false,
        rows: Vec::new(),
        highlight: None,
        why: Some(why.into()),
        cast_log: Vec::new(),
        has_replay: false,
        knockout_without_line: false,
    })));
    let end = m.view();
    cov.observe(&end);
    assert_eq!(end.nodes[&ui::ids::READOUT_POST_WHY.id()].label, why);
    cov
}

fn watching(layout: LayoutMode) -> Coverage {
    use ui::ids::*;
    use ui::shell::RoomService;
    use ui::{UiAction, UiEffect};
    let mut shell = ui::shell::HeadlessShell::stub();
    shell.set_layout(layout);
    let mut cov = Coverage::default();
    let state = proto::PartyState {
        code: proto::derive_party_code(&proto::PartySecret([7; 16])),
        leader: proto::MemberId(1),
        members: vec![
            proto::PartyMember {
                id: proto::MemberId(1),
                name: "Ada".into(),
                presence: proto::Presence::InMatch,
                online: true,
            },
            proto::PartyMember {
                id: proto::MemberId(2),
                name: "Mara".into(),
                presence: proto::Presence::InLab,
                online: true,
            },
        ],
        open: true,
        members_can_launch: true,
        game: Some(proto::RoomCode("234567".into())),
        lab: None,
        practice: None,
        watchable: true,
        live_watch: None,
    };
    let m = &mut shell.model;
    m.update(UiAction::Party(ui::PartyUiEvent::Welcome {
        member_id: proto::MemberId(2),
        state: Box::new(state),
    }));
    let mut click = |m: &mut ui::UiModel, id: FixedId| {
        let s = m.view();
        cov.observe(&s);
        assert!(s.nodes[&id.id()].enabled);
        cov.activated.insert(id.id());
        m.update(UiAction::Click(id.id()))
    };
    let effects = click(m, BTN_PARTY_WATCH);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, UiEffect::WatchRoom { .. }))
    );
    let mut rooms = ui::shell::LoopbackRooms::new(proto::BlobHash(1));
    let mut lobby = rooms
        .join(&proto::RoomCode("234567".into()), "Bo")
        .into_iter()
        .find_map(|a| match a {
            UiAction::RoomJoined { lobby, .. } => Some(lobby),
            _ => None,
        })
        .unwrap();
    lobby.started = true;
    m.update(UiAction::RoomJoined { lobby, seat: None });
    m.update(UiAction::Watchers(vec!["Mara".into()]));
    click(m, BTN_HUD_WATCHERS);
    m.update(UiAction::CameraFree(true));
    click(m, BTN_HUD_FOLLOW);
    assert!(!m.camera_free());
    assert!(click(m, BTN_HUD_LEAVE).contains(&UiEffect::LeaveRoom));
    assert!(m.watching_room().is_none());
    cov
}

#[test]
fn suites_pass_headless() {
    let all = suites();
    assert!(all.len() >= 4, "expected suites A, C, D, E");
    let mut cov = first_visits(LayoutMode::Desktop);
    cov.merge(&emitter_workshop(LayoutMode::Desktop));
    cov.merge(&watching(LayoutMode::Desktop));
    cov.merge(&a_decided_trial(LayoutMode::Desktop));
    cov.merge(&long_codex(LayoutMode::Desktop));
    cov.merge(&new_book(LayoutMode::Desktop));
    let mut failures = Vec::new();
    for (path, suite) in &all {
        let r = walk::run_suite(suite);
        println!(
            "{}: {} steps, {}",
            r.name,
            r.steps_run,
            if r.passed() { "pass" } else { "FAIL" }
        );
        if let Some((i, msg)) = &r.failure {
            failures.push(format!("{path} step {i}: {msg}"));
        }
        cov.merge(&r.coverage);
    }
    let report = cov.report();
    println!("suite coverage: {report}");
    println!("unseen: {:?}", report.unseen);
    println!("unactivated: {:?}", report.unactivated);
    assert!(failures.is_empty(), "{failures:#?}");
    // UI-2: full coverage (exemptions in `walk::EXEMPT` carry their reasons).
    assert!(
        report.unseen.is_empty(),
        "never visible: {:?}",
        report.unseen
    );
    assert!(
        report.unactivated.is_empty(),
        "never activated: {:?}",
        report.unactivated
    );
}

#[test]
fn crawler_finds_no_violations() {
    let mut cov = Coverage::default();
    for seed in [1u64, 2, 3, 4] {
        let r = walk::crawl(seed, 1500);
        println!("crawl seed {seed}: {} steps, {} states", r.steps, r.states);
        assert!(r.violations.is_empty(), "seed {seed}: {:#?}", r.violations);
        cov.merge(&r.coverage);
    }
    let report = cov.report();
    println!("crawler coverage: {report}");
    println!("unseen: {:?}", report.unseen);
}

#[test]
fn mobile_suites_pass_headless() {
    let all = suites_in("tests/ui/mobile");
    assert!(!all.is_empty(), "expected tests/ui/mobile/suite_*.json");
    let mut cov = first_visits(LayoutMode::CompactTouch);
    cov.merge(&emitter_workshop(LayoutMode::CompactTouch));
    cov.merge(&watching(LayoutMode::CompactTouch));
    cov.merge(&a_decided_trial(LayoutMode::CompactTouch));
    cov.merge(&long_codex(LayoutMode::CompactTouch));
    cov.merge(&new_book(LayoutMode::CompactTouch));
    let mut failures = Vec::new();
    for (path, suite) in &all {
        assert_eq!(
            suite.setup.layout,
            LayoutMode::CompactTouch,
            "{path} must set layout: compact_touch"
        );
        let r = walk::run_suite(suite);
        println!(
            "{}: {} steps, {}",
            r.name,
            r.steps_run,
            if r.passed() { "pass" } else { "FAIL" }
        );
        if let Some((i, msg)) = &r.failure {
            failures.push(format!("{path} step {i}: {msg}"));
        }
        cov.merge(&r.coverage);
    }
    let report = cov.report_for(LayoutMode::CompactTouch);
    println!("mobile suite coverage: {report}");
    println!("unseen: {:?}", report.unseen);
    println!("unactivated: {:?}", report.unactivated);
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(
        report.unseen.is_empty(),
        "never visible in CompactTouch: {:?}",
        report.unseen
    );
    assert!(
        report.unactivated.is_empty(),
        "never activated in CompactTouch: {:?}",
        report.unactivated
    );
}

#[test]
fn crawler_finds_no_violations_compact_touch() {
    let mut cov = Coverage::default();
    for seed in [1u64, 2, 3, 4] {
        let r = walk::crawl_layout(seed, 1500, LayoutMode::CompactTouch);
        println!(
            "compact_touch crawl seed {seed}: {} steps, {} states",
            r.steps, r.states
        );
        assert!(r.violations.is_empty(), "seed {seed}: {:#?}", r.violations);
        cov.merge(&r.coverage);
    }
    let report = cov.report_for(LayoutMode::CompactTouch);
    println!("compact_touch crawler coverage: {report}");
}
