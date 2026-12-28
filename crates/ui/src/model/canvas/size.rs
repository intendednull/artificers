//! The dimensions panel owns a preview. No edits to the source, history,
//! physics or storage occur until the player accepts the new draft.
use super::*;
use crate::ids::*;
use content::{MapSizeError, MapSizePreset, MapSizeTier, MobileMapAdvisory};
use std::sync::Arc;

const PRESETS: [(FixedId, MapSizePreset); 3] = [
    (BTN_CANVAS_SIZE_SMALL, MapSizePreset::Small),
    (BTN_CANVAS_SIZE_MEDIUM, MapSizePreset::Medium),
    (BTN_CANVAS_SIZE_LARGE, MapSizePreset::Large),
];

#[derive(Clone, Debug)]
pub(super) struct Draft {
    width: String,
    height: String,
    source: Option<LevelDoc>,
    floor: bool,
    preview: Result<Frame, &'static str>,
}

#[derive(Clone, Debug)]
struct Frame {
    doc: LevelDoc,
    trimmed: usize,
    lost: usize,
}

fn dimensions(w: &str, h: &str) -> Result<(u16, u16), &'static str> {
    let number = |s: &str| {
        if s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<u16>().ok()
        } else {
            None
        }
    };
    let (Some(w), Some(h)) = (number(w), number(h)) else {
        return Err("Enter two whole numbers.");
    };
    content::validate_map_dimensions(w, h).map_err(|cause| match cause {
        MapSizeError::OutOfBounds { .. } => "Width 256–1024. Height 160–576.",
        MapSizeError::BadAlignment { .. } => "Use multiples of 32 or the Medium preset.",
        MapSizeError::BadAspect { .. } => "Too wide or tall. Use a ratio from 1:2 to 4:1.",
    })?;
    Ok((w, h))
}

fn render_frame(source: Option<&LevelDoc>, w: u16, h: u16, ground: Option<u8>) -> Frame {
    let area = usize::from(w) * usize::from(h);
    let mut cells = vec![0; area];
    let mut spawns = Vec::new();
    let mut trimmed = 0;
    let mut lost = 0;
    let mut doc = if let Some(src) = source {
        // Centre horizontally, fix the bottom edge and keep each pixel
        // exactly once. Scaling would change footing and material volumes.
        let width = usize::from(w);
        let old = usize::from(src.w);
        let (start, offset) = (
            (old.saturating_sub(width)) / 2,
            (width.saturating_sub(old)) / 2,
        );
        let span = width.min(old);
        let top = usize::from(src.h.saturating_sub(h));
        let pad = usize::from(h.saturating_sub(src.h));
        for (y, line) in src.cells.chunks_exact(old).enumerate() {
            if y < top {
                trimmed += line.iter().filter(|&&mat| mat != 0).count();
                continue;
            }
            let dst = (y - top + pad) * width + offset;
            cells[dst..dst + span].copy_from_slice(&line[start..start + span]);
            trimmed += line[..start]
                .iter()
                .chain(&line[start + span..])
                .filter(|&&mat| mat != 0)
                .count();
        }
        for &(x, y) in &src.spawns {
            let (x, y) = (usize::from(x), usize::from(y));
            if (start..start + span).contains(&x) && (top..usize::from(src.h)).contains(&y) {
                spawns.push(((x - start + offset) as u16, (y - top + pad) as u16));
            } else {
                lost += 1;
            }
        }
        LevelDoc {
            name: docs::map_title(&format!("Copy of {}", src.name)),
            ..src.clone()
        }
    } else {
        if let Some(stone) = ground {
            let top = h * 3 / 4;
            cells[usize::from(w) * usize::from(top)..].fill(stone);
            spawns.extend([(w / 4, top - 1), (w - w / 4 - 1, top - 1)]);
        }
        LevelDoc {
            name: "Untitled Map".into(),
            w,
            h,
            cells: Arc::default(),
            spawns: Vec::new(),
            theme: 0,
            gravity: 0,
            wind: 1,
        }
    };
    doc.w = w;
    doc.h = h;
    doc.cells = Arc::new(cells);
    doc.spawns = spawns;
    Frame { doc, trimmed, lost }
}

impl Draft {
    fn refresh(&mut self, stone: Option<u8>) {
        self.preview = dimensions(&self.width, &self.height)
            .map(|(w, h)| render_frame(self.source.as_ref(), w, h, stone.filter(|_| self.floor)));
    }
}

impl UiModel {
    pub(in crate::model) fn start_canvas_size(&mut self, source: Option<LevelDoc>) {
        if source.as_ref().is_some_and(|d| {
            content::validate_map_dimensions(d.w, d.h).is_err()
                || d.cells.len() != usize::from(d.w) * usize::from(d.h)
        }) {
            return;
        }
        let (w, h) = source
            .as_ref()
            .map_or(content::MAP_SIZE_SMALL, |d| (d.w, d.h));
        let mut size = Draft {
            width: w.to_string(),
            height: h.to_string(),
            source,
            floor: false,
            preview: Err(""),
        };
        size.refresh(self.cat.mat("Stone").map(|m| m.0));
        self.canvas.sizing = Some(size);
        self.open(Modal::CanvasSize);
    }

    pub(super) fn size_preview(&self) -> Option<&LevelDoc> {
        self.canvas
            .sizing
            .as_ref()?
            .preview
            .as_ref()
            .ok()
            .map(|frame| &frame.doc)
    }

    pub(in crate::model) fn type_canvas_size(&mut self, id: &QaId, input: String) {
        let Some(size) = &mut self.canvas.sizing else {
            return;
        };
        // Five characters keep an oversized paste visibly invalid. A
        // longer width must never silently become a valid four-digit one.
        let next: String = input.chars().take(5).collect();
        let field = if *id == INPUT_CANVAS_WIDTH.id() {
            &mut size.width
        } else {
            &mut size.height
        };
        if *field != next {
            *field = next;
            size.refresh(self.cat.mat("Stone").map(|m| m.0));
        }
    }

    pub(in crate::model) fn canvas_size_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        if *id == BTN_CANVAS_SIZE_CANCEL.id() {
            self.canvas.sizing = None;
            self.close(Modal::CanvasSize);
            return Vec::new();
        }
        let Some(size) = &mut self.canvas.sizing else {
            return Vec::new();
        };
        if *id == BTN_CANVAS_SIZE_ACCEPT.id()
            && let Ok(frame) = &size.preview
        {
            let dirty = size.source.is_some() || size.floor;
            let doc = frame.doc.clone();
            self.canvas.sizing = None;
            self.close(Modal::CanvasSize);
            let out = self.take_blueprint(doc, None);
            self.canvas.dirty |= dirty;
            return out;
        }
        if *id == TOGGLE_CANVAS_GROUND.id() && size.source.is_none() {
            size.floor = !size.floor;
        } else if let Some((_, preset)) = PRESETS.iter().find(|(k, _)| k.id() == *id) {
            let (w, h) = preset.dims();
            size.width = w.to_string();
            size.height = h.to_string();
        } else {
            return Vec::new();
        }
        size.refresh(self.cat.mat("Stone").map(|m| m.0));
        Vec::new()
    }

    pub(in crate::model) fn view_canvas_size(&self, v: &mut View) {
        let Some(s) = self.canvas.sizing.as_ref() else {
            return;
        };
        let current = s
            .preview
            .as_ref()
            .ok()
            .and_then(|f| MapSizePreset::from_dims(f.doc.w, f.doc.h));
        for (k, t) in PRESETS {
            let (w, h) = t.dims();
            v.put(
                k,
                UiNode::new(Role::Button, t.label())
                    .sel(current == Some(t))
                    .tip(format!("{w} × {h} cells")),
            );
        }
        v.put(
            INPUT_CANVAS_WIDTH,
            UiNode::new(Role::TextInput, "Width").val(s.width.clone()),
        );
        v.put(
            INPUT_CANVAS_HEIGHT,
            UiNode::new(Role::TextInput, "Height").val(s.height.clone()),
        );
        if s.source.is_none() {
            v.put(
                TOGGLE_CANVAS_GROUND,
                UiNode::new(Role::Toggle, "Add floor and two spawns")
                    .on(self.cat.mat("Stone").is_some())
                    .sel(s.floor),
            );
        }
        v.put(BTN_CANVAS_SIZE_CANCEL, UiNode::new(Role::Button, "Cancel"));
        v.put(
            BTN_CANVAS_SIZE_ACCEPT,
            UiNode::new(
                Role::Button,
                if s.preview
                    .as_ref()
                    .is_ok_and(|f| f.lost > 0 || f.trimmed > 0)
                {
                    "Open cropped copy"
                } else if s.source.is_some() {
                    "Open resized copy"
                } else {
                    "Create map"
                },
            )
            .on(s.preview.is_ok()),
        );
        let title = s.source.as_ref().map_or_else(
            || "New map".into(),
            |d| format!("Resize {}", docs::map_title(&d.name)),
        );
        let status = match &s.preview {
            Err(msg) => {
                v.error(ERR_CANVAS_DIMENSIONS, msg);
                "Choose a preset or enter a custom size.".into()
            }
            Ok(frame) => {
                let d = &frame.doc;
                let (min, max) = content::level::suggested_players(d.w, d.h);
                let range = if min == max {
                    min.to_string()
                } else {
                    format!("{min}–{max}")
                };
                let tier = MapSizeTier::of_dims(d.w, d.h).label();
                let warn = match MobileMapAdvisory::of_dims(d.w, d.h) {
                    MobileMapAdvisory::None => "",
                    MobileMapAdvisory::Soft => " · Floods can slow phones",
                    MobileMapAdvisory::Strong => " · Heavy on phones",
                };
                let detail = if frame.trimmed > 0 || frame.lost > 0 {
                    format!(
                        "Cropped cells {} · Spawns removed {}",
                        frame.trimmed, frame.lost
                    )
                } else if s.source.is_some() {
                    "Keeps all painted cells and spawns.".into()
                } else if s.floor {
                    "Stone floor with two ready spawns.".into()
                } else {
                    "Empty sky. Add ground and spawns.".into()
                };
                format!(
                    "{tier} · {} × {}{warn}\nSpace for {range} · Room limit {}\n{detail}",
                    d.w,
                    d.h,
                    proto::MAX_SEATS
                )
            }
        };
        v.put(
            READOUT_CANVAS_DIMENSIONS,
            UiNode::new(Role::Readout, title).val(status),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutMode, UiAction, shell::HeadlessShell};

    #[test]
    fn custom_sizes_obey_the_content_limits_without_silent_rounding() {
        for w in (224..=1056).step_by(32) {
            for h in (128..=608).step_by(32) {
                let expected = content::validate_map_dimensions(w, h);
                let dims = dimensions(&w.to_string(), &h.to_string());
                assert_eq!(dims.is_ok(), expected.is_ok(), "{w} × {h}");
                if let Ok(size) = dims {
                    assert_eq!(size, (w, h));
                }
            }
        }
        assert_eq!(dimensions("768", "432"), Ok(content::MAP_SIZE_MEDIUM));
        for (w, h) in [
            ("768", "431"),
            ("800", "432"),
            ("512.0", "288"),
            ("", "32"),
            ("+512", "288"),
            ("05120", "288"),
        ] {
            assert!(dimensions(w, h).is_err(), "{w} × {h}");
        }
    }

    #[test]
    fn an_instant_floor_is_playable_and_saveable_at_both_extremes() {
        let cat = crate::Catalog::stub();
        let stone = cat.mat("Stone").unwrap().0;
        for (w, h) in [
            content::MAP_SIZE_SMALL,
            content::MAP_SIZE_MEDIUM,
            content::MAP_SIZE_LARGE,
            (256, 160),
            (1024, 256),
            (256, 512),
            (640, 320),
        ] {
            let map = render_frame(None, w, h, Some(stone)).doc;
            assert!(map.validate_tables(&cat.tables).is_empty(), "{w} × {h}");
            assert_eq!(map.spawns.len(), 2);
            let code = map.to_level_data().to_share_code().unwrap();
            let round_trip = LevelDoc::from_map_code(&code, &cat.tables).unwrap();
            assert_eq!(round_trip, map);
        }
    }

    #[test]
    fn a_resize_preserves_pixel_scale_counts_clipping_and_never_touches_the_source() {
        let mut src = LevelDoc::empty();
        for (x, y) in [
            (0, 0),
            (500, 277),
            (140, 127),
            (128, 128),
            (383, 287),
            (256, 236),
        ] {
            src.set(x, y, 2);
        }
        src.spawns = vec![(2, 250), (232, 186), (306, 127)];
        let before = src.clone();
        let cut = render_frame(Some(&src), 256, 160, None);
        assert_eq!(cut.trimmed, 3);
        assert_eq!(cut.lost, 2);
        assert_eq!(cut.doc.spawns, [(104, 58)]);
        for (x, y) in [(0, 0), (255, 159), (128, 108)] {
            assert_eq!(cut.doc.get(x, y), 2);
        }
        let expand = render_frame(Some(&src), 768, 432, None);
        assert_eq!((expand.trimmed, expand.lost), (0, 0));
        let back = render_frame(Some(&expand.doc), 512, 288, None);
        assert_eq!(back.doc.cells, src.cells);
        assert_eq!(back.doc.spawns, src.spawns);
        assert_eq!(src, before);
    }

    #[test]
    fn a_size_preview_has_no_effect_until_confirm_and_never_reuses_a_saved_slot() {
        let click = |s: &mut HeadlessShell, k: FixedId| s.act(UiAction::Click(k.id()));
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            let mut sh = HeadlessShell::stub();
            sh.model.set_layout(layout);
            click(&mut sh, STATION_HUB_WORLDS);
            click(&mut sh, BTN_CANVAS_LIBRARY);
            click(&mut sh, BTN_CANVAS_LIBRARY_NEW);
            click(&mut sh, TOGGLE_CANVAS_GROUND);
            click(&mut sh, BTN_CANVAS_SIZE_ACCEPT);
            assert!(sh.model.canvas.dirty);
            click(&mut sh, BTN_CANVAS_SAVE);
            let saved = sh.model.saved_maps().to_owned();
            assert_eq!(saved.len(), 1);
            click(&mut sh, BTN_CANVAS_TEST_PHYSICS);
            click(&mut sh, BTN_CANVAS_LIBRARY);
            click(&mut sh, BTN_CANVAS_RESIZE);
            sh.act(UiAction::Type {
                id: INPUT_CANVAS_WIDTH.id(),
                text: "102400".into(),
            });
            assert!(!sh.snapshot().nodes[&BTN_CANVAS_SIZE_ACCEPT.id()].enabled);
            click(&mut sh, BTN_CANVAS_SIZE_ACCEPT);
            sh.act(UiAction::Key("Escape".into()));
            assert_eq!(sh.model.modals(), &[Modal::CanvasLibrary]);
            assert!(sh.model.canvas.physics);
            assert_eq!(sh.model.canvas.saved_slot, Some(0));
            assert_eq!(sh.model.canvas.pre_test.as_ref(), Some(&saved[0]));
            click(&mut sh, BTN_CANVAS_RESIZE);
            click(&mut sh, BTN_CANVAS_SIZE_MEDIUM);
            let shown = sh.model.canvas_shelf()[0].clone();
            assert!(sh.model.canvas.physics);
            click(&mut sh, BTN_CANVAS_SIZE_ACCEPT);
            assert!(sh.model.modals().is_empty());
            assert!(!sh.model.canvas.physics);
            assert_eq!(sh.model.canvas.saved_slot, None);
            assert_eq!(sh.model.canvas.doc, shown);
            assert_eq!(sh.model.saved_maps(), saved);
            click(&mut sh, BTN_CANVAS_UNDO);
            assert_eq!(sh.model.canvas.doc, saved[0]);
            assert_eq!(sh.model.canvas.saved_slot, None);
            click(&mut sh, BTN_CANVAS_REDO);
            assert_eq!(sh.model.canvas.doc, shown);
            assert_eq!(sh.reload().model.saved_maps(), saved);
        }
    }
}
