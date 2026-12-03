//! The second guard of `delete_of_own_kind` (the second reading of c-memory-12, its second MED): a row the delete
//! would take BESIDE the asked one must be of the calling pack's own kinds and shown to the reader, else the one
//! word `memory.not_shown` and nothing goes. The kinds of `erased_with`: the pack "voice" keeps a sample whose kind
//! declares the badges of ANOTHER pack ("badges") as going with it, and a badge names the sample as its source.

use super::body_moves::{human, word};
use super::erased_with::{declared, register, vault};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{RowKey, View};

/// The door: deleting the sample as an act of "voice" takes the other pack's badge with it, so it is refused
/// `memory.not_shown` and both rows stand; with the badge's kind counted as the pack's own but the badge not shown
/// to the reader, the same word. The promise: with both the pack's own and both shown, the delete is made.
#[test]
fn an_own_kind_delete_that_would_take_a_row_of_another_pack_or_one_not_shown_is_refused_and_takes_nothing() {
    let (v, rows, _, _) = vault();
    let kinds = register(declared());
    let view = v.view();
    let voice = |kind: &Name| kind.is_under(&Name::new("voice"));
    let voice_and_badges = |kind: &Name| voice(kind) || kind.is_under(&Name::new("badges"));
    let all = |_: &RowKey| true;
    let delete = |own: &dyn Fn(&Name) -> bool, shown: &dyn Fn(&RowKey) -> bool| delete_of_own_kind(SideRows(&view), shown, own, &kinds, &human(30), &rows.sample);

    assert_eq!(word(delete(&voice, &all)), w::NOT_SHOWN, "the badge of another pack goes with the sample");
    assert_eq!(word(delete(&voice_and_badges, &|key| *key != rows.badge_by_lineage)), w::NOT_SHOWN, "a badge the reader is not shown goes with it");
    assert_eq!(presence(&view, &rows.sample), Some(PresenceState::Shown), "nothing was taken: the sample stands");
    assert!(view.get(&rows.badge_by_lineage).is_some(), "nothing was taken: the badge stands");
    let batch = delete(&voice_and_badges, &all).expect("every row that goes is the pack's own and shown");
    assert!(!batch.wants.is_empty(), "the delete is made");
}
