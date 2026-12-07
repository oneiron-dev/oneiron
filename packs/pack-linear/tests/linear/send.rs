//! PUSH-PROOF: a send that really leaves. Linear's `POST /graphql` stands on this machine's loopback under Linear's
//! own host (`Build::reaching`), the Owner keeps a made-up login with the core's verb bound to the pack's one account
//! id, and every request is counted at the stand-in, before a close and after the reopen.

use crate::home;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_gate::effect::rows::IntentRow;
use core_secret::broker::{Binding, Destination, Placement, RequestClass};
use core_secret::custody::CustodyReceipt;
use pack_linear::forms::{BindArgs, ConnectArgs, Connected, Field, LinkRow, LinkState, MappingSeen, PushArgs, TaskRef};
use pack_linear::wire::HOST;
use pack_linear::{JOB_PULL, account_id, body, declaration, keys, kinds, verbs, words};
use pack_tasks::forms::{CreateArgs, Created, ReviseArgs};
use proofs_host::{Answer, Build, Route, Seen, Service, Vault};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// A made-up login: never a real key.
const KEPT: &str = "stand-in-token-0001";
const TEAM: &str = "team-1";
/// The team's default state, which no entry of `linear.status_map` names.
const DEFAULT_STATE: &str = "state-backlog";

/// Linear's GraphQL endpoint as the provider answers an `issueCreate` (the SDK schema's `IssueCreateInput.id` and
/// `teamId`, `IssuePayload.success` and `issue`): the issue under the id asked, in the team asked, in the team's
/// default state, with no assignee and priority 0. A personal API key is sent bare in `Authorization`; any other
/// value is answered 401 as Linear answers it. Every create it took is kept, in order.
fn linear(created: Arc<Mutex<Vec<Value>>>) -> Service {
    Service::start(vec![Route::new("POST", "/graphql", move |seen: &Seen| {
        if seen.header("authorization") != Some(KEPT) {
            return Answer::new(401, json!({ "errors": [{ "message": "Authentication required, not authenticated", "extensions": { "code": "AUTHENTICATION_ERROR" } }] }).to_string());
        }
        let asked: Value = serde_json::from_slice(&seen.body).unwrap_or_default();
        if !asked["query"].as_str().unwrap_or_default().contains("issueCreate") {
            return Answer::new(200, json!({ "data": { "issues": { "nodes": [], "pageInfo": { "hasPreviousPage": false, "startCursor": null } } } }).to_string());
        }
        let input = asked["variables"]["input"].clone();
        let mut made = created.lock().expect("the stand-in's list");
        made.push(input.clone());
        let issue = json!({ "id": input["id"], "identifier": format!("ENG-{}", made.len()), "updatedAt": "2026-12-03T00:00:00.000Z", "title": input["title"], "description": input["description"], "priority": 0, "team": { "id": input["teamId"] }, "state": { "id": DEFAULT_STATE }, "assignee": null });
        Answer::new(200, json!({ "data": { "issueCreate": { "success": true, "issue": issue } } }).to_string())
    })])
}

/// A rooted vault with this pack and the real `tasks`, whose network leads Linear's host to the stand-in; the team
/// set, a login kept by the Owner for the pack's one account (bound for `linear.push` and `linear.pull`, placed as
/// Linear reads a personal key) and connected. Nothing by hand: no Grant given, no hold lifted.
fn connected(service: &Service) -> Vault {
    let build = Build::default().with_pack(declaration(), body()).with_pack(pack_tasks::declaration(), pack_tasks::body()).reaching(HOST, service);
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    proofs_host::done(vault.set(None, keys::TEAM, SettingValue::Text(TEAM.into())), &Name::new("setting.set"));
    let bindings = [verbs::PUSH, JOB_PULL].map(|purpose| Binding { account: account_id(), destination: Destination { host: HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::Header("authorization".into()), paid: false, value: KEPT.as_bytes().to_vec() }, core_vault::log::log_place());
    let _: Connected = vault.owner(verbs::CONNECT, &ConnectArgs { login: kept.secret.0 }, home());
    vault
}

/// The same, with this pack named the tracker of `tasks` (`tasks.tracker.filler`, a risky key: the Owner's own act):
/// `tasks` tells it every change of a task from now on.
fn connected_as_the_tracker(service: &Service) -> Vault {
    let mut vault = connected(service);
    let filler = vault.set(None, Name::new("tasks.tracker.filler"), SettingValue::Text("linear".into()));
    vault.done_or_confirmed(filler, &Name::new("setting.set"));
    vault
}

/// Ticks whose only refusal is a try of the owed push's work that waits on its held push (page 19 of the core).
fn ticks_waiting_on_the_owner(vault: &mut Vault, n: usize) {
    let (_, refusals) = vault.ticks_and_refusals(n);
    assert!(refusals.iter().all(|r| r.word.as_str() == "gate.work_entry_guarded"), "{refusals:?}");
}

/// The task's link as stored, read after a close; the vault is opened again.
fn stored_link(vault: &mut Vault, task: Id) -> LinkRow {
    let links: Vec<LinkRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::LINK).filter_map(|(_, row)| row.read_in_form::<LinkRow>().ok()).collect();
    vault.reopen();
    links.into_iter().find(|link| link.task == Some(task)).expect("the task's link is stored")
}

/// A task of the Owner's, bound with no issue: its next push creates one.
fn a_bound_task(vault: &mut Vault, line: &str) -> Id {
    let created: Created = vault.owner(pack_tasks::verbs::CREATE, &CreateArgs::line(line), home());
    let _: LinkState = vault.owner(verbs::BIND, &BindArgs { task: created.task, issue: None }, home());
    created.task
}

fn push_args(vault: &mut Vault, task: Id) -> PushArgs {
    let seen: MappingSeen = vault.owner(verbs::MAPPING, &TaskRef { task }, home());
    seen.push.expect("a push can be asked: a team, a login and a bound link")
}

fn mapping(vault: &mut Vault, task: Id) -> MappingSeen {
    vault.owner(verbs::MAPPING, &TaskRef { task }, home())
}

/// Sentence 1 and the reading's HIGH 1, 4 and 12: the Owner's push leaves ONCE, with the kept login placed by the
/// broker under the account id the login is bound to, asking for the issue id of the link's create; the outcome
/// settles the link from what the answer proves, the team's default state (which the mapping does not name) kept
/// apart as unmapped; nothing leaves again at later ticks, nor after a close and a reopen.
#[test]
fn an_approved_push_leaves_once_with_the_kept_login_and_settles_the_link_with_its_default_state_unmapped() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected(&service);
    let task = a_bound_task(&mut vault, "mirror me");
    let args = push_args(&mut vault, task);
    let answer = vault.owner_answer(verbs::PUSH, &args, home());
    let CallAnswer::Done { receipt, .. } = &answer else { panic!("the Owner's own push goes at once: {answer:?}") };
    assert_eq!(receipt.word, Some(words::PUSHED), "the receipt ends in the pack's declared word");
    vault.done_or_confirmed(answer, &verbs::PUSH);
    vault.ticks(4);
    let made = created.lock().expect("list").clone();
    assert_eq!(made.len(), 1, "one create left: {made:?}");
    assert_eq!((made[0]["teamId"].as_str(), made[0]["title"].as_str()), (Some(TEAM), Some("mirror me")));
    let creates: Vec<Seen> = service.seen().into_iter().filter(|seen| String::from_utf8_lossy(&seen.body).contains("issueCreate")).collect();
    assert_eq!(creates.len(), 1);
    assert_eq!(creates[0].header("authorization"), Some(KEPT), "the broker placed the kept login, bare, as Linear reads a personal key");
    let seen = mapping(&mut vault, task);
    let issue = seen.link.as_ref().and_then(|link| link.issue.clone()).expect("the outcome settled the link: not left pending");
    assert_eq!((Some(issue.issue_id.as_str()), issue.team_id.as_str(), issue.identifier.as_str()), (made[0]["id"].as_str(), TEAM, "ENG-1"), "settled on the issue the create asked for");
    // The stored link: both watermarks, the hashes of what Linear holds and agreed, the default state apart.
    let link = stored_link(&mut vault, task);
    assert_eq!((link.task_revision, link.issue_updated_at_ms, link.pushed_in), (1, 1_796_256_000_000, None), "the task's and the issue's watermarks; nothing pending");
    let hashed: Vec<Field> = link.remote.keys().copied().collect();
    assert_eq!(hashed, vec![Field::AssigneeRef, Field::Description, Field::Priority, Field::Title], "every field Linear holds a mapped value of");
    assert_eq!((link.base.len(), link.unmapped.as_slice()), (4, &[Field::Status][..]), "the default state holds no hash and is kept apart");
    // The outside effect's receipt: the broker's receipt of the kept login's use names Linear's host and the class
    // `send` of the pack's declared request.
    let uses: Vec<(String, Option<RequestClass>)> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == core_gate::kinds::TABLE_INTENT)
        .filter_map(|(_, row)| row.read_in_form::<IntentRow>().ok())
        .filter_map(|intent| match intent.used {
            Some(CustodyReceipt::Used { host, class, .. }) => Some((host, class)),
            _ => None,
        })
        .collect();
    vault.reopen();
    assert_eq!(uses, vec![(HOST.to_owned(), Some(RequestClass::Send))], "one use, at Linear's host, of class send");
    vault.ticks(4);
    vault.reopen();
    vault.ticks(4);
    assert_eq!(created.lock().expect("list").len(), 1, "nothing left again, before the close or after the reopen");
    // The task's erase takes every row of this pack about it, the push's own row with the link: the login's handle
    // stays (it names no task).
    assert!(!vault.tables_holding(b"mirror me").is_empty(), "before the erase the task's words are stored");
    vault.reopen();
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task), home());
    let left: Vec<String> = crate::rows_of_the_pack(&mut vault).into_iter().filter(|table| table != "linear.account").collect();
    assert_eq!(left, Vec::<String>::new(), "no link, issue, event or push row stays");
    assert_eq!(vault.tables_holding(b"mirror me"), Vec::<String>::new(), "and no stored row holds the task's words, though they were sent");
}

/// The reading's HIGH 2: what was approved is what is sent. The push's input names the task's version, the link's
/// generation, the mapping and the login the asker saw; the body compares each with the live value when it runs (at
/// once for the Owner's own call, after the yes for a held one) and refuses a difference with the pack's own word.
/// Here the task is edited after the values were read: nothing leaves, and the link is not left pending.
#[test]
fn a_push_of_a_task_edited_since_its_values_were_read_is_refused_and_nothing_leaves() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected(&service);
    let task = a_bound_task(&mut vault, "the approved words");
    let args = push_args(&mut vault, task);
    let revise = ReviseArgs { line: Some("words written after the ask".into()), ..ReviseArgs::of(task) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::PUSH, &args, home())).word, words::TASK_EDITED);
    vault.ticks(4);
    assert_eq!(created.lock().expect("list").len(), 0, "nothing left");
    assert!(mapping(&mut vault, task).link.and_then(|link| link.issue).is_none(), "the link holds no issue");
    let fresh = push_args(&mut vault, task);
    let answer = vault_push(&mut vault, &fresh);
    vault.done_or_confirmed(answer, &verbs::PUSH);
    vault.ticks(4);
    let made = created.lock().expect("list").clone();
    assert_eq!((made.len(), made[0]["title"].as_str()), (1, Some("words written after the ask")), "asked again, the new words leave once");
}

/// The second reading's HIGH: what was approved is what is sent, for a move that writes only a fact row of `tasks`
/// (an assign, a cancel), which leaves the task row's version as it was. The work's push asks the Owner; the task is
/// assigned between the ask and the yes: after the yes nothing leaves. The same with a cancel.
#[test]
fn an_assign_or_a_cancel_between_the_ask_and_the_yes_sends_nothing() {
    for moved in ["assign", "cancel"] {
        let created = Arc::new(Mutex::new(Vec::new()));
        let service = linear(created.clone());
        let mut vault = connected_as_the_tracker(&service);
        let task = a_bound_task(&mut vault, "approved under one assignee");
        ticks_waiting_on_the_owner(&mut vault, 4);
        assert!(!vault.open_asks().is_empty(), "the work's push asks the Owner");
        let (verb, answer) = if moved == "assign" {
            let to = vault.owner_person().0;
            (pack_tasks::verbs::ASSIGN, vault.owner_answer(pack_tasks::verbs::ASSIGN, &pack_tasks::forms::AssignArgs { task, to }, home()))
        } else {
            (pack_tasks::verbs::CANCEL, vault.owner_answer(pack_tasks::verbs::CANCEL, &pack_tasks::forms::NoteArgs { task, text: String::new(), attempt: None }, home()))
        };
        vault.done_or_confirmed(answer, &verb);
        let _ = vault.confirm_every_open_ask();
        let _ = vault.ticks_and_refusals(8);
        assert_eq!(created.lock().expect("list").len(), 0, "after a {moved} between the ask and the yes nothing left");
    }
}

/// The second reading's MED 44: one kind and key is one piece of work for ever, and an assign changes no version of
/// the task's row. Each owed change gets its own work (keyed by the link's count of told changes): after the push
/// approved before an assign is refused, the assign's own work asks again and, after that yes, one create leaves.
#[test]
fn every_owed_change_gets_its_own_work_and_an_assigned_task_leaves_after_the_second_yes() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "assigned before its create");
    ticks_waiting_on_the_owner(&mut vault, 4);
    let to = vault.owner_person().0;
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::ASSIGN, &pack_tasks::forms::AssignArgs { task, to }, home()), &pack_tasks::verbs::ASSIGN);
    let _ = vault.confirm_every_open_ask();
    let _ = vault.ticks_and_refusals(8);
    assert_eq!(created.lock().expect("list").len(), 0, "the push approved before the assign does not leave");
    assert!(!vault.open_asks().is_empty(), "the assign's own work asks again");
    let _ = vault.confirm_every_open_ask();
    let _ = vault.ticks_and_refusals(8);
    let made = created.lock().expect("list").clone();
    assert_eq!(made.len(), 1, "after the second yes one create left: {made:?}");
}

/// Whether the task's stored link is owed and holds its issue; the vault is opened again.
fn owed_and_issued(vault: &mut Vault, task: Id) -> Option<(bool, bool)> {
    let link = stored_link(vault, task);
    Some((link.owed, link.issue.is_some()))
}

/// The reading's HIGH 8, its other half: THE HEARING FALLBACK. No filler is named, so `tasks` tells this pack
/// nothing (a missed fill); the pack hears the kinds of `tasks` and reads the task through `tasks.get` at the heard
/// row's place. A revise (the task's row) and an assign (a fact row only) of tasks whose push settled each mark the
/// push owed; nothing leaves and no send is asked (the issue exists).
#[test]
fn a_change_whose_fill_was_missed_is_marked_owed_by_the_hearing_of_the_task_kinds() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected(&service);
    let revised = a_bound_task(&mut vault, "revised later");
    let assigned = a_bound_task(&mut vault, "assigned later");
    vault.ticks(2);
    for task in [revised, assigned] {
        let args = push_args(&mut vault, task);
        let answer = vault_push(&mut vault, &args);
        vault.done_or_confirmed(answer, &verbs::PUSH);
    }
    vault.ticks(4);
    assert_eq!((owed_and_issued(&mut vault, revised), owed_and_issued(&mut vault, assigned)), (Some((false, true)), Some((false, true))), "settled: nothing owed");
    let revise = ReviseArgs { line: Some("revised, and no fill told it".into()), ..ReviseArgs::of(revised) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    let to = vault.owner_person().0;
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::ASSIGN, &pack_tasks::forms::AssignArgs { task: assigned, to }, home()), &pack_tasks::verbs::ASSIGN);
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert_eq!(refusals.len(), 0, "the hearing refuses nothing: {refusals:?}");
    assert_eq!(owed_and_issued(&mut vault, revised), Some((true, true)), "the heard revise marked the push owed");
    assert_eq!(owed_and_issued(&mut vault, assigned), Some((true, true)), "the heard assign (a fact row) marked the push owed");
    assert_eq!((created.lock().expect("list").len(), vault.open_asks().len()), (2, 0), "nothing more left and no send was asked");
}

fn vault_push(vault: &mut Vault, args: &PushArgs) -> CallAnswer {
    vault.owner_answer(verbs::PUSH, args, home())
}

/// The reading's HIGH 2: another login connected, another team, or a rebound link since the values were read is
/// another request: each is refused with the pack's own word and nothing leaves.
#[test]
fn a_push_under_another_login_team_or_link_generation_is_refused_and_nothing_leaves() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected(&service);
    let task = a_bound_task(&mut vault, "mirror me");
    let args = push_args(&mut vault, task);
    let _: LinkState = vault.owner(verbs::UNBIND, &TaskRef { task }, home());
    let _: LinkState = vault.owner(verbs::BIND, &BindArgs { task, issue: None }, home());
    assert_eq!(proofs_host::refused(vault_push(&mut vault, &args)).word, words::LINK_REBOUND);
    let args = push_args(&mut vault, task);
    proofs_host::done(vault.set(None, keys::TEAM, SettingValue::Text("team-2".into())), &Name::new("setting.set"));
    assert_eq!(proofs_host::refused(vault_push(&mut vault, &args)).word, words::ACCOUNT_CHANGED, "another team");
    proofs_host::done(vault.set(None, keys::TEAM, SettingValue::Text(TEAM.into())), &Name::new("setting.set"));
    let _: Connected = vault.owner(verbs::CONNECT, &ConnectArgs { login: Id::of(crate::TEST, &[b"another login"]) }, home());
    assert_eq!(proofs_host::refused(vault_push(&mut vault, &args)).word, words::ACCOUNT_CHANGED, "another login");
    vault.ticks(4);
    assert_eq!(created.lock().expect("list").len(), 0, "nothing left");
}

/// The reading's HIGH 8, its first half, against the real `tasks` (its port filled at the task's place, landing 51):
/// after a push settled the link (nothing owed), the task's owner revises the task; `tasks` tells this pack's entry,
/// which reads the link at the task's place and marks the push owed. Nothing leaves by itself.
#[test]
fn a_real_task_edit_after_a_settled_push_marks_the_push_owed_at_the_tasks_place() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "mirror me");
    // `tasks` tells the task's making first: a change told while a push is out stays owed. Its work's push waits
    // for the Owner; the Owner's own push goes at once, and the work's later try finds the link pending.
    ticks_waiting_on_the_owner(&mut vault, 4);
    let args = push_args(&mut vault, task);
    let answer = vault_push(&mut vault, &args);
    let CallAnswer::Done { .. } = answer else { panic!("the Owner's own push goes at once: {answer:?}") };
    ticks_waiting_on_the_owner(&mut vault, 4);
    let owed = |vault: &mut Vault| {
        // The scan closes the vault; it is opened again for the next step.
        let links: Vec<LinkRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::LINK).filter_map(|(_, row)| row.read_in_form::<LinkRow>().ok()).collect();
        vault.reopen();
        links.into_iter().find(|link| link.task == Some(task)).map(|link| (link.owed, link.issue.is_some()))
    };
    assert_eq!(owed(&mut vault), Some((false, true)), "settled: nothing owed");
    let asks = vault.open_asks().len();
    let revise = ReviseArgs { line: Some("an edit after the push".into()), ..ReviseArgs::of(task) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    ticks_waiting_on_the_owner(&mut vault, 2);
    assert_eq!(owed(&mut vault), Some((true, true)), "the real edit marked the push owed");
    assert_eq!(created.lock().expect("list").len(), 1, "and sent nothing by itself");
    // The second reading's MED 43: while only a create leaves, an edit of a task whose issue exists is owed in the
    // link's row and asks the Owner for no send that could never leave (`linear.no_atomic_compare`).
    assert_eq!(vault.open_asks().len(), asks, "no new ask for an update that cannot leave");
}

/// The reading's HIGH 8, its second half: an owed change is PUSHED as work of the pack's own. A real edit of a bound
/// task enqueues one push of that revision; its try calls `linear.push`, which asks the Owner as a send; nothing
/// leaves before the yes; after it the create leaves ONCE, and not again at later ticks or after a reopen.
#[test]
fn an_owed_push_is_the_packs_own_work_that_asks_and_leaves_once_after_the_yes() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "pushed by its work");
    let revise = ReviseArgs { line: Some("pushed by its work, edited".into()), ..ReviseArgs::of(task) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    ticks_waiting_on_the_owner(&mut vault, 4);
    assert_eq!(created.lock().expect("list").len(), 0, "nothing leaves before the Owner's yes");
    let asks = vault.open_asks();
    assert!(!asks.is_empty(), "the work's push asks the Owner");
    let _ = vault.confirm_every_open_ask();
    ticks_waiting_on_the_owner(&mut vault, 8);
    let made = created.lock().expect("list").clone();
    assert_eq!(made.len(), 1, "one create left after the yes: {made:?}");
    vault.reopen();
    ticks_waiting_on_the_owner(&mut vault, 6);
    assert_eq!(created.lock().expect("list").len(), 1, "and never again");
}

/// Sentence 7, its first half, at run time: a task whose line holds the kept login's value is pushed. The core's
/// scan stops the request before it leaves: the stand-in takes no create, and the value reaches no row of this pack
/// and no row of the Gate (call, intent, receipt); only the task's own row and the keystore hold it.
#[test]
fn a_task_holding_the_kept_login_is_stopped_by_the_cores_scan_and_the_login_reaches_no_row_of_the_pack() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected(&service);
    let task = a_bound_task(&mut vault, &format!("paste {KEPT} into the issue"));
    let args = push_args(&mut vault, task);
    assert_eq!(proofs_host::refused(vault_push(&mut vault, &args)).word.as_str(), "gate.request_carries_a_login", "the core's scan, before anything is journalled");
    vault.ticks(4);
    assert_eq!(created.lock().expect("list").len(), 0, "nothing left");
    let holding = vault.tables_holding(KEPT.as_bytes());
    assert!(!holding.is_empty(), "the planted value is stored where the test put it (the task): {holding:?}");
    assert!(holding.iter().all(|table| !table.starts_with("linear.") && !table.starts_with("gate.")), "no row of the pack or the Gate holds it: {holding:?}");
}

/// One ask for one create: with this pack named the tracker, the fill and the hearing both hear one change of a bound
/// task with no issue, and the Owner is asked once, not once per path; after the yes one create leaves.
#[test]
fn a_change_told_by_the_fill_and_heard_by_the_hearing_asks_the_owner_once() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "told and heard");
    ticks_waiting_on_the_owner(&mut vault, 4);
    assert_eq!(vault.open_asks().len(), 1, "one ask for one create");
    let _ = vault.confirm_every_open_ask();
    ticks_waiting_on_the_owner(&mut vault, 8);
    assert_eq!(created.lock().expect("list").len(), 1, "one create left");
    assert!(mapping(&mut vault, task).link.and_then(|link| link.issue).is_some(), "the link holds its issue");
}

/// Landing 61's rule: the owed push's call names in its frame the rows its request is made from (the task's row and
/// the link's). The task is revised between the ask and the yes: nothing leaves under that yes, and the revise's own
/// work asks again; after that yes the revised words leave once.
#[test]
fn a_task_revised_between_the_ask_and_the_yes_ends_the_held_push_and_asks_again() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "the words asked about");
    ticks_waiting_on_the_owner(&mut vault, 4);
    assert!(!vault.open_asks().is_empty(), "the work's push asks the Owner");
    let revise = ReviseArgs { line: Some("the words after the ask".into()), ..ReviseArgs::of(task) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    let _ = vault.confirm_every_open_ask();
    assert_eq!(created.lock().expect("list").len(), 0, "nothing left under the old yes");
    assert!(!vault.open_asks().is_empty(), "the revise's own work asks again");
    let _ = vault.confirm_every_open_ask();
    ticks_waiting_on_the_owner(&mut vault, 8);
    let made = created.lock().expect("list").clone();
    assert_eq!((made.len(), made[0]["title"].as_str()), (1, Some("the words after the ask")), "asked again, the new words leave once");
}

/// The second reading's MED on the edit number: a task whose line the Owner revised (`tasks` told edit 1) is
/// unbound, bound again and pushed by its Owner: the link still holds the edit number told, so the next revise of the
/// line from Linear names it and is not refused `tasks.moved_since_read`. (The revise from Linear itself comes only
/// through the pull: G27.)
#[test]
fn an_unbind_a_rebind_and_a_push_keep_the_edit_number_tasks_told() {
    let created = Arc::new(Mutex::new(Vec::new()));
    let service = linear(created.clone());
    let mut vault = connected_as_the_tracker(&service);
    let task = a_bound_task(&mut vault, "mirror me");
    ticks_waiting_on_the_owner(&mut vault, 4);
    let revise = ReviseArgs { line: Some("set once".into()), ..ReviseArgs::of(task) };
    proofs_host::done(vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    ticks_waiting_on_the_owner(&mut vault, 2);
    assert_eq!(stored_link(&mut vault, task).told_edits, 1, "tasks told the edit");
    let _: LinkState = vault.owner(verbs::UNBIND, &TaskRef { task }, home());
    let _: LinkState = vault.owner(verbs::BIND, &BindArgs { task, issue: None }, home());
    assert_eq!(stored_link(&mut vault, task).told_edits, 1, "kept across the unbind and the bind");
    let args = push_args(&mut vault, task);
    let answer = vault_push(&mut vault, &args);
    let CallAnswer::Done { .. } = answer else { panic!("the Owner's own push goes at once: {answer:?}") };
    ticks_waiting_on_the_owner(&mut vault, 4);
    let link = stored_link(&mut vault, task);
    assert_eq!((link.issue.is_some(), link.told_edits), (true, 1), "settled, the edit number kept");
    assert_eq!(created.lock().expect("list").len(), 1);
}
