//! Permanent regression tests for Party-2 security findings B2 (live-match follow guard &
//! persistent `Sit Out` opt-out) and M2 (room-code normalization on `PartyState.game`).

use proto::{
    MemberId, PartyMember, PartySecret, PartyState, Presence, RoomCode, derive_party_code,
};
use ui::shell::HeadlessShell;
use ui::{PartyUiEvent, UiAction, ids};

fn party_state(game: Option<&str>) -> PartyState {
    PartyState {
        watchable: false,
        live_watch: None,
        code: derive_party_code(&PartySecret([0x33; 16])),
        leader: MemberId(1),
        members: vec![
            PartyMember {
                id: MemberId(1),
                name: "Morgana".into(),
                presence: Presence::InLab,
                online: true,
            },
            PartyMember {
                id: MemberId(2),
                name: "Hecate".into(),
                presence: Presence::InLab,
                online: true,
            },
        ],
        open: true,
        members_can_launch: false,
        lab: None,
        practice: None,
        game: game.map(|g| RoomCode(g.into())),
    }
}

#[test]
fn follow_countdown_does_not_pull_player_out_of_live_match() {
    let mut sh = HeadlessShell::stub();
    sh.act(UiAction::Party(PartyUiEvent::Welcome {
        member_id: MemberId(2),
        state: Box::new(party_state(Some("234567"))),
    }));
    assert!(
        sh.snapshot()
            .nodes
            .contains_key(&ids::PANEL_PARTY_FOLLOW.id()),
        "follow prompt should appear on Title"
    );

    // 1 s into the countdown, the player starts their own local Quick Duel match.
    sh.tick(1000);
    sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
    sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
    sh.tick(100);
    for id in [
        ids::BTN_LOBBY_TOGGLE_READY.id(),
        ids::BTN_LOBBY_START_MATCH.id(),
    ] {
        if sh.snapshot().nodes.contains_key(&id) {
            sh.act(UiAction::Click(id));
        }
    }
    sh.tick(100);
    let in_match = sh.snapshot();
    assert_eq!(in_match.active_screen, ids::SCREEN_MATCH_HUD.id());
    assert!(
        !in_match.nodes.contains_key(&ids::PANEL_PARTY_FOLLOW.id()),
        "follow prompt must be cleared on entering a live match"
    );

    // Advance well past the original 3 s countdown — must NEVER pull the player out of match_hud!
    sh.tick(3500);
    let after = sh.snapshot();
    assert_eq!(
        after.active_screen,
        ids::SCREEN_MATCH_HUD.id(),
        "party follow countdown pulled player out of live match!"
    );
    assert!(
        !after.nodes.contains_key(&ids::BADGE_LOBBY_ROOM_CODE.id()),
        "must not have joined the announced room mid-match"
    );
}

#[test]
fn sit_out_persists_across_clear_and_reannounce_until_manual_join_or_leave() {
    let mut sh = HeadlessShell::stub();
    sh.act(UiAction::Party(PartyUiEvent::Welcome {
        member_id: MemberId(2),
        state: Box::new(party_state(Some("234567"))),
    }));

    // Player clicks Sit Out.
    sh.act(UiAction::Click(ids::BTN_PARTY_FOLLOW_CANCEL.id()));
    assert!(
        !sh.snapshot()
            .nodes
            .contains_key(&ids::PANEL_PARTY_FOLLOW.id())
    );

    // Leader clears and re-announces the same room (or a brand new room).
    sh.act(UiAction::Party(PartyUiEvent::State(Box::new(party_state(
        None,
    )))));
    sh.act(UiAction::Party(PartyUiEvent::State(Box::new(party_state(
        Some("234567"),
    )))));
    let prompted = sh.snapshot();
    assert!(
        prompted
            .nodes
            .get(&ids::PANEL_PARTY_FOLLOW.id())
            .and_then(|n| n.value.as_deref())
            .is_some_and(|v| v.contains("Join when ready")),
        "after Sit Out, re-announce must prompt-only without auto-join countdown"
    );
    assert_eq!(sh.model.party_follow_remaining_ms(), None);

    // Even after 5 seconds, player is NEVER auto-pulled into the room.
    sh.tick(5000);
    let still_title = sh.snapshot();
    assert_eq!(still_title.active_screen, ids::SCREEN_TITLE.id());
    assert!(
        still_title
            .nodes
            .contains_key(&ids::PANEL_PARTY_FOLLOW.id()),
        "manual Join Now / Sit Out banner stays available without auto-joining"
    );

    // A second distinct room launch also stays prompt-only.
    sh.act(UiAction::Party(PartyUiEvent::State(Box::new(party_state(
        Some("345678"),
    )))));
    sh.tick(5000);
    assert_eq!(sh.snapshot().active_screen, ids::SCREEN_TITLE.id());

    // Re-announcing the stub-joinable room "234567" still stays prompt-only until clicked.
    sh.act(UiAction::Party(PartyUiEvent::State(Box::new(party_state(
        Some("234567"),
    )))));
    sh.tick(5000);
    assert_eq!(sh.snapshot().active_screen, ids::SCREEN_TITLE.id());

    // Clicking Join Now manually opts back in and joins cleanly.
    sh.act(UiAction::Click(ids::BTN_PARTY_FOLLOW_NOW.id()));
    sh.tick(100);
    let joined = sh.snapshot();
    assert_eq!(joined.active_screen, ids::SCREEN_LOBBY_ROOM.id());
    assert_eq!(
        joined.nodes[&ids::BADGE_LOBBY_ROOM_CODE.id()]
            .value
            .as_deref(),
        Some("234567")
    );
}

#[test]
fn invalid_party_game_room_code_is_ignored() {
    let mut sh = HeadlessShell::stub();
    for bad in ["", "BAD!", "12345", "TOO_LONG_ROOM"] {
        sh.act(UiAction::Party(PartyUiEvent::Welcome {
            member_id: MemberId(2),
            state: Box::new(party_state(Some(bad))),
        }));
        assert!(
            !sh.snapshot()
                .nodes
                .contains_key(&ids::PANEL_PARTY_FOLLOW.id()),
            "malformed PartyState.game {bad:?} must be rejected"
        );
        sh.tick(3500);
        assert_eq!(sh.snapshot().active_screen, ids::SCREEN_TITLE.id());
    }
}
