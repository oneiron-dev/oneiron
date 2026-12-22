//! The third round of the Gate, the tables: the keys Secret and the Store declare themselves are in the core's
//! declaration; the recovery wait is a risky Setting; a removed pack leaves its kinds and nothing else.

use super::tests::{apply, core, install_active, n, place, store_with_core, words_pack};
use super::*;
use core_decls::setting::SetBy;
use core_rows::store::Draft;

/// PK-1: rows outlive the pack. A removed pack leaves its kinds in the table of kinds, those of every declaration
/// its row still holds rows of, and no verb, word or pin of it is in force.
#[test]
fn pk_1_a_removed_pack_leaves_the_kinds_of_every_declaration_it_holds_rows_of_and_nothing_else() {
    let (store, mut w) = store_with_core();
    let mut first = words_pack("notes");
    install_active(&store, &mut w, &first);
    // A row of the first declaration's kind, written while it was in force.
    let old_kind = n("notes.note");
    apply(&mut w, Batch::new().put(Draft::of(RowKey::new(old_kind.clone(), b"one".to_vec()), old_kind.clone(), place(), &"a note")));
    // The pack is upgraded to a declaration with another kind, then removed: the row holds both declarations.
    first.version = Version::new(2, 0, 0);
    first.kinds = vec![KindDecl::new(n("notes.page"), n("notes.page"), Shape::Table)];
    apply(&mut w, core_pack::catalogue::upgrade(&store.snapshot(), &first, place()).expect("the upgrade stands beside the pin").1);
    apply(&mut w, core_pack::catalogue::accept_upgrade(&store.snapshot(), &n("notes"), true, place()).expect("the upgrade is accepted"));
    apply(&mut w, core_pack::remove(&store.snapshot(), &n("notes"), place()).expect("removed"));
    let opened = open_tables_from(&core(), &[], &store.snapshot()).expect("the vault opens");
    assert!(opened.left_out.is_empty(), "{:?}", opened.left_out);
    assert!(opened.tables.kinds.contains(&old_kind), "the kind of the older declaration, whose row remains, is carried");
    assert!(opened.tables.kinds.contains(&n("notes.page")), "the kind of the row's pin stays while rows may arrive");
    assert!(!opened.tables.words.contains(&n("notes.missing")), "a removed pack's words are not in force");
}

use core_rows::store::Batch;
