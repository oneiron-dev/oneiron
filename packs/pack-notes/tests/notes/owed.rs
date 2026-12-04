//! The four every pack owes.

use crate::set_up::{create, home, vault};
use pack_notes::forms::{ListArgs, NoteSeen};
use pack_notes::verbs;

#[test]
fn the_pack_is_installed_and_a_note_is_written_and_listed_with_no_step_by_hand() {
    let mut vault = vault();
    let note = create(&mut vault, "observation", "Garden", "the heirloom tomatoes ripen in august", home());
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), vec![note]);
}
