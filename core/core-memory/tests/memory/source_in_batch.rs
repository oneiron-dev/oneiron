//! A row of a plain table written in the batch that puts its source, and one written from a row of the pack's own
//! derived table (the fan-out's needs ADEF-NEW-4, CRIT-DERIVED-SOURCE, C-6, SKILL-N1, BCACHE-N6): the row lands with
//! its lineage in that one batch, is read by the readers of the source as the batch wrote it, and goes with an
//! erase of the source here and where the erase's mark arrives. What stays refused is the last test.

use super::body_moves::{card_kind, id, whole};
use core_base::register::Name;
use core_rows::scope::{Moment, Window};
use core_rows::store::{Draft, KindDecl, ReaderRule, RowKey, Shape};
use core_scope::{ScopeValue, Sight};

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
/// A second plain table of the pack `test`, read by the readers of its sources.
fn triage_kind() -> KindDecl {
    KindDecl::new(Name::new("test.triage"), Name::new("test.triage"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name.to_vec())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string())
}
