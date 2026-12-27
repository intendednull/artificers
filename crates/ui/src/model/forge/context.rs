//! Describe a rune against the emission it actually modifies. Palette taps
//! append to the current cast. Dragged runes use their new compiler target.
use super::*;

pub(super) struct Context<'a> {
    pub t: &'a sim::Tables,
    pub rail: &'a [ModuleRef],
    pub targets: &'a [Option<u8>],
    pub active: [bool; SPELL_MAX_MODULES],
}

fn one_per_emitter(key: &str) -> bool {
    matches!(
        key,
        "dig"
            | "shatter"
            | "explosive"
            | "sticky"
            | "carry"
            | "warp"
            | "trail"
            | "cryo"
            | "lightning"
            | "volcano"
            | "homing_drift"
            | "boomerang"
    )
}

impl Context<'_> {
    fn has(&self, owner: usize, key: &str) -> bool {
        self.rail
            .iter()
            .zip(self.targets)
            .any(|(r, target)| *target == Some(owner as u8) && rail::id(self.t, r) == key)
    }

    fn field(&self, owner: usize) -> bool {
        ["black_hole", "repulsion", "volcano"]
            .iter()
            .any(|key| self.has(owner, key))
    }

    fn duration_label(&self, owner: usize, live: bool) -> Option<String> {
        let emitter = rail::id(self.t, self.rail.get(owner)?);
        let field = self.field(owner);
        let (name, base) = if field {
            ("Field", 1)
        } else if emitter == "gas" {
            ("Cloud", 1)
        } else if matches!(emitter, "liquid" | "brush") && self.has(owner, "when_near") {
            ("Sensor", 2)
        } else {
            return None;
        };
        let turns = usize::from(sim::lasting_turns(self.t, self.rail, owner, base));
        if live {
            // A cloud sustains its source for the extra levels, then
            // disperses naturally. Fields and sensors have a fixed lifetime.
            let unit = usize::from(sim::LIVE_FIELD_TICKS_PER_TURN) / sim::TICKS_PER_SECOND as usize;
            if !field && emitter == "gas" {
                return (turns > 1).then(|| format!("Cloud +{}s", (turns - 1) * unit));
            }
            return Some(format!("{name} · {}s", turns * unit));
        }
        Some(format!(
            "{name} · {turns} turn{}",
            if turns == 1 { "" } else { "s" }
        ))
    }

    pub(super) fn material(&self, owner: usize, key: &str) -> Option<&str> {
        self.rail.iter().zip(self.targets).rev().find_map(|(r, t)| {
            if *t != Some(owner as u8) || rail::id(self.t, r) != key {
                return None;
            }
            r.material
                .and_then(|id| self.t.mat(id))
                .map(|m| m.name.as_str())
        })
    }

    pub(super) fn base_material(&self, owner: usize) -> Option<&str> {
        let emitter = rail::id(self.t, self.rail.get(owner)?);
        let element = self.material(owner, "element");
        let base = self.rail[owner]
            .material
            .and_then(|id| self.t.mat(id))
            .map(|m| m.name.as_str());
        if emitter == "liquid"
            && let Some(name) = element
            && crate::keywords::liquid_replacement(name)
        {
            return Some(name);
        }
        if emitter == "brush" {
            if ["transmute", "shatter", "dig"]
                .iter()
                .any(|k| self.has(owner, k))
            {
                return None;
            }
            if let Some(mat) = self.material(owner, "create_terrain")
                && Some(mat) != base
            {
                return Some(mat);
            }
            if !self.has(owner, "trail") && element.is_some() {
                return element;
            }
        }
        base
    }

    /// Resolve the material actually placed, including an unbound fire trail,
    /// replaced pools and the lower edge of a brush stroke.
    pub(super) fn contact(&self, i: usize) -> Option<(sim::MatId, bool)> {
        if !self.active.get(i).copied()? {
            return None;
        }
        let owner = usize::from(self.targets[i]?);
        let emitter = rail::id(self.t, &self.rail[owner]);
        let rune = &self.rail[i];
        let key = rail::id(self.t, rune);
        let named = |name: &str| {
            self.t
                .materials
                .iter()
                .position(|m| m.name == name)
                .map(|i| sim::MatId(i as u8))
        };
        let mat = match key {
            "volcano" => named("Lava")?,
            "trail" => self
                .material(owner, "element")
                .filter(|m| emitter != "liquid" || !crate::keywords::liquid_replacement(m))
                .and_then(named)
                .unwrap_or(self.t.flags.burning_as),
            "brush" | "liquid" => named(self.base_material(owner)?)?,
            "element" | "create_terrain" | "transmute" => rune.material?,
            _ => return None,
        };
        Some((mat, key == "element" && emitter == "gas"))
    }

    /// The coating on a target staying in all active stages together. Liquid
    /// Water washes off oil, but steam does not. The sim's heavy_stain_queue
    /// wets with every heavy cloud except a corrosive one.
    pub(super) fn coating(&self) -> Option<sim::tables::StatusKind> {
        use sim::tables::{StatusKind as S, VaporChannel as V};
        let (mut oil, mut fire) = (false, false);
        for (mat, gas) in (0..self.rail.len()).filter_map(|i| self.contact(i)) {
            if gas {
                if let Some(form) = self.t.reactions.field.form(mat) {
                    if form.channel == V::Heavy && !form.corrosive {
                        return Some(S::Wet);
                    }
                    fire |= form.channel == V::Flame;
                }
            } else if let Some(stain) = self.t.mat(mat).and_then(|m| m.stain).filter(|s| s.rate > 0)
            {
                match stain.kind {
                    S::Wet => return Some(S::Wet),
                    S::Oiled => oil = true,
                    S::Burning => fire = true,
                    _ => {}
                }
            }
        }
        // Fire consumes oil on ignition. Its burst isn't a sustained rate.
        (oil && !fire).then_some(S::Oiled)
    }

    pub(super) fn hazard(
        &self,
        i: usize,
        coat: Option<sim::tables::StatusKind>,
    ) -> Option<super::super::comparison::Hazard> {
        let (mat, gas) = self.contact(i)?;
        super::super::comparison::hazard(self.t, mat, gas, coat)
    }

    pub(super) fn gas_caption(&self, owner: usize) -> Option<&'static str> {
        if rail::id(self.t, self.rail.get(owner)?) != "gas" {
            return None;
        }
        if let Some(name) = self.material(owner, "element") {
            return Some(crate::keywords::gas_effect(name));
        }
        if ["miasma", "aether", "brine", "steam"]
            .iter()
            .any(|k| self.has(owner, k))
        {
            return None;
        }
        Some(crate::keywords::gas_effect(""))
    }

    /// A pending trigger leaves the next emitter open. Only a terminal
    /// bounce fork can modify the previous Ball from across that boundary.
    /// `end` is where the rune would go ([`choices::landing`]).
    pub fn tap_target(&self, m: &sim::tables::ModuleProps, end: usize) -> Option<usize> {
        if matches!(m.kind, ModuleKind::Delivery(_)) {
            return None;
        }
        if let Some(i) = choices::before_split(self.t, &self.rail[..end], m) {
            return self.targets[i].map(usize::from);
        }
        let mut bounce = false;
        for (i, r) in self.rail[..end].iter().enumerate().rev() {
            let previous = self.t.modules.get(usize::from(r.module))?;
            match previous.kind {
                ModuleKind::Delivery(_) => return Some(i),
                ModuleKind::Trigger(_)
                    if previous.id == "on_bounce" && !bounce && is_fork(m) && i + 1 == end =>
                {
                    bounce = true
                }
                ModuleKind::Trigger(_) => {
                    // Behind a trigger it changes the emitter that follows, if there is one already.
                    return (end..self.rail.len()).find(|&i| {
                        let m = self.t.modules.get(usize::from(self.rail[i].module));
                        m.is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
                    });
                }
                ModuleKind::Modifier => {}
            }
        }
        None
    }

    pub fn conflict(&self, owner: usize, key: &str, index: Option<usize>) -> Option<&'static str> {
        let emitter = rail::id(self.t, self.rail.get(owner)?);
        if matches!(emitter, "line" | "gas" | "brush" | "liquid")
            && matches!(
                key,
                "bounce"
                    | "sticky"
                    | "boomerang"
                    | "homing_drift"
                    | "float_rune"
                    | "straight"
                    | "lob"
                    | "weightless"
            )
        {
            return Some("Needs a Ball. Put this rune after Ball to use it.");
        }
        let has = |key| self.has(owner, key);
        let element = self.material(owner, "element");
        let well = has("black_hole") || has("repulsion") || has("vortex_core");
        let field = well || has("volcano");
        if key == "when_near" && emitter == "line" && !field {
            return Some(
                "When Near needs a resting Ball, cloud, pool, stroke or field. Add Gravity Well or Volcano to this Line.",
            );
        }
        if key == "on_expire" && emitter != "gas" && !field {
            return Some(
                "On Expire needs Gas, Gravity Well or Volcano. The following emissions wait for that effect.",
            );
        }
        if key == "sticky"
            && (has("on_impact")
                || has("airburst")
                || has("pulse")
                || has("on_bounce")
                    && self.rail.iter().enumerate().any(|(j, r)| {
                        j > owner
                            && self
                                .t
                                .modules
                                .get(usize::from(r.module))
                                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
                    }))
        {
            return Some(
                "This trigger releases the Ball before it can stick. Try Fuse or When Near.",
            );
        }
        if matches!(key, "bounce" | "dig")
            && emitter == "ball"
            && self.active_level(owner, "sticky") > 0
        {
            return Some(
                "Sticky catches the Ball on first contact. Remove Sticky to bounce or drill.",
            );
        }
        if key == "duration_up"
            && emitter != "gas"
            && !field
            && !has("short_fuse")
            && !has("timed_fuse")
            && !(matches!(emitter, "brush" | "liquid") && has("when_near"))
            && !["miasma", "steam", "aether", "brine"]
                .iter()
                .any(|k| has(k))
        {
            return Some(
                "Duration needs a cloud, a field, a Fuse or a pool or stroke with When Near.",
            );
        }
        let inert_cloud = emitter == "gas" && matches!(element, None | Some("Ice" | "Snow"));
        if key == "force_up"
            && (matches!(emitter, "brush" | "liquid") || inert_cloud)
            && !well
            && !has("explosive")
            && !has("carry")
        {
            return Some("Add Explode, Gravity Well or Carry to give Force something to push.");
        }
        if key == "power_up" && !has("explosive") && (emitter == "brush" || inert_cloud) {
            return Some("Power needs a damaging hit or blast. Try adding Explode.");
        }
        if key == "trail" && emitter == "line" && element.is_some() {
            return Some("Element already fills the Line. Trail adds nothing here.");
        }
        if key == "trail"
            && emitter == "liquid"
            && matches!(
                element,
                Some("Fire" | "Gunpowder" | "Brimstone" | "Electricity")
            )
        {
            return Some("This element already runs down the jet. Trail adds nothing here.");
        }
        if emitter == "gas"
            && matches!(key, "miasma" | "steam" | "aether" | "brine")
            && element.is_some()
        {
            return Some("Element chooses the cloud and replaces the old gas rune.");
        }
        if key == "element"
            && emitter == "liquid"
            && let Some(i) = index
            && self.rail[i].material == self.rail[owner].material
        {
            return Some(
                "This jet already uses that liquid. Choose a different element or remove the rune.",
            );
        }
        let single_response = matches!(emitter, "line" | "brush" | "liquid" | "gas");
        if (key == "shatter" || key == "dig" && single_response) && self.has(owner, "transmute") {
            return Some("Transmute takes priority. Remove it to use this effect.");
        }
        if key == "dig" && single_response && self.has(owner, "shatter") {
            return Some("Shatter takes priority. Remove it to dig.");
        }
        if emitter == "brush"
            && (key == "create_terrain"
                || key == "element"
                    && !has("trail")
                    && !matches!(element, Some("Ice" | "Electricity")))
            && ["transmute", "shatter", "dig"]
                .iter()
                .any(|id| self.has(owner, id))
        {
            return Some(
                "This Brush changes existing terrain. Remove its terrain effect to paint.",
            );
        }
        if emitter == "brush" && key == "element" && has("trail") && element == Some("Fire") {
            return Some("Trail already paints a fiery edge. Choose another Element to change it.");
        }
        if emitter == "brush"
            && key == "element"
            && self.has(owner, "create_terrain")
            && self.material(owner, "create_terrain")
                != self.rail[owner]
                    .material
                    .and_then(|id| self.t.mat(id))
                    .map(|m| m.name.as_str())
            && !has("trail")
            && !matches!(element, Some("Ice" | "Electricity"))
        {
            return Some("Create Terrain supplies the brush material. Remove it to use Element.");
        }
        if one_per_emitter(key)
            && self
                .rail
                .iter()
                .zip(self.targets)
                .take(index.unwrap_or(self.rail.len()))
                .any(|(r, target)| *target == Some(owner as u8) && rail::id(self.t, r) == key)
        {
            return Some("This emitter already has that effect. One copy is enough.");
        }
        if let Some(i) = index {
            let later = self
                .rail
                .iter()
                .zip(self.targets)
                .skip(i + 1)
                .filter(|(_, target)| **target == Some(owner as u8))
                .map(|(r, _)| rail::id(self.t, r));
            if matches!(workshop_card_id(key), "straight" | "black_hole")
                && later
                    .clone()
                    .any(|k| workshop_card_id(k) == workshop_card_id(key))
            {
                return Some(
                    "The last variant sets this behavior. The earlier choice costs nothing.",
                );
            }
            if matches!(key, "miasma" | "aether" | "brine" | "steam")
                && later
                    .clone()
                    .any(|name| matches!(name, "miasma" | "aether" | "brine" | "steam"))
            {
                return Some("A later gas replaces this one. Move this rune last to use it.");
            }
            if matches!(key, "element" | "transmute" | "create_terrain")
                && later.clone().any(|name| name == key)
            {
                return Some("The last copy sets the material. Move this rune last to use it.");
            }
        }
        None
    }

    pub fn active_level(&self, owner: usize, key: &str) -> usize {
        self.rail
            .iter()
            .zip(self.targets)
            .zip(&self.active)
            .filter(|((r, target), active)| {
                **active && **target == Some(owner as u8) && rail::id(self.t, r) == key
            })
            .count()
    }

    /// The sim owns activation. Only supply a reason for an actual idle rune.
    pub fn idle_reason(&self, i: usize) -> Option<&'static str> {
        if self.active.get(i).copied().unwrap_or(false) {
            return None;
        }
        let r = self.rail.get(i)?;
        let key = rail::id(self.t, r);
        if key == "stamp_row" {
            return None;
        }
        // A trigger without a valid sensor also disables everything it
        // would have fired. Explain how to recover, even on a later page.
        for (j, trigger) in self.rail.iter().enumerate().take(i) {
            if self.active.get(j) == Some(&false)
                && self.targets.get(j).is_some_and(Option::is_some)
            {
                match rail::id(self.t, trigger) {
                    "when_near" => {
                        return Some(
                            "When Near is idle. Attach it to a resting Ball, cloud, pool, stroke or field.",
                        );
                    }
                    "on_expire" => {
                        return Some(
                            "On Expire is idle. Attach it to Gas, Gravity Well or Volcano.",
                        );
                    }
                    _ => {}
                }
            }
        }
        let Some(owner) = self.targets.get(i).copied().flatten().map(usize::from) else {
            let kind = |r: &ModuleRef| self.t.modules.get(usize::from(r.module)).map(|m| &m.kind);
            let trigger = |r: &ModuleRef| matches!(kind(r), Some(ModuleKind::Trigger(_)));
            // What the rune would belong to: the last emitter or trigger before it.
            let before = (self.rail[..i].iter().rev())
                .find(|r| trigger(r) || matches!(kind(r), Some(ModuleKind::Delivery(_))));
            return Some(if trigger(r) {
                "Place this trigger between two emitters."
            } else if before.is_some_and(trigger) {
                "Nothing to change after this trigger yet. Place an emitter between them."
            } else {
                "Place this rune after an emitter."
            });
        };
        if key == "on_bounce"
            || split::is_level(key) && sim::split_info(self.t, self.rail, i).is_some_and(|x| x.2)
        {
            let trigger = if key == "on_bounce" {
                i
            } else {
                self.rail[..i]
                    .iter()
                    .rposition(|r| rail::id(self.t, r) == "on_bounce")?
            };
            if let Some(rail::Bounce::Missing(hint)) =
                rail::bounce(self.t, self.rail, self.targets, trigger)
            {
                return Some(hint);
            }
        }
        Some(self.conflict(owner, key, Some(i)).unwrap_or(match key {
            "cooldown_up" if self.places_lava() => {
                "Lava spells wait at least 30s. This level cannot shorten that, so it is free."
            }
            "cooldown_up" => {
                "Free at the 1.2s minimum. This level can cost points again if the wait grows."
            }
            "duration_up" => "This timer is at its maximum duration.",
            "range_up" => "Range has reached this emission’s limit.",
            "size_up" => "Size has reached this emission’s limit.",
            "force_up" => "This emission has no additional force to apply.",
            "carry"|"warp" => "A previous emitter moves you in this stage. Add a trigger between them to move twice.",
            "create_terrain" => "This Brush already paints that material.",
            "phase_step" => "Blink has reached 128 px.",
            "element" => "The emitter already uses this material.",
            _ => "This combination has no additional effect.",
        }))
    }

    pub fn hint(&self, owner: usize, key: &str) -> Option<&'static str> {
        let emitter = rail::id(self.t, self.rail.get(owner)?);
        Some(match (emitter, key) {
            ("ball", "carry") => {
                "Ride the first Ball until it touches something. Hover to let go. Force adds momentum on release."
            }
            ("line", "carry") => {
                "Grapple toward the Line tip. A wall stops you. Hover to release the tether."
            }
            ("gas", "carry") => {
                "Lift yourself while you touch the new plume. Force increases the updraft."
            }
            ("liquid", "carry") => {
                "Recoil against the pouring jet. Aim down to jump. Force increases thrust."
            }
            ("brush", "carry") => {
                "Dash along your painted path, starting from your feet. A wall stops you. Force adds momentum at the end."
            }
            (_, "force_up") if self.has(owner, "carry") => {
                "Increase the strength of Carry by 20%. This also affects hits, blasts and wells."
            }
            ("ball", "warp") => {
                "Warp to the first impact, even in mid-air. A hit on a player blocks the jump."
            }
            ("line", "warp") => {
                "Warp to the Line tip, even in mid-air. A crossed rune means you do not fit there."
            }
            ("gas", "warp") => "Warp to the front of the first plume when the stream ends.",
            ("liquid", "warp") => "Warp to the stopped jet tip when it finishes pouring.",
            ("brush", "warp") => "Warp to the last painted pixel, even in mid-air.",
            ("ball", "dig") => {
                "The Ball spins up on contact, bores through rock, then drops. Range extends the bore. Size widens it."
            }
            ("line", "dig") => {
                "Cut a straight tunnel through stone up to the Line’s reach. Metal stops the cut."
            }
            ("gas", "dig") => "Erode exposed surfaces as the gas spreads around cover.",
            ("liquid", "dig") => {
                "Cut a tunnel with the liquid jet. The liquid flows through the opening."
            }
            ("brush", "dig") => {
                "Drag through terrain to carve the path. A tap cuts a straight stroke."
            }
            ("ball", "create_terrain") => {
                "Place a shape at impact. Select Shape to draw a wall, dome or your own design."
            }
            ("line", "create_terrain") => {
                "Place a shape at the Line tip. Select Shape to change it."
            }
            ("liquid", "create_terrain") => {
                "Coat both edges of the jet with the chosen material while the liquid flows through the middle."
            }
            ("gas", "create_terrain") => {
                "Coat the surfaces touched by your cloud with the chosen material."
            }
            ("brush", "create_terrain") => {
                "Paint with this material in place of the Brush’s original material."
            }
            ("line", "transmute") => {
                "Convert existing terrain along the Line. For a wall across empty air, use Create Terrain instead."
            }
            ("brush", "transmute") => {
                "Drag over terrain to change its material. Empty space stays empty."
            }
            ("gas" | "liquid", "transmute") => {
                "Convert the surface wherever the flow makes contact."
            }
            ("ball", "transmute") => {
                "Convert a disc of terrain at impact. Add Dig to bore through a wall first."
            }
            ("ball", "shatter") => {
                "Break terrain into rubble at impact. Add Dig to get behind cover first."
            }
            ("brush", "shatter") => {
                "Crumble terrain along the stroke. Drag across a ledge to drop it."
            }
            ("gas" | "liquid", "shatter") => {
                "Turn exposed surfaces into rubble wherever the flow touches them."
            }
            ("line", "shatter") => {
                "Cut along the Line, leaving loose rubble that can bury anything below."
            }
            (_, "when_near") if self.field(owner) => {
                "Watch the field for a nearby player. A field takes priority over the carrier or cloud."
            }
            (_, "on_expire") if self.field(owner) => {
                "Release the next emission once when the field ends. A field takes priority over a cloud."
            }
            ("gas", "on_expire") => "Release the next emission once when the cloud ends.",
            ("gas", "when_near") => {
                "Watch the cloud after the stream ends. The caster is immune to this trigger for one second."
            }
            ("liquid", "when_near") => {
                "Watch the finished pool for two turns. Each Duration level adds one turn. The caster is immune for one second."
            }
            ("brush", "when_near") => {
                "Draw a tripwire that lasts two turns. Each Duration level adds one turn. The caster is immune for one second."
            }
            ("ball", "when_near") => {
                "Arm a resting Ball next turn or after 1s in practice. Anyone nearby can trigger the next emission."
            }
            (_, "range_up") if self.has(owner, "when_near") => {
                "Range also increases the detection radius from its 22 px base."
            }
            ("ball", "sticky") => {
                "Stick to the first surface or player. Hold for 0.3s by default. Add Fuse for a timed charge. Sticky overrides Dig and Bounce."
            }
            ("ball", "on_impact" | "pulse" | "airburst") if self.has(owner, "sticky") => {
                "This release makes Sticky Idle. Choose Fuse to keep the Ball attached."
            }
            (_, "duration_up")
                if self.has(owner, "short_fuse") || self.has(owner, "timed_fuse") =>
            {
                "Each level adds 5s to the Fuse. Fields also gain one turn per level."
            }
            ("ball", "range_up") if self.active_level(owner, "dig") > 0 => {
                "Add 20% of the base bore distance. Use Size for a wider tunnel."
            }
            ("ball", "range_up") => "Add 20% of base launch speed to send the Ball farther.",
            ("liquid", "size_up") => {
                "Thicken the jet and pour more material. Range controls how far it projects."
            }
            ("gas", "size_up") => "Widen the plume. Use Range to push it farther past cover.",
            ("brush", "size_up") => "Widen your stroke. Range changes where you can draw.",
            ("line", "size_up") => "Widen the Line and grow any terrain stamp at its endpoint.",
            ("ball", "size_up") if self.active_level(owner, "dig") > 0 => {
                "Widen the bore. Range controls drilling distance."
            }
            ("ball", "trail") if !self.has(owner, "element") => {
                "Leave fire behind the Ball. Add Element to change the trail material."
            }
            ("line", "trail") => {
                "Lay fire along the whole Line. Add Element instead to choose the material."
            }
            ("liquid", "trail")
                if matches!(self.material(owner, "element"), Some("Snow" | "Ice")) =>
            {
                "Run cold crystals down the center of the chilled jet."
            }
            ("liquid", "trail") => {
                "Thread fire through the liquid. Ice or Snow turns this into a cold trail."
            }
            ("brush", "trail") => {
                "Add a second ink to the lower edge. Choose Element to change the default fire."
            }
            ("brush", "element") if self.has(owner, "trail") => {
                "Change the ink on the lower edge. The main stroke keeps its own material."
            }
            ("brush", "element") => {
                "Choose the paint material. Ice also chills and Electricity discharges at the endpoint."
            }
            ("gas", "trail") => "Deposit material at the moving tip of the plume.",
            ("gas", "element") => {
                "Choose a cloud. Acid makes corrosive fog, Water produces steam and Oil creates combustible vapor."
            }
            ("gas", "explosive") => {
                "Blast the tip on the last pulse. Add Oil to ignite a wave through the plume."
            }
            ("liquid", "element") => {
                "Choose a replacement liquid or infuse the original jet with heat, cold, electricity or powder."
            }
            (_, "pulse") => {
                "Release every 40 px and at the end. Up to three releases, plus one per Range level. Short paths may release fewer."
            }
            ("line", "element") => {
                "Lay the material along the Line immediately. Add Dig to cut through stone first."
            }
            ("ball", "element") => {
                "Release the chosen material on impact. Add Trail to drop some during flight."
            }
            ("brush", "airburst") | ("line", "airburst") => {
                "Release the next emission downward at the endpoint."
            }
            ("liquid" | "gas", "airburst" | "on_impact" | "on_bounce") => {
                "Release the next emission when the stream ends."
            }
            ("line", "on_impact" | "on_bounce") => "Release the next emission at the Line tip.",
            ("brush", "on_impact" | "on_bounce") => {
                "Release the next emission at the end of the stroke."
            }
            _ => return None,
        })
    }

    /// Report the first incompatibility on the rail as well as in the tooltip.
    pub fn describe(
        &self,
        tip: &mut crate::Tooltip,
        m: &sim::tables::ModuleProps,
        owner: usize,
        index: Option<usize>,
    ) -> bool {
        if let Some(msg) = index.map_or_else(
            || self.conflict(owner, &m.id, None),
            |raw| self.idle_reason(raw),
        ) {
            tip.summary = msg.into();
            tip.chips.push("No effect".into());
            return false;
        }
        if let Some(msg) = self.hint(owner, &m.id) {
            tip.summary = msg.into();
        }
        if m.id == "carry" {
            tip.title = rail::carry_name(rail::id(self.t, &self.rail[owner])).into();
        }
        if matches!(m.id.as_str(), "carry" | "warp") {
            tip.chips.push("First ray".into());
        }
        if let Some(i) = index {
            let emitter = rail::id(self.t, &self.rail[owner]);
            if m.id == "element"
                && let Some(mat) = self.material(owner, "element")
            {
                let text = crate::keywords::element_effect(emitter, mat);
                if emitter != "brush" || !self.has(owner, "trail") {
                    tip.summary = format!(
                        "{} · {text}. Select Element to change this choice.",
                        crate::keywords::material_display(mat)
                    );
                }
            } else if i == owner {
                if let Some(effect) = self.gas_caption(owner) {
                    tip.summary = format!("{effect}. Select Element to change the gas.");
                } else if let Some(mat) = self.base_material(owner)
                    && self.rail[owner]
                        .material
                        .and_then(|id| self.t.mat(id))
                        .is_some_and(|base| base.name != mat)
                {
                    tip.summary = format!(
                        "{} replaces the original material. Remove the modifier to restore the original.",
                        crate::keywords::material_display(mat)
                    );
                }
            }
        }
        if index.is_some()
            && (fuse::is_fuse(&m.id) || m.id == "duration_up")
            && let Some(delay) = fuse::delay(self.t, self.rail, owner)
        {
            tip.summary = format!("Release {delay} after cast. Each Duration level adds 5s.");
            if let Some(turns) = self.duration_label(owner, false) {
                tip.chips.push(turns)
            }
        }
        if m.id == "when_near"
            && let Some(radius) = sim::near_radius(self.t, self.rail, owner)
        {
            tip.chips.push(format!("Radius {radius} px"));
            if let Some(turns) = self.duration_label(owner, false) {
                tip.chips.push(turns)
            }
        }
        if m.id == "on_expire"
            && let Some(turns) = self.duration_label(owner, false)
        {
            tip.chips.push(turns);
        }
        if matches!(m.id.as_str(), "power_up" | "explosive") {
            let mut trial = self.rail.to_vec();
            if index.is_none()
                && let Some(id) = self.t.modules.iter().position(|p| p.id == m.id)
            {
                trial.push(ModuleRef {
                    module: id as u8,
                    material: None,
                });
            }
            if let Some((direct, blast)) = sim::power_shares(self.t, &trial, owner) {
                let prefix = if index.is_none() {
                    "After adding"
                } else {
                    "Current"
                };
                tip.summary.push_str(&format!(
                    " {prefix} · {} direct, {} at blast center{}.",
                    direct.total,
                    blast.total,
                    if direct.rays > 1 {
                        ", all rays together"
                    } else {
                        ""
                    }
                ));
            }
        }
        if index.is_some_and(|i| sim::places_lava(self.t, self.rail[i])) {
            tip.summary.push_str(" Lava spells wait at least 30s.");
        }
        true
    }

    fn places_lava(&self) -> bool {
        let mut runes = self.rail.iter().zip(&self.active);
        runes.any(|(r, on)| *on && sim::places_lava(self.t, *r))
    }

    /// Keep the emitter first and count repeated effects only once.
    pub fn describe_cast(&self, owner: usize, live: bool) -> String {
        let mut names = Vec::new();
        let emitter = rail::id(self.t, &self.rail[owner]);
        if let Some((_, ring, false)) = self
            .rail
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                self.targets.get(*i) == Some(&Some(owner as u8))
                    && self.active.get(*i) == Some(&true)
                    && split::is_level(rail::id(self.t, r))
            })
            .find_map(|(i, _)| sim::split_info(self.t, self.rail, i))
        {
            names.push(split::shape(ring).to_owned());
        }
        if let Some(effect) = self.gas_caption(owner) {
            let name = self.material(owner, "element").map_or_else(
                || effect.to_owned(),
                |m| format!("{} · {effect}", crate::keywords::material_display(m)),
            );
            names.push(name);
        }
        for (i, (r, target)) in self.rail.iter().zip(self.targets).enumerate() {
            if *target != Some(owner as u8) {
                continue;
            }
            let Some(m) = self.t.modules.get(usize::from(r.module)) else {
                continue;
            };
            if m.kind != ModuleKind::Modifier || m.id == "stamp_row" || is_fork(m) {
                continue;
            }
            if !self.active[i] {
                continue;
            }
            if m.id == "element" {
                if emitter == "gas" {
                    continue;
                }
                if let Some(mat) = self.material(owner, "element") {
                    if emitter == "liquid" && crate::keywords::liquid_replacement(mat) {
                        continue;
                    }
                    if emitter == "brush"
                        && !self.has(owner, "trail")
                        && !matches!(mat, "Ice" | "Electricity")
                    {
                        continue;
                    }
                }
            }
            let material = r
                .material
                .and_then(|id| self.t.mat(id))
                .map(|mat| crate::keywords::material_display(&mat.name));
            let mut name = match (m.id.as_str(), material) {
                ("element", Some(mat)) if emitter == "brush" && self.has(owner, "trail") => {
                    format!("{mat} edge")
                }
                ("element", Some(mat)) => mat.to_owned(),
                ("carry", _) => rail::carry_name(emitter).into(),
                ("black_hole", _) => "Pull".into(),
                ("repulsion", _) => "Push".into(),
                ("create_terrain", Some(mat)) => format!("Build {mat}"),
                ("transmute", Some(mat)) => format!("Turn to {mat}"),
                (_, Some(mat)) => format!("{} {mat}", rail::label(&m.id)),
                _ => rail::label(&m.id),
            };
            if one_per_emitter(&m.id)
                || matches!(
                    m.id.as_str(),
                    "miasma"
                        | "aether"
                        | "brine"
                        | "steam"
                        | "element"
                        | "create_terrain"
                        | "transmute"
                )
            {
                names.push(name);
                continue;
            }
            if self.rail[..i]
                .iter()
                .zip(self.targets)
                .any(|(p, t)| t == target && p == r)
            {
                continue;
            }
            let copies = self.active_level(owner, &m.id);
            if m.id == "duration_up" {
                // The trigger summary already states the full fuse delay.
                if let Some(turns) = self.duration_label(owner, live) {
                    names.push(turns);
                }
                continue;
            } else if m.id == "cooldown_up" {
                // Live recovery is priced once for the entire cast.
                if live
                    || self.rail[..i]
                        .iter()
                        .zip(&self.active)
                        .any(|(prior, on)| *on && rail::id(self.t, prior) == "cooldown_up")
                {
                    continue;
                }
                let before = sim::cooldown_turns(sim::spell_base_cooldown_ticks(self.t, self.rail));
                let after = sim::spell_cooldown_turns(self.t, self.rail);
                name = format!(
                    "Cooldown {}",
                    rail::bonus(&m.id, usize::from(before.saturating_sub(after)))
                );
            } else if rail::enhancement(&m.id) {
                name.push_str(&format!(" {}", rail::bonus(&m.id, copies)));
            } else if copies > 1 && m.materials.is_empty() {
                name.push_str(&format!(" ×{copies}"));
            }
            names.push(name);
        }
        if self.active_level(owner, "duration_up") == 0
            && fuse::delay(self.t, self.rail, owner).is_some()
            && let Some(turns) = self.duration_label(owner, live)
        {
            names.push(turns);
        }
        if (self.active_level(owner, "power_up") > 0 || self.has(owner, "explosive"))
            && let Some((direct, blast)) = sim::power_shares(self.t, self.rail, owner)
        {
            names.push(if blast.total > 0 {
                format!(
                    "{} direct · {} center blast",
                    rail::shared(direct),
                    rail::shared(blast)
                )
            } else {
                format!("{} direct", rail::shared(direct))
            });
        }
        if names.is_empty() {
            String::new()
        } else {
            format!(" ({})", names.join(", "))
        }
    }

    pub fn timing(&self, owner: usize, key: &str) -> Option<&'static str> {
        let emitter = rail::id(self.t, self.rail.get(owner)?);
        match (emitter, key) {
            (_, "on_expire") if self.field(owner) => Some("When the field ends"),
            ("gas", "on_expire") => Some("When the cloud ends"),
            ("line", "on_impact") => Some("At the Line tip"),
            ("brush", "on_impact") => Some("At the end of the stroke"),
            ("line" | "brush", "airburst") => Some("At the endpoint"),
            ("liquid" | "gas", "airburst" | "on_impact") => Some("When the stream ends"),
            _ => None,
        }
    }
}

/// Non-blocking, human-readable diagnostics for the emitter workshop and
/// recipe checks. Number visible ingredients, keeping stamps and levels grouped.
pub fn workshop_warnings(t: &sim::Tables, rail: &[ModuleRef]) -> Vec<String> {
    let targets = sim::rune_targets(t, rail);
    let ctx = Context {
        t,
        rail,
        targets: &targets,
        active: sim::rune_activity(t, rail),
    };
    let mut warnings = Vec::new();
    for (ordinal, span) in rail::groups(t, rail).iter().enumerate() {
        let i = span.start;
        let key = rail::id(t, &rail[i]);
        let reason = span
            .clone()
            .find_map(|raw| ctx.idle_reason(raw))
            .or_else(|| match targets.get(i).copied().flatten() {
                None => Some("No emitter is connected to this rune."),
                Some(owner)
                    if key == "airburst"
                        && matches!(
                            rail::id(t, &rail[usize::from(owner)]),
                            "line" | "gas" | "liquid" | "brush"
                        ) =>
                {
                    Some("No flight arc. The next emission starts at the endpoint.")
                }
                Some(owner) if key == "on_bounce" => match rail::bounce(t, rail, &targets, i) {
                    Some(rail::Bounce::Missing(hint)) => Some(hint),
                    Some(rail::Bounce::Link(_))
                        if matches!(
                            rail::id(t, &rail[usize::from(owner)]),
                            "line" | "gas" | "liquid" | "brush"
                        ) =>
                    {
                        Some("No bounce. The next emission starts at the endpoint.")
                    }
                    _ => None,
                },
                Some(_) => None,
            });
        if let Some(reason) = reason {
            warnings.push(format!(
                "Rune {} ({}) · {reason}",
                ordinal + 1,
                rail::label(key)
            ));
        }
    }
    warnings
}
