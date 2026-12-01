//! The third round of the Gate, the tables: the keys Secret and the Store declare themselves are in the core's
//! declaration; the recovery wait is a risky Setting; a removed pack leaves its kinds and nothing else.

use super::tests::{apply, core, install_active, n, place, store_with_core, words_pack};
use super::*;
use core_decls::setting::SetBy;
use core_rows::store::Draft;

/// A door: a Setting a notion declares takes effect through the Gate only when it is in the core's tables. Every
/// key of Secret's and of the Store's own lists is there, with the mark its notion gave it.
#[test]
fn every_setting_secret_and_the_store_declare_is_in_the_cores_tables_with_its_own_mark() {
    let tables = build_tables(&core(), &[], &store_with_core().0.snapshot()).expect("the tables");
    let declared: Vec<KeyDecl> = core_secret::settings::setting_keys().into_iter().chain(core_store::setting_keys()).collect();
    assert_eq!(declared.len(), 6, "three of Secret's and three of the Store's");
    for key in declared {
        let in_force = tables.keys.get(&key.name).unwrap_or_else(|| panic!("the key {} is in the tables", key.name));
        assert_eq!(in_force.set_by, key.set_by, "the mark of {}", key.name);
    }
}

/// Card T24: the recovery wait is a risky Setting, so only the Owner, or a Grant of the Owner's that names it,
/// changes it. Its name is People's one constant.
#[test]
fn t24_the_recovery_wait_is_a_risky_setting_under_peoples_name() {
    let tables = build_tables(&core(), &[], &store_with_core().0.snapshot()).expect("the tables");
    let wait = tables.keys.get(&core_people::acts::RECOVERY_WAIT).expect("the recovery wait is declared");
    assert_eq!(wait.set_by, SetBy::Risky);
}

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

/// PK-1 for a pack that is NOT removed: an active pack whose row holds an older declaration with rows of its kind
/// still in the vault has that kind in the table of kinds (the Store carries the rows), and nothing else of the
/// older declaration is in force.
#[test]
fn pk_1_an_active_pack_keeps_the_kinds_of_an_older_declaration_it_holds_rows_of() {
    let (store, mut w) = store_with_core();
    let mut first = words_pack("notes");
    install_active(&store, &mut w, &first);
    let old_kind = n("notes.note");
    apply(&mut w, Batch::new().put(Draft::of(RowKey::new(old_kind.clone(), b"one".to_vec()), old_kind.clone(), place(), &"a note")));
    first.version = Version::new(2, 0, 0);
    first.kinds = vec![KindDecl::new(n("notes.page"), n("notes.page"), Shape::Table)];
    apply(&mut w, core_pack::catalogue::upgrade(&store.snapshot(), &first, place()).expect("the upgrade stands beside the pin").1);
    apply(&mut w, core_pack::catalogue::accept_upgrade(&store.snapshot(), &n("notes"), true, place()).expect("the upgrade is accepted"));
    let opened = open_tables_from(&core(), &[], &store.snapshot()).expect("the vault opens");
    assert!(opened.left_out.is_empty(), "{:?}", opened.left_out);
    assert!(opened.tables.kinds.contains(&n("notes.page")), "the kind of the pin in force");
    assert_eq!(opened.tables.kinds.owner_of(&old_kind), Some(&n("notes")), "the kind of the older declaration, whose row remains, is carried");
    // Once the row is gone the older declaration feeds nothing.
    apply(&mut w, Batch::new().delete(RowKey::new(old_kind.clone(), b"one".to_vec())));
    let opened = open_tables_from(&core(), &[], &store.snapshot()).expect("the vault opens");
    assert!(!opened.tables.kinds.contains(&old_kind), "with no row left the older kind is not carried");
}

use core_rows::store::Batch;
