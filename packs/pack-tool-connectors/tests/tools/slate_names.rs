//! The names of the slate pack that this pack spells again (`src/slate_forms.rs`), compared with the real pack's. The
//! forms are one type for both packs (`forms-grant-slate`, held by its kept bytes).

use pack_grant_slate::verbs as theirs;
use pack_tool_connectors::slate_forms as ours;

#[test]
fn the_slates_verbs_are_named_here_as_the_slate_pack_names_them() {
    assert_eq!(
        (ours::DRAFT, ours::DIFF, ours::READ),
        (theirs::DRAFT, theirs::DIFF, theirs::READ)
    );
}
