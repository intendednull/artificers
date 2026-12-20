//! Show values from the selected emitter, including triggered payloads.
use super::*;

fn measurement(
    t: &sim::Tables,
    rail: &[ModuleRef],
    owner: usize,
    key: &str,
) -> (usize, &'static str) {
    if key == "cooldown_up" {
        return (
            usize::from(sim::spell_cooldown(sim::spell_weight(t, rail))),
            "turns",
        );
    }
    let targets = sim::rune_targets(t, rail);
    let count = rail
        .iter()
        .zip(targets)
        .zip(sim::rune_activity(t, rail))
        .filter(|((r, target), active)| {
            *active && *target == Some(owner as u8) && rail::id(t, r) == key
        })
        .count();
    let has = |id| rail::level(t, rail, &targets, owner, id) > 0;
    if key == "duration_up" {
        return ((1 + count).min(10), "turns");
    }
    if let Some(s) = sim::emitter_stats(t, rail, owner) {
        let emitter = rail::id(t, &rail[owner]);
        let scale = 100 + 20 * count;
        match key {
            "range_up" if emitter == "ball" && !has("proximity") && !has("dig") => {
                return (s.speed.max(0) as usize, "px/tick");
            }
            "range_up" => return (usize::from(s.range), "px"),
            "size_up" if matches!(emitter, "line" | "ball") && has("create_terrain") => {
                return ((32 * scale / 100).min(128), "px");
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

pub(super) fn stepper(v: &mut View, t: &sim::Tables, rail: &[ModuleRef], raw: usize, active: bool) {
    let Some(r) = rail.get(raw) else { return };
    let key = rail::id(t, r);
    let owner = sim::rune_targets(t, rail)[raw].map_or(raw, usize::from);
    let current = sim::spell_points(t, rail);
    let (before, unit) = measurement(t, rail, owner, key);
    for (id, add) in [
        (ids::BTN_CRAFT_TUNE_DOWN, false),
        (ids::BTN_CRAFT_TUNE_UP, true),
    ] {
        let mut trial = rail.to_vec();
        let enabled = !add || rail.len() < SPELL_MAX_MODULES;
        if add && enabled {
            trial.insert(raw + 1, *r)
        }
        if !add {
            trial.remove(raw);
        }
        let shifted = if !add && owner > raw {
            owner - 1
        } else {
            owner
        };
        let (after, _) = measurement(t, &trial, shifted, key);
        let next = sim::spell_points(t, &trial);
        let capped = enabled && active && add && next == current;
        let change = if !enabled {
            "Rail full".to_owned()
        } else if capped {
            "At limit".to_owned()
        } else if !active {
            "Idle".to_owned()
        } else if key == "power_up"
            && let Some((direct, blast)) = sim::power_values(t, rail, owner)
            && let Some((next_direct, next_blast)) = sim::power_values(t, &trial, shifted)
        {
            if blast > 0 {
                format!("{direct}/{blast} to {next_direct}/{next_blast}")
            } else {
                format!("{direct} to {next_direct} direct")
            }
        } else if before == after && next != current && key == "range_up" {
            // Ball speed can top out before its Pulse limit.
            let pulses = |rs: &[ModuleRef], at| {
                (3 + rail::level(t, rs, &sim::rune_targets(t, rs), at, "range_up")).min(8)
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
                    "{} · {change}. Spell cost {}. {}",
                    name,
                    crate::fmt_pts(next),
                    wait_label(sim::spell_weight(t, &trial))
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
        assert!(!view.nodes[&up].enabled);
        assert_eq!(view.nodes[&up].value.as_deref(), Some("At limit"));
        assert_eq!(
            view.nodes[&down].value.as_deref(),
            Some("12.0 to 11.9 px/tick")
        );
        assert!(view.nodes[&down].enabled);
        assert!(view.nodes[&down].label.contains("Refund 1 pt"));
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
