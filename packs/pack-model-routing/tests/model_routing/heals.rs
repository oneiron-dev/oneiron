//! The heal counts (`model.heal.report`, `model.heal.count`): what a caller's loop reports of the replies it healed.

use super::fillers::*;
use pack_model_routing::forms::{CallAnswered, HealCount, HealReport, Named, RowsChanged};
use pack_model_routing::{kinds, verbs, words};
use core_pack_api::decls::grant::Holder;
use proofs_host::{LetIn, Vault, refused};

const MODEL: &str = "family/filler-a";

/// A seat of the vault: a person let in as a member whose Grant ALSO names `model.heal.report`, given by the
/// Owner's own verb. The member's preset alone does not hold it (the lead's ruling on the shared count).
fn seat(vault: &mut Vault) -> LetIn {
    let seat = vault.let_in("seat-a", Some(home()));
    vault.give(Holder::person(seat.person), None, &[verbs::HEAL_REPORT], core_grant::Reach::At(home()));
    seat
}

fn report(model: &str, repairs: u32) -> HealReport {
    HealReport { model: model.to_string(), repairs }
}

fn stored_counts(vault: &mut Vault) -> Vec<HealCount> {
    rows_in_form(vault, &kinds::HEAL)
}

// The Owner reports two healed replies of one model: the count says two replies and the repairs summed, a member's
// read at that place says the same, and the row holds the count and nothing else.
#[test]
fn two_heal_reports_for_one_model_give_a_count_of_two_replies_and_the_summed_repairs_and_the_read_at_the_callers_place_says_the_same() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let first: HealCount = vault.owner(verbs::HEAL_REPORT, &report(MODEL, 1), home());
    assert_eq!((first.replies, first.repairs), (1, 1));
    let at = vault.now();
    let second: HealCount = vault.owner(verbs::HEAL_REPORT, &report(MODEL, 3), home());
    assert_eq!((second.model.as_str(), second.replies, second.repairs), (MODEL, 2, 4), "two replies, 1 + 3 repairs");
    assert!(second.last_at.is_some_and(|last| last.0 >= at), "the moment of the last report: {second:?}");
    let read: HealCount = vault.done_by(Some(member.key.clone()), verbs::HEAL_COUNT, &Named { name: MODEL.to_string() }, home());
    assert_eq!(read, second, "the read at the caller's place gives the count the last report left");
    assert_eq!(stored_counts(&mut vault), vec![second], "one row for the model at the place");
    // Elsewhere nothing was reported: the Owner's read there of a model in force there is zero and no moment.
    catalogue_at(&mut vault, &[offered("filler-a", serves)], elsewhere());
    let there: HealCount = vault.owner(verbs::HEAL_COUNT, &Named { name: MODEL.to_string() }, elsewhere());
    assert_eq!(there, HealCount { model: MODEL.to_string(), ..HealCount::default() });
}

// A model in force only at another place, a model no row names, and a report of no repair: each refused with the
// pack's word, and no row of the vault changed. The model at another place and no such model are refused with the
// same word AND the same sentence, by the report and by the read: the caller learns nothing of the other place.
#[test]
fn a_heal_report_on_a_model_the_caller_is_not_shown_or_on_no_such_model_or_of_no_repair_is_refused_and_changes_nothing() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    catalogue_at(&mut vault, &[offered("filler-b", serves)], elsewhere());
    let member = vault.let_in("member-a", Some(home()));
    let before = vault.stored_rows();
    vault.reopen();
    let mut not_shown = Vec::new();
    for (model, repairs, word) in [("family/filler-b", 1, words::NO_SUCH_ROW), ("family/none", 1, words::NO_SUCH_ROW), (MODEL, 0, words::NO_REPAIR)] {
        let refusal = refused(vault.owner_answer(verbs::HEAL_REPORT, &report(model, repairs), home()));
        assert_eq!(refusal.word, word, "{model}, {repairs} repairs: {refusal}");
        if word == words::NO_SUCH_ROW {
            let read = refused(vault.call_as(&member.key, verbs::HEAL_COUNT, &Named { name: model.to_string() }, home()));
            assert_eq!(read.word, word, "the read of {model}: {read}");
            not_shown.push((refusal.why, read.why));
        }
    }
    assert_eq!(not_shown[0], not_shown[1], "the model at another place and no such model read as one sentence, for the report and the read");
    let pack_rows = |rows: Vec<(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)>| rows.into_iter().filter(|(key, _)| key.table.as_str().starts_with("model.")).collect::<Vec<_>>();
    assert_eq!(pack_rows(vault.stored_rows()), pack_rows(before), "no row of the pack changed");
    assert!(stored_counts(&mut vault).is_empty());
}

// The remove of the model's row takes its count; the count of another model stays. The core's erase of the row is
// below: today it does not reach the count.
#[test]
fn the_remove_of_a_models_row_takes_its_heal_count_and_leaves_another_models() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    for model in [MODEL, "family/filler-b"] {
        let _: HealCount = vault.owner(verbs::HEAL_REPORT, &report(model, 2), home());
    }
    let changed: RowsChanged = vault.owner(verbs::MODEL_REMOVE, &Named { name: MODEL.to_string() }, home());
    assert_eq!(changed, RowsChanged { put: 0, removed: 2 }, "the model's row and its count");
    let left: Vec<String> = stored_counts(&mut vault).into_iter().map(|count| count.model).collect();
    assert_eq!(left, vec!["family/filler-b".to_string()]);
    assert!(vault.tables_holding(MODEL.as_bytes()).iter().all(|table| !table.starts_with("model.heal")), "no heal row names the removed model");
}

// TODAY'S, pinned (need MR-HEAL-ERASE): the core finds the rows that go with a plain kind's row by a key that starts
// with a stored id, and a model's row is keyed by its name and place. The kind is declared to go with the model's
// row, and the core's erase of that row leaves the count. When the core reaches it, this test turns round.
#[test]
fn today_the_cores_erase_of_a_models_row_leaves_its_heal_count_until_the_core_reaches_a_row_keyed_by_a_packs_own_key() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let _: HealCount = vault.owner(verbs::HEAL_REPORT, &report(MODEL, 1), home());
    let (model_row, _) = vault.stored_rows().into_iter().find(|(key, _)| key.table == kinds::MODEL).expect("the model's row");
    vault.reopen();
    vault.erase_confirmed(&model_row, home());
    let _ = vault.ticks_and_refusals(8);
    assert!(vault.stored_rows().iter().all(|(key, _)| key != &model_row), "the model's row is erased");
    vault.reopen();
    assert_eq!(stored_counts(&mut vault).len(), 1, "today the count stays after the erase of its model's row");
}

// The report carries counts: a call's answer that a loop healed reaches no row of the pack, and the count's row is
// exactly its form (the model's id, two counts, a moment), with no byte after it.
#[test]
fn no_stored_row_of_the_pack_holds_a_word_of_a_healed_reply_and_the_count_is_exactly_its_form() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let answered: CallAnswered = vault.done_by(Some(member.key.clone()), verbs::GENERATE, &chat(), home());
    let _: HealCount = vault.owner(verbs::HEAL_REPORT, &report(&answered.served.model, 2), home());
    assert!(vault.tables_holding(ANSWER_WORDS.as_bytes()).iter().all(|table| !table.starts_with("model.")), "no row of the pack holds the reply's words");
    let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::HEAL).collect();
    assert_eq!(rows.len(), 1);
    let count: HealCount = rows[0].1.read_in_form().expect("the row reads as its form");
    let again = core_pack_api::rows::store::Draft::in_form(rows[0].0.clone(), kinds::HEAL, home(), &count).expect("plain data");
    assert_eq!(again.body, rows[0].1.body, "the row's bytes are the form's and nothing else");
    assert_eq!((count.replies, count.repairs), (1, 2));
}

// The count is ONE sum shared by every caller at a place, and a steer of the offers would follow it: a member's
// preset reads it but does not add to it. A member (a person or an agent) is refused the report with the Grant's
// word and asks nobody, the read is theirs, and a seat whose Grant the Owner gave with `model.heal.report` by name
// reports: its report is held for the Owner's yes (a power given by name asks, as the check-in does today) and,
// confirmed, counts.
#[test]
fn a_member_by_the_preset_alone_is_refused_a_heal_report_and_reads_the_count_and_a_seat_whose_grant_names_the_power_reports() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let agent = vault.let_in_agent("agent-a", Some(home()));
    for who in [&member, &agent] {
        let refusal = refused(vault.call_as(&who.key, verbs::HEAL_REPORT, &report(MODEL, 1), home()));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "a member by the preset alone adds nothing to the shared count: {refusal}");
    }
    assert!(stored_counts(&mut vault).is_empty(), "no count was written");
    let read: HealCount = vault.done_by(Some(member.key.clone()), verbs::HEAL_COUNT, &Named { name: MODEL.to_string() }, home());
    assert_eq!(read, HealCount { model: MODEL.to_string(), ..HealCount::default() }, "the member reads the count");
    assert!(vault.open_asks().is_empty(), "a refused report asks nobody");
    let seat = seat(&mut vault);
    let held = vault.call_as(&seat.key, verbs::HEAL_REPORT, &report(MODEL, 2), home());
    vault.done_or_confirmed(held, &verbs::HEAL_REPORT);
    let counted: Vec<(u64, u64)> = stored_counts(&mut vault).into_iter().map(|count| (count.replies, count.repairs)).collect();
    assert_eq!(counted, vec![(1, 2)], "the seat's Grant holds the power: its report counts");
}
