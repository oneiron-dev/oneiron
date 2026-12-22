//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/tasks/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::SetBy;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || name == &HAND_IN_CUT,
            // The board's port, which the pack `board` offers when it is installed.
            NameTable::Port => name == &ports::BOARD_SECTION,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the tasks pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The promise of the risky keys: the guard on an ask's text, its width and the tracker's filler start risky, and
/// no other key does.
#[test]
fn the_keys_of_the_guard_on_an_asks_text_and_the_trackers_filler_are_risky_and_no_other_key_is() {
    let risky: Vec<Name> = declaration().keys.into_iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name).collect();
    assert_eq!(risky, vec![keys::ASK_SECRET_LABEL_GUARD, keys::ASK_SECRET_LABEL_QUALIFIER_WORDS, keys::TRACKER_FILLER]);
}

// ---------------------------------------------------------------------------------------------
// The pure parts: the rules the ported modules keep, as properties
// ---------------------------------------------------------------------------------------------

use crate::ask_rule::{self, ASK_LIMITS, AskOption, AskSpec, Decide, DefaultBranch, Rec, Settled, WordSeen};
use crate::facts::{Fact, FactSeen, FoldRules, fold};
use crate::state::{Outcome, ReportKind, ReportSeen, ResultSeen, TaskState, closed_tries, closing_result, ready, state_of};
use crate::tree::{Role, Streak, may_be_child_of, streak};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn id(n: u8) -> Id {
    Id::of(Purpose::new("tasks.test"), &[&[n]])
}

const OWNER: u8 = 1;
const BEA: u8 = 2;
const CAL: u8 = 3;

fn seen(n: u8, writer: u8, at: u64, fact: Fact) -> FactSeen {
    FactSeen { id: id(n), fact, written_by: id(writer), at: Moment(at) }
}

fn owner_fact() -> FactSeen {
    seen(100, OWNER, 1, Fact::Owner { owner: id(OWNER) })
}

fn assigned(n: u8, by: u8, to: u8, replaces: Option<u8>) -> FactSeen {
    seen(n, by, 2, Fact::Assigned { to: id(to), by: id(by), replaces: replaces.map(id), sets_aside: None })
}

fn accepted(n: u8, by: u8, attempt: u8, number: u32, after: Option<u8>) -> FactSeen {
    seen(n, by, 3 + u64::from(number), Fact::Accepted { by: id(by), attempt: id(attempt), number, after: after.map(id), machine: None })
}

/// A small world of facts a property draws from: owners, assignments in two slots, tries, cancels.
fn any_fact() -> impl Strategy<Value = FactSeen> {
    let person = prop_oneof![Just(OWNER), Just(BEA), Just(CAL)];
    prop_oneof![
        Just(owner_fact()),
        (person.clone(), person.clone(), prop::option::of(Just(110u8))).prop_map(|(by, to, replaces)| assigned(110 + by * 3 + to + replaces.map_or(0, |_| 20), by, to, replaces)),
        (person.clone(), 1u32..3, prop::option::of(Just(50u8))).prop_map(|(by, number, after)| accepted(150 + by * 4 + number as u8, by, 50 + number as u8, number, after)),
        (person.clone(), 1u64..9).prop_map(|(by, at)| seen(200 + by, by, at, Fact::Cancelled { by: id(by) })),
        (person, 1u64..9).prop_map(|(by, at)| seen(210 + by, by, at, Fact::Acked { by: id(by) })),
    ]
}

proptest! {
    /// Facts meet as a set: the same facts in any order, and with any of them repeated, fold to the same standing.
    #[test]
    fn the_fold_of_the_facts_gives_the_same_standing_in_any_order(facts in prop::collection::vec(any_fact(), 0..12), seed in any::<u64>(), open in any::<bool>()) {
        let rules = FoldRules { lead: None, open_to_take: open, is_ask: false };
        let closed: BTreeSet<Id> = [id(50)].into_iter().collect();
        let mut shuffled = facts.clone();
        let len = shuffled.len().max(1);
        for at in 0..shuffled.len() {
            shuffled.swap(at, (seed as usize).wrapping_mul(at + 7) % len);
        }
        shuffled.extend(facts.iter().take(2).cloned());
        prop_assert_eq!(fold(&facts, &closed, &closed, &rules), fold(&shuffled, &closed, &closed, &rules));
    }

    /// The same words in any order give the same counted words and the same settlement, under every rule.
    #[test]
    fn the_same_words_in_any_order_give_the_same_settlement(said in prop::collection::vec((0u8..4, 0u8..3, 1u64..6), 0..10), rule in 0u8..4, seed in any::<u64>()) {
        let spec = AskSpec { decide: match rule { 0 => Some(Decide::First), 1 => Some(Decide::All { answer: "a".into() }), 2 => Some(Decide::AtLeast { count: 2, answer: "a".into() }), _ => None }, ..ask(&[BEA, CAL, 4]) };
        let words: Vec<WordSeen> = said.iter().enumerate().map(|(n, (by, option, at))| WordSeen { id: id(n as u8), by: id(BEA + by), option: ["a", "b", "zz"][*option as usize].into(), at: Moment(*at) }).collect();
        let mut shuffled = words.clone();
        let len = shuffled.len().max(1);
        for at in 0..shuffled.len() {
            shuffled.swap(at, (seed as usize).wrapping_mul(at + 3) % len);
        }
        prop_assert_eq!(ask_rule::counted(&spec, &words), ask_rule::counted(&spec, &shuffled));
        prop_assert_eq!(ask_rule::settle(&spec, &words), ask_rule::settle(&spec, &shuffled));
        // One counted word for each person asked, each for an option of the ask.
        let counted = ask_rule::counted(&spec, &words);
        let people: BTreeSet<Id> = counted.iter().map(|word| word.by).collect();
        prop_assert!(people.len() == counted.len() && counted.iter().all(|word| spec.who.contains(&word.by) && word.option != "zz"));
    }

    /// The streak is made from the days alone: any order, any repeats, the same streak; and never longer than the days.
    #[test]
    fn a_habits_streak_is_the_same_for_the_same_days_in_any_order(days in prop::collection::vec(0u64..40, 0..30)) {
        let mut reversed = days.clone();
        reversed.reverse();
        reversed.extend(days.iter().copied());
        let made = streak(&days);
        prop_assert_eq!(made, streak(&reversed));
        let distinct: BTreeSet<u64> = days.iter().copied().collect();
        prop_assert!(made.current <= made.longest && made.longest as usize <= distinct.len());
    }
}

fn ask(who: &[u8]) -> AskSpec {
    let option = |id: &str| AskOption { id: id.into(), then: format!("then {id}") };
    AskSpec { what: "which way?".into(), options: vec![option("a"), option("b")], rec: None, who: who.iter().map(|n| id(*n)).collect(), need: 0, decide: None, until: None, default: DefaultBranch::Hold, consult: false, about: None }
}

fn word(n: u8, by: u8, option: &str, at: u64) -> WordSeen {
    WordSeen { id: id(n), by: id(by), option: option.into(), at: Moment(at) }
}

#[test]
fn two_assigned_facts_that_name_different_people_for_one_assignment_close_the_task_and_nobody_is_picked() {
    let facts = [owner_fact(), assigned(10, OWNER, BEA, None), assigned(11, OWNER, CAL, None), accepted(12, BEA, 50, 1, None)];
    let standing = fold(&facts, &BTreeSet::new(), &BTreeSet::new(), &FoldRules::default());
    let fork = standing.fork.expect("a fork");
    assert_eq!(BTreeSet::from([fork.0, fork.1]), BTreeSet::from([id(BEA), id(CAL)]), "both people are named");
    assert_eq!((standing.assignee, standing.holder), (None, None), "nobody is picked and nobody holds it");
    assert_eq!(state_of(Role::Task, &standing, &[], &[], &BTreeSet::new(), false), TaskState::Forked);
    // A reassign names the one it replaces: a different person in the NEXT slot is no fork.
    let replaced = [owner_fact(), assigned(10, OWNER, BEA, None), assigned(11, OWNER, CAL, Some(10))];
    let standing = fold(&replaced, &BTreeSet::new(), &BTreeSet::new(), &FoldRules::default());
    assert_eq!((standing.fork, standing.assignee, standing.assignment), (None, Some(id(CAL)), Some(id(11))));
}

/// Row m3-dispatch-many-by-a-seat: a dispatch's Given counts from its proved writer as an owner's assign does (the
/// Gate judged the giving power at the act); one whose writer is not the one it names is skipped; the assignee's
/// accept then holds the task; an owner's reassign stands in place of it; a Given and an owner's Assigned to another
/// in the same slot are a fork.
#[test]
fn a_dispatchs_given_counts_from_its_writer_as_an_owners_assign_and_a_forged_one_is_skipped() {
    let rules = FoldRules::default();
    let given = |n: u8, by: u8, to: u8| seen(n, by, 2, Fact::Given { to: id(to), by: id(by) });
    let standing = fold(&[owner_fact(), given(10, BEA, CAL)], &BTreeSet::new(), &BTreeSet::new(), &rules);
    assert_eq!((standing.assignee, standing.by_take, standing.assignment), (Some(id(CAL)), false, Some(id(10))));
    assert_eq!(state_of(Role::Task, &standing, &[], &[], &BTreeSet::new(), false), TaskState::Assigned);
    let forged = [owner_fact(), seen(10, CAL, 2, Fact::Given { to: id(CAL), by: id(BEA) })];
    assert_eq!(fold(&forged, &BTreeSet::new(), &BTreeSet::new(), &rules).assignee, None, "a name inside the fact is no proof");
    let held = fold(&[owner_fact(), given(10, BEA, CAL), accepted(12, CAL, 50, 1, None)], &BTreeSet::new(), &BTreeSet::new(), &rules);
    assert_eq!(held.holder.map(|h| h.by), Some(id(CAL)), "the one it was given to holds it");
    let reassigned = fold(&[owner_fact(), given(10, BEA, CAL), assigned(11, OWNER, BEA, Some(10))], &BTreeSet::new(), &BTreeSet::new(), &rules);
    assert_eq!((reassigned.fork, reassigned.assignee), (None, Some(id(BEA))));
    let forked = fold(&[owner_fact(), given(10, BEA, CAL), assigned(11, OWNER, BEA, None)], &BTreeSet::new(), &BTreeSet::new(), &rules);
    assert!(forked.fork.is_some() && forked.assignee.is_none());
}

#[test]
fn a_fact_counts_by_who_provably_wrote_it_and_one_that_proves_nothing_is_skipped() {
    let rules = FoldRules::default();
    // No owner fact, or two that name different owners: nothing counts.
    assert_eq!(fold(&[assigned(10, OWNER, BEA, None)], &BTreeSet::new(), &BTreeSet::new(), &rules).assignee, None);
    let two_owners = [owner_fact(), seen(101, BEA, 1, Fact::Owner { owner: id(BEA) }), assigned(10, OWNER, BEA, None)];
    assert_eq!(fold(&two_owners, &BTreeSet::new(), &BTreeSet::new(), &rules), Default::default(), "an owner fork fails closed");
    // An owner fact that names someone its writer is not proves nothing.
    assert_eq!(fold(&[seen(100, BEA, 1, Fact::Owner { owner: id(OWNER) })], &BTreeSet::new(), &BTreeSet::new(), &rules).owner, None);
    // An assign counts only from the owner (or the lead); an accept only from the one assigned.
    let by_a_member = [owner_fact(), assigned(10, BEA, CAL, None)];
    assert_eq!(fold(&by_a_member, &BTreeSet::new(), &BTreeSet::new(), &rules).assignee, None);
    assert_eq!(fold(&by_a_member, &BTreeSet::new(), &BTreeSet::new(), &FoldRules { lead: Some(id(BEA)), ..rules }).assignee, Some(id(CAL)), "the lead assigns beside the owner");
    let accept_by_another = [owner_fact(), assigned(10, OWNER, BEA, None), accepted(12, CAL, 50, 1, None)];
    assert_eq!(fold(&accept_by_another, &BTreeSet::new(), &BTreeSet::new(), &rules).holder, None);
    // A name inside the fact is no proof: an Assigned "by the owner" that another wrote is skipped.
    let forged = [owner_fact(), seen(10, BEA, 2, Fact::Assigned { to: id(BEA), by: id(OWNER), replaces: None, sets_aside: None })];
    assert_eq!(fold(&forged, &BTreeSet::new(), &BTreeSet::new(), &rules).assignee, None);
    // A cancel counts from any proved writer.
    let cancelled = [owner_fact(), seen(20, CAL, 5, Fact::Cancelled { by: id(CAL) })];
    assert!(fold(&cancelled, &BTreeSet::new(), &BTreeSet::new(), &rules).cancelled);
    // An acknowledgement counts from the owner; the newest stands, and it answers what was settled up to its own
    // moment and nothing settled after it.
    let acked = [owner_fact(), seen(30, OWNER, 4, Fact::Acked { by: id(OWNER) }), seen(31, OWNER, 6, Fact::Acked { by: id(OWNER) }), seen(32, CAL, 9, Fact::Acked { by: id(CAL) })];
    let standing = fold(&acked, &BTreeSet::new(), &BTreeSet::new(), &rules);
    assert_eq!(standing.acked, Some(Moment(6)), "a member's acknowledgement proves nothing");
    assert_eq!((standing.ack_answers(Moment(5)), standing.ack_answers(Moment(6)), standing.ack_answers(Moment(7))), (true, true, false));
}

#[test]
fn a_take_counts_only_on_a_task_open_to_take_and_an_owners_assign_stands_over_it() {
    let take = [owner_fact(), assigned(10, BEA, BEA, None), accepted(12, BEA, 50, 1, None)];
    assert_eq!(fold(&take, &BTreeSet::new(), &BTreeSet::new(), &FoldRules::default()).holder, None, "not open to take: the take proves nothing");
    let open = FoldRules { open_to_take: true, ..FoldRules::default() };
    assert_eq!(fold(&take, &BTreeSet::new(), &BTreeSet::new(), &open).holder.map(|holder| holder.by), Some(id(BEA)));
    let met_an_assign = [owner_fact(), assigned(10, BEA, BEA, None), assigned(11, OWNER, CAL, None)];
    let standing = fold(&met_an_assign, &BTreeSet::new(), &BTreeSet::new(), &open);
    assert_eq!((standing.assignee, standing.fork), (Some(id(CAL)), None), "an assign meets a take: the assign stands");
}

#[test]
fn an_accepted_fact_counts_only_when_the_try_before_it_is_closed() {
    let facts = [owner_fact(), assigned(10, OWNER, BEA, None), accepted(12, BEA, 50, 1, None), accepted(13, BEA, 51, 2, Some(50))];
    let open = fold(&facts, &BTreeSet::new(), &BTreeSet::new(), &FoldRules::default());
    assert_eq!(open.holder.map(|holder| holder.attempt), Some(id(50)), "the first try is open: the second does not count");
    let closed = fold(&facts, &BTreeSet::from([id(50)]), &BTreeSet::new(), &FoldRules::default());
    assert_eq!(closed.holder.map(|holder| (holder.attempt, holder.number)), Some((id(51), 2)), "the first try is closed: the second holds");
    assert_eq!(closed.tries.len(), 2);
}

#[test]
fn a_cancel_wins_over_what_did_not_see_it_and_does_not_undo_a_result_that_landed_before_it() {
    let facts = |cancel_at: u64| [owner_fact(), assigned(10, OWNER, BEA, None), accepted(12, BEA, 50, 1, None), seen(20, OWNER, cancel_at, Fact::Cancelled { by: id(OWNER) })];
    let result = |at: u64, outcome: Outcome| ResultSeen { id: id(60), attempt: Some(id(50)), outcome, by: id(BEA), at: Moment(at) };
    let state = |cancel_at: u64, results: &[ResultSeen]| {
        let standing = fold(&facts(cancel_at), &closed_tries(results, &[]), &BTreeSet::new(), &FoldRules::default());
        state_of(Role::Task, &standing, results, &[], &BTreeSet::new(), false)
    };
    assert_eq!(state(9, &[]), TaskState::Cancelled, "a cancel wins over the assign and the accept");
    assert_eq!(state(9, &[result(7, Outcome::Done)]), TaskState::Done, "a result that landed before the cancel stands");
    assert_eq!(state(5, &[result(7, Outcome::Done)]), TaskState::Cancelled, "a result after the cancel does not undo it");
}

#[test]
fn a_try_that_failed_or_was_given_back_leaves_the_promise_standing_and_a_result_set_aside_closes_nothing() {
    let facts = [owner_fact(), assigned(10, OWNER, BEA, None), accepted(12, BEA, 50, 1, None)];
    let result = |n: u8, attempt: Option<u8>, by: u8, outcome: Outcome| ResultSeen { id: id(n), attempt: attempt.map(id), outcome, by: id(by), at: Moment(8) };
    let state = |results: &[ResultSeen], reports: &[ReportSeen], aside: &BTreeSet<Id>| state_of(Role::Task, &fold(&facts, &closed_tries(results, reports), &crate::state::given_back_tries(reports), &FoldRules::default()), results, reports, aside, false);
    assert_eq!(state(&[result(60, Some(50), BEA, Outcome::Failed)], &[], &BTreeSet::new()), TaskState::Assigned, "the try failed: the task waits for the next try");
    let given_back = ReportSeen { id: id(70), attempt: Some(id(50)), kind: ReportKind::GivenBack, on: Vec::new(), by: id(BEA), at: Moment(8) };
    assert_eq!(state(&[], &[given_back], &BTreeSet::new()), TaskState::Assigned);
    let blocked = ReportSeen { id: id(71), attempt: Some(id(50)), kind: ReportKind::Blocked, on: vec![id(9)], by: id(BEA), at: Moment(8) };
    assert_eq!(state(&[], &[blocked.clone()], &BTreeSet::new()), TaskState::Blocked);
    let progress = ReportSeen { id: id(72), kind: ReportKind::Progress, at: Moment(9), on: Vec::new(), ..blocked.clone() };
    assert_eq!(state(&[], &[blocked, progress], &BTreeSet::new()), TaskState::Taken, "a later word of progress ends the block");
    let done = [result(60, Some(50), BEA, Outcome::Done)];
    assert_eq!(state(&done, &[], &BTreeSet::new()), TaskState::Done);
    assert_eq!(state(&done, &[], &BTreeSet::from([id(60)])), TaskState::Assigned, "a result a redo set aside closes nothing");
    // Of two results, the one from the holder whose Accepted counts closes it; another's changes nothing.
    let standing = fold(&facts, &BTreeSet::from([id(50)]), &BTreeSet::new(), &FoldRules::default());
    let both = [result(61, Some(50), CAL, Outcome::Done), result(60, Some(50), BEA, Outcome::Done)];
    assert_eq!(closing_result(&standing, &both, &BTreeSet::new()).map(|result| result.id), Some(id(60)));
    // The owner closes as failed with a result that names no try; nobody else does.
    assert_eq!(state(&[result(62, None, OWNER, Outcome::Failed)], &[], &BTreeSet::new()), TaskState::Failed);
    assert_eq!(state(&[result(62, None, CAL, Outcome::Failed)], &[], &BTreeSet::new()), TaskState::Taken);
}

#[test]
fn ready_means_everything_it_waits_on_has_a_result_and_a_dependency_the_reader_cannot_see_counts_as_not_done() {
    assert!(ready(&[]));
    assert!(ready(&[Some(TaskState::Done), Some(TaskState::Settled)]));
    assert!(!ready(&[Some(TaskState::Done), None]), "a dependency out of sight is not done");
    for state in [TaskState::Open, TaskState::Assigned, TaskState::Taken, TaskState::Blocked, TaskState::Failed, TaskState::Cancelled, TaskState::Asked, TaskState::Withdrawn] {
        assert!(!ready(&[Some(state)]), "{} is no result", state.word());
    }
}

#[test]
fn the_role_tree_is_the_old_nesting_matrix_and_an_ask_hangs_anywhere() {
    use Role::*;
    for (child, parent, allowed) in [(Milestone, Goal, true), (Task, Milestone, true), (Checkin, Habit, true), (Task, Goal, false), (Task, Task, false), (Checkin, Task, false), (Goal, Goal, false), (Habit, Goal, false)] {
        assert_eq!(may_be_child_of(child, Some(parent)), allowed, "{} under {}", child.word(), parent.word());
    }
    for role in [Task, Goal, Milestone, Habit, Checkin, Ask] {
        assert!(may_be_child_of(role, None), "a root of any role is legal");
        assert!(may_be_child_of(Ask, Some(role)));
        assert_eq!(Role::from_word(role.word()), Some(role));
    }
    assert_eq!(streak(&[3, 1, 2, 2, 9, 10]), Streak { current: 2, longest: 3 });
}

#[test]
fn an_ask_settles_by_its_rule_first_all_of_a_set_at_least_n_and_a_collection_only_on_counted_words() {
    let three = ask(&[BEA, CAL, 4]);
    let first = AskSpec { decide: Some(Decide::First), ..three.clone() };
    assert_eq!(ask_rule::settle(&first, &[word(1, CAL, "b", 5), word(2, BEA, "a", 3)]), Some((Settled::Decided { option: "a".into() }, vec![id(2)])), "the earliest word decides");
    assert_eq!(ask_rule::settle(&first, &[word(1, 9, "a", 1), word(2, BEA, "zz", 2)]), None, "a word of one not asked, or for no option, settles nothing");
    let all = AskSpec { decide: Some(Decide::All { answer: "a".into() }), ..three.clone() };
    assert_eq!(ask_rule::settle(&all, &[word(1, BEA, "a", 1), word(2, CAL, "a", 2)]), None, "two of three: not yet");
    assert_eq!(ask_rule::settle(&all, &[word(1, BEA, "a", 1), word(2, CAL, "a", 2), word(3, 4, "a", 3)]).map(|(how, _)| how), Some(Settled::Decided { option: "a".into() }));
    assert_eq!(ask_rule::settle(&all, &[word(1, BEA, "a", 1), word(2, CAL, "b", 2)]).map(|(how, _)| how), Some(Settled::Conflict), "as many for as against");
    assert_eq!(ask_rule::settle(&all, &[word(1, BEA, "b", 1)]).map(|(how, _)| how), Some(Settled::No), "one said otherwise");
    // Before it settles, a person's later word stands in place of their earlier one.
    assert_eq!(ask_rule::settle(&all, &[word(1, BEA, "b", 1), word(2, BEA, "a", 2), word(3, CAL, "a", 3), word(4, 4, "a", 4)]).map(|(how, _)| how), Some(Settled::Decided { option: "a".into() }));
    let two = AskSpec { decide: Some(Decide::AtLeast { count: 2, answer: "a".into() }), ..three.clone() };
    assert_eq!(ask_rule::settle(&two, &[word(1, BEA, "a", 1)]), None);
    assert_eq!(ask_rule::settle(&two, &[word(1, BEA, "a", 1), word(2, CAL, "a", 2)]).map(|(how, _)| how), Some(Settled::Decided { option: "a".into() }));
    assert_eq!(ask_rule::settle(&two, &[word(1, BEA, "b", 1), word(2, CAL, "b", 2)]).map(|(how, _)| how), Some(Settled::No), "too few are left to reach the number");
    let collect = AskSpec { need: 2, ..three.clone() };
    assert_eq!(ask_rule::settle(&collect, &[word(1, BEA, "a", 1), word(2, 9, "a", 2)]), None, "a word of one not asked is not counted");
    assert_eq!(ask_rule::settle(&collect, &[word(1, BEA, "a", 1), word(2, CAL, "b", 2)]).map(|(how, _)| how), Some(Settled::Collected { words: { let mut said = vec![(id(BEA), "a".to_string()), (id(CAL), "b".to_string())]; said.sort(); said } }));
    assert_eq!((ask_rule::cut_off(&three), ask_rule::cut_off(&AskSpec { consult: true, ..three.clone() })), (Settled::ByDefault { branch: DefaultBranch::Hold }, Settled::NoAnswer));
}

#[test]
fn an_asks_form_is_refused_when_it_does_not_hold_together() {
    let good = ask(&[BEA, CAL]);
    assert_eq!(ask_rule::check(&good, &ASK_LIMITS), Ok(()));
    let rec = |option: &str, why: &str| Some(Rec { option: option.into(), why: why.into() });
    assert_eq!(ask_rule::check(&AskSpec { rec: rec("a", "it is cheaper"), ..good.clone() }, &ASK_LIMITS), Ok(()));
    let bad = [
        AskSpec { what: " ".into(), ..good.clone() },
        AskSpec { options: Vec::new(), ..good.clone() },
        AskSpec { options: vec![good.options[0].clone(), good.options[0].clone()], ..good.clone() },
        AskSpec { rec: rec("zz", "no such option"), ..good.clone() },
        AskSpec { rec: rec("a", "two\nlines"), ..good.clone() },
        AskSpec { who: Vec::new(), ..good.clone() },
        AskSpec { who: vec![id(BEA), id(BEA)], ..good.clone() },
        AskSpec { need: 3, ..good.clone() },
        AskSpec { decide: Some(Decide::All { answer: "zz".into() }), ..good.clone() },
        AskSpec { decide: Some(Decide::AtLeast { count: 3, answer: "a".into() }), ..good.clone() },
        AskSpec { decide: Some(Decide::AtLeast { count: 0, answer: "a".into() }), ..good.clone() },
        AskSpec { what: "x".repeat(ASK_LIMITS.text_bytes + 1), ..good.clone() },
    ];
    for (n, spec) in bad.iter().enumerate() {
        assert!(ask_rule::check(spec, &ASK_LIMITS).is_err(), "the malformed ask number {n} is refused");
    }
}

#[test]
fn the_guard_on_an_asks_text_matches_the_old_cases() {
    use crate::ask_label_guard::{check_spec, named_secret_kind};
    for (text, kind) in [
        ("What is your password?", Some("password")),
        ("send me the API keys", Some("API key")),
        ("the api_key for staging", Some("API key")),
        ("your private SSH key please", Some("private key")),
        ("the one-time login code", Some("one-time code")),
        ("what is the card's number", Some("card number")),
        ("type the PINs here", Some("PIN")),
        ("the pass code of the door", Some("passcode")),
        ("I pinned my opinion to the board", None),
        ("Run verification on the code?", None),
        ("which key opens the shed", None),
    ] {
        assert_eq!(named_secret_kind(text, 2), kind, "{text}");
    }
    assert_eq!(named_secret_kind("your private and very old SSH key", 2), None, "a function word ends the run");
    assert_eq!(named_secret_kind("private old spare SSH key", 2), None, "three words between are past the width of two");
    assert_eq!(named_secret_kind("private old spare SSH key", 3), Some("private key"), "the key's value widens the match");
    let mut spec = ask(&[BEA]);
    spec.options[1].then = "then send the access token".into();
    assert_eq!(check_spec(&spec, 2).map_err(|named| (named.kind, named.field)), Err(("access token", "option's then")), "every text of the ask is checked");
    assert_eq!(check_spec(&ask(&[BEA]), 2), Ok(()));
}

#[test]
fn an_accept_that_proves_nothing_is_no_try_whatever_number_it_claims() {
    // A fact that arrived from elsewhere names a try number 99 by one who was never assigned: it is skipped, so
    // the next try follows the last try that counts and not this one.
    let facts = [owner_fact(), assigned(10, OWNER, BEA, None), accepted(12, BEA, 50, 1, None), accepted(13, CAL, 77, 99, None)];
    let standing = fold(&facts, &BTreeSet::from([id(50)]), &BTreeSet::new(), &FoldRules::default());
    assert_eq!(standing.tries.iter().map(|holder| (holder.attempt, holder.number)).collect::<Vec<_>>(), [(id(50), 1)]);
    assert_eq!(standing.holder, None, "the counting try is closed and the other never counted");
}

/// The promise made to the packs that spelt `TasksSeen` before it gained its last field: the form as it was first
/// published still reads the bytes of the form as it is now.
#[test]
fn the_first_published_form_of_tasks_seen_still_reads_the_bytes_of_the_form_with_its_added_last_field() {
    use crate::forms::{TaskSeen, TasksSeen};
    #[derive(serde::Deserialize)]
    struct FirstTasksSeen {
        tasks: Vec<(u32, TaskSeen)>,
        more: bool,
    }
    let now = TasksSeen { tasks: Vec::new(), more: true, unreadable: 3, next: Some(id(9)) };
    let first: FirstTasksSeen = postcard::from_bytes(&postcard::to_allocvec(&now).expect("plain data")).expect("the first form reads the new bytes");
    assert!(first.tasks.is_empty() && first.more);
}

/// The tracker's request gained the task's place at its end: a filler built against the first form still reads it.
#[test]
fn the_first_published_form_of_the_trackers_request_still_reads_the_bytes_of_the_form_with_the_tasks_place() {
    use crate::forms::{TaskSeen, TrackerChanged, TrackerHow};
    #[derive(serde::Deserialize)]
    struct FirstTrackerChanged {
        task: Id,
        how: TrackerHow,
        seen: Option<TaskSeen>,
    }
    let now = TrackerChanged { task: id(7), how: TrackerHow::Gone, seen: None, place: Some(core_pack_api::rows::scope::Place::whole_world(id(8))), edits: 3 };
    let first: FirstTrackerChanged = postcard::from_bytes(&postcard::to_allocvec(&now).expect("plain data")).expect("the first form reads the new bytes");
    assert!((first.task, first.how) == (id(7), TrackerHow::Gone) && first.seen.is_none());
}

fn take(n: u8, by: u8, at: u64) -> FactSeen {
    seen(n, by, at, Fact::Assigned { to: id(by), by: id(by), replaces: None, sets_aside: None })
}

fn tried(n: u8, by: u8, attempt: u8, number: u32, after: Option<u8>, at: u64) -> FactSeen {
    seen(n, by, at, Fact::Accepted { by: id(by), attempt: id(attempt), number, after: after.map(id), machine: None })
}

/// Sentence 2 on two machines, by the old fold's rule: two takes that have not met are two Assigned facts that name
/// different people for one assignment. That is a FORK that is said: both are named, nobody is picked by a stamp
/// or by the order of arrival, the tries of both count (a result either wrote is kept and shown), and the owner's
/// Assigned in the place of a forked one resolves it.
#[test]
fn two_takes_that_meet_are_a_fork_that_names_both_a_result_either_wrote_is_kept_and_the_owners_word_resolves_it() {
    let open = FoldRules { open_to_take: true, ..FoldRules::default() };
    let none = BTreeSet::new();
    // Cal took at 10 on one machine, Bea at 12 on another; each made try number 1, and Bea finished hers.
    let facts = [owner_fact(), take(10, BEA, 12), tried(11, BEA, 50, 1, None, 12), take(20, CAL, 10), tried(21, CAL, 60, 1, None, 10)];
    let finished = [ResultSeen { id: id(70), attempt: Some(id(50)), outcome: Outcome::Done, by: id(BEA), at: Moment(13) }];
    let closed = BTreeSet::from([id(50)]);
    let mut other_order = facts.clone();
    other_order.reverse();
    for facts in [&facts[..], &other_order[..]] {
        let standing = fold(facts, &closed, &none, &open);
        let fork = standing.fork.expect("two takes that met are a fork");
        assert_eq!(BTreeSet::from([fork.0, fork.1]), BTreeSet::from([id(BEA), id(CAL)]), "both takers are named");
        assert_eq!((standing.assignee, standing.holder, standing.tries.len()), (None, None, 2), "nobody is picked, nobody holds it, and the tries of both count");
        assert_eq!(state_of(Role::Task, &standing, &finished, &[], &none, false), TaskState::Forked, "the fork is said, whatever the stamps say");
        assert_eq!(closing_result(&standing, &finished, &none).map(|result| result.id), Some(id(70)), "the result written before the fork was seen is kept and shown");
    }
    // The owner's word in the place of a forked take resolves it, for either of them; what Bea finished closes the
    // task in both cases (the owner sets it aside by a redo, never the fold in silence).
    for picked in [BEA, CAL] {
        let mut resolved = facts.to_vec();
        resolved.push(assigned(30, OWNER, picked, Some(20)));
        let standing = fold(&resolved, &closed, &none, &open);
        assert_eq!((standing.fork, standing.assignee, standing.by_take), (None, Some(id(picked)), false), "the owner's Assigned stands in place of the fork");
        assert_eq!(state_of(Role::Task, &standing, &finished, &[], &none, false), TaskState::Done, "nothing either of them finished is dropped");
    }
    // An owner's Assigned that met the takes in their own slot stands over both: no fork.
    let mut assigned_over = facts.to_vec();
    assigned_over.push(assigned(30, OWNER, BEA, None));
    let standing = fold(&assigned_over, &none, &none, &open);
    assert_eq!((standing.fork, standing.assignee, standing.by_take), (None, Some(id(BEA)), false), "an owner's Assigned stands over the takes");
}

/// The declared undo of `tasks.take` is `tasks.give_back`: a take whose taker gave back every try it made is
/// spent, so the task reads open again and another taker holds it with no fork. An assignment by the owner that
/// is given back stands: that promise is the owner's to move.
#[test]
fn a_take_that_is_given_back_is_spent_the_task_is_open_again_and_another_taker_then_holds_it_with_no_fork() {
    let open = FoldRules { open_to_take: true, ..FoldRules::default() };
    let none = BTreeSet::new();
    let given_back = BTreeSet::from([id(50)]);
    let facts = [owner_fact(), take(10, BEA, 5), tried(11, BEA, 50, 1, None, 5)];
    let held = fold(&facts, &none, &none, &open);
    assert_eq!((held.assignee, held.holder.map(|holder| holder.by)), (Some(id(BEA)), Some(id(BEA))), "before the give-back the taker holds it: the checks below can fail");
    let standing = fold(&facts, &given_back, &given_back, &open);
    assert_eq!((standing.assignee, standing.holder, standing.fork), (None, None, None));
    assert_eq!(state_of(Role::Task, &standing, &[], &[], &none, false), TaskState::Open, "given back: open for another taker");
    let mut taken_again = facts.to_vec();
    taken_again.extend([take(20, CAL, 7), tried(21, CAL, 60, 2, Some(50), 7)]);
    let standing = fold(&taken_again, &given_back, &given_back, &open);
    assert_eq!((standing.assignee, standing.fork, standing.holder.map(|holder| (holder.by, holder.number))), (Some(id(CAL)), None, Some((id(CAL), 2))), "the spent take is no rival of the new one");
    // A try that ended in a result is not a give-back: the take stands and the task reads done by it.
    let finished = fold(&facts, &given_back, &none, &open);
    assert_eq!(finished.assignee, Some(id(BEA)));
    let by_the_owner = [owner_fact(), assigned(10, OWNER, BEA, None), tried(11, BEA, 50, 1, None, 5)];
    assert_eq!(fold(&by_the_owner, &given_back, &given_back, &open).assignee, Some(id(BEA)), "an owner's assignment that is given back stands");
}

/// Sentence 3, the rule the settling act asks ONCE (an answer, the cutoff) before it writes the ask's one
/// settlement row; no read asks it again.
#[test]
fn the_act_that_settles_an_ask_walks_its_words_in_the_order_of_their_stamps_a_later_word_changes_nothing_and_a_word_after_until_counts_for_nothing() {
    use ask_rule::settled_at;
    let first = AskSpec { decide: Some(Decide::First), ..ask(&[BEA, CAL]) };
    // Bea answered at 10 on one machine and Cal at 5 on another: each machine settled by its own word.
    let (bea, cal) = (word(1, BEA, "a", 10), word(2, CAL, "b", 5));
    for words in [[bea.clone(), cal.clone()], [cal.clone(), bea.clone()]] {
        assert_eq!(settled_at(&first, &words, None, Moment(20)), Some((Settled::Decided { option: "b".into() }, vec![id(2)])), "the earlier stamp decides on both machines");
    }
    // A word after the settlement changes nothing: Cal spoke first, and Cal's later word is kept and not read.
    assert_eq!(settled_at(&first, &[cal.clone(), word(3, CAL, "a", 12)], None, Moment(20)), Some((Settled::Decided { option: "b".into() }, vec![id(2)])));
    // "until": a word in that moment counts, a word after it does not, and from then on the default holds.
    let until = AskSpec { until: Some(Moment(8)), ..first.clone() };
    assert_eq!(settled_at(&until, &[], None, Moment(7)), None, "open before until");
    assert_eq!(settled_at(&until, &[word(1, BEA, "a", 9)], None, Moment(9)), Some((Settled::ByDefault { branch: DefaultBranch::Hold }, vec![])), "a word after until counts for nothing");
    assert_eq!(settled_at(&until, &[word(1, BEA, "a", 8)], None, Moment(9)), Some((Settled::Decided { option: "a".into() }, vec![id(1)])), "a decision beats a timeout at the same instant");
    // Withdrawn before a word and before until: nothing settles, whenever it is read.
    assert_eq!(settled_at(&until, &[word(1, BEA, "a", 6)], Some(Moment(4)), Moment(30)), None);
}

/// A habit's streak is made from ALL its check-ins or the answer says it is partial.
#[test]
fn a_habits_check_in_days_are_read_from_its_own_facts_and_past_the_ceiling_the_answer_is_partial() {
    use crate::body_checkin_days as days;
    let checked = |n: u8, by: u8, writer: u8, at: u64| seen(n, writer, at, Fact::CheckedIn { by: id(by), checkin: id(n) });
    let day = 86_400_000;
    let facts = [owner_fact(), checked(10, BEA, BEA, day), checked(11, BEA, BEA, 2 * day), checked(12, BEA, CAL, 3 * day), checked(13, BEA, BEA, 4 * day)];
    assert_eq!(days(&facts, 10, |_| true), (vec![1, 2, 4], false), "a fact its writer did not write for itself is no check-in");
    assert_eq!(days(&facts, 10, |child| child != id(11)), (vec![1, 4], false), "a check-in whose child is gone counts for nothing");
    assert_eq!(days(&facts, 2, |_| true), (vec![1, 2], true), "past the ceiling the days are a part, and the answer says so");
}

/// The brief's document: every revision reads back as it was written, whatever its text holds (a tab, a line
/// break, a line that looks like a revision's opening).
#[test]
fn the_revisions_of_a_brief_read_back_from_its_document_as_they_were_written() {
    use crate::forms::Brief;
    use crate::revisions::{block, read};
    let first = Brief { objective: "count the birds\n#revision 9\nobjective\tnot this".into(), intent: "a back\\slash and a tab\there".into(), limits: vec![String::new(), "two\r\nlines".into()], read_first: vec!["handle-1".into()], done_means: Vec::new(), ask_when: vec!["#revision 3".into()] };
    let second = Brief { objective: String::new(), ..first.clone() };
    let document = [block(1, &first), block(2, &second)].concat();
    assert_eq!(read(&document), [first, second]);
    assert_eq!(read(""), Vec::<Brief>::new());
}

/// The old rule of WHEN an ask settles (`task_verb/ask_settlement.rs`, `settle_with_cutoff_in`, and the reducers'
/// "a tied opposing electorate is surfaced, never broken by arrival order"): only "first" settles at the first
/// word; every other rule waits until every one asked has spoken, or until "until".
#[test]
fn under_every_rule_but_first_an_ask_settles_when_all_asked_have_spoken_or_at_until_so_a_tie_is_a_tie_whichever_word_came_first() {
    use ask_rule::settled_at;
    let all = AskSpec { decide: Some(Decide::All { answer: "a".into() }), ..ask(&[BEA, CAL]) };
    // One says no before the other says yes, or after: a tie both times, never "no" because the no came first.
    for (bea_at, cal_at) in [(10, 5), (5, 10)] {
        let words = [word(1, BEA, "a", bea_at), word(2, CAL, "b", cal_at)];
        assert_eq!(settled_at(&all, &words, None, Moment(20)).map(|(how, _)| how), Some(Settled::Conflict));
        assert_eq!(settled_at(&all, &words[1..], None, Moment(20)), None, "one word against the answer leaves the ask open: the other has not spoken");
    }
    // Until all have spoken a person's later word stands in place of their earlier one.
    let changed = [word(1, BEA, "b", 3), word(2, BEA, "a", 4), word(3, CAL, "a", 5)];
    assert_eq!(settled_at(&all, &changed, None, Moment(20)), Some((Settled::Decided { option: "a".into() }, vec![id(2), id(3)])));
    // At least two of four: two for the answer do not close it while two others may still tie it.
    let two_of_four = AskSpec { decide: Some(Decide::AtLeast { count: 2, answer: "a".into() }), until: Some(Moment(30)), ..ask(&[BEA, CAL, OWNER, 9]) };
    let two = [word(1, BEA, "a", 3), word(2, CAL, "a", 4)];
    assert_eq!(settled_at(&two_of_four, &two, None, Moment(20)), None);
    assert_eq!(settled_at(&two_of_four, &two, None, Moment(30)).map(|(how, _)| how), Some(Settled::Decided { option: "a".into() }), "at until the words that stand meet the rule");
    let tied = [two[0].clone(), two[1].clone(), word(3, OWNER, "b", 5), word(4, 9, "b", 6)];
    assert_eq!(settled_at(&two_of_four, &tied, None, Moment(20)).map(|(how, _)| how), Some(Settled::Conflict), "all four spoke: two options reached the number");
    // A collection that needs one word of two waits for the second, or for until.
    let one_of_two = AskSpec { need: 1, until: Some(Moment(30)), ..ask(&[BEA, CAL]) };
    assert_eq!(settled_at(&one_of_two, &two[..1], None, Moment(20)), None);
    assert_eq!(settled_at(&one_of_two, &two[..1], None, Moment(30)), Some((Settled::Collected { words: vec![(id(BEA), "a".into())] }, vec![id(1)])));
    assert_eq!(settled_at(&one_of_two, &[], None, Moment(30)), Some((Settled::ByDefault { branch: DefaultBranch::Hold }, vec![])), "nobody spoke: the asker's default");
}

/// THE FORMS OTHER PACKS SPELL, AS LANDED: the bytes of a value of each (postcard, written out by the landed forms'
/// field order; an id is its length 33, its rule 1 and 32 bytes) read through the real type by plain
/// `postcard::from_bytes`, and a request that uses no new field writes back the same bytes. A form from before a
/// field was added at its end reads too; an answer from before reads with the new field at its default.
#[test]
fn the_landed_bytes_of_each_form_another_pack_spells_read_through_the_real_type_and_a_request_writes_them_back() {
    use crate::forms::{AskArgs, Asked, CreateArgs, Created, DefaultBranch, KeyedAskArgs, KeyedAsked, ListArgs, ReviseArgs, Revised, TaskState, TrackerChanged, TrackerHow, TreeArgs};
    const ID: [u8; 34] = {
        let mut id = [0xab; 34];
        (id[0], id[1]) = (33, 1);
        id
    };
    let id = Id::from_stored(&ID[1..]).expect("an id of rule 1");
    fn again<T: serde::Serialize + serde::de::DeserializeOwned>(landed: &[u8]) -> T {
        let value: T = postcard::from_bytes(landed).expect("the real type reads the landed bytes");
        assert_eq!(postcard::to_allocvec(&value).expect("plain data"), landed, "written back byte for byte");
        value
    }
    // `tasks.revise` as pack-linear sends it (a line, an empty objective): the form without `expected`.
    let revise = [&ID[..], &[1, 6], b"a line", &[1, 0, 0, 0, 0, 0, 0, 0]].concat();
    assert_eq!(again::<ReviseArgs>(&revise), ReviseArgs { line: Some("a line".into()), objective: Some(String::new()), ..ReviseArgs::of(id) });
    let bound = ReviseArgs { expected: Some(4), ..ReviseArgs::of(id) };
    assert_eq!(postcard::from_bytes::<ReviseArgs>(&postcard::to_allocvec(&bound).expect("plain data")).expect("reads"), bound);
    // `tasks.ask` as pack-self-heal spells it: no `about`, then with one.
    let ask = [&[0, 5][..], b"seen?", &[1, 4], b"seen", &[7], b"nothing", &[0, 1], &ID, &[1, 0, 0, 1, 0]].concat();
    let read: AskArgs = again(&ask);
    assert_eq!((read.task, read.spec.who.clone(), read.spec.need, read.spec.default.clone(), read.spec.about), (None, vec![id], 1, DefaultBranch::Hold, None));
    let about = [&ask[..], &[1], &ID].concat();
    assert_eq!(again::<AskArgs>(&about).spec.about, Some(id));
    // The keyed form reads both and writes them back with no key; with a key it writes `about`'s tag, then the key,
    // and the real `AskArgs` reads its head.
    assert_eq!(again::<KeyedAskArgs>(&ask), KeyedAskArgs { ask: read.clone(), caller_key: None });
    assert_eq!(again::<KeyedAskArgs>(&about).ask.spec.about, Some(id));
    let keyed = [&ask[..], &[0, 1, 1], b"k"].concat();
    assert_eq!(again::<KeyedAskArgs>(&keyed), KeyedAskArgs { ask: read.clone(), caller_key: Some(b"k".to_vec()) });
    assert_eq!(postcard::from_bytes::<AskArgs>(&keyed).expect("the head reads"), read);
    // `tasks.create` of one line, as landed (ending at `written_from`), and its first form (ending at `origin`).
    let create = [&[1][..], b"x", &[0; 16]].concat();
    assert_eq!(again::<CreateArgs>(&create), CreateArgs::line("x"));
    assert_eq!(postcard::from_bytes::<CreateArgs>(&create[..create.len() - 1]).expect("the first form reads"), CreateArgs::line("x"));
    // `tasks.list` and `tasks.tree`, as landed and in their first forms.
    assert_eq!((again::<ListArgs>(&[0; 6]), again::<TreeArgs>(&[0; 3])), (ListArgs::default(), TreeArgs::default()));
    assert_eq!(postcard::from_bytes::<ListArgs>(&[0; 5]).expect("reads"), ListArgs::default());
    // `ready_only` (what is next) is written after `after`, and only when set.
    assert_eq!(again::<ListArgs>(&[0, 0, 0, 0, 0, 0, 1]), ListArgs { ready_only: true, ..ListArgs::default() });
    assert_eq!(postcard::from_bytes::<TreeArgs>(&[0; 2]).expect("reads"), TreeArgs::default());
    // The answers: `Asked` as landed, `Revised` before `edits`, `Created` before `already_stood`; the request of the
    // port before `edits`.
    let asked = [&ID[..], &[0]].concat();
    assert_eq!(again::<Asked>(&asked), Asked { ask: id, state: TaskState::Open });
    assert_eq!(postcard::from_bytes::<KeyedAsked>(&asked).expect("reads"), KeyedAsked { asked: Asked { ask: id, state: TaskState::Open }, already_stood: false });
    assert_eq!(postcard::from_bytes::<Revised>(&[&ID[..], &[3]].concat()).expect("reads"), Revised { task: id, revision: 3, edits: 0 });
    assert_eq!(postcard::from_bytes::<Created>(&asked).expect("reads"), Created { task: id, state: TaskState::Open, already_stood: false });
    let told = postcard::from_bytes::<TrackerChanged>(&[&ID[..], &[1, 0, 0]].concat()).expect("reads");
    assert_eq!(told, TrackerChanged { task: id, how: TrackerHow::Gone, seen: None, place: None, edits: 0 });
}

/// A revise that wires a task (what it waits on, whether it is open to take) with no `expected` writes the fields
/// before it in their places, so it reads back as it was written; a revise that sets none of the tail is the first
/// form byte for byte.
#[test]
fn a_revise_that_wires_with_no_expected_reads_back_as_it_was_written() {
    use crate::forms::ReviseArgs;
    let task = id(7);
    let wired = ReviseArgs { priority: Some(3), waits_on: Some(vec![id(8)]), open_to_take: Some(true), ..ReviseArgs::of(task) };
    let held = ReviseArgs { open_to_take: Some(false), ..ReviseArgs::of(task) };
    for form in [wired, held] {
        assert_eq!(postcard::from_bytes::<ReviseArgs>(&postcard::to_allocvec(&form).expect("plain data")).expect("reads"), form);
    }
    let plain = postcard::to_allocvec(&ReviseArgs { priority: Some(3), ..ReviseArgs::of(task) }).expect("plain data");
    assert_eq!(plain.len(), postcard::to_allocvec(&task).expect("plain data").len() + 7 + 2, "no tail is written");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.9.0 edbbce1e20f6f2b41a3a4ce133e40fef04f69247d054272d63da447dd3fe4a2c",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
