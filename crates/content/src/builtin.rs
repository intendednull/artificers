//! The shipped `content/` files, embedded at build time so the wasm client, the harness and tests
//! need no file access. Native hot reload reads the same paths from disk into a [`Files`].

use crate::load::Files;

macro_rules! embed {
    ($($path:literal),* $(,)?) => {
        [$(($path, include_str!(concat!("../../../content/", $path)))),*]
    };
}

const FILES: [(&str, &str); 15] = embed![
    "flags.ron",
    "materials.ron",
    "reactions.ron",
    "blasts.ron",
    "statuses.ron",
    "modules.ron",
    "utilities.ron",
    "calamities.ron",
    "sfx.ron",
    "render.ron",
    "theme.ron",
    "audio.ron",
    "spellbooks/ignis.ron",
    "spellbooks/vial.ron",
    "spellbooks/volta.ron",
];

/// Every shipped content file, by path relative to `content/`.
pub fn files() -> Files {
    FILES
        .iter()
        .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
        .collect()
}
