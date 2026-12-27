//! Show values from the selected emitter, including triggered payloads.
use super::*;

fn measurement(
    t: &sim::Tables,
    rail: &[ModuleRef],
    owner: usize,
    key: &str,
) -> (usize, &'static str) {
    if key == "cooldown_up" {
        return (usize::from(sim::spell_cooldown_turns(t, rail)), "turns");
    }
    let targets = sim::rune_targets(t, rail);
    let ctx = context::Context {
        t,
        rail,
        targets: &targets,
        active: sim::rune_activity(t, rail),
    };
    let count = ctx.active_level(owner, key);
    let has = |id| ctx.active_level(owner, id) > 0;
    if key == "duration_up" {
        let tripwire = has("when_near")
            && matches!(rail::id(t, &rail[owner]), "liquid" | "brush")
            && !has("black_hole")
            && !has("repulsion")
            && !has("volcano");
        let base = if tripwire { 2 } else { 1 };
        return (
            usize::from(sim::lasting_turns(t, rail, owner, base)),
            "turns",
        );
    }
    if let Some(s) = sim::emitter_stats(t, rail, owner) {
        let emitter = rail::id(t, &rail[owner]);
        let scale = 100 + 20 * count;
        match key {
            "range_up" if emitter == "ball" && !has("when_near") && !has("dig") => {
                return (s.speed.max(0) as usize, "px/tick");
            }
            "range_up" => return (usize::from(s.range), "px"),
            "size_up" if matches!(emitter, "line" | "ball") && has("create_terrain") => {
                return (
                    usize::from(
                        sim::enhancement::stamp_side(
                            scale as u16 / sim::spell_share(t, rail, owner),
                        )
                        .max(1),
                    ),
                    "px",
                );
            }
            "size_up" if emitter == "ball" && has("dig") => {
                return (usize::from(s.width), "px");
            }
            "size_up" if emitter == "brush" => return (usize::from(s.width), "px radius"),
            "size_up" if matches!(emitter, "line" | "gas" | "liquid") => {
                return (usize::from(s.width), "px");
            }
            "power_up" if s.damage > 0 && !has("explosive") => {
                return (usize::from(s.damage), "hit dmg");
            }
            _ => {}
        }
    }
    (100 + 20 * count, "%")
}

/// A dormant level can start or stop charging while the player changes a
/// different rune. The button shows the net change. Explain its two parts.
pub(super) fn cooldown_note(key: &str, before: u16, after: u16) -> Option<String> {
    if key == "cooldown_up" || before == after {
        return None;
    }
    let pts = crate::fmt_pts(before.abs_diff(after));
    Some(if after > before {
        format!("Reactivating Cooldown costs {pts} of this total.")
    } else {
        format!("Cooldown refunds {pts} as levels go idle.")
    })
}

pub(super) fn stepper(v: &mut View, t: &sim::Tables, rail: &[ModuleRef], raw: usize, active: bool) {
    let Some(r) = rail.get(raw) else { return };
    let key = rail::id(t, r);
    let owner = sim::rune_targets(t, rail)[raw].map_or(raw, usize::from);
    let (current, cooldown_fee) = sim::spell_points_and_cooldown_fee(t, rail);
    let split_info = if split::is_level(key) {
        sim::split_info(t, rail, raw)
    } else {
        None
    };
    let fuse_delay = if key == "duration_up" {
        fuse::delay(t, rail, owner)
    } else {
        None
    };
    let (before, unit) = measurement(t, rail, owner, key);
    let near = if key == "range_up" {
        sim::near_radius(t, rail, owner)
    } else {
        None
    };
    for (id, add) in [
        (ids::BTN_CRAFT_TUNE_DOWN, false),
        (ids::BTN_CRAFT_TUNE_UP, true),
    ] {
        let mut trial = rail.to_vec();
        let enabled = !add || rail.len() < SPELL_MAX_MODULES;
        if add && enabled {
            let item = if split::is_level(key) {
                split::next_level(t, rail, raw)
            } else {
                *r
            };
            trial.insert(raw + 1, item)
        }
        if !add {
            trial.remove(raw);
        }
        let shifted = if add && owner > raw {
            owner + 1
        } else if !add && owner > raw {
            owner - 1
        } else {
            owner
        };
        let (after, _) = measurement(t, &trial, shifted, key);
        let (next, next_fee) = sim::spell_points_and_cooldown_fee(t, &trial);
        let capped = enabled && add && (active || key == "cooldown_up") && next == current;
        let mut extra = String::new();
        let change = if !enabled {
            "max · rail full".to_owned()
        } else if capped {
            "max".to_owned()
        } else if !active {
            "Idle".to_owned()
        } else if key == "cooldown_up" {
            let seconds = |rs| super::super::hud::live_seconds(sim::spell_cooldown_ticks(t, rs));
            let every = |rest: usize| super::super::comparison::every(rest as u8).to_lowercase();
            extra = format!(" Ready {} instead of {}.", every(after), every(before));
            format!("{} to {}", seconds(rail), seconds(&trial))
        } else if let Some((rays, _, terminal)) = split_info {
            let next_targets = sim::rune_targets(t, &trial);
            let following = trial
                .iter()
                .enumerate()
                .find_map(|(i, r)| {
                    if !split::is_level(rail::id(t, r)) || next_targets[i] != Some(shifted as u8) {
                        return None;
                    }
                    let (n, _, tail) = sim::split_info(t, &trial, i)?;
                    (tail == terminal).then_some(n)
                })
                .unwrap_or(1);
            let unit = if following == 1 { "ray" } else { "rays" };
            format!("{rays} to {following} {unit}")
        } else if let Some(first) = &fuse_delay
            && let Some(last) = fuse::delay(t, &trial, shifted)
        {
            if fuse::field(t, rail, owner) {
                extra = format!(" Field · {before} to {after} turns.")
            }
            format!("{first} to {last}")
        } else if let Some(radius) = near
            && let Some(changed) = sim::near_radius(t, &trial, shifted)
            && changed != radius
        {
            format!("{radius} to {changed} px radius")
        } else if key == "power_up"
            && let Some((direct, blast)) = sim::power_shares(t, rail, owner)
            && let Some((next_direct, next_blast)) = sim::power_shares(t, &trial, shifted)
        {
            // Of all rays together: one ray's part would hide what a level buys.
            let (direct, blast) = (direct.total, blast.total);
            let (next_direct, next_blast) = (next_direct.total, next_blast.total);
            if sim::spell_share(t, rail, owner) > 1 {
                extra.push_str(" All rays together.");
            }
            if blast > 0 {
                format!("{direct}/{blast} to {next_direct}/{next_blast}")
            } else {
                format!("{direct} to {next_direct} direct")
            }
        } else if before == after && next != current && key == "range_up" {
            // Ball speed can top out before its Pulse limit.
            let pulses = |rs: &[ModuleRef], at| {
                sim::enhancement::pulse_count(rail::level(
                    t,
                    rs,
                    &sim::rune_targets(t, rs),
                    at,
                    "range_up",
                ) as u16)
            };
            format!(
                "{} to {} pulses",
                pulses(rail, owner),
                pulses(&trial, shifted)
            )
        } else if unit == "px/tick" {
            let speed = |raw: usize| raw as f32 / sim::FX_ONE as f32;
            format!("{:.1} to {:.1} {unit}", speed(before), speed(after))
        } else if before == after && next != current && key == "size_up" {
            // Fractional jet lanes can buy more liquid at the same visible
            // width. A stamp and an explosion may also cap at different times.
            let volume = |rs, at| sim::emitter_stats(t, rs, at).map_or(0, |s| s.cells);
            let (a, b) = (volume(rail, owner), volume(&trial, shifted));
            if a != b {
                format!("{a} to {b} cells")
            } else {
                let scale = |rs: &[ModuleRef], at| {
                    100 + 20 * rail::level(t, rs, &sim::rune_targets(t, rs), at, "size_up")
                };
                format!("{} to {} %", scale(rail, owner), scale(&trial, shifted))
            }
        } else {
            format!("{before} to {after} {unit}")
        };
        if let Some(note) = cooldown_note(key, cooldown_fee, next_fee) {
            extra.push(' ');
            extra.push_str(&note);
        }
        let label = match next.cmp(&current) {
            std::cmp::Ordering::Greater => format!("+ Spend {}", crate::fmt_pts(next - current)),
            std::cmp::Ordering::Less => format!("- Refund {}", crate::fmt_pts(current - next)),
            std::cmp::Ordering::Equal => {
                if add {
                    "+ 0 pts".into()
                } else {
                    "- 0 pts".into()
                }
            }
        };
        let name = if key == "power_up" && change.contains('/') {
            "Power · direct / center blast".to_string()
        } else {
            rail::label(key)
        };
        v.put(
            id,
            UiNode::new(Role::Button, label)
                .on(enabled && !capped)
                .val(&change)
                .tip(format!(
                    "{} · {change}.{extra} Spell cost {}. {}",
                    name,
                    crate::fmt_pts(next),
                    wait_label(t, &trial)
                )),
        );
    }
}

/// Number the initial cast and each subsequent release. A terminal split
/// stays on its carrier since it does not introduce another emission.
pub(super) fn stages(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
) -> [u8; SPELL_MAX_MODULES] {
    let mut stage = 1u8;
    let mut numbers = [0; SPELL_MAX_MODULES];
    for (i, r) in rail.iter().enumerate().take(SPELL_MAX_MODULES) {
        if targets[i].is_some()
            && t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
            && targets[i + 1..]
                .iter()
                .flatten()
                .any(|&owner| usize::from(owner) > i)
        {
            stage = stage.saturating_add(1);
        }
        numbers[i] = stage;
    }
    numbers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UiAction;
    fn tap(m: &mut UiModel, key: &str) {
        m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(key).unwrap()));
    }

    #[test]
    fn carry_names_its_motion_after_a_stage_change_and_activates_force() {
        for (emitter, mode) in [
            ("ball", "Ride"),
            ("line", "Grapple"),
            ("brush", "Dash"),
            ("gas", "Lift"),
            ("liquid", "Recoil"),
        ] {
            let mut m = super::super::tests::workshop();
            tap(&mut m, emitter);
            tap(&mut m, "carry");
            let id = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
            let card = ids::CARD_CRAFT_RUNE.named("carry").unwrap();
            let expected = format!("Carry · {mode}");
            let v = m.view();
            assert_eq!(v.nodes[&id(1)].label, expected);
            assert_eq!(v.nodes[&id(1)].tooltip.as_ref().unwrap().title, expected);
            assert_eq!(v.nodes[&card].value.as_deref(), Some("0"));
            tap(&mut m, "force_up");
            assert_ne!(m.view().nodes[&id(2)].value.as_deref(), Some("Idle"));
        }
        let mut m = super::super::tests::workshop();
        for key in ["ball", "carry", "on_impact", "gas"] {
            tap(&mut m, key);
        }
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        m.update(UiAction::Drag {
            from: slot(1),
            to: slot(3),
        });
        assert_eq!(m.view().nodes[&slot(3)].label, "Carry · Lift");
    }

    #[test]
    fn idle_runes_show_zero_and_trigger_stages_remain_distinct() {
        let mut m = super::super::tests::workshop();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        tap(&mut m, "line");
        let cost = ids::METER_CRAFT_SPELL_BUDGET.id();
        let base = m.view().nodes[&cost].value.clone();
        tap(&mut m, "bounce");
        let view = m.view();
        let bounce = &view.nodes[&slot(1)];
        assert_eq!(view.nodes[&cost].value, base);
        assert_eq!(bounce.value.as_deref(), Some("Idle"));
        assert!(bounce.tooltip.as_ref().unwrap().summary.contains("0 pts"));
        assert!(bounce.tooltip.as_ref().unwrap().summary.contains("Ball"));
        m.update(UiAction::Click(slot(1)));
        tap(&mut m, "pulse");
        assert_eq!(m.view().nodes[&cost].value, base);
        tap(&mut m, "gas");
        let view = m.view();
        assert_eq!(view.nodes[&cost].value.as_deref(), Some("17 pts"));
        let stage = |i, k: &str| {
            view.nodes[&slot(i)]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .iter()
                .any(|c| c == k)
        };
        assert!(stage(0, "Stage 1"));
        assert!(stage(1, "Stage 2"));
        assert!(stage(2, "Stage 2"));
    }

    #[test]
    fn cooldown_pricing_and_steppers_follow_the_active_chain_and_expose_free_levels() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "on_impact", "liquid"] {
            tap(&mut m, key);
        }
        let price = ids::METER_CRAFT_SPELL_BUDGET.id();
        let wait = ids::READOUT_CRAFT_SPELL_STATS.id();
        let assert_state = |m: &UiModel, pts: &str, text: &str| {
            let v = m.view();
            assert_eq!(v.nodes[&price].value.as_deref(), Some(pts));
            assert_eq!(v.nodes[&wait].value.as_deref(), Some(text));
        };
        assert_state(&m, "12 pts", "Every 5th turn · 20s live");
        tap(&mut m, "cooldown_up");
        assert_state(&m, "16 pts", "Every 4th turn · 15s live");
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        assert_eq!(m.view().nodes[&up].value.as_deref(), Some("15s to 10s"));
        assert_eq!(m.view().nodes[&down].value.as_deref(), Some("15s to 20s"));
        for _ in 0..3 {
            m.update(UiAction::Click(up.clone()));
        }
        assert_state(&m, "28 pts", "Every turn · 1.2s live");
        assert!(!m.view().nodes[&up].enabled);
        tap(&mut m, "cooldown_up");
        assert_state(&m, "28 pts", "Every turn · 1.2s live");
        let v = m.view();
        let idle = &v.nodes[&ids::SLOT_CRAFT_RUNE.at(4).unwrap()];
        assert_eq!(idle.value.as_deref(), Some("Idle"));
        let tip = idle.tooltip.as_ref().unwrap();
        assert!(tip.chips.iter().any(|c| c == "0 pts"));
        assert!(tip.summary.contains("1.2s"));
    }

    /// "Every 7th turn" told a new player nothing: they didn't know how many turns a match has.
    #[test]
    fn a_long_wait_says_what_it_means_in_a_match_and_what_shortens_it() {
        let mut m = super::super::tests::workshop();
        let id = ids::READOUT_CRAFT_WAIT_NOTE.id();
        let price = ids::METER_CRAFT_SPELL_BUDGET.id();
        let pts = |m: &UiModel| -> u16 {
            let v = m.view().nodes[&price].value.clone().unwrap();
            v.split(' ').next().unwrap().parse().unwrap()
        };
        let rest = |m: &UiModel| {
            let (spell, _) = m.forge_preview().0.slot(0).unwrap();
            sim::spell_cooldown_turns(&m.cat.tables, &spell.0)
        };
        for key in [
            "ball",
            "on_impact",
            "ball",
            "on_impact",
            "liquid",
            "power_up",
        ] {
            tap(&mut m, key);
        }
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..12 {
            let (now, before) = (rest(&m), pts(&m));
            let note = m.view().nodes.get(&id).map(|n| n.label.clone());
            let often = match now + 1 {
                1..=3 => None,
                4..=5 => Some("Once or twice a match"),
                _ => Some("About once a match"),
            };
            seen.insert(often);
            assert_eq!(note.is_some(), often.is_some(), "rests {now}: {note:?}");
            tap(&mut m, "cooldown_up");
            if let (Some(note), Some(often)) = (note, often) {
                assert!(rest(&m) < now);
                let costs = crate::fmt_pts(pts(&m) - before);
                assert_eq!(
                    note,
                    format!("{often} · Cooldown −1 shortens it for {costs}")
                );
            }
        }
        assert_eq!(seen.len(), 3, "every kind of wait: {seen:?}");
    }

    #[test]
    fn range_explains_when_its_price_includes_an_idle_cooldown_level() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "range_up", "range_up", "cooldown_up"] {
            tap(&mut m, key);
        }
        let range = ids::CARD_CRAFT_RUNE.named("range_up").unwrap();
        let cost = ids::METER_CRAFT_SPELL_BUDGET.id();
        let v = m.view();
        assert_eq!(v.nodes[&cost].value.as_deref(), Some("4 pts"));
        assert_eq!(v.nodes[&range].value.as_deref(), Some("5"));
        let charge = "Reactivating Cooldown costs 4 pts";
        assert!(
            v.nodes[&range]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains(charge)
        );
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(1).unwrap()));
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        assert!(
            m.view().nodes[&up]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains(charge)
        );
        m.update(UiAction::Click(up));
        let v = m.view();
        assert_eq!(v.nodes[&cost].value.as_deref(), Some("9 pts"));
        assert!(
            v.nodes[&down]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("refunds 4 pts")
        );
        m.update(UiAction::Click(down));
        assert_eq!(m.view().nodes[&cost].value.as_deref(), Some("4 pts"));
    }

    #[test]
    fn fuse_seconds_and_field_turns_follow_the_same_duration_purchase() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "black_hole", "duration_up", "short_fuse", "gas"] {
            tap(&mut m, key)
        }
        let slot = |n| ids::SLOT_CRAFT_RUNE.at(n).unwrap();
        let stats = ids::READOUT_CRAFT_SPELL_STATS.id();
        m.update(UiAction::Click(slot(2)));
        let view = m.view();
        let up = &view.nodes[&ids::BTN_CRAFT_TUNE_UP.id()];
        assert_eq!(up.value.as_deref(), Some("5.5s to 10.5s"));
        assert!(
            up.tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("2 to 3 turns")
        );
        assert!(view.nodes[&stats].label.contains("5.5s"));
        assert!(view.nodes[&stats].label.contains("2 turns"));
        m.update(UiAction::Click(slot(3)));
        let menu = m.rune_menu().unwrap();
        assert_eq!(menu.options[0].label, "Short");
        assert_eq!(menu.options[1].label, "Long");
        assert_eq!(menu.options[1].effect, "6.5s from cast");
        m.update(UiAction::Select {
            id: ids::SELECT_CRAFT_MAT_PARAM.id(),
            option: "timed_fuse".to_owned(),
        });
        assert!(m.view().nodes[&stats].label.contains("6.5s"));
        assert_eq!(m.view().nodes[&slot(3)].value.as_deref(), Some("6.5s"));
    }

    #[test]
    fn duration_tap_on_a_pending_fuse_stays_on_carrier_beyond_nine_levels() {
        for (choice, delay) in [("short_fuse", "65.5s"), ("timed_fuse", "66.5s")] {
            let mut m = super::super::tests::workshop();
            tap(&mut m, "ball");
            tap(&mut m, "short_fuse");
            m.update(UiAction::Select {
                id: ids::SELECT_CRAFT_MAT_PARAM.id(),
                option: choice.into(),
            });
            tap(&mut m, "duration_up");
            tap(&mut m, "short_fuse");
            let menu = m.rune_menu().unwrap();
            assert_eq!(menu.options[0].effect, "5.5s from cast");
            assert_eq!(menu.options[1].effect, "6.5s from cast");
            tap(&mut m, "line");
            m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(1).unwrap()));
            let up = ids::BTN_CRAFT_TUNE_UP.id();
            for _ in 1..13 {
                m.update(UiAction::Click(up.clone()));
            }
            assert_eq!(
                fuse::delay(&m.cat.tables, &m.forge_preview().0.spells[0].0, 0).as_deref(),
                Some(delay)
            );
            assert!(m.view().nodes[&up].enabled);
        }
    }

    #[test]
    fn unsupported_trigger_and_payload_are_free_until_the_field_is_added() {
        for trigger in ["when_near", "on_expire"] {
            let mut m = super::super::tests::workshop();
            for key in ["line", trigger, "ball", "explosive"] {
                tap(&mut m, key)
            }
            let slot = |n| ids::SLOT_CRAFT_RUNE.at(n).unwrap();
            let view = m.view();
            assert_eq!(
                view.nodes[&ids::METER_CRAFT_SPELL_BUDGET.id()]
                    .value
                    .as_deref(),
                Some("3 pts")
            );
            for n in 1..=3 {
                let node = &view.nodes[&slot(n)];
                assert_eq!(node.value.as_deref(), Some("Idle"));
                assert!(node.tooltip.as_ref().unwrap().summary.contains("0 pts"));
            }
            m.update(UiAction::Drag {
                from: ids::CARD_CRAFT_RUNE.named("black_hole").unwrap(),
                to: slot(1),
            });
            let rail = &m.forge_preview().0.spells[0].0;
            assert!(
                sim::rune_activity(&m.cat.tables, rail)[..rail.len()]
                    .iter()
                    .all(|n| *n)
            );
        }
    }

    #[test]
    fn sticky_overrides_bounce_and_dig_and_costs_only_for_the_held_ball() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "bounce", "dig", "sticky"] {
            tap(&mut m, key)
        }
        let snap = m.view();
        for n in [1, 2] {
            let node = &snap.nodes[&ids::SLOT_CRAFT_RUNE.at(n).unwrap()];
            assert_eq!(node.value.as_deref(), Some("Idle"));
            assert!(node.tooltip.as_ref().unwrap().summary.contains("Sticky"));
        }
        assert_eq!(
            snap.nodes[&ids::METER_CRAFT_SPELL_BUDGET.id()]
                .value
                .as_deref(),
            Some("4 pts")
        );
    }

    #[test]
    fn a_lava_spell_explains_its_longer_wait_and_frees_cooldown_levels() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "volcano", "cooldown_up"] {
            tap(&mut m, key);
        }
        let snapshot = m.view();
        let stats = &snapshot.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].value;
        assert_eq!(stats.as_deref(), Some("Every 7th turn · 30s live"));
        let summary = |i| {
            let node = &snapshot.nodes[&ids::SLOT_CRAFT_RUNE.at(i).unwrap()];
            node.tooltip.as_ref().unwrap().summary.clone()
        };
        assert!(summary(1).contains("at least 30s"), "{}", summary(1));
        assert!(summary(2).contains("free"), "{}", summary(2));
    }

    /// QA B5: with no Element, Trail on a Line lays Fire and must say so.
    #[test]
    fn trail_on_a_line_says_it_lays_fire() {
        let mut m = super::super::tests::workshop();
        for key in ["line", "trail"] {
            tap(&mut m, key);
        }
        let snapshot = m.view();
        let tip = snapshot.nodes[&ids::SLOT_CRAFT_RUNE.at(1).unwrap()]
            .tooltip
            .as_ref()
            .unwrap();
        assert!(tip.summary.contains("Lay fire"), "{}", tip.summary);
    }

    #[test]
    fn sticky_removes_bore_readouts_and_range_governs_launch_speed() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "dig", "sticky", "range_up"] {
            tap(&mut m, key);
        }
        let snapshot = m.view();
        let tip = &snapshot.nodes[&ids::SLOT_CRAFT_RUNE.at(3).unwrap()]
            .tooltip
            .as_ref()
            .unwrap()
            .summary;
        assert!(
            tip.contains("launch speed") && tip.contains("px/tick"),
            "{tip}"
        );
        assert!(!tip.contains("Bore"));
        let change = &snapshot.nodes[&ids::BTN_CRAFT_TUNE_UP.id()].value;
        assert!(change.as_deref().unwrap().contains("px/tick"));
    }

    #[test]
    fn tripwires_preview_detection_radius_and_lifetime_beyond_ten_turns() {
        for carrier in ["brush", "liquid"] {
            let mut m = super::super::tests::workshop();
            for key in [carrier, "duration_up", "range_up", "when_near", "gas"] {
                tap(&mut m, key);
            }
            let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
            let up = ids::BTN_CRAFT_TUNE_UP.id();
            let down = ids::BTN_CRAFT_TUNE_DOWN.id();
            m.update(UiAction::Click(slot(2)));
            let snap = m.view();
            assert_eq!(snap.nodes[&slot(3)].value.as_deref(), Some("26 px"));
            assert_eq!(
                snap.nodes[&down].value.as_deref(),
                Some("26 to 22 px radius")
            );
            m.update(UiAction::Click(slot(1)));
            assert_eq!(m.view().nodes[&down].value.as_deref(), Some("3 to 2 turns"));
            for _ in 1..8 {
                m.update(UiAction::Click(up.clone()));
            }
            let snap = m.view();
            assert_eq!(snap.nodes[&down].value.as_deref(), Some("10 to 9 turns"));
            assert!(snap.nodes[&up].enabled);
            assert_eq!(snap.nodes[&up].value.as_deref(), Some("10 to 11 turns"));
        }
    }

    #[test]
    fn power_preview_uses_the_direct_and_center_blast_values_for_its_own_stage() {
        let mut m = super::super::tests::workshop();
        for key in ["line", "on_impact", "ball", "explosive", "power_up"] {
            tap(&mut m, key)
        }
        let t = &m.cat.tables;
        let mut rail = m.forge_preview().0.spells[0].0.clone();
        let (hit, blast) = sim::power_values(t, &rail, 2).unwrap();
        assert!(blast > 0);
        let summary = &m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].label;
        assert!(
            summary.contains(&format!("Power +20%, {hit} direct · {blast} center blast")),
            "{summary}"
        );
        rail.push(rail[4]);
        let (next, explosion) = sim::power_values(t, &rail, 2).unwrap();
        let step = &m.view().nodes[&ids::BTN_CRAFT_TUNE_UP.id()];
        assert_eq!(
            step.value,
            Some(format!("{hit}/{blast} to {next}/{explosion}"))
        );
        assert!(
            step.tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("direct / center blast")
        );
    }

    /// The Workshop shows what one ray really does, and says that the rays share the spell.
    #[test]
    fn a_split_shows_the_total_and_what_each_ray_has() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "explosive", "split", "power_up"] {
            tap(&mut m, key)
        }
        let view = m.view();
        let summary = &view.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].label;
        // 16 and 21 without the Split.
        assert!(
            summary.contains("16 (8 each) direct · 21 (10 to 11 each) center blast"),
            "{summary}"
        );
        let step = &view.nodes[&ids::BTN_CRAFT_TUNE_UP.id()];
        assert_eq!(step.value.as_deref(), Some("16/21 to 19/25"));
        let tip = &step.tooltip.as_ref().unwrap().summary;
        assert!(tip.contains("All rays together."), "{tip}");
        // A Line of three rays reaches a third as far, with a third of the width.
        let t = &m.cat.tables;
        let rail = |s: &str| content::starter::recipe(t, 0, s).unwrap().0;
        for (spec, key, one, three) in [
            ("line", "range_up", 105, 35),
            ("line", "size_up", 8, 2),
            (
                "gas duration_up duration_up duration_up duration_up duration_up",
                "duration_up",
                6,
                2,
            ),
            ("line create_terrain:Stone", "size_up", 32, 10),
        ] {
            for (split, want) in [("", one), (" split split", three)] {
                let rail = rail(&format!("{spec}{split}"));
                assert_eq!(measurement(t, &rail, 0, key).0, want, "{spec}{split} {key}");
            }
        }
    }

    #[test]
    fn a_triggered_emitter_previews_its_own_stats_and_stops_at_the_limit() {
        let mut m = super::super::tests::workshop();
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        for key in ["ball", "on_impact", "line", "range_up"] {
            tap(&mut m, key);
        }
        let view = m.view();
        assert_eq!(view.nodes[&up].value.as_deref(), Some("126 to 147 px"));
        assert_eq!(view.nodes[&down].value.as_deref(), Some("126 to 105 px"));

        let mut m = super::super::tests::workshop();
        tap(&mut m, "ball");
        tap(&mut m, "range_up");
        assert_eq!(
            m.view().nodes[&down].value.as_deref(),
            Some("10.2 to 8.5 px/tick")
        );
        for _ in 0..2 {
            m.update(UiAction::Click(up.clone()));
        }
        let view = m.view();
        assert!(view.nodes[&up].enabled);
        assert_eq!(
            view.nodes[&up].value.as_deref(),
            Some("13.6 to 15.3 px/tick")
        );
        assert_eq!(
            view.nodes[&down].value.as_deref(),
            Some("13.6 to 11.9 px/tick")
        );
        assert!(view.nodes[&down].enabled);
        assert!(view.nodes[&down].label.contains("Refund 1 pt"));
    }

    #[test]
    fn range_shows_max_only_at_world_span_and_a_free_excess_level_can_be_removed() {
        let mut m = super::super::tests::workshop();
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        let meter = ids::METER_CRAFT_SPELL_BUDGET.id();
        tap(&mut m, "line");
        tap(&mut m, "range_up");
        let levels = (usize::from(sim::enhancement::WORLD_SPAN) - 105).div_ceil(21);
        for _ in 1..levels {
            assert!(m.view().nodes[&up].enabled);
            m.update(UiAction::Click(up.clone()));
        }
        let capped = m.view();
        assert_eq!(capped.nodes[&up].value.as_deref(), Some("max"));
        assert!(!capped.nodes[&up].enabled);
        let first_size = m.forge_preview().0.spells[0].0.len();
        tap(&mut m, "range_up");
        let with_idle = m.view();
        assert_eq!(with_idle.nodes[&meter].value, capped.nodes[&meter].value);
        assert_eq!(m.forge_preview().0.spells[0].0.len(), first_size + 1);
        assert!(with_idle.nodes[&down].label.contains("0 pts"));
        m.update(UiAction::Click(down.clone()));
        assert_eq!(m.forge_preview().0.spells[0].0.len(), first_size);
        assert!(m.view().nodes[&down].label.contains("Refund 1 pt"));
    }

    #[test]
    fn stepper_previews_actual_reach_and_idle_levels_stay_free() {
        let mut m = super::super::tests::workshop();
        let down = ids::BTN_CRAFT_TUNE_DOWN.id();
        let up = ids::BTN_CRAFT_TUNE_UP.id();
        tap(&mut m, "line");
        tap(&mut m, "range_up");
        let view = m.view();
        assert_eq!(view.nodes[&down].value.as_deref(), Some("126 to 105 px"));
        assert_eq!(view.nodes[&up].value.as_deref(), Some("126 to 147 px"));
        assert!(view.nodes[&down].label.contains("Refund 1 pt"));
        assert!(view.nodes[&up].label.contains("Spend 1 pt"));
        tap(&mut m, "duration_up");
        let view = m.view();
        assert_eq!(view.nodes[&up].value.as_deref(), Some("Idle"));
        assert!(view.nodes[&up].label.contains("0 pts"));
        tap(&mut m, "volcano");
        let slot = ids::SLOT_CRAFT_RUNE.at(2).unwrap();
        assert_eq!(m.view().nodes[&slot].value.as_deref(), Some("+100%"));
    }
}
