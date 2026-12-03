//! What every pack owes: a second reader who must not see does not see. (Installed and used with no step by hand is
//! every test's `Heal::open`; the close, reopen and tick is sentence 4's test; the erase with the body switched off is
//! sentence 8's.)

use super::harness::{FailedTry, Heal, a_finding, elsewhere, project};
use core_pack_api::decls::grant::roles;
use pack_self_heal::forms::{CaseRef, Diagnostics, DiagnosticsArgs, Observed};
use pack_self_heal::{verbs, words};

#[test]
fn a_reader_in_another_place_or_without_the_power_does_not_see_a_diagnostic_or_a_case() {
    let mut heal = Heal::open();
    let filed: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let bea = heal.person("Bea", None, project());
    let FailedTry { result: ended, .. } = heal.failed_try(&bea, "lift the leeks");
    let case = heal.the_case_of(ended);
    // Eve holds the reads at another place: there she sees nothing of the project.
    let eve = heal.person("Eve", Some(roles::GUEST), elsewhere());
    let there: Diagnostics = heal.vault.done_by(Some(eve.key), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default(), elsewhere());
    assert!(there.diagnostics.is_empty(), "another place shows no diagnostic of the project");
    assert_eq!(proofs_host::refused(heal.vault.call_as(&eve.key, verbs::CASE_GET, &CaseRef { case }, elsewhere())).word, words::NO_SUCH_CASE, "a case of another place reads as none");
    // At the project she holds no power: refused by the Grant.
    let refusal = heal.refused(Some(&eve), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_ne!(refusal.word, words::NO_SUCH_DIAGNOSTIC, "refused before the body: {refusal:?}");
    // A guest of the project sees the diagnostic.
    let gil = heal.person("Gil", Some(roles::GUEST), project());
    let here: Diagnostics = heal.done(Some(&gil), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(here.diagnostics.iter().map(|seen| seen.diagnostic).collect::<Vec<_>>(), vec![filed.diagnostic]);
}

/// The erase reaches everything, with the pack's body switched off: an issue's note sits in Memory's document and
/// nowhere else (the write's kept answer holds ids and states), and the Owner's erase of the issue leaves no word of
/// it in any stored row.
#[test]
fn the_owners_erase_of_an_issue_leaves_no_word_of_its_note_in_any_stored_row_with_the_packs_body_switched_off() {
    let mut heal = Heal::open();
    let gil = heal.person("Gil", Some(roles::GUEST), project());
    let report = pack_self_heal::forms::ReportArgs { category: pack_self_heal::issue::IssueCategory::Context, subject: "tasks.ask".into(), note: "the quince espalier lost its labels".into(), fix: None, refs: Vec::new(), follows: None };
    let filed: pack_self_heal::forms::Reported = heal.done(Some(&gil), verbs::REPORT, &report);
    assert_eq!(heal.holding(b"quince espalier"), ["memory.document (memory.document_edit)"], "the note sits in the issue's document and nowhere else");
    proofs_host::done(heal.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_self_heal::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    heal.vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, filed.issue), project());
    assert!(heal.holding(b"quince espalier").is_empty(), "no row holds a word of the erased issue");
}

/// The moves of an issue, a diagnostic and a case, each refused in the pack's own word out of turn or by the wrong
/// person: the reporter alone withdraws; the writer of a finding does not close it; a closed case is reopened before
/// it is noted; a case is handed to a person through `tasks.ask` at its place.
#[test]
fn the_moves_of_an_issue_a_diagnostic_and_a_case_keep_their_rules() {
    use pack_self_heal::forms::{CaseHandArgs, CaseMoved, CaseNoteArgs, CaseRef, CaseState, DiagnosticClosed, DiagnosticRef, IssueMoved, IssueRef, IssueState, Reported, ReportArgs};
    let mut heal = Heal::open();
    let gil = heal.person("Gil", Some(roles::GUEST), project());
    let gwen = heal.person("Gwen", Some(roles::GUEST), project());
    let report = ReportArgs { category: pack_self_heal::issue::IssueCategory::Tool, subject: "heal.observe".into(), note: "a note".into(), fix: None, refs: Vec::new(), follows: None };
    let filed: Reported = heal.done(Some(&gil), verbs::REPORT, &report);
    let again: Reported = heal.done(Some(&gil), verbs::REPORT, &report);
    assert_eq!((again.issue, again.already_stood), (filed.issue, true), "the same open report is the same issue");
    let withdraw = IssueRef { issue: filed.issue };
    assert_eq!(heal.refused(Some(&gwen), verbs::ISSUE_CLOSE, &withdraw).word, words::NOT_THE_REPORTER);
    let refusal = heal.refused(Some(&gwen), verbs::ISSUE_DISMISS, &withdraw);
    assert_ne!(refusal.word, words::WRONG_STATE, "a guest holds no power to dismiss another's issue: {refusal:?}");
    let closed: IssueMoved = heal.done(Some(&gil), verbs::ISSUE_CLOSE, &withdraw);
    assert_eq!(closed.state, IssueState::Withdrawn);
    let next: Reported = heal.done(Some(&gil), verbs::REPORT, &report);
    assert_ne!(next.issue, filed.issue, "a later report of the same fault is a new issue");
    let listed: pack_self_heal::forms::Issues = heal.done(Some(&gil), verbs::ISSUES_LIST, &pack_self_heal::forms::IssuesArgs { subject: None, state: Some(IssueState::Open) });
    assert_eq!(listed.issues.iter().map(|seen| (seen.issue, seen.follows)).collect::<Vec<_>>(), vec![(next.issue, Some(filed.issue))], "linked to the old one");

    let sam = heal.person("Sam", Some(roles::STEWARD), project());
    let dismissed: IssueMoved = heal.done(Some(&sam), verbs::ISSUE_DISMISS, &IssueRef { issue: next.issue });
    assert_eq!(dismissed.state, IssueState::NoFault, "a diagnoser closes it as no fault");
    // A person closes a finding of their own (only a model's is closed by another); a closed one is closed.
    let finding: Observed = heal.done(Some(&sam), verbs::OBSERVE, &a_finding(2, None));
    let own = DiagnosticRef { diagnostic: finding.diagnostic, case: None };
    let closed: DiagnosticClosed = heal.done(Some(&sam), verbs::DIAGNOSTIC_CLOSE, &own);
    assert_eq!(closed.diagnostic, finding.diagnostic);
    assert_eq!(heal.refused(None, verbs::DIAGNOSTIC_CLOSE, &own).word, words::ALREADY_CLOSED);

    let bea = heal.person("Bea", None, project());
    let FailedTry { result: ended, .. } = heal.failed_try(&bea, "earth up the potatoes");
    let case = heal.the_case_of(ended);
    let handed: CaseMoved = heal.done(None, verbs::CASE_HAND, &CaseHandArgs { case, to: bea.id });
    assert_eq!(handed.state, CaseState::Handed);
    let ask = handed.ask.expect("tasks.ask gave a handle");
    let asked: pack_tasks::forms::TaskSeen = heal.done(Some(&bea), pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task: ask });
    assert_eq!(asked.ask.map(|ask| ask.spec.who), Some(vec![bea.id]), "the ask names the one the case was handed to");
    let _: CaseMoved = heal.done(None, verbs::CASE_CLOSE, &CaseRef { case });
    let note = CaseNoteArgs { case, cause: "flooded_tray".into(), refs: Vec::new() };
    assert_eq!(heal.refused(Some(&sam), verbs::CASE_NOTE, &note).word, words::WRONG_STATE);
    let reopened: CaseMoved = heal.done(None, verbs::CASE_REOPEN, &CaseRef { case });
    assert_eq!(reopened.state, CaseState::Open);
    let noted: CaseMoved = heal.done(Some(&sam), verbs::CASE_NOTE, &note);
    assert_eq!(noted.state, CaseState::Diagnosed);
}

/// A diagnostic about a person or an agent (its actor) is a row under that one's id, read by anyone in its place (its
/// source is the place's anchor), and goes with their erase, its close and its label with it (the lead's ruling on
/// HEAL-RECORD-OF-ACTOR, the first build's rule); a finding about nobody stands.
#[test]
fn a_diagnostic_about_an_agent_is_listed_at_its_place_and_goes_with_the_erase_of_that_agent_and_one_about_nobody_stands() {
    use pack_self_heal::forms::{DiagnosticRef, LabelArgs, Labelled};
    let mut heal = Heal::open();
    let finder = heal.agent("Finder", project());
    let about = pack_self_heal::forms::ObserveArgs { actor: Some(finder.id), ..a_finding(2, None) };
    let filed: Observed = heal.done(None, verbs::OBSERVE, &about);
    let nobody: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let about = DiagnosticRef { diagnostic: filed.diagnostic, case: None };
    let _: Labelled = heal.done(None, verbs::LABEL, &LabelArgs { finding: about.clone(), real: true });
    // Its close is a later row under the finding's own key (`<finding>/closed`, 122 bytes): a second close is refused.
    let _: pack_self_heal::forms::DiagnosticClosed = heal.done(None, verbs::DIAGNOSTIC_CLOSE, &about);
    assert_eq!(heal.refused(None, verbs::DIAGNOSTIC_CLOSE, &about).word, words::ALREADY_CLOSED, "the close under the agent's finding is read back");
    // A finding about the agent is a row at the place, listed for its readers; its label and close are written from it.
    let about_finder = |heal: &mut Heal| {
        let under = heal.stored().into_iter().filter(|(key, _)| key.table == pack_self_heal::kinds::DIAGNOSTIC_OF_ACTOR && key.key.starts_with(&finder.id.to_stored())).map(|(key, _)| key.key.len()).collect::<Vec<_>>();
        (under.iter().filter(|len| **len == 115).count(), under.iter().filter(|len| **len == 122).count(), under.iter().filter(|len| **len > 161).count())
    };
    assert_eq!(about_finder(&mut heal), (1, 1, 1), "the finding under the agent's id, its close and its label");
    let listed: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(listed.diagnostics.len(), 2, "a finding about an actor is listed at its place");
    assert_eq!(listed.diagnostics.iter().find(|seen| seen.actor == Some(finder.id)).map(|seen| seen.state), Some(pack_self_heal::forms::DiagnosticState::Closed), "and reads as closed by the later row");
    let gwen = heal.person("Gwen", Some(roles::GUEST), project());
    let guests: Diagnostics = heal.done(Some(&gwen), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert!(guests.diagnostics.iter().any(|seen| seen.actor == Some(finder.id)), "the place's: a guest at the place reads it");
    heal.vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, finder.id), core_vault::log::log_place());
    assert_eq!(about_finder(&mut heal), (0, 0, 0), "gone with the agent, the close and the label with the finding");
    let left: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(left.diagnostics.iter().map(|seen| seen.diagnostic).collect::<Vec<_>>(), vec![nobody.diagnostic], "the finding about nobody stands");
}

/// An act stays where it was judged: the same finding filed at two places is two rows with the same id, each listed
/// at its own place, and a close at one leaves the other open.
#[test]
fn the_same_finding_at_two_places_is_two_rows_and_a_close_at_one_leaves_the_other() {
    use pack_self_heal::forms::{DiagnosticClosed, DiagnosticRef, DiagnosticState};
    let mut heal = Heal::open();
    let here: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let there: Observed = heal.vault.owner(verbs::OBSERVE, &a_finding(2, None), elsewhere());
    assert_eq!((here.diagnostic, here.already_stood, there.already_stood), (there.diagnostic, false, false), "one id, two rows");
    assert_eq!(heal.memory_rows_of(&pack_self_heal::kinds::DIAGNOSTIC).len(), 2);
    let _: DiagnosticClosed = heal.vault.owner(verbs::DIAGNOSTIC_CLOSE, &DiagnosticRef { diagnostic: there.diagnostic, case: None }, elsewhere());
    let listed: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(listed.diagnostics.iter().map(|seen| seen.state).collect::<Vec<_>>(), vec![DiagnosticState::Open], "the project's own stays open");
}

/// The old recurrence index (OLD `self_heal/issue_work/recurrence_index.rs`): a report lands on the OPEN issue of
/// its key. After the first issue is closed, the next report opens ONE follow-up, and every later report while it
/// stands open lands on it; when that one is closed too, the next follows it.
#[test]
fn a_report_repeated_after_its_issue_is_closed_lands_on_one_open_follow_up() {
    use pack_self_heal::forms::{IssueMoved, IssueRef, ReportArgs, Reported};
    let mut heal = Heal::open();
    let report = ReportArgs { category: pack_self_heal::issue::IssueCategory::Tool, subject: "tasks.fail".into(), note: "the moss rake answers nothing".into(), fix: None, refs: Vec::new(), follows: None };
    let first: Reported = heal.done(None, verbs::REPORT, &report);
    let _: IssueMoved = heal.done(None, verbs::ISSUE_CLOSE, &IssueRef { issue: first.issue });
    let follow_up: Reported = heal.done(None, verbs::REPORT, &report);
    assert_ne!(follow_up.issue, first.issue, "a closed issue is followed by a new one");
    let repeat: Reported = heal.done(None, verbs::REPORT, &report);
    assert_eq!((repeat.issue, repeat.already_stood), (follow_up.issue, true), "a repeat lands on the open follow-up: no second open issue of one fault");
    let _: IssueMoved = heal.done(None, verbs::ISSUE_CLOSE, &IssueRef { issue: follow_up.issue });
    let next: Reported = heal.done(None, verbs::REPORT, &report);
    let issues: pack_self_heal::forms::Issues = heal.done(None, verbs::ISSUES_LIST, &pack_self_heal::forms::IssuesArgs::default());
    let chain: Vec<_> = issues.issues.iter().map(|seen| (seen.issue, seen.state, seen.follows)).collect();
    use pack_self_heal::forms::IssueState::{Open, Withdrawn};
    assert_eq!(chain, vec![(first.issue, Withdrawn, None), (follow_up.issue, Withdrawn, Some(first.issue)), (next.issue, Open, Some(follow_up.issue))], "three issues, each following the one before, one open");
}

/// The moment a finding is valid from is a required part of its canonical body (OLD
/// `oneiron-store/src/diagnostic_record/event.rs`): a filing without it is refused with a word; the same content at
/// another moment is another row with another id, and at the same moment one row.
#[test]
fn a_finding_without_its_moment_is_refused_and_the_same_content_at_another_moment_is_another_row() {
    let mut heal = Heal::open();
    let unsaid = pack_self_heal::forms::ObserveArgs { valid_from: None, ..a_finding(2, None) };
    assert_eq!(heal.refused(None, verbs::OBSERVE, &unsaid).word, pack_self_heal::words::DRAFT_REFUSED);
    let at = |moment: u64| pack_self_heal::forms::ObserveArgs { valid_from: Some(core_pack_api::rows::scope::Moment(moment)), ..a_finding(2, None) };
    let early: Observed = heal.done(None, verbs::OBSERVE, &at(1_000));
    let late: Observed = heal.done(None, verbs::OBSERVE, &at(2_000));
    let again: Observed = heal.done(None, verbs::OBSERVE, &at(1_000));
    assert_ne!(early.diagnostic, late.diagnostic, "another moment, another id");
    assert_eq!((again.diagnostic, again.already_stood), (early.diagnostic, true), "the same moment, one row");
    assert_eq!(heal.memory_rows_of(&pack_self_heal::kinds::DIAGNOSTIC).len(), 2);
}

/// `heal.report_blocked` comes from the holder of a live try: `tasks.get`, judged at the call's place for the caller,
/// must show the task with that try live and held by the caller. A task not there, another's try, a try that is not
/// the task's live one: one refusal, the same word, so it tells nothing of a task the caller is not shown. (An
/// agent's blocked report is held with no ask open to the Owner on this vault: HEAL-AGENT-ASK, LEAD.md.)
#[test]
fn a_blocked_report_names_the_callers_own_live_try_or_is_refused_with_one_word() {
    use pack_self_heal::forms::{BlockedArgs, DiagnosticState, Reported};
    use pack_tasks::forms::{CreateArgs, Created, Moved, TaskRef};
    let mut heal = Heal::open();
    let gwen = heal.person("Gwen", Some(roles::GUEST), project());
    let bea = heal.person("Bea", None, project());
    let task = heal.done::<_, Created>(None, pack_tasks::verbs::CREATE, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("label the cold frame") }).task;
    let accepted: Moved = heal.done(Some(&bea), pack_tasks::verbs::ACCEPT, &TaskRef { task });
    let try_id = accepted.attempt.expect("her accept opened a try");
    let blocked = |task, try_id| BlockedArgs { category: pack_self_heal::issue::IssueCategory::Permission, subject: "tasks.finish".into(), task, try_id, detail: "the potting shed is locked".into(), refs: Vec::new() };
    let made_up = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("heal.tests"), &[b"no task"]);
    assert_eq!(heal.refused(Some(&gwen), verbs::REPORT_BLOCKED, &blocked(task, try_id)).word, words::NO_SUCH_TRY, "another's try");
    assert_eq!(heal.refused(Some(&gwen), verbs::REPORT_BLOCKED, &blocked(made_up, try_id)).word, words::NO_SUCH_TRY, "a task that is not there: the same word");
    assert_eq!(heal.refused(Some(&bea), verbs::REPORT_BLOCKED, &blocked(task, made_up)).word, words::NO_SUCH_TRY, "a try that is not the task's live one");
    let filed: Reported = heal.done(Some(&bea), verbs::REPORT_BLOCKED, &blocked(task, try_id));
    let listed: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(listed.diagnostics.iter().map(|seen| (seen.diagnostic, seen.class.as_str(), seen.tier, seen.state, seen.writer)).collect::<Vec<_>>(), vec![(filed.diagnostic.expect("a finding beside the issue"), "agent_blocked", 3, DiagnosticState::Open, bea.id)], "the holder files it; a person's finding is open");
}

/// NEED HEAL-ENTITY-ID, the tripwire: the pack spells Memory's rule for an entity's and a record's id again (to find
/// a case or a finding before it writes); the ids it spells are the ids Memory answered from its put, the stored keys.
/// If Memory's rule changes, this test fails before a second case or a second finding is written silently.
#[test]
fn the_ids_the_pack_spells_for_a_case_and_a_finding_are_the_ids_memory_answers_from_its_put() {
    let mut heal = Heal::open();
    let bea = heal.person("Bea", None, project());
    let FailedTry { result, .. } = heal.failed_try(&bea, "thin the carrots");
    heal.vault.ticks(2);
    let ids = |rows: Vec<(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)>| rows.into_iter().filter_map(|(key, _)| core_pack_api::base::fingerprint::Id::from_stored(&key.key)).collect::<Vec<_>>();
    let cases = ids(heal.memory_rows_of(&pack_self_heal::kinds::CASE));
    assert_eq!(cases, vec![pack_self_heal::case_of_try(result)], "the case's id, as Memory put it");
    let filed: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let findings = ids(heal.memory_rows_of(&pack_self_heal::kinds::DIAGNOSTIC));
    assert_eq!(findings, vec![pack_self_heal::diagnostic_record_of(filed.diagnostic, None, None, &project())], "the finding's record id, as Memory put it");
}

/// A repair of a finding about an actor is written from that finding's own row (an entity from the pack's own plain
/// row), which is itself written from the case it is kept under: Memory's lineage of the repair names the finding, so
/// Memory shows it only to a reader of the finding and of its case; the erase of the case takes the finding, its
/// label, its close and the repair, and the erase of the actor takes a finding under no case and its repair.
#[test]
fn a_repair_of_a_finding_about_an_actor_is_written_from_that_finding_and_goes_with_the_erase_of_its_case_or_its_actor() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    use pack_self_heal::forms::{DiagnosticClosed, DiagnosticRef, LabelArgs, Labelled, Mended, MendedBy, ObserveArgs, RepairLinkArgs, RepairMoved};
    use pack_self_heal::kinds;
    let mut heal = Heal::open();
    let finder = heal.agent("Finder", project());
    let bea = heal.person("Bea", None, project());
    let FailedTry { task, result: ended, .. } = heal.failed_try(&bea, "net the brassicas");
    let case = heal.the_case_of(ended);
    let under: Observed = heal.done(None, verbs::OBSERVE, &ObserveArgs { actor: Some(finder.id), ..a_finding(2, Some(case)) });
    let free: Observed = heal.done(None, verbs::OBSERVE, &ObserveArgs { actor: Some(finder.id), valid_from: Some(core_pack_api::rows::scope::Moment(2_000)), ..a_finding(2, None) });
    let kept_under = DiagnosticRef { diagnostic: under.diagnostic, case: Some(case) };
    let _: Labelled = heal.done(None, verbs::LABEL, &LabelArgs { finding: kept_under.clone(), real: true });
    let _: DiagnosticClosed = heal.done(None, verbs::DIAGNOSTIC_CLOSE, &kept_under);
    let by = MendedBy::Proposal(Id::of(Purpose::new("heal.tests"), &[b"a proposal"]));
    let _: RepairMoved = heal.done(None, verbs::REPAIR_LINK, &RepairLinkArgs { mends: Mended::Diagnostic { diagnostic: under.diagnostic, case: Some(case) }, by: by.clone() });
    let _: RepairMoved = heal.done(None, verbs::REPAIR_LINK, &RepairLinkArgs { mends: Mended::Diagnostic { diagnostic: free.diagnostic, case: None }, by });
    let repairs = heal.memory_rows_of(&kinds::REPAIR);
    assert_eq!(repairs.len(), 2, "one repair of each finding");
    let case_key = RowKey::by_id(TABLE_ENTITY, case);
    let rows = heal.stored();
    let lineage_names_the_case = |of: &RowKey| rows.iter().any(|(key, row)| key.table.as_str() == "memory.lineage" && proofs_host::holds(&key.key, &of.key) && proofs_host::holds(&row.body, &case_key.key));
    assert_eq!(repairs.iter().filter(|(key, _)| lineage_names_the_case(key)).count(), 1, "the lineage of the repair of the finding kept under the case names that finding, and so the case; the other names its own finding");
    let under_finder = |rows: &[(RowKey, core_pack_api::rows::store::Row)]| rows.iter().filter(|(key, _)| key.table == kinds::DIAGNOSTIC_OF_ACTOR && key.key.starts_with(&finder.id.to_stored())).map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let kept: Vec<RowKey> = under_finder(&rows).into_iter().filter(|key| proofs_host::holds(&key.key, &case.to_stored())).collect();
    assert_eq!(kept.len(), 3, "the finding under the case, its label and its close");
    assert!(kept.iter().all(|key| rows.iter().any(|(lineage, _)| lineage.table.as_str() == "memory.lineage" && proofs_host::holds(&lineage.key, &key.key))), "each is a derived row: Memory shows it to the readers of its sources alone");
    proofs_host::done(heal.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_self_heal::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    heal.vault.erase(&RowKey::by_id(TABLE_ENTITY, task), project());
    let rows = heal.stored();
    assert!(!rows.iter().any(|(key, _)| key == &case_key), "the erase of the task took the case");
    assert_eq!(under_finder(&rows).len(), 1, "and every row about the agent kept under the case; the finding under no case stands");
    assert_eq!(heal.memory_rows_of(&kinds::REPAIR).len(), 1, "and the repair of the finding kept under it; the repair of the finding under no case stands");
    heal.vault.erase(&RowKey::by_id(TABLE_ENTITY, finder.id), core_vault::log::log_place());
    assert_eq!((under_finder(&heal.stored()).len(), heal.memory_rows_of(&kinds::REPAIR).len()), (0, 0), "the agent's erase takes the finding under no case and its repair");
}
