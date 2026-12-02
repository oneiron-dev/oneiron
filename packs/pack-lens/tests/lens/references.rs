//! Sentence 6 of the gate: a reference made by one reader and resolved by a second reader who may not read the row
//! answers `lens.not_visible`, the same as for a missing row; after the text changed it answers `lens.stale_ref`.

use crate::pages;
use crate::set_up::{elsewhere, home, note, vault, vault_with_pages};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{LensRef, Locator, RefMakeArgs, RefResolved};
use pack_lens::{verbs, words};
use proofs_host::{decode, done, refused};

/// The level of a sealed row: above every sight a Grant clears; the Owner opens it.
const LEVEL: u8 = level::SEALED;

#[test]
fn a_reference_made_by_one_reader_and_resolved_by_a_second_who_may_not_read_the_row_answers_not_visible_as_for_a_missing_row() {
    let mut vault = vault();
    let row = note(&mut vault, None, home(), "the heron flew over the marsh at dusk");
    let made: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row: row.clone(), locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    // The reader who made it reads it again: the words the span covers.
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "heron");
    // The reference names the row and pins what it covered; it carries none of the words (the old fix 9894).
    let token = postcard::to_allocvec(&made).expect("a reference encodes");
    assert!(!String::from_utf8_lossy(&token).contains("heron"));

    // A member of another world holds the verb and is not shown the row: in his own world, and at the row's.
    let ben = vault.let_in("Ben", Some(elsewhere()));
    let in_his_world = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &made, elsewhere()));
    assert_eq!(in_his_world.word, words::NOT_VISIBLE);
    // A reference to a row that was never there answers the same word and the same sentence: the token tells nothing.
    let missing = LensRef { row: RowKey::by_id(TABLE_RECORD, Id::of(pack_lens::PURPOSE_REF, &[b"no such row"])), ..made.clone() };
    let no_row = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &missing, elsewhere()));
    assert_eq!((no_row.word.clone(), no_row.why.clone()), (in_his_world.word, in_his_world.why));
    let owner_no_row = refused(vault.owner_answer(verbs::REF_RESOLVE, &missing, home()));
    assert_eq!((owner_no_row.word, owner_no_row.why), (no_row.word, no_row.why));
    // At the row's own world he holds no power at all: the Gate refuses him before this pack runs.
    let at_the_rows_world = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &made, home()));
    assert_eq!(at_the_rows_world.word, core_grant::words::MISSING_POWER);
    // A token grants nothing: he cannot make a reference to the row either.
    let made_by_him = refused(vault.call_as(&ben.key, verbs::REF_MAKE, &RefMakeArgs { row, locator: Locator::Whole }, elsewhere()));
    assert_eq!(made_by_him.word, words::NOT_VISIBLE);
}

#[test]
fn a_reference_answers_stale_ref_after_the_text_changed() {
    let mut vault = vault_with_pages();
    let write = |vault: &mut proofs_host::Vault, text: &str| -> Id { vault.owner(pages::WRITE, &pages::Page { name: "marsh".into(), text: text.into(), level: level::PRIVATE }, home()) };
    let id = write(&mut vault, "the first reading of the page");
    let row = RowKey::by_id(TABLE_ENTITY, id);
    let made: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row, locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "first");

    assert_eq!(write(&mut vault, "the other reading of the page"), id, "the same page, its text written again");
    let stale = refused(vault.owner_answer(verbs::REF_RESOLVE, &made, home()));
    assert_eq!(stale.word, words::STALE_REF);
    // A reference made from the text as it reads now resolves.
    let fresh: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row: made.row.clone(), locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &fresh, home());
    assert_eq!(resolved.snippet, "other");
}

/// The side that matters of sentence 6: a reader who HOLDS the verb at the row's own place and is not shown the row
/// (it is written above his sight) is answered by this pack, with the word and the sentence of a row that is not
/// there. Nothing but the Gate's view keeps the row from him.
#[test]
fn a_reader_who_holds_the_verb_at_the_rows_place_and_is_not_shown_the_row_is_answered_as_for_a_missing_row() {
    let mut vault = vault_with_pages();
    let id: Id = vault.owner(pages::WRITE, &pages::Page { name: "roof".into(), text: "the sum set aside for the roof".into(), level: LEVEL }, home());
    let row = RowKey::by_id(TABLE_ENTITY, id);
    let made: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row: row.clone(), locator: Locator::Whole }, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "the sum set aside for the roof", "the Owner is shown the row");
    // Ben is a member of this very world: he holds the verb here, and a page written at his own level is his to refer to.
    let ben = vault.let_in("Ben", Some(home()));
    let plain: Id = vault.owner(pages::WRITE, &pages::Page { name: "shop".into(), text: "bread and salt".into(), level: level::PRIVATE }, home());
    let his: LensRef = decode(&done(vault.call_as(&ben.key, verbs::REF_MAKE, &RefMakeArgs { row: RowKey::by_id(TABLE_ENTITY, plain), locator: Locator::Whole }, home()), &verbs::REF_MAKE).0);
    assert_eq!(his.row, RowKey::by_id(TABLE_ENTITY, plain));
    let not_shown = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &made, home()));
    assert_eq!(not_shown.word, words::NOT_VISIBLE);
    let missing = LensRef { row: RowKey::by_id(TABLE_ENTITY, Id::of(pack_lens::PURPOSE_REF, &[b"no such row"])), ..made.clone() };
    let no_row = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &missing, home()));
    assert_eq!((no_row.word, no_row.why), (not_shown.word, not_shown.why), "one word and one sentence for both");
    assert_eq!(refused(vault.call_as(&ben.key, verbs::REF_MAKE, &RefMakeArgs { row, locator: Locator::Whole }, home())).word, words::NOT_VISIBLE);
}
