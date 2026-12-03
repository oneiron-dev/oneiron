//! The doors of a send's run again after the Owner's yes or no on its held press, of the journal's guard, and of the
//! pull, on the bench of `tests_body` (which names an inner call as the Gate does: the outer act, the call's number in
//! the run, the verb). THROUGH THE BASE HOST WITH THE REAL GATE THE PRESS IS NOT REACHED TODAY (G74, with the stand-in
//! and with the real box): what these doors prove of a held press is proved on the bench only.

use super::*;

/// A press the Gate holds for an ask: the send waits on it; its journal stands committed (`Asked`), so that the same
/// act after the yes goes on and any other act under the key presses nothing.
#[test]
fn a_held_press_makes_the_send_wait_on_it_with_its_journal_committed() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let answer = bench.act(&verbs::ENCODE, &bench.request("send", "send 1", THREAD, WORDS), one(ADA.1)).unwrap();
    assert_eq!(answer.waits_on, Some(HeldAct(id("held press"))));
    assert_eq!(bench.journal().iter().map(|row| row.state.clone()).collect::<Vec<_>>(), vec![SendState::Asked]);
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed()), (Encoded::Unknown, 0), "another act under the key: not confirmed, no press");
}

/// HIGH body.rs:279 (the third mend's reading): ON A RUN AGAIN WHOSE ROW HOLDS THE PREPARED STEP NO PRESS IS ASKED.
/// After the Owner's yes the run again reads the box's own record of the step (`browser.step.list`) and nothing else:
/// the step went, so the journal says Pressed with the ids seen before the first look and the send answers Leaving.
/// One ask, one press, one message; the look-up answers Taken; a second call under the key presses nothing.
#[test]
fn after_the_yes_on_a_held_press_the_run_again_asks_no_press_reads_the_step_and_one_message_goes() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    assert_eq!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on, Some(HeldAct(id("held press"))));
    let asked = bench.journal();
    assert_eq!((asked.len(), &asked[0].state, asked[0].press.is_some()), (1, &SendState::Asked, true), "the journal says the press is asked before it is asked");
    bench.core.yes();
    bench.core.calls.borrow_mut().clear();
    let encoded = bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap();
    let called: Vec<Name> = bench.core.calls.borrow().iter().map(|(verb, _)| verb.clone()).collect();
    assert_eq!(called, vec![browser::STEP_LIST, verbs::JOURNAL_PUT], "no press, no look, no Type: the box's record of the step, then the journal");
    assert_eq!((encoded, bench.core.asks.get(), bench.pressed(), bench.core.messages.borrow().len()), (Encoded::Leaving, 1, 1, 2), "one ask, ONE message went");
    let sent = bench.journal();
    assert_eq!((sent.len(), &sent[0].state, &sent[0].before), (1, &SendState::Pressed, &asked[0].before), "the journal says sent, with the ids seen before the press");
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: "urn:li:msg:2".into() });
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed(), bench.core.asks.get()), (Encoded::Leaving, 1, 1), "a second call under the same key presses nothing");
}

/// HIGH body.rs:279: after the Owner's NO the run again asks no press: the box's record shows the step still prepared,
/// so the journal says NotPressed and the send answers Failed. One ask, no press; a later yes to nothing sends
/// nothing, the look-up answers refused, and another call under the key presses nothing. MED body.rs:437 (the fourth
/// reading): a refused send leaves nothing typed: the message box is cleared.
#[test]
fn after_the_no_on_a_held_press_the_run_again_asks_no_press_fails_and_a_later_yes_sends_nothing() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
    bench.core.no();
    let refused = Encoded::Failed { reason: "press_not_made_after_ask".into() };
    assert_eq!((bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), bench.core.asks.get(), bench.pressed()), (refused.clone(), 1, 0), "one ask, no press");
    assert_eq!(bench.journal()[0].state, SendState::NotPressed { reason: "press_not_made_after_ask".into() });
    assert_eq!(bench.core.composer.borrow().clone(), None, "the refused words are cleared from the message box");
    bench.core.yes();
    assert_eq!((bench.pressed(), bench.core.messages.borrow().len()), (0, 1), "a later yes to nothing sends nothing");
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Refused { reason: "press_not_made_after_ask".into() });
    assert_eq!((bench.send("send 1").unwrap(), bench.pressed(), bench.core.asks.get()), (refused, 0, 1));
}

/// MED body.rs:437 (the fourth reading): after the no, a box that refuses the clearing act leaves the words standing:
/// the answer, the journal and the look-up say so, never "nothing was typed".
#[test]
fn after_the_no_a_refused_clear_says_the_words_may_still_stand_in_the_box() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
    bench.core.no();
    bench.core.refuses_clear.set(true);
    let reason = format!("press_not_made_after_ask+{}", body::WORDS_MAY_STAND);
    assert_eq!(bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), Encoded::Failed { reason: reason.clone() });
    assert_eq!((bench.journal()[0].state.clone(), bench.core.composer.borrow().is_some()), (SendState::NotPressed { reason: reason.clone() }, true));
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Refused { reason });
}

/// The twin of MED body.rs:437 (the fourth reading) in the first run: a box that refuses to prepare the press after
/// the words are typed leaves nothing typed; the journal and the answer say why.
#[test]
fn a_press_the_box_will_not_prepare_after_the_words_are_typed_leaves_nothing_typed() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.refuses_prepare.set(true);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Failed { reason: "browser.page_changed".into() });
    assert_eq!((bench.pressed(), bench.core.composer.borrow().clone()), (0, None), "nothing pressed, the words cleared");
    assert_eq!(bench.journal()[0].state, SendState::NotPressed { reason: "browser.page_changed".into() });
}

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

/// LOW body.rs:443 (the fourth reading): a run again after the yes whose journal write is refused answers Unknown,
/// never Leaving over a row that stays `Asked`; the look-up reads the asked press back and finds the message.
#[test]
fn after_the_yes_a_refused_journal_write_answers_unknown_and_the_look_up_reads_the_press_back() {
    let mut bench = Bench::new(Site::PressIsHeld);
    let request = bench.request("send", "send 1", THREAD, WORDS);
    assert!(bench.act(&verbs::ENCODE, &request, one(ADA.1)).unwrap().waits_on.is_some());
    bench.core.yes();
    bench.core.refuse_journal_from.set(Some(bench.core.journal_writes.get() + 1));
    assert_eq!((bench.again(&verbs::ENCODE, &request, one(ADA.1)).unwrap(), bench.pressed()), (Encoded::Unknown, 1));
    assert_eq!(bench.journal()[0].state, SendState::Asked);
    let ask = LookupRequest { identity: id("identity"), key: id("send 1") };
    assert_eq!(bench.run::<_, LookedUp>(&verbs::LOOKUP, &ask, Vec::new()).unwrap(), LookedUp::Taken { service_id: "urn:li:msg:2".into() });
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

/// MED conversation.rs:150 (the second mend's reading): the pull hands on only messages whose sender is the profile
/// key of another member the conversation shows; the seat's own message, which the box attributed by the display
/// name, is not handed on as someone else's.
#[test]
fn a_pull_hands_on_no_message_whose_sender_is_not_another_members_profile_key() {
    let mut bench = Bench::new(Site::Shows);
    assert_eq!(bench.send("send 1").unwrap(), Encoded::Leaving);
    bench.core.own_by_name.set(true);
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
    assert_eq!(page.messages.iter().map(|m| (m.id.as_str(), m.from.as_str())).collect::<Vec<_>>(), vec![("urn:li:msg:1", ADA.1)]);
}

/// HALF MED body.rs:281 and LOW body.rs:508 (the second mend's reading): a pull skips what stands up to its cursor;
/// a page cut at the ceiling answers `more` and its cursor at the last message handed on, and the next pull goes on.
#[test]
fn a_pull_skips_up_to_its_cursor_and_a_page_past_the_ceiling_says_more() {
    let mut bench = Bench::new(Site::Shows);
    let pull = |bench: &mut Bench, cursor: Option<&str>| -> (Vec<String>, Option<String>, bool) {
        let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: cursor.map(str::to_owned) }, Vec::new()).unwrap();
        let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
        (page.messages.into_iter().map(|m| m.id).collect(), pulled.cursor, pulled.more)
    };
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "And Friday?".into(), "urn:li:msg:2".into()));
    assert_eq!(pull(&mut bench, Some("urn:li:msg:1")), (vec!["urn:li:msg:2".to_string()], Some("urn:li:msg:2".to_string()), false));
    assert_eq!(pull(&mut bench, Some("urn:li:msg:2")), (Vec::new(), Some("urn:li:msg:2".to_string()), false), "nothing new: nothing handed on again");
    let past = body::MAX_PULLED_MESSAGES + 1;
    bench.core.messages.borrow_mut().extend((3..=past + 1).map(|n| (ADA.0, ADA.1, format!("line {n}"), format!("urn:li:msg:{n}"))));
    let (ids, cursor, more) = pull(&mut bench, Some("urn:li:msg:1"));
    assert_eq!((ids.len(), cursor.as_deref(), more), (body::MAX_PULLED_MESSAGES, Some(format!("urn:li:msg:{}", body::MAX_PULLED_MESSAGES + 1).as_str()), true));
    let (ids, _, more) = pull(&mut bench, cursor.as_deref());
    assert_eq!((ids, more), (vec![format!("urn:li:msg:{}", past + 1)], false), "the next pull goes on from the cut");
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

/// The reading's MED body.rs:292 and :296: the pull takes LinkedIn's own ids where the box attributes the rows; where
/// it reads the page's text, a display name that two members of the conversation share binds no message to either.
#[test]
fn a_pull_takes_linkedins_own_ids_and_a_display_name_two_members_share_names_nobody() {
    let mut bench = Bench::new(Site::Shows);
    let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: None }, Vec::new()).unwrap();
    let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
    assert_eq!(page.messages.iter().map(|m| (m.id.as_str(), m.from.as_str())).collect::<Vec<_>>(), vec![("urn:li:msg:1", ADA.1)]);
    let members = vec![("Ada Example".to_string(), "ada-example".to_string()), ("Ada Example".to_string(), "ada-example-2".to_string()), ("Bo Sample".to_string(), "bo-sample".to_string())];
    let index = body::member_index(&members);
    assert_eq!((index.get("ada example"), index.get("bo sample")), (Some(&None), Some(&Some("bo-sample".to_string()))));
}

/// HIGH body.rs:590 (the fourth reading): a pull never stalls in silence. A cursor the page does not show (its
/// message deleted, more new messages than one look shows) hands on the page as it stands and moves the cursor to the
/// page's last id; the next pull hands on what came since. What is handed on twice is `channels.land`'s to drop by
/// its id.
#[test]
fn a_cursor_off_the_page_hands_on_the_page_as_it_stands_and_the_next_pull_goes_on() {
    let mut bench = Bench::new(Site::Shows);
    let pull = |bench: &mut Bench, cursor: &str| -> (Vec<String>, Option<String>, bool) {
        let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor: Some(cursor.to_owned()) }, Vec::new()).unwrap();
        let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
        (page.messages.into_iter().map(|m| m.id).collect(), pulled.cursor, pulled.more)
    };
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "And Friday?".into(), "urn:li:msg:2".into()));
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(pull(&mut bench, "urn:li:msg:gone"), (ids(&["urn:li:msg:1", "urn:li:msg:2"]), Some("urn:li:msg:2".to_string()), false), "a cursor off the page hands on the page and moves");
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "Or Monday?".into(), "urn:li:msg:3".into()));
    assert_eq!(pull(&mut bench, "urn:li:msg:2"), (ids(&["urn:li:msg:3"]), Some("urn:li:msg:3".to_string()), false), "the next pull hands on what came since");
}

/// MED body.rs:588 with conversation.rs:193 (the fourth reading): a page-text id holds the sender and the count of
/// equal earlier lines of the page (old FIX 12329: the recipient can write the same words), so two equal lines of one
/// minute from two members, pulled across two pulls, are each handed on once, and so is a second equal line.
#[test]
fn two_equal_lines_of_one_minute_from_two_members_are_each_handed_on_once_across_two_pulls() {
    let mut bench = Bench::new(Site::Shows);
    bench.core.page_text_only.set(true);
    let pull = |bench: &mut Bench, cursor: Option<String>| -> (Vec<(String, String)>, Option<String>) {
        let pulled: Pulled = bench.run(&verbs::PULL_PLAN, &PullRequest { identity: id("identity"), from: ME.1.into(), cursor }, Vec::new()).unwrap();
        let page: PulledPage = postcard::from_bytes(&pulled.bytes).unwrap();
        (page.messages.into_iter().map(|m| (m.from, m.text)).collect(), pulled.cursor)
    };
    let said = |from: &str, text: &str| (from.to_string(), text.to_string());
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "ok".into(), "urn:li:msg:2".into()));
    let (handed, cursor) = pull(&mut bench, None);
    assert_eq!(handed, vec![said(ADA.1, "Are you free on Thursday?"), said(ADA.1, "ok")]);
    bench.core.messages.borrow_mut().push(("Bo Sample", "bo-sample", "ok".into(), "urn:li:msg:3".into()));
    let (handed, cursor) = pull(&mut bench, cursor);
    assert_eq!(handed, vec![said("bo-sample", "ok")], "Bo's equal line of the same minute is handed on once");
    bench.core.messages.borrow_mut().push((ADA.0, ADA.1, "ok".into(), "urn:li:msg:4".into()));
    assert_eq!(pull(&mut bench, cursor).0, vec![said(ADA.1, "ok")], "Ada's second equal line is handed on once");
}
