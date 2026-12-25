//! Keeps the browser build from running its start-up code again and again.
//!
//! Libraries can ask for code that runs once before `main`; Bevy lists 629 of its types that way.
//! A browser module has no such moment, so the linker puts all of it, 17 KB, in front of every
//! function the page can call: whenever JavaScript hands over a string or frees one, about 5% of
//! all script time. It leaves that to us when the function that runs them is exported, and
//! `main` calls it.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|f| f.split(',').any(|f| f == "wasm")) {
        println!("cargo:rustc-link-arg-bins=--export=__wasm_call_ctors");
    }
}
