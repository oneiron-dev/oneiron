//! The pure parts and the declaration: the old evaluator's and codec's rules as properties.

use crate::declaration;
use crate::forms::{Phase, Promise, QuotaWindow, Schedule};
use crate::schedule::{self, ScheduleFault, Slot};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

const DAY: u64 = 86_400_000;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the commitments pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// An agent's Grant (`delegate`) holds every power of the pack but `commitments.keep`: the body refuses a keep by
/// hand to every caller who is not a person, so the preset offers none.
#[test]
fn the_delegate_preset_holds_every_power_but_keep_and_a_member_holds_keep() {
    use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER};
    let presets = declaration().words.role_presets;
    let holds = |role, verb| presets.iter().any(|preset| preset.role == role && preset.powers.contains(&verb));
    assert!(!holds(DELEGATE, crate::verbs::KEEP) && holds(DELEGATE, crate::verbs::MAKE) && holds(MEMBER, crate::verbs::KEEP));
}

#[test]
fn every_key_is_normal_and_holds_todays_number() {
    let d = declaration();
    let int = |name: &core_pack_api::base::register::Name| d.keys.iter().find(|k| &k.name == name).and_then(|k| k.default.as_int());
    assert_eq!(int(&crate::keys::LEAD), Some(86_400), "DEFAULT_LEAD, in seconds");
    assert_eq!(int(&crate::keys::TEXT_MAX), Some(8_192));
    assert_eq!(int(&crate::keys::REFERENCE_MAX), Some(1_024));
    assert_eq!(int(&crate::keys::SCHEDULE_TEXT_MAX), Some(1_024));
    assert_eq!(int(&crate::keys::SLOTS_PER_PASS), Some(100));
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    assert!(
        d.keys
            .iter()
            .filter(|k| !owner_open.contains(&k.name))
            .all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky),
        "no key of this pack guards one of the four losses"
    );
}

/// The old codec: a promise's form is a closed schema.
#[test]
fn the_promise_form_refuses_an_unknown_a_doubled_a_missing_and_a_wrongly_typed_field() {
    let id = serde_json::to_string(&Id::of(schedule::PURPOSE_OCCURRENCE, &[b"x"])).expect("an id encodes");
    let good = format!(
        r#"{{"obligor":{{"kind":"owner","entity":{id}}},"counterpart":{id},"content":{{"text":"t","payload_ref":null}},"schedule":null,"strength":"commitment","stated":"open","birth":{{"kind":"brief","reference":"r"}}}}"#
    );
    assert_eq!(serde_json::from_str::<Promise>(&good).expect("the full form reads").lead_seconds, None, "a row written before the promise carried its own lead reads");
    let unknown = good.replacen(r#""schedule":null"#, r#""schedule":null,"colour":"red""#, 1);
    let doubled = good.replacen(r#""schedule":null"#, r#""schedule":null,"schedule":null"#, 1);
    let missing = good.replacen(r#","schedule":null"#, "", 1);
    let wrong = good.replacen(r#""strength":"commitment""#, r#""strength":7"#, 1);
    for bad in [unknown, doubled, missing, wrong] {
        assert!(serde_json::from_str::<Promise>(&bad).is_err(), "refused: {bad}");
    }
}

#[test]
fn a_schedule_that_cannot_hold_is_refused_with_its_reason() {
    let max = 1_024;
    assert!(matches!(schedule::check(&Schedule::Interval { period_ms: 0, anchor: Moment(0) }, max), Err(ScheduleFault::Invalid(_))));
    let week = |tz: &str| Schedule::Quota { count: 1, window: QuotaWindow::IsoWeek { tz: tz.into() } };
    assert!(matches!(schedule::check(&Schedule::Quota { count: 0, window: QuotaWindow::IsoWeek { tz: "UTC".into() } }, max), Err(ScheduleFault::Invalid(_))));
    assert!(matches!(schedule::check(&week(""), max), Err(ScheduleFault::Invalid(_))));
    assert!(matches!(schedule::check(&week(&"Z".repeat(1_025)), max), Err(ScheduleFault::TooLong)));
    assert!(matches!(schedule::check(&week("Europe/Paris"), max), Err(ScheduleFault::NotBuilt)));
    assert!(schedule::check(&week("UTC"), max).is_ok());
    let rule = Schedule::CalendarRule { rule: "FREQ=DAILY".into(), tz: "UTC".into() };
    assert!(matches!(schedule::check(&rule, max), Err(ScheduleFault::NotBuilt)));
}

#[test]
fn a_week_starts_on_monday_utc() {
    // 1970-01-05 was a Monday.
    assert_eq!(schedule::week_start(Moment(4 * DAY)), 4 * DAY);
    assert_eq!(schedule::week_start(Moment(10 * DAY + 5)), 4 * DAY);
    assert_eq!(schedule::week_start(Moment(11 * DAY)), 11 * DAY);
}

proptest! {
    /// An occurrence's id comes from the promise and its window, never from a run: the same slot, the same id;
    /// another window or ordinal, another id.
    #[test]
    fn an_occurrences_id_is_the_fingerprint_of_its_promise_and_window(a in any::<u64>(), b in any::<u64>(), ordinal in any::<u32>()) {
        let promise = Id::of(schedule::PURPOSE_OCCURRENCE, &[b"promise"]);
        let slot = Slot { ordinal, from: Moment(a.min(b)), to: Moment(a.max(b)), due: Some(Moment(a.max(b))) };
        prop_assert_eq!(schedule::occurrence_id(promise, &slot), schedule::occurrence_id(promise, &slot));
        let other = Slot { ordinal: ordinal.wrapping_add(1), ..slot };
        prop_assert_ne!(schedule::occurrence_id(promise, &slot), schedule::occurrence_id(promise, &other));
    }

    /// Every slot's window holds its due moment (the old `CommitmentOccurrence::validate`), and an interval's
    /// first slot is due at or after the moment it was made.
    #[test]
    fn a_slot_holds_its_due_moment_and_an_intervals_first_slot_is_not_in_the_past(period in 1u64..10 * DAY, anchor in 0u64..1_000 * DAY, at in 0u64..1_000 * DAY, k in 0u64..50, count in 1u32..20) {
        let interval = Schedule::Interval { period_ms: period, anchor: Moment(anchor) };
        let first = schedule::first_index(&interval, Moment(at));
        let slot = schedule::slot(&interval, first, Moment(at)).expect("a slot");
        prop_assert!(slot.due.expect("due").0 >= at);
        let quota = Schedule::Quota { count, window: QuotaWindow::IsoWeek { tz: "UTC".into() } };
        for s in [schedule::slot(&interval, k, Moment(at)), schedule::slot(&quota, k, Moment(at))].into_iter().flatten() {
            let due = s.due.expect("a slot of a schedule is due");
            prop_assert!(s.from <= due && due <= s.to);
        }
    }

    /// A lead longer than the time since the epoch saturates: "coming due" at once, never an overflow; the
    /// phases come in order, and lapsed is strictly after the due moment (the old sweep's `at < now`).
    #[test]
    fn the_phases_come_in_order_and_a_long_lead_saturates(due in 0..u64::MAX, lead in any::<u64>()) {
        let coming = schedule::phase_at(Moment(due), Moment(due), Phase::ComingDue, lead);
        let at = schedule::phase_at(Moment(due), Moment(due), Phase::Due, lead);
        let lapsed = schedule::phase_at(Moment(due), Moment(due), Phase::Lapsed, lead);
        prop_assert!(coming <= at && at < lapsed);
    }

    /// The old `next_quota_due`: a count in a week goes on in the week that holds now, however many weeks were
    /// skipped; a slot already past that week's first is kept; any other schedule goes on where it was.
    #[test]
    fn a_count_in_a_week_goes_on_in_the_week_of_now(count in 1u32..50, made in 4 * DAY..1_000 * DAY, later in 0u64..1_000 * DAY, k in 0u64..200) {
        let quota = Schedule::Quota { count, window: QuotaWindow::IsoWeek { tz: "UTC".into() } };
        let now = Moment(made + later);
        let first = schedule::not_before(&quota, 0, Moment(made), now);
        let slot = schedule::slot(&quota, first, Moment(made)).expect("a slot");
        prop_assert!(slot.from <= now && now <= slot.to, "the slot's week holds now");
        prop_assert_eq!(slot.ordinal, 0);
        prop_assert_eq!(schedule::not_before(&quota, k, Moment(made), now), k.max(first));
        let interval = Schedule::Interval { period_ms: DAY, anchor: Moment(made) };
        prop_assert_eq!(schedule::not_before(&interval, k, Moment(made), now), k);
    }

    /// A count in a period: `count` slots in each week, all due at the week's last moment, ordinals 0 to count-1.
    #[test]
    fn a_quota_makes_count_slots_a_week(count in 1u32..50, made in 0u64..1_000 * DAY) {
        let quota = Schedule::Quota { count, window: QuotaWindow::IsoWeek { tz: "UTC".into() } };
        let week: Vec<Slot> = (0..u64::from(count)).filter_map(|k| schedule::slot(&quota, k, Moment(made))).collect();
        prop_assert_eq!(week.len(), count as usize);
        prop_assert!(week.iter().enumerate().all(|(i, s)| s.ordinal == i as u32 && s.from == week[0].from));
        let next = schedule::slot(&quota, u64::from(count), Moment(made)).expect("the next week");
        prop_assert_eq!(next.from.0, week[0].to.0 + 1);
    }
}

/// Sentence 5's two rules of WHOSE done result keeps, judged on what `tasks.get` answers: the task is read by the
/// real fold of `tasks` (`pack_tasks::state::state_of`), told in its published answer `TaskSeen` and decoded as
/// this pack decodes it. On one machine the real verbs reach neither case (only the holder of the open try
/// finishes); both come from facts of two machines that meet.
mod whose_done_result_keeps {
    use super::*;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    use pack_tasks::facts::{Holder, Standing};
    use pack_tasks::forms::{Outcome, ResultSeen as ResultTold, TaskSeen as TaskTold, TaskState};
    use pack_tasks::state::{ResultSeen, state_of};
    use pack_tasks::tree::Role;
    use std::collections::BTreeSet;

    fn id(word: &[u8]) -> Id {
        Id::of(schedule::PURPOSE_OCCURRENCE, &[word])
    }

    /// The state the real fold reads, and whether this pack reads the answer as done by the holder whose accept
    /// counts.
    fn read_by_the_pack(standing: &Standing, result: ResultSeen) -> (TaskState, bool) {
        let state = state_of(Role::Task, standing, std::slice::from_ref(&result), &[], &BTreeSet::new(), false);
        let told = TaskTold {
            task: id(b"task"),
            line: String::new(),
            role: Role::Task,
            state,
            ready: true,
            parent: None,
            waits_on: Vec::new(),
            due: None,
            type_ref: None,
            owner: standing.owner,
            assignee: standing.assignee,
            holder: standing.holder.map(|h| h.by),
            attempt: standing.holder.map(|h| h.attempt),
            partner: None,
            open_to_take: false,
            watch: false,
            blocked_on: Vec::new(),
            fork: standing.fork,
            brief: None,
            result: Some(ResultTold {
                outcome: result.outcome,
                text: String::new(),
                attempt: result.attempt,
                by: result.by,
                behind: None,
                judged: None,
            }),
            ask: None,
            key: RowKey::by_id(TABLE_ENTITY, id(b"task")),
            done_at: (state == TaskState::Done).then_some(result.at),
        };
        let bytes = postcard::to_allocvec(&told).expect("an answer encodes");
        let seen: crate::body::jobs::TaskSeen = postcard::from_bytes(&bytes).expect("the pack reads tasks' answer");
        (state, seen.done_by_its_holder())
    }

    fn done_by(by: Id) -> ResultSeen {
        ResultSeen { id: id(b"result"), attempt: Some(id(b"try")), outcome: Outcome::Done, by, at: Moment(20) }
    }

    fn tried(by: Id, attempt: &[u8]) -> Holder {
        Holder { by, attempt: id(attempt), number: 1, at: Moment(10) }
    }

    /// The holder's rule. Cy took the task and accepted it; the owner's Assigned to Ben stands over the take (the
    /// fold closes Cy's try and still counts it), and Cy's done result, written on another machine before the two
    /// met, closes the task: it reads as done, by Cy. The owner named Ben to do the work: Cy's result keeps nothing.
    /// The same result by the one assigned keeps.
    #[test]
    fn a_done_result_by_one_who_does_not_hold_the_task_keeps_nothing_and_the_same_result_by_its_holder_keeps() {
        let (owner, ben, cy) = (id(b"owner"), id(b"ben"), id(b"cy"));
        let over_a_take = Standing { owner: Some(owner), assignee: Some(ben), tries: vec![tried(cy, b"try")], overruled: BTreeSet::from([id(b"try")]), ..Standing::default() };
        assert_eq!(read_by_the_pack(&over_a_take, done_by(cy)), (TaskState::Done, false), "the fold reads Cy's counted try as done; it keeps nothing");
        let held = Standing { owner: Some(owner), assignee: Some(ben), tries: vec![tried(ben, b"try")], ..Standing::default() };
        assert_eq!(read_by_the_pack(&held, done_by(ben)), (TaskState::Done, true), "the result of the one assigned keeps");
    }

    /// The fork's rule: "the holder whose accept counts" is undisputed. Two Assigned facts named Ben and Cy for one
    /// assignment (two machines): both tries count and nobody holds the task. The owner then cancelled it; the
    /// fold reads a cancelled task as the result that landed before the cancel, and tests the cancel BEFORE the
    /// fork (packs/pack-tasks/src/state.rs, `state_of`), so Ben's done result reads as done beside the fork. It
    /// keeps nothing: whose accept counts is disputed. The old `fulfill_commitments_for_brief` knew one completer
    /// of a brief and no fork; the rule carries sentence 5's "the holder whose accept counts". Resolved to Ben, the
    /// same result keeps.
    #[test]
    fn a_task_cancelled_over_a_fork_reads_as_done_in_the_fold_and_keeps_nothing_while_whose_accept_counts_is_disputed() {
        let (owner, ben, cy) = (id(b"owner"), id(b"ben"), id(b"cy"));
        let tries = vec![tried(ben, b"try"), tried(cy, b"other try")];
        let forked = Standing { owner: Some(owner), fork: Some((id(b"to ben"), id(b"to cy"))), tries, cancelled: true, cancelled_at: Some(Moment(30)), ..Standing::default() };
        assert_eq!(read_by_the_pack(&forked, done_by(ben)), (TaskState::Done, false), "the fold reads it as done beside the fork; it keeps nothing");
        let resolved = Standing { fork: None, assignee: Some(ben), ..forked };
        assert_eq!(read_by_the_pack(&resolved, done_by(ben)), (TaskState::Done, true), "with the fork resolved to Ben, his result keeps");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 d656ecd0d1404a056341c350e173d58672878cc8ee327f4fedf7114b62cdfa95",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
