//! The parts of a draft (a calendar part, attachments) through the Gate and the base host, against the same
//! controlled mail service: what the far side gets, what an approval covers, the ceilings at the door, the erase.

use core_gate::types::CallAnswer;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_secret::broker::Placement;
use crate::harness::*;
use pack_mail::forms::{AttachedFile, CalendarMethod, CalendarPart, DraftOutput, DraftParts, DraftView, FileShown, OutgoingRef, OutgoingState};
use pack_mail::parse::{MimeMessage, ParseBounds};
use pack_mail::{verbs, words};

const INVITE: &[u8] = b"BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nSUMMARY:Heron count \xc3\xa0 la rive\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

/// A vault with the pack installed and the account connected.
fn connected() -> Vault {
    let mut vault = Vault::open(Mailbox::with(&[]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    vault
}

/// The invitation and these files, for the next revision of `draft`.
fn parts(draft: &DraftView, files: &[(&str, &str, &[u8])]) -> DraftParts {
    let attachments = files.iter().map(|(name, kind, bytes)| AttachedFile { name: (*name).into(), media_type: (*kind).into(), bytes: bytes.to_vec(), written_from: Vec::new() }).collect();
    DraftParts { outgoing: draft.outgoing, revision: draft.revision, calendar: Some(CalendarPart { method: CalendarMethod::Request, text: INVITE.to_vec(), written_from: Vec::new() }), attachments }
}

#[test]
fn a_send_with_parts_reaches_the_far_side_as_one_message_with_its_invitation_and_its_files() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday at the lake", "The invitation is attached.");
    let files: [(&str, &str, &[u8]); 2] = [("map.pdf", "application/pdf", b"%PDF-1.7 \x00\xff the map"), ("r\u{e9}sum\u{e9} \"final\".txt", "text/plain", b"line one\nline two\n")];
    let handed = parts(&draft, &files);
    let put: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    assert_eq!(put.revision, 2, "the parts are a revision of their own");
    let read: DraftParts = vault.owner(verbs::DRAFT_READ_PARTS, &OutgoingRef { outgoing: draft.outgoing }, home());
    assert_eq!(read, DraftParts { revision: 2, ..handed.clone() }, "a read shows the parts an approval covers");
    let current = vault.read_draft(draft.outgoing);
    assert_eq!((current.text.as_str(), current.subject.as_str(), &current.recipients), ("The invitation is attached.", "Sunday at the lake", &draft.recipients), "the words stay");
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (1, 1), "exactly one message at the far side");
    let raw = vault.far.lock().expect("the mailbox").sent[0].clone();
    let message = MimeMessage::parse(&raw, &ParseBounds::DEFAULT);
    let body = message.body();
    assert_eq!(body.plain, vec!["The invitation is attached.".to_owned()]);
    assert_eq!(message.calendar(), Some(("REQUEST".to_owned(), INVITE.to_vec())), "the calendar text arrives byte for byte, with its method");
    let got: Vec<(String, String, Vec<u8>)> = body.attachments.iter().map(|a| (a.name.clone(), a.content_type.clone(), message.part_bytes(&a.part_id).unwrap_or_default())).collect();
    let want: Vec<(String, String, Vec<u8>)> = files.iter().map(|(name, kind, bytes)| (name.to_string(), kind.to_string(), bytes.to_vec())).collect();
    assert_eq!(got, want, "each file arrives with its name, its type and its bytes");
    assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Sent);
}

#[test]
fn a_part_changed_after_the_approval_stops_the_send() {
    let mut vault = connected();
    let mia = vault.let_in("Mia", Some(home()));
    let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday at the lake", "The map is attached.");
    let _: DraftOutput = vault.done_by(Some(mia), verbs::DRAFT_PUT_PARTS, &parts(&draft, &[("map.pdf", "application/pdf", b"the map")]), home());
    let approved = vault.read_draft(draft.outgoing);
    assert!(matches!(vault.send(Some(mia), &approved), CallAnswer::Held { .. }), "a member's send asks");
    let other = DraftParts { revision: approved.revision, ..parts(&draft, &[("map.pdf", "application/pdf", b"another map")]) };
    let changed: DraftOutput = vault.done_by(Some(mia), verbs::DRAFT_PUT_PARTS, &other, home());
    assert_eq!(changed.revision, 3, "a change of a part is a new revision");
    vault.answer_the_one_open_ask();
    let (_, refused) = vault.ticks_and_refusals(8);
    assert_eq!(vault.sends_seen(), 0, "the approval covered the earlier part: nothing leaves under it");
    assert!(refused.iter().any(|refusal| refusal.word == words::DRAFT_CHANGED), "the resumed send is refused: {refused:?}");
}

#[test]
fn a_part_past_a_ceiling_or_a_rule_is_refused_by_its_word_before_a_row_is_written() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let nine: Vec<(&str, &str, &[u8])> = vec![("a.txt", "text/plain", b"x".as_slice()); 9];
    let cases = [
        (parts(&draft, &nine), words::TOO_MANY_ATTACHMENTS),
        (parts(&draft, &[("a\r\nBcc: evil@example.org", "text/plain", b"x")]), words::BAD_FILE_NAME),
        (parts(&draft, &[("a.txt", "text/plain; name=x", b"x")]), words::BAD_MEDIA_TYPE),
        (DraftParts { calendar: Some(CalendarPart { method: CalendarMethod::Cancel, text: Vec::new(), written_from: Vec::new() }), ..parts(&draft, &[]) }, words::BAD_CALENDAR_TEXT),
    ];
    for (handed, word) in cases {
        let refusal = refused(vault.owner_answer(verbs::DRAFT_PUT_PARTS, &handed, home()));
        assert_eq!(refusal.word, word, "{}", refusal.why);
    }
    let stale = refused(vault.owner_answer(verbs::DRAFT_PUT_PARTS, &DraftParts { revision: 7, ..parts(&draft, &[]) }, home()));
    assert_eq!(stale.word, words::DRAFT_CHANGED, "a revision that is not the current one is refused: {}", stale.why);
    let after = vault.read_draft(draft.outgoing);
    assert_eq!((after.revision, after.version, after.draft_version), (draft.revision, draft.version, draft.draft_version), "no row was written");
}

/// A draft's parts stand ONCE, whatever the count of its revisions: the same file through three revisions is in
/// one row of one table, and the erase of the draft (its outgoing row) takes that row, so no table holds the bytes.
#[test]
fn a_drafts_parts_stand_once_through_its_revisions_and_its_erase_takes_them() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let file = b"the keel plan, in confidence";
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &parts(&draft, &[("plan.txt", "text/plain", file)]), home());
    for text in ["Until Sunday, then.", "Until Sunday, at nine."] {
        let _ = vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday", text);
    }
    assert_eq!(vault.read_draft(draft.outgoing).revision, 4, "three revisions carry the file");
    assert_eq!(vault.tables_holding(file), ["mail.draft_parts (mail.draft_parts)"], "the file stands once, in the parts' one row");
    vault.reopen();
    // The erase reaches the parts with the pack's body off: it is the core's, from the declaration.
    vault.switch_the_pack_off();
    vault.erase_confirmed(&core_pack_api::rows::store::RowKey::by_id(pack_mail::kinds::TABLE_OUTGOING, draft.outgoing));
    vault.ticks_and_refusals(6);
    let holding = vault.tables_holding(file);
    assert!(holding.is_empty(), "rows that still hold an erased part: {holding:?}");
}

/// A put of new words carries the parts forward: the far side gets the new words AND the parts.
#[test]
fn a_put_of_new_words_after_the_parts_sends_the_new_words_with_the_parts() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday at the lake", "Draft words.");
    let handed = parts(&draft, &[("map.pdf", "application/pdf", b"the map")]);
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    let current = vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday at the lake", "The new words.");
    assert_eq!(current.revision, 3);
    let shown = vec![FileShown { name: "map.pdf".into(), media_type: "application/pdf".into(), size: 7 }];
    assert_eq!((current.calendar_method, current.files.clone()), (Some(CalendarMethod::Request), shown), "what an approver reads names the parts");
    let read: DraftParts = vault.owner(verbs::DRAFT_READ_PARTS, &OutgoingRef { outgoing: draft.outgoing }, home());
    assert_eq!((read.calendar, read.attachments), (handed.calendar, handed.attachments), "the new revision names the same parts");
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    let raw = vault.far.lock().expect("the mailbox").sent[0].clone();
    let message = MimeMessage::parse(&raw, &ParseBounds::DEFAULT);
    assert_eq!(message.body().plain, vec!["The new words.".to_owned()]);
    assert_eq!(message.calendar(), Some(("REQUEST".to_owned(), INVITE.to_vec())), "the invitation went with the new words");
    assert_eq!(message.body().attachments.len(), 1, "and the file");
}

/// A put of parts takes a Drafted and a Failed draft; a Discarded one is taken up again by a put of words only.
#[test]
fn a_put_of_parts_takes_a_drafted_and_a_failed_draft_and_refuses_a_discarded_one() {
    let mut vault = connected();
    let drafted = vault.draft(None, None, "bob@example.org", "One", "One.");
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &parts(&drafted, &[]), home());
    let discarded = vault.draft(None, None, "bob@example.org", "Two", "Two.");
    let _: DraftOutput = vault.owner(verbs::DRAFT_DISCARD, &OutgoingRef { outgoing: discarded.outgoing }, home());
    let set_aside = vault.read_draft(discarded.outgoing);
    assert_eq!(set_aside.state, OutgoingState::Discarded);
    let refusal = refused(vault.owner_answer(verbs::DRAFT_PUT_PARTS, &parts(&set_aside, &[]), home()));
    assert_eq!(refusal.word, words::WRONG_STATE, "{}", refusal.why);
    assert_eq!(vault.read_draft(discarded.outgoing).revision, set_aside.revision, "no revision was written");
    vault.far.lock().expect("the mailbox").refuses_sends = true;
    let failing = vault.draft(None, None, "bob@example.org", "Three", "Three.");
    assert!(matches!(vault.send(None, &failing), CallAnswer::Done { .. }));
    vault.ticks_and_refusals(6);
    let failed = vault.read_draft(failing.outgoing);
    assert_eq!(failed.state, OutgoingState::Failed);
    let put: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &parts(&failed, &[]), home());
    assert_eq!((put.revision, vault.read_draft(failing.outgoing).state), (failed.revision + 1, OutgoingState::Drafted));
}

/// A file written from a row of the vault goes with that row: the erase of the message it was made from takes the
/// draft's parts and the revision that carries them (as the old send path ended a draft whose source was erased),
/// and the draft's send is refused; it never leaves WITH the file.
#[test]
fn the_erase_of_the_row_a_file_was_written_from_stops_the_send() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", "From: ann@example.org\r\nTo: me@example.org\r\nSubject: The keel plan\r\nMessage-ID: <k1@example.org>\r\nDate: Mon, 30 Nov 2026 10:00:00 +0000\r\n\r\nKeel plan inside.\r\n")]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let source = vault.find("keel").remove(0).message.message;
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "The plan is attached.");
    let file = b"the keel plan, copied from the message";
    let mut handed = DraftParts { calendar: None, ..parts(&draft, &[("plan.txt", "text/plain", file)]) };
    handed.attachments[0].written_from = vec![record_key(RecordId(source))];
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    let current = vault.read_draft(draft.outgoing);
    assert_eq!(vault.tables_holding(file), ["mail.draft_parts (mail.draft_parts)"], "the copy stands in the parts' row");
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(source)));
    vault.ticks_and_refusals(6);
    assert!(vault.tables_holding(file).is_empty(), "the copy went with its source");
    vault.reopen();
    let refusal = refused(vault.send(None, &current));
    assert_eq!(refusal.word, words::NO_SUCH_OUTGOING, "the revision went with the source: {}", refusal.why);
    vault.ticks(4);
    assert_eq!(vault.sends_seen(), 0, "the draft never leaves with a file whose source was erased");
}

/// The same after the send is journalled and before it leaves: the erase of the file's source between the
/// journal and the tick stops the send; it never leaves WITH the file.
#[test]
fn the_erase_of_a_files_source_after_the_journal_stops_the_send() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", "From: ann@example.org\r\nTo: me@example.org\r\nSubject: The keel plan\r\nMessage-ID: <k1@example.org>\r\nDate: Mon, 30 Nov 2026 10:00:00 +0000\r\n\r\nKeel plan inside.\r\n")]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let source = vault.find("keel").remove(0).message.message;
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "The plan is attached.");
    let mut handed = DraftParts { calendar: None, ..parts(&draft, &[("plan.txt", "text/plain", b"the keel plan, copied from the message")]) };
    handed.attachments[0].written_from = vec![record_key(RecordId(source))];
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    let current = vault.read_draft(draft.outgoing);
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.erase_confirmed(&record_key(RecordId(source)));
    vault.ticks_and_refusals(8);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (0, 0), "nothing reaches the service");
}

/// `mail.draft.put` reads the bytes it read before a draft could carry parts: its form did not change. The bytes
/// below are the arguments of one put as the form writes them, recorded; handed to the door as they are, they make
/// that draft, with no part.
#[test]
fn the_recorded_bytes_of_a_draft_put_still_read_as_the_same_draft() {
    use core_pack_api::{Recipient, RecipientRole};
    use pack_mail::forms::DraftArgs;
    const RECORDED: &str = "0021019271ab7587b3cca345ee5c223ffd5740b791638c47a24366566b383859300da801000f626f62406578616d706c652e6f72670653756e6461790d556e74696c2053756e6461792e00";
    let args = DraftArgs { outgoing: None, account: Vault::account(), recipients: vec![Recipient { role: RecipientRole::To, address: "bob@example.org".into() }], subject: "Sunday".into(), text: "Until Sunday.".into(), answers: None };
    assert_eq!(core_pack_api::base::hex::encode(&postcard::to_allocvec(&args).expect("plain data")), RECORDED);
    let recorded = core_pack_api::base::hex::decode_vec(RECORDED).expect("hex");
    assert_eq!(postcard::from_bytes::<DraftArgs>(&recorded).ok(), Some(args.clone()));
    let mut vault = connected();
    let (answer, _) = done(vault.call(None, verbs::DRAFT_PUT, core_pack_api::ActInput { args: recorded, ..core_pack_api::ActInput::default() }, home()), &verbs::DRAFT_PUT);
    let put: DraftOutput = postcard::from_bytes(&answer).expect("the answer's form");
    let read = vault.read_draft(put.outgoing);
    assert_eq!((read.subject.as_str(), read.text.as_str(), &read.recipients, read.revision), ("Sunday", "Until Sunday.", &args.recipients, 1));
    assert_eq!((read.calendar_method, read.files.len()), (None, 0), "a put of before carries no part");
}

/// The ceilings are ones the door, Memory and the one request carry: parts past the bytes of one part or of all
/// parts are refused at the door by their words, and two files of exactly the most one part holds (together the
/// most one draft holds) are drafted, sent and arrive whole.
#[test]
fn files_at_the_ceilings_are_sent_whole_and_one_byte_more_is_refused_at_the_door() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "The plans are attached.");
    let most = pack_mail::parse::PartBounds::DEFAULT.part;
    let full: Vec<u8> = (0..most).map(|n| (n % 251) as u8).collect();
    let over: Vec<u8> = vec![7; most + 1];
    let kind = "application/octet-stream";
    for (files, word) in [(vec![("a.bin", kind, over.as_slice())], words::PART_TOO_LARGE), (vec![("a.bin", kind, full.as_slice()); 3], words::PARTS_TOO_LARGE)] {
        let refusal = refused(vault.owner_answer(verbs::DRAFT_PUT_PARTS, &DraftParts { calendar: None, ..parts(&draft, &files) }, home()));
        assert_eq!(refusal.word, word, "{}", refusal.why);
    }
    let handed = DraftParts { calendar: None, ..parts(&draft, &[("a.bin", kind, &full), ("b.bin", kind, &full)]) };
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    let current = vault.read_draft(draft.outgoing);
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    assert_eq!(vault.far.lock().expect("the mailbox").sent.len(), 1, "one message at the far side");
    let raw = vault.far.lock().expect("the mailbox").sent[0].clone();
    let message = MimeMessage::parse(&raw, &ParseBounds::DEFAULT);
    let arrived: Vec<Vec<u8>> = message.body().attachments.iter().map(|a| message.part_bytes(&a.part_id).unwrap_or_default()).collect();
    assert!(arrived == [full.clone(), full], "both files arrive byte for byte");
}

/// A vault with the pack installed, the account connected and one message fetched: the row a file is copied from.
fn with_a_source() -> (Vault, core_pack_api::base::fingerprint::Id) {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", "From: ann@example.org\r\nTo: me@example.org\r\nSubject: The keel plan\r\nMessage-ID: <k1@example.org>\r\nDate: Mon, 30 Nov 2026 10:00:00 +0000\r\n\r\nKeel plan inside.\r\n")]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let source = vault.find("keel").remove(0).message.message;
    (vault, source)
}

/// The keys of the parts' rows that stand, read from the store itself.
fn parts_rows(vault: &mut Vault) -> Vec<core_pack_api::rows::store::RowKey> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_mail::kinds::TABLE_DRAFT_PARTS).map(|(key, _)| key).collect()
}

/// The files of the one message at the far side: name, type and bytes.
fn files_sent(vault: &Vault) -> Vec<(String, String, Vec<u8>)> {
    let sent = vault.far.lock().expect("the mailbox").sent.clone();
    assert_eq!(sent.len(), 1, "exactly one message at the far side");
    let message = MimeMessage::parse(&sent[0], &ParseBounds::DEFAULT);
    message.body().attachments.iter().map(|a| (a.name.clone(), a.content_type.clone(), message.part_bytes(&a.part_id).unwrap_or_default())).collect()
}

/// The parts of a revision hang on that revision's record: the erase of the draft's CURRENT revision record takes
/// its parts' row, and no table holds a byte of its file.
#[test]
fn the_erase_of_a_drafts_current_revision_record_takes_its_parts() {
    let mut vault = connected();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let file = b"the keel plan, for the current revision";
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &parts(&draft, &[("plan.txt", "text/plain", file)]), home());
    let current = vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday", "Until Sunday, at nine.");
    assert_eq!((current.revision, current.files.len()), (3, 1), "the put of words carried the file");
    assert_eq!(vault.tables_holding(file), ["mail.draft_parts (mail.draft_parts)"], "the file stands once, in a parts' row");
    assert_eq!(parts_rows(&mut vault).len(), 1, "one parts' row stands: the current revision's");
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(current.draft)));
    vault.ticks_and_refusals(6);
    assert_eq!(parts_rows(&mut vault), Vec::new(), "no parts' row stands");
    let holding = vault.tables_holding(file);
    assert!(holding.is_empty(), "rows that still hold the file: {holding:?}");
}

/// The erase of a part's source takes the parts that hold it; the draft then takes new words and new parts, at a
/// key of their own revision, and sends them.
#[test]
fn after_the_erase_of_a_parts_source_the_draft_takes_parts_again() {
    let (mut vault, source) = with_a_source();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "The plan is attached.");
    let mut handed = DraftParts { calendar: None, ..parts(&draft, &[("plan.txt", "text/plain", b"the keel plan, copied from the message")]) };
    handed.attachments[0].written_from = vec![record_key(RecordId(source))];
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &handed, home());
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(source)));
    vault.ticks_and_refusals(6);
    vault.reopen();
    let words = vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday", "The plan follows, drawn again.");
    assert_eq!((words.revision, words.files.len()), (3, 0), "the erased part is not carried on");
    let drawn = b"the plan, drawn again";
    let put: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &DraftParts { calendar: None, ..parts(&words, &[("plan.txt", "text/plain", drawn)]) }, home());
    assert_eq!(put.revision, 4, "the draft takes parts again");
    let current = vault.read_draft(draft.outgoing);
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    assert_eq!(files_sent(&vault), vec![("plan.txt".to_owned(), "text/plain".to_owned(), drawn.to_vec())], "the new file leaves");
}

/// The erase of a REPLACED file's source takes the revision that held that file and leaves the current parts,
/// which are shown and sent as they stand.
#[test]
fn the_erase_of_a_replaced_files_source_leaves_the_current_parts_and_their_send() {
    let (mut vault, source) = with_a_source();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "The plan is attached.");
    let copied = b"the keel plan, copied from the message";
    let mut first = DraftParts { calendar: None, ..parts(&draft, &[("plan.txt", "text/plain", copied)]) };
    first.attachments[0].written_from = vec![record_key(RecordId(source))];
    let put: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &first, home());
    let own = b"a plan of my own";
    let _: DraftOutput = vault.owner(verbs::DRAFT_PUT_PARTS, &DraftParts { calendar: None, revision: put.revision, ..parts(&draft, &[("own.txt", "text/plain", own)]) }, home());
    assert!(vault.tables_holding(copied).is_empty(), "the replaced file's bytes stand nowhere");
    assert_eq!(vault.tables_holding(own), ["mail.draft_parts (mail.draft_parts)"], "the current file stands once");
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(source)));
    vault.ticks_and_refusals(6);
    vault.reopen();
    let current = vault.read_draft(draft.outgoing);
    assert_eq!(current.files, vec![FileShown { name: "own.txt".into(), media_type: "text/plain".into(), size: own.len() as u64 }], "the current parts stand");
    assert!(matches!(vault.send(None, &current), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.ticks(6);
    assert_eq!(files_sent(&vault), vec![("own.txt".to_owned(), "text/plain".to_owned(), own.to_vec())], "the current file leaves");
}
