//! RON loading: file texts in, [`ContentSet`] / [`Presentation`] out (tech §3). No file I/O:
//! callers hand over the texts ([`Files`]); [`crate::builtin::files`] embeds the shipped ones.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;

use crate::ContentError;
use crate::present::{AudioPatches, Presentation, RenderConsts, Theme};
use crate::schema::ContentSet;

/// Content files by path relative to `content/` (`"materials.ron"`, `"spellbooks/ignis.ron"`).
pub type Files = BTreeMap<String, String>;

/// The sim-facing files, one per [`ContentSet`] field (plus the `spellbooks/` folder).
pub const SIM_FILES: [&str; 10] = [
    "flags.ron",
    "materials.ron",
    "element-families.ron",
    "vapor-forms.json",
    "blasts.ron",
    "statuses.ron",
    "modules.ron",
    "utilities.ron",
    "calamities.ron",
    "sfx.ron",
];

/// The presentation files.
pub const PRESENTATION_FILES: [&str; 3] = ["render.ron", "theme.ron", "audio.ron"];

/// Folder holding one `Spellbook(...)` per `.ron` file.
pub const SPELLBOOK_DIR: &str = "spellbooks/";

fn parse<T: DeserializeOwned>(
    files: &Files,
    file: &str,
    errors: &mut Vec<ContentError>,
) -> Option<T> {
    let Some(text) = files.get(file) else {
        errors.push(ContentError::MissingFile { file: file.into() });
        return None;
    };
    parse_text(file, text, errors)
}

fn parse_text<T: DeserializeOwned>(
    file: &str,
    text: &str,
    errors: &mut Vec<ContentError>,
) -> Option<T> {
    match crate::ron_options().from_str(text) {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(ContentError::Parse {
                file: file.into(),
                message: e.to_string(),
            });
            None
        }
    }
}

/// Parses every sim-facing file. Reports every parse error, not just the first. Does not
/// validate cross-references; [`crate::compile`] does.
pub fn load(files: &Files) -> Result<ContentSet, Vec<ContentError>> {
    let mut e = Vec::new();
    let materials = parse(files, "materials.ron", &mut e);
    let elements = parse(files, "element-families.ron", &mut e);
    let file = "vapor-forms.json";
    let vapors = files
        .get(file)
        .ok_or_else(|| ContentError::MissingFile { file: file.into() })
        .and_then(|src| {
            serde_json::from_str(src).map_err(|err| ContentError::Parse {
                file: file.into(),
                message: err.to_string(),
            })
        })
        .map_err(|err| e.push(err))
        .ok();
    let blasts = parse(files, "blasts.ron", &mut e);
    let statuses = parse(files, "statuses.ron", &mut e);
    let modules = parse(files, "modules.ron", &mut e);
    let utilities = parse(files, "utilities.ron", &mut e);
    let calamities = parse(files, "calamities.ron", &mut e);
    let sfx_classes = parse(files, "sfx.ron", &mut e);
    let flags = parse(files, "flags.ron", &mut e);
    let mut spellbooks = Vec::new();
    for (path, text) in files.range(SPELLBOOK_DIR.to_string()..) {
        if !path.starts_with(SPELLBOOK_DIR) {
            break;
        }
        if path.ends_with(".ron")
            && let Some(b) = parse_text(path, text, &mut e)
        {
            spellbooks.push(b);
        }
    }
    match (
        materials,
        elements,
        vapors,
        blasts,
        statuses,
        modules,
        utilities,
        calamities,
        sfx_classes,
        flags,
    ) {
        (
            Some(materials),
            Some(elements),
            Some(vapors),
            Some(blasts),
            Some(statuses),
            Some(modules),
            Some(utilities),
            Some(calamities),
            Some(sfx_classes),
            Some(flags),
        ) if e.is_empty() => Ok(ContentSet {
            materials,
            elements,
            vapors,
            statuses,
            modules,
            utilities,
            blasts,
            calamities,
            flags,
            sfx_classes,
            spellbooks,
        }),
        _ => Err(e),
    }
}

/// Parses `render.ron`, `theme.ron` and the `patches` of `audio.ron`, and checks that every
/// colour is `#RRGGBB` and every material name in `render.ron` exists in `set`.
pub fn load_presentation(
    files: &Files,
    set: &ContentSet,
) -> Result<Presentation, Vec<ContentError>> {
    let mut e = Vec::new();
    let render: Option<RenderConsts> = parse(files, "render.ron", &mut e);
    let theme: Option<Theme> = parse(files, "theme.ron", &mut e);
    let audio: Option<AudioPatches> = parse(files, "audio.ron", &mut e);
    let (Some(render), Some(theme), Some(audio)) = (render, theme, audio) else {
        return Err(e);
    };
    let bad_color = |file: &str, item: &str, c: &str| ContentError::Invalid {
        file: file.into(),
        item: item.into(),
        message: format!("colour {c:?} is not #RRGGBB"),
    };
    let extra = render
        .wet_sheen_tints
        .iter()
        .map(|(_, c)| c)
        .chain(render.warm_rim.iter().map(|w| &w.tint))
        .chain(
            render
                .backdrop
                .iter()
                .flat_map(|b| [&b.zenith, &b.mid, &b.horizon]),
        )
        .chain(render.juice.iter().flat_map(|j| {
            j.ember_ramp
                .iter()
                .chain(j.number_colors.iter().map(|(_, c)| c))
                .chain([&j.callout_colors.0, &j.callout_colors.1, &j.arc_color])
        }));
    for c in render
        .player_colors
        .iter()
        .chain([&render.rain.color])
        .chain(extra)
    {
        if !crate::compile::is_hex_color(c) {
            e.push(bad_color("render.ron", "player_colors/rain", c));
        }
    }
    let names = render
        .wet_sheen_with
        .iter()
        .chain(render.wet_sheen_tints.iter().map(|(n, _)| n))
        .chain(render.warm_rim.iter().flat_map(|w| &w.with));
    for n in names {
        if !set.materials.iter().any(|m| m.name == n.0) {
            e.push(ContentError::UnknownName {
                file: "render.ron".into(),
                item: "wet_sheen_with/wet_sheen_tints/warm_rim".into(),
                kind: "material",
                name: n.0.clone(),
            });
        }
    }
    for (token, c) in &theme.colors {
        if !crate::compile::is_hex_color(c) {
            e.push(bad_color("theme.ron", token, c));
        }
    }
    for f in &theme.frames {
        for t in [&f.fill, &f.border] {
            if theme.color(t).is_none() {
                e.push(ContentError::UnknownName {
                    file: "theme.ron".into(),
                    item: format!("frame {}", f.name),
                    kind: "colour token",
                    name: t.clone(),
                });
            }
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for p in &audio.patches {
        if !names.insert(p.name.as_str()) {
            e.push(ContentError::Invalid {
                file: "audio.ron".into(),
                item: p.name.clone(),
                message: "duplicate patch name".into(),
            });
        }
        if p.layers.is_empty() {
            e.push(ContentError::Invalid {
                file: "audio.ron".into(),
                item: p.name.clone(),
                message: "patch has no layers".into(),
            });
        }
    }
    if e.is_empty() {
        Ok(Presentation {
            render,
            theme,
            audio,
        })
    } else {
        Err(e)
    }
}
