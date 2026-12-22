//! `MemoryCalls::read_document` through Memory's door for one reader: a document is read back whole or not at all.

use super::body_moves::{id, whole};
use core_rows::scope::{Moment, Window};
use core_scope::{ScopeValue, Sight};

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
