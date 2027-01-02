use crate::card::{VoteMove, age_due, one_line, state, tally, vote_move};
use crate::claim_line::{
    ClaimMove, Line, LineRow, PostOnALine, ReleaseMove, SkipFor, claim_move, guard_post, read_line, release_move,
};
use crate::forms::{Ballot, CardEnd, CardState, OnceScope};
use crate::wake_plan::{HeardTurn, RoomValues, wakes_of_a_stretch};
use crate::wake_rule::{UnnamedWake, WakeCause};
use crate::{HOOK_GUARD_SPEECH, declaration, keys, kinds, leans_on, verbs};
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{Access, Callers, run_before};
use core_pack_api::{CompiledBody, base::register::Name};
use proofs_host::models::{encode, id};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn the_declaration_is_true_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), crate::body().pin());
    let [claim, offer, answer, vote] = d.kinds.as_slice() else { panic!("expected four kinds") };
    assert_eq!(
        [claim, offer, answer, vote].map(|k| &k.name),
        [&kinds::CLAIM, &kinds::OFFER, &kinds::OFFER_ANSWER, &kinds::VOTE]
    );
    assert!(d.kinds.iter().all(|k| k.readers == ReaderRule::ReadersOfSources && k.reader_rule_fits()));
    for kind in [offer, answer, vote] {
        assert_eq!(kind.goes_with, [Name::new("people.person")]);
    }
    assert_eq!(d.keys.len(), 7);
    for key in &d.keys {
        assert_eq!(key.set_by, SetBy::default());
        assert!(
            !["room.unnamed_wake", "room.host", "room.nudge_after", leans_on::TALK_THREAD_FRESH_FOR.as_str()]
                .contains(&key.name.as_str())
        );
    }
    for (name, expected) in [
        (keys::OFFER_IDLE_AFTER, Value::Int(86_400)),
        (keys::WHO_TURNS_MAX, Value::Absent),
        (keys::CLAIM_BEFORE_SPEAKING, Value::Bool(false)),
        (keys::WATCH_UNNAMED, Value::Bool(false)),
    ] {
        assert_eq!(d.keys.iter().find(|k| k.name == name).unwrap().default, expected);
    }
    let declares = |name: &Name| d.verbs.iter().any(|v| &v.name == name);
    for verb in &d.verbs {
        if let Access::Write { undo, .. } = &verb.access
            && let Some(undo) = undo.verb()
        {
            assert!(declares(undo));
        }
        assert!(declares(&verb.power));
        assert!(
            verb.ports.is_empty() && verb.on_outcome.is_none() && !verb.reads_recipients && verb.losses.is_empty()
        );
    }
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    let heard = d.verbs.iter().find(|v| v.name == verbs::HEARD).unwrap();
    assert_eq!(heard.callers, Callers::CoreOnly);
    use pack_tasks::kinds::{FACT, REPORT, RESULT};
    assert_eq!(d.hears, [core_pack_api::rows::conversation::TABLE_TURN, FACT, RESULT, REPORT]);
    let hook = d.hooks.iter().find(|h| h.name == HOOK_GUARD_SPEECH).unwrap();
    assert_eq!(hook.outcomes, [core_pack_api::OutcomeKind::Continue, core_pack_api::OutcomeKind::Skip]);
    let powers = &d.grant_asked.powers;
    assert!(powers.contains(&core_pack_api::READ_ROSTER));
    for power in powers {
        assert!(
            *power == core_pack_api::READ_ROSTER
                || !["scope.", "grant.", "people."].iter().any(|p| power.as_str().starts_with(p))
        );
    }
    assert!(!powers.contains(&leans_on::TALK_TURN_POST));
    assert!(powers.contains(&run_before(&leans_on::TALK_TURN_POST)));
}

type Row = LineRow<u8>;

fn settled(rows: &[Row]) -> Line<u8> {
    read_line(rows, &BTreeSet::new()).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Command {
    Claim(u8),
    Release(u8),
}
use Command::{Claim, Release};

fn moves() -> impl Strategy<Value = Vec<Command>> {
    prop::collection::vec(prop_oneof![(0u8..4).prop_map(Claim), (0u8..4).prop_map(Release)], 0..40)
}

fn play(mut rows: Vec<Row>, moves: &[Command]) -> Vec<Row> {
    let mut generation = rows.iter().filter(|r| !r.frees).count() as u64;
    let mut holder = rows.last().filter(|r| !r.frees).map(|r| r.agent);
    for &command in moves {
        match command {
            Release(agent) if holder == Some(agent) => {
                assert_eq!(release_move(&rows, &agent, generation), ReleaseMove::Free);
                rows.push(Row { agent, generation, frees: true });
                assert_eq!(release_move(&rows, &agent, generation), ReleaseMove::FreeAlready);
                holder = None;
            }
            Release(agent) => {
                let repeated = rows.last().is_some_and(|r| r.agent == agent);
                let expected = if repeated { ReleaseMove::FreeAlready } else { ReleaseMove::NotTaken };
                assert_eq!(release_move(&rows, &agent, generation), expected);
            }
            Claim(agent) => {
                let answer = claim_move(&settled(&rows), &agent, false);
                match holder {
                    Some(who) if who == agent => assert_eq!(answer, ClaimMove::HoldsAlready { generation }),
                    Some(who) => assert_eq!(answer, ClaimMove::HeldBy { holder: who, generation }),
                    None => {
                        generation += 1;
                        assert_eq!(answer, ClaimMove::Take { generation });
                        rows.push(Row { agent, generation, frees: false });
                        holder = Some(agent);
                    }
                }
            }
        }
        let next = generation + 1;
        let expected = holder.map_or(Line::Free { next }, |holder| Line::Held { holder, generation, next });
        assert_eq!(settled(&rows), expected);
        assert_eq!(live(&rows).count(), usize::from(holder.is_some()));
    }
    rows
}

fn permuted_rows() -> impl Strategy<Value = (Vec<Row>, Vec<Row>)> {
    prop::collection::vec((0u8..4, 1u64..4, any::<bool>()), 0..12)
        .prop_map(|values| {
            values
                .into_iter()
                .map(|(agent, generation, frees)| Row { agent, generation, frees })
                .collect::<Vec<_>>()
        })
        .prop_flat_map(|rows| (Just(rows.clone()), Just(rows).prop_shuffle()))
}

fn live(rows: &[Row]) -> impl Iterator<Item = &Row> {
    rows.iter().filter(|r| {
        !r.frees && !rows.iter().any(|f| f.frees && f.agent == r.agent && f.generation == r.generation)
    })
}

proptest! {
    #[test]
    fn a_claim_and_a_release_each_add_one_row_none_is_changed_and_two_machines_rows_meet_to_one_line(
        shared in moves(),
        here in moves(),
        there in moves(),
    ) {
        let start = play(Vec::new(), &shared);
        let ours = play(start.clone(), &here);
        let theirs = play(start.clone(), &there);
        let meeting = |a: &[Row], b: &[Row]| settled(&[a, &b[start.len()..]].concat());
        let met = meeting(&ours, &theirs);
        prop_assert_eq!(&met, &meeting(&theirs, &ours));
        for (one, other) in [(&ours, &theirs), (&theirs, &ours)] {
            if let Line::Held { holder, generation, .. } = settled(one)
                && !other.iter().any(|r| r.frees && r.agent == holder && r.generation == generation)
            {
                prop_assert!(
                    matches!(met, Line::Held {generation: held, ..} if held >= generation),
                    "lost live claim: {met:?}"
                );
            }
        }
    }

    #[test]
    fn an_agent_claims_only_a_turn_that_names_it_or_whose_task_it_holds_and_a_person_also_one_that_names_nobody(
        addressed in prop::collection::vec(0u8..5, 0..4),
        claimant in 0u8..5,
        is_a_person in any::<bool>(),
        task in any::<bool>(),
    ) {
        use crate::claim_line::addressed_admits;

        let named = addressed.contains(&claimant);
        let expected = named || if is_a_person { addressed.is_empty() } else { task };
        let mut asked = false;
        prop_assert_eq!(
            addressed_admits(&addressed, &claimant, is_a_person, || {
                asked = true;
                task
            }),
            expected
        );
        prop_assert_eq!(asked, !named && !is_a_person);
    }

    #[test]
    fn the_line_reads_the_same_in_whatever_order_its_rows_arrive((rows, shuffled) in permuted_rows()) {
        let line = settled(&rows);
        prop_assert_eq!(&line, &settled(&shuffled));
        let best = live(&rows).map(|r| (std::cmp::Reverse(r.generation), r.agent)).min();
        let actual = match line {
            Line::Held { holder, generation, .. } => Some((std::cmp::Reverse(generation), holder)),
            Line::Free { .. } => None,
        };
        prop_assert_eq!(actual, best);
    }

    #[test]
    fn the_hook_lets_only_the_holder_of_the_line_post_and_only_in_the_scope_of_its_claim(
        holder in prop::option::of(0u8..3),
        agent in 0u8..3,
        author_scope in any::<bool>(),
        claimed in prop::option::of(any::<bool>()),
        guard in any::<bool>(),
    ) {
        let scope_of = |author: bool| if author { OnceScope::Author } else { OnceScope::All };
        let line = holder.map_or(Line::Free { next: 1 }, |holder| Line::Held { holder, generation: 1, next: 2 });
        let post = PostOnALine {
            agent: &agent,
            scope: scope_of(author_scope),
            claimed_scope: claimed.map(scope_of),
            claim_before_speaking: guard,
        };
        let skipped = guard_post(&line, &post);
        if claimed.is_some_and(|claimed| claimed != author_scope) {
            prop_assert_eq!(skipped, Some(SkipFor::SlotScope));
        } else if guard && holder != Some(agent) {
            prop_assert_eq!(skipped, Some(SkipFor::LineHeld(holder)));
        } else {
            prop_assert_eq!(skipped, None);
        }
    }

    #[test]
    fn a_yes_on_a_card_stands_whatever_else_was_written_and_in_any_order(
        mut answers in prop::collection::vec(any::<bool>(), 0..8),
        ended in prop::option::of(any::<bool>()),
    ) {
        let ended = ended.map(|aged| if aged { CardEnd::AgedOut } else { CardEnd::Withdrawn });
        let read = state(ended, answers.iter().copied());
        answers.reverse();
        prop_assert_eq!(read, state(ended, answers.iter().copied()));
        let (yes, no) = (answers.contains(&true), answers.contains(&false));
        let expected = match (yes, no) {
            (true, true) => CardState::JoinedWithANo,
            (true, false) => CardState::Joined,
            (false, true) => CardState::NotNow,
            (false, false) => match ended {
                None => CardState::Open,
                Some(CardEnd::AgedOut) => CardState::AgedOut,
                Some(CardEnd::Withdrawn) => CardState::Withdrawn,
            },
        };
        prop_assert_eq!(read, expected);
    }

    #[test]
    fn only_an_open_room_wide_card_ages_and_each_engagement_moves_its_deadline(
        room_wide in any::<bool>(),
        open in any::<bool>(),
        deadline in prop::option::of(0u64..1_000_000),
        engaged_at in 0u64..1_000_000,
        later in 1u64..1_000,
        idle in 0u64..100_000,
    ) {
        let state = if open { CardState::Open } else { CardState::Joined };
        let due = age_due(room_wide, state, deadline, engaged_at, idle);
        prop_assert_eq!(due.is_some(), room_wide && open);
        if let Some(due) = due {
            prop_assert_eq!(due, deadline.unwrap_or(engaged_at + idle * 1000));
            let moved = age_due(room_wide, state, deadline, engaged_at + later, idle).expect("still open");
            prop_assert_eq!(
                moved,
                deadline.unwrap_or(due + later),
                "a fixed deadline stays; an idle deadline moves with the engagement"
            );
        }
    }
}

#[test]
fn release_takeover_and_competing_answers() {
    let held = play(vec![], &[Claim(1), Claim(1), Claim(2), Release(2)]);
    assert_eq!(claim_move(&settled(&held), &2, true), ClaimMove::Take { generation: 2 });
    let mut raced = play(held, &[Release(1), Claim(2)]);
    raced.push(Row { agent: 1, generation: 2, frees: false });
    let winner = |holder| Line::Held { holder, generation: 2, next: 3 };
    assert_eq!(settled(&raced), winner(1), "lower agent wins a tie");
    assert_eq!(read_line(&raced, &BTreeSet::from([2])).unwrap(), winner(2), "an answer seals its claim");
}

#[test]
fn a_card_offers_one_line_and_a_changed_ballot_is_stamped_past_the_one_it_replaces() {
    assert_eq!(one_line("  offers the tide tables \n"), Some("offers the tide tables"));
    assert_eq!((one_line("   "), one_line("two\nlines"), one_line("a carriage\rreturn")), (None, None, None));
    assert_eq!(tally([Ballot::For, Ballot::Against, Ballot::For]), (2, 1));
    assert_eq!(vote_move(Some(100), 99, None, Ballot::For), VoteMove::Cast { revision: 1 });
    assert_eq!(vote_move(Some(100), 99, Some((Ballot::For, 1)), Ballot::Against), VoteMove::Cast { revision: 2 });
    assert_eq!(vote_move(Some(100), 99, Some((Ballot::For, 7)), Ballot::For), VoteMove::Unchanged);
    assert_eq!(
        vote_move(Some(100), 100, Some((Ballot::For, 7)), Ballot::Against),
        VoteMove::AgesOut,
        "a ballot never reopens a card whose time is up"
    );
    assert_eq!(vote_move(None, 100, None, Ballot::Against), VoteMove::Cast { revision: 1 });
}

const HUMAN: u8 = 100;
const HOST: u8 = 1;
const COMPANION: u8 = 2;

fn room(named: &[u8], unnamed_wake: UnnamedWake, host_chimes: bool) -> RoomValues<u8> {
    RoomValues {
        wakeable: BTreeSet::from([HOST, COMPANION, 3, 4]),
        watchers: BTreeSet::new(),
        speaker_is_human: true,
        named_agents: named.to_vec(),
        named_facets: BTreeMap::new(),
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
    wakes_of_a_stretch(stretch)
        .expect("under the ceiling")
        .into_iter()
        .map(|wake| (wake.turn, wake.agent, wake.cause))
        .collect()
}

#[test]
fn a_burst_of_three_human_turns_that_name_nobody_wakes_the_host_once_and_nobody_under_asked_only_or_nobody() {
    let burst =
        |unnamed_wake, host_chimes| [1, 2, 3].map(|turn| human_turn(turn, room(&[], unnamed_wake, host_chimes)));
    assert_eq!(
        woken(&burst(UnnamedWake::HostThenCompanion, true)),
        vec![(3, HOST, WakeCause::RoomHost)],
        "once, for the newest turn of the burst"
    );
    assert_eq!(
        woken(&burst(UnnamedWake::HostThenCompanion, false)),
        vec![],
        "a host that may not chime is still the host: nobody is woken"
    );
    assert_eq!(woken(&burst(UnnamedWake::Nobody, true)), vec![]);
    assert_eq!(
        woken(&burst(UnnamedWake::AlwaysSomeone, false)),
        vec![(3, COMPANION, WakeCause::WritersCompanion)],
        "under always_someone the writer's companion answers"
    );

    let mut two_threads = burst(UnnamedWake::HostThenCompanion, true).to_vec();
    two_threads.push(HeardTurn { stands_in: 9, ..human_turn(4, room(&[], UnnamedWake::HostThenCompanion, true)) });
    two_threads.push(human_turn(5, room(&[3], UnnamedWake::HostThenCompanion, true)));
    assert_eq!(
        woken(&two_threads),
        vec![(3, HOST, WakeCause::RoomHost), (4, HOST, WakeCause::RoomHost), (5, 3, WakeCause::Named)]
    );
}

#[test]
fn a_turn_wakes_an_agent_once_as_each_facet_it_names_however_often_it_is_heard() {
    let facets = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<BTreeSet<_>>()
    };
    let both = RoomValues {
        named_facets: BTreeMap::from([(3, facets(&["lab", "daily"])), (9, facets(&["lab"]))]),
        ..room(&[3, 4], UnnamedWake::Nobody, false)
    };
    let one = RoomValues {
        named_facets: BTreeMap::from([(3, facets(&["lab"]))]),
        ..both.clone()
    };
    let stretch = [
        human_turn(1, both.clone()),
        human_turn(1, both),
        human_turn(2, one),
    ];
    let wakes = wakes_of_a_stretch(&stretch).expect("under the ceiling");
    let woken: Vec<_> = wakes
        .iter()
        .map(|wake| (wake.turn, wake.agent, wake.facet_id.as_deref()))
        .collect();
    assert_eq!(
        woken,
        [
            (1, 3, Some("daily")),
            (1, 3, Some("lab")),
            (1, 4, None),
            (2, 3, Some("lab")),
            (2, 4, None)
        ],
        "a facet of somebody who is not woken wakes nobody"
    );
}

proptest! {

    #[test]
    fn a_stretch_wakes_no_speaker_nobody_twice_for_one_turn_and_one_agent_once_for_a_burst(
        turns in prop::collection::vec((0u32..6, 0u8..2, prop::collection::vec(1u8..6, 0..3), any::<bool>(), 0u8..3, any::<bool>()), 0..12),
    ) {
        let stretch: Vec<HeardTurn<u32, u8, u8>> = turns
            .into_iter()
            .map(|(turn, stands_in, named, by_human, unnamed, host_chimes)| {
                let unnamed_wake =
                    [UnnamedWake::Nobody, UnnamedWake::HostThenCompanion, UnnamedWake::AlwaysSomeone]
                        [unnamed as usize];
                HeardTurn {
                    turn,
                    stands_in,
                    speaker: if by_human { HUMAN } else { 3 },
                    room: RoomValues { speaker_is_human: by_human, ..room(&named, unnamed_wake, host_chimes) },
                }
            })
            .collect();
        let wakes = wakes_of_a_stretch(&stretch).expect("under the ceiling");
        let mut seen = BTreeSet::new();
        let mut unnamed = BTreeSet::new();
        for wake in &wakes {
            let heard = stretch
                .iter()
                .find(|heard| heard.turn == wake.turn)
                .expect("a wake's cause is a turn of the stretch");
            prop_assert!(wake.agent != heard.speaker && heard.room.wakeable.contains(&wake.agent));
            prop_assert!(
                seen.insert((wake.turn, wake.agent, wake.facet_id.clone())),
                "one wake for one agent, facet and turn"
            );
            if matches!(wake.cause, WakeCause::RoomHost | WakeCause::WritersCompanion) {
                prop_assert!(heard.room.speaker_is_human && heard.room.named_agents.is_empty());
                prop_assert!(unnamed.insert((heard.stands_in, wake.agent)), "a burst wakes its agent once");
            }
        }
    }

}

#[test]
fn with_the_guard_on_an_agents_post_with_no_once_for_or_that_cannot_be_read_is_skipped() {
    use crate::claim_line::{PostRead, guard_agent_post};
    let unplaced: [(PostRead<'_, u8>, SkipFor<u8>); 3] = [
        (PostRead::NoOnceFor, SkipFor::NoOnceFor),
        (PostRead::Unreadable, SkipFor::Unreadable),
        (PostRead::LineOverCeiling, SkipFor::LineOverCeiling),
    ];
    for (read, skip) in unplaced {
        assert_eq!(guard_agent_post(&read, true), Some(skip), "with the guard on it is skipped");
        assert_eq!(guard_agent_post(&read, false), None, "the key lets it through");
    }
    let (holder, other) = (1u8, 2u8);
    let line = Line::Held { holder, generation: 1, next: 2 };
    let post = |agent: &'static u8| PostOnALine {
        agent,
        scope: crate::forms::OnceScope::All,
        claimed_scope: None,
        claim_before_speaking: true,
    };
    assert_eq!(guard_agent_post(&PostRead::OnALine(line.clone(), post(&1)), true), None, "the holder posts");
    assert_eq!(
        guard_agent_post(&PostRead::OnALine(line, post(&2)), true),
        Some(SkipFor::LineHeld(Some(holder))),
        "another agent is skipped: {other}"
    );
}

#[test]
fn an_agent_with_no_name_and_no_task_claims_no_turn_and_a_person_claims_one_that_names_nobody() {
    use crate::claim_line::addressed_admits;

    for (named, person, task, admit) in [
        (&[][..], false, false, false),
        (&[], false, true, true),
        (&[], true, false, true),
        (&[3, 7], false, false, true),
        (&[3, 4], false, false, false),
        (&[3, 4], true, false, false),
        (&[3, 4], true, true, false),
        (&[3, 4], false, true, true),
    ] {
        assert_eq!(
            addressed_admits(named, &7u8, person, || task),
            admit,
            "{named:?}, person={person}, task={task}"
        );
    }
}

#[test]
fn the_task_ground_follows_next_through_every_page_of_tasks_list_so_a_holder_behind_other_tasks_is_found() {
    use crate::claim_line::{TaskPage, holds_a_task_on_some_page};
    use crate::forms::task_page;
    use core_pack_api::base::fingerprint::Id;
    use pack_tasks::forms::TasksSeen;

    let [cursor, later] = [id("first"), id("later")];
    let (cursor, later) = (cursor.min(later), cursor.max(later));
    let page = |next: Option<Id>| encode(&TasksSeen { tasks: vec![], more: next.is_some(), unreadable: 3, next });
    let first = page(Some(cursor));
    let with_task = [encode(&1u32), vec![0; 64]].concat();
    assert_eq!(task_page(&first), Some(TaskPage::GoOnAfter(cursor)));
    assert_eq!(task_page(&page(None)), Some(TaskPage::End));
    assert_eq!(task_page(&with_task), Some(TaskPage::Holds));
    assert_eq!(task_page(&[]), None);
    for (last, holds) in [(with_task, true), (page(None), false), (vec![], false)] {
        let mut asked = Vec::new();
        let found = holds_a_task_on_some_page(crate::forms::TASK_PAGES_CEILING, |after: Option<&Id>| {
            asked.push(after.copied());
            task_page(if after.is_none() { &first } else { &last })
        });
        assert_eq!(asked, [None, Some(cursor)]);
        assert_eq!(found, Some(holds));
    }
    assert_eq!(holds_a_task_on_some_page(9, |_: Option<&Id>| None), Some(false));
    for next in [later, cursor] {
        let mut cursors = [later, next].into_iter();
        let result = holds_a_task_on_some_page(9, |_| Some(TaskPage::GoOnAfter(cursors.next().unwrap())));
        assert_eq!((result, cursors.len()), (Some(false), 0));
    }
    for (at, expected) in [(0, None), (5, Some(true)), (6, None)] {
        let mut steps = 1..;
        let result = holds_a_task_on_some_page(5, |_| {
            let n = steps.next().unwrap();
            Some(if n == at { TaskPage::Holds } else { TaskPage::GoOnAfter(n) })
        });
        assert_eq!(result, expected);
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.7.0 c24f3e889baa3cd4bdea6d2a72391e3073dd7c768bcfe31f247fbc3d8b7916b2");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod acts_for_the_proved_actor {
    use super::*;
    use crate::forms::{CardRef, ClaimArgs, OfferPostArgs, ReleaseArgs};
    use crate::{body, words};
    use core_pack_api::ActInput;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::RowKey;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person};

    #[test]
    fn an_input_naming_another_agent_is_refused_on_claim_release_post_and_withdraw() {
        let place = Place::whole_world(id("world"));
        let cx = call_of_a_person(place, 1, Default::default());
        let (me, other, room) = (cx.actor.id, id("other"), id("room"));
        let body = body();
        let core = BodyAlone::new(&body, cx, Rows::default(), []);
        let turn = RowKey::by_id(Name::new("talk.turn"), id("turn"));
        let claim = ClaimArgs { room, thread: None, turn: turn.clone(), agent: other };
        let release = ReleaseArgs { room, thread: None, turn: turn.clone(), agent: other, generation: 1 };
        let post = OfferPostArgs {
            room,
            thread: None,
            source: turn,
            agent: other,
            offers: "an offer".into(),
            artifact: None,
            share: 0,
            deadline: None,
        };
        let card = CardRef { room, thread: None, agent: other };
        let refused = |verb, args| {
            let frame = ActInput { place: Some(place), args, ..ActInput::default() };
            let refusal = body.call(&verb, &core.cx, &core.rows, &frame.encode(), &core).unwrap_err();
            assert!(core.verbs.borrow().is_empty(), "actor mismatch reached another verb");
            refusal.word
        };
        for (verb, args) in [
            (verbs::CLAIM, encode(&claim)),
            (verbs::RELEASE, encode(&release)),
            (verbs::OFFER_POST, encode(&post)),
            (verbs::OFFER_WITHDRAW, encode(&card)),
        ] {
            assert_eq!(refused(verb.clone(), args), words::NOT_THE_ACTOR, "{verb}");
        }
        assert_eq!(refused(verbs::CLAIM, encode(&ClaimArgs { agent: me, ..claim })), words::NOT_IN_THREAD);
    }
}
