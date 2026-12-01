//! The sentences of the pack's gate (its brief, section 6) that the core and the packs on this branch let pass. Each
//! test is named as its sentence, or as the half of it that passes; the notes say what is not passed and why.

use crate::{home, installed};
use pack_linear::forms::{ApplyHow, Applied, Fields, IssueChange, IssueRef};
use pack_linear::verbs;

/// Sentence 4, its second half: a change for an issue that no task links is `ignored` and creates, deletes and
/// relinks nothing.
#[test]
fn a_delivery_for_an_unlinked_issue_is_ignored_and_creates_deletes_and_relinks_nothing() {
    let mut vault = installed();
    let change = IssueChange {
        event_id: "delivery-0001".into(),
        issue: IssueRef { issue_id: "issue-unlinked".into(), team_id: "team-1".into(), identifier: "ENG-9".into() },
        updated_at_ms: 1_000,
        fields: Fields { title: "a title".into(), status: "open".into(), ..Fields::default() },
    };
    let applied: Applied = vault.owner(verbs::APPLY, &change, home());
    assert_eq!(applied, Applied { task: None, how: ApplyHow::Ignored });
    let tables: Vec<String> = vault.stored_rows().into_iter().map(|(key, _)| key.table.as_str().to_owned()).collect();
    assert!(tables.iter().all(|t| !t.starts_with("linear.") && !t.starts_with("tasks.")), "no link, no event, no task: {tables:?}");
}
