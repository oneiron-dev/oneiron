//! The doors of a send's run again after the Owner's yes or no on its held press, of the journal's guard, and of the
//! pull, on the bench of `tests_body` (which names an inner call as the Gate does: the outer act, the call's number in
//! the run, the verb). THROUGH THE BASE HOST WITH THE REAL GATE THE PRESS IS NOT REACHED TODAY (G74, with the stand-in
//! and with the real box): what these doors prove of a held press is proved on the bench only.

use super::*;

/// The twin of MED body.rs:437 at the first run's press: a press the box refuses reads what became of the step, as a
/// run again does: still prepared, nothing went, the box is cleared and the journal ends.
#[test]
fn a_press_the_box_refuses_reads_the_step_and_leaves_nothing_typed() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.refuses_press.set(true);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Failed { reason: "press_not_made_after_ask".into() });
    assert_eq!((bench.pressed(), bench.core.composer.borrow().clone()), (0, None), "nothing pressed, the words cleared");
    assert_eq!(bench.journal()[0].state, SendState::NotPressed { reason: "press_not_made_after_ask".into() });
}

/// HIGH body.rs:279: when the box gives no answer at hand on the run again, or does not know the step, the outcome is
/// NOT KNOWN: the send answers Unknown (never Failed, never a second press) and the journal says so. MED body.rs:518
/// (the fourth reading): the look-up reads a not-known row back as a pressed one: taken on proof, waits while a
/// person holds the seat, else cannot tell.
#[test]
fn when_the_box_tells_nothing_of_the_step_the_run_again_answers_not_known_and_the_look_up_reads_it_back() {
    for forgets in [false, true] {
        let mut bench = Bench::new(Site::PressIsHeld);
        let request = bench.request("send", "send 1", THREAD, WORDS);
        assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
        bench.core.yes();
        match forgets {
            false => bench.core.steps_at_hand.set(false),
            true => bench.core.steps.borrow_mut().clear(),
        }
        assert_eq!((bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), bench.core.asks.get(), bench.pressed()), (Encoded::Unknown, 1, 1), "not known; no second ask or press");
        assert_eq!(bench.journal()[0].state, SendState::NotKnown { reason: "step_not_told".into() });
        assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Unknown, 1));
        let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
        let look_up = |bench: &mut Bench| bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap();
        assert_eq!(look_up(&mut bench), LookedUp::Taken { service_id: "urn:li:msg:2".into() }, "the message that went is proved");
        bench.core.site.set(Site::PersonHoldsTheSeat);
        assert_eq!(look_up(&mut bench), LookedUp::WaitsForAPerson, "a person holds the seat: the look-up waits");
        bench.core.site.set(Site::Shows);
        bench.core.messages.borrow_mut().pop();
        assert_eq!(look_up(&mut bench), LookedUp::CannotTell, "no proof on the page: cannot tell");
    }
}

/// The twin of HIGH body.rs:279 for a request to connect: after the yes the run again asks no press and does not read
/// the target's control anew (it shows pending now): it answers the press that went, not "already pending".
#[test]
fn after_the_yes_on_a_held_connect_the_run_again_answers_the_press_not_already_pending() {
    let mut bench = Bench::new(Site::ProfileConnectable);
    bench.core.holds_press.set(true);
    let request = bench.request("connect", "connect 1", ADA.1, "");
    assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
    bench.core.yes();
    assert_eq!((bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), bench.core.asks.get(), bench.pressed()), (Encoded::Leaving, 1, 1));
    let ask = LookupRequest { identity: id("identity"), key: id("connect 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: format!("connect:{}", ADA.1) });
}

/// MED body.rs:160 (the second mend's reading): the journal is written only by this pack's own body (`encode`;
/// `CoreCalls::calling_pack`) and never over the row of another act. A holder of the power who calls
/// `linkedin.journal.put` from outside neither pre-writes a send's key nor writes a `Pressed` row a look-up takes.
#[test]
fn the_journal_is_written_only_by_the_packs_own_send_and_never_over_another_acts_row() {
    let mut bench = Bench::new(Site::Shows);
    let row = |state: SendState| SendRow { act: id("a forger's act"), word: SendWord::Message, identity: id("identity"), seat: id("seat"), from: id("x"), thread: id("x"), words: id("x"), before: Vec::new(), press: None, state };
    let put = |row: SendRow, turn: &RowKey| JournalPut { key: id("send 1"), source: turn.clone(), row };
    let turn = bench.turn.clone();
    let from_outside = bench.act(&verbs::JOURNAL_PUT, &put(row(SendState::Pressed), &turn), Vec::new()).unwrap_err();
    assert_eq!((from_outside.word, bench.journal().len()), (words::NOT_OWN_JOURNAL, 0), "a put from outside is refused");
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Leaving, 1), "the send under the key goes");
    bench.core.in_inner.set(true);
    let over = bench.act(&verbs::JOURNAL_PUT, &put(row(SendState::NotPressed { reason: "forged".into() }), &turn), Vec::new());
    bench.core.in_inner.set(false);
    assert_eq!((over.unwrap_err().word, &bench.journal()[0].state), (words::NOT_OWN_JOURNAL, &SendState::Pressed), "no put over another act's row");
}

/// Sentence 4's filler half, and HIGH body.rs:282 (D): the pull hands on ONLY the messages of other members (id,
/// profile key, words): no row of the look, no value of the message box, nothing of a row the box marked secret;
/// decoded, one event per message of another member; the same page gives the same events.
#[test]
fn a_pull_hands_on_only_the_messages_of_other_members_and_they_decode_the_same_twice() {
    let mut bench = Bench::new(Site::Shows);
    *bench.core.composer.borrow_mut() = Some("a draft not sent".into());
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    assert_eq!(pulled.cursor.as_deref(), Some("urn:li:msg:1"), "the cursor is the id of the last message handed on: LinkedIn's own, not the member's own turn after it");
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).expect("the pulled bytes are the allowlist's form");
    assert_eq!(page.messages.iter().map(|m| (m.from.as_str(), m.text.as_str())).collect::<Vec<_>>(), vec![(ADA.1, "Are you free on Thursday?")]);
    for kept_out in [A_SECRET, "a draft not sent", "Search", "linkedin.com", ME.1] {
        assert!(!pulled.bytes.windows(kept_out.len()).any(|w| w == kept_out.as_bytes()), "{kept_out} is not handed on");
    }
    let request = DecodeRequest { identity: id("identity"), bytes: pulled.bytes };
    let decoded: Decoded = bench.run(&verbs::DECODE, &request, Vec::new()).unwrap();
    assert_eq!(decoded.events.iter().map(|e| (e.thread.as_str(), e.from.as_str(), e.text.as_str())).collect::<Vec<_>>(), vec![(THREAD, ADA.1, "Are you free on Thursday?")], "the seat's own turn is no event");
    let again: Decoded = bench.run(&verbs::DECODE, &request, Vec::new()).unwrap();
    assert_eq!(decoded.events.iter().map(|e| &e.id).collect::<Vec<_>>(), again.events.iter().map(|e| &e.id).collect::<Vec<_>>());
}
