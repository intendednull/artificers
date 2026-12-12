//! Page lifecycle on phones (Fable mobile ruling §3): WebGL context loss → reload-and-rejoin
//! overlay (CLIP's `brimstroke.seat.v1`), screen wake lock, visibility changes (reconnect at once
//! on `visible`), the `?perf=1` readout and quality tiers. Contract stub: Mob-3 implements it.

use bevy::prelude::*;

pub struct LifecyclePlugin;

impl Plugin for LifecyclePlugin {
    fn build(&self, _app: &mut App) {}
}
