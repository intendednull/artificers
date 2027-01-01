//! Reversible comparisons in the practice cavern. Examples teach one change
//! at a time. Personal comparisons start with the saved version of an edited
//! spell and then reorder its runes. Links use a chosen
//! destination before it touches the draft.
mod links;
mod swap;
use super::*;
use sim::SpellRef;

#[derive(Clone, Copy, Debug)]
struct ExampleRune {
    id: &'static str,
    material: Option<&'static str>,
    count: u8,
}

const fn rune(id: &'static str) -> ExampleRune {
    levels(id, 1)
}

// An authored stack expands to the same individual purchases as the editor.
const fn levels(id: &'static str, count: u8) -> ExampleRune {
    ExampleRune {
        id,
        material: None,
        count,
    }
}

const BOLT: ExampleRune = rune("spark_bolt");
const BOMB: ExampleRune = rune("lobbed_bomb");
const FAN: ExampleRune = rune("triple_cast");
const HIT: ExampleRune = rune("on_impact");
const fn bound(id: &'static str, material: &'static str) -> ExampleRune {
    ExampleRune {
        id,
        material: Some(material),
        count: 1,
    }
}

#[derive(Clone, Copy, Debug)]
struct Example {
    title: &'static str,
    rule: &'static str,
    /// Elevation in degrees and power in percent. Both casts in a pair
    /// start at this exact setting, including when the first shot changes.
    launch: (u8, u8),
    result: [&'static str; 2],
    recipes: [&'static [ExampleRune]; 2],
}

const PAIRS: &[Example] = &[
    Example {
        title: "Split the shot",
        launch: (4, 92),
        rule: "Triple Cast repeats the shots on its right to fill the fan.",
        result: [
            "Two bolts and a bomb share the fan.",
            "One bolt flies beside three bombs.",
        ],
        recipes: [&[FAN, BOLT, BOMB], &[BOLT, FAN, BOMB]],
    },
    Example {
        title: "Move the fork",
        launch: (1, 92),
        rule: "Each carrier releases its payload where it hits.",
        result: [
            "Three bolts each carry a bomb.",
            "One bolt carries a three-bomb fan.",
        ],
        recipes: [&[FAN, BOLT, HIT, BOMB], &[BOLT, HIT, FAN, BOMB]],
    },
];

const BALL: ExampleRune = rune("ball");
const LINE: ExampleRune = rune("line");
const GAS: ExampleRune = rune("gas");
const DIG: ExampleRune = rune("dig");
const BOUNCE: ExampleRune = rune("bounce");
const SPLIT: ExampleRune = rune("split");
const FLUX: ExampleRune = bound("element", "ArcaneFlux");
const WATER: ExampleRune = bound("liquid", "Water");
const CRYSTAL: ExampleRune = bound("create_terrain", "Crystal");
const ACID: ExampleRune = bound("element", "Acid");
const RANGE: ExampleRune = rune("range_up");

/// The cards shown here are selectable from the same palette as the editor.
/// Keep each comparison short enough to see the complete recipe on a phone.
const LESSONS: &[Example] = &[
    Example {
        title: "Through the wall",
        launch: (2, 92),
        rule: "Dig follows its emitter. Aim both at the stone slab.",
        result: [
            "Cut a channel instantly.",
            "Watch the Ball drill through, then drop.",
        ],
        recipes: [&[LINE, DIG, RANGE], &[BALL, DIG, RANGE]],
    },
    Example {
        title: "Send in the mist",
        launch: (5, 90),
        rule: "On Impact starts the next emission where the Ball lands.",
        result: [
            "Lift targets with Arcane Flux.",
            "Carry the plume past cover.",
        ],
        recipes: [&[GAS, FLUX], &[BALL, HIT, GAS, FLUX]],
    },
    Example {
        title: "Move Split",
        launch: (8, 90),
        rule: "Move Split across On Impact to change which emitter fires twice.",
        result: [
            "Fire two Balls that each spray water.",
            "One Ball releases two water jets.",
        ],
        recipes: [&[BALL, SPLIT, HIT, WATER], &[BALL, HIT, WATER, SPLIT]],
    },
    Example {
        title: "Split on bounce",
        launch: (1, 82),
        rule: "Put Split after On Bounce. Each child keeps the remaining bounces.",
        result: [
            "Launch a pair right away.",
            "Split on the first and second bounce.",
        ],
        recipes: [
            &[BALL, BOUNCE, BOUNCE, SPLIT],
            &[BALL, BOUNCE, BOUNCE, rune("on_bounce"), SPLIT],
        ],
    },
    Example {
        title: "Build or carve",
        launch: (1, 95),
        rule: "Try aiming into the floor. In a match, drag to draw a freehand path.",
        result: [
            "Paint an ice bridge.",
            "Carve a tunnel with the same brush.",
        ],
        recipes: [&[bound("brush", "Ice")], &[bound("brush", "Ice"), DIG]],
    },
    Example {
        title: "Shape the ruins",
        launch: (0, 85),
        rule: "Create Terrain fills empty space. Transmute changes existing terrain.",
        result: [
            "Build crystal at the Line tip.",
            "Turn the wall into crystal.",
        ],
        recipes: [&[LINE, CRYSTAL], &[LINE, bound("transmute", "Crystal")]],
    },
    Example {
        title: "Cut or collapse",
        launch: (0, 90),
        rule: "Try two ways through the same stone slab.",
        result: ["Dig a clean passage.", "Shatter stone into loose rubble."],
        recipes: [&[LINE, DIG], &[LINE, rune("shatter")]],
    },
    Example {
        title: "Leave a trail",
        launch: (11, 83),
        rule: "Trail releases the chosen element as the Ball travels.",
        result: ["Spill acid at impact.", "Drip acid along the arc too."],
        recipes: [&[BALL, ACID], &[BALL, ACID, rune("trail")]],
    },
    Example {
        title: "Set a trap",
        // Rest beside the stationary dummy, inside the unenhanced 22 px radius.
        launch: (3, 80),
        rule: "Try When Near on a resting Ball. Aim just beside the dummy.",
        result: [
            "Spray water at impact.",
            "Arm, then spray if a player is near.",
        ],
        recipes: [&[BALL, HIT, WATER], &[BALL, rune("when_near"), WATER]],
    },
    Example {
        title: "Chase the spark",
        launch: (20, 60),
        rule: "Move Trail across a Short fuse to change which Ball leaves fire.",
        result: [
            "Start the trail immediately.",
            "Leave a trail after half a second.",
        ],
        recipes: [
            &[BALL, rune("trail"), rune("short_fuse"), BALL],
            &[BALL, rune("short_fuse"), BALL, rune("trail")],
        ],
    },
    Example {
        title: "Steam or acid",
        launch: (3, 90),
        rule: "Element changes the plume itself. Try both from the same spot.",
        result: [
            "Water rises as hot steam.",
            "Acid makes corrosive, conducting fog.",
        ],
        recipes: [&[GAS, bound("element", "Water")], &[GAS, ACID]],
    },
    Example {
        title: "Ignite the cloud",
        launch: (4, 90),
        rule: "Oil makes combustible vapor. Explode lights it at the tip.",
        result: ["Send out fuel vapor.", "Light a wave through the vapor."],
        recipes: [
            &[GAS, bound("element", "Oil")],
            &[GAS, bound("element", "Oil"), rune("explosive")],
        ],
    },
    Example {
        title: "Gravity Well",
        launch: (4, 92),
        rule: "Choose Pull or Push. Aim at the floor beside the dummy.",
        result: ["Draw players and shots in.", "Drive them away."],
        recipes: [&[BALL, rune("black_hole")], &[BALL, rune("repulsion")]],
    },
    Example {
        title: "Pick a flight",
        launch: (8, 87),
        rule: "Flight sets the path of the Ball. Compare the same launch.",
        result: ["Fly straight through wind.", "Follow a heavy arc."],
        recipes: [&[BALL, rune("straight")], &[BALL, rune("lob")]],
    },
    Example {
        title: "Along the way",
        launch: (2, 92),
        rule: "Pulse releases every 40 px and at the end. Range adds pulses.",
        result: [
            "Drop water at the Line tip.",
            "Release water along the Line.",
        ],
        recipes: [&[LINE, DIG, HIT, WATER], &[LINE, DIG, rune("pulse"), WATER]],
    },
    Example {
        title: "Hold the vortex",
        launch: (4, 92),
        rule: "Each Duration level adds one turn to a Gravity Well.",
        result: ["Pull for one turn.", "Keep pulling for three turns."],
        recipes: [
            &[BALL, rune("black_hole")],
            &[
                BALL,
                rune("black_hole"),
                rune("duration_up"),
                rune("duration_up"),
            ],
        ],
    },
    Example {
        title: "Fan or ring",
        launch: (12, 85),
        rule: "Two Split levels give three rays with a third of the spell each. Change only the shape.",
        result: [
            "Aim three rays forward.",
            "Send three rays in all directions.",
        ],
        recipes: [
            &[BALL, SPLIT, SPLIT],
            &[BALL, rune("split_ring"), rune("split_ring")],
        ],
    },
    Example {
        title: "Sticky charge",
        launch: (3, 82),
        rule: "Sticky catches the first player or wall. Short counts 0.5s from cast.",
        result: [
            "Stick for the default 0.3s.",
            "Use the fuse to time the blast.",
        ],
        recipes: [
            &[BALL, rune("sticky"), rune("explosive")],
            &[
                BALL,
                rune("sticky"),
                rune("explosive"),
                rune("short_fuse"),
                GAS,
            ],
        ],
    },
    Example {
        title: "Longer fuse",
        launch: (2, 82),
        rule: "Duration before Fuse adds 5s. The clock starts when you cast.",
        result: ["Spray after 0.5s.", "Spray after 5.5s."],
        recipes: [
            &[BALL, rune("sticky"), rune("short_fuse"), WATER],
            &[
                BALL,
                rune("sticky"),
                rune("duration_up"),
                rune("short_fuse"),
                WATER,
            ],
        ],
    },
    Example {
        title: "On expiry",
        launch: (3, 95),
        rule: "Release fire now or wait for the Gravity Well to end.",
        result: [
            "Ignite the landing site.",
            "Ignite the site as the field ends.",
        ],
        recipes: [
            &[BALL, rune("black_hole"), HIT, GAS, bound("element", "Fire")],
            &[
                BALL,
                rune("black_hole"),
                rune("on_expire"),
                GAS,
                bound("element", "Fire"),
            ],
        ],
    },
    Example {
        title: "Ride or grapple",
        launch: (24, 49),
        rule: "Carry follows its emitter. Hover or cast again to detach.",
        result: ["Ride to first contact.", "Follow the Line with a grapple."],
        recipes: [&[BALL, rune("carry")], &[LINE, rune("carry")]],
    },
    Example {
        title: "Catch the lift",
        launch: (9, 47),
        rule: "Warp at impact to catch your own updraft.",
        result: [
            "The plume lifts you only when close.",
            "Arrive inside the new plume.",
        ],
        recipes: [
            &[BALL, HIT, GAS, rune("carry")],
            &[BALL, rune("warp"), HIT, GAS, rune("carry")],
        ],
    },
    Example {
        title: "Rocket jump",
        launch: (197, 62),
        rule: "Aim at the ground beside your feet. Force adds kick to the same blast.",
        result: ["Jump with the blast.", "Launch farther with extra Force."],
        recipes: [
            &[BALL, rune("explosive")],
            &[BALL, rune("explosive"), rune("force_up"), rune("force_up")],
        ],
    },
    Example {
        title: "Dash or recoil",
        launch: (16, 70),
        rule: "Carry follows a stroke but pushes against a stream.",
        result: [
            "Dash along the water stroke.",
            "Let the jet push you backward.",
        ],
        recipes: [
            &[bound("brush", "Water"), rune("carry")],
            &[WATER, rune("carry")],
        ],
    },
    Example {
        title: "Ball speed",
        launch: (0, 100),
        rule: "Range speeds up a Ball. Follow the tracer when it lands in one tick.",
        result: [
            "Watch the Ball cross the cavern.",
            "See the path after impact.",
        ],
        recipes: [
            &[BALL, rune("straight")],
            &[BALL, rune("straight"), levels("range_up", 60)],
        ],
    },
    Example {
        title: "Range or Size",
        launch: (16, 54),
        rule: "Spend six points on reach or width. Each changes only one part of a Brush.",
        result: [
            "Extend a narrow ice bridge.",
            "Paint a shorter, thicker bridge.",
        ],
        recipes: [
            &[bound("brush", "Ice"), levels("range_up", 6)],
            &[bound("brush", "Ice"), levels("size_up", 3)],
        ],
    },
    Example {
        title: "Power or Force",
        launch: (0, 100),
        rule: "Power raises damage. Force adds knockback. Compare the target and its health bar.",
        result: ["Hit the target harder.", "Push the target farther."],
        recipes: [
            &[BALL, rune("straight"), levels("power_up", 5)],
            &[BALL, rune("straight"), levels("force_up", 5)],
        ],
    },
];

fn lessons(t: &sim::Tables) -> &'static [Example] {
    if t.modules.iter().any(|m| m.id == "ball") {
        LESSONS
    } else {
        PAIRS
    }
}

impl Example {
    fn resolve(&self, t: &sim::Tables, choice: usize) -> Option<SpellRef> {
        self.recipes
            .get(choice)?
            .iter()
            .flat_map(|r| std::iter::repeat_n(r, usize::from(r.count)))
            .map(|r| {
                let (index, m) = t.modules.iter().enumerate().find(|(_, m)| m.id == r.id)?;
                let material = match r.material {
                    Some(name) => Some(
                        m.materials
                            .iter()
                            .copied()
                            .find(|&mat| t.mat(mat).is_some_and(|p| p.name == name))?,
                    ),
                    None => None,
                };
                Some(ModuleRef {
                    module: u8::try_from(index).ok()?,
                    material,
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(SpellRef)
    }
}

/// Immutable display built once when a row changes, from the very spells
/// installed in the testbox. The editor never runs simulated casts to rank orders.
#[derive(Clone, Debug)]
pub struct Ingredient {
    pub id: String,
    pub material: Option<String>,
    pub label: String,
    pub idle: bool,
}

#[derive(Clone, Debug)]
pub struct Combo {
    pub title: String,
    pub rule: String,
    pub launch: (u8, u8),
    pub recipes: [Vec<Ingredient>; 2],
    pub personal: bool,
    pub shared: bool,
    result: [String; 2],
}

fn glyphs(t: &sim::Tables, spell: &SpellRef) -> Vec<Ingredient> {
    let active = sim::rune_activity(t, &spell.0);
    let targets = sim::rune_targets(t, &spell.0);
    rail::groups(t, &spell.0)
        .into_iter()
        .filter_map(|group| {
            let r = &spell.0[group.start];
            let enabled = active[group.start];
            let m = t.modules.get(usize::from(r.module))?;
            let mut label = if m.id == "element" {
                r.material.and_then(|id| t.mat(id)).map_or_else(
                    || "Element".to_owned(),
                    |mat| crate::keywords::material_display(&mat.name).to_owned(),
                )
            } else {
                rail::label(&m.id)
            };
            if m.id == "carry"
                && let Some(i) = targets[group.start]
            {
                label = rail::carry_name(rail::id(t, &spell.0[usize::from(i)])).into();
            }
            if split::is_level(&m.id)
                && let Some((rays, ring, _)) = sim::split_info(t, &spell.0, group.start)
            {
                label = format!("{} ×{rays}", split::shape(ring));
            } else if fuse::is_fuse(&m.id)
                && let Some(delay) = targets[group.start]
                    .and_then(|owner| fuse::delay(t, &spell.0, usize::from(owner)))
            {
                label = format!("{label} {delay}");
            } else if rail::enhancement(&m.id) && group.len() > 1 {
                label.push_str(&format!(" ×{}", group.len()));
            }
            Some(Ingredient {
                id: m.id.clone(),
                material: r.material.and_then(|id| t.mat(id)).map(|m| m.name.clone()),
                label,
                idle: !enabled,
            })
        })
        .collect()
}

fn can_compare(t: &sim::Tables, spell: &SpellRef) -> bool {
    (2..=SPELL_MAX_MODULES).contains(&spell.0.len())
        && rail::groups(t, &spell.0)
            .windows(2)
            .any(|pair| spell.0[pair[0].clone()] != spell.0[pair[1].clone()])
        && spell.0.iter().any(|r| {
            t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
        })
}

/// Exhaust short recipes. For long ones compare up to 119 local swaps.
/// Always move a custom stamp with its owner.
fn variations(t: &sim::Tables, source: &SpellRef) -> Vec<SpellRef> {
    if !can_compare(t, source) {
        return Vec::new();
    }
    fn visit(i: usize, rail: &mut [&[ModuleRef]], out: &mut Vec<SpellRef>) {
        if i == rail.len() {
            out.push(SpellRef(rail.concat()));
            return;
        }
        for j in i..rail.len() {
            if rail[i..j].contains(&rail[j]) {
                continue;
            }
            rail.swap(i, j);
            visit(i + 1, rail, out);
            rail.swap(i, j);
        }
    }
    let mut groups = rail::groups(t, &source.0)
        .into_iter()
        .map(|span| &source.0[span])
        .collect::<Vec<_>>();
    let mut orders = Vec::new();
    if groups.len() <= 5 {
        visit(0, &mut groups, &mut orders);
        orders.retain(|s| s != source);
    } else {
        'generate: for gap in 1..groups.len() {
            for i in 0..groups.len() - gap {
                if groups[i] == groups[i + gap] {
                    continue;
                }
                groups.swap(i, i + gap);
                orders.push(SpellRef(groups.concat()));
                groups.swap(i, i + gap);
                if orders.len() == 119 {
                    break 'generate;
                }
            }
        }
    }
    // Put an active, visibly different cast near the original first. Every
    // variant uses the same ingredients, including their material choices.
    let first = cadence(t, source);
    orders.sort_by_cached_key(|s| {
        let enabled = sim::rune_activity(t, &s.0);
        let idle = rail::groups(t, &s.0)
            .iter()
            .filter(|span| !enabled[span.start])
            .count();
        let moved = source.0.iter().zip(&s.0).filter(|(a, b)| a != b).count();
        (idle, cadence(t, s) == first, moved)
    });
    // Many orders are the same cast: Force before or after Explode. Compiled spells tell, not equal numbers,
    // which can hide that another Ball leaves the trail.
    sim::keep_different_casts(t, &source.0, &mut orders);
    orders
}

/// Use the same group boundaries and per-activation counts as the spell
/// interpreter. These are potential releases, never promises of impacts.
fn cadence(t: &sim::Tables, spell: &SpellRef) -> String {
    use sim::tables::TriggerKind;
    let targets = sim::rune_targets(t, &spell.0);
    let counts = sim::spell_shot_counts(t, &spell.0);
    let active = sim::rune_activity(t, &spell.0);
    let mut stages = vec![("on cast".to_string(), 0_u16)];
    let mut split = None;
    let mut idle = 0;
    for (i, r) in spell.0.iter().enumerate().take(SPELL_MAX_MODULES) {
        if rail::id(t, r) == "stamp_row" {
            continue;
        }
        if !active[i] {
            idle += 1;
            continue;
        }
        let Some(m) = t.modules.get(usize::from(r.module)) else {
            continue;
        };
        if let ModuleKind::Trigger(kind) = m.kind {
            let when = match kind {
                TriggerKind::OnImpact if m.id == "pulse" => "per pulse",
                TriggerKind::OnImpact => "per impact",
                TriggerKind::OnBounce => match rail::bounce(t, &spell.0, &targets, i) {
                    Some(rail::Bounce::Link(when)) => when,
                    Some(rail::Bounce::Split(message)) => {
                        split = Some(message);
                        continue;
                    }
                    Some(rail::Bounce::Missing(hint)) => {
                        split = Some(hint.to_owned());
                        continue;
                    }
                    None => "per bounce",
                },
                TriggerKind::Apex => "at peak",
                TriggerKind::Timer { ticks: 30 } => "after 0.5s",
                TriggerKind::Timer { ticks: 90 } => "after 1.5s",
                TriggerKind::Timer { .. } => "on timer",
            };
            let cue =
                targets[i].and_then(|owner| release_cue(t, &spell.0, usize::from(owner), &m.id));
            stages.push((cue.unwrap_or_else(|| when.to_owned()), 0));
        } else if let Some((_, count)) = stages.last_mut() {
            *count += u16::from(counts[i]);
        }
    }
    let mut parts: Vec<_> = stages
        .iter()
        .map(|(when, n)| format!("{n} {when}"))
        .collect();
    if let Some(hint) = split {
        parts.push(hint)
    }
    if idle > 0 {
        parts.push(format!("{idle} idle"));
    }
    parts.join(" · ")
}

#[derive(Clone, Debug)]
enum Source {
    Example(usize),
    Personal { example: usize, orders: Orders },
    Link(links::Incoming),
    Swap(Box<swap::Swap>),
}

#[derive(Clone, Debug)]
pub(super) struct Trial {
    source: Source,
    pick: usize,
    spells: [SpellRef; 2],
    labels: [String; 2],
    book: Spellbook,
    display: Combo,
}

/// The version of the open spell from before the edit.
#[derive(Clone, Debug)]
struct Before {
    spell: SpellRef,
    label: String,
    ready_made: bool,
}

/// Everything to compare the player's own spell with.
#[derive(Clone, Debug)]
pub(super) struct Mine {
    before: Option<Before>,
    draft: SpellRef,
    label: String,
    variants: Vec<SpellRef>,
}

impl Mine {
    fn pairs(&self) -> usize {
        usize::from(self.before.is_some()) + self.variants.len()
    }
}

#[derive(Clone, Debug)]
struct Orders {
    mine: Mine,
    cursor: usize,
}

fn fires(t: &sim::Tables, spell: &SpellRef) -> bool {
    let kind = |r: &ModuleRef| t.modules.get(usize::from(r.module)).map(|m| m.kind);
    (spell.0.iter()).any(|r| matches!(kind(r), Some(ModuleKind::Delivery(_))))
}

/// An isolated cast always gets the full budget. Default starter costs do
/// not affect whether a shared or experimental recipe is playable.
fn practice_book(t: &sim::Tables) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    if t.modules.iter().any(|m| m.id == "ball") {
        for s in book.spells.iter_mut().chain(&mut book.ultimates) {
            s.0.clear();
        }
    }
    book
}

impl Trial {
    fn build(t: &sim::Tables, slot: u8, pair: usize) -> Option<Self> {
        let demo = lessons(t).get(pair)?;
        let spells = [demo.resolve(t, 0)?, demo.resolve(t, 1)?];
        let mut book = practice_book(t);
        // Reject stale examples instead of guessing at renamed ingredients.
        for spell in spells.iter().rev() {
            *book.slot_mut(slot)?.0 = spell.clone();
            sim::validate_spellbook(t, &book).ok()?;
        }
        let display = Combo {
            title: demo.title.into(),
            rule: demo.rule.into(),
            launch: demo.launch,
            recipes: spells.each_ref().map(|s| glyphs(t, s)),
            result: demo.result.map(str::to_owned),
            personal: false,
            shared: false,
        };
        Some(Self {
            source: Source::Example(pair),
            pick: 0,
            spells,
            labels: Default::default(),
            book,
            display,
        })
    }

    fn compare(&mut self, t: &sim::Tables, slot: u8, mine: Mine) {
        let Source::Example(example) = self.source else {
            return;
        };
        self.display.personal = true;
        self.display.launch = (4, 90);
        self.source = Source::Personal {
            example,
            orders: Orders { mine, cursor: 0 },
        };
        self.change_order(t, slot, 0);
    }

    fn change_order(&mut self, t: &sim::Tables, slot: u8, by: isize) {
        let Source::Personal { orders, .. } = &mut self.source else {
            return;
        };
        let mine = &orders.mine;
        let n = mine.pairs();
        orders.cursor = (orders.cursor as isize + by).rem_euclid(n as isize) as usize;
        self.display.title = format!("Spell {} · {} / {n}", slot + 1, orders.cursor + 1);
        let before = mine.before.as_ref();
        if let Some(old) = before.filter(|_| orders.cursor == 0) {
            let (word, rule) = if old.ready_made {
                (
                    "Ready-made",
                    "A is the ready-made spell. B is the one you're editing.",
                )
            } else {
                (
                    "Saved",
                    "A is the version you saved. B is the one you're editing.",
                )
            };
            self.display.rule = rule.into();
            self.spells = [old.spell.clone(), mine.draft.clone()];
            self.labels = [old.label.clone(), mine.label.clone()];
            self.display.result = [
                format!("{word} · {}", cadence(t, &self.spells[0])),
                format!("Editing · {}", cadence(t, &self.spells[1])),
            ];
        } else {
            let b = &mine.variants[orders.cursor - usize::from(before.is_some())];
            self.display.rule = "A keeps your spell. Flip through orders for B.".into();
            self.spells = [mine.draft.clone(), b.clone()];
            self.labels.fill(mine.label.clone());
            self.display.result = self.spells.each_ref().map(|s| cadence(t, s));
        }
        self.display.recipes = self.spells.each_ref().map(|s| glyphs(t, s));
        self.pick = 1;
        if let Some((spell, _)) = self.book.slot_mut(slot) {
            *spell = self.spells[1].clone();
        }
        self.book.spell_names[usize::from(slot)].clone_from(&self.labels[1]);
    }

    /// B is the draft as it stands, beside the version from before the edit.
    fn beside_saved(&self) -> bool {
        matches!(&self.source, Source::Personal { orders, .. }
            if orders.cursor == 0 && orders.mine.before.is_some())
    }

    pub(super) fn book(&self) -> &Spellbook {
        &self.book
    }
}

impl UiModel {
    pub fn combo(&self) -> Option<&Combo> {
        self.forge.trial.as_ref().map(|t| &t.display)
    }

    /// Both rails matter when choosing a shared test range. A drill on
    /// either side needs the same short range and stone wall on both.
    pub fn comparison_spells(&self) -> Option<&[SpellRef; 2]> {
        self.forge.trial.as_ref().map(|trial| &trial.spells)
    }

    fn toggle_mine(&mut self) {
        let Some(trial) = &self.forge.trial else {
            return;
        };
        let slot = self.forge.spell;
        if trial.incoming().is_some() {
            self.move_destination(1, 0);
        } else if let Source::Personal { example, .. } = trial.source {
            self.forge.trial = Trial::build(&self.cat.tables, slot, example);
        } else if let Some(mine) = self.forge.mine.clone()
            && let Some(t) = self.forge.trial.as_mut()
        {
            t.compare(&self.cat.tables, slot, mine);
        }
        self.forge.testbox_readout = None;
    }

    /// The open spell with its version from before the edit and its other orders. `None` without either.
    fn my_spell(&self) -> Option<Mine> {
        let t = &self.cat.tables;
        let slot = self.forge.spell;
        let at = usize::from(slot);
        let entry = self.books_on_desk().entries.get(self.forge.sel)?;
        let draft = entry.book.slot(slot)?.0;
        if !fires(t, draft) {
            return None;
        }
        let before = self.codex.before(entry).and_then(|old| {
            let spell = old.book.slot(slot)?.0;
            (spell != draft && fires(t, spell)).then(|| Before {
                spell: spell.clone(),
                label: old.book.spell_names[at].clone(),
                ready_made: old.handle.is_none(),
            })
        });
        let mine = Mine {
            before,
            draft: draft.clone(),
            label: entry.book.spell_names[at].clone(),
            variants: variations(t, draft),
        };
        (mine.pairs() > 0).then_some(mine)
    }

    pub(in crate::model) fn lesson_options(&self) -> Vec<(String, bool)> {
        if !matches!(
            self.forge.trial.as_ref().map(|trial| &trial.source),
            Some(Source::Example(_))
        ) {
            return Vec::new();
        }
        lessons(&self.cat.tables)
            .iter()
            .map(|pair| (pair.title.to_owned(), true))
            .collect()
    }

    pub(in crate::model) fn choose_lesson(&mut self, name: &str) {
        let t = &self.cat.tables;
        if let Some(i) = lessons(t).iter().position(|pair| pair.title == name)
            && let Some(next) = Trial::build(t, self.forge.spell, i)
        {
            self.forge.trial = Some(next);
            self.forge.testbox_readout = None;
        }
    }

    fn next_combo(&mut self, dir: isize) {
        if self.forge.trial.is_none() {
            self.forge.mine = self.my_spell();
        }
        let start = match self.forge.trial.as_mut() {
            None => -1,
            Some(t) => match t.source {
                Source::Example(i) => i as isize,
                Source::Personal { .. } => {
                    t.change_order(&self.cat.tables, self.forge.spell, dir);
                    self.forge.testbox_readout = None;
                    return;
                }
                Source::Link(_) => return self.move_destination(0, dir),
                Source::Swap(_) => return t.step_swap(&self.cat.tables, self.forge.spell, dir),
            },
        };
        let count = lessons(&self.cat.tables).len();
        for k in 1..=count {
            let index = (start + dir * k as isize).rem_euclid(count as isize) as usize;
            if let Some(trial) = Trial::build(&self.cat.tables, self.forge.spell, index) {
                self.forge.trial = Some(trial);
                self.forge.testbox_readout = None;
                return;
            }
        }
    }

    /// Another order of the player's own spell stays in its book.
    fn home_of(&self, trial: &Trial) -> usize {
        if trial.display.personal {
            self.forge.sel
        } else {
            self.home_for(&trial.spells[trial.pick], self.forge.spell)
        }
    }

    fn use_combo(&mut self) {
        let Some(trial) = self.forge.trial.take() else {
            return;
        };
        // When B is a local shortcut the action is always "Use A". The
        // player may have just checked B to see what would be replaced.
        let (pick, home) = match trial.incoming() {
            Some(dest) => {
                self.forge.spell = dest.slot;
                (0, dest.book)
            }
            None if trial.swap().is_some() => (1, self.forge.sel),
            None => (trial.pick, self.home_of(&trial)),
        };
        if home < self.books_on_desk().entries.len() {
            self.forge.sel = home;
        } else {
            self.add_book();
        }
        let Some(entry) = self.books_on_desk().entries.get(self.forge.sel) else {
            return;
        };
        // Undo gives back the whole book as it was, ready-made or not.
        let old = ClearSnapshot {
            book: self.forge.sel,
            spell: self.forge.spell,
            entry: entry.clone(),
            kind: if trial.swap().is_some() {
                UndoSpell::Swap
            } else {
                UndoSpell::Combo
            },
        };
        let slot = self.forge.spell;
        if trial.beside_saved() && pick == 1 {
            // The draft already is B.
            self.forge.testbox_readout = None;
            return;
        }
        let book = self.edit_book();
        let Some((selected, _)) = book.slot_mut(slot) else {
            return;
        };
        *selected = trial.spells[pick].clone();
        book.spell_names[usize::from(slot)].clone_from(&trial.labels[pick]);
        let f = &mut self.forge;
        f.slot = None;
        f.start = 0;
        f.util_open = false;
        f.undo_clear = Some(old);
        f.testbox_readout = None;
    }

    pub(super) fn combo_click(&mut self, id: &str) -> Vec<UiEffect> {
        if self.swapping() && matches!(id, "btn.combo.next" | "btn.combo.prev") {
            self.next_combo(if id == "btn.combo.next" { 1 } else { -1 });
            self.forge.testbox_readout = None;
            return vec![UiEffect::Testbox(TestboxOp::Retry)];
        }
        match id {
            "btn.craft.combos" | "btn.combo.next" => self.next_combo(1),
            "btn.combo.prev" => self.next_combo(-1),
            "btn.combo.mine" => self.toggle_mine(),
            "btn.share.spell" => return self.copy_spell_link(),
            "btn.combo.back" | "btn.combo.use" => {
                if id == "btn.combo.use" {
                    self.use_combo();
                } else if self
                    .forge
                    .trial
                    .as_ref()
                    .and_then(Trial::incoming)
                    .is_some_and(|d| d.from_title)
                {
                    self.cancel_forge();
                    return self.leave_editor();
                }
                self.forge.trial = None;
                self.forge.testbox_readout = None;
                let op = if id == "btn.combo.use" {
                    TestboxOp::Adopt
                } else {
                    TestboxOp::Reset
                };
                return vec![UiEffect::Testbox(op)];
            }
            "btn.combo.a" | "btn.combo.b" => {
                let f = &mut self.forge;
                if let Some(t) = &mut f.trial {
                    t.pick = usize::from(id == "btn.combo.b");
                    if let Some((s, _)) = t.book.slot_mut(f.spell) {
                        *s = t.spells[t.pick].clone();
                        t.book.spell_names[usize::from(f.spell)].clone_from(&t.labels[t.pick]);
                    }
                    f.testbox_readout = None;
                    // An explicit tap always fires, including the active row.
                    return vec![UiEffect::Testbox(TestboxOp::Retry)];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub(in crate::model) fn view_combos(&self, v: &mut View) {
        let Some(t) = &self.forge.trial else { return };
        let pair = &t.display;
        let button = |label: &str| UiNode::new(Role::Button, label);
        if let Some(swap) = t.swap() {
            swap.controls(v, t);
        } else {
            v.put(ids::BTN_COMBO_BACK, button("Back"));
            if let Source::Example(index) = t.source {
                v.put(
                    ids::SELECT_COMBO_LESSON,
                    UiNode::new(
                        Role::Select,
                        format!("{} / {}", index + 1, lessons(&self.cat.tables).len()),
                    )
                    .val(pair.title.clone())
                    .tip("Choose a lesson. Both casts start with the same aim and throw strength."),
                );
            }
            let can_copy = t.spells[t.pick].0.iter().any(|r| {
                self.cat
                    .tables
                    .modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
            });
            v.put(ids::BTN_SHARE_SPELL,button(if t.pick == 0 {"Copy A link"} else {"Copy B link"})
            .on(can_copy)
            .tip("Copy the selected spell and its custom name, if any. Paste the link in Spellcraft."));
            if t.incoming().is_some() {
                v.put(
                    ids::BTN_COMBO_MINE,
                    button("Next book")
                        .tip("Switch the local book for comparison. Nothing is saved here."),
                );
            } else {
                let mine = self.forge.mine.as_ref();
                let available = mine.is_some();
                let orders = (self.book_on_rail().slot(self.forge.spell))
                    .is_some_and(|(s, _)| can_compare(&self.cat.tables, s));
                let mode = if pair.personal {
                    "Examples"
                } else if available || orders {
                    "My spell"
                } else {
                    "Need 2 runes"
                };
                v.put(
                ids::BTN_COMBO_MINE,
                button(mode)
                    .on(available || pair.personal)
                    .tip(if pair.personal {
                        "Return to the last example. Your draft is unchanged."
                    } else if mine.is_some_and(|m| m.before.is_some()) {
                        "Compare the version from before your changes with the one you're editing."
                    } else if available {
                        "Compare other orders of the same runes."
                    } else if orders {
                        "Every order of these runes casts the same."
                    } else {
                        "Add an emitter and a different rune to compare their order."
                    }),
            );
            }
            let can_step =
                !matches!(&t.source, Source::Personal { orders, .. } if orders.mine.pairs() < 2);
            v.put(
                ids::BTN_COMBO_PREV,
                button(if pair.personal || pair.shared {
                    "Prev"
                } else {
                    "Previous"
                })
                .on(can_step),
            );
            v.put(ids::BTN_COMBO_NEXT, button("Next").on(can_step));
            v.put(
                ids::BTN_COMBO_USE,
                button(&self.shown_use_label(t)).tip(if t.beside_saved() && t.pick == 1 {
                    "Go back to the editor. Your draft stays as it is.".to_owned()
                } else {
                    // A narrow phone has no room for the book on the button.
                    let place = self.full_use_place(t);
                    format!("Replace just {place}. Undo in Spellcraft, or save to keep it.")
                }),
            );
        }
        v.put(
            ids::READOUT_COMBO_RULE,
            UiNode::new(Role::Readout, pair.title.clone()).val(&pair.rule),
        );
        let numbers = (t.spells.each_ref())
            .map(|s| super::super::comparison::Comparison::read(&self.cat.tables, &s.0));
        for (i, id) in [ids::BTN_COMBO_A, ids::BTN_COMBO_B].into_iter().enumerate() {
            let rail = &t.spells[i].0;
            let note = numbers[i]
                .throw_note()
                .map_or(String::new(), |s| format!(". {s}"));
            let wait = wait_label(&self.cat.tables, rail);
            let cost = sim::spell_points(&self.cat.tables, rail);
            v.put(
                id,
                button(&pair.result[i])
                    .tip_full(
                        &pair.result[i],
                        cast_summary(
                            &self.cat.tables,
                            rail,
                            &sim::rune_targets(&self.cat.tables, rail),
                        ) + &note,
                        numbers[i].chips_beside(&numbers[1 - i]),
                        std::iter::empty::<&str>(),
                    )
                    .sel(t.pick == i)
                    .val(format!("{} · {wait}", crate::fmt_pts(cost))),
            );
        }
        v.put(
            ids::CANVAS_CRAFT_TESTBOX,
            UiNode::new(Role::Canvas, "Practice").val(
                self.forge
                    .testbox_readout
                    .as_deref()
                    .unwrap_or("Aim anywhere"),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, UiAction};
    use std::sync::Arc;
    fn create() -> UiModel {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 0);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m
    }

    #[test]
    fn real_lessons_wrap_and_every_recipe_can_be_built_from_visible_cards() {
        let mut m = super::super::tests::workshop();
        let library = m.view();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        for demo in LESSONS {
            let pair = m.combo().unwrap();
            assert_eq!(pair.title, demo.title);
            for side in &pair.recipes {
                assert!(side.len() <= 5, "{}", demo.title);
                for r in side {
                    assert!(!r.idle, "{} has an unused {}", demo.title, r.id);
                    assert!(
                        library.nodes.contains_key(
                            &ids::CARD_CRAFT_RUNE
                                .named(crate::workshop_card_id(&r.id))
                                .unwrap()
                        ),
                        "{} references a hidden rune {}",
                        demo.title,
                        r.id
                    );
                }
            }
            m.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        }
        assert_eq!(m.combo().unwrap().title, LESSONS[0].title);
    }

    #[test]
    fn the_lesson_picker_jumps_without_replacing_a_spell_or_its_undo() {
        let mut m = super::super::tests::workshop();
        for key in ["ball", "on_impact", "gas"] {
            m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(key).unwrap()));
        }
        let draft = m.forge_preview().0.clone();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        let id = ids::SELECT_COMBO_LESSON.id();
        let choices = m.options(&id);
        assert_eq!(choices.len(), LESSONS.len());
        for (title, enabled) in choices.into_iter().rev() {
            assert!(enabled);
            m.update(UiAction::Select {
                id: id.clone(),
                option: title.clone(),
            });
            assert_eq!(m.combo().unwrap().title, title);
            assert_eq!(m.view().nodes[&id].value.as_deref(), Some(title.as_str()));
            assert!(m.view().nodes[&ids::BTN_COMBO_A.id()].selected);
        }
        m.update(UiAction::Click(ids::BTN_COMBO_MINE.id()));
        assert!(m.combo().unwrap().personal);
        assert!(m.options(&id).is_empty() && !m.view().nodes.contains_key(&id));
        m.update(UiAction::Click(ids::BTN_COMBO_BACK.id()));
        assert_eq!(m.forge_preview().0, &draft);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        m.update(UiAction::Select {
            id,
            option: "Catch the lift".into(),
        });
        m.update(UiAction::Click(ids::BTN_COMBO_BACK.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.forge_preview().0, &draft);
    }

    #[test]
    fn alternatives_preserve_materials_deduplicate_and_are_bounded() {
        let m = create();
        let t = &m.cat.tables;
        let original = PAIRS[0].resolve(t, 0).unwrap();
        let mut full = original.clone();
        let flask = m.module_by_slug("alchemical_flask").unwrap();
        for &mat in &t.modules[usize::from(flask)].materials[..2] {
            full.0.push(ModuleRef {
                module: flask,
                material: Some(mat),
            });
        }
        let bag = |s: &SpellRef| {
            let mut ids: Vec<_> =
                s.0.iter()
                    .map(|r| (r.module, r.material.map(|m| m.0)))
                    .collect();
            ids.sort();
            ids
        };
        let variants = variations(t, &full);
        assert_eq!(variants.len(), 119);
        assert!(variants.iter().all(|s| s != &full && bag(s) == bag(&full)));
        assert!(
            variants
                .iter()
                .enumerate()
                .all(|(i, s)| !variants[..i].contains(s))
        );
        let long = SpellRef(full.0.iter().copied().cycle().take(90).collect());
        let variants = variations(t, &long);
        assert_eq!(variants.len(), 119);
        assert!(variants.iter().all(|v| v != &long && bag(v) == bag(&long)));
        let repeated = SpellRef(vec![full.0[1], full.0[1], full.0[2]]);
        assert_eq!(variations(t, &repeated).len(), 2);
        for count in [0, 1, 2, 5, 6] {
            assert!(variations(t, &SpellRef(vec![full.0[1]; count])).is_empty());
        }
        assert!(!can_compare(t, &SpellRef(vec![full.0[0], full.0[0]])));
        assert_eq!(cadence(t, &original), "3 on cast");
        let others = variations(t, &original);
        assert_eq!(others.len(), 5);
        assert_eq!(cadence(t, &others[0]), "4 on cast");
        assert!(cadence(t, others.last().unwrap()).contains("idle"));
    }

    #[test]
    fn my_spell_wraps_carries_dormant_markers_and_undo_restores_the_draft() {
        let mut m = create();
        let book = m.active_book();
        let spell = PAIRS[0].resolve(&m.cat.tables, 0).unwrap();
        *m.edit_book().slot_mut(0).unwrap().0 = spell.clone();
        let edited = m.active_book();
        for id in [
            ids::BTN_CRAFT_COMBOS,
            ids::BTN_COMBO_NEXT,
            ids::BTN_COMBO_MINE,
        ] {
            m.update(UiAction::Click(id.id()));
        }
        assert!(m.combo().unwrap().personal);
        // First the ready-made spell it was made from, then the five other orders.
        assert!(m.combo().unwrap().title.ends_with("1 / 6"));
        assert_eq!(m.active_book().slot(0).unwrap().0, &spell);
        m.update(UiAction::Click(ids::BTN_COMBO_PREV.id()));
        let last = m.combo().unwrap();
        assert!(last.title.ends_with("6 / 6"));
        assert!(last.recipes[1].iter().any(|r| r.idle));
        m.update(UiAction::Click(ids::BTN_COMBO_A.id()));
        assert_eq!(m.active_book().slot(0).unwrap().0, &spell);
        for _ in 0..2 {
            m.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        }
        assert_eq!(m.view().nodes[&ids::BTN_COMBO_B.id()].label, "4 on cast");
        let b = m.active_book();
        m.update(UiAction::Click(ids::BTN_COMBO_MINE.id()));
        assert_eq!(m.combo().unwrap().title, PAIRS[1].title);
        for id in [ids::BTN_COMBO_MINE, ids::BTN_COMBO_NEXT] {
            m.update(UiAction::Click(id.id()));
        }
        assert_eq!(m.active_book(), b);
        let effects = m.update(UiAction::Click(ids::BTN_COMBO_USE.id()));
        assert!(effects.iter().all(|e| matches!(e, UiEffect::Testbox(_))));
        assert!(m.combo().is_none());
        let mut want = edited.clone();
        *want.slot_mut(0).unwrap().0 = b.slot(0).unwrap().0.clone();
        assert_eq!(m.active_book(), want);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), edited);
        assert_eq!(m.lab_book(), &book);
    }

    fn click(m: &mut UiModel, id: ids::FixedId) -> Vec<UiEffect> {
        m.update(UiAction::Click(id.id()))
    }

    fn set(m: &mut UiModel, spec: &str) -> SpellRef {
        let spell = content::starter::recipe(&m.cat.tables, 0, spec).unwrap();
        m.edit_book().spells[0] = spell.clone();
        m.bump_view();
        spell
    }

    /// A book of the player's own whose first spell is saved as `spec`, open in the editor.
    fn saved(spec: &str) -> UiModel {
        let mut m = super::super::tests::workshop();
        let mut book = m.cat.fresh_book();
        book.name = "Mine".into();
        book.spells[0] = content::starter::recipe(&m.cat.tables, 0, spec).unwrap();
        m.load_books(vec![(book, content::ItemLooks::default_templates())]);
        m.forge_discard();
        let mut books = m.codex.entries.iter();
        m.forge.sel = books.position(|e| e.book.name == "Mine").unwrap();
        m.bump_view();
        m
    }

    #[test]
    fn my_spell_starts_with_the_saved_version_beside_the_edited_one() {
        let mut m = saved("ball force_up force_up explosive");
        let old = m.forge_preview().0.spells[0].clone();
        let new = set(
            &mut m,
            "ball force_up force_up force_up explosive force_up force_up",
        );
        let draft = m.forge_preview().0.clone();
        click(&mut m, ids::BTN_CRAFT_COMBOS);
        assert!(m.view().nodes[&ids::BTN_COMBO_MINE.id()].enabled);
        click(&mut m, ids::BTN_COMBO_MINE);
        // Force before or after Explode is the same cast, so this is the only pair.
        assert_eq!(m.combo().unwrap().title, "Spell 1 · 1 / 1");
        assert!(m.combo().unwrap().rule.contains("saved"));
        assert_eq!(m.comparison_spells().unwrap(), &[old.clone(), new.clone()]);
        let v = m.view();
        let [a, b] = [ids::BTN_COMBO_A, ids::BTN_COMBO_B].map(|id| v.nodes[&id.id()].clone());
        assert!(a.label.starts_with("Saved · ") && b.label.starts_with("Editing · ") && b.selected);
        assert!(a.value.unwrap().starts_with("9 pts") && b.value.unwrap().starts_with("15 pts"));
        let chips = |n: &Option<crate::Tooltip>| n.as_ref().unwrap().chips.clone();
        assert!(chips(&a.tooltip).contains(&"Throws up to 630 px/s".into()));
        assert!(chips(&b.tooltip).contains(&"Throws up to 720 px/s (limit)".into()));
        // Keeping B changes nothing, not even Undo.
        assert_eq!(v.nodes[&ids::BTN_COMBO_USE.id()].label, "Keep editing B");
        click(&mut m, ids::BTN_COMBO_USE);
        assert!(m.combo().is_none() && !m.forge.can_undo_clear());
        assert_eq!(m.forge_preview().0, &draft);
        // Taking A back can be undone.
        for id in [
            ids::BTN_CRAFT_COMBOS,
            ids::BTN_COMBO_MINE,
            ids::BTN_COMBO_A,
            ids::BTN_COMBO_USE,
        ] {
            click(&mut m, id);
        }
        assert_eq!(m.forge_preview().0.spells[0], old);
        click(&mut m, ids::BTN_CRAFT_CLEAR_SPELL);
        assert_eq!(m.forge_preview().0, &draft);
    }

    #[test]
    fn without_a_changed_saved_version_my_spell_compares_orders_as_before() {
        for new_book in [false, true] {
            let mut m = saved("ball on_impact gas");
            if new_book {
                m.add_book();
                set(&mut m, "ball on_impact gas");
            }
            click(&mut m, ids::BTN_CRAFT_COMBOS);
            click(&mut m, ids::BTN_COMBO_MINE);
            let pair = m.combo().unwrap();
            assert!(
                pair.rule.starts_with("A keeps your spell"),
                "{new_book}: {}",
                pair.rule
            );
            assert!(!pair.result[0].contains("Saved") && !pair.result[1].contains("Editing"));
        }
        // One rune has no other order, but it has a past.
        let mut m = saved("ball");
        set(&mut m, "line");
        click(&mut m, ids::BTN_CRAFT_COMBOS);
        click(&mut m, ids::BTN_COMBO_MINE);
        assert!(m.combo().unwrap().rule.contains("saved"));
        // Nothing changed and every order is the same cast.
        let mut m = saved("ball warp");
        click(&mut m, ids::BTN_CRAFT_COMBOS);
        let mine = m.view().nodes[&ids::BTN_COMBO_MINE.id()].clone();
        assert!(!mine.enabled && mine.tooltip.unwrap().summary.contains("casts the same"));
    }

    #[test]
    fn orders_that_cast_the_same_are_dropped_and_no_others() {
        let m = super::super::tests::workshop();
        let t = &m.cat.tables;
        let orders = |spec| variations(t, &content::starter::recipe(t, 0, spec).unwrap());
        assert!(orders("ball force_up explosive force_up").is_empty());
        let offers = |spec, other| {
            let other = content::starter::recipe(t, 0, other).unwrap();
            orders(spec).iter().any(|s| {
                let mut same = vec![s.clone()];
                sim::keep_different_casts(t, &other.0, &mut same);
                same.is_empty()
            })
        };
        // The same numbers, but another Ball leaves the fire.
        assert!(offers(
            "ball trail short_fuse ball",
            "ball short_fuse ball trail"
        ));
        // Rain from two Balls or from one: Ada's pair stays.
        assert!(offers(
            "ball airburst split liquid:Acid",
            "ball split airburst liquid:Acid"
        ));
        assert!(!offers(
            "ball force_up explosive",
            "ball explosive force_up"
        ));
    }

    #[test]
    fn escape_preserves_a_partial_draft_and_its_undo() {
        let mut m = create();
        let old = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        let partial = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        assert!(m.combo().is_some());
        assert_eq!(m.key_target("Escape"), Some(ids::BTN_COMBO_BACK.id()));
        assert!(m.key_target("Digit2").is_none());
        let effect = m.update(UiAction::Click(ids::BTN_COMBO_B.id()));
        assert!(effect.contains(&UiEffect::Testbox(TestboxOp::Retry)));
        m.update(UiAction::Key("Escape".to_owned()));
        assert!(m.combo().is_none());
        assert_eq!(m.active_book(), partial);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), old);
    }

    #[test]
    fn taking_an_example_into_a_ready_made_book_changes_one_spell_until_undo() {
        let mut m = create();
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(1).unwrap()));
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        let made = m.active_book();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        m.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
        m.update(UiAction::Click(ids::BTN_COMBO_B.id()));
        let mut want = made.clone();
        *want.slot_mut(6).unwrap().0 = m.active_book().slot(6).unwrap().0.clone();
        assert_ne!(want, made);
        let effects = m.update(UiAction::Click(ids::BTN_COMBO_USE.id()));
        assert!(
            !effects
                .iter()
                .any(|eff| matches!(eff, UiEffect::Storage(_)))
        );
        assert_eq!(m.active_book(), want);
        assert_eq!(m.forge.sel, 1);
        assert!(m.books_on_desk().entries[1].handle.is_some());
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), made);
        assert!(m.books_on_desk().entries[1].handle.is_none());
    }

    #[test]
    fn combo_use_copy_names_the_codex() {
        let mut m = create();
        m.update(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        assert_eq!(
            m.view().nodes[&ids::BTN_COMBO_USE.id()].label,
            "Use A in Ignis · Spell 1"
        );
        m.update(UiAction::Click(ids::BTN_COMBO_B.id()));
        assert_eq!(
            m.view().nodes[&ids::BTN_COMBO_USE.id()].label,
            "Use B in Ignis · Spell 1"
        );
        m.update(UiAction::Click(ids::BTN_COMBO_BACK.id()));

        let mut shared = UiModel::new(Arc::new(Catalog::stub()), 0);
        shared.update(UiAction::TrySpell(
            "#spell=1.triple_cast.spark_bolt.on_impact.lobbed_bomb".into(),
        ));
        assert_eq!(
            shared.view().nodes[&ids::BTN_COMBO_USE.id()].label,
            "Use A in Ignis · Spell 1"
        );
        shared.update(UiAction::Click(ids::BTN_COMBO_MINE.id()));
        assert_eq!(
            shared.view().nodes[&ids::BTN_COMBO_USE.id()].label,
            "Use A in Volta · Spell 1"
        );
    }
}
