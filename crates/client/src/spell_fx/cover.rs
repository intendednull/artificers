//! Leaves out the marks that nobody can see. The Balls of a cascade fly in a crowd: of the 84,000
//! rectangles that 600 large ones took, all but 1,800 lay completely under later ones.
//!
//! The marks are looked at from the last drawn to the first. One whose cells are all under opaque
//! ones is dropped, so every pixel stays the same. The dots of a field's edge are not quite opaque.
//! [`LAYERS`] of them over each other let through less than a 10,000th of the light below, which is
//! under half a step of the darkest colours on a screen.

use bevy::math::Vec2;
use sim::view::BodyAdornments;

use super::{Rect, Rgba, glass};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mark {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub colour: Rgba,
    /// Texture corners of a stamp; none for a plain rectangle.
    pub uv: Option<[f32; 4]>,
}

impl Mark {
    pub(crate) fn middle(&self) -> Vec2 {
        Vec2::new(self.at.0 as f32, self.at.1 as f32) + self.extent() * 0.5
    }

    pub(crate) fn extent(&self) -> Vec2 {
        Vec2::new(self.size.0 as f32, self.size.1 as f32)
    }
}

/// A mark with at least this alpha is nearly opaque.
const DENSE: u8 = 200;
/// This many nearly opaque marks hide a cell.
const LAYERS: u8 = 6;

/// Keeps its buffers from frame to frame.
#[derive(Default)]
pub(crate) struct Cover {
    size: (i32, i32),
    /// 64-bit words in a row of the world.
    wide: usize,
    /// One bit for each cell under an opaque mark.
    hidden: Vec<u64>,
    /// Nearly opaque marks over each cell.
    layers: Vec<u8>,
    tips: Vec<BodyAdornments>,
    /// The marks of one Ball, each with the part of its glass if it is a stamp.
    own: Vec<(Mark, Option<i32>)>,
    /// What can be seen, the last drawn first.
    seen: Vec<Mark>,
}

impl Cover {
    /// Runs `draw` for each of `tips`, and `show` for each mark that can be seen, in the order they
    /// were drawn.
    pub(crate) fn draw(
        &mut self,
        (w, h): (u16, u16),
        tips: impl FnOnce(&mut Vec<BodyAdornments>),
        mut draw: impl FnMut(BodyAdornments, &mut dyn FnMut(glass::Stamp), &mut Rect<'_>),
        show: impl FnMut(&Mark),
    ) {
        self.size = (i32::from(w), i32::from(h));
        self.wide = usize::from(w).div_ceil(64);
        self.hidden.clear();
        self.layers.clear();
        self.seen.clear();
        self.tips.clear();
        tips(&mut self.tips);
        if self.tips.is_empty() {
            return;
        }
        self.hidden.resize(self.wide * usize::from(h), 0);
        self.layers.resize(usize::from(w) * usize::from(h), 0);
        let tips = std::mem::take(&mut self.tips);
        for &tip in tips.iter().rev() {
            self.own.clear();
            let own = std::cell::RefCell::new(&mut self.own);
            let mut part = 0;
            draw(
                tip,
                &mut |s| {
                    let mark = Mark {
                        at: s.at,
                        size: (s.side, s.side),
                        colour: s.colour,
                        uv: Some(s.uv),
                    };
                    own.borrow_mut().push((mark, Some(part)));
                    part += 1;
                },
                &mut |x, y, w, h, colour| {
                    let mark = Mark {
                        at: (x, y),
                        size: (w, h),
                        colour,
                        uv: None,
                    };
                    own.borrow_mut().push((mark, None));
                },
            );
            while let Some((mark, part)) = self.own.pop() {
                if self.add(&mark, part) {
                    self.seen.push(mark);
                }
            }
        }
        self.tips = tips;
        self.seen.iter().rev().for_each(show);
    }

    /// Whether any cell of the mark is still open; an opaque mark closes them for those before it.
    /// Cells outside the world count as open, because a camera at the edge can show them.
    fn add(&mut self, mark: &Mark, part: Option<i32>) -> bool {
        let alpha = mark.colour[3];
        let mut open = false;
        for row in 0..mark.size.1 {
            let (from, wide) = match part {
                None => (0, mark.size.0),
                Some(part) => {
                    let radius = mark.size.0 / 2;
                    match glass::row(radius, row - radius)[part as usize] {
                        Some((from, wide)) => (radius + from, wide),
                        None => continue,
                    }
                }
            };
            open |= self.add_row(mark.at.0 + from, mark.at.1 + row, wide, alpha);
            if open && alpha < DENSE {
                break;
            }
        }
        open
    }

    fn add_row(&mut self, x: i32, y: i32, wide: i32, alpha: u8) -> bool {
        let (w, h) = self.size;
        let (from, to) = (x.max(0), (x + wide).min(w));
        if !(0..h).contains(&y) || from >= to {
            return true;
        }
        let mut open = from > x || to < x + wide;
        let line = y as usize * self.wide;
        let (from, to) = (from as usize, to as usize);
        for word in from / 64..=(to - 1) / 64 {
            let mut bits = u64::MAX;
            if word == from / 64 {
                bits &= u64::MAX << (from % 64);
            }
            if word == (to - 1) / 64 {
                bits &= u64::MAX >> (63 - (to - 1) % 64);
            }
            let hidden = &mut self.hidden[line + word];
            open |= *hidden & bits != bits;
            if alpha == 255 {
                *hidden |= bits;
            }
        }
        if open && (DENSE..255).contains(&alpha) {
            let line = y as usize * self.size.0 as usize;
            for x in from..to {
                self.layers[line + x] = self.layers[line + x].saturating_add(1);
                if self.layers[line + x] == LAYERS {
                    self.hidden[y as usize * self.wide + x / 64] |= 1 << (x % 64);
                }
            }
        }
        open
    }
}
