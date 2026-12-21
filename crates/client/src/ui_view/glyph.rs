//! Original 16px rune drawings by GPT-6.3 Astra, MIT OR Apache-2.0.
//! Emitter and enhancement set by OpenAI GPT-6, MIT OR Apache-2.0.
//! Each pair of digits is one (x,y) on a ten-cell square. A space lifts the pen.
//! The role border and the material stamp are independent of the drawing.
use Role::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Shot,
    Change,
    Fork,
    Link,
}

#[rustfmt::skip]
pub const SIGNS: &[(&str, Role, &str)] = &[
    ("split", Fork, "49454240 4511 4581 011113 618183 304050"),
    ("split_ring", Fork, "324263676847261432 4041 8586 4758 0405 444554"),
    ("carry", Change, "0734428073 508083 295665 084589 01113222"),
    ("warp", Change, "203112173829 7082978979 044443525684 624464"),
    ("sticky", Change, "0171938678281601 2325527323 1878 390959"),
    ("when_near", Link, "042141729468482704 3442534634 4070 2969"),
    ("on_expire", Link, "0171 1989 2123456769 7173452729 363657 4445"),
    ("transmute", Change, "013104 319163 693909 973969 2143442121 6574876965"),
    ("shatter", Change, "040232545197 322411 527191 455929 629486 1908"),
    ("proximity", Change, "136122 718293 1928 8887 2443366424 4545 0989"),
    ("straight", Change, "1393 1696 719373 0424 0929"),
    ("lob", Change, "08142341527499 778999 4344"),
    ("weightless", Change, "0936454333719072573946 2080 0525"),
    ("repulsion", Change, "374556654736 02320224 608183 280858 689698"),
    ("pulse", Link, "0191 0595 0989 2426 5456 8486"),
    ("force_up", Change, "013405 417445 629476 1819 3643"),
    ("power_up", Change, "090559957345416172 2161 4144 4858"),
    ("ball", Shot, "231363838668381623 3342 5655 0525"),
    ("line", Shot, "0494 629467 0211 0718 0585"),
    ("gas", Shot, "2949698786635443311124 3847463534 0969"),
    ("brush", Shot, "0770831807 4556 2849698786"),
    ("liquid", Shot, "4016352758777640 465765 8999 0818"),
    ("dig", Change, "0118448111 4272 913893 2723"),
    ("create_terrain", Change, "0979870719 1827 4729 6759 4151 3153 4044 2262"),
    ("element", Change, "4004599440 3256 4475 1334 0545"),
    ("explosive", Change, "402423043539568587647140 8492 0918"),
    ("trail", Change, "5281937552 2545 0747 1929"),
    ("bounce", Change, "02184681 728192 0979 3947"),
    ("miasma", Change, "142161758668281714 2434 5364 3757 8998"),
    ("aether", Change, "3849214061726838 4245 265869 0979"),
    ("brine", Change, "104770 05376595 284969 5073"),
    ("steam", Change, "190764849719 26342311 64546371 374635"),
    ("lightning", Change, "6004342995546060 2131 7484"),
    ("black_hole", Change, "4151839587491704234163 3454755828 8292"),
    ("volcano", Change, "0833578808 264566 4143 1122 7162 0404 8484"),
    ("range_up", Change, "0494 628467 022042 496949"),
    ("size_up", Change, "01310104 619194 071838 889558 34565534"),
    ("duration_up", Change, "11812888782111 436557 6064 4282"),
    ("cooldown_up", Change, "0521618597682816 444153 0242 2024"),
    ("spark_bolt", Shot, "0927315471906373453527 5282 7274 5848"),
    ("canister", Shot, "217182876928171221 1373 1777 4554"),
    ("lobbed_bomb", Shot, "2464674929070624 445272 8081 8292 8394 1635"),
    ("flask", Shot, "3060 4143231718798786635150 2575 3646"),
    ("material_brush", Shot, "087192831809 2435 3647 0718 2839"),
    ("lightning_arc", Shot, "60245439835060"),
    ("ricochet_saw", Shot, "41211303460939387998866393815041 3445544334"),
    ("tunnel_drill", Shot, "11189411 3137 5156 7175"),
    ("rune_mine", Shot, "226677272232727722 4042 4749 0424 7494 4455"),
    ("on_impact", Link, "0454 325436 7178 8091 8392 8697"),
    ("timed_fuse", Link, "1181 1888 2171724627287877522221 374767"),
    ("airburst", Link, "081433527489 5051 415261 2534 7485 4547"),
    ("triple_cast", Fork, "494645 4540 4502 4592 0204 9294"),
    ("bouncy", Change, "061321314345576341718395 0989"),
    ("heavy_mortar", Change, "317173836718133331 1666 4246 2989"),
    ("knockback_surge", Change, "013405 316438 619468 0515"),
    ("material_trail", Change, "527193755352 6163 2434 0636 1929 5848"),
    ("cryo", Change, "4048 0484 1177 1771 3151 3757"),
    ("digging_aura", Change, "132143634628 0838286978 9298"),
    ("homing_drift", Change, "082445846394 4161818375 43456583"),
    ("cluster_nova", Fork, "4945 4511 4540 4581 4505 4595 0211 7081"),
    ("cataclysm_charge", Change, "40142867946040 33347367 4648"),
    ("abyssal_homing", Change, "04127194881704 3452654734 4545"),
    ("brimstone_wake", Change, "09264738292142708072748859 0614 284566"),
    ("meteor_orb", Shot, "133315082959374315 4160 7254 9476"),
    ("alchemical_deluge", Shot, "00113040517190 1325 8395 4356683843 1818"),
    ("short_fuse", Link, "316172866928161331 414462 8081 8293"),
    ("rail_lens", Change, "0595 3151727859381331 2636 7686"),
    ("twin_fork", Fork, "494511 455581 131131 618183"),
    ("float_rune", Change, "08172551918063544352 2435 0555 285868"),
    ("abyssal_drill", Shot, "0494 11242341617491 182637487688"),
    ("starburst_ring", Fork, "4445555444 4041 1287 7218 0494 4749"),
    ("on_bounce", Link, "0213477292 738292 0989 5759"),
    ("phase_step", Change, "30010939 60919969 2494 729476"),
    ("boomerang", Change, "0814286170939556370808 3664"),
    ("transmute_orb", Shot, "226281876929171222 1535 4527 6577 5456 7270"),
    ("vortex_core", Change, "694929071422617283866736344454"),
    ("shed_echo", Change, "0474 527476 2728 5758 8788 0939"),
    ("runic_bridge", Shot, "0292 1319 8389 18346488 3432 6462"),
    ("earth_pillar", Shot, "0909 1979 27257277 4650 326352 34425062"),
    ("boulder_drop", Shot, "2171827535161221 4252 4649 274967"),
    ("worldforge_monolith", Shot, "2923527319 5259 2272 3949 6071"),
    ("burrow_mole", Change, "011434617286 284564 0426 0999"),
    ("carving_lance", Shot, "09353290575609 1739 6482"),
    ("acid_geyser", Shot, "094969 49231506 49517286 4149 0304 8081"),
    ("obliteration_beam", Shot, "0494 0595 2171 2878 1267 1752"),
    ("crumble_wave", Shot, "051323363171738596 2637 5767 0879"),
    ("fault_cleaver", Shot, "0424435292 5053346649 7393"),
    ("tectonic_quake", Shot, "0424324750717594 1819 7778 0393"),
    ("singularity_collapse", Shot, "001122 9072 0927 9977 342445655334 4445"),
    ("bastion_dome", Shot, "081432617388 0898 26356576 4244"),
    ("petrify_wave", Shot, "013405 416448 717991918271 7484"),
    ("runic_painter", Shot, "095871928409 3546 1839 5878"),
    ("world_brush", Shot, "1020718296171410 2474 2629 4649 6669 1727"),
    ("miasma_vent", Shot, "172544537487 1838577897 44324062"),
    ("brine_sinker", Shot, "1333537393 25456585 375777 5255"),
    ("aether_plume", Shot, "5852 245184 1635547596 285688"),
    ("tempest_burst", Shot, "0523528395 16447694 4248 2585 6281"),
];

// Five-bit rows. Even in monochrome, liquid waves, angular mineral facets,
// bubbles, droplets, spores, and sharp energy marks remain distinguishable.
#[rustfmt::skip]
pub const STAMPS: &[(&str, u32, [u8; 5])] = &[
    ("Fire",0xff8648,[4,6,21,27,14]), ("Lava",0xff5537,[10,21,21,0,31]),
    ("Water",0x62caff,[0,9,22,9,22]), ("Oil",0xd69cff,[4,4,14,19,14]),
    ("Acid",0xd2ef58,[2,8,1,21,14]), ("Slime",0x93eb7f,[0,14,27,31,17]),
    ("Stone",0xced3df,[14,17,31,21,31]), ("Metal",0xe9f5ff,[31,4,4,4,31]),
    ("Crystal",0xbda3ff,[4,10,21,10,4]), ("Ice",0x76faff,[21,14,31,14,21]),
    ("Snow",0xecfffe,[4,17,4,17,4]), ("Wood",0xe9b26d,[4,14,31,4,4]),
    ("Sand",0xffd488,[0,4,14,27,31]), ("Dirt",0xbd8458,[0,10,21,31,14]),
    ("Gunpowder",0xffbf56,[21,10,27,10,21]), ("Brimstone",0xff784f,[4,14,17,14,31]),
    ("ArcaneFlux",0xff9efa,[4,14,27,14,4]), ("HexOoze",0xca8fff,[17,14,21,14,17]),
    ("BouncyShroom",0xff90ab,[14,31,21,4,14]), ("ToxicGas",0xb5db62,[2,5,10,20,8]),
    ("Lightning",0xffea67,[6,12,31,6,12]),
    ("Electricity",0xffea67,[3,6,30,12,8]),
];

pub fn pixels(role: Role, path: &str, stamp: Option<&str>) -> Vec<u8> {
    let (border, colour) = match role {
        Shot => ("1d1211b1 b1f7f8be1e1d 27", 0x55ddd2),
        Change => ("03112140 0c1e3f c0e1f3 cfeefc", 0xd3a7fe),
        Fork => ("040040 b0f0f4 0b3e5e fbcEae 5faf", 0xff9d67),
        Link => ("10e0 11e1 1eee 1fef 021425 0d1b2a f2e4d5 fdebda", 0xffdc71),
    };
    let mut px = vec![0; 16 * 16 * 4];
    let mut put = |x: i32, y: i32, c: u32| {
        if (0..16).contains(&x) && (0..16).contains(&y) {
            let i = (y * 16 + x) as usize * 4;
            px[i..i + 4].copy_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
        }
    };
    for y in 1..15 {
        for x in 1..15 {
            put(x, y, 0x111b2a);
        }
    }
    for (lines, offset, ink) in [(border, 0, colour), (path, 3, 0xfff4d4)] {
        for stroke in lines.split_whitespace() {
            let mut last = None;
            for xy in stroke.as_bytes().chunks_exact(2) {
                let point = |b: u8| (b as char).to_digit(16).unwrap_or(0) as i32 + offset;
                let (x, y) = (point(xy[0]), point(xy[1]));
                let (a, b) = last.unwrap_or((x, y));
                let n = (x - a).abs().max((y - b).abs()).max(1);
                for k in 0..=n {
                    put(
                        (a * (n - k) + x * k + n / 2) / n,
                        (b * (n - k) + y * k + n / 2) / n,
                        ink,
                    );
                }
                last = Some((x, y));
            }
        }
    }
    if let Some((_, c, rows)) = STAMPS.iter().find(|(id, _, _)| Some(*id) == stamp) {
        for y in 9..16 {
            for x in 9..16 {
                put(x, y, 0x09111d);
            }
        }
        for (y, row) in rows.iter().enumerate() {
            for x in 0..5 {
                if row & (16 >> x) != 0 {
                    put(10 + x, 10 + y as i32, *c);
                }
            }
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::tables::{ModuleKind, StatMod};
    #[test]
    fn every_shipped_rune_and_binding_has_a_readable_sign() {
        let cat = crate::play::real_catalog();
        assert_eq!(
            cat.tables
                .modules
                .iter()
                .filter(|m| m.id != "stamp_row")
                .count(),
            SIGNS.len()
        );
        let mut drawings = std::collections::BTreeSet::new();
        for m in cat.tables.modules.iter().filter(|m| m.id != "stamp_row") {
            let &(_, role, path) = SIGNS
                .iter()
                .find(|s| s.0 == m.id)
                .unwrap_or_else(|| panic!("missing {}", m.id));
            let expected = match m.kind {
                ModuleKind::Trigger(_) => Link,
                ModuleKind::Delivery(_) => Shot,
                ModuleKind::Modifier if m.mods.iter().any(|p| matches!(p, StatMod::Copies(_))) => {
                    Fork
                }
                ModuleKind::Modifier => Change,
            };
            assert_eq!(role, expected, "{}", m.id);
            assert!(
                path.split_whitespace()
                    .all(|p| p.len().is_multiple_of(2) && p.bytes().all(|d| d.is_ascii_digit()))
            );
            let shape = |stamp| {
                pixels(role, path, stamp)
                    .chunks_exact(4)
                    .map(|p| p[0] == 255 && p[1] == 244 && p[2] == 212)
                    .collect::<Vec<_>>()
            };
            assert!(drawings.insert(shape(None)), "duplicate drawing {}", m.id);
            for id in &m.materials {
                let mat = &cat.tables.mat(*id).unwrap().name;
                assert!(STAMPS.iter().any(|s| s.0 == mat), "missing stamp {mat}");
                assert!(
                    shape(Some(mat)).iter().filter(|&&b| b).count() >= 5,
                    "obscured {}",
                    m.id
                );
            }
        }
        assert_eq!(
            STAMPS
                .iter()
                .map(|s| s.2)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            STAMPS.len()
        );
    }
}
