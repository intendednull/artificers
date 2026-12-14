//! Original Wardrobe pixel art by GPT-6.3 Astra, MIT OR Apache-2.0.
//! Each source pixel is editable in the same four layers as a player's art.
//! Map the symbols in order to transparency and the frozen 24-colour palette.
//! The bright pair at (7, 7) and (10, 7) leaves room for status eyes.

const INK: &[u8; 25] = b".#sdmAPWbgBLlrapoYfhCunVv";

struct Outfit {
    hat: [&'static [u8; 16]; 10],
    robe: [&'static [u8; 12]; 12],
    focus: [&'static [u8; 10]; 4],
    crest: [&'static [u8; 6]; 6],
}

fn pixels<const W: usize, const H: usize>(rows: &[&[u8; W]; H]) -> Vec<u8> {
    rows.iter()
        .flat_map(|row| row.iter())
        .map(|c| {
            let index = INK.iter().position(|s| s == c);
            debug_assert!(index.is_some(), "unmapped outfit pixel {c}");
            index.unwrap_or(0) as u8
        })
        .collect()
}

pub(super) fn layers(i: u8) -> [Vec<u8>; 4] {
    let p = &OUTFITS[usize::from(i) % OUTFITS.len()];
    // Carve an individual crest into a solid slab. Keep the same 12×14 mask.
    let mut stone = pixels(&STONE);
    for (i, index) in pixels(&p.crest).into_iter().enumerate() {
        if index != 0 {
            stone[(i / 6 + 3) * 12 + i % 6 + 3] = index;
        }
    }
    [pixels(&p.hat), pixels(&p.robe), pixels(&p.focus), stone]
}

const STONE: [&[u8; 12]; 14] = [
    b"smmAPAPPAmms",
    b"mAgmAAAAmgAm",
    b"mgbddddddbgd",
    b"Am#ssssss#md",
    b"Am#ssssss#md",
    b"mm#ssssss#md",
    b"Am#ssssss#md",
    b"mm#ssssss#md",
    b"mm#ssssss#md",
    b"mbddddddddbd",
    b"dmggbbbbggmd",
    b"ddmddmmddmdd",
    b"mAAAmmmmAmmm",
    b"sdddssssddds",
];

const OUTFITS: [Outfit; 4] = [
    // Wayfarer
    Outfit {
        hat: [
            b".....bbg........",
            b"..bggBdBbb......",
            b".Bb..#uundb.....",
            b"....#CuunnB.....",
            b"...#nuunnndB....",
            b"..bgYYgYgYbBb...",
            b".gPbBBBBrorBBbg.",
            b"BbbBd##Y##Y##Bbb",
            b"...#nn######B#..",
            b"....bCuCCubb....",
        ],
        robe: [
            b"..#uCCnn#...",
            b".#uunnCgun#.",
            b".bCngbgunCb.",
            b"bgub#bg#nubB",
            b"BuubBgbdubYg",
            b"#ndn#bg#n#..",
            b".nnBbgYbb#..",
            b".unn#gg#u#..",
            b"#Cuunb#nuu#.",
            b"bugunnnnbCb.",
            b"B#bYbbbgB##b",
            b".#ss#..#ds#.",
        ],
        focus: [b"......bbg.", b".bbBYbY#Yb", b"bbBBbgWYg.", b"......bg.."],
        crest: [
            b"..YY..", b".bYYb.", b".Y##Y.", b"Y#YY#Y", b".bYYb.", b"..bb..",
        ],
    },
    // Scribe
    Outfit {
        hat: [
            b".PWW............",
            b"..APPW..........",
            b"...AAPA.uuu.....",
            b"....AP.bCCCun...",
            b"...bggYgYggbg...",
            b"..#unuuunnuug...",
            b"...bgBBbgPggg...",
            b"...nb##C##C#b...",
            b"..nnbAAPPWWu#...",
            b"...nPAmPWWgb....",
        ],
        robe: [
            b"...nnd##d...",
            b"..gPWPWPPb..",
            b".bAWPCPWAub.",
            b"bgAAungPggbg",
            b"AnunbgugPugY",
            b"#nnggCb#bv..",
            b".unCuPgun#..",
            b".uuubgWgn#..",
            b".nubgPAPbu#.",
            b".bCgPW#Pgun.",
            b".gPWA#.bPCb.",
            b"#sdd#..#ds#.",
        ],
        focus: [b"......bgg.", b"...bbAPPCb", b"bbbgYbWCub", b"......bgb."],
        crest: [
            b".P..P.", b".PCWP.", b"P.CC.P", b".PCCP.", b"..CC..", b"..PP..",
        ],
    },
    // Forger
    Outfit {
        hat: [
            b"..b.........b...",
            b"..gB...Yo...Bg..",
            b"..bg..oYo..gb...",
            b"...gBBgogBBg....",
            b"..bYbbgYgbbYb...",
            b"..bBBAmmAABbb...",
            b"..BBLLLBLLBbB...",
            b"..Br###W##W#B...",
            b"...#bm#m#m#Bb...",
            b"....#bmmmgb#....",
        ],
        robe: [
            b"..bd#BBBdb..",
            b".bgYrbBgYgb.",
            b"gPbrrooggbPb",
            b"bBrLBbYbBLbg",
            b"BrrsBoYobbYY",
            b"#BsbbgYgb#b.",
            b".rs#bgbb#r#.",
            b".bor#BB#rob.",
            b"#rrbBLLBbr#.",
            b".AgbooYoobA.",
            b".#bBggggBb#.",
            b".#mm#..#mm#.",
        ],
        focus: [b".....bAb..", b".bbgYYYogo", b"bbBBbmoYbg", b".....bgb.."],
        crest: [
            b".b..b.", b".oYYo.", b".Y##Y.", b"oYoYoY", b".YYYo.", b"..oo..",
        ],
    },
    // Seer
    Outfit {
        hat: [
            b"...V........V...",
            b"..V....C.....V..",
            b"..P...VWV....P..",
            b"..Vv...V....vV..",
            b"...VvbgYgbbvV...",
            b"...pVvVPVvvVp...",
            b"....VgVgbggP....",
            b"....v##W#gWb....",
            b"...avv###bgBb...",
            b"..vVbbgogbVpv...",
        ],
        robe: [
            b"..#aav##vaa.",
            b"..VpgbVbgpV.",
            b".vVavYorvbv.",
            b".PvavvrvvvPV",
            b"VvaaavVagpbC",
            b".vvpvbVvab..",
            b".VpaabCPvaV.",
            b"..aavbVbvv..",
            b".vvpVvavpav.",
            b"vpaVv#vavpV.",
            b"VvaP#..vaavV",
            b"..#v....#v..",
        ],
        focus: [b"......V.V.", b"..bggV.C.V", b"bbVPbbV.V.", b"......bgb."],
        crest: [
            b"..VV..", b".V##V.", b"V.CC.V", b"V.CC.V", b".V##V.", b"..VV..",
        ],
    },
];
