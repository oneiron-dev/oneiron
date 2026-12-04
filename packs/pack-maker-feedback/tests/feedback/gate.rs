//! The sentences of the pack's gate, through the base host against a code host on this machine's loopback. One
//! test per sentence that can pass on the core as it is, named as the sentence; every act goes through open,
//! call and tick: no Grant is given by hand to the pack and no hold is lifted by hand.

use crate::harness::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_grant::Reach;
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{keys, verbs, words};
use proofs_host::Mode;

/// Sentence 1: a Member previews a report for a maker and an Owner sends it: the bytes that leave equal the
/// bytes shown and exactly one send is seen at the controlled host; a send that names another digest than the
/// kept bytes' (a changed note) is not made under the earlier yes.
#[test]
fn a_member_previews_a_report_and_an_owner_sends_it_the_bytes_that_leave_are_the_bytes_shown_and_one_send_is_seen() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    let shown = vault.read_bundle(Some(mia.key.clone()), kept.previewed.bundle);
    assert_eq!((shown.state, shown.digest.as_str(), shown.bytes.len() as u64), (DeliveryState::Previewed, kept.previewed.digest.as_str(), kept.previewed.bytes));
    assert!(shown.bytes.windows(NOTE.len()).any(|window| window == NOTE.as_bytes()), "the bytes shown carry the note's words");
    assert_eq!(vault.sends_seen(), 0, "a preview sends nothing");

    // A changed note is other bytes: a send that names their digest for this bundle is refused.
    let other = refused(vault.send(None, kept.previewed.bundle, &"0".repeat(66)));
    assert_eq!(other.word, words::DIGEST_MISMATCH, "{}", other.why);
    assert_eq!(vault.sends_seen(), 0);

    let answer = vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    assert!(matches!(&answer, CallAnswer::Done { receipt, .. } if receipt.end == ReceiptEnd::IntentWritten), "the Owner's own send is journalled: {answer:?}");
    let receipts = vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "exactly one send at the code host: {:?} {:?}", receipts.iter().map(|r| (r.verb.to_string(), r.end, r.word.clone())).collect::<Vec<_>>(), vault.service.seen().iter().map(|seen| (seen.method.clone(), seen.path.clone())).collect::<Vec<_>>());
    let (encoding, left) = vault.filed_bytes(0);
    assert_eq!((encoding.as_str(), &left), (shown.encoding.as_str(), &shown.bytes), "the bytes that left are the bytes shown");
    assert!(vault.service.seen().iter().all(|seen| seen.header("authorization") == Some("Bearer stand-in-token-0001")), "the maker's token is placed by the broker");
    assert!(receipts.iter().any(|r| r.verb == verbs::SEND_SETTLE && r.word == Some(words::SENT)), "the outcome's receipt ends in the pack's word: {receipts:?}");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);

    // A sent bundle is not sent again, by a send or by a retry.
    assert_eq!(refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest)).word, words::WRONG_STATE);
    assert_eq!(refused(vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, false)).word, words::WRONG_STATE);
    vault.ticks(4);
    assert_eq!(vault.sends_seen(), 1);
    // Close, reopen and tick: the same result, once.
    vault.reopen();
    vault.ticks(4);
    assert_eq!((vault.sends_seen(), vault.state_of(kept.previewed.bundle)), (1, DeliveryState::Sent));
}

/// A call that may be held names the row its request is made from: a member's send waits for the Owner's yes,
/// nothing leaves before it, and one yes sends the kept bytes once.
#[test]
fn a_members_send_waits_for_the_owners_yes_and_one_yes_sends_the_named_bundle_once() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    vault.give(Holder::person(mia.person), None, &[verbs::SEND], Reach::At(home()));
    let answer = vault.send(Some(mia.key.clone()), kept.previewed.bundle, &kept.previewed.digest);
    assert!(matches!(answer, CallAnswer::Held { .. }), "a member's send asks every time: {answer:?}");
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "one ask, the send's: {asks:?}");
    vault.ticks(3);
    assert_eq!(vault.sends_seen(), 0, "nothing leaves before the yes");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "one yes, one send");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);
}

/// Sentence 4: the maker's host answers nothing: the send is "uncertain" and is not sent again by itself; after
/// a close, a reopen and a tick there is still one send; `feedback.retry` by an Owner is a second act with its
/// own receipt.
#[test]
fn the_makers_host_answers_nothing_the_send_is_uncertain_and_is_not_sent_again_by_itself_and_a_retry_by_an_owner_is_a_second_act() {
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    vault.service.set(Mode::NeverAnswer);
    let first = vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    let CallAnswer::Done { receipt: first_receipt, .. } = first else { panic!("the Owner's send is journalled: {first:?}") };
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(vault.sends_seen(), 1, "one request reached the maker's host");
    assert!(receipts.iter().any(|r| r.verb == verbs::SEND_SETTLE && r.word == Some(words::UNCERTAIN)), "the outcome nobody could confirm ends in the pack's word: {receipts:?} {refusals:?}");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Uncertain);
    assert!(vault.open_asks().is_empty(), "nobody is asked to send it again");

    vault.reopen();
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "after a close, a reopen and the ticks there is still one send");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Uncertain);

    // A retry of an unknown outcome is the Owner's own, and he says so.
    let unsaid = refused(vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, false));
    assert_eq!(unsaid.word, words::WRONG_STATE, "{}", unsaid.why);
    vault.service.set(Mode::Answer);
    let second = vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, true);
    let CallAnswer::Done { receipt: second_receipt, .. } = second else { panic!("the Owner's retry is journalled: {second:?}") };
    assert_ne!(first_receipt.id, second_receipt.id, "the retry is a second act with its own receipt");
    assert_eq!(second_receipt.verb, verbs::RETRY);
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 2, "the retry is one more request");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);
}

/// The maker's host refuses with a client's status (410, its issues are switched off). The core tells the pack
/// "failed" and no status, and a client's status can be one that follows an accepted send (408, 409): the send
/// stays not known, no retry opens by itself, and the Owner's own retry that says so carries the same bytes.
#[test]
fn a_send_the_makers_host_refuses_stays_not_known_and_the_owners_own_retry_sends_the_same_bytes() {
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    vault.far.lock().expect("the code host").issues_disabled = true;
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    let receipts = vault.ticks(6);
    assert!(receipts.iter().any(|r| r.verb == verbs::SEND_SETTLE && r.word == Some(words::UNCERTAIN)), "{receipts:?}");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Uncertain);
    assert!(vault.open_asks().is_empty(), "nobody is asked to send it again");
    assert_eq!(refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest)).word, words::WRONG_STATE, "a send that ended is not sent again by a send");
    assert_eq!(refused(vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, false)).word, words::WRONG_STATE, "no retry opens on a refusal whose status the pack is not told");
    vault.far.lock().expect("the code host").issues_disabled = false;
    vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, true);
    vault.ticks(6);
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    assert_eq!(vault.filed_bytes(0).1, shown.bytes, "the retry carried the kept bytes");
}

/// Sentence 8, as far as the core lets it be tried: a note lands through `feedback.take` only while the inbox is
/// open; the answer holds an id and nothing else; a Member who reaches another place than the inbox's reads
/// nothing of what arrived, by the pack's list or by the core's own search, and the pack's list is no Member's
/// power at the inbox's own place; the pack holds no bound of bytes, and the flood keys refuse past their
/// numbers. NOT proved here: a caller with no Grant (need G16; the caller is the Owner). A Member of the inbox's
/// OWN place is the next test but one of this sentence (the arrived note is sealed).
#[test]
fn a_note_lands_through_take_its_answer_reads_nothing_a_member_does_not_read_what_arrived_and_the_flood_keys_refuse() {
    use core_gate::core_body::part_a::memory as memory_verbs;
    use core_pack_api::base::register::Name;
    let inbox = elsewhere;
    let mut vault = Vault::installed();
    let note = |text: &str| TakeArgs { note: Some(text.into()), category: Some("papercut".into()), bundle: None, encoding: None };
    let shut = refused(vault.owner_answer(verbs::TAKE, &note("the saffron lantern flickers"), inbox()));
    assert_eq!(shut.word, words::INBOX_SHUT, "{}", shut.why);
    for (key, value) in [(keys::INBOX_OPEN, Value::Bool(true)), (keys::INBOX_FLOOD_ALL, Value::Int(2))] {
        done(vault.set(None, key, value), &Name::new("setting.set"));
    }
    vault.ticks(1);
    let (output, _) = done(vault.owner_answer(verbs::TAKE, &note("the saffron lantern flickers"), inbox()), &verbs::TAKE);
    let taken: Taken = decode(&output);
    assert_eq!(output, postcard::to_allocvec(&taken).expect("plain data"), "the answer is one id and nothing of the vault");
    let arrived: Vec<ArrivedSeen> = vault.owner(verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert_eq!(arrived.len(), 1);
    assert_eq!((arrived[0].arrived, arrived[0].how, arrived[0].text.as_str(), arrived[0].category.as_deref()), (taken.arrived, ArrivedHow::Note, "the saffron lantern flickers", Some("papercut")));

    // The inbox is a place of its own. A Member of the home world reads nothing of it: not by the pack's list
    // (she holds no power at the inbox, and the list is no Member's power at home), not by the core's search.
    let query = memory_verbs::SearchQuery { words: Some("saffron".into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_RECORD], limit: 0 };
    let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &query, inbox());
    assert_eq!(found.len(), 1, "the Owner's search finds the note by its words at the inbox");
    let mia = vault.let_in("Mia", Some(home()));
    let hers: Vec<memory_verbs::SearchHit> = vault.done_by(Some(mia.key.clone()), memory_verbs::SEARCH, &query, home());
    assert!(hers.is_empty(), "a Member of another place finds nothing of what arrived");
    assert!(matches!(vault.call_as(&mia.key, verbs::ARRIVED_LIST, &ListArgs::default(), inbox()), CallAnswer::Refused { .. }), "she holds no power at the inbox");
    let not_hers = refused(vault.call_as(&mia.key, verbs::ARRIVED_LIST, &ListArgs::default(), home()));
    assert_eq!(not_hers.word.as_str(), "grant.missing_power", "the list is no Member's power: {}", not_hers.why);
    // A Member of the inbox's OWN place, who is no Admin: the pack's list is not hers.
    let ines = vault.let_in("Ines", Some(inbox()));
    let not_hers = refused(vault.call_as(&ines.key, verbs::ARRIVED_LIST, &ListArgs::default(), inbox()));
    assert_eq!(not_hers.word.as_str(), "grant.missing_power", "the list is no Member's power at the inbox either: {}", not_hers.why);

    // The pack holds no bound of bytes: a note longer than the old inbox took (128 KiB) lands. Then the hour's
    // number for everyone is met, and the flood key refuses.
    done(vault.owner_answer(verbs::TAKE, &note(&"x".repeat(128 * 1024 + 1)), inbox()), &verbs::TAKE);
    let flood = refused(vault.owner_answer(verbs::TAKE, &note("a third note"), inbox()));
    assert_eq!(flood.word, words::INBOX_FLOOD, "{}", flood.why);
}

/// The sender of the flood count is the act's proved caller, never a word of the input: one caller meets
/// `feedback.inbox.flood.per_sender` whatever its notes say, an input that names a sender (the form before this
/// rule) is not read and lands nothing, and another caller is counted for herself.
#[test]
fn one_caller_meets_the_flood_number_per_sender_and_an_input_that_names_a_sender_lands_nothing() {
    use core_pack_api::base::register::Name;
    #[derive(serde::Serialize)]
    struct NamingASender {
        note: Option<String>,
        category: Option<String>,
        bundle: Option<Vec<u8>>,
        encoding: Option<String>,
        sender: Option<[u8; 16]>,
    }
    let inbox = elsewhere;
    let mut vault = Vault::installed();
    for (key, value) in [(keys::INBOX_OPEN, Value::Bool(true)), (keys::INBOX_FLOOD_PER_SENDER, Value::Int(2))] {
        done(vault.set(None, key, value), &Name::new("setting.set"));
    }
    vault.ticks(1);
    let note = |text: &str| TakeArgs { note: Some(text.into()), category: None, bundle: None, encoding: None };
    done(vault.owner_answer(verbs::TAKE, &note("a first note"), inbox()), &verbs::TAKE);
    done(vault.owner_answer(verbs::TAKE, &note("a second note"), inbox()), &verbs::TAKE);
    let flood = refused(vault.owner_answer(verbs::TAKE, &note("a third note"), inbox()));
    assert_eq!(flood.word, words::INBOX_FLOOD, "{}", flood.why);
    let named = NamingASender { note: Some("a note that names its sender".into()), category: None, bundle: None, encoding: None, sender: Some([9; 16]) };
    let unread = refused(vault.owner_answer(verbs::TAKE, &named, inbox()));
    assert_eq!(unread.word, words::INPUT_UNREADABLE, "{}", unread.why);
    // Another caller, an Admin of the inbox's place, is another sender: her note lands.
    let ada = vault.let_in("Ada", None);
    vault.give(Holder::person(ada.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], Reach::At(inbox()));
    let hers = vault.call_as(&ada.key, verbs::TAKE, &note("a note of another caller"), inbox());
    assert!(matches!(hers, CallAnswer::Done { .. }), "another caller is counted for herself: {hers:?}");
    let arrived: Vec<ArrivedSeen> = vault.owner(verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert_eq!(arrived.len(), 3, "the refused notes landed nothing");
}

/// Sentence 9, the secret leaving: a Member cannot set one of the five risky keys and the Owner can; with
/// `feedback.send.plain_http` off a maker's address that is not encrypted gets no send.
#[test]
fn a_member_cannot_set_a_risky_key_the_owner_can_and_an_address_that_is_not_encrypted_gets_no_send() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    // She holds the power to set Settings, and sets a normal key of the pack: so the refusal below is the risky
    // mark's, not a missing power's.
    vault.give(Holder::person(mia.person), None, &[core_pack_api::base::register::Name::new("setting.set")], Reach::Vault);
    let normal = vault.set_signed(Some(mia.key.clone()), keys::INBOX_OPEN, Value::Bool(true));
    assert!(matches!(normal, CallAnswer::Done { .. }), "a Member with the power sets a normal key: {normal:?}");
    let answer = vault.set_signed(Some(mia.key.clone()), keys::SEND_PLAIN_HTTP, Value::Bool(true));
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "setting.risky_needs_owner"), "a Member does not set the risky key: {answer:?}");
    let kept = vault.with_a_preview(None);
    // The Owner binds the maker again at an address that is not encrypted.
    let plain: MakerMoved = vault.owner(verbs::MAKER_BIND, &MakerBind { maker: kept.maker, host: CODE_HOST.into(), path: ISSUES_PATH.into(), login: None, encrypted: false }, home());
    assert!(plain.bound);
    let frame = |bundle, digest: &str| {
        let mut frame = Vault::send_frame(&SendArgs { bundle, digest: digest.into() }, bundle);
        frame.recipients[0].address = format!("http://{CODE_HOST}{ISSUES_PATH}");
        frame
    };
    let not_encrypted = refused(vault.call(None, verbs::SEND, frame(kept.previewed.bundle, &kept.previewed.digest), home()));
    assert_eq!(not_encrypted.word, words::NOT_ENCRYPTED, "{}", not_encrypted.why);
    vault.ticks(3);
    assert_eq!(vault.sends_seen(), 0, "with the key off an address that is not encrypted gets no send");
    let set = vault.set(None, keys::SEND_PLAIN_HTTP, Value::Bool(true));
    assert!(matches!(set, CallAnswer::Done { .. }), "the Owner sets the risky key: {set:?}");
}

/// Rung 5: a person edits the digest of an interview and gives her own yes to one text; that text leaves once.
/// Nobody else reads her digest; a settled digest takes no new text; a close deletes one that was not settled.
#[test]
fn a_person_edits_an_interview_digest_and_her_yes_to_one_text_sends_that_text_once() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    const DIGEST_TEXT: &str = "The heron ledger helped on Monday; the marigold tally was wrong twice.";
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let noor = vault.let_in("Noor", Some(home()));
    let (hub, _) = vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\n");
    let maker = pack_maker_feedback::maker_of_hub(hub);
    vault.bind_maker(maker);
    let opened: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_OPEN, &InterviewOpen { maker }, home());
    assert_eq!(opened.state, InterviewState::Drafting);
    let draft: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_SUBMIT, &InterviewSubmit { interview: opened.interview, text: "a first wording".into() }, home());
    let edited: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_SUBMIT, &InterviewSubmit { interview: opened.interview, text: DIGEST_TEXT.into() }, home());
    assert_eq!((edited.interview, edited.state), (opened.interview, InterviewState::UserReview));
    assert_ne!(draft.digest, edited.digest, "another text is another digest");
    let seen: InterviewSeen = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_READ, &InterviewRef { interview: opened.interview }, home());
    assert_eq!((seen.text.as_str(), seen.digest.as_str(), seen.delivery), (DIGEST_TEXT, edited.digest.as_str(), None));
    let not_hers = refused(vault.call_as(&noor.key, verbs::INTERVIEW_READ, &InterviewRef { interview: opened.interview }, home()));
    assert_eq!(not_hers.word, words::NO_SUCH_INTERVIEW, "another member of the same world does not read her digest: {}", not_hers.why);
    // Nor by the core's own reads: her digest is written at the sealed band. She reads it by the pack's verb
    // (above), the Owner opens it, and another member of the same world is answered as for an entity that is
    // not there.
    {
        use core_gate::core_body::part_a::memory as memory_verbs;
        use core_pack_api::rows::memory::EntityId;
        // What a reader is answered by the core's read of the document and of the entity's row: the output of
        // each, none where the call is refused.
        let output = |answer: CallAnswer| if let CallAnswer::Done { output, .. } = answer { Some(output) } else { None };
        let said = |vault: &mut Vault, who: Option<&core_secret::KeyHandle>, entity: core_pack_api::base::fingerprint::Id| {
            let (document, row) = (EntityId(entity), RowKey::by_id(TABLE_ENTITY, entity));
            match who {
                Some(key) => (output(vault.call_as(key, memory_verbs::READ_DOCUMENT, &document, home())), output(vault.call_as(key, memory_verbs::READ_ROW, &row, home()))),
                None => (output(vault.owner_answer(memory_verbs::READ_DOCUMENT, &document, home())), output(vault.owner_answer(memory_verbs::READ_ROW, &row, home()))),
            }
        };
        let nowhere = pack_maker_feedback::maker_of_hub(opened.interview);
        let (theirs, absent) = (said(&mut vault, Some(&noor.key), opened.interview), said(&mut vault, Some(&noor.key), nowhere));
        assert_eq!(theirs, absent, "another member's reads of her digest answer as for an entity that is not there");
        let holds = |bytes: &Option<Vec<u8>>| bytes.as_ref().is_some_and(|bytes| bytes.windows(DIGEST_TEXT.len()).any(|window| window == DIGEST_TEXT.as_bytes()));
        assert!(!holds(&theirs.0), "the core's read of the document shows another member no word of her digest");
        assert!(holds(&said(&mut vault, None, opened.interview).0), "the Owner opens it");
    }

    // Her yes to the earlier wording is not a yes to this text.
    let key = RowKey::by_id(TABLE_ENTITY, opened.interview);
    // (A member's send is held before its body runs: the Owner's yes lets the body run, and the body refuses.)
    let earlier = vault.call(Some(mia.key.clone()), verbs::INTERVIEW_SETTLE, Vault::frame_naming(&InterviewSettle { interview: opened.interview, digest: draft.digest }, key.clone()), home());
    assert!(matches!(earlier, CallAnswer::Held { .. }), "{earlier:?}");
    let (_, refusals) = vault.confirm_every_open_ask();
    let (_, later) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().chain(&later).any(|refusal| refusal.word == words::DIGEST_MISMATCH), "the body refuses a yes to other text: {refusals:?} {later:?}");
    assert_eq!(vault.sends_seen(), 0, "nothing left under the yes to the earlier wording");
    assert!(vault.open_asks().is_empty(), "the refused act's ask is closed");
    let answer = vault.call(Some(mia.key.clone()), verbs::INTERVIEW_SETTLE, Vault::frame_naming(&InterviewSettle { interview: opened.interview, digest: edited.digest.clone() }, key), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "a member's send asks: {answer:?}");
    assert_eq!(vault.sends_seen(), 0, "nothing leaves before the yes");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "the digest left once");
    let filed = vault.filed(0);
    assert_eq!((filed["body"].as_str(), filed["title"].as_str()), (Some(DIGEST_TEXT), Some(format!("Interview digest {}", edited.digest).as_str())));
    let seen: InterviewSeen = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_READ, &InterviewRef { interview: opened.interview }, home());
    assert_eq!((seen.state, seen.delivery), (InterviewState::Settled, Some(DeliveryState::Sent)));
    let late = refused(vault.call_as(&mia.key, verbs::INTERVIEW_SUBMIT, &InterviewSubmit { interview: opened.interview, text: "other words".into() }, home()));
    assert_eq!(late.word, words::WRONG_STATE, "a settled digest takes no new text");

    // A close deletes an interview that was not settled: its words are in no stored row.
    let second: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_OPEN, &InterviewOpen { maker }, home());
    let _: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_SUBMIT, &InterviewSubmit { interview: second.interview, text: "the periwinkle gate squeaks".into() }, home());
    assert!(!vault.tables_holding(b"periwinkle gate").is_empty(), "the words sit in the vault before the close");
    vault.reopen();
    let _: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_CLOSE, &InterviewRef { interview: second.interview }, home());
    vault.ticks(2);
    let left = vault.tables_holding(b"periwinkle gate");
    assert!(left.is_empty(), "a closed interview leaves no word: {left:?}");
}

/// Sentence 7, for a report with words: the issue is erased between the ask and the yes. The send was held
/// before its body ran and named its record: the Owner's later yes sends nothing, and the bundle is gone.
#[test]
fn an_issue_erased_while_its_bundles_send_waits_for_the_yes_is_not_sent_by_a_later_yes() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    vault.give(Holder::person(mia.person), None, &[verbs::SEND], Reach::At(home()));
    let answer = vault.send(Some(mia.key.clone()), kept.previewed.bundle, &kept.previewed.digest);
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    assert_eq!(vault.open_asks().len(), 1);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, kept.issue), home());
    vault.ticks_and_refusals(6);
    let gone = refused(vault.call_as(&mia.key, verbs::BUNDLE_READ, &BundleRef { bundle: kept.previewed.bundle }, home()));
    assert_eq!(gone.word, words::NO_SUCH_BUNDLE, "the erase of the issue took the bundle");
    // The yes comes after the erase: the named record is gone, and nothing runs under the yes.
    vault.confirm_every_open_ask();
    vault.ticks_and_refusals(6);
    assert_eq!(vault.sends_seen(), 0, "nothing of an erased issue leaves");
    let left = vault.tables_holding(NOTE.as_bytes());
    assert!(left.is_empty(), "no stored row keeps the note's words: {left:?}");
}

/// A maker's own inbox is a host read from a row, known only at run time: its row of the request table is the
/// destination of the maker's kept login. With the maker's token the request leaves to the destination the
/// token's binding names: the kept bytes arrive as they are, and the inbox's answer proves the taking.
#[test]
fn a_send_to_a_makers_own_inbox_with_its_token_carries_the_kept_bytes_as_they_are() {
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    vault.bind_maker_at_its_inbox(kept.maker);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    let mut frame = Vault::send_frame(&SendArgs { bundle: kept.previewed.bundle, digest: kept.previewed.digest.clone() }, kept.previewed.bundle);
    frame.recipients[0].address = format!("https://{INBOX_HOST}{INBOX_PATH}");
    let answer = vault.call(None, verbs::SEND, frame, home());
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    let (receipts, refusals) = vault.ticks_and_refusals(6);
    let seen = vault.inbox.seen();
    assert_eq!(seen.len(), 1, "one request at the maker's inbox: {:?} {refusals:?}", receipts.iter().map(|r| (r.verb.to_string(), r.end, r.word.clone())).collect::<Vec<_>>());
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].header("content-type")), ("POST", INBOX_PATH, Some("application/msgpack")));
    assert_eq!(seen[0].body, shown.bytes, "the bytes that left are the bytes shown");
    assert_eq!(seen[0].header("authorization"), Some("Bearer stand-in-token-0001"));
    assert_eq!(vault.sends_seen(), 0, "nothing went to the code host");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);
}

/// Today's limit, need G19: without a token a request to a host no row of the request table names does not
/// leave. The send is refused at its call, nothing is journalled, and the bundle can still be sent once a token
/// is bound.
#[test]
fn today_a_send_without_a_token_to_a_host_no_row_names_is_refused_and_nothing_leaves() {
    let mut vault = Vault::installed();
    let kept = vault.with_a_preview(None);
    let bound: MakerMoved = vault.owner(verbs::MAKER_BIND, &MakerBind { maker: kept.maker, host: INBOX_HOST.into(), path: INBOX_PATH.into(), login: None, encrypted: true }, home());
    assert!(bound.bound);
    let mut frame = Vault::send_frame(&SendArgs { bundle: kept.previewed.bundle, digest: kept.previewed.digest.clone() }, kept.previewed.bundle);
    frame.recipients[0].address = format!("https://{INBOX_HOST}{INBOX_PATH}");
    let refusal = refused(vault.call(None, verbs::SEND, frame, home()));
    assert_eq!(refusal.word.as_str(), "gate.request_not_declared", "{}", refusal.why);
    vault.ticks_and_refusals(4);
    assert!(vault.inbox.seen().is_empty(), "nothing left");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Previewed, "the bundle waits as it was");
}

/// A report its reporter took back does not leave: the send reads the issue again, and a withdrawn one is
/// refused, whatever was previewed and approved before.
#[test]
fn a_report_its_reporter_withdrew_after_the_preview_is_not_sent() {
    use pack_self_heal::forms::{IssueMoved, IssueRef as HealIssueRef};
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    let _: IssueMoved = vault.done_by(Some(mia.key.clone()), pack_self_heal::verbs::ISSUE_CLOSE, &HealIssueRef { issue: kept.issue }, home());
    let withdrawn = refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest));
    assert_eq!(withdrawn.word, words::WRONG_STATE, "{}", withdrawn.why);
    let again = refused(vault.call_as(&mia.key, verbs::PREVIEW, &PreviewArgs { issue: kept.issue, category: "bug".into() }, home()));
    assert_eq!(again.word, words::WRONG_STATE, "a withdrawn report is not previewed again");
    vault.ticks(4);
    assert_eq!(vault.sends_seen(), 0, "nothing of a withdrawn report leaves");
}

/// The filter: with a tagger bound to the tag slot (the real `model-routing` pack, an offer that is not paid),
/// a preview's bytes carry each recognised name as its label, in the note and in the proposed fix; the preview
/// says `Filtered`; what is sent is what was shown. Without a tagger a preview says `NotFiltered` and shows the
/// bytes as written (every other test of this file).
#[test]
fn with_a_tagger_bound_a_preview_is_filtered_and_the_filtered_bytes_are_what_leaves() {
    let holds = |bytes: &[u8], words: &str| bytes.windows(words.len()).any(|window| window == words.as_bytes());
    let mut vault = Vault::installed_with_a_tagger();
    let kept = vault.with_a_preview(None);
    assert_eq!(kept.previewed.filter, FilterState::Filtered);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    assert_eq!(shown.filter, FilterState::Filtered);
    assert!(holds(&shown.bytes, "miscounts the [org] herons at dusk"), "the recognised name in the note is its label");
    assert!(holds(&shown.bytes, "the tally skips the [place] shore") && holds(&shown.bytes, "count the [place] shore before the reeds"), "the proposed fix is filtered too");
    assert!(!holds(&shown.bytes, "quillfeather") && !holds(&shown.bytes, "zanzibar"), "no recognised name is in the bytes");
    let asked = vault.rows_of::<u64>(&crate::tagger::CALLS);
    assert_eq!(asked.len(), 3, "one request for each free text: the note, the problem, the fix");
    vault.reopen();
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1);
    assert_eq!(vault.filed_bytes(0).1, shown.bytes, "what left is the filtered bytes that were shown");
}

/// A filter that answers out of shape stops nothing and filters nothing: the preview says `NotFiltered` and
/// shows every text as written (no text is half filtered), and the send still needs its yes to those bytes.
#[test]
fn a_recognisers_answer_out_of_shape_leaves_the_whole_bundle_as_written_and_the_preview_says_so() {
    let holds = |bytes: &[u8], words: &str| bytes.windows(words.len()).any(|window| window == words.as_bytes());
    let mut vault = Vault::installed_with_a_tagger();
    let note = format!("{NOTE} ({})", crate::tagger::OUT_OF_SHAPE);
    let kept = vault.with_a_preview_of(None, &note);
    assert_eq!(kept.previewed.filter, FilterState::NotFiltered);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    assert!(holds(&shown.bytes, "quillfeather herons") && holds(&shown.bytes, "the zanzibar shore"), "no text is half filtered: the fix stays as written too");
    assert!(!holds(&shown.bytes, "[place]") && !holds(&shown.bytes, "[org]"));
}

/// A Member's preview is filtered as the Owner's is: the hub's verbs run inside her act under her own powers
/// and the pack's.
#[test]
fn a_members_preview_is_filtered_under_her_own_powers() {
    let mut vault = Vault::installed_with_a_tagger();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    assert_eq!(kept.previewed.filter, FilterState::Filtered);
}

/// A preview by a caller the vault holds first (an agent): nothing is kept and the tagger is asked nothing
/// before a person's yes; the preview then waits on each of the filter's calls of the hub, which are another
/// pack's acts and ask for themselves, and ends filtered. (Today that is four yeses for a report of three free
/// texts: one for the preview and one for each call of `model.tag`. The number is not pinned: it is the cover
/// of one yes, which is the Gate's and the hub's to change.)
#[test]
fn an_agents_preview_is_held_first_waits_on_the_filters_calls_and_is_filtered_after_the_yeses() {
    use core_pack_api::base::register::Name;
    let mut vault = Vault::installed_with_a_tagger();
    let (hub, hash) = vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\nCount the herons.\n");
    let maker = pack_maker_feedback::maker_of_hub(hub);
    vault.bind_maker(maker);
    let issue = vault.report(None, &hash, NOTE);
    let scout = vault.let_in_agent("Scout", None);
    let powers = [verbs::PREVIEW, verbs::BUNDLE_READ, Name::new("heal.issues.list"), Name::new("hubs.origin"), Name::new("model.tag"), Name::new("model.bind"), Name::new("model.attempt.free"), Name::new("memory.read")];
    vault.give(Holder::person(scout.person), None, &powers, Reach::At(home()));
    let answer = vault.call_as(&scout.key, verbs::PREVIEW, &PreviewArgs { issue, category: "bug".into() }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "an agent's write is held for a person: {answer:?}");
    vault.ticks_and_refusals(3);
    let kept: Vec<SentSeen> = vault.owner(verbs::SENT_LIST, &ListArgs::default(), home());
    assert!(kept.is_empty(), "nothing is kept before the yes");
    assert!(vault.rows_of::<u64>(&crate::tagger::CALLS).is_empty(), "the tagger is asked nothing before the yes");
    vault.reopen();
    let mut yeses = 0;
    for _ in 0..8 {
        let open = vault.open_asks().len();
        if open == 0 {
            break;
        }
        yeses += open;
        vault.confirm_every_open_ask();
        vault.ticks_and_refusals(4);
    }
    assert!(yeses >= 1 && vault.open_asks().is_empty(), "every ask was answered: {yeses}");
    let kept: Vec<SentSeen> = vault.owner(verbs::SENT_LIST, &ListArgs::default(), home());
    assert_eq!(kept.len(), 1, "the preview kept one bundle after {yeses} yes(es)");
    assert_eq!(vault.read_bundle(None, kept[0].row).filter, FilterState::Filtered, "the waiting preview ended filtered");
    assert_eq!(vault.rows_of::<u64>(&crate::tagger::CALLS).len(), 3, "one request for each free text, each once");
}

/// The old rule of the send's outcome (old `crates/oneiron-server/src/feedback_delivery.rs`, `outcome`): a
/// server's failure can follow an accepted send. The code host files the issue and its gateway answers 502: the
/// send is "uncertain", nobody is asked to send it again, and an Admin's retry sends nothing (a second issue at
/// the maker would be a second send of the same words).
#[test]
fn a_bad_gateway_answer_leaves_the_send_uncertain_and_an_admins_retry_sends_nothing() {
    let mut vault = Vault::installed();
    let ada = vault.let_in_an_admin("Ada");
    let kept = vault.with_a_preview(None);
    vault.far.lock().expect("the code host").bad_gateway_after_filing = true;
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(vault.far.lock().expect("the code host").filed.len(), 1, "the code host filed the issue before its gateway failed");
    assert!(receipts.iter().any(|r| r.verb == verbs::SEND_SETTLE && r.word == Some(words::UNCERTAIN)), "a server's failure proves no non-delivery: {receipts:?} {refusals:?}");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Uncertain);
    assert!(vault.open_asks().is_empty(), "nobody is asked to send it again");
    vault.far.lock().expect("the code host").bad_gateway_after_filing = false;

    // An Admin's retry, with or without the word that the outcome is unknown: her send is held first, and after
    // the Owner's yes the body refuses it. Nothing leaves a second time.
    for (outcome_unknown, word) in [(false, words::WRONG_STATE), (true, words::RETRY_NOT_PROVED)] {
        let answer = vault.retry(Some(ada.key.clone()), kept.previewed.bundle, &kept.previewed.digest, outcome_unknown);
        let mut refusals: Vec<_> = match answer {
            CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
            CallAnswer::Refused { refusal, .. } => vec![refusal],
            other => panic!("an Admin's retry of an unknown outcome is not done: {other:?}"),
        };
        refusals.extend(vault.ticks_and_refusals(6).1);
        assert!(refusals.iter().any(|refusal| refusal.word == word), "the retry is refused with the pack's word {word}: {refusals:?}");
        assert_eq!((vault.sends_seen(), vault.state_of(kept.previewed.bundle)), (1, DeliveryState::Uncertain), "nothing is sent twice");
    }
}

/// A 404 from the code host (the repository is not there): the pack is told "failed" and no status, so it
/// cannot prove a non-delivery. The send stays not known; an Admin's retry sends nothing; the Owner's own
/// retry that says so is the person's word that sends it.
#[test]
fn a_not_found_answer_stays_not_known_an_admins_retry_sends_nothing_and_the_owners_own_retry_sends_it() {
    let mut vault = Vault::installed();
    let ada = vault.let_in_an_admin("Ada");
    let kept = vault.with_a_preview(None);
    vault.far.lock().expect("the code host").repository_not_found = true;
    vault.send(None, kept.previewed.bundle, &kept.previewed.digest);
    let receipts = vault.ticks(6);
    assert!(receipts.iter().any(|r| r.verb == verbs::SEND_SETTLE && r.word == Some(words::UNCERTAIN)), "{receipts:?}");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Uncertain);
    vault.far.lock().expect("the code host").repository_not_found = false;
    let answer = vault.retry(Some(ada.key.clone()), kept.previewed.bundle, &kept.previewed.digest, false);
    let mut refusals: Vec<_> = match answer {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
        CallAnswer::Refused { refusal, .. } => vec![refusal],
        other => panic!("an Admin's retry of a send that is not known is not done: {other:?}"),
    };
    refusals.extend(vault.ticks_and_refusals(6).1);
    assert!(refusals.iter().any(|refusal| refusal.word == words::WRONG_STATE), "{refusals:?}");
    assert!(vault.far.lock().expect("the code host").filed.is_empty(), "the Admin's retry filed nothing");
    vault.retry(None, kept.previewed.bundle, &kept.previewed.digest, true);
    vault.ticks(6);
    assert_eq!(vault.far.lock().expect("the code host").filed.len(), 1, "the Owner's own retry filed the one issue");
    assert_eq!(vault.state_of(kept.previewed.bundle), DeliveryState::Sent);
}

/// Sentence 1, "a changed note asks again": a member's send waits for the yes and the note of its issue is
/// changed meanwhile. The yes sends nothing; the kept bytes of the earlier note are not sent by anyone; a new
/// preview keeps other bytes, and its send asks again.
#[test]
fn a_note_changed_while_its_send_waits_is_not_sent_by_the_yes_and_its_new_preview_asks_again() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    vault.give(Holder::person(mia.person), None, &[verbs::SEND], Reach::At(home()));
    let answer = vault.send(Some(mia.key.clone()), kept.previewed.bundle, &kept.previewed.digest);
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    vault.change_the_note(kept.issue, "At dawn too. ");
    let (_, mut refusals) = vault.confirm_every_open_ask();
    refusals.extend(vault.ticks_and_refusals(6).1);
    assert_eq!(vault.sends_seen(), 0, "the yes given to the earlier note sends nothing: {refusals:?}");
    // The kept bytes are the earlier note's: nobody sends them, the Owner neither.
    let stale = refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest));
    assert_eq!(stale.word, words::NOTE_CHANGED, "{}", stale.why);
    // The changed note is previewed again: other bytes, another digest, and its send asks again.
    let again: Previewed = vault.done_by(Some(mia.key.clone()), verbs::PREVIEW, &PreviewArgs { issue: kept.issue, category: "bug".into() }, home());
    assert_ne!((again.bundle, &again.digest), (kept.previewed.bundle, &kept.previewed.digest), "a changed note is other bytes");
    let answer = vault.send(Some(mia.key.clone()), again.bundle, &again.digest);
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send of the changed note asks again: {answer:?}");
    vault.ticks(3);
    assert_eq!(vault.sends_seen(), 0, "the earlier yes covers nothing of it");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1, "one yes to the changed note, one send");
    let left = vault.filed_bytes(0).1;
    assert!(left.windows(12).any(|window| window == b"At dawn too."), "what left carries the note as it stands");
}

/// Sentence 8, the clause "a Member who is no Admin does not read `feedback.arrived`": an arrived note is
/// written at the sealed band, where only the Owner stands. A Member of the inbox's OWN place finds nothing of
/// it by the core's search and nothing by the pack's verbs, even when she is given the list's power; the Owner
/// reads it. AN ADMIN OF THE INBOX'S PLACE READS NOTHING OF A STRANGER'S NOTE EITHER until the core has a reader
/// rule for a record kind (request MAKER-N5): her list answers only a note she handed in herself.
#[test]
fn an_arrived_note_is_sealed_a_member_of_the_inboxs_place_finds_nothing_of_it_and_the_owner_reads_it() {
    use core_gate::core_body::part_a::memory as memory_verbs;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::roles::ADMIN;
    let inbox = elsewhere;
    let mut vault = Vault::installed();
    done(vault.set(None, keys::INBOX_OPEN, Value::Bool(true)), &Name::new("setting.set"));
    vault.ticks(1);
    let note = TakeArgs { note: Some("the saffron lantern flickers".into()), category: Some("papercut".into()), bundle: None, encoding: None };
    let (output, _) = done(vault.owner_answer(verbs::TAKE, &note, inbox()), &verbs::TAKE);
    let taken: Taken = decode(&output);
    let query = memory_verbs::SearchQuery { words: Some("saffron".into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_RECORD], limit: 0 };

    // A Member of the inbox's own place: the core's search, the pack's list and the pack's read of a kept row.
    let ines = vault.let_in("Ines", Some(inbox()));
    let hers: Vec<memory_verbs::SearchHit> = vault.done_by(Some(ines.key.clone()), memory_verbs::SEARCH, &query, inbox());
    assert!(hers.is_empty(), "a Member of the inbox's own place finds nothing of what arrived: {} hit(s)", hers.len());
    let not_hers = refused(vault.call_as(&ines.key, verbs::ARRIVED_LIST, &ListArgs::default(), inbox()));
    assert_eq!(not_hers.word.as_str(), "grant.missing_power", "the list is no Member's power: {}", not_hers.why);
    let no_row = refused(vault.call_as(&ines.key, verbs::BUNDLE_READ, &BundleRef { bundle: taken.arrived }, inbox()));
    assert_eq!(no_row.word, words::NO_SUCH_BUNDLE, "the read of a kept bundle shows her no arrived note: {}", no_row.why);
    // Given the list's power by the Owner, she is still answered nothing she cannot read.
    vault.give(Holder::person(ines.person), None, &[verbs::ARRIVED_LIST], Reach::At(inbox()));
    let listed: Vec<ArrivedSeen> = vault.done_by(Some(ines.key.clone()), verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert!(listed.is_empty(), "the pack's list answers a reader nothing the core does not show her: {listed:?}");

    // An Admin of the inbox's place holds the list's power by the pack's preset, and reads nothing either.
    let ada = vault.let_in("Ada", None);
    vault.give(Holder::person(ada.person), Some(ADMIN), &[], Reach::At(inbox()));
    let listed: Vec<ArrivedSeen> = vault.done_by(Some(ada.key.clone()), verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert!(listed.is_empty(), "an Admin's list answers no row and no word until MAKER-N5: {listed:?}");
    let found: Vec<memory_verbs::SearchHit> = vault.done_by(Some(ada.key.clone()), memory_verbs::SEARCH, &query, inbox());
    assert!(found.is_empty(), "an Admin's search finds nothing of what arrived until MAKER-N5");
    // A note an Admin hands in herself is sealed like every other. Memory shows a writer the row she wrote, so
    // she reads back her own hand-in (words she held already) and still nothing of a stranger's.
    let own = TakeArgs { note: Some("the cobalt weathervane sticks".into()), category: None, bundle: None, encoding: None };
    let landed = vault.call_as(&ada.key, verbs::TAKE, &own, inbox());
    assert!(matches!(landed, CallAnswer::Done { .. }), "an Admin's hand-in lands: {landed:?}");
    let listed: Vec<ArrivedSeen> = vault.done_by(Some(ada.key.clone()), verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert_eq!(listed.iter().map(|seen| seen.text.as_str()).collect::<Vec<_>>(), ["the cobalt weathervane sticks"], "her own hand-in and no stranger's note");
    let still_nothing: Vec<ArrivedSeen> = vault.done_by(Some(ines.key.clone()), verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert!(still_nothing.is_empty(), "the Member reads nothing of the Admin's hand-in either: {still_nothing:?}");

    // The Owner reads both, by the pack's list and by the core's search.
    let arrived: Vec<ArrivedSeen> = vault.owner(verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert_eq!(arrived.len(), 2, "the Owner reads what arrived: {arrived:?}");
    assert!(arrived.iter().any(|seen| seen.arrived == taken.arrived && seen.text == "the saffron lantern flickers"));
    let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &query, inbox());
    assert_eq!(found.len(), 1, "the Owner's search finds the note by its words");
}

/// The request table's row at the destination of a maker's kept login covers any POST to the bound host, so
/// the binding is where the code host is held to its one shape: a maker bound at the code host is bound to
/// `/repos/{owner}/{repo}/issues` and to no other path there, however the host is spelled; the refusal writes
/// nothing. A maker's own host takes any plain path.
#[test]
fn a_binding_at_the_code_host_to_another_path_than_a_repositorys_issues_is_refused_and_writes_nothing() {
    let mut vault = Vault::installed();
    let (hub, _) = vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\n");
    let maker = pack_maker_feedback::maker_of_hub(hub);
    let bind = |host: &str, path: &str| MakerBind { maker, host: host.into(), path: path.into(), login: None, encrypted: true };
    for (host, path) in [(CODE_HOST, "/user/repos"), (CODE_HOST, "/repos/acme/issues"), (CODE_HOST, "/repos/acme/skills/issues/1/comments"), (CODE_HOST, "/orgs/acme/skills/issues"), ("API.GitHub.com", "/user/repos"), ("API.GitHub.com", "/repos/a/b/issues"), ("api.github.com:443", "/user/repos")] {
        let no = refused(vault.owner_answer(verbs::MAKER_BIND, &bind(host, path), home()));
        assert_eq!(no.word, words::BAD_ADDRESS, "{host}{path}: {}", no.why);
    }
    let nothing = refused(vault.owner_answer(verbs::MAKER_UNBIND, &MakerRef { maker }, home()));
    assert_eq!(nothing.word, words::MAKER_NOT_BOUND, "a refused binding wrote nothing: {}", nothing.why);
    let taken: MakerMoved = vault.owner(verbs::MAKER_BIND, &bind(CODE_HOST, "/repos/a/b/issues"), home());
    assert!(taken.bound, "the path of a repository's issues is taken");
    let own: MakerMoved = vault.owner(verbs::MAKER_BIND, &bind(INBOX_HOST, "/user/repos"), home());
    assert!(own.bound, "a maker's own host takes any plain path");
}

/// A sealed digest is still sent again: the code host refuses the first send (its issues are switched off), the
/// send stays not known, and the Owner's own retry that says so sends the digest's text once.
#[test]
fn a_sealed_digest_whose_send_stayed_not_known_is_sent_by_the_owners_own_retry() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    const TEXT: &str = "the tamarind gate sticks on cold mornings";
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let (hub, _) = vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\n");
    let maker = pack_maker_feedback::maker_of_hub(hub);
    vault.bind_maker(maker);
    let opened: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_OPEN, &InterviewOpen { maker }, home());
    let edited: InterviewMoved = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_SUBMIT, &InterviewSubmit { interview: opened.interview, text: TEXT.into() }, home());
    let key = RowKey::by_id(TABLE_ENTITY, opened.interview);
    vault.far.lock().expect("the code host").issues_disabled = true;
    let held = vault.call(Some(mia.key.clone()), verbs::INTERVIEW_SETTLE, Vault::frame_naming(&InterviewSettle { interview: opened.interview, digest: edited.digest.clone() }, key.clone()), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "a member's send asks: {held:?}");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    let seen: InterviewSeen = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_READ, &InterviewRef { interview: opened.interview }, home());
    assert_eq!(seen.delivery, Some(DeliveryState::Uncertain), "the refused send stays not known");
    vault.far.lock().expect("the code host").issues_disabled = false;
    let again = vault.call(None, verbs::RETRY, Vault::frame_naming(&RetryArgs { bundle: opened.interview, digest: edited.digest.clone(), outcome_unknown: true }, key), home());
    assert!(matches!(again, CallAnswer::Done { .. }), "the Owner's own retry is journalled: {again:?}");
    vault.ticks(6);
    let seen: InterviewSeen = vault.done_by(Some(mia.key.clone()), verbs::INTERVIEW_READ, &InterviewRef { interview: opened.interview }, home());
    assert_eq!(seen.delivery, Some(DeliveryState::Sent));
    assert_eq!(vault.filed(0)["body"].as_str(), Some(TEXT), "the retry carried the sealed digest's text");
}
