//! Client launch options.
//!
//! The web reads them from the URL query (`?scene=storm&bench=1`); native from `--key value`
//! arguments (`client --headless --bench`). A bare key means `1`.
//!
//! | Key | Values | Default |
//! | :--- | :--- | :--- |
//! | `scene` | a starter map (`drowned_apothecary`, `gallows_bridges`), `cavern`, `storm`, `flat`, `synthetic-{low,high,max}` (see [`crate::scene::Scene`]) | `drowned_apothecary` |
//! | `seed` | match seed | `1` |
//! | `upload` | `auto`, `rects`, `full`, `none` | `auto` |
//! | `shading` | `0`, `1`: UA §1.3 auto-shading | `1` |
//! | `backdrop` | `0`, `1`: parallax backdrop behind Air | `1` |
//! | `intscale` | `0`, `1`: integer pixel scaling (Settings toggle, UA §3.9) | `1` |
//! | `zoom` | initial zoom, `1`–`3` | `1` |
//! | `input` | `0`, `1`: feed local keyboard/mouse into the local `Sim` | `1` |
//! | `bench` | `1`: cycle the benchmark scenarios, one `BENCH` line each | off |
//! | `secs` | measured seconds per scenario or report (after 1 s warm-up) | `3` |
//! | `headless` | native only: no window, render offscreen, wait for the GPU each frame | off |
//! | `screenshot` | native headless only: PNG path | none |
//! | `shot_at` | seconds before the screenshot | `2` |
//! | `cast_at` | seconds: queue a full-ish cast of wand 1 for the active seat (headless shots) | none |
//! | `aim_deg` | aim for `cast_at`, degrees (0 right, 90 up) | `45` |

use bevy::prelude::*;

use crate::scene::Scene;
use crate::world_render::UploadMode;

#[derive(Resource, Clone, Debug)]
pub struct Config {
    pub scene: Scene,
    pub seed: u64,
    pub upload: UploadMode,
    pub shading: bool,
    pub backdrop: bool,
    pub int_scale: bool,
    pub zoom: f32,
    pub local_input: bool,
    pub bench: bool,
    pub secs: f32,
    pub headless: bool,
    pub screenshot: Option<String>,
    pub shot_at: f32,
    pub cast_at: Option<f32>,
    pub aim_deg: f32,
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config {
            scene: Scene::Starter(0),
            seed: 1,
            upload: UploadMode::Auto,
            shading: true,
            backdrop: true,
            int_scale: true,
            zoom: 1.0,
            local_input: true,
            bench: false,
            secs: 3.0,
            headless: false,
            screenshot: None,
            shot_at: 2.0,
            cast_at: None,
            aim_deg: 45.0,
        };
        let on = |v: &str| v != "0";
        for (k, v) in options() {
            match k.as_str() {
                "scene" => c.scene = Scene::parse(&v).unwrap_or(c.scene),
                "seed" => c.seed = v.parse().unwrap_or(c.seed),
                "upload" => c.upload = UploadMode::parse(&v).unwrap_or(c.upload),
                "shading" => c.shading = on(&v),
                "backdrop" => c.backdrop = on(&v),
                "intscale" => c.int_scale = on(&v),
                "zoom" => c.zoom = v.parse::<f32>().unwrap_or(c.zoom).clamp(1.0, 3.0),
                "input" => c.local_input = on(&v),
                "bench" => c.bench = on(&v),
                "secs" => c.secs = v.parse().unwrap_or(c.secs),
                "headless" => c.headless = on(&v),
                "screenshot" => c.screenshot = Some(v),
                "shot_at" => c.shot_at = v.parse().unwrap_or(c.shot_at),
                "cast_at" => c.cast_at = v.parse().ok(),
                "aim_deg" => c.aim_deg = v.parse().unwrap_or(c.aim_deg),
                _ => warn!("unknown option {k}={v}"),
            }
        }
        c
    }
}

#[cfg(target_arch = "wasm32")]
fn options() -> Vec<(String, String)> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = "export function query() { return window.location.search; }")]
    extern "C" {
        fn query() -> String;
    }
    query()
        .trim_start_matches('?')
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (kv.to_string(), "1".to_string()),
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn options() -> Vec<(String, String)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let Some(k) = args[i].strip_prefix("--") else {
            i += 1;
            continue;
        };
        match args.get(i + 1).filter(|v| !v.starts_with("--")) {
            Some(v) => {
                out.push((k.to_string(), v.clone()));
                i += 2;
            }
            None => {
                out.push((k.to_string(), "1".to_string()));
                i += 1;
            }
        }
    }
    out
}
