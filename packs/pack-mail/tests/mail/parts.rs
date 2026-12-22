//! The parts of a draft (a calendar part, attachments) through the Gate and the base host, against the same
//! controlled mail service: what the far side gets, what an approval covers, the ceilings at the door, the erase.

use core_gate::types::CallAnswer;
use core_secret::broker::Placement;
use crate::harness::*;
use pack_mail::forms::{AttachedFile, CalendarMethod, CalendarPart, DraftOutput, DraftParts, DraftView, OutgoingRef, OutgoingState};
use pack_mail::parse::{MimeMessage, ParseBounds};
use pack_mail::{verbs};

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
