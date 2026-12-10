//! The two OFL fonts (`content/fonts/`), embedded once and shared by the UI view (D2) and the
//! world juice (C3) as one [`Fonts`] resource.

use bevy::prelude::*;

/// Jacquard 12, a pixel blackletter: headers, banners (Title Case only, never all caps).
const HEAD_TTF: &[u8] = include_bytes!("../../../content/fonts/Jacquard12-Regular.ttf");
/// Pixelify Sans: body text, numbers.
const BODY_TTF: &[u8] = include_bytes!("../../../content/fonts/PixelifySans-Variable.ttf");

#[derive(Resource, Clone, Debug)]
pub struct Fonts {
    pub head: Handle<Font>,
    pub body: Handle<Font>,
}

impl Fonts {
    pub fn add(fonts: &mut Assets<Font>) -> Fonts {
        Fonts {
            head: fonts.add(Font::from_bytes(HEAD_TTF.to_vec())),
            body: fonts.add(Font::from_bytes(BODY_TTF.to_vec())),
        }
    }
}

impl FromWorld for Fonts {
    fn from_world(world: &mut World) -> Fonts {
        Fonts::add(&mut world.resource_mut::<Assets<Font>>())
    }
}
