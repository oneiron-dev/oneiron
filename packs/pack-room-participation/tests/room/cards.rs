//! The offer card through the Gate: its rows and their erase, its age, and what the pack writes and does not.

use crate::{agent, answer_of, home, own_acts, owner, room, rows_of_the_pack, turn, vault, who, write_as};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use pack_room_participation::forms::{Ballot, CardMoved, CardRef, CardState, ClaimArgs, OfferAnswerArgs, OfferPostArgs, OfferReopenArgs, OfferVoteArgs};
use pack_room_participation::{PACK, declaration, verbs};
use proofs_host::{LetIn, Vault, done, refused};

/// The idle time of a card, in milliseconds: the default of `room.offer.idle_after`.
const IDLE_MS: u64 = 86_400_000;

fn card(agent: Id) -> CardRef {
    CardRef { room: room(), thread: None, agent }
}

fn draft(agent: Id, thread: Option<Id>, source: &RowKey, offers: &str) -> OfferPostArgs {
    OfferPostArgs { room: room(), thread, source: source.clone(), agent, offers: offers.to_string(), artifact: None, share: 0, deadline: None }
}

/// A room-wide card of `agent`, posted by the agent AS ITSELF, written from `source`, with a line a scan can find.
fn post(vault: &mut Vault, agent: &LetIn, source: &RowKey, offers: &str) {
    write_as(vault, agent, verbs::OFFER_POST, &draft(agent.person.0, None, source, offers)).expect("the agent posts its own card");
}

/// The Owner's vote for a card and his yes on it: one vote row and one answer row.
fn vote_and_say_yes(vault: &mut Vault, agent: Id) {
    let voted: CardMoved = owner(vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::For });
    assert_eq!(voted.state, CardState::Open, "a vote is advisory: the card stays open");
    let answer = answer_of(vault, verbs::OFFER_ANSWER, &OfferAnswerArgs { card: card(agent), epoch: 1, yes: true, with_history: false });
    vault.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
}

/// Sentence 8, its second half, with the pack's body switched off: erasing the row a card is written from (where
/// a thread's trunk turn will stand) erases the card with its answers and votes; erasing an agent erases its
/// cards with their answers and votes; another agent's card in another thread stands. The card's line is in no
/// stored row of the pack's afterwards.
#[test]
fn erasing_a_thread_or_an_agent_erases_its_cards_with_their_answers_and_votes() {
    let mut vault = vault();
    let residents = ["an agent of the erased thread", "an agent that is erased", "an agent that stays"].map(|label| agent(&mut vault, label));
    let of_agent = residents[1].person.0;
    let [erased_thread, second_thread, third_thread] = ["a thread that is erased", "a second thread", "a third thread"].map(|text| turn(&mut vault, text));
    let lines = ["heron-7f3a offers the tide tables", "osprey-22c9 offers the ferry times", "plover-51de offers the chart"];
    for ((resident, source), line) in residents.iter().zip([&erased_thread, &second_thread, &third_thread]).zip(lines) {
        post(&mut vault, resident, source, line);
        vote_and_say_yes(&mut vault, resident.person.0);
    }
    assert_eq!(rows_of_the_pack(&mut vault), [0, 3, 3, 3], "three cards, each with an answer and a vote");
    let holding = |vault: &mut Vault, line: &str| {
        let tables: Vec<String> = vault.tables_holding(line.as_bytes());
        vault.reopen();
        tables
    };
    for line in lines {
        assert_eq!(holding(&mut vault, line).len(), 1, "before the erase the line sits in one stored row, the card: the scan can see it");
    }

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&erased_thread, home());
    assert_eq!(rows_of_the_pack(&mut vault), [0, 2, 2, 2], "the erased thread's card went with its answer and its vote");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, of_agent), core_vault::log::log_place());
    assert_eq!(rows_of_the_pack(&mut vault), [0, 1, 1, 1], "the erased agent's card went with its answer and its vote");
    assert_eq!((holding(&mut vault, lines[0]).len(), holding(&mut vault, lines[1]).len(), holding(&mut vault, lines[2]).len()), (0, 0, 1), "no stored row of any table holds an erased card's line; the third card stands");
}

/// The old card's rules at the door: what a card offers is one line; a fixed deadline is a future moment, on a
/// room-wide card only; one person answers a card's epoch one way (the same answer again is answered as before,
/// the other way is refused); an answered card takes no vote and does not reopen.
#[test]
fn a_card_takes_one_line_a_future_deadline_on_a_room_wide_card_only_and_one_answer_of_each_person() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let source = turn(&mut vault, "a thread's trunk turn");
    let draft = |offers: &str, thread: Option<Id>, deadline: Option<Moment>| OfferPostArgs { deadline, ..draft(agent, thread, &source, offers) };
    // A card carries no share until the Gate can settle its payer: a share above 0 is refused and nothing is stored.
    let with_a_share = write_as(&mut vault, &resident, verbs::OFFER_POST, &OfferPostArgs { share: 1, ..draft("offers the chart", None, None) }).expect_err("no payer is settled");
    assert_eq!(with_a_share.word.as_str(), "room.over_bound");
    assert!(with_a_share.why.contains("subject controls"), "the refusal names the need: {}", with_a_share.why);
    let word = |vault: &mut Vault, args: &OfferPostArgs| write_as(vault, &resident, verbs::OFFER_POST, args).expect_err("refused").word.to_string();
    // A thread's card is written from the trunk turn of the thread it names, or it is refused.
    let another_turn = turn(&mut vault, "a turn of another thread");
    let foreign = OfferPostArgs { thread: Id::from_stored(&another_turn.key[..33]), ..draft("offers the chart", None, None) };
    assert_eq!(word(&mut vault, &foreign), "room.not_in_thread", "the thread named is not the source's");
    assert_eq!(word(&mut vault, &draft("two\nlines", None, None)), "room.input_unreadable");
    assert_eq!(word(&mut vault, &draft("   ", None, None)), "room.input_unreadable");
    assert_eq!(word(&mut vault, &draft("offers the chart", None, Some(Moment(1)))), "room.over_bound", "a deadline in the past");
    let trunk_turn = Id::from_stored(&source.key[..33]);
    assert_eq!(word(&mut vault, &draft("offers the chart", trunk_turn, Some(Moment(u64::MAX)))), "room.over_bound", "a thread's card takes no deadline");
    assert_eq!(rows_of_the_pack(&mut vault)[1], 0, "a refused post writes no card");

    write_as(&mut vault, &resident, verbs::OFFER_POST, &draft("  offers the chart  ", None, None)).expect("posted");
    assert_eq!(who(&mut vault, &[]).cards[0].offers, "offers the chart", "the line is kept trimmed");
    let no = OfferAnswerArgs { card: card(agent), epoch: 1, yes: false, with_history: false };
    for _ in 0..2 {
        let answer = answer_of(&mut vault, verbs::OFFER_ANSWER, &no);
        vault.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
    }
    assert_eq!(rows_of_the_pack(&mut vault)[2], 1, "the same answer again writes nothing");
    assert_eq!(refused(answer_of(&mut vault, verbs::OFFER_ANSWER, &OfferAnswerArgs { yes: true, ..no })).word.as_str(), "room.card_not_open", "answered the other way");
    let seen = who(&mut vault, &[]).cards;
    assert_eq!((seen[0].state, seen[0].yes, seen[0].no), (CardState::NotNow, 0, 1));
    let voted: CardMoved = owner(&mut vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::For });
    assert_eq!(voted.state, CardState::NotNow, "an answered card takes no ballot");
    assert_eq!(refused(answer_of(&mut vault, verbs::OFFER_REOPEN, &OfferReopenArgs { card: card(agent), deadline: None })).word.as_str(), "room.card_not_open", "an answered card does not reopen");
    assert_eq!(own_acts(&vault.tick_after(IDLE_MS).receipts, &verbs::OFFER_AGE), 0, "an answered card has no age");
}

/// The declared undos are true: a posted card is taken back by its withdrawal, and a withdrawn card is posted again,
/// at its next epoch. A withdrawn card takes no ballot, and its age no longer fires.
#[test]
fn a_withdrawn_card_reads_withdrawn_takes_no_ballot_and_is_posted_again_at_its_next_epoch() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let source = turn(&mut vault, "a thread's trunk turn");
    post(&mut vault, &resident, &source, "offers the tide tables");
    // Whose card it is, is proved and never named: nobody posts over or withdraws another agent's card, the Owner
    // included (the old door filed an offer only for the agent's own actor).
    let another = crate::agent(&mut vault, "another agent");
    assert_eq!(write_as(&mut vault, &another, verbs::OFFER_WITHDRAW, &card(agent)).expect_err("not its card").word.as_str(), "room.not_the_actor");
    assert_eq!(write_as(&mut vault, &another, verbs::OFFER_POST, &draft(agent, None, &source, "posted in another's name")).expect_err("not its card").word.as_str(), "room.not_the_actor");
    assert_eq!(refused(answer_of(&mut vault, verbs::OFFER_WITHDRAW, &card(agent))).word.as_str(), "room.not_the_actor", "nor does the Owner");
    let stands = who(&mut vault, &[]).cards;
    assert_eq!((stands[0].epoch, stands[0].state, stands[0].offers.as_str()), (1, CardState::Open, "offers the tide tables"), "the card stands as its agent posted it");
    write_as(&mut vault, &resident, verbs::OFFER_WITHDRAW, &card(agent)).expect("the agent withdraws its own card");
    let withdrawn = who(&mut vault, &[]).cards;
    assert_eq!((withdrawn[0].epoch, withdrawn[0].state), (1, CardState::Withdrawn));
    write_as(&mut vault, &resident, verbs::OFFER_WITHDRAW, &card(agent)).expect("a second withdrawal changes nothing");
    assert_eq!(who(&mut vault, &[]).cards, withdrawn);
    let voted: CardMoved = owner(&mut vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::For });
    assert_eq!(voted.state, CardState::Withdrawn, "a withdrawn card takes no ballot");
    assert_eq!(own_acts(&vault.tick_after(IDLE_MS).receipts, &verbs::OFFER_AGE), 0, "a withdrawn card has no age");
    post(&mut vault, &resident, &source, "offers the ferry times");
    let seen = who(&mut vault, &[]).cards;
    assert_eq!((seen.len(), seen[0].epoch, seen[0].state, seen[0].offers.as_str(), seen[0].votes_for), (1, 2, CardState::Open, "offers the ferry times", 0), "the same card, at its next epoch");
    assert_eq!(rows_of_the_pack(&mut vault)[1..], [1, 0, 0], "one card row, no answer, no vote");
}

/// Sentence 4, its last clause: a card's age deadline is armed for its one row and fires once, after a close and a
/// reopen too. The card then reads "aged out", a reopen opens its next epoch, and that epoch ages once again.
#[test]
fn a_cards_age_deadline_fires_once_after_a_close_a_reopen_and_a_tick() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let source = turn(&mut vault, "a thread's trunk turn");
    post(&mut vault, &resident, &source, "offers the tide tables");
    assert_eq!(own_acts(&vault.ticks(3), &verbs::OFFER_AGE), 0, "the deadline is a day away: nothing fires");
    // A call by hand before the deadline ages nothing: the card's own time decides, not the caller.
    let by_hand: CardMoved = vault.owner(verbs::OFFER_AGE, &pack_room_participation::card_key(&card(agent)), home());
    assert_eq!(by_hand.state, CardState::Open, "not due: the card stays open");

    vault.reopen();
    let fired = vault.tick_after(IDLE_MS).receipts;
    let later = vault.ticks(3);
    assert_eq!((own_acts(&fired, &verbs::OFFER_AGE), own_acts(&later, &verbs::OFFER_AGE)), (1, 0), "once, as the pack's own act, and never again");
    assert_eq!(who(&mut vault, &[]).cards[0].state, CardState::AgedOut);
    let late: CardMoved = owner(&mut vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::For });
    assert_eq!(late.state, CardState::AgedOut, "a card that has ended takes no ballot and is never reopened by one");
    assert_eq!(rows_of_the_pack(&mut vault)[3], 0, "the late ballot wrote no vote");

    let reopened: CardMoved = owner(&mut vault, verbs::OFFER_REOPEN, &OfferReopenArgs { card: card(agent), deadline: None });
    assert_eq!((reopened.epoch, reopened.state), (2, CardState::Open), "one act reopens it, at the next epoch");
    let second_click: CardMoved = owner(&mut vault, verbs::OFFER_REOPEN, &OfferReopenArgs { card: card(agent), deadline: None });
    assert_eq!(second_click, reopened, "a second click on an open card renews nothing");
    let again = vault.tick_after(IDLE_MS).receipts;
    assert_eq!(own_acts(&again, &verbs::OFFER_AGE), 1, "the reopened card's own deadline fires once");
    assert_eq!(rows_of_the_pack(&mut vault)[1], 1, "one current card for each agent and thread");
}

/// Sentence 5, its last clause, for the engagement this pack owns: a vote on a room-wide card moves its age
/// deadline. At the moment the first deadline was due nothing fires; an idle time after the vote the card ages.
#[test]
fn a_vote_on_a_room_wide_card_moves_its_age_deadline() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let source = turn(&mut vault, "a thread's trunk turn");
    post(&mut vault, &resident, &source, "offers the tide tables");
    vault.tick_after(IDLE_MS / 2);
    let _: CardMoved = owner(&mut vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::Against });
    let at_the_first_deadline = vault.tick_after(IDLE_MS / 2 + 60_000).receipts;
    assert_eq!(own_acts(&at_the_first_deadline, &verbs::OFFER_AGE), 0, "the vote moved the deadline");
    let seen = who(&mut vault, &[]).cards;
    assert_eq!((seen[0].state, seen[0].votes_for, seen[0].votes_against), (CardState::Open, 0, 1));
    let an_idle_time_after_the_vote = vault.tick_after(IDLE_MS / 2).receipts;
    assert_eq!(own_acts(&an_idle_time_after_the_vote, &verbs::OFFER_AGE), 1);
    assert_eq!(who(&mut vault, &[]).cards[0].state, CardState::AgedOut);
}

/// Sentence 9, the part that is built (its first clause, the nudge, is NOT PASSED: the job is not built). A
/// secret leaving, data with no copy, the owner locked out: the declaration has no verb that leaves the Store, and
/// neither the callers' acts of the pack's verbs (a claim, a card, a vote, a yes) nor the pack's own job under its
/// own Grant write a Grant or a row of People, Setting or Scope: every such row stands as it was. (`talk` is not
/// installed here: its rows wait for its real turns.)
#[test]
fn a_yes_on_a_card_and_the_packs_own_job_write_no_grant_and_no_row_of_people_setting_or_scope() {
    let d = declaration();
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.verbs.iter().all(|verb| verb.ports.is_empty()), "no verb leaves the Store");

    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let source = turn(&mut vault, "a thread's trunk turn");
    vault.ticks(2);
    // The rows this sentence is about: Scope's (a roster row), People's, Setting's, and Grant's own rows but the
    // two the Gate writes for every proved call of anybody (the nonce of the call and the last use of the caller's
    // Grant), which are no Grant.
    let watched = |table: &str| ["scope.", "people.", "setting."].iter().any(|start| table.starts_with(start)) || (table.starts_with("grant.") && table != "grant.nonce" && table != "grant.last_use");
    let others = |vault: &mut Vault| {
        let rows: Vec<(RowKey, Id)> = vault.stored_rows().into_iter().filter(|(key, _)| watched(key.table.as_str())).map(|(key, row)| (key, row.version())).collect();
        vault.reopen();
        rows
    };
    // The agent's ground to claim the source row, made before the scan: a task of `tasks` is no row of this pack.
    crate::task_from(&mut vault, &source, &resident);
    let before = others(&mut vault);
    let tables: std::collections::BTreeSet<String> = before.iter().map(|(key, _)| key.table.to_string()).collect();
    assert!(tables.iter().any(|table| table.starts_with("grant.")) && tables.iter().any(|table| table.starts_with("people.")), "the scan sees Grants and people: {tables:?}");

    let mut receipts = Vec::new();
    write_as(&mut vault, &resident, verbs::CLAIM, &ClaimArgs { room: room(), thread: None, turn: source.clone(), agent }).expect("claimed");
    post(&mut vault, &resident, &source, "offers the tide tables");
    let _: CardMoved = owner(&mut vault, verbs::OFFER_VOTE, &OfferVoteArgs { card: card(agent), epoch: 1, ballot: Ballot::For });
    receipts.extend(vault.ticks(3));
    receipts.extend(vault.tick_after(IDLE_MS).receipts);
    let _: CardMoved = owner(&mut vault, verbs::OFFER_REOPEN, &OfferReopenArgs { card: card(agent), deadline: None });
    // An answer that names the epoch a newer one replaced is answered by neither yes nor no (old FIX 3322).
    let stale = refused(answer_of(&mut vault, verbs::OFFER_ANSWER, &OfferAnswerArgs { card: card(agent), epoch: 1, yes: true, with_history: false }));
    assert_eq!(stale.word.as_str(), "room.card_not_open");
    let answer = answer_of(&mut vault, verbs::OFFER_ANSWER, &OfferAnswerArgs { card: card(agent), epoch: 2, yes: true, with_history: true });
    vault.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
    receipts.extend(vault.ticks(3));

    assert_eq!(own_acts(&receipts, &verbs::OFFER_AGE), 1, "the pack's own job ran under its own Grant");
    assert_eq!(rows_of_the_pack(&mut vault)[1..3], [1, 1], "the card and the yes on it were written: the acts this sentence is about ran");
    let after = others(&mut vault);
    let changed: Vec<String> = after.iter().filter(|row| !before.contains(row)).chain(before.iter().filter(|row| !after.contains(row))).map(|(key, _)| key.table.to_string()).collect();
    assert_eq!(changed, Vec::<String>::new(), "a yes on a card adds nobody: no Grant, no row of People, Setting or Scope; watched: {tables:?}");
}
