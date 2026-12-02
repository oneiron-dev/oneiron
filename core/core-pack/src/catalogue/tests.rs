//! PK12 and PK1 across replacement and replay: a pack's source rows stay readable and a replay lands nothing new.
use super::{CarriedGive, PackState, Verdict, carry_give, grant_came_with, grant_counts, install, read_row, record_verdict, replace};
use crate::declaration::{BodyForm, Declaration};
use crate::tests::{apply, notes, place, refused_with, store_with_core};
use crate::words;
use core_base::register::Name;
use core_rows::store::{Batch, Draft, RowKey};

pub(super) fn coded() -> Declaration {
    let mut d = notes();
    d.body = BodyForm::Compiled;
    d
}

/// A row of the notes pack's one kind, as a verb or an import writes it.
pub(super) fn a_note() -> Batch {
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"a note".to_string()))
}

#[test]
fn pk12_a_replaced_declaration_stays_while_rows_of_its_kinds_remain_and_a_replay_lands_nothing_new() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    // A row of its kind lands (a test run, or an import of the pack's rows).
    let note = RowKey::new(Name::new("notes.note"), b"n1".to_vec());
    apply(&mut w, Batch::new().put(Draft::of(note, Name::new("notes.note"), place(), &"hello".to_string())));
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    apply(&mut w, replace(&store.snapshot(), &second, place()).expect("replaces").1);
    let (_, row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    assert_eq!(row.choice.pin, second.pin());
    assert!(row.held.contains_key(&first.content_hash()), "the bytes the row of notes.note is read by stay (PK1)");
    // A replay of the same replacement, or of the first install, lands nothing and rolls nothing back.
    assert_eq!(replace(&store.snapshot(), &second, place()).expect("a replay").1, Batch::new());
    refused_with(install(&store.snapshot(), &first, place()), words::ALREADY_INSTALLED);
    assert_eq!(install(&store.snapshot(), &second, place()).expect("a replay of the install in force").1, Batch::new());
}

#[test]
fn pk12_a_replaced_candidate_with_no_rows_of_its_kinds_is_not_kept() {
    let (store, mut w) = store_with_core();
    let first = coded();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    apply(&mut w, replace(&store.snapshot(), &second, place()).expect("replaces").1);
    let (_, row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    assert_eq!(row.held.keys().collect::<Vec<_>>(), vec![&second.content_hash()]);
}

#[test]
fn fp4_a_row_that_files_a_declarations_bytes_under_another_hash_is_not_read_by_that_hash() {
    let (store, mut w) = store_with_core();
    let first = notes();
    apply(&mut w, install(&store.snapshot(), &first, place()).expect("installs").1);
    let (_, mut row) = read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row");
    row.declaration(&first.content_hash()).expect("the bytes the pin was made of read");
    let mut other = first.clone();
    other.words.error_words.push(Name::new("notes.other"));
    row.held.insert(first.content_hash(), other.encode());
    refused_with(row.declaration(&first.content_hash()), words::DECLARATION_UNREADABLE);
}

/// Card T13, "The Grant and the jobs": the give an install act carries stands on the row for its hash alone, and a
/// refused candidate keeps nothing.
#[test]
fn t13_the_give_an_install_carries_stands_for_its_hash_and_leaves_with_it() {
    use core_base::fingerprint::{Id, Purpose};
    let who = |name: &[u8]| core_decls::grant::Holder::person(Id::of(Purpose::new("test.pack.give"), &[name]));
    let (store, mut w) = store_with_core();
    let mut first = coded();
    first.grant_asked.powers.insert(Name::new("memory.read"));
    let (plain, batch) = install(&store.snapshot(), &first, place()).expect("installs");
    assert!(plain.gives.is_empty(), "the give lands with the commit, not with the install's row");
    apply(&mut w, carry_give(batch, &first, who(b"ann"), true));
    let row = |store: &core_store::Store| read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row").1;
    let carried = CarriedGive { installer: who(b"ann"), powers: first.grant_asked.powers.clone(), by_own_hand: true };
    assert_eq!(row(&store).gives, [(first.content_hash(), carried)].into_iter().collect());
    // Replaced by another hash: the first hash's give is gone, the new hash carries its own installer's.
    let mut second = first.clone();
    second.words.error_words.push(Name::new("notes.other"));
    let replaced = replace(&store.snapshot(), &second, place()).expect("replaces").1;
    apply(&mut w, carry_give(replaced, &second, who(b"bob"), true));
    assert_eq!(row(&store).gives.iter().map(|(h, g)| (*h, g.installer)).collect::<Vec<_>>(), vec![(second.content_hash(), who(b"bob"))]);
    // Refused: nothing is kept.
    let failed = Verdict { hash: second.content_hash(), passed: false };
    apply(&mut w, record_verdict(&store.snapshot(), &Name::new("notes"), failed, place()).expect("the verdict lands"));
    assert_eq!((row(&store).state, row(&store).gives.len()), (PackState::RefusedCandidate, 0));
}

/// Card T13 in a rooted vault, where the installer signs the give at the install: a Grant that came with an install
/// counts only while the hash it came with is in force; a Grant the row does not record counts.
#[test]
fn t13_a_grant_that_came_with_an_install_counts_only_while_its_hash_is_in_force() {
    use core_base::fingerprint::{Id, Purpose};
    let grant = |name: &[u8]| Id::of(Purpose::new("test.pack.give"), &[name]);
    let row = |store: &core_store::Store| read_row(&store.snapshot(), &Name::new("notes")).expect("reads").expect("a row").1;
    let verdict = |store: &core_store::Store, hash, passed| record_verdict(&store.snapshot(), &Name::new("notes"), Verdict { hash, passed }, place()).expect("the verdict lands");
    let (first, mut second) = (coded(), coded());
    second.words.error_words.push(Name::new("notes.other"));
    // A candidate's Grant is inert; a Grant a holder gave later is not the row's to judge; in force, it counts.
    let (store, mut w) = store_with_core();
    let batch = install(&store.snapshot(), &first, place()).expect("installs").1;
    apply(&mut w, grant_came_with(batch, &first.name, first.content_hash(), grant(b"at install")));
    assert!(!grant_counts(&row(&store), grant(b"at install")), "a candidate's Grant is inert");
    assert!(grant_counts(&row(&store), grant(b"given later")), "a Grant the row does not record counts");
    apply(&mut w, verdict(&store, first.content_hash(), true));
    assert!(grant_counts(&row(&store), grant(b"at install")), "its hash is in force");
    // A refused candidate's Grant never counts, and another hash under the same name does not inherit it.
    let (store, mut w) = store_with_core();
    let batch = install(&store.snapshot(), &first, place()).expect("installs").1;
    apply(&mut w, grant_came_with(batch, &first.name, first.content_hash(), grant(b"at install")));
    apply(&mut w, verdict(&store, first.content_hash(), false));
    assert!(!grant_counts(&row(&store), grant(b"at install")), "refused");
    apply(&mut w, replace(&store.snapshot(), &second, place()).expect("replaces").1);
    apply(&mut w, verdict(&store, second.content_hash(), true));
    assert_eq!(row(&store).state, PackState::Active);
    assert!(!grant_counts(&row(&store), grant(b"at install")), "the Grant of the first hash is not the second's");
}
