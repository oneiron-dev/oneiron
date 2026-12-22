//! The pack's own tests, run alone: the declaration, the reading of Linear's answers, and the merge's rules as
//! properties. The pack in a real vault is `tests/linear/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, and the verbs of `tasks` it asks to call and
/// the port of `tasks` it fills (NAMES[tasks]).
struct TheCoreAndTasks;

impl NameTables for TheCoreAndTasks {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            // The core's read power, and a verb the real `tasks` declares, by its exact name (no prefix).
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || pack_tasks::declaration().verbs.iter().any(|v| &v.name == name),
            NameTable::Port => name == &ports::TASKS_TRACKER,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's or the published names of `tasks`.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the linear pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCoreAndTasks), Vec::new());
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// Sentence 7, its second half: no verb spends, deletes a task or touches a Grant. The pack reaches no guarded
/// effect; the Grant it asks for itself names its own verbs and, of `tasks`, the read and the revise alone (no move); the one send is `linear.push`, declared one-way under the class of an outbound send.
#[test]
fn no_verb_spends_deletes_a_task_or_touches_a_grant() {
    use core_pack_api::Undo;
    let decl = declaration();
    assert!(decl.effects.iter().all(|e| !e.guarded), "no guarded effect");
    let tasks = ["tasks.get", "tasks.revise"];
    for verb in ["tasks.finish", "tasks.fail", "tasks.cancel", "tasks.cancel.force", "tasks.assign", "tasks.reassign"] {
        assert!(!decl.grant_asked.powers.contains(&Name::new(verb)), "an inbound status ends no task and an inbound assignee sets no holder: no {verb}");
    }
    let read = core_pack_api::decls::grant::powers::READ;
    assert!(decl.grant_asked.powers.iter().all(|p| p.is_under(&PACK) || tasks.contains(&p.as_str()) || p == &read), "{:?}", decl.grant_asked.powers);
    let sends: Vec<_> = decl.verbs.iter().filter_map(|v| match &v.access {
        core_pack_api::Access::Write { class, undo } if class == &classes::OUTBOUND_SEND => Some((v.name.clone(), undo.clone())),
        _ => None,
    }).collect();
    assert_eq!(sends, vec![(verbs::PUSH, Undo::OneWay)]);
    let push = decl.verbs.iter().find(|v| v.name == verbs::PUSH).expect("the push");
    assert_eq!(push.losses, vec![core_pack_api::decls::setting::Loss::SecretLeaving], "the brief's loss: the task's text leaves to an outside host");
}

/// Ruling 1(c) of the mend run: no operation of the port declares a look-up or a safe repeat until Linear's own
/// answer can prove "taken" or "not there" (need LOOKUP-BODY): the host's fallback GET, which reads any 404 as
/// "not there", is not reachable from this pack, and an unknown outcome stays unknown.
#[test]
fn no_operation_declares_a_look_up_or_a_safe_repeat() {
    let decl = declaration();
    let operations: Vec<_> = decl.ports_offered.iter().flat_map(|p| p.operations.iter()).map(|o| (o.name.clone(), o.look_up, o.safe_to_repeat)).collect();
    assert_eq!(operations, vec![(ports::QUERY, false, false), (ports::MUTATE, false, false)]);
}

// ---------------------------------------------------------------------------------------------
// The merge (old `crates/oneiron/src/linear_sync/tests.rs`, its cases as tests and properties)
// ---------------------------------------------------------------------------------------------

mod merge_rules {
    use crate::forms::*;
    use crate::merge::{self, PushPlan, field_hash};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    fn task() -> Id {
        Id::of(Purpose::new("linear.test"), &[b"task"])
    }

    fn fields(title: &str, description: Option<&str>) -> Fields {
        Fields { title: title.into(), description: description.map(str::to_owned), priority: Some(2), assignee_ref: None, status: "open".into() }
    }

    fn issue() -> IssueRef {
        IssueRef { issue_id: "issue-1".into(), team_id: "team-1".into(), identifier: "ENG-1".into() }
    }

    fn change(event: &str, at: u64, fields: Fields) -> IssueChange {
        IssueChange { event_id: event.into(), issue: issue(), updated_at_ms: at, fields }
    }

    /// A link both sides agree on at `base`.
    fn agreed(base: &Fields) -> LinkRow {
        LinkRow { task: Some(task()), issue: Some(issue()), base: base.hashes(), remote: base.hashes(), issue_updated_at_ms: 100, task_revision: 1, ..LinkRow::default() }
    }

    #[test]
    fn a_person_moving_one_side_off_the_clash_ends_it_and_a_stale_event_cannot_bring_it_back() {
        let base = fields("base", None);
        let clashed = merge::inbound(&agreed(&base), &task(), &fields("ours", None), 1, &change("e1", 200, fields("theirs", None)), false).link.expect("a link");
        let resolved = fields("third", None);
        assert!(matches!(merge::plan_push(&clashed, &task(), &resolved, 2), PushPlan::Update { .. }), "a resolution waits for the push");
        let settled = merge::settled_push(&clashed, &change("e-push", 300, resolved.clone()), Id::of(Purpose::new("linear.test"), &[b"op"]), 2);
        assert!(settled.clashes.is_empty());
        let stale = merge::inbound(&settled, &task(), &resolved, 2, &change("e1", 200, fields("theirs", None)), true);
        assert_eq!((stale.how, stale.link), (ApplyHow::NoopEcho, None));
        let behind = merge::inbound(&settled, &task(), &resolved, 2, &change("e0", 150, fields("theirs", None)), false);
        assert_eq!(behind.link, None, "a change strictly behind the watermark changes nothing");
    }

    proptest! {
    }

    /// Linear's side after a create: the fields as sent, with Linear's priority 0. The vault's side is the same with
    /// no priority (`tasks` keeps none).
    fn after_a_create() -> (LinkRow, Fields) {
        let linear = Fields { priority: Some(0), ..fields("t", Some("d0")) };
        (agreed(&linear), Fields { priority: None, ..linear })
    }

    /// One inbound change through the merge and the title's step, as the body runs them (Linear wins no title here).
    fn pulled(link: &LinkRow, ours: &Fields, event: &str, at: u64, theirs: Fields) -> (LinkRow, ApplyHow) {
        let change = change(event, at, theirs);
        let inbound = merge::inbound(link, &task(), ours, 1, &change, false);
        merge::after_title(&inbound, link, ours, &change, None).expect("a new change")
    }

    /// The second reading's MED on the mirror fields (old `task_verb/linear_store.rs` lines 131 to 145 and 219 to
    /// 222): a change made only in Linear to a mirror field updates the link's mirror and is no clash, however often
    /// Linear moves it; a clash is only where both sides moved the same field since the base.
    fn a_change_made_only_in_linear_updates_the_mirror(field: Field, set: fn(Fields, &str) -> Fields) {
        let (link, ours) = after_a_create();
        let (first, how) = pulled(&link, &ours, "e1", 200, set(ours.clone(), "linear-1"));
        assert_eq!((how, first.clashes.len()), (ApplyHow::Applied, 0), "{field:?}: moved in Linear alone, applied to the mirror");
        assert_eq!(first.mirror.get(&field), Some(&field_hash(ours.value(field).as_deref())), "{field:?}: the mirror holds the vault's side it stood on");
        let (second, how) = pulled(&first, &ours, "e2", 300, set(ours.clone(), "linear-2"));
        assert_eq!((how, second.clashes.len()), (ApplyHow::Applied, 0), "{field:?}: moved in Linear alone again, still no clash");
        let moved = set(ours.clone(), "the vault's own");
        let (third, how) = pulled(&second, &moved, "e3", 400, set(ours.clone(), "linear-3"));
        assert_eq!((how, third.clashes.iter().map(|c| c.field).collect::<Vec<_>>()), (ApplyHow::ClashKept, vec![field]), "{field:?}: both sides moved it: a clash");
    }

    #[test]
    fn a_description_changed_only_in_linear_updates_the_mirror_and_is_no_clash() {
        a_change_made_only_in_linear_updates_the_mirror(Field::Description, |f, v| Fields { description: Some(v.into()), ..f });
    }
}

// ---------------------------------------------------------------------------------------------
// The wire (old `crates/oneiron-linear/src/tests.rs` and the fail-closed checks of `source.rs`, `webhook.rs`)
// ---------------------------------------------------------------------------------------------

mod wire_shapes {
    use crate::forms::Fields;
    use crate::wire::{self, Mapping};
    use crate::words;
    use core_pack_api::FarAnswer;
    use serde_json::{Value, json};

    fn mapping() -> Mapping {
        Mapping {
            team: "team-1".into(),
            status_ids: [("open".to_string(), "state-open".to_string()), ("done".to_string(), "state-done".to_string())].into(),
            assignee_ids: [("person-1".to_string(), "user-1".to_string())].into(),
        }
    }

    fn node(id: &str, updated: &str, title: &str) -> Value {
        json!({ "id": id, "identifier": "ENG-1", "updatedAt": updated, "title": title, "description": null, "priority": 2, "team": { "id": "team-1" }, "state": { "id": "state-open" }, "assignee": null })
    }

    fn page(nodes: Vec<Value>, more: bool, cursor: &str) -> Value {
        json!({ "data": { "issues": { "nodes": nodes, "pageInfo": { "hasPreviousPage": more, "startCursor": cursor } } } })
    }

    /// A team's issues as a connection ordered by `updatedAt`, NEWEST FIRST (as the old wire read Linear's: old
    /// `oneiron-linear/src/source.rs`, the comment over its page query), paged by the Relay rule for a backward page:
    /// `last: n, before: c` answers the n edges just before `c` in the connection's order (its end with no `before`),
    /// in that order, the edge closest to the cursor LAST; `hasPreviousPage` says edges stand before the first one,
    /// whose cursor is `startCursor`, the next `before`. A cursor names its issue. The filter `updatedAt: { gte }`
    /// keeps the issues updated at or after `since_ms`.
    fn relay_page(issues: &[(&str, &str)], since_ms: u64, before: Option<&str>, last: usize) -> Value {
        let at = |text: &str| chrono::DateTime::parse_from_rfc3339(text).expect("a moment").timestamp_millis() as u64;
        let mut ordered: Vec<(&str, &str)> = issues.iter().copied().filter(|(_, updated)| at(updated) >= since_ms).collect();
        ordered.sort_by(|a, b| b.1.cmp(a.1));
        let end = before.map_or(ordered.len(), |c| ordered.iter().position(|(id, _)| format!("cursor-{id}") == c).expect("a cursor of this connection"));
        let edges = &ordered[end.saturating_sub(last)..end];
        let cursor = edges.first().map_or(String::new(), |(id, _)| format!("cursor-{id}"));
        page(edges.iter().map(|(id, at)| node(id, at, id)).collect(), end > last, &cursor)
    }

    /// Sweeps of the pull as the body runs them, page by page from the stored state to the sweep's end: the ids
    /// applied, in order, and the state stored after the sweep.
    fn sweep(m: &Mapping, issues: &[(&str, &str)], stored: &crate::forms::CursorRow) -> (Vec<String>, crate::forms::CursorRow) {
        let (mut state, mut read) = (stored.clone(), Vec::new());
        loop {
            let since_ms = state.since.as_ref().map_or(0, |since| since.updated_at_ms);
            let (changes, next) = m.read_page(&relay_page(issues, since_ms, state.cursor.as_deref(), 2), 2, state.cursor.as_deref()).expect("a page");
            read.extend(changes.iter().filter(|c| !state.read_already(c)).map(|c| c.issue.issue_id.clone()));
            let end = next.is_none();
            state = state.after_page(&changes, next);
            if end {
                return (read, state);
            }
        }
    }

    #[test]
    fn a_page_reads_oldest_first_and_is_refused_whole_when_it_breaks_a_check() {
        let m = mapping();
        let (changes, next) = m.read_page(&page(vec![node("i2", "2026-01-02T00:00:00Z", "b"), node("i1", "2026-01-01T00:00:00Z", "a")], true, "c2"), 50, Some("c1")).expect("a page");
        assert_eq!((changes[0].issue.issue_id.as_str(), changes[1].issue.issue_id.as_str(), next.as_deref()), ("i1", "i2", Some("c2")));
        let refused = |body: Value, asked: u32, before: Option<&str>| m.read_page(&body, asked, before).expect_err("refused").word;
        assert_eq!(refused(page(vec![node("i1", "2026-01-01T00:00:00Z", "a"), node("i2", "2026-01-02T00:00:00Z", "b")], false, ""), 50, None), words::ANSWER_UNREADABLE, "out of order");
        assert_eq!(refused(page(vec![node("i1", "2026-01-01T00:00:00Z", "a"), node("i2", "2026-01-01T00:00:00Z", "b")], false, ""), 1, None), words::ANSWER_UNREADABLE, "larger than asked");
        assert_eq!(refused(page(vec![], true, "c1"), 50, Some("c1")), words::ANSWER_UNREADABLE, "a cursor that does not move");
        let mut other = node("i1", "2026-01-01T00:00:00Z", "a");
        other["team"] = json!({ "id": "team-2" });
        assert_eq!(refused(page(vec![other], false, ""), 50, None), words::ANSWER_UNREADABLE, "another team");
        let mut unmapped = node("i1", "2026-01-01T00:00:00Z", "a");
        unmapped["state"] = json!({ "id": "state-unknown" });
        assert_eq!(refused(page(vec![unmapped], false, ""), 50, None), words::ANSWER_UNREADABLE, "a state the map does not hold");
        assert_eq!(refused(json!({ "errors": [{ "message": "x" }] }), 50, None), words::SERVICE_ERROR);
        // `Issue.priority` is a `Float!` in Linear's schema: `3.0` reads as 3; `2.5` and `300` (past the old bound) are refused.
        let with_priority = |p: Value| { let mut n = node("i1", "2026-01-01T00:00:00Z", "a"); n["priority"] = p; page(vec![n], false, "") };
        assert_eq!(m.read_page(&with_priority(json!(3.0)), 50, None).expect("a page").0[0].fields.priority, Some(3));
        assert_eq!(refused(with_priority(json!(2.5)), 50, None), words::ANSWER_UNREADABLE);
        assert_eq!(refused(with_priority(json!(300)), 50, None), words::ANSWER_UNREADABLE);
    }

    #[test]
    fn a_delivery_is_read_as_the_pull_reads_it_and_anything_else_is_ignored() {
        let m = mapping();
        let body = json!({ "type": "Issue", "action": "update", "data": { "id": "i1", "number": 7, "team": { "id": "team-1", "key": "ENG" }, "updatedAt": "2026-01-01T00:00:00Z", "title": "t", "stateId": "state-done" } });
        let change = m.read_delivery(&serde_json::to_vec(&body).expect("JSON"), "delivery-1").expect("read").expect("an issue change");
        assert_eq!((change.event_id.as_str(), change.issue.identifier.as_str(), change.fields.status.as_str(), change.fields.description.clone()), ("delivery-1", "ENG-7", "done", None));
        let ignored = |body: Value| m.read_delivery(&serde_json::to_vec(&body).expect("JSON"), "d").expect("read");
        assert_eq!(ignored(json!({ "type": "Comment", "action": "create", "data": {} })), None);
        assert_eq!(ignored(json!({ "type": "Issue", "action": "remove", "data": {} })), None);
        assert_eq!(ignored(json!({ "type": "Issue", "action": "update", "data": { "teamId": "team-2" } })), None);
        assert!(m.read_delivery(b"{}", " ").is_err(), "a blank delivery id");
    }

    #[test]
    fn a_refused_login_a_rate_limit_and_a_failure_answer_as_linear_documents_them() {
        let word = |status: u16, body: Value| wire::read_answer(&FarAnswer { status, body: serde_json::to_vec(&body).expect("JSON"), ..Default::default() }).expect_err("refused").word;
        assert_eq!(word(401, json!({ "errors": [{ "message": "Authentication required" }] })), words::LOGIN_REFUSED);
        // Linear's rate-limiting page: HTTP 429 with the GraphQL error code `RATELIMITED`.
        assert_eq!(word(429, json!({ "errors": [{ "message": "Rate limit exceeded", "extensions": { "code": "RATELIMITED" } }] })), words::RATE_LIMITED);
        // Tolerated apart, as the old wire read it: a 400 that carries the same code.
        assert_eq!(word(400, json!({ "errors": [{ "message": "Rate limit exceeded", "extensions": { "code": "RATELIMITED" } }] })), words::RATE_LIMITED);
        assert_eq!(word(503, json!({})), words::SERVICE_ERROR);
    }

    #[test]
    fn a_status_or_an_assignee_with_no_map_entry_is_not_pushed() {
        let m = mapping();
        let f = Fields { title: "t".into(), description: None, priority: None, assignee_ref: Some("nobody".into()), status: "blocked".into() };
        let body: Value = serde_json::from_slice(&m.create(&f, "00000000-0000-4000-8000-000000000000").body).expect("JSON");
        let input = &body["variables"]["input"];
        assert!(input.get("stateId").is_none() && input.get("assigneeId").is_none() && input["teamId"] == "team-1");
        let ambiguous = Mapping { status_ids: [("a".to_string(), "s".to_string()), ("b".to_string(), "s".to_string())].into(), ..mapping() };
        assert!(ambiguous.check().is_err());
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 071850c6fe532f41056f307f8df9552a74965ac2cfdc1a3bf57bfa657f356e45");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
