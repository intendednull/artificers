//! Version 1 is a sidecar of a specific shipped level. No map import or
//! network message can supply a declaration.
use crate::{ContentError, LevelData};
use serde::Deserialize;
use sim::{BlobHash, MatId, Phase, Tables, pieces::*};
use std::sync::OnceLock;

const SOURCES: &[(&str, &str)] = include!("../../../content/levels/pieces.rs");

type Maps = Vec<(LevelData, BlobHash)>;
fn maps() -> Result<&'static Maps, &'static str> {
    static MAPS: OnceLock<Result<Maps, &'static str>> = OnceLock::new();
    MAPS.get_or_init(|| {
        SOURCES
            .iter()
            .map(|(name, _)| {
                let (_, png) = crate::builtin::LEVELS
                    .iter()
                    .find(|(id, _)| id == name)
                    .ok_or("missing level")?;
                let data = LevelData::from_png(png).map_err(|_| "bad level PNG")?;
                let key = data.blob_hash().map_err(|_| "bad level blob")?;
                Ok((data, key))
            })
            .collect()
    })
    .as_ref()
    .map_err(|e| *e)
}

/// Compare all metadata, spawns and cells, even for maps built directly
/// by a harness. The hash stored in the tables is of the canonical blob.
pub(super) fn key(level: &LevelData) -> Option<BlobHash> {
    maps()
        .ok()?
        .iter()
        .find_map(|(data, hash)| (level == data).then_some(*hash))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    pieces: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    mask: Shape,
    supports: Vec<Strip>,
    cargo: String,
    fragile: bool,
    #[serde(default)]
    inlays: bool,
    #[serde(default)]
    bell: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shape {
    at: [u16; 2],
    rows: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Strip {
    at: [u16; 2],
    rows: Vec<String>,
    anchor: Edge,
}

pub(super) fn compile(t: &Tables) -> Result<Vec<Set>, Vec<ContentError>> {
    let error = |name: &str, message: String| {
        vec![ContentError::Invalid {
            file: format!("levels/{name}.pieces.json"),
            item: "pieces".into(),
            message,
        }]
    };
    let maps = maps().map_err(|e| error("shipped", e.into()))?;
    SOURCES
        .iter()
        .zip(maps)
        .map(|((name, text), (level, hash))| {
            parse(t, level, *hash, text).map_err(|why| error(name, why))
        })
        .collect()
}

fn parse(t: &Tables, level: &LevelData, key: BlobHash, text: &str) -> Result<Set, String> {
    let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.version != 1 || !(1..=MAX_PIECES).contains(&file.pieces.len()) {
        return Err("unsupported version or piece count".into());
    }
    let mut occupied = std::collections::BTreeSet::new();
    let mut moving = MAX_MOVING_CELLS;
    let mut strips = MAX_SUPPORT_CELLS;
    let mut pieces = Vec::new();
    for entry in file.pieces {
        let bad = |why: &str| format!("{}: {why}", entry.name);
        let mut mask = |Shape { at: [x, y], rows }: Shape,
                        cargo: &str,
                        support: bool|
         -> Result<(Mask, Vec<bool>), String> {
            let w = rows.first().map_or(0, String::len);
            let h = rows.len();
            let side = 1..=usize::from(MAX_SIDE);
            if !side.contains(&w)
                || !side.contains(&h)
                || rows.iter().any(|r| r.len() != w)
                || usize::from(x) + w > usize::from(level.w)
                || usize::from(y) + h > usize::from(level.h)
            {
                return Err(bad("invalid mask dimensions"));
            }
            // Strips use dense indices. Body sweeps use only occupied cells.
            if support {
                strips = strips
                    .checked_sub(w * h)
                    .ok_or_else(|| bad("strip budget exceeded"))?;
            } else {
                let n = rows
                    .iter()
                    .flat_map(|r| r.bytes())
                    .filter(|&b| b != b'.')
                    .count();
                moving = moving
                    .checked_sub(n)
                    .ok_or_else(|| bad("mask budget exceeded"))?;
            }
            let mut m = Mask {
                x,
                y,
                w: w as u16,
                h: h as u16,
                cells: Vec::with_capacity(w * h),
            };
            let mut frame = Vec::new();
            let mut used = std::collections::BTreeSet::new();
            for (i, c) in rows.iter().flat_map(|r| r.bytes()).enumerate() {
                if c == b'.' {
                    m.cells.push(MatId::AIR);
                    continue;
                }
                let (px, py) = m.position(i);
                if !occupied.insert((px, py)) {
                    return Err(bad("overlapping masks"));
                }
                if level.meta.spawns.iter().any(|&[sx, sy]| {
                    (sx.saturating_sub(8)..sx.saturating_add(8)).contains(&px)
                        && py <= sy.saturating_add(1)
                        && py.saturating_add(21) >= sy
                }) {
                    return Err(bad("mask touches a spawn"));
                }
                let mat = level.cells[usize::from(py) * usize::from(level.w) + usize::from(px)];
                let props = t.mat(mat).ok_or_else(|| bad("unknown material"))?;
                if props.glyph != c {
                    return Err(bad("mask and level disagree"));
                }
                if cargo.as_bytes().contains(&c) {
                    if !matches!(props.phase, Phase::Liquid | Phase::Powder) {
                        return Err(bad("invalid cargo"));
                    }
                    used.insert(c);
                } else if props.phase == Phase::Solid && props.rubble.is_some() {
                    frame.push(i);
                } else {
                    return Err(bad("expected breakable frame or declared cargo"));
                }
                m.cells.push(mat);
            }
            if used.len() != cargo.len() {
                return Err(bad("missing or duplicate cargo"));
            }
            let mut todo = vec![*frame.first().ok_or_else(|| bad("empty frame"))?];
            let mut seen = vec![false; w * h];
            while let Some(i) = todo.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                for (px, py) in m.neighbours(i) {
                    if let Some(j) = m.at(px, py)
                        && t.mat(m.cells[j]).is_some_and(|p| p.phase == Phase::Solid)
                    {
                        todo.push(j);
                    }
                }
            }
            for &i in &frame {
                if !seen[i]
                    && (support
                        || !entry.inlays
                        || m.neighbours(i)
                            .any(|(x, y)| m.at(x, y).is_none_or(|j| m.cells[j] == MatId::AIR)))
                {
                    return Err(bad("disconnected frame"));
                }
            }
            Ok((m, seen))
        };
        let (body, frame) = mask(entry.mask, &entry.cargo, false)?;
        if !(1..=4).contains(&entry.supports.len()) {
            return Err(bad("invalid support count"));
        }
        let mut supports = Vec::new();
        for Strip { at, rows, anchor } in entry.supports {
            let (strip, _) = mask(Shape { at, rows }, "", true)?;
            let mut joints = vec![];
            let mut anchored = false;
            for (i, &m) in strip.cells.iter().enumerate() {
                if m == MatId::AIR {
                    continue;
                }
                anchored |= strip.on_edge(i, anchor);
                for (px, py) in strip.neighbours(i) {
                    if let Some(j) = body.at(px, py)
                        && frame[j]
                    {
                        joints.push((i as u16, j as u16));
                    }
                }
            }
            if !anchored || joints.is_empty() {
                return Err(bad("missing anchor or joint"));
            }
            supports.push(Support {
                strip,
                anchor,
                joints,
            });
        }
        let occupied = body
            .cells
            .iter()
            .enumerate()
            .filter_map(|(i, &m)| (m != MatId::AIR).then_some(i as u16))
            .collect();
        pieces.push(Piece {
            occupied,
            frame,
            bell: entry.bell,
            body,
            supports,
            fragile: entry.fragile,
        });
    }
    Ok(Set {
        level: key,
        size: (level.w, level.h),
        pieces,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn declarations_reject_overlap_bad_anchors_wrong_cargo_and_version() {
        let t = crate::compile(&crate::load(&crate::builtin::files()).unwrap()).unwrap();
        let (map, key) = &maps().unwrap()[0];
        let original: serde_json::Value = serde_json::from_str(SOURCES[0].1).unwrap();
        let rejects =
            |file: &serde_json::Value| assert!(parse(&t, map, *key, &file.to_string()).is_err());
        let mut wrong = original.clone();
        wrong["version"] = json!(2);
        rejects(&wrong);
        let mut overlap = original.clone();
        overlap["pieces"][2] = original["pieces"][1].clone();
        rejects(&overlap);
        for (field, v) in [
            ("cargo", json!("w")),
            ("supports", json!([])),
            ("mask", json!({"at":[65535,0],"rows":["w"]})),
            ("mask", json!({"at":[240,76],"rows":["w.w"]})),
            ("mask", json!({"at":[240,76],"rows":["w".repeat(129)]})),
            (
                "supports",
                json!([{"at":[91,75],"rows":["ww"],"anchor":"top"}]),
            ),
        ] {
            let mut file = original.clone();
            file["pieces"][0][field] = v;
            rejects(&file);
        }
        let mut too_many = original.clone();
        too_many["pieces"] = json!(vec![original["pieces"][0].clone(); MAX_PIECES + 1]);
        rejects(&too_many);
    }
}
