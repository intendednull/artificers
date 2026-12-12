//! Browser shell for compact touch play (mobile spec §1 and §4, Fable mobile ruling §3): layout
//! detection (`?layout=compact_touch|desktop`, `(pointer: coarse)` and viewport), safe-area insets,
//! the portrait "rotate" overlay and the DOM `<input>` keyboard proxy. DOM pieces are dumb
//! executors (no game state in JS). Contract stub: Mob-1 implements it.

use bevy::prelude::*;

pub struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::pointer::Pointer>();
    }
}
