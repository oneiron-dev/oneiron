//! The erase's word (`memory.row_erased`) is given only where the caller could see the erased row: a row of its
//! own kinds, at a place its judged place holds (the chief's ruling of 2 Dec 2026). Anywhere else the one word.

use super::body_moves::{id, whole};
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window, level};

/// A reader whose one sight holds `place` over every moment at the sealed band: the Owner's sight there
/// (`could_see_erased`).
fn sees(place: Place) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor: level::SEALED }] }
}

fn sight(floor: u8, window: Window) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window, floor }] }
}
