use crate::{RowKey, agent, home, id_of, own_acts, room, rows_of_the_pack, task_from, turn, vault, who, write_as};
use core_pack_api::rows::scope::Moment;
use pack_room_participation::forms::{
    Ballot, CardMoved, CardRef, CardState, ClaimArgs, OfferAnswerArgs, OfferPostArgs, OfferReopenArgs,
    OfferVoteArgs,
};
use pack_room_participation::verbs;
use proofs_host::{LetIn, Vault, refused};

const IDLE_MS: u64 = 86_400_000;

fn draft(person: &LetIn, source: &RowKey) -> OfferPostArgs {
    OfferPostArgs {
        room: room(),
        thread: None,
        source: source.clone(),
        agent: person.person.0,
        offers: "offers the tide tables".into(),
        artifact: None,
        share: 0,
        deadline: None,
    }
}

pub(super) fn post(v: &mut Vault, person: &LetIn, source: &RowKey) {
    write_as(v, person, verbs::OFFER_POST, &draft(person, source)).unwrap();
}

#[test]
fn a_card_takes_one_line_a_future_deadline_on_a_room_wide_card_only_and_one_answer_of_each_person() {
    let mut v = vault();
    let resident = agent(&mut v, "agent");
    let source = turn(&mut v, "trunk");
    let other = turn(&mut v, "another thread");
    let mut offer = draft(&resident, &source);
    offer.offers = "  offers the chart  ".into();
    let invalid = |offers: &str, thread, deadline| OfferPostArgs {
        offers: offers.into(),
        thread,
        deadline,
        ..offer.clone()
    };
    let send = |v: &mut Vault, args: &OfferPostArgs| write_as(v, &resident, verbs::OFFER_POST, args);
    let share = send(&mut v, &OfferPostArgs { share: 1, ..offer.clone() }).unwrap_err();
    assert_eq!(share.word.as_str(), "room.over_bound");
    assert!(share.why.contains("subject controls"), "{share:?}");
    for (args, word) in [
        (invalid("chart", Some(id_of(&other)), None), "room.not_in_thread"),
        (invalid("two\nlines", None, None), "room.input_unreadable"),
        (invalid("   ", None, None), "room.input_unreadable"),
        (invalid("chart", None, Some(Moment(1))), "room.over_bound"),
        (invalid("chart", Some(id_of(&source)), Some(Moment(u64::MAX))), "room.over_bound"),
    ] {
        assert_eq!(send(&mut v, &args).unwrap_err().word.as_str(), word);
    }
    assert_eq!(rows_of_the_pack(&mut v)[1], 0);
    send(&mut v, &offer).unwrap();
    assert_eq!(who(&mut v, &[]).cards[0].offers, "offers the chart");
    let card = CardRef { room: room(), thread: None, agent: offer.agent };
    let no = OfferAnswerArgs { card, epoch: 1, yes: false, with_history: false };
    for _ in 0..2 {
        let answer = v.call_at(None, verbs::OFFER_ANSWER, &no, home());
        v.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
    }
    assert_eq!(rows_of_the_pack(&mut v)[2], 1);
    let yes = OfferAnswerArgs { yes: true, ..no };
    let reopen = OfferReopenArgs { card, deadline: None };
    assert_eq!(refused(v.call_at(None, verbs::OFFER_ANSWER, &yes, home())).word.as_str(), "room.card_not_open");
    let seen = who(&mut v, &[]).cards;
    assert_eq!((seen[0].state, seen[0].yes, seen[0].no), (CardState::NotNow, 0, 1));
    let vote = OfferVoteArgs { card, epoch: 1, ballot: Ballot::For };
    let voted: CardMoved = v.owner_at(verbs::OFFER_VOTE, &vote, home());
    assert_eq!(voted.state, CardState::NotNow);
    assert_eq!(refused(v.call_at(None, verbs::OFFER_REOPEN, &reopen, home())).word.as_str(), "room.card_not_open");
    assert_eq!(own_acts(&v.tick_after(IDLE_MS).receipts, &verbs::OFFER_AGE), 0);
}

#[test]
fn a_yes_on_a_card_and_the_packs_own_job_write_no_grant_and_no_row_of_people_setting_or_scope() {
    let mut v = vault();
    let person = agent(&mut v, "agent");
    let agent = person.person.0;
    let source = turn(&mut v, "trunk");
    v.ticks(2);
    // Every signed call advances the nonce and last use.
    let others = |v: &mut Vault| {
        v.rows_and_reopen()
            .into_iter()
            .filter_map(|(key, row)| {
                let table = key.table.as_str();
                let governed =
                    ["grant.", "people.", "scope.", "setting."].iter().any(|prefix| table.starts_with(prefix));
                (governed && !matches!(table, "grant.nonce" | "grant.last_use")).then(|| (key, row.version()))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    task_from(&mut v, &source, &person);
    let before = others(&mut v);
    for prefix in ["grant.", "people."] {
        assert!(before.keys().any(|key| key.table.as_str().starts_with(prefix)));
    }
    let claim = ClaimArgs { room: room(), thread: None, turn: source.clone(), agent };
    write_as(&mut v, &person, verbs::CLAIM, &claim).unwrap();
    post(&mut v, &person, &source);
    let card = CardRef { room: room(), thread: None, agent };
    let vote = OfferVoteArgs { card, epoch: 1, ballot: Ballot::For };
    let _: CardMoved = v.owner_at(verbs::OFFER_VOTE, &vote, home());
    let mut receipts = v.ticks(3);
    receipts.extend(v.tick_after(IDLE_MS).receipts);
    let _: CardMoved = v.owner_at(verbs::OFFER_REOPEN, &OfferReopenArgs { card, deadline: None }, home());
    let yes = |epoch, with_history| OfferAnswerArgs { card, epoch, yes: true, with_history };
    let stale = v.call_at(None, verbs::OFFER_ANSWER, &yes(1, false), home());
    assert_eq!(refused(stale).word.as_str(), "room.card_not_open");
    let answer = v.call_at(None, verbs::OFFER_ANSWER, &yes(2, true), home());
    v.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
    receipts.extend(v.ticks(3));
    assert_eq!(own_acts(&receipts, &verbs::OFFER_AGE), 1);
    assert_eq!(rows_of_the_pack(&mut v)[1..3], [1, 1]);
    assert_eq!(others(&mut v), before);
}
