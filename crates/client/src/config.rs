//! Client launch options.
//!
//! The web reads them from the URL query (`?scene=storm&bench=1`); native from `--key value`
//! arguments (`client --headless --bench`). A bare key means `1`.
//!
//! | Key | Values | Default |
//! | :--- | :--- | :--- |
//! | `scene` | a starter map (`drowned_apothecary`, `gallows_bridges`), `cavern`, `storm`, `flat`, `synthetic-{low,high,max}` (see [`crate::scene::Scene`]) | `drowned_apothecary` |
//! | `seed` | match seed | `1` |
//! | `bot_books` | `fixed`: a bot brings the starter book of its seat number, for walks and benchmarks | a random one |
//! | `p2p_host` | `1`: Create Room offers hosting without a server, for the walk that tests it | off |
//! | `upload` | `auto`, `rects`, `full`, `none` | `auto` |
//! | `shading` | `0`, `1`: UA §1.3 auto-shading | `1` |
//! | `backdrop` | `0`, `1`: parallax backdrop behind Air | `1` |
//! | `intscale` | `0`, `1`: integer pixel scaling (Settings toggle, UA §3.9) | `1` |
//! | `zoom` | initial zoom, `1`–`3` | `1` |
//! | `input` | `0`, `1`: feed local keyboard/mouse into the local `Sim` | `1` |
//! | `timescale` | `1`–`16`: local/sandbox fast-forward multiplier (always `1` online) | `1` |
//! | `bench` | `1`: cycle the benchmark scenarios, one `BENCH` line each | off |
//! | `bench_scene` | run only this `scene` in `bench=1` (e.g. `storm`), for profiling one map | all four |
//! | `secs` | measured seconds per scenario or report (after 1 s warm-up) | `3` |
//! | `headless` | native only: no window, render offscreen, wait for the GPU each frame | off |
//! | `no-audio` | native only: silent mode — do not add the audio output plugin or open a device | off |
//! | `screenshot` | native headless only: PNG path | none |
//! | `shot_at` | seconds before the screenshot | `2` |
//! | `cast_at` | seconds: queue a full-ish cast of spell 1 for the active seat (headless shots) | none |
//! | `aim_deg` | aim for `cast_at`, degrees (0 right, 90 up) | `45` |
//! | `cast_spell` | spell slot `0`–`3` for `cast_at` | `0` |
//! | `fx` | `0`: every C3 effect off (the C2 picture, for QA and low-end machines) | `1` |
//! | `light` | `0`, `1`: emissive light + bloom pass (C3) | `1` |
//! | `rain` | `0`, `1`: skyline-masked noir rain | `1` |
//! | `vignette` | `0`, `1`: corner vignette | `1` |
//! | `grain` | `0`, `1`: film grain (the Settings grain toggle) | `1` |
//! | `juice` | `0`, `1`: particles, damage numbers, callouts, retreat countdown | `1` |
//! | `shake` | `0`, `50`, `100` (percent; `1` = 100): trauma screen shake (motion setting) | `100` |
//! | `hitstop` | `0`, `1`: 25–45 ms render-side hitstop on heavy hits | `1` |
//! | `flash` | `0`: reduced flash (caps explosion/lightning light, a11y) | `1` |
//! | `perf` | `1`: on-screen perf readout (fps, frame CPU ms, max tick ms, wasm memory) | `0` |
//! | `debug` | `gpu`: on-screen WebGL2 / render-pipeline diagnostics overlay with Copy button | off |
//! | `show` | `out`, `world`, `light`: texture drawn by the final on-screen blit | `out` |
//! | `blit` | `sprite`, `split`, `mesh`: how `WorldBlit` draws the world/post texture | `mesh` |
//! | `probe` | `sprites`: bright top-left 1-instance vs 2-instance `Sprite` batch probe | off |
//! | `dpr` | explicit backing-store scale factor (`0.5`–`4.0`; overrides phone 2× cap) | auto |

use bevy::prelude::*;

use crate::scene::Scene;
use crate::world_render::UploadMode;

/// Which render-pipeline texture the final on-screen `WorldBlit` draws (`?show=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowStage {
    /// Normal post-processed output (or raw world when `?fx=0`).
    #[default]
    Out,
    /// Raw cell-resolution world render target (before `PostMaterial`).
    World,
    /// Blurred light buffer (`BLUR_V` output).
    Light,
}

impl ShowStage {
    pub fn parse(s: &str) -> Option<ShowStage> {
        match s {
            "out" => Some(ShowStage::Out),
            "world" => Some(ShowStage::World),
            "light" => Some(ShowStage::Light),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ShowStage::Out => "out",
            ShowStage::World => "world",
            ShowStage::Light => "light",
        }
    }
}

/// How `WorldBlit` draws the cell-resolution world/post texture to the screen (`?blit=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlitMode {
    /// Single `Sprite` (the old default; black world on an Adreno 650 phone, P0 2026-12-12).
    Sprite,
    /// Two half-image `Sprite`s of the same texture at adjacent depth (one 2-instance batch).
    Split,
    /// Textured `Mesh2d` quad with `ColorMaterial` (non-instanced mesh path). Default since the P0 fix.
    #[default]
    Mesh,
}

impl BlitMode {
    pub fn parse(s: &str) -> Option<BlitMode> {
        match s {
            "sprite" => Some(BlitMode::Sprite),
            "split" => Some(BlitMode::Split),
            "mesh" => Some(BlitMode::Mesh),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            BlitMode::Sprite => "sprite",
            BlitMode::Split => "split",
            BlitMode::Mesh => "mesh",
        }
    }
}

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
    /// Local-only sim fast-forward multiplier (`1..=16`; ignored online).
    pub timescale: u32,
    /// Exercise the UI fallback with the workshop simulation and artwork disabled.
    pub lab_ui_only: bool,
    pub bench: bool,
    /// Optional single scene for `bench=1` (profiling one map at a time).
    pub bench_scene: Option<Scene>,
    pub secs: f32,
    pub headless: bool,
    /// Native silent mode (`--no-audio`): do not add the audio output plugin (native-spec §3.1).
    pub no_audio: bool,
    pub screenshot: Option<String>,
    pub shot_at: f32,
    pub cast_at: Option<f32>,
    pub aim_deg: f32,
    pub cast_spell: u8,
    pub fx: Fx,
    /// Live Trial: draw the player's own Artificer ahead of the room (Settings, or `?predict=`).
    pub instant_movement: bool,
    /// `?predict=` was given: the stored setting does not replace it at launch.
    pub instant_movement_override: bool,
    /// Show the `?perf=1` on-screen readout (Fable mobile ruling §7.6).
    pub perf: bool,
    /// Show the `?debug=gpu` WebGL2 / render-pipeline diagnostics overlay.
    pub debug_gpu: bool,
    /// Texture displayed by the final on-screen blit (`?show=world|light|out`).
    pub show: ShowStage,
    /// How `WorldBlit` draws to the screen (`?blit=sprite|split|mesh`).
    pub blit: BlitMode,
    /// Draw the `?probe=sprites` 1-instance vs 2-instance sprite batch probe on `SCREEN_LAYER`.
    pub probe_sprites: bool,
    /// Explicit `?dpr=` backing-store scale override (overrides the 2× phone cap).
    pub dpr: Option<f32>,
    /// True when `?fx=` was explicitly supplied (disables auto quality tier & stored quality).
    pub fx_override: bool,
    /// True when `?light=` was explicitly supplied (disables auto quality tier & stored quality).
    pub light_override: bool,
    /// Enable the in-game `drowned_apothecary` four-species gas/fluid demo (`--gas-demo` / `?gas_demo=1`).
    pub gas_demo: bool,
    /// Render the `64×36` integer gas grid raw (nearest-neighbor + cell outline) for comparison.
    pub gas_raw: bool,
}

/// C3 effect switches. Each defaults on; `fx=0` turns them all off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fx {
    pub light: bool,
    pub rain: bool,
    pub vignette: bool,
    pub grain: bool,
    pub juice: bool,
    /// Shake scale `0..=1` (the 0/50/100 % setting).
    pub shake: f32,
    pub hitstop: bool,
    /// Reduced-flash setting.
    pub reduced_flash: bool,
    /// Artificer silhouette outline width in px (`1` or `2`).
    pub outline_width: u8,
    /// Color-blind palette / daltonization mode (`0` Off, `1` Deuteranopia, `2` Protanopia, `3` Tritanopia).
    pub colorblind: u8,
}

impl Fx {
    pub const ON: Fx = Fx {
        light: true,
        rain: true,
        vignette: true,
        grain: true,
        juice: true,
        shake: 1.0,
        hitstop: true,
        reduced_flash: false,
        outline_width: 1,
        colorblind: 0,
    };
    pub const OFF: Fx = Fx {
        light: false,
        rain: false,
        vignette: false,
        grain: false,
        juice: false,
        shake: 0.0,
        hitstop: false,
        reduced_flash: false,
        outline_width: 1,
        colorblind: 0,
    };
    /// Whether the post composite replaces the plain C2 blit.
    pub fn post(self) -> bool {
        self.light || self.rain || self.vignette || self.grain || self.colorblind > 0
    }
}

impl Config {
    pub(crate) fn defaults() -> Config {
        Config {
            scene: Scene::Starter(0),
            seed: 1,
            upload: UploadMode::Auto,
            shading: true,
            backdrop: true,
            int_scale: true,
            zoom: 1.0,
            local_input: true,
            timescale: 1,
            lab_ui_only: false,
            bench: false,
            bench_scene: None,
            secs: 3.0,
            headless: false,
            no_audio: false,
            screenshot: None,
            shot_at: 2.0,
            cast_at: None,
            aim_deg: 45.0,
            cast_spell: 0,
            fx: Fx::ON,
            instant_movement: true,
            instant_movement_override: false,
            perf: false,
            debug_gpu: false,
            show: ShowStage::Out,
            blit: BlitMode::Mesh,
            probe_sprites: false,
            dpr: None,
            fx_override: false,
            light_override: false,
            gas_demo: false,
            gas_raw: false,
        }
    }

    pub fn load() -> Config {
        let mut c = Config::defaults();
        let on = |v: &str| v != "0";
        for (k, v) in options() {
            match k.as_str() {
                "lab" => c.lab_ui_only = v == "ui",
                "scene" => c.scene = Scene::parse(&v).unwrap_or(c.scene),
                "seed" => c.seed = v.parse().unwrap_or(c.seed),
                "bot_books" if v == "fixed" => crate::play::fix_bot_books(),
                "p2p_host" if on(&v) => crate::ui_view::core::offer_p2p_host(),
                "upload" => c.upload = UploadMode::parse(&v).unwrap_or(c.upload),
                "shading" => c.shading = on(&v),
                "backdrop" => c.backdrop = on(&v),
                "intscale" => c.int_scale = on(&v),
                "zoom" => c.zoom = v.parse::<f32>().unwrap_or(c.zoom).clamp(1.0, 3.0),
                "input" => c.local_input = on(&v),
                "timescale" => c.timescale = parse_timescale(&v),
                "bench" => c.bench = on(&v),
                "bench_scene" => c.bench_scene = Scene::parse(&v),
                "secs" => c.secs = v.parse().unwrap_or(c.secs),
                "headless" => c.headless = on(&v),
                "no-audio" => c.no_audio = on(&v),
                "screenshot" => c.screenshot = Some(v),
                "shot_at" => c.shot_at = v.parse().unwrap_or(c.shot_at),
                "cast_at" => c.cast_at = v.parse().ok(),
                "aim_deg" => c.aim_deg = v.parse().unwrap_or(c.aim_deg),
                "cast_wand" => c.cast_spell = v.parse::<u8>().unwrap_or(0).min(3),
                "fx" => {
                    c.fx_override = true;
                    let keep = c.fx;
                    c.fx = if on(&v) { keep } else { Fx::OFF };
                }
                "light" => {
                    c.light_override = true;
                    c.fx.light = on(&v);
                }
                "rain" => c.fx.rain = on(&v),
                "vignette" => c.fx.vignette = on(&v),
                "grain" => c.fx.grain = on(&v),
                "juice" => c.fx.juice = on(&v),
                "shake" => {
                    let pct: f32 = v.parse().unwrap_or(100.0);
                    c.fx.shake = if pct == 1.0 {
                        1.0
                    } else {
                        (pct / 100.0).clamp(0.0, 1.0)
                    };
                }
                "flash" => c.fx.reduced_flash = !on(&v),
                "predict" => {
                    c.instant_movement = on(&v);
                    c.instant_movement_override = true;
                }
                "hitstop" => c.fx.hitstop = on(&v),
                "perf" => c.perf = on(&v),
                "debug" => c.debug_gpu = v == "gpu",
                "show" => c.show = ShowStage::parse(&v).unwrap_or(c.show),
                "blit" => c.blit = BlitMode::parse(&v).unwrap_or(c.blit),
                "probe" => c.probe_sprites = v == "sprites",
                "gas-demo" | "gas_demo" => c.gas_demo = on(&v),
                "gas-raw" | "gas_raw" => c.gas_raw = on(&v),
                "dpr" => {
                    c.dpr = v
                        .parse::<f32>()
                        .ok()
                        .filter(|x| x.is_finite() && *x > 0.0)
                        .map(|x| x.clamp(0.5, 4.0));
                }
                // Deep-link / layout parameters handled by the UI and shell layers.
                "p2p" | "room" | "layout" => {}
                _ => warn!("unknown option {k}={v}"),
            }
        }
        if !c.fx_override
            && !c.light_override
            && c.show != ShowStage::Light
            && !c.bench
            && !c.headless
            && crate::lifecycle::stored_quality_light() == Some(false)
        {
            c.fx.light = false;
        }
        if !c.headless {
            crate::lifecycle::apply_startup_dpr_cap(c.dpr);
        }
        c
    }
}

/// Maximum allowed local simulation fast-forward multiplier (`?timescale=` / `--timescale`).
pub const MAX_TIMESCALE: u32 = 16;

/// Parses a `timescale` launch option, defaulting invalid values to `1` and clamping to `1..=16`.
pub fn parse_timescale(v: &str) -> u32 {
    v.parse::<u32>().unwrap_or(1).clamp(1, MAX_TIMESCALE)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_stage_parses_and_formats() {
        assert_eq!(ShowStage::parse("out"), Some(ShowStage::Out));
        assert_eq!(ShowStage::parse("world"), Some(ShowStage::World));
        assert_eq!(ShowStage::parse("light"), Some(ShowStage::Light));
        assert_eq!(ShowStage::parse("bogus"), None);
        assert_eq!(ShowStage::Out.name(), "out");
        assert_eq!(ShowStage::World.name(), "world");
        assert_eq!(ShowStage::Light.name(), "light");
    }

    #[test]
    fn blit_mode_parses_and_formats() {
        assert_eq!(BlitMode::parse("sprite"), Some(BlitMode::Sprite));
        assert_eq!(BlitMode::parse("split"), Some(BlitMode::Split));
        assert_eq!(BlitMode::parse("mesh"), Some(BlitMode::Mesh));
        assert_eq!(BlitMode::parse("bogus"), None);
        assert_eq!(BlitMode::Sprite.name(), "sprite");
        assert_eq!(BlitMode::Split.name(), "split");
        assert_eq!(BlitMode::Mesh.name(), "mesh");
    }

    #[test]
    fn fx_off_disables_post_pipeline() {
        assert!(Fx::ON.post());
        assert!(!Fx::OFF.post());
    }

    #[test]
    fn timescale_parses_and_clamps() {
        assert_eq!(Config::defaults().timescale, 1);
        assert_eq!(parse_timescale("0"), 1);
        assert_eq!(parse_timescale("1"), 1);
        assert_eq!(parse_timescale("4"), 4);
        assert_eq!(parse_timescale("16"), 16);
        assert_eq!(parse_timescale("99"), MAX_TIMESCALE);
        assert_eq!(parse_timescale("-3"), 1);
        assert_eq!(parse_timescale("fast"), 1);
    }
}
