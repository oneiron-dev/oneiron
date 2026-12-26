//! The heal counts (`model.heal.report`, `model.heal.count`): what a caller's loop reports of the replies it healed.

use super::fillers::*;
use pack_model_routing::forms::{HealCount, HealReport, Named, RowsChanged};
use pack_model_routing::{kinds, verbs};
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
    let left: Vec<String> = rows_in_form::<HealCount>(&mut vault, &kinds::HEAL)
        .into_iter()
        .map(|count| count.model)
        .collect();
    assert_eq!(left, vec!["family/filler-b".to_string()]);
    assert!(vault.tables_holding(MODEL.as_bytes()).iter().all(|table| !table.starts_with("model.heal")), "no heal row names the removed model");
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
    assert!(
        rows_in_form::<HealCount>(&mut vault, &kinds::HEAL).is_empty(),
        "no count was written"
    );
    let read: HealCount = vault.done_by(Some(member.key.clone()), verbs::HEAL_COUNT, &Named { name: MODEL.to_string() }, home());
    assert_eq!(read, HealCount { model: MODEL.to_string(), ..HealCount::default() }, "the member reads the count");
    assert!(vault.open_asks().is_empty(), "a refused report asks nobody");
    let seat = seat(&mut vault);
    let held = vault.call_as(&seat.key, verbs::HEAL_REPORT, &report(MODEL, 2), home());
    vault.done_or_confirmed(held, &verbs::HEAL_REPORT);
    let counted: Vec<(u64, u64)> = rows_in_form::<HealCount>(&mut vault, &kinds::HEAL)
        .into_iter()
        .map(|count| (count.replies, count.repairs))
        .collect();
    assert_eq!(counted, vec![(1, 2)], "the seat's Grant holds the power: its report counts");
}
