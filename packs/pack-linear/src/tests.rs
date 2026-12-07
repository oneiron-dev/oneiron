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
    fn our_own_push_coming_back_is_a_noop() {
        let ours = fields("ship it", None);
        let answered = change("e-push", 200, ours.clone());
        let link = merge::settled_push(&agreed(&fields("old", None)), &answered, Id::of(Purpose::new("linear.test"), &[b"op"]), 2);
        let back = merge::inbound(&link, &task(), &ours, 2, &change("e-pull", 200, ours.clone()), false);
        assert_eq!((back.how, back.wins.is_empty()), (ApplyHow::NoopEcho, true));
    }

    #[test]
    fn a_field_changed_on_both_sides_overwrites_neither_and_the_safe_field_applies_once() {
        let base = fields("base", Some("d0"));
        let link = agreed(&base);
        let ours = fields("ours", Some("d0"));
        let theirs = fields("theirs", Some("d1"));
        let first = merge::inbound(&link, &task(), &ours, 1, &change("e1", 200, theirs.clone()), false);
        assert_eq!(first.how, ApplyHow::ClashKept);
        assert_eq!(first.wins.iter().copied().collect::<Vec<_>>(), vec![Field::Description]);
        assert_eq!(first.merged.title, "ours", "the task's side of the clash stands");
        let after = first.link.expect("a link");
        assert_eq!(after.clashes.iter().map(|c| c.field).collect::<Vec<_>>(), vec![Field::Title]);
        assert_eq!(after.base.get(&Field::Title), link.base.get(&Field::Title), "a clashed field keeps the base it had");
        // The same delivery again: no row changes and the barrier is reported again.
        let again = merge::inbound(&after, &task(), &first.merged, 1, &change("e1", 200, theirs), true);
        assert_eq!((again.how, again.link), (ApplyHow::ClashKept, None));
        // The push carries the task's side of the clash: it is blocked, never rounded down to a no-op.
        assert!(matches!(merge::plan_push(&after, &task(), &first.merged, 2), PushPlan::Blocked(c) if c.len() == 1));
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

    /// ONE-1959: the base after an inbound change is what LINEAR holds; a field only the task moved stays owed.
    #[test]
    fn the_base_is_what_linear_holds_never_a_value_only_written_here() {
        let base = fields("base", Some("d0"));
        let ours = fields("ours", Some("d0"));
        let after = merge::inbound(&agreed(&base), &task(), &ours, 1, &change("e1", 200, fields("base", Some("d1"))), false).link.expect("a link");
        assert_eq!(after.base.get(&Field::Title), Some(&field_hash(Some("base"))));
        assert!(matches!(merge::plan_push(&after, &task(), &merge::merged(&ours, &fields("base", Some("d1")), &[Field::Description].into()), 1), PushPlan::Update { .. }));
    }

    #[test]
    fn distinct_events_that_share_a_timestamp_are_not_collapsed_and_the_event_id_is_carried() {
        let base = fields("base", None);
        let link = agreed(&base);
        let one = merge::inbound(&link, &task(), &base, 1, &change("e1", 100, fields("one", None)), false);
        assert_eq!(one.how, ApplyHow::Applied, "an equal stamp is a different event until its identity says otherwise");
        let op = |event: &str| merge::operation_id(Direction::IssueToTask, &task(), 1, Some("issue-1"), Some(100), Some(event));
        assert_ne!(op("e1"), op("e2"));
        assert_ne!(merge::event_digest("issue-1", "e1"), merge::event_digest("issue-1", "e2"));
    }

    /// OF-427 C4: a delivery id names one content; the same id with another content is not a replay.
    #[test]
    fn one_delivery_id_names_one_content() {
        let a = change("delivery-1", 100, fields("one", None));
        assert_eq!(merge::content_digest(&a), merge::content_digest(&a.clone()));
        assert_ne!(merge::content_digest(&a), merge::content_digest(&change("delivery-1", 100, fields("two", None))));
        assert_ne!(merge::content_digest(&a), merge::content_digest(&change("delivery-1", 101, fields("one", None))));
    }

    #[test]
    fn a_create_already_journalled_is_not_sent_twice() {
        let link = LinkRow { task: Some(task()), ..LinkRow::default() };
        let PushPlan::Create { operation } = merge::plan_push(&link, &task(), &fields("t", None), 1) else { panic!("a create") };
        let pending = LinkRow { last_operation: Some(operation), ..link };
        assert_eq!(merge::plan_push(&pending, &task(), &fields("t", None), 1), PushPlan::Unchanged);
    }

    fn any_fields() -> impl Strategy<Value = Fields> {
        let word = prop::sample::select(vec!["a", "b", "c"]);
        (word.clone(), prop::option::of(word.clone()), prop::option::of(0u8..3), prop::option::of(word.clone()), word)
            .prop_map(|(t, d, p, a, s)| Fields { title: t.into(), description: d.map(Into::into), priority: p, assignee_ref: a.map(Into::into), status: s.into() })
    }

    proptest! {
        /// The field decision of old `decide_fields`: a field is a clash or Linear's or the task's, never two; a
        /// field equal on both sides is never a clash; a field only Linear moved is Linear's.
        #[test]
        fn every_field_is_decided_once(base in any_fields(), ours in any_fields(), theirs in any_fields()) {
            let d = merge::decide(&base.hashes(), &ours, &theirs);
            for f in Field::ALL {
                let clash = d.clashes.iter().any(|c| c.field == f);
                prop_assert!(!(clash && d.issue_wins.contains(&f)));
                if ours.value(f) == theirs.value(f) { prop_assert!(!clash && !d.issue_wins.contains(&f)); }
                if ours.value(f) == base.value(f) && theirs.value(f) != base.value(f) { prop_assert!(d.issue_wins.contains(&f)); }
            }
        }

        /// A replay changes no row, whatever the fields.
        #[test]
        fn a_replay_changes_nothing(base in any_fields(), ours in any_fields(), theirs in any_fields()) {
            let r = merge::inbound(&agreed(&base), &task(), &ours, 1, &change("e", 200, theirs), true);
            prop_assert_eq!(r.link, None);
        }
    }

    /// Ruling 3 (old `linear_sync/engine.rs` lines 379 to 386, `model.rs` lines 472 to 503): a linked issue is never
    /// written over unconditionally: Linear compares nothing, so the update is refused with no write; a held clash is
    /// refused too, never rounded down to "unchanged".
    #[test]
    fn an_update_over_a_linked_issue_is_never_sent_and_a_clash_is_never_unchanged() {
        let base = fields("base", None);
        let update = merge::plan_push(&agreed(&base), &task(), &fields("ours", None), 2);
        assert!(matches!(update, PushPlan::Update { .. }));
        assert_eq!(merge::sendable(update).expect_err("refused").word, crate::words::NO_ATOMIC_COMPARE);
        let clashed = merge::inbound(&agreed(&base), &task(), &fields("ours", None), 1, &change("e1", 200, fields("theirs", None)), false).link.expect("a link");
        assert_eq!(merge::sendable(merge::plan_push(&clashed, &task(), &fields("ours", None), 2)).expect_err("refused").word, crate::words::CLASH_OPEN);
        assert_eq!(merge::sendable(merge::plan_push(&agreed(&base), &task(), &base, 1)), Ok(None));
    }

    /// Ruling 2: a late push answer settles the push but never overwrites the hashes of a newer inbound event nor
    /// clears its clash; and an inbound change never replaces the linked issue's team or identifier.
    #[test]
    fn a_late_push_answer_keeps_a_newer_inbound_state_and_a_change_moves_no_identity() {
        let base = fields("base", None);
        let newer = merge::inbound(&agreed(&base), &task(), &fields("ours", None), 1, &change("e1", 500, fields("theirs", None)), false).link.expect("a link");
        assert_eq!(newer.clashes.len(), 1);
        let late = merge::settled_push(&newer, &change("e-push", 300, fields("ours", None)), Id::of(Purpose::new("linear.test"), &[b"op"]), 2);
        assert_eq!((late.remote.clone(), late.base.clone(), late.clashes.clone(), late.issue_updated_at_ms), (newer.remote.clone(), newer.base.clone(), newer.clashes.clone(), 500));
        assert_eq!(late.pushed_in, None);
        let moved = IssueChange { issue: IssueRef { team_id: "team-2".into(), identifier: "OPS-9".into(), ..issue() }, ..change("e2", 600, fields("base", Some("d"))) };
        let after = merge::inbound(&agreed(&base), &task(), &base, 1, &moved, false).link.expect("a link");
        assert_eq!(after.issue, Some(issue()), "the link's identity stands");
    }

    /// Ruling 1(b): while a push's outcome has not come, an unbind and a mapping edit are refused with a word that
    /// says so: the pending create's identity is never dropped.
    #[test]
    fn a_pending_push_refuses_an_unbind_and_a_mapping_edit() {
        let pending = LinkRow { pushed_in: Some(Id::of(Purpose::new("linear.test"), &[b"act"])), ..agreed(&fields("t", None)) };
        assert_eq!(merge::refuse_while_pending(&pending).expect_err("refused").word, crate::words::PUSH_PENDING);
        assert_eq!(merge::refuse_while_pending(&agreed(&fields("t", None))), Ok(()));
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

    #[test]
    fn an_assignee_changed_only_in_linear_updates_the_mirror_and_is_no_clash() {
        a_change_made_only_in_linear_updates_the_mirror(Field::AssigneeRef, |f, v| Fields { assignee_ref: Some(v.into()), ..f });
    }

    #[test]
    fn a_status_changed_only_in_linear_updates_the_mirror_and_is_no_clash() {
        a_change_made_only_in_linear_updates_the_mirror(Field::Status, |f, v| Fields { status: v.into(), ..f });
    }

    /// The second reading's LOW on priority: `tasks` gives none, Linear holds 0 after a create. The vault's side of
    /// a field it does not read is the base it last agreed on: a priority set in Linear is no clash, twice over.
    #[test]
    fn a_priority_set_only_in_linear_is_no_clash_while_tasks_gives_none() {
        let (link, ours) = after_a_create();
        let (first, how) = pulled(&link, &ours, "e1", 200, Fields { priority: Some(2), ..ours.clone() });
        assert_eq!((how, first.clashes.len()), (ApplyHow::Applied, 0));
        let (_, how) = pulled(&first, &ours, "e2", 300, Fields { priority: Some(3), ..ours.clone() });
        assert_eq!(how, ApplyHow::Applied);
        // A push of the vault's side is unchanged: the priority it does not read is no change to send.
        assert_eq!(merge::plan_push(&first, &task(), &ours, 1), PushPlan::Unchanged);
    }

    /// The second reading's MED on the edit number: a bind, an unbind and a mapping edit keep the counts `tasks` told.
    #[test]
    fn a_link_made_again_keeps_the_counts_tasks_told() {
        let told = LinkRow { changes_told: 4, told_edits: 3, ..agreed(&fields("t", None)) };
        let kept = told.told_counts();
        assert_eq!((kept.changes_told, kept.told_edits, kept.issue, kept.base.len()), (4, 3, None, 0));
    }

    /// The pack's own revise of the line answers the task's next edit number: it is the one the next revise names.
    #[test]
    fn the_edit_number_tasks_answers_to_the_packs_own_revise_is_kept() {
        use core_pack_api::InnerCall;
        let answered = postcard::to_allocvec(&crate::tasks_forms::Revised { task: task(), revision: 1, edits: 2 }).expect("bytes");
        assert_eq!(crate::body::edits_after_revise(InnerCall::Done(answered), 1), Some(2));
        let moved = core_pack_api::base::register::Refusal::new(core_pack_api::base::register::Name::new("tasks.moved_since_read"), "moved");
        assert_eq!(crate::body::edits_after_revise(InnerCall::Refused(moved), 1), None);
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

    /// The reading's HIGH 5, as the lead ruled it: the pull keeps the old wire's paging inside one sweep (`last`/
    /// `before`, the next `before` is `startCursor` while `hasPreviousPage`, each page's nodes reversed to oldest
    /// first): against a connection that obeys the Relay rule, two pages read every issue once, oldest first.
    /// The second mend's MED (the finished sweep's checkpoint): the next sweep reads from the moment of the newest
    /// update read (old `linear_sync/engine.rs`, `inbound_already_seen`: the update moment decides what is behind),
    /// never from a cursor kept across sweeps. The checkpoint's own issue updated between two sweeps, the issue a
    /// kept cursor would have named updated too, and a newer issue: the next sweep reads all three, and a sweep with
    /// nothing new reads nothing.
    #[test]
    fn a_sweep_reads_every_issue_once_and_the_next_reads_every_update_since_its_checkpoint() {
        let m = mapping();
        let issues = vec![("i1", "2026-01-01T00:00:00Z"), ("i2", "2026-01-02T00:00:00Z"), ("i3", "2026-01-03T00:00:00Z")];
        let (first, after_first) = sweep(&m, &issues, &crate::forms::CursorRow::default());
        assert_eq!(first, ["i1", "i2", "i3"], "every issue once, oldest first across the pages");
        let updated = vec![("i1", "2026-01-01T00:00:00Z"), ("i2", "2026-01-05T00:00:00Z"), ("i3", "2026-01-06T00:00:00Z"), ("i4", "2026-01-04T00:00:00Z")];
        let (second, after_second) = sweep(&m, &updated, &after_first);
        assert_eq!(second, ["i4", "i2", "i3"], "the newer issue and both updated issues, the checkpoint's own among them");
        assert_eq!((after_first.cursor.as_deref(), after_first.since.as_ref().map(|c| c.issue_id.as_str())), (None, Some("i3")), "no cursor kept; the checkpoint is the newest update");
        let (third, _) = sweep(&m, &updated, &after_second);
        assert_eq!(third, Vec::<String>::new(), "nothing new: nothing read again");
    }

    #[test]
    fn the_page_request_is_the_old_query_with_its_variables() {
        let frame = wire::page("team-1", 1_796_256_000_000, Some("c1"), 50);
        assert_eq!((frame.host.as_str(), frame.method.as_str(), frame.path.as_str()), ("api.linear.app", "POST", "/graphql"));
        let body: Value = serde_json::from_slice(&frame.body).expect("JSON");
        assert_eq!(body, json!({ "query": wire::PAGE_QUERY, "variables": { "team": "team-1", "since": "2026-12-03T00:00:00.000Z", "before": "c1", "last": 50 } }));
        assert!(frame.login.is_none() && frame.headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case("authorization")));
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

    /// Ruling 1(a) and 4 of the mend run: a create is asked under the id of the link's create operation, the same
    /// for a retry (the task's revision moved), a second call or a second machine; and a port's answer is read in the
    /// Gate's own frame (`FarAnswer::encode`), while bytes in the pack's own form are refused.
    #[test]
    fn a_create_asks_for_one_issue_per_link_and_the_answer_is_read_in_the_gates_frame() {
        use crate::forms::LinkRow;
        use crate::merge::{self, PushPlan};
        use core_pack_api::base::fingerprint::{Id, Purpose};
        let task = Id::of(Purpose::new("linear.test"), &[b"task"]);
        let link = LinkRow { task: Some(task), mapping_revision: 3, owed: true, ..LinkRow::default() };
        let fields = Fields { title: "t".into(), status: "open".into(), ..Fields::default() };
        let op = |revision: u64| match merge::plan_push(&link, &task, &fields, revision) {
            PushPlan::Create { operation } => operation,
            other => panic!("a create: {other:?}"),
        };
        assert_eq!(op(1), op(2), "a retry after a failure moved the task's revision: still ONE issue id");
        let id = wire::issue_id_of(&op(1));
        assert!(id.len() == 36 && id.as_bytes()[14] == b'4', "a UUID of version 4 form: {id}");
        let create: Value = serde_json::from_slice(&mapping().create(&fields, &id).body).expect("JSON");
        assert_eq!(create["variables"]["input"]["id"], json!(id));
        let rebound = LinkRow { mapping_revision: 4, ..link.clone() };
        assert_ne!(merge::create_operation(&task, &rebound), op(1), "a new generation of the link is a new issue");
        let answer = FarAnswer { status: 200, body: br#"{"data":{}}"#.to_vec(), ..Default::default() };
        assert_eq!(wire::far_answer(&answer.encode()), Ok(answer.clone()));
        assert_eq!(wire::far_answer(&postcard::to_allocvec(&answer).expect("bytes")).expect_err("refused").word, words::ANSWER_UNREADABLE);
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
