//! A row written from a row of the pack's own plain table that STANDS: the lineage of that source is read from the
//! whole view, and the lineage draft the body is answered with would carry every key it names. The body is handed
//! none that its act's view does not give: the move is refused, and of what is not shown it is answered a count.

use super::body_moves::{Vault, card_kind, human, record, whole, word};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};

fn triage_kind() -> KindDecl {
    KindDecl::new(Name::new("test.triage"), Name::new("test.triage"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}

/// The door: a finding stands, written from two pieces of evidence. A reader who is shown the finding and one piece
/// of evidence asks for a triage row from the finding. The batch answered would name the evidence it is not shown
/// (its key, place, moment and band); it is refused instead, with the count of what is not shown and no key. A
/// reader who is shown both is answered the row, with the evidence in its lineage (so an erase still reaches it).
#[test]
fn a_row_from_a_plain_source_whose_own_sources_the_reader_is_not_shown_is_refused_with_a_count() {
    let mut v = Vault::new();
    let (seen, unseen) = (record(&mut v, 10, "the evidence shown", "act-1/1"), record(&mut v, 11, "the evidence withheld", "act-1/2"));
    let finding = RowKey::new(card_kind().table, b"finding".to_vec());
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    let found = put_table_row(&view, SideRows(&view), &stands, &card_kind(), &human(20), Draft::of(finding.clone(), card_kind().name, whole(), &"a finding".to_string()), &[seen.clone(), unseen.clone()]).expect("the finding");
    v.apply(&human(20), found);

    let view = v.view();
    let triage = RowKey::new(triage_kind().table, b"triage".to_vec());
    let draft = || Draft::of(triage.clone(), triage_kind().name, whole(), &"a triage".to_string());
    let put = |shown: &dyn Fn(&RowKey) -> bool| put_table_row_in_batch(&view, SideRows(&view), shown, &|_| true, &own, &triage_kind(), &human(30), draft(), std::slice::from_ref(&finding), &Batch::new());

    let refused = put(&|key| view.get(key).is_some() && *key != unseen).expect_err("no batch that names a row the reader is not shown");
    assert_eq!(refused.word, w::SOURCE_NOT_SHOWN);
    assert!(refused.why.contains("1 row"), "the rest is counted: {}", refused.why);
    assert_eq!(word(put(&|_| false)), w::SOURCE_NOT_SHOWN, "a reader who is not shown the finding, as before");

    let answered = put(&|key| view.get(key).is_some()).expect("a reader who is shown every source of the finding");
    v.apply(&human(30), answered);
    let lineage = lineage_of(&v.view(), &triage).expect("the triage row's lineage");
    assert!(lineage.sources.contains_key(&seen) && lineage.sources.contains_key(&unseen), "the lineage keeps the finding's sources, so an erase of either reaches the triage row");
}

/// The door (the first reading's HALF and the outside reader's line on this move): the check was of keys, and let
/// through a key the HANDED batch puts. A body that handed a draft at the evidence it is not shown was answered the
/// finding's lineage with the STORED reading of that evidence (its place, moment and band). And a reader shown a
/// piece of evidence as it stands now was handed the reading of an older version of it. What is handed out is
/// judged: each stored reading only where the act's view shows that very row as the reading says.
#[test]
fn a_plain_source_hands_no_stored_reading_the_act_does_not_show_whatever_the_batch_puts() {
    let mut v = Vault::new();
    let (seen, unseen) = (record(&mut v, 10, "the evidence shown", "act-1/1"), record(&mut v, 11, "the evidence withheld", "act-1/2"));
    let finding = RowKey::new(card_kind().table, b"finding".to_vec());
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    let found = put_table_row(&view, SideRows(&view), &stands, &card_kind(), &human(20), Draft::of(finding.clone(), card_kind().name, whole(), &"a finding".to_string()), &[seen.clone(), unseen.clone()]).expect("the finding");
    v.apply(&human(20), found);

    let triage = RowKey::new(triage_kind().table, b"triage".to_vec());
    let draft = || Draft::of(triage.clone(), triage_kind().name, whole(), &"a triage".to_string());
    let put = |v: &Vault, shown: &dyn Fn(&RowKey) -> bool, batch: &Batch| {
        let view = v.view();
        put_table_row_in_batch(&view, SideRows(&view), shown, &|_| true, &own, &triage_kind(), &human(30), draft(), std::slice::from_ref(&finding), batch)
    };
    // The body hands a batch with a draft at the evidence it is not shown.
    let view = v.view();
    let over_the_unseen = Batch::new().put(Draft::of(unseen.clone(), super::body_moves::record_kind().name, whole(), &"a draft of the body's".to_string()));
    let refused = put(&v, &|key| view.get(key).is_some() && *key != unseen, &over_the_unseen).expect_err("no reading of the evidence withheld");
    assert_eq!((refused.word, refused.why.as_str()), (w::SOURCE_NOT_SHOWN, "a source in a plain table was written from 1 row(s) this reader is not shown"));

    // The evidence shown is written again in place (its row, at a later moment, same place and band): the finding's
    // lineage holds the reading of the version before. It is handed only to a reader judged to see that reading
    // (PIECE 3 of c-memory-8's order; MED 15 of the reading of c-memory-9): the form that judges no reader refuses,
    // the judged form with a reader of every moment and band is shown it. The same row moved to another place is no
    // reading of it, and refuses.
    let before = v.view().get(&seen).expect("the evidence");
    v.apply(&human(40), Batch::new().put(Draft::new(seen.clone(), before.kind.clone(), before.place, before.body.clone())));
    let view = v.view();
    assert_eq!(word(put(&v, &|key| view.get(key).is_some(), &Batch::new())), w::SOURCE_NOT_SHOWN, "no older reading without a judged reader");
    let judged = put_table_row_in_batch_judged(&view, SideRows(&view), &|key| view.get(key).is_some(), &|_| true, &|_, _| true, &|_, _, _| true, &own, &triage_kind(), &human(30), draft(), std::slice::from_ref(&finding), &Batch::new());
    assert!(judged.is_ok(), "a source written again in place is shown as it stands to a reader who saw it then");
    let elsewhere = core_rows::scope::Place { relationship: core_rows::scope::Axis::One(super::body_moves::id("another room")), ..before.place };
    v.apply(&human(41), Batch::new().put(Draft::new(seen.clone(), before.kind, elsewhere, before.body)));
    let view = v.view();
    assert_eq!(word(put(&v, &|key| view.get(key).is_some(), &Batch::new())), w::SOURCE_NOT_SHOWN, "no reading of a row the view gives at another place");
}
