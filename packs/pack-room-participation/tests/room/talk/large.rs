//! Door tests on histories too large to create a row at a time with signed writes.
use super::*;
use core_pack_api::ScopeRosterMember;
use pack_room_participation::forms::{
    CardRef, CardState, ClaimStored, OfferStored, ROWS_READ_CEILING, ReleaseArgs,
};
use pack_room_participation::speech_grounds::PARTICIPANT_FOLD_CEILING;
use pack_room_participation::{card_key, kinds, leans_on};

fn project_place() -> Place {
    Place { project: Axis::One(id("project")), ..home() }
}

pub(super) fn project_who(roster: ScopeRoster, lead: Id, rows: Rows, reader: Id, turns: Vec<RowKey>) -> Who {
    let room = roster.of;
    let project = (id("project"), None::<String>, None::<(String, Option<String>)>, Some(lead), room, 0u8);
    let seats = (Some(lead), Vec::<Id>::new(), vec![lead], Vec::<Id>::new());
    let tasks = forms_tasks::ByOriginSeen { tasks: vec![], unreadable: 0 };
    let stub = room_with_reads(BTreeMap::from([
        (READ_ROSTER, encode(&Some(roster))),
        (Name::new("project.read"), encode(&Some(project))),
        (Name::new("project.read_seats"), encode(&Some(seats))),
        (leans_on::TASKS_BY_ORIGIN, encode(&tasks)),
    ]));
    let mut cx = call_of_a_person(project_place(), 10, Default::default());
    cx.actor = Holder::person(reader);
    cx.for_whom = cx.actor;
    let core = BodyAlone::new(&stub, cx, rows, []);
    let args = WhoArgs { room, thread: None, turns };
    decode(&core.call(&verbs::WHO, encode(&args)).unwrap().output)
}

fn roster(room: Id, person: Id, agents: &[Id]) -> ScopeRoster {
    let members = std::iter::once(person)
        .chain(agents.iter().copied())
        .map(|who| ScopeRosterMember {
            who,
            agent: who != person,
            label: None,
            in_now: true,
            role: None,
            stretches: vec![Window::ALWAYS],
        })
        .collect();
    ScopeRoster { of: room, private_thread: false, members, aliases: vec![] }
}

fn post(room: Id, author: Id, at: u64, addressed_to: Vec<Id>) -> TurnBody {
    let turn = Turn { author, at: Moment(at), addressed_to, ..planned(room, None) };
    turn_body(&turn, String::new(), level::PUBLIC).unwrap()
}

fn offer(room: Id, source: RowKey, agent: Id) -> (RowKey, Row) {
    let card = CardRef { room, thread: None, agent };
    let stored = OfferStored {
        room,
        thread: None,
        agent,
        source,
        offers: "offers the tide tables".into(),
        artifact: None,
        epoch: 1,
        posted_at: Moment(1),
        engaged_at: Moment(1),
        deadline: None,
        ended: None,
    };
    Draft::in_form(card_key(&card), kinds::OFFER, project_place(), &stored).unwrap().stamped(&stamp("offer"))
}

#[test]
fn room_who_succeeds_past_participant_fold_ceiling_preserving_taking_part_host_awaiting_and_cards() {
    let [room, person, filler, named, lead, poster, first, last] =
        ["room", "person", "filler", "named", "lead", "poster", "first", "last"].map(id);
    let place = project_place();
    let people = roster(room, person, &[filler, named, lead, poster]);
    let (_, turn) = standing(id("filler turn"), &post(room, filler, 2, vec![]), place);
    let mut rows = Rows::default();
    let fillers =
        (0..PARTICIPANT_FOLD_CEILING + 8).map(|n| (turn_row_key(room, id(&format!("turn {n}"))), turn.clone()));
    rows.0.extend(fillers);
    rows.0.extend([
        standing(first, &post(room, person, 1, vec![]), place),
        standing(last, &post(room, filler, 3, vec![named]), place),
        offer(room, turn_row_key(room, first), poster),
    ]);
    let shown = project_who(people, lead, rows, named, vec![turn_row_key(room, last)]);
    let mut expected = vec![person, named];
    expected.sort();
    assert_eq!(shown.taking_part, Some(expected));
    assert_eq!(shown.host, Some(lead));
    assert_eq!(shown.awaiting, [AwaitedSeen { turn: last, holder: None }]);
    let [card] = shown.cards.as_slice() else { panic!("expected one offer") };
    assert_eq!(
        (card.agent, card.state, card.offers.as_str()),
        (poster, CardState::Open, "offers the tide tables")
    );
}

#[test]
fn room_who_splits_single_turn_names_past_participant_fold_ceiling() {
    let [room, person, first, last, lead] = ["room", "person", "first", "last", "lead"].map(id);
    let people = roster(room, person, &[first, last, lead]);
    let mut names = vec![id("outside"); PARTICIPANT_FOLD_CEILING + 5];
    names[0] = first;
    *names.last_mut().unwrap() = last;
    let turn = standing(id("wide"), &post(room, person, 1, names), project_place());
    let shown = project_who(people, lead, Rows([turn].into()), person, vec![]);
    let mut expected = vec![person, first, last];
    expected.sort();
    assert_eq!(shown.taking_part, Some(expected));
    assert_eq!(shown.host, Some(lead));
}

#[test]
fn who_gives_every_card_of_a_table_that_holds_more_than_one_read_used_to_take() {
    let room = id("cards");
    let source = turn_row_key(room, id("turn"));
    let cards = (0..4097).map(|n| offer(room, source.clone(), id(&format!("agent {n}"))));
    let cx = call_of_a_person(project_place(), 2, Default::default());
    let body = body();
    let core = BodyAlone::new(&body, cx, Rows(cards.collect()), []);
    let args = WhoArgs { room, thread: None, turns: vec![] };
    let who: Who = decode(&core.call(&verbs::WHO, encode(&args)).unwrap().output);
    assert_eq!((who.cards.len(), who.cards_refused), (4097, None));
}

#[test]
fn a_claim_on_a_line_over_its_ceiling_is_refused_with_the_word_of_the_bound_and_the_key_that_lets_a_post_through()
{
    let cx = call_of_a_person(home(), 10, Default::default());
    let (agent, room, turn) = (cx.actor.id, id("room"), id("turn"));
    let (key, row) = standing(turn, &post(room, id("author"), 1, vec![agent]), home());
    let mut rows = Rows(BTreeMap::from([(key.clone(), row)]));
    rows.0.extend((1..=4097u64).map(|generation| claim_row(turn, agent, generation, false)));
    let body = body();
    let core = BodyAlone::new(&body, cx, rows, []);
    let claim = ClaimArgs { room, thread: None, turn: key.clone(), agent };
    let release = ReleaseArgs { room, thread: None, turn: key, agent, generation: 1 };
    assert_eq!(ROWS_READ_CEILING, 4096);
    for (verb, frame) in [(verbs::CLAIM, at(home(), &claim)), (verbs::RELEASE, at(home(), &release))] {
        let refusal = body.call(&verb, &core.cx, &core.rows, &frame.encode(), &core).unwrap_err();
        assert_eq!(refusal.word, words::OVER_BOUND);
        assert!(
            refusal.why.contains("(4096)") && refusal.why.contains(keys::CLAIM_BEFORE_SPEAKING.as_str()),
            "{}",
            refusal.why
        );
    }
}

fn claim_row(turn: Id, agent: Id, generation: u64, frees: bool) -> (RowKey, Row) {
    let stored = ClaimStored { turn, agent, generation, frees, at: Moment(2), scope: OnceScope::Author };
    let bytes = [
        turn.to_stored().as_slice(),
        b"/claim/",
        agent.to_stored().as_slice(),
        &generation.to_be_bytes(),
        if frees { b"/f" } else { b"/h" },
    ]
    .concat();
    Draft::in_form(RowKey::new(kinds::CLAIM, bytes), kinds::CLAIM, home(), &stored)
        .unwrap()
        .stamped(&stamp("claim"))
}

#[test]
fn claim_and_release_keys_sort_by_generation_in_the_store() {
    use pack_room_participation::forms::{Claimed, Released};
    let steps = Steps::default();
    let room_pack = Steered::new(body(), steps.clone());
    let mut v = installed(Build::default().with_pack(declaration(), room_pack));
    let key = v.keep_record("bridge watch", home());
    let (turn, agent) = (crate::id_of(&key), v.owner_person().0);
    let claim = ClaimArgs { room: crate::room(), thread: None, turn: key.clone(), agent };
    let mut expected = Vec::new();
    for generation in [255, 256, 258, 65_536] {
        // Skip the preceding writes but let the Gate and Memory create and read both rows.
        let mut rows = Rows(v.rows_and_reopen().into_iter().collect());
        rows.0.extend([claim_row(turn, agent, generation - 1, true)]);
        steps.next(verbs::CLAIM, move |call| call.answer_over(&rows));
        let taken: Claimed = v.owner_at(verbs::CLAIM, &claim, home());
        assert_eq!(taken.generation, generation);
        let release = ReleaseArgs { room: claim.room, thread: None, turn: key.clone(), agent, generation };
        let freed: Released = v.owner_at(verbs::RELEASE, &release, home());
        assert_eq!(freed.generation, generation);
        expected.extend([true, false].map(|frees| claim_row(turn, agent, generation, frees).0));
    }
    let stored: Vec<_> =
        v.stored_rows().into_iter().map(|(key, _)| key).filter(|k| k.table == kinds::CLAIM).collect();
    assert_eq!(stored, expected);
}
