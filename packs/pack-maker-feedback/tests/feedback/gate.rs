//! The sentences of the pack's gate, through the base host against a code host on this machine's loopback. One
//! test per sentence that can pass on the core as it is, named as the sentence; every act goes through open,
//! call and tick: no Grant is given by hand to the pack and no hold is lifted by hand.

use crate::harness::*;
use core_gate::types::{CallAnswer};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_grant::Reach;
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{keys, verbs, words};
use proofs_host::Mode;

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
    let query = memory_verbs::SearchQuery {
        words: Some("saffron".into()),
        vector: None,
        tables: vec![core_pack_api::rows::memory::TABLE_RECORD],
        limit: 0,
        inside: Vec::new(),
    };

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

/// With nothing set an inbox takes every note, however many one sender hands in within the hour. A count the Owner
/// sets binds at once, with the hour's notes counted: a note past it is refused, the refusal names the key, and it
/// lands nowhere.
#[test]
fn an_inbox_takes_every_note_of_the_hour_until_the_owner_sets_a_count() {
    let inbox = elsewhere;
    let mut vault = Vault::installed();
    done(
        vault.set(None, keys::INBOX_OPEN, Value::Bool(true)),
        &keys::INBOX_OPEN,
    );
    let note = |n: i64| TakeArgs {
        note: Some(format!("the saffron lantern flickers, {n}")),
        category: None,
        bundle: None,
        encoding: None,
    };
    for n in 0..21 {
        let _: Taken = vault.owner(verbs::TAKE, &note(n), inbox());
    }
    for key in [keys::INBOX_FLOOD_PER_SENDER, keys::INBOX_FLOOD_ALL] {
        done(vault.set(None, key.clone(), Value::Int(21)), &key);
        let shed = refused(vault.owner_answer(verbs::TAKE, &note(21), inbox()));
        assert!(
            shed.word == words::INBOX_FLOOD && shed.why.contains(key.as_str()),
            "{shed:?}"
        );
        done(vault.set(None, key.clone(), Value::Int(22)), &key);
    }
    let _: Taken = vault.owner(verbs::TAKE, &note(21), inbox());
    let arrived: Vec<ArrivedSeen> = vault.owner(verbs::ARRIVED_LIST, &ListArgs::default(), inbox());
    assert_eq!(arrived.len(), 22, "every note but the two that were shed");
}

// Guards: an unusable recogniser answer must not mark unfiltered bytes as filtered.
#[test]
fn a_recogniser_answer_out_of_shape_leaves_the_bundle_as_written_and_not_filtered() {
    let holds = |bytes: &[u8], words: &str| bytes.windows(words.len()).any(|window| window == words.as_bytes());
    let mut vault = Vault::installed_with_a_tagger();
    let note = format!("{NOTE} ({})", crate::tagger::UNREADABLE);
    let kept = vault.with_a_preview_of(None, &note);
    assert_eq!(kept.previewed.filter, FilterState::NotFiltered);
    let shown = vault.read_bundle(None, kept.previewed.bundle);
    assert!(holds(&shown.bytes, "quillfeather herons") && holds(&shown.bytes, "the zanzibar shore"), "no text is half filtered: the bundle stays as written");
    assert!(!holds(&shown.bytes, "[place]") && !holds(&shown.bytes, "[org]"));
}

// Changed report words must stop the frozen preview bytes from leaving.
#[test]
fn the_notes_of_a_previewed_report_changed_since_the_preview_are_not_sent() {
    let mut vault = Vault::installed();
    let mia = vault.let_in("Mia", Some(home()));
    let kept = vault.with_a_preview(Some(mia.key.clone()));
    vault.change_the_note(kept.issue, "At dawn too. ");
    let stale = refused(vault.send(None, kept.previewed.bundle, &kept.previewed.digest));
    assert_eq!(stale.word, words::NOTE_CHANGED, "{}", stale.why);
    vault.ticks(3);
    assert_eq!(vault.sends_seen(), 0, "the changed note's earlier bytes never leave");
}
