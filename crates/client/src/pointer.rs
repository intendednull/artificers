//! Unified pointer state: mouse and multi-touch, one per-finger role each (mobile spec §3.1, Fable
//! mobile ruling §4). Contract stub: Mob-1 fills it in and routes mouse input through it.
//!
//! Rule: each touch is hit-tested on its own. A touch on a `Role::Hold` node is a hold; the first
//! touch on the world canvas is the aim pointer; a touch on a button is a click.

use bevy::prelude::*;

/// Pointer state shared by the world input, the camera and the UI view.
#[derive(Resource, Default, Debug)]
#[allow(dead_code)]
pub struct Pointer {}
