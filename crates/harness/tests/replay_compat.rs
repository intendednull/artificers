//! Old files retain their advisory match data, even when spell semantics change.
use proto::replay_file::decode_replay_file;
use proto::replay_player::{KeyframeBudget, OpenedReplay, open_replay};

#[test]
fn sim18_file_preserves_its_summary_without_starting_a_new_sim() {
    let bytes = include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay");
    let file = decode_replay_file(bytes, &mut |_, _| {
        Err("this built-in arena needs no embedded blobs".to_owned())
    })
    .expect("the SIM 18 payload in the Artificers container should decode");
    assert_eq!(file.sim_version, 18);
    assert_eq!(file.replay.turn_hashes.len(), 13);
    let tables = harness::replay::shipped_tables().unwrap();
    let opened = open_replay::<sim::Sim>(file, tables.content_hash, KeyframeBudget::Phone, |_| {
        panic!("an older replay must never execute under current spell rules")
    })
    .unwrap();
    let OpenedReplay::Incompatible(view) = opened else {
        panic!("the player must use the read-only view");
    };
    assert!(view.modal_message().contains("earlier version"));
    assert!(view.modal_message().contains("Sim v18"));
    assert!(view.modal_message().contains("Match Summary"));
    assert_eq!(view.summary().map_title, "The Drowned Apothecary");
    assert_eq!(view.summary().total_ticks, 5768);
    assert_eq!(view.summary().cast_highlights.len(), 2);
    assert_eq!(view.summary().moments.len(), 5);
    assert_eq!(view.seats().len(), 2);
    assert_eq!(view.seats()[0].spellbook.name, "Ignis");
    assert_eq!(view.seats()[1].spellbook.name, "Volta");
}
