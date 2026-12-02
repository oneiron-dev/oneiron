//! The sentences of the pack's gate (its brief, section 6) that the core and the packs on this branch let pass. Each
//! test is named as its sentence, or as the half of it that passes; the notes say what is not passed and why.

use crate::{home, installed};
use pack_linear::forms::{Fields, IssueChange, IssueRef};
use pack_linear::verbs;

/// Ruling 2 of the mend run (what arrives is data, not proof): `linear.apply` is the entry of the pack's own pull.
/// An Owner's typed call with an `IssueChange` of his own making is refused, and no row of the pack or of `tasks`
/// is written. (Sentence 4's second half, "a delivery for an unlinked issue is ignored", is NOT PASSED: it needs
/// a delivery through the host's proved door, G5, or a pull through a stand-in, G27.)
#[test]
fn a_change_handed_in_by_a_caller_is_refused_the_pull_alone_applies() {
    let mut vault = installed();
    let change = IssueChange {
        event_id: "delivery-0001".into(),
        issue: IssueRef { issue_id: "issue-unlinked".into(), team_id: "team-1".into(), identifier: "ENG-9".into() },
        updated_at_ms: 1_000,
        fields: Fields { title: "a title".into(), status: "open".into(), ..Fields::default() },
    };
    let refusal = proofs_host::refused(vault.owner_answer(verbs::APPLY, &change, home()));
    assert_eq!(refusal.word, pack_linear::words::NOT_OWN_PULL);
    let tables: Vec<String> = vault.stored_rows().into_iter().map(|(key, _)| key.table.as_str().to_owned()).collect();
    assert!(tables.iter().all(|t| !t.starts_with("linear.") && !t.starts_with("tasks.")), "no link, no event, no task: {tables:?}");
}
