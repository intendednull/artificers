//! Engine and game messages in the browser's console, in place of Bevy's log plugin.
//!
//! That plugin reads its filter with a regular-expression engine, which the browser build carried
//! for this one line. Errors, warnings and information show here as before, from Bevy and the game
//! (`tracing`) and from wgpu and naga (`log`). Panics have their own way to the console
//! (`PanicHandlerPlugin`). The walks fail on a line that starts with `ERROR`.

use std::fmt::{Debug, Write};

use bevy::log::tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    level_filters::LevelFilter,
    span::{Attributes, Id, Record},
};

/// Prints with `F`. Spans only matter to profilers, so it drops them.
struct Console<F>(F);

/// The most detail shown from one part of the engine: Bevy's own default filter.
fn most(target: &str) -> Level {
    if target.starts_with("wgpu") {
        Level::ERROR
    } else if target.starts_with("naga") {
        Level::WARN
    } else {
        Level::INFO
    }
}

/// The text of one message. What came through `log` carries its real source as a field.
#[derive(Default)]
struct Line {
    source: Option<String>,
    text: String,
}

impl Line {
    fn add(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.text, " {value:?}"),
            name if name.starts_with("log.") => Ok(()),
            name => write!(self.text, " {name}={value:?}"),
        };
    }
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.add(field, value);
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "log.target" {
            self.source = Some(value.to_owned());
        } else {
            self.add(field, &format_args!("{value}"));
        }
    }
}

impl<F: Fn(Level, &str) + 'static> Subscriber for Console<F> {
    fn enabled(&self, meta: &Metadata) -> bool {
        meta.is_event() && *meta.level() <= most(meta.target())
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::INFO)
    }

    fn event(&self, event: &Event) {
        let mut line = Line::default();
        event.record(&mut line);
        let meta = event.metadata();
        let source = line.source.as_deref().unwrap_or(meta.target());
        (self.0)(
            *meta.level(),
            &format!("{} {source}:{}", meta.level(), line.text),
        );
    }

    fn new_span(&self, _: &Attributes) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// Call this before anything can fail.
#[cfg(target_arch = "wasm32")]
pub fn install() {
    use bevy::log::tracing_subscriber::util::SubscriberInitExt;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = console)]
        fn error(s: &str);
        #[wasm_bindgen(js_namespace = console)]
        fn warn(s: &str);
        #[wasm_bindgen(js_namespace = console)]
        fn log(s: &str);
    }
    // Also routes the `log` crate here, which wgpu and naga use.
    let _ = Console(|level, line: &str| match level {
        Level::ERROR => error(line),
        Level::WARN => warn(line),
        _ => log(line),
    })
    .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing;
    use std::sync::{Arc, Mutex};

    #[test]
    fn errors_and_warnings_show_with_their_source_and_engine_chatter_does_not() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let console = Console(move |level, line: &str| {
            sink.lock().unwrap().push((level, line.to_owned()));
        });
        tracing::subscriber::with_default(console, || {
            tracing::error!("no {} here", "file");
            tracing::warn!(target: "naga::front", code = 7, "odd shader");
            tracing::info!(target: "naga::front", "parsed");
            tracing::error!(target: "wgpu_core::device", "lost");
            tracing::warn!(target: "wgpu_core::device", "slow");
            tracing::info!("ready");
            tracing::debug!("detail");
            tracing::error!(target: "log", { log.target = "wgpu_hal::gles" }, "from log");
            let _span = tracing::error_span!("a span").entered();
        });
        let seen: Vec<_> = seen.lock().unwrap().drain(..).collect();
        let lines: Vec<_> = seen.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(
            lines,
            [
                "ERROR client::console::tests: no file here",
                "WARN naga::front: odd shader code=7",
                "ERROR wgpu_core::device: lost",
                "INFO client::console::tests: ready",
                "ERROR wgpu_hal::gles: from log",
            ]
        );
        assert_eq!((seen[0].0, seen[1].0), (Level::ERROR, Level::WARN));
    }
}
