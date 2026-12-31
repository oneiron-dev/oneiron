//! The declaration and the pure rules of this build on their own: each rule as a property or a case. (The ported
//! modules carry their own cases beside them.)

use crate::card::{VoteMove, age_due, one_line, state, tally, vote_move};
use crate::claim_line::{ClaimMove, Line, LineRow, PostOnALine, ReleaseMove, SkipFor, claim_move, guard_post, read_line, release_move};
use crate::forms::{Ballot, CardEnd, CardState, OnceScope};
use crate::wake_plan::{HeardTurn, RoomValues, wakes_of_a_stretch};
use crate::wake_rule::{UnnamedWake, WakeCause};
use crate::{HOOK_GUARD_SPEECH, declaration, keys, kinds, leans_on, verbs};
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{Access, Callers, run_before};
use proptest::prelude::*;
use std::collections::BTreeSet;

#[test]
fn the_declaration_is_true_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(d.kinds.iter().map(|kind| kind.name.clone()).collect::<Vec<_>>(), vec![kinds::CLAIM, kinds::OFFER, kinds::OFFER_ANSWER, kinds::VOTE]);
    assert!(d.kinds.iter().all(|kind| kind.readers == ReaderRule::ReadersOfSources && kind.reader_rule_fits()), "every row is read by the readers of the row it is written from");
    let card_rows = [kinds::OFFER, kinds::OFFER_ANSWER, kinds::VOTE];
    assert!(d.kinds.iter().filter(|kind| card_rows.contains(&kind.name)).all(|kind| kind.goes_with == vec![crate::declaration::PERSON]), "a card and its rows go with the erase of their agent");
    assert_eq!(d.keys.len(), 7, "the seven keys a verb or the hook reads");
    assert!(d.keys.iter().all(|key| key.set_by == SetBy::default()), "the seven keys are normal");
    // Nothing is declared that no code reads: the three keys of the roster's run are not here yet.
    assert!(d.keys.iter().all(|key| !["room.unnamed_wake", "room.host", "room.nudge_after"].contains(&key.name.as_str())));
    let default = |name| d.keys.iter().find(|key| key.name == name).expect("declared").default.clone();
    assert_eq!(
        (
            default(keys::OFFER_IDLE_AFTER),
            default(keys::WHO_TURNS_MAX),
            default(keys::CLAIM_BEFORE_SPEAKING)
        ),
        (Value::Int(86_400), Value::Absent, Value::Bool(false))
    );
    assert_eq!(default(keys::WATCH_UNNAMED), Value::Bool(false));
    // No key of `talk` is declared twice: its freshness key is read by its published name.
    assert!(d.keys.iter().all(|key| key.name != leans_on::TALK_THREAD_FRESH_FOR));
    // Every undo names a declared verb, and a power is a declared verb's name.
    for verb in &d.verbs {
        if let Access::Write { undo, .. } = &verb.access
            && let Some(undone_by) = undo.verb()
        {
            assert!(d.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
        assert!(d.verbs.iter().any(|other| other.name == verb.power), "the power of {} is a verb's name", verb.name);
    }
    // No verb leaves the Store: none calls a port, none has an entry for an outcome, none reads recipients, and
    // the pack declares no request and offers no port.
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty() && verb.on_outcome.is_none() && !verb.reads_recipients && verb.losses.is_empty()));
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty());
    // The entry that hears is the core's alone; the hook only continues or skips.
    let heard = d.verbs.iter().find(|verb| verb.name == verbs::HEARD).expect("declared");
    assert_eq!(heard.callers, Callers::CoreOnly);
    assert_eq!(
        d.hears,
        vec![
            core_pack_api::rows::conversation::TABLE_TURN,
            pack_tasks::kinds::FACT,
            pack_tasks::kinds::RESULT,
            pack_tasks::kinds::REPORT,
        ]
    );
    let hook = d.hooks.iter().find(|hook| hook.name == HOOK_GUARD_SPEECH).expect("declared");
    assert_eq!(hook.outcomes, vec![core_pack_api::OutcomeKind::Continue, core_pack_api::OutcomeKind::Skip]);
    // What it asks for itself: `scope.read_roster` alone of Scope's powers (no roster write), and no power of Grant's, People's, or `talk`'s writes.
    assert!(
        d.grant_asked.powers.contains(&core_pack_api::READ_ROSTER),
        "the hearing entry declares scope.read_roster"
    );
    let asked: Vec<&str> = d.grant_asked.powers.iter().map(|p| p.as_str()).collect();
    let read_roster = core_pack_api::READ_ROSTER;
    assert!(
        asked.iter().all(|p| (*p == read_roster.as_str() || !p.starts_with("scope."))
            && !p.starts_with("grant.")
            && !p.starts_with("people.")),
        "{asked:?}"
    );
    assert!(!d.grant_asked.powers.contains(&leans_on::TALK_TURN_POST) && d.grant_asked.powers.contains(&run_before(&leans_on::TALK_TURN_POST)), "it runs before talk's post and may not post");
}

// ---- the claim line ----

#[derive(Clone, Debug)]
enum Move {
    Claim(u8),
    Release(u8),
}

fn moves() -> impl Strategy<Value = Vec<Move>> {
    prop::collection::vec(prop_oneof![(0u8..4).prop_map(Move::Claim), (0u8..4).prop_map(Move::Release)], 0..40)
}

/// The rows a sequence of moves leaves when each is made by the rule, with what each claim was answered: as the
/// body keeps them, every row ever written, none changed.
fn play(moves: &[Move]) -> (Vec<LineRow<u8>>, Vec<ClaimMove<u8>>) {
    play_from(Vec::new(), moves)
}

/// The same, on a machine that already holds `rows`.
fn play_from(mut rows: Vec<LineRow<u8>>, moves: &[Move]) -> (Vec<LineRow<u8>>, Vec<ClaimMove<u8>>) {
    let write = |rows: &mut Vec<LineRow<u8>>, row: LineRow<u8>| {
        assert!(!rows.contains(&row), "a row is written once: {row:?}");
        rows.push(row);
    };
    let mut answers = Vec::new();
    for made in moves {
        match made {
            Move::Claim(agent) => {
                let answer = claim_move(
                    &read_line(&rows, &BTreeSet::new()).expect("under the ceiling"),
                    agent,
                    false,
                );
                if let ClaimMove::Take { generation } = answer {
                    write(&mut rows, LineRow { agent: *agent, generation, frees: false });
                }
                answers.push(answer);
            }
            Move::Release(agent) => {
                if let Line::Held { holder, generation, .. } =
                    read_line(&rows, &BTreeSet::new()).expect("under the ceiling")
                    && holder == *agent
                {
                    assert_eq!(release_move(&rows, agent, generation), ReleaseMove::Free);
                    write(&mut rows, LineRow { agent: *agent, generation, frees: true });
                    assert_eq!(release_move(&rows, agent, generation), ReleaseMove::FreeAlready, "a second release writes nothing");
                }
            }
        }
    }
    (rows, answers)
}

proptest! {
    /// Two named agents answer one after the other: whatever claims and releases are made, at most one live claim
    /// stands; a claim on a held line is told the holder; the holder's own second claim writes nothing; and each
    /// new claim takes a generation above every one before it.
    #[test]
    fn whatever_moves_are_made_one_agent_holds_the_line_at_a_time(moves in moves()) {
        let (rows, answers) = play(&moves);
        let live: Vec<&LineRow<u8>> = rows.iter().filter(|row| !row.frees && !rows.iter().any(|other| other.frees && other.agent == row.agent && other.generation == row.generation)).collect();
        prop_assert!(live.len() <= 1, "one line: {live:?}");
        let taken: Vec<u64> = rows.iter().filter(|row| !row.frees).map(|row| row.generation).collect();
        prop_assert!(taken.windows(2).all(|pair| pair[0] < pair[1]), "generations rise: {taken:?}");
        match (
            read_line(&rows, &BTreeSet::new()).expect("under the ceiling"),
            live.first(),
        ) {
            (Line::Held { holder, generation, .. }, Some(row)) => prop_assert_eq!((holder, generation), (row.agent, row.generation)),
            (Line::Free { .. }, None) => {}
            (line, live) => prop_assert!(false, "{line:?} against {live:?}"),
        }
        for answer in answers {
            if let ClaimMove::HeldBy { holder, .. } = answer {
                prop_assert!(rows.iter().any(|row| !row.frees && row.agent == holder), "a holder that is told took the line");
            }
        }
    }

    /// A claim and a release are each ONE NEW ROW and no row is ever changed: every move leaves the rows before it
    /// as they were and adds at most one, so a line grows by one row for each claim taken and each release. And on
    /// two machines nothing is written at the meeting: after a shared start each machine plays its own moves, both
    /// keep every row, and the set they meet to reads as ONE line whichever machine's rows come first. A release
    /// frees the claim of its own generation alone: a claim that holds one machine's line, and that no row of the
    /// other machine frees, is live at the meeting, so the line there is held at that generation or a higher one.
    #[test]
    fn a_claim_and_a_release_each_add_one_row_none_is_changed_and_two_machines_rows_meet_to_one_line(shared in moves(), here in moves(), there in moves()) {
        let (start, _) = play(&shared);
        let ((ours, _), (theirs, _)) = (play_from(start.clone(), &here), play_from(start.clone(), &there));
        let meeting = |first: &[LineRow<u8>], second: &[LineRow<u8>]| -> Vec<LineRow<u8>> { first.iter().chain(&second[start.len()..]).cloned().collect() };
        let met = read_line(&meeting(&ours, &theirs), &BTreeSet::new())
            .expect("under the ceiling");
        prop_assert_eq!(
            &met,
            &read_line(&meeting(&theirs, &ours), &BTreeSet::new()).expect("under the ceiling"),
            "the same line on both machines"
        );
        for (one, other) in [(&ours, &theirs), (&theirs, &ours)] {
            if let Line::Held { holder, generation, .. } =
                read_line(one, &BTreeSet::new()).expect("under the ceiling")
                && !other.iter().any(|row| row.frees && row.agent == holder && row.generation == generation)
            {
                prop_assert!(matches!(met, Line::Held { generation: held, .. } if held >= generation), "a claim no row frees stays live at the meeting: {met:?}");
            }
        }
    }

    /// The old claim door (ARCH-0006a) over turns that name the claimant, others and nobody. In the old door's own
    /// words, with "it leads the room" not yet read: a claim is refused when (the claimant is an agent, or the turn
    /// names somebody) and the turn does not name the claimant and it holds no open task of the thread, where only
    /// an AGENT holds one: a person is given no task ground and is never asked for one. So an agent claims no turn
    /// that names nobody either, and a person still may. The task is asked only when it decides.
    #[test]
    fn an_agent_claims_only_a_turn_that_names_it_or_whose_task_it_holds_and_a_person_also_one_that_names_nobody(addressed in prop::collection::vec(0u8..5, 0..4), claimant in 0u8..5, is_a_person in any::<bool>(), task in any::<bool>()) {
        use crate::claim_line::addressed_admits;
        let named = addressed.contains(&claimant);
        let held_task = task && !is_a_person;
        let refused = (!is_a_person || !addressed.is_empty()) && !named && !held_task;
        prop_assert_eq!(addressed_admits(&addressed, &claimant, is_a_person, || task), !refused);
        if named || is_a_person {
            let not_asked = || -> bool { panic!("the task is not asked when the names decide, and never for a person") };
            prop_assert_eq!(addressed_admits(&addressed, &claimant, is_a_person, not_asked), named || addressed.is_empty());
        }
    }

    /// Rows meet as a set: two machines that hold the same rows in another order settle the same line, and of two
    /// live claims the higher generation holds, of two equal the lower agent (the lower row key).
    #[test]
    fn the_line_reads_the_same_in_whatever_order_its_rows_arrive(rows in prop::collection::vec((0u8..4, 1u64..4, any::<bool>()), 0..12), seed in any::<u64>()) {
        let rows: Vec<LineRow<u8>> = rows.into_iter().map(|(agent, generation, frees)| LineRow { agent, generation, frees }).collect();
        let mut shuffled = rows.clone();
        let len = shuffled.len().max(1);
        for at in 0..shuffled.len() {
            shuffled.swap(at, (seed as usize).wrapping_mul(at + 7) % len);
        }
        let line = read_line(&rows, &BTreeSet::new()).expect("under the ceiling");
        prop_assert_eq!(
            &line,
            &read_line(&shuffled, &BTreeSet::new()).expect("under the ceiling")
        );
        let live: Vec<&LineRow<u8>> = rows.iter().filter(|row| !row.frees && !rows.iter().any(|other| other.frees && other.agent == row.agent && other.generation == row.generation)).collect();
        if let Some(best) = live.iter().map(|row| (std::cmp::Reverse(row.generation), row.agent)).min() {
            match line {
                Line::Held { holder, generation, .. } => prop_assert_eq!((std::cmp::Reverse(generation), holder), best),
                Line::Free { .. } => prop_assert!(false, "a live claim holds the line"),
            }
        } else {
            let free = matches!(line, Line::Free { .. });
            prop_assert!(free, "no live claim: the line is free");
        }
    }

    /// The hook only refuses more: with the guard on, a post that answers a turn goes on only from the holder of
    /// that turn's line; with it off the line is not asked; and a scope other than the claim's never goes on.
    #[test]
    fn the_hook_lets_only_the_holder_of_the_line_post_and_only_in_the_scope_of_its_claim(holder in prop::option::of(0u8..3), agent in 0u8..3, author_scope in any::<bool>(), claimed in prop::option::of(any::<bool>()), guard in any::<bool>()) {
        let scope_of = |author: bool| if author { OnceScope::Author } else { OnceScope::All };
        let line = holder.map_or(Line::Free { next: 1 }, |holder| Line::Held { holder, generation: 1, next: 2 });
        let post = PostOnALine { agent: &agent, scope: scope_of(author_scope), claimed_scope: claimed.map(scope_of), claim_before_speaking: guard };
        let skipped = guard_post(&line, &post);
        if claimed.is_some_and(|claimed| claimed != author_scope) {
            prop_assert_eq!(skipped, Some(SkipFor::SlotScope));
        } else if guard && holder != Some(agent) {
            prop_assert_eq!(skipped, Some(SkipFor::LineHeld(holder)));
        } else {
            prop_assert_eq!(skipped, None);
        }
    }

    /// A card's answers meet as a set: a yes stands whatever else was written and in whatever order, a yes that
    /// met a no reads "joined, with a no to look at", and only a card with no answer reads the end the pack wrote.
    #[test]
    fn a_yes_on_a_card_stands_whatever_else_was_written_and_in_any_order(mut answers in prop::collection::vec(any::<bool>(), 0..8), ended in prop::option::of(any::<bool>())) {
        let ended = ended.map(|aged| if aged { CardEnd::AgedOut } else { CardEnd::Withdrawn });
        let read = state(ended, answers.iter().copied());
        answers.reverse();
        prop_assert_eq!(read, state(ended, answers.iter().copied()));
        let (yes, no) = (answers.contains(&true), answers.contains(&false));
        let expected = match (yes, no) {
            (true, true) => CardState::JoinedWithANo,
            (true, false) => CardState::Joined,
            (false, true) => CardState::NotNow,
            (false, false) => match ended { None => CardState::Open, Some(CardEnd::AgedOut) => CardState::AgedOut, Some(CardEnd::Withdrawn) => CardState::Withdrawn },
        };
        prop_assert_eq!(read, expected);
    }

    /// Only an open room-wide card has an age: at the poster's own deadline, else the idle time after the last
    /// engagement, so a reply or a vote moves it.
    #[test]
    fn only_an_open_room_wide_card_ages_and_each_engagement_moves_its_deadline(room_wide in any::<bool>(), open in any::<bool>(), deadline in prop::option::of(0u64..1_000_000), engaged_at in 0u64..1_000_000, later in 1u64..1_000, idle in 0u64..100_000) {
        let state = if open { CardState::Open } else { CardState::Joined };
        let due = age_due(room_wide, state, deadline, engaged_at, idle);
        prop_assert_eq!(due.is_some(), room_wide && open);
        if let Some(due) = due {
            prop_assert_eq!(due, deadline.unwrap_or(engaged_at + idle * 1000));
            let moved = age_due(room_wide, state, deadline, engaged_at + later, idle).expect("still open");
            prop_assert_eq!(moved, deadline.unwrap_or(due + later), "a fixed deadline stays; an idle deadline moves with the engagement");
        }
    }
}

#[test]
fn a_release_frees_the_line_and_a_takeover_stands_over_the_claim_it_replaced() {
    let mut rows = vec![LineRow { agent: 'a', generation: 1, frees: false }];
    let line = read_line(&rows, &BTreeSet::new()).expect("under the ceiling");
    assert_eq!(claim_move(&line, &'b', false), ClaimMove::HeldBy { holder: 'a', generation: 1 }, "the second finds the line held");
    assert_eq!(claim_move(&line, &'a', false), ClaimMove::HoldsAlready { generation: 1 });
    assert_eq!(claim_move(&line, &'b', true), ClaimMove::Take { generation: 2 }, "a holder that no longer stands there is taken over at the next generation");
    assert_eq!(release_move(&rows, &'b', 1), ReleaseMove::NotTaken, "nobody frees another agent's claim");
    rows.push(LineRow { agent: 'a', generation: 1, frees: true });
    assert_eq!(read_line(&rows, &BTreeSet::new()).expect("under the ceiling"), Line::Free { next: 2 }, "silence is a valid end: the line is free");
    rows.push(LineRow { agent: 'b', generation: 2, frees: false });
    rows.push(LineRow { agent: 'a', generation: 2, frees: false });
    assert_eq!(read_line(&rows, &BTreeSet::new()).expect("under the ceiling"), Line::Held { holder: 'a', generation: 2, next: 3 }, "of two equal generations the lower agent");
    assert_eq!(read_line(&rows, &BTreeSet::from(['b'])).expect("under the ceiling"), Line::Held { holder: 'b', generation: 2, next: 3 }, "an answer seals its claim");
}

/// The card's rules kept from the old code: what it offers is one line; the votes are shown as counts, never
/// who (FIX 2091); a changed ballot is stamped past the one it replaces (FIX 3323), the same ballot again changes
/// nothing, and a card whose age was due takes no ballot.
#[test]
fn a_card_offers_one_line_and_a_changed_ballot_is_stamped_past_the_one_it_replaces() {
    assert_eq!(one_line("  offers the tide tables \n"), Some("offers the tide tables"));
    assert_eq!((one_line("   "), one_line("two\nlines"), one_line("a carriage\rreturn")), (None, None, None));
    assert_eq!(tally([Ballot::For, Ballot::Against, Ballot::For]), (2, 1));
    assert_eq!(vote_move(Some(100), 99, None, Ballot::For), VoteMove::Cast { revision: 1 });
    assert_eq!(vote_move(Some(100), 99, Some((Ballot::For, 1)), Ballot::Against), VoteMove::Cast { revision: 2 });
    assert_eq!(vote_move(Some(100), 99, Some((Ballot::For, 7)), Ballot::For), VoteMove::Unchanged);
    assert_eq!(vote_move(Some(100), 100, Some((Ballot::For, 7)), Ballot::Against), VoteMove::AgesOut, "a ballot never reopens a card whose time is up");
    assert_eq!(vote_move(None, 100, None, Ballot::Against), VoteMove::Cast { revision: 1 });
}

// ---- the wakes of a stretch ----

const HUMAN: u8 = 100;
const HOST: u8 = 1;
const COMPANION: u8 = 2;

fn room(named: &[u8], unnamed_wake: UnnamedWake, host_chimes: bool) -> RoomValues<u8> {
    RoomValues {
        wakeable: BTreeSet::from([HOST, COMPANION, 3, 4]),
        watchers: BTreeSet::new(),
        speaker_is_human: true,
        named_agents: named.to_vec(),
        explicitly_addressed: !named.is_empty(),
        thread_participants: BTreeSet::new(),
        answers_turn_of: None,
        task_holders: BTreeSet::new(),
        unnamed_wake,
        host: Some((HOST, host_chimes)),
        writers_companion: Some((COMPANION, true)),
    }
}

fn human_turn(turn: u32, room: RoomValues<u8>) -> HeardTurn<u32, u8, u8> {
    HeardTurn { turn, stands_in: 0, speaker: HUMAN, room }
}

fn woken(stretch: &[HeardTurn<u32, u8, u8>]) -> Vec<(u32, u8, WakeCause)> {
    wakes_of_a_stretch(stretch).expect("under the ceiling").into_iter().map(|wake| (wake.turn, wake.agent, wake.cause)).collect()
}

#[test]
fn a_burst_of_three_human_turns_that_name_nobody_wakes_the_host_once_and_nobody_under_asked_only_or_nobody() {
    let burst = |unnamed_wake, host_chimes| [1, 2, 3].map(|turn| human_turn(turn, room(&[], unnamed_wake, host_chimes)));
    assert_eq!(woken(&burst(UnnamedWake::HostThenCompanion, true)), vec![(3, HOST, WakeCause::RoomHost)], "once, for the newest turn of the burst");
    assert_eq!(woken(&burst(UnnamedWake::HostThenCompanion, false)), vec![], "a host that may not chime is still the host: nobody is woken");
    assert_eq!(woken(&burst(UnnamedWake::Nobody, true)), vec![]);
    assert_eq!(woken(&burst(UnnamedWake::AlwaysSomeone, false)), vec![(3, COMPANION, WakeCause::WritersCompanion)], "under always_someone the writer's companion answers");
    // A burst in another thread of the room is its own burst, and a turn that names an agent is never dropped.
    let mut two_threads = burst(UnnamedWake::HostThenCompanion, true).to_vec();
    two_threads.push(HeardTurn { stands_in: 9, ..human_turn(4, room(&[], UnnamedWake::HostThenCompanion, true)) });
    two_threads.push(human_turn(5, room(&[3], UnnamedWake::HostThenCompanion, true)));
    assert_eq!(woken(&two_threads), vec![(3, HOST, WakeCause::RoomHost), (4, HOST, WakeCause::RoomHost), (5, 3, WakeCause::Named)]);
}

proptest! {
    /// Whatever a stretch holds: no wake names the speaker of its turn or an agent that is not wakeable there, an
    /// agent is woken once for one turn, and a human's turns that name nobody wake at most one agent once for each
    /// room and thread (ROOM-I6).
    #[test]
    fn a_stretch_wakes_no_speaker_nobody_twice_for_one_turn_and_one_agent_once_for_a_burst(turns in prop::collection::vec((0u32..6, 0u8..2, prop::collection::vec(1u8..6, 0..3), any::<bool>(), 0u8..3, any::<bool>()), 0..12)) {
        let stretch: Vec<HeardTurn<u32, u8, u8>> = turns.into_iter().map(|(turn, stands_in, named, by_human, unnamed, host_chimes)| {
            let unnamed_wake = [UnnamedWake::Nobody, UnnamedWake::HostThenCompanion, UnnamedWake::AlwaysSomeone][unnamed as usize];
            HeardTurn { turn, stands_in, speaker: if by_human { HUMAN } else { 3 }, room: RoomValues { speaker_is_human: by_human, ..room(&named, unnamed_wake, host_chimes) } }
        }).collect();
        let wakes = wakes_of_a_stretch(&stretch).expect("under the ceiling");
        let mut seen = BTreeSet::new();
        let mut unnamed = BTreeSet::new();
        for wake in &wakes {
            let heard = stretch.iter().find(|heard| heard.turn == wake.turn).expect("a wake's cause is a turn of the stretch");
            prop_assert!(wake.agent != heard.speaker && heard.room.wakeable.contains(&wake.agent));
            prop_assert!(seen.insert((wake.turn, wake.agent)), "one wake for one agent and turn");
            if matches!(wake.cause, WakeCause::RoomHost | WakeCause::WritersCompanion) {
                prop_assert!(heard.room.speaker_is_human && heard.room.named_agents.is_empty());
                prop_assert!(unnamed.insert((heard.stands_in, wake.agent)), "a burst wakes its agent once");
            }
        }
    }
}

/// The hook fails closed (the old guard refused every post of an agent that named no claimed turn): with
/// `room.claim_before_speaking` on, an agent's post that carries no `once_for`, that does not decode, or whose
/// line is over its ceiling is skipped; with the key off the same three go on. A post placed on a line is judged
/// by the line's rule whatever the three say.
#[test]
fn with_the_guard_on_an_agents_post_with_no_once_for_or_that_cannot_be_read_is_skipped() {
    use crate::claim_line::{PostRead, guard_agent_post};
    let unplaced: [(PostRead<'_, u8>, SkipFor<u8>); 3] = [(PostRead::NoOnceFor, SkipFor::NoOnceFor), (PostRead::Unreadable, SkipFor::Unreadable), (PostRead::LineOverCeiling, SkipFor::LineOverCeiling)];
    for (read, skip) in unplaced {
        assert_eq!(guard_agent_post(&read, true), Some(skip), "with the guard on it is skipped");
        assert_eq!(guard_agent_post(&read, false), None, "the key lets it through");
    }
    let (holder, other) = (1u8, 2u8);
    let line = Line::Held { holder, generation: 1, next: 2 };
    let post = |agent: &'static u8| PostOnALine { agent, scope: crate::forms::OnceScope::All, claimed_scope: None, claim_before_speaking: true };
    assert_eq!(guard_agent_post(&PostRead::OnALine(line.clone(), post(&1)), true), None, "the holder posts");
    assert_eq!(guard_agent_post(&PostRead::OnALine(line, post(&2)), true), Some(SkipFor::LineHeld(Some(holder))), "another agent is skipped: {other}");
}

/// The old claim door's "not addressed", case by case: an agent with no name in the turn and no task claims no
/// turn, the one that names nobody included; a person may claim a turn that names nobody, and on a turn that names
/// others only when it is named: a task is an agent's ground alone.
#[test]
fn an_agent_with_no_name_and_no_task_claims_no_turn_and_a_person_claims_one_that_names_nobody() {
    use crate::claim_line::addressed_admits;
    let (agent, person) = (false, true);
    assert!(!addressed_admits::<u8>(&[], &7, agent, || false), "an agent, a turn that names nobody, no task: not addressed");
    assert!(addressed_admits::<u8>(&[], &7, agent, || true), "an agent, a turn that names nobody, an open task of the thread");
    assert!(addressed_admits::<u8>(&[], &7, person, || false), "a person, a turn that names nobody");
    assert!(addressed_admits(&[3, 7], &7, agent, || false), "a named agent");
    assert!(!addressed_admits(&[3, 4], &7, agent, || false), "an agent, not named, no task: not addressed");
    assert!(!addressed_admits(&[3, 4], &7, person, || false), "a person, not named, no task, on a turn that names others: not addressed");
    assert!(!addressed_admits(&[3, 4], &7, person, || true), "a person who holds the thread's task, on a turn that names others: not addressed, as the old door answered (it gave a person no task ground)");
    assert!(addressed_admits(&[3, 4], &7, agent, || true), "not named, an open task of the thread");
}

/// The task ground reads EVERY page of `tasks.list`, with a stand-in answer in two pages spelt as `tasks`' own
/// `TasksSeen`: the first page walked its stretch of the place's tasks and holds none of the agent's (`more`, and
/// `next` names where it goes on); the second, asked with that `next` as `after`, holds the task. The holder is
/// found. When the last page holds none either, nobody is admitted; a read that is refused admits nobody; and a
/// cursor that does not move on ends the walk.
#[test]
fn the_task_ground_follows_next_through_every_page_of_tasks_list_so_a_holder_behind_other_tasks_is_found() {
    use crate::claim_line::{TaskPage, holds_a_task_on_some_page};
    use crate::forms::task_page;
    use core_pack_api::base::fingerprint::Id;
    use pack_tasks::forms::TasksSeen;
    let (cursor, later) = (Id::of(crate::forms::PURPOSE_CARD, &[b"the last task the first page walked"]), Id::of(crate::forms::PURPOSE_CARD, &[b"the last task the second page walked"]));
    let (cursor, later) = (cursor.min(later), cursor.max(later));
    let page = |next: Option<Id>| postcard::to_allocvec(&TasksSeen { tasks: Vec::new(), more: next.is_some(), unreadable: 3, next }).expect("plain data");
    // A page that holds a task: a list of one, whose first bytes are all the ground reads.
    let with_a_task = [postcard::to_allocvec(&1u32).expect("plain data"), vec![0; 64]].concat();
    assert_eq!(task_page(&page(Some(cursor))), Some(TaskPage::GoOnAfter(cursor)));
    assert_eq!(task_page(&page(None)), Some(TaskPage::End));
    assert_eq!(task_page(&with_a_task), Some(TaskPage::Holds));
    assert_eq!(task_page(&[]), None, "bytes that are no answer of `tasks`");

    let asked = std::cell::RefCell::new(Vec::new());
    let two_pages = |last: Vec<u8>| {
        asked.borrow_mut().clear();
        holds_a_task_on_some_page(crate::forms::TASK_PAGES_CEILING, |after: Option<&Id>| {
            asked.borrow_mut().push(after.copied());
            task_page(&if after.is_none() { page(Some(cursor)) } else { last.clone() })
        })
    };
    assert_eq!(two_pages(with_a_task.clone()), Some(true), "the task on the second page admits its holder");
    assert_eq!(*asked.borrow(), vec![None, Some(cursor)], "the second page is asked after the first page's `next`");
    assert_eq!(two_pages(page(None)), Some(false), "no task on any page: no ground");
    assert_eq!(asked.borrow().len(), 2, "every page was asked before the answer was no");
    assert_eq!(holds_a_task_on_some_page(9, |_: Option<&Id>| None::<TaskPage<Id>>), Some(false), "a refused read admits nobody");
    let mut pages = 0;
    let stuck = holds_a_task_on_some_page(9, |_: Option<&Id>| {
        pages += 1;
        Some(TaskPage::GoOnAfter(if pages == 1 { later } else { cursor }))
    });
    assert_eq!((stuck, pages), (Some(false), 2), "a cursor that does not move on ends the walk");
    // The walk's ceiling, in code and set high: pages that never end are "over the ceiling", which a claim answers
    // with the word of the bound, never "no task"; a task on the last page the ceiling takes is still found.
    let walk = |pages_most: usize, task_on: u32| {
        let mut at = 0u32;
        holds_a_task_on_some_page(pages_most, |_: Option<&u32>| {
            at += 1;
            Some(if at == task_on { TaskPage::Holds } else { TaskPage::GoOnAfter(at) })
        })
    };
    assert_eq!((walk(5, 0), walk(5, 5), walk(5, 6)), (None, Some(true), None));
}

/// The key of a row of the claim line is the published one: the turn's stored id (33 bytes), `/claim/`, the
/// agent's stored id, the generation in 8 big-endian bytes, then `/h` (holds) or `/f` (frees). A claim and its
/// release are two keys, each generation its own, and the keys of one agent sort by generation.
#[test]
fn the_key_of_a_claim_row_is_the_published_form_with_the_generation_in_it() {
    use crate::body::claim::claim_key;
    use core_pack_api::base::fingerprint::Id;
    let (turn, agent) = (Id::of(crate::forms::PURPOSE_CARD, &[b"a turn"]), Id::of(crate::forms::PURPOSE_CARD, &[b"an agent"]));
    let key = |generation: u64, frees: bool| claim_key(&turn, &agent, generation, frees);
    let published = [turn.to_stored().as_slice(), b"/claim/", agent.to_stored().as_slice(), &[0, 0, 0, 0, 0, 0, 1, 2], b"/h"].concat();
    assert_eq!(key(258, false), core_pack_api::rows::store::RowKey::new(kinds::CLAIM, published.clone()));
    assert_eq!(key(258, true).key, [&published[..published.len() - 2], b"/f"].concat());
    assert_eq!(turn.to_stored().len(), 33);
    assert!(key(255, true) < key(256, false) && key(256, false) < key(65_536, false), "one agent's keys sort by generation");
}

/// `room.who` gives every card the table holds, however many: no count cuts the cards part or refuses it.
#[test]
fn who_gives_every_card_of_a_table_that_holds_more_than_one_read_used_to_take() {
    use crate::forms::{CardRef, OfferStored, PURPOSE_CARD, Who, WhoArgs};
    use core_pack_api::ActContext;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};

    struct Cards(Vec<(Vec<u8>, Row)>);
    impl View for Cards {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, table: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            if *table == kinds::OFFER {
                self.0.clone()
            } else {
                Vec::new()
            }
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    let id = |of: &[u8]| Id::of(PURPOSE_CARD, &[of]);
    let (room, place) = (id(b"a room"), Place::whole_world(id(b"a home")));
    let stamp = Stamp {
        who: room,
        when: Moment(1),
        basis: room,
        machine: room,
    };
    let card = |n: u32| {
        let agent = id(&n.to_be_bytes());
        let stored = OfferStored {
            room,
            thread: None,
            agent,
            offers: "one line".into(),
            artifact: None,
            epoch: 1,
            source: RowKey::by_id(core_pack_api::rows::conversation::TABLE_TURN, room),
            posted_at: Moment(1),
            engaged_at: Moment(1),
            deadline: None,
            ended: None,
        };
        let key = crate::card_key(&CardRef {
            room,
            thread: None,
            agent,
        });
        let draft = Draft::in_form(key, kinds::OFFER, place, &stored).expect("plain data");
        let (key, row) = draft.stamped(&stamp);
        (key.key, row)
    };
    let view = Cards((0..4_097).map(card).collect());
    let reader = Holder::person(room);
    let cx = ActContext {
        actor: reader,
        for_whom: reader,
        place,
        settings: Default::default(),
        at: Moment(2),
        act: room,
        scope: ScopeValue::nothing(room, Moment(2)),
    };
    let args = WhoArgs {
        room,
        thread: None,
        turns: Vec::new(),
    };
    let answer = crate::body::who::who(&crate::body(), &cx, &view, args).expect("answered");
    let who: Who = postcard::from_bytes(&answer.output).expect("the answer's form");
    assert_eq!((who.cards.len(), who.cards_refused), (4_097, None));
}

/// A turn's line grows by one row for each claim and release, and its ceiling refuses with its key: the refusal of
/// a claim or a release on a line over the ceiling carries the word of the bound and names the Setting that lets
/// an agent's post through without a claim. (On plain values: a door would take 4,097 writes, each held for a yes.)
#[test]
fn a_claim_on_a_line_over_its_ceiling_is_refused_with_the_word_of_the_bound_and_the_key_that_lets_a_post_through() {
    use crate::forms::ROWS_READ_CEILING;
    let refused = crate::body::claim::naming_the_key(crate::body::within_ceiling(ROWS_READ_CEILING + 1, "the line of that turn holds more rows than one read takes (4096)").unwrap_err());
    assert_eq!(refused.word, crate::words::OVER_BOUND);
    assert!(refused.why.contains("(4096)") && refused.why.contains(keys::CLAIM_BEFORE_SPEAKING.as_str()), "{}", refused.why);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.7.0 c24f3e889baa3cd4bdea6d2a72391e3073dd7c768bcfe31f247fbc3d8b7916b2");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod acts_for_the_proved_actor {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, Holder};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
    use crate::forms::{CardRef, ClaimArgs, OfferPostArgs, ReleaseArgs};
    use crate::{body, verbs, words};

    const TEST: Purpose = Purpose::new("room.test.actor");

    fn test_id(text: &str) -> Id {
        Id::of(TEST, &[text.as_bytes()])
    }

    fn frame(place: Place, args: Vec<u8>) -> Vec<u8> {
        ActInput { place: Some(place), args, ..ActInput::default() }.encode()
    }

    fn enc<T: serde::Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }

    struct EmptyView;

    impl View for EmptyView {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// A core whose call came from the Gate's door or from another body, with the Owner access named.
    struct TestCore {
        nested: bool,
        access: GrantBasis,
    }

    impl CoreCalls for TestCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("this check reaches no Memory move")
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn grant_basis(&self) -> GrantBasis {
            self.access.clone()
        }
    }

    fn context(actor: Id, place: Place) -> ActContext {
        let holder = Holder::person(actor);
        ActContext { actor: holder, for_whom: holder, place, settings: Default::default(), at: Moment(1), act: test_id("act"), scope: ScopeValue::nothing(actor, Moment(1)) }
    }

    // Naming another agent must not claim, free, post or withdraw in their name.
    #[test]
    fn an_input_naming_another_agent_is_refused_on_claim_release_post_and_withdraw() {
        let place = Place::whole_world(test_id("world"));
        let (me, other) = (test_id("me"), test_id("other"));
        let cx = context(me, place);
        let core = TestCore { nested: false, access: GrantBasis::None };
        let turn = RowKey::by_id(Name::new("talk.turn"), test_id("turn"));
        let mine = ClaimArgs { room: test_id("room"), thread: None, turn: turn.clone(), agent: other };
        let calls: Vec<(Name, Vec<u8>)> = vec![
            (verbs::CLAIM, enc(&mine)),
            (verbs::RELEASE, enc(&ReleaseArgs { room: test_id("room"), thread: None, turn: turn.clone(), agent: other, generation: 1 })),
            (verbs::OFFER_POST, enc(&OfferPostArgs { room: test_id("room"), thread: None, source: turn.clone(), agent: other, offers: "an offer".into(), artifact: None, share: 0, deadline: None })),
            (verbs::OFFER_WITHDRAW, enc(&CardRef { room: test_id("room"), thread: None, agent: other })),
        ];
        for (verb, args) in &calls {
            let refused = body().call(verb, &cx, &EmptyView, &frame(place, args.clone()), &core).unwrap_err();
            assert_eq!(refused.word, words::NOT_THE_ACTOR, "{verb}: {}", refused.why);
        }
        let own = ClaimArgs { agent: me, ..mine };
        let past = body().call(&verbs::CLAIM, &cx, &EmptyView, &frame(place, enc(&own)), &core).unwrap_err();
        assert_eq!(past.word, words::NOT_IN_THREAD, "naming oneself goes past this check to the turn: {}", past.why);
    }
}
