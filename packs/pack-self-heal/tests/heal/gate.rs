//! One test per sentence of the gate (the brief's section 6) that the core lets pass, named as the sentence. The
//! sentences that do not pass are in `NOTES.md` with the need that stops them; no test stands in for them.

use super::harness::{FailedTry, Heal, a_finding, field, project};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_self_heal::forms::{CaseRef, CaseSeen, CaseState, DiagnosticRow, DiagnosticState, Diagnostics, DiagnosticsArgs, IssueSeen, Issues, IssuesArgs, Mended, MendedBy, Observed, RepairLinkArgs, RepairMoved, RepairSettleArgs, RepairState, ReportArgs, Reported, Settle};
use pack_self_heal::issue::IssueCategory;
use pack_self_heal::{PACK, case_of_try, declaration, kinds, verbs, words};
use pack_tasks::forms::{TaskRef, TaskSeen};
use proofs_host::done;

/// Sentence 1 IN PART: its last clause, "the agent's next act is not held", is NOT PASSED: on this vault every act of
/// an agent is held for the Owner (HEAL-AGENT-ASK, NOTES.md), the second filing too.
#[test]
fn an_agent_files_a_diagnostic_saying_tier_1_and_the_stored_row_is_tier_2_with_no_text_and_the_same_content_is_one_row() {
    let mut heal = Heal::open();
    let agent = heal.agent("Finder", project());
    // On this vault Check-in asks the Owner for an agent's act, also under his never-ask row (HEAL-AGENT-ASK): he says
    // yes through the core's own ask, as the set-up's helper does.
    let first = heal.agent_act(&agent, verbs::OBSERVE, &a_finding(1, None));
    assert_eq!(first, Some(pack_self_heal::receipts::OBSERVED), "the diagnostic is filed");
    let seen: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(seen.diagnostics.iter().map(|seen| (seen.tier, seen.state, seen.writer)).collect::<Vec<_>>(), vec![(2, DiagnosticState::Proposed, agent.id)], "tier 1 is the pack's own job's alone; a model's finding lands as proposed");
    // The second filing of the same content by the agent: it ends done and writes no row (its answer, already
    // stood, reaches no one after an ask; its end is read from its receipt).
    let second = heal.agent_act_ended(&agent, verbs::OBSERVE, &a_finding(3, None)).expect("the second filing ends");
    assert_eq!(second.word, Some(pack_self_heal::receipts::OBSERVED), "the second filing is done, not refused");
    let written: Vec<_> = second.changed.iter().filter(|key| key.table == core_pack_api::rows::memory::TABLE_RECORD).collect();
    assert!(written.is_empty(), "the second filing wrote no row: {written:?}");
    let again: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(again, seen, "the same content filed twice is one row, its tier as first written");
    let rows = heal.memory_rows_of(&kinds::DIAGNOSTIC);
    assert_eq!(rows.len(), 1);
    // The answer of a filing of the same content where no ask stands between (the Owner's): it already stood.
    let answered: Observed = heal.done(None, verbs::OBSERVE, &a_finding(3, None));
    assert_eq!((answered.diagnostic, answered.already_stood, answered.tier, answered.state), (seen.diagnostics[0].diagnostic, true, 2, DiagnosticState::Proposed), "one row, already stood");
    assert_eq!(heal.memory_rows_of(&kinds::DIAGNOSTIC).len(), 1);
    let stored: DiagnosticRow = field(&rows[0].0, &rows[0].1, "diagnostic").expect("the record holds its form");
    assert_eq!(stored.tier, 2);
    // No text field: a detector or a coordinate that carries words is refused by the body's own check (G71).
    let prose = pack_self_heal::forms::ObserveArgs { detector: "the seed tray flooded".into(), ..a_finding(2, None) };
    // The body's own check, the same for every caller (the Owner's call reaches the body with no ask).
    assert_eq!(heal.refused(None, verbs::OBSERVE, &prose).word, words::DRAFT_REFUSED);
    let mut sentence = a_finding(2, None);
    sentence.replay.run_ref = Some("the run that went wrong".into());
    assert_eq!(heal.refused(None, verbs::OBSERVE, &sentence).word, words::DRAFT_REFUSED, "fix 6: a coordinate is an id, never prose");
    assert!(heal.holding(b"seed tray").is_empty(), "no word of a refused finding is kept");
    // The model that wrote the finding does not close it.
    let diagnostic = seen.diagnostics[0].diagnostic;
    let close = pack_self_heal::forms::DiagnosticRef { diagnostic, case: None };
    assert_eq!(heal.agent_act(&agent, verbs::DIAGNOSTIC_CLOSE, &close), Some(words::NOT_BY_THE_WRITER));
}


/// Sentence 2, the part the core lets pass: one case of the failed try's end, its task named and left unchanged. NOT
/// PASSED: "names the try" (HEAL-TRY-OF-FAIL), "and its checkpoint" (G15), the wake of the one `heal.case.route`
/// names (agent-dispatch is not in the build); NOTES.md.
#[test]
fn a_try_that_ends_failed_opens_after_one_tick_one_case_that_names_the_failed_result_and_the_task_is_unchanged() {
    let mut heal = Heal::open();
    let bea = heal.person("Bea", None, project());
    let FailedTry { task, attempt, result } = heal.failed_try(&bea, "prick out the seedlings");
    let before: TaskSeen = heal.done(None, pack_tasks::verbs::GET, &TaskRef { task });
    // The rows of the task (its entity, its rows under its id) and every receipt stored before the tick.
    let of_the_task = |heal: &mut Heal| heal.stored().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT || key.key.starts_with(&task.to_stored())).collect::<Vec<_>>();
    let stood = of_the_task(&mut heal);
    let receipts = heal.vault.ticks(1);
    assert!(receipts.iter().any(|r| r.verb == pack_self_heal::jobs::CASE_OPEN && r.word == Some(pack_self_heal::receipts::CASE_OPENED)), "the entry that hears opened a case: {receipts:?}");
    // `tasks.fail` names no try on its result (no verb of `tasks` ends a TRY as failed with the try named): the
    // result that ended the try stands for it, so the case names the result. "Names the try" is NOT PASSED
    // (HEAL-TRY-OF-FAIL); the two lines below turn round when `tasks` names the try.
    let case = case_of_try(result);
    let seen: CaseSeen = heal.done(None, verbs::CASE_GET, &CaseRef { case });
    assert_eq!((seen.case, seen.task, seen.try_id, seen.state, seen.assignee), (case, task, result, CaseState::Open, Some(bea.id)));
    assert_ne!(seen.try_id, attempt, "HEAL-TRY-OF-FAIL: the case names the failed result, not the try the accept opened");
    assert!(!matches!(heal.answer(None, verbs::CASE_GET, &CaseRef { case: case_of_try(attempt) }, project()), core_gate::types::CallAnswer::Done { .. }), "no case is kept under the try itself");
    let review: pack_self_heal::forms::FailureGroups = heal.done(None, verbs::FAILURES_REVIEW, &pack_self_heal::forms::ReviewArgs { agent: Some(bea.id) });
    assert_eq!(review.groups.iter().map(|group| (group.class.as_str(), group.cases.clone())).collect::<Vec<_>>(), vec![("try_failed", vec![case])], "the review groups the ended failure by class, for whose try it was");
    let owner: core_pack_api::base::fingerprint::Id = heal.vault.owner_person().into();
    let none: pack_self_heal::forms::FailureGroups = heal.done(None, verbs::FAILURES_REVIEW, &pack_self_heal::forms::ReviewArgs { agent: Some(owner) });
    assert!(none.groups.is_empty(), "another's review holds none of it");
    let after: TaskSeen = heal.done(None, pack_tasks::verbs::GET, &TaskRef { task });
    assert_eq!(after, before, "the task and its try are unchanged");
    let now = of_the_task(&mut heal);
    let changed: Vec<_> = stood.iter().filter(|row| !now.contains(row)).map(|(key, _)| key.table.to_string()).collect();
    assert!(changed.is_empty(), "the task's rows, its try's and every receipt stored before the tick are unchanged: {changed:?}");
    let cases = heal.stored().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.read::<core_pack_api::rows::memory::EntityBody>().is_some_and(|body| body.kind == kinds::CASE)).count();
    assert_eq!(cases, 1, "one case");
}

/// Sentence 4, the part the core lets pass: an owed case is opened once after a close and a reopen, and the same
/// finding filed again has the same id and writes no second row. The run of `heal.detect` over its window again is
/// NOT PASSED (G15).
#[test]
fn after_a_close_and_a_reopen_one_tick_opens_an_owed_case_once_and_the_same_finding_has_the_same_id_and_no_second_row() {
    let mut heal = Heal::open();
    let bea = heal.person("Bea", None, project());
    let FailedTry { result: ended, .. } = heal.failed_try(&bea, "net the brassicas");
    let first: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let case = case_of_try(ended);
    heal.vault.close();
    heal.vault.reopen();
    heal.vault.ticks(1);
    let _: CaseSeen = heal.done(None, verbs::CASE_GET, &CaseRef { case });
    heal.vault.close();
    heal.vault.reopen();
    heal.vault.ticks(1);
    let seen: CaseSeen = heal.done(None, verbs::CASE_GET, &CaseRef { case });
    assert_eq!(seen.try_id, ended);
    let again: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    assert_eq!((again.diagnostic, again.already_stood), (first.diagnostic, true));
    let rows = heal.stored();
    let cases = rows.iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.read::<core_pack_api::rows::memory::EntityBody>().is_some_and(|body| body.kind == kinds::CASE)).count();
    let findings = rows.iter().filter(|(key, row)| field::<DiagnosticRow>(key, row, "diagnostic").is_some()).count();
    assert_eq!((cases, findings), (1, 1), "one case and one diagnostic row");
}

/// Sentence 5, the part the core lets pass: the proposer of a repair is refused its settle, and another holder
/// settles it. A run of the proposer's lineage (G76) and the proof by clean windows (G15) are NOT PASSED.
#[test]
fn the_proposer_of_a_repair_is_refused_its_settle_and_another_holder_settles_it() {
    let mut heal = Heal::open();
    let bea = heal.person("Bea", None, project());
    let sam = heal.person("Sam", Some(roles::STEWARD), project());
    let ada = heal.person("Ada", Some(roles::ADMIN), project());
    let FailedTry { result: ended, .. } = heal.failed_try(&bea, "water the cold frame");
    let case = heal.the_case_of(ended);
    let proposal = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("heal.tests"), &[b"a proposal"]);
    let link = RepairLinkArgs { mends: Mended::Case(case), by: MendedBy::Proposal(proposal) };
    let linked: RepairMoved = heal.done(Some(&sam), verbs::REPAIR_LINK, &link);
    assert_eq!(linked.state, RepairState::Proposed);
    let again: RepairMoved = heal.done(Some(&sam), verbs::REPAIR_LINK, &link);
    assert_eq!(again, linked, "a second link of the same pair answers the first");
    let settle = RepairSettleArgs { mends: Mended::Case(case), repair: linked.repair, to: Settle::Applied };
    let act = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("heal.tests"), &[b"an act"]);
    let ada_as_proposer: RepairMoved = heal.done(Some(&ada), verbs::REPAIR_LINK, &RepairLinkArgs { mends: Mended::Case(case), by: MendedBy::Act(act) });
    assert_ne!(ada_as_proposer.repair, linked.repair, "another repair");
    let own = RepairSettleArgs { mends: Mended::Case(case), repair: ada_as_proposer.repair, to: Settle::Applied };
    assert_eq!(heal.refused(Some(&ada), verbs::REPAIR_SETTLE, &own).word, words::NOT_BY_THE_WRITER, "who proposed a repair does not settle it");
    let settled: RepairMoved = heal.done(Some(&ada), verbs::REPAIR_SETTLE, &settle);
    assert_eq!(settled.state, RepairState::Applied, "another holder settles it");
    assert_eq!(heal.refused(Some(&ada), verbs::REPAIR_SETTLE, &settle).word, words::WRONG_STATE);
}

/// Sentence 8, but "another Guest does not read it" (G82, pinned below as today's gap).
#[test]
fn a_guest_files_a_report_that_is_kept_and_listed_and_sent_nowhere_and_an_erase_of_a_try_reaches_its_case_and_its_diagnostics() {
    let mut heal = Heal::open();
    let gil = heal.person("Gil", Some(roles::GUEST), project());
    let gwen = heal.person("Gwen", Some(roles::GUEST), project());
    let report = ReportArgs { category: IssueCategory::Tool, subject: "tasks.fail".into(), note: "the moss rake answers nothing".into(), fix: None, refs: vec!["receipt:0001".into()], follows: None };
    let filed: Reported = heal.done(Some(&gil), verbs::REPORT, &report);
    let listed: Issues = heal.done(Some(&gil), verbs::ISSUES_LIST, &IssuesArgs::default());
    assert_eq!(listed.issues.iter().map(|seen: &IssueSeen| (seen.issue, seen.note.as_str())).collect::<Vec<_>>(), vec![(filed.issue, "the moss rake answers nothing")], "kept and listed for its reporter");
    // "Another guest does not read it" is NOT PASSED (G82): an entity at a place is shown to every reader there, and
    // no reader rule of the core says "its writer and the Owner" for a row of Memory. Today she reads it:
    let other: Issues = heal.done(Some(&gwen), verbs::ISSUES_LIST, &IssuesArgs::default());
    assert_eq!(other.issues.len(), 1, "G82: when the core gives a power over one's own rows, this turns round");
    // Nothing is sent: the pack declares no port and no outside request, and `maker-feedback` is not in the build.
    let decl = declaration();
    assert!(decl.ports_offered.is_empty() && decl.ports_filled.is_empty() && decl.requests.shapes.is_empty());

    // The erase of a try: the try lives in its task, whose erase takes the case and the diagnostics kept under it.
    let bea = heal.person("Bea", None, project());
    // While the try is live its holder files a blocked report: an issue that holds the task and the try, and a finding
    // about the reporter that names the try in its evidence only.
    let mut blocked: Option<Reported> = None;
    let FailedTry { task, result: ended, .. } = heal.failed_try_after(&bea, "stake the dahlias", |heal, task, try_id| {
        let args = pack_self_heal::forms::BlockedArgs { category: IssueCategory::Permission, subject: "tasks.finish".into(), task, try_id, detail: "the dahlia stakes are locked away".into(), refs: Vec::new() };
        blocked = Some(heal.done(Some(&bea), verbs::REPORT_BLOCKED, &args));
    });
    let blocked = blocked.expect("filed while the try was live");
    let case = heal.the_case_of(ended);
    let filed: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, Some(case)));
    let listed: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs { case: Some(case), ..DiagnosticsArgs::default() });
    assert_eq!(listed.diagnostics.iter().map(|seen| seen.diagnostic).collect::<Vec<_>>(), vec![filed.diagnostic]);
    // A label, a close and a repair of what is kept under the case: each written from the case or from the finding.
    let finding = pack_self_heal::forms::DiagnosticRef { diagnostic: filed.diagnostic, case: Some(case) };
    let _: pack_self_heal::forms::Labelled = heal.done(None, verbs::LABEL, &pack_self_heal::forms::LabelArgs { finding: finding.clone(), real: true });
    let _: pack_self_heal::forms::DiagnosticClosed = heal.done(None, verbs::DIAGNOSTIC_CLOSE, &finding);
    let proposal = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("heal.tests"), &[b"a proposal"]);
    let _: RepairMoved = heal.done(None, verbs::REPAIR_LINK, &RepairLinkArgs { mends: Mended::Case(case), by: MendedBy::Proposal(proposal) });
    let kept = |heal: &mut Heal| [kinds::DIAGNOSTIC, kinds::LABEL, kinds::REPAIR].map(|kind| heal.memory_rows_of(&kind).len());
    assert_eq!(kept(&mut heal), [2, 1, 1], "the finding and its close, the label, the repair");
    let case_key = RowKey::by_id(TABLE_ENTITY, case);
    assert!(heal.stored().iter().any(|(key, _)| key == &case_key), "the case stands before the erase");
    done(heal.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    heal.vault.erase(&RowKey::by_id(TABLE_ENTITY, task), project());
    let rows = heal.stored();
    assert!(!rows.iter().any(|(key, _)| key == &case_key), "the erase reached the case");
    let left: Vec<String> = rows.iter().filter(|(key, _)| key.table.as_str().starts_with("heal.") && key.key.starts_with(&case.to_stored())).map(|(key, _)| key.table.to_string()).collect();
    assert!(left.is_empty(), "no row of the pack kept under the case is left: {left:?}");
    assert_eq!(kept(&mut heal), [0, 0, 0], "the erase reached every row written from the case, and from those");
    // NOT PASSED, pinned as TODAY's (G135): the erase of a try does not reach a row that names the try only in what
    // it holds. The blocked report's issue (it holds the task and the try) is the reporter's row, and its finding is
    // kept under the reporter: neither is written from the task, so both are left. When the core gives a row its
    // receipts and tries as sources (G135), this turns round.
    let rows = heal.stored();
    assert!(rows.iter().any(|(key, _)| key == &RowKey::by_id(TABLE_ENTITY, blocked.issue)), "G135, today: the issue that holds the erased task and its try is left");
    let findings_of_bea = rows.iter().filter(|(key, _)| key.table == kinds::DIAGNOSTIC_OF_ACTOR && key.key.starts_with(&bea.id.to_stored()) && key.key.len() == 115).count();
    assert_eq!(findings_of_bea, 1, "G135, today: the blocked finding that names the erased try in its evidence is left");
    assert!(blocked.diagnostic.is_some(), "the blocked report filed that finding");
}

/// Sentence 9: the losses, as the declaration states them. No hold of money, no outside request, no verb that erases
/// or rewrites (a diagnostic is closed by a later row), no verb that touches a Grant, a roster or a key.
#[test]
fn the_pack_takes_no_money_makes_no_outside_request_erases_nothing_and_touches_no_grant_roster_or_key() {
    let decl = declaration();
    assert!(decl.requests.shapes.is_empty() && decl.ports_offered.is_empty() && decl.ports_filled.is_empty(), "no outside request");
    assert!(decl.verbs.iter().all(|verb| verb.money.is_none() && verb.losses.is_empty()), "no verb declares money or a loss");
    assert!(decl.effects.iter().all(|effect| !effect.guarded), "no guarded effect");
    assert!(decl.verbs.iter().all(|verb| verb.name.as_str().starts_with("heal.")), "every verb is the pack's own: none of the core's grant, people or setting verbs");
    assert!(decl.grant_asked.powers.iter().all(|power| !power.as_str().starts_with("grant.") && !power.as_str().starts_with("people.") && !power.as_str().starts_with("setting.")), "the Grant it asks for itself names no Grant, roster or key power");
}

/// The rows of the pack's own kinds as they are stored: its tables, and its records and entities in Memory's tables.
fn rows_of_the_pack(heal: &mut Heal) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let mine = [kinds::DIAGNOSTIC, kinds::LABEL, kinds::REPAIR, kinds::CASE, kinds::ISSUE];
    heal.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("heal.") || mine.iter().any(|kind| field_of_kind(key, row, kind))).collect()
}

fn field_of_kind(key: &RowKey, row: &core_pack_api::rows::store::Row, kind: &core_pack_api::base::register::Name) -> bool {
    match key.table {
        ref table if table == &core_pack_api::rows::memory::TABLE_RECORD => &row.kind == kind,
        ref table if table == &TABLE_ENTITY => row.read::<core_pack_api::rows::memory::EntityBody>().is_some_and(|body| &body.kind == kind),
        _ => false,
    }
}

/// Sentence 9, data with no copy, RUN through the verbs: a diagnostic is labelled twice, a repair of it linked and
/// settled, and the diagnostic closed; after each verb every row of the pack stored before it is stored with the same
/// bytes, and the verb wrote a later row beside it.
#[test]
fn a_diagnostic_is_labelled_closed_and_its_repair_settled_by_later_rows_and_no_row_of_the_pack_is_written_again() {
    use pack_self_heal::forms::{DiagnosticClosed, DiagnosticRef, LabelArgs, Labelled};
    let mut heal = Heal::open();
    let sam = heal.person("Sam", Some(roles::STEWARD), project());
    let ada = heal.person("Ada", Some(roles::ADMIN), project());
    let filed: Observed = heal.done(Some(&sam), verbs::OBSERVE, &a_finding(2, None));
    let finding = DiagnosticRef { diagnostic: filed.diagnostic, case: None };
    let mut before = rows_of_the_pack(&mut heal);
    let mut after_each = |heal: &mut Heal, verb: &str| {
        let after = rows_of_the_pack(heal);
        let changed: Vec<String> = before.iter().filter(|stood| !after.contains(stood)).map(|(key, _)| format!("{}:{}", key.table, core_pack_api::base::hex::encode(&key.key))).collect();
        assert!(changed.is_empty(), "{verb}: a row stored before it is written again or gone: {changed:?}");
        assert_eq!(after.len(), before.len() + 1, "{verb}: one later row stands beside");
        before = after;
    };
    let _: Labelled = heal.done(Some(&ada), verbs::LABEL, &LabelArgs { finding: finding.clone(), real: true });
    after_each(&mut heal, "heal.label");
    let _: Labelled = heal.done(Some(&ada), verbs::LABEL, &LabelArgs { finding: finding.clone(), real: false });
    after_each(&mut heal, "a later heal.label");
    let proposal = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("heal.tests"), &[b"a proposal"]);
    let link = RepairLinkArgs { mends: Mended::Diagnostic { diagnostic: filed.diagnostic, case: None }, by: MendedBy::Proposal(proposal) };
    let linked: RepairMoved = heal.done(Some(&sam), verbs::REPAIR_LINK, &link);
    after_each(&mut heal, "heal.repair.link");
    let settled: RepairMoved = heal.done(Some(&ada), verbs::REPAIR_SETTLE, &RepairSettleArgs { mends: link.mends.clone(), repair: linked.repair, to: Settle::Applied });
    assert_eq!(settled.state, RepairState::Applied);
    after_each(&mut heal, "heal.repair.settle");
    let closed: DiagnosticClosed = heal.done(Some(&ada), verbs::DIAGNOSTIC_CLOSE, &finding);
    after_each(&mut heal, "heal.diagnostic.close");
    let listed: Diagnostics = heal.done(None, verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(listed.diagnostics.iter().map(|seen| (seen.diagnostic, seen.state, seen.valid_to)).collect::<Vec<_>>(), vec![(filed.diagnostic, DiagnosticState::Closed, Some(closed.valid_to))], "the later row closes it");
    let again: RepairMoved = heal.done(Some(&sam), verbs::REPAIR_LINK, &link);
    assert_eq!(again.state, RepairState::Applied, "the repair reads as its latest settle");
    let refiled: Observed = heal.done(Some(&sam), verbs::OBSERVE, &a_finding(2, None));
    assert_eq!((refiled.already_stood, refiled.state), (true, DiagnosticState::Closed));
}
