//! Two pages can play together if they send the same `sim_id`. The relay does not know that number: the
//! first page fixes it for the room. After an update that changed only the simulation, a page still open
//! from before could make a room, and a friend with the new page was told to reload, for nothing. The relay
//! refuses an old page only by its protocol number. So that number goes up with every `sim_id`.

/// What pages of one protocol number run. `sim_id` is made of the last two.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Pages {
    protocol: u16,
    /// The first release with it, or "" while it is still to come.
    release: &'static str,
    sim_version: u32,
    /// Of the compiled tables: materials, reactions, runes, the default spellbook, the maps' hanging
    /// pieces and the names of the sounds. Not the maps' cells, which come with the match.
    content: u64,
}

/// One row for each protocol number, the newest last. A row with a release never changes again.
const PAGES: &[Pages] = &[
    Pages {
        protocol: 10,
        release: "v0.45.0",
        sim_version: 45,
        content: 0xbcce_a14c_b842_98ca,
    },
    Pages {
        protocol: 11,
        release: "v0.46.0",
        sim_version: 46,
        content: 0x0370_7c28_b437_3f3a,
    },
    Pages {
        protocol: 12,
        release: "v0.47.0",
        sim_version: 47,
        content: 0xe5c8_22e7_ae4e_1d6e,
    },
];

/// What is wrong with these versions, and what to do.
fn problem(rows: &[Pages], protocol: u16, sim_version: u32, content: u64) -> Option<String> {
    let Some((last, earlier)) = rows.split_last() else {
        return Some("PAGES is empty.".into());
    };
    if !rows.is_sorted_by(|a, b| a.protocol < b.protocol) {
        return Some(
            "Two rows of PAGES share a protocol number, or stand in the wrong order.".into(),
        );
    }
    if let Some(row) = earlier.iter().find(|r| r.release.is_empty()) {
        return Some(format!(
            "Protocol {} has a newer row after it in PAGES. Write the release it came out with into its row, \
             or take the row out if it never came out.",
            row.protocol
        ));
    }
    if protocol < last.protocol {
        return Some(format!(
            "PROTO_VERSION went back from {} to {protocol}. Set it to {} again.",
            last.protocol, last.protocol
        ));
    }
    let row = |protocol| {
        format!("protocol {protocol}, release \"\", SIM {sim_version}, content {content:#018x}")
    };
    if protocol > last.protocol {
        return Some(format!(
            "PROTO_VERSION changed. Add a row to PAGES: {}.",
            row(protocol)
        ));
    }
    if (last.sim_version, last.content) == (sim_version, content) {
        return None;
    }
    Some(if last.release.is_empty() {
        format!(
            "The simulation or its content changed. Write into the last row of PAGES: {}.",
            row(protocol)
        )
    } else {
        format!(
            "The simulation or its content changed, but PROTO_VERSION is still {protocol}, as in {}. An old \
             page could make a room that nobody with the new one can join. Raise PROTO_VERSION and add a row \
             to PAGES: {}. The release's name comes in when it is out.",
            last.release,
            row(protocol + 1)
        )
    })
}

#[test]
fn a_new_simulation_has_a_new_protocol_number() {
    let set = content::load(&content::builtin::files()).expect("the content loads");
    let tables = content::compile(&set).expect("the content compiles");
    let found = problem(
        PAGES,
        proto::PROTO_VERSION,
        sim::SIM_VERSION,
        tables.content_hash,
    );
    assert!(found.is_none(), "{}", found.unwrap_or_default());
}

#[test]
fn a_forgotten_protocol_number_is_noticed() {
    let released = Pages {
        protocol: 7,
        release: "v1",
        sim_version: 3,
        content: 5,
    };
    let coming = Pages {
        protocol: 8,
        release: "",
        sim_version: 4,
        content: 6,
    };
    let says = |rows: &[Pages], protocol, sim_version, content| {
        problem(rows, protocol, sim_version, content).unwrap_or_default()
    };
    assert_eq!(says(&[released], 7, 3, 5), "");
    // A new simulation, or only other content, under the number of a release.
    for (sim_version, content) in [(4, 5), (3, 6)] {
        let text = says(&[released], 7, sim_version, content);
        assert!(text.contains("Raise PROTO_VERSION"), "{text}");
    }
    // With the number raised, the new row is all that is missing, and it can still change.
    assert!(says(&[released], 8, 4, 6).contains("Add a row"));
    assert_eq!(says(&[released, coming], 8, 4, 6), "");
    assert!(says(&[released, coming], 8, 4, 9).contains("Write into the last row"));
    // A second row for the same number would hide the mistake.
    let hidden = Pages {
        protocol: 7,
        ..coming
    };
    assert!(says(&[released, hidden], 7, 4, 6).contains("share a protocol number"));
    // A release nobody named, a number that went back, and no rows at all.
    let next = Pages {
        protocol: 9,
        ..coming
    };
    assert!(says(&[released, coming, next], 9, 4, 6).contains("Protocol 8 has a newer row"));
    assert!(says(&[released, coming], 7, 3, 5).contains("went back from 8 to 7"));
    assert!(!says(&[], 7, 3, 5).is_empty());
}
