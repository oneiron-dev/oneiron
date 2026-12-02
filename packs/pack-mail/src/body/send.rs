//! Draft, send and the outcome of a send.
//!
//! A draft is a record for each revision (its words, its subject and its recipients), so an approval covers exact
//! words and an erase of the record takes all of them. A send names its recipients in the
//! frame, is bound to its envelope (the outgoing row at the version that was approved, every recipient, the
//! account's login, the attachments) and leaves as an effect outside: nothing is sent while the body runs. The
//! outcome is heard at the entry only the core calls, which proposes the outgoing row's settlement. A send whose
//! outcome nobody could confirm is not sent again by the pack: the Gate looks it up, and after that a person decides.

use super::{MailBody, account_row, done, outgoing_key, with_login, write_context};
use crate::forms::{AttachedFile, CalendarMethod, CalendarPart, DraftArgs, DraftOutput, DraftParts, DraftView, OutgoingRef, OutgoingRow, OutgoingState, SendArgs, SendOutput};
use crate::parse::{self, AddressHeaders, DraftToRender, PartBounds, PartRefusal};
use crate::wire::gmail;
use crate::{keys, kinds, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordBody, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, FarAnswer, OutcomeTold, OutsideOutcome, PortCall, Recipient, RecipientRole};
use std::collections::BTreeMap;

/// The outgoing row inside the call's place; a row out of reach is answered exactly as one that is not there.
fn outgoing(cx: &ActContext, view: &dyn View, id: Id) -> Result<(Row, OutgoingRow), Refusal> {
    let row = view.get(&outgoing_key(id)).filter(|row| row.kind == kinds::OUTGOING && row.place.is_inside(&cx.place));
    row.and_then(|row| row.read::<OutgoingRow>().map(|read| (row, read))).ok_or_else(|| Refusal::new(words::NO_SUCH_OUTGOING, "no outgoing message with that id is shown here"))
}

fn record_of(view: &dyn View, core: &dyn CoreCalls, record: Id) -> Option<RecordBody> {
    core.memory().read_row(view, &record_key(RecordId(record)))?.read()
}

fn draft_not_shown() -> Refusal {
    Refusal::new(words::NO_SUCH_OUTGOING, "the outgoing message's draft is not shown here")
}

/// The fields of a draft revision's record that name its recipients, one address a line.
const ROLES: [(&str, RecipientRole); 3] = [("to", RecipientRole::To), ("cc", RecipientRole::Cc), ("bcc", RecipientRole::Bcc)];

/// The recipients a draft revision names.
fn recipients_of(draft: &RecordBody) -> Vec<Recipient> {
    let named = |(field, role): &(&str, RecipientRole)| draft.fields.get(*field).map(|v| v.lines().map(|address| Recipient { role: *role, address: address.to_string() }).collect::<Vec<_>>());
    ROLES.iter().filter_map(named).flatten().collect()
}

/// `mail.draft.put`: a new outgoing message, or the next revision of one that has not left. Each revision is a
/// record of its own. A reply with no recipient named goes to whom the answered message says a reply goes.
pub(super) fn draft_put(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DraftArgs) -> Result<Answer, Refusal> {
    let (_, account) = account_row(cx, view, args.account)?;
    let id = args.outgoing.unwrap_or_else(|| Id::of(purposes::OUTGOING, &[&cx.act.to_stored()]));
    let (expected, revision) = match args.outgoing {
        None => (Expected::Absent, 1),
        Some(id) => {
            let (stored, old) = outgoing(cx, view, id)?;
            // A send that failed did not happen: a new revision makes it a draft again, and its send is a new act.
            if !matches!(old.state, OutgoingState::Drafted | OutgoingState::Discarded | OutgoingState::Failed) {
                return Err(Refusal::new(words::WRONG_STATE, "this outgoing message has left, or may have: it takes no new revision"));
            }
            (Expected::Version(stored.version()), old.revision + 1)
        }
    };
    let mut recipients = Vec::new();
    for recipient in &args.recipients {
        let address = parse::normal_address(&recipient.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "a recipient's address does not read as a mail address"))?;
        recipients.push(Recipient { role: recipient.role, address });
    }
    if let (true, Some(answered)) = (recipients.is_empty(), args.answers.and_then(|record| record_of(view, core, record))) {
        let list = |name: &str| answered.fields.get(name).map(|v| v.lines().map(str::to_string).collect()).unwrap_or_default();
        let headers = AddressHeaders { from: list("from"), reply_to: list("reply_to"), to: list("to"), cc: list("cc") };
        let most = body.number(cx, &keys::REPLY_MAX_RECIPIENTS) as usize;
        // Every record the pack lands keeps To and Cc as the message names them (`fetch::fields_of`), so the lists
        // are retained; the entry refuses a reply to all of a record that kept none.
        recipients = parse::reply_recipients_retained(&headers, true, &[account.address.clone()], false, &[], most).map_err(|why| Refusal::new(words::NO_RECIPIENT, format!("the reply's recipients are not read from the answered message: {why:?}")))?;
    }
    let mut fields = BTreeMap::from([("subject".to_string(), args.subject), ("revision".to_string(), revision.to_string())]);
    for (field, role) in ROLES {
        let addresses: Vec<&str> = recipients.iter().filter(|r| r.role == role).map(|r| r.address.as_str()).collect();
        if !addresses.is_empty() {
            fields.insert(field.to_string(), addresses.join("\n"));
        }
    }
    let origin = Id::of(purposes::DRAFT, &[&id.to_stored(), &revision.to_be_bytes()]).to_stored().to_vec();
    let new = NewRecord { place: cx.place, text: args.text, fields, source: Source::Generated, level: level::PRIVATE, written_from: Vec::new(), origin };
    let (RecordId(draft), put) = core.memory().put_record(view, body.kind(&kinds::DRAFT), &write_context(cx, WriterClass::Agent), new)?;
    let row = OutgoingRow { account: args.account, login: account.login, revision, draft, answers: args.answers, state: OutgoingState::Drafted, sent_under: None, message_id: None, provider_id: None, provider_thread: None, failed_with: None, settled_at: None };
    let key = outgoing_key(id);
    done(&DraftOutput { outgoing: id, revision }, put.expect(key.clone(), expected).put(Draft::of(key, kinds::OUTGOING, cx.place, &row)))
}

/// The fields of a draft revision's record that hold its parts: the calendar's method and its text, the count of
/// the files, and each file's name, type and bytes. Bytes are written in base64. They are fields of the record
/// that holds the words, so the version an approval names covers them and an erase of the record takes them.
fn part_fields(fields: &mut BTreeMap<String, String>, parts: &DraftParts) {
    fields.retain(|name, _| !name.starts_with("calendar_") && !name.starts_with("attachment"));
    if let Some(calendar) = &parts.calendar {
        fields.insert("calendar_method".into(), calendar.method.wire().into());
        fields.insert("calendar_text".into(), parse::base64_url(&calendar.text));
    }
    if !parts.attachments.is_empty() {
        fields.insert("attachments".into(), parts.attachments.len().to_string());
    }
    for (n, file) in parts.attachments.iter().enumerate() {
        fields.insert(format!("attachment_{n}_name"), file.name.clone());
        fields.insert(format!("attachment_{n}_type"), file.media_type.clone());
        fields.insert(format!("attachment_{n}_bytes"), parse::base64_url(&file.bytes));
    }
}

/// The parts a draft revision's record holds. `None`: a field of them does not read (no part is ever dropped).
fn parts_of(draft: &RecordBody) -> Option<(Option<CalendarPart>, Vec<AttachedFile>)> {
    let field = |name: &str| draft.fields.get(name);
    let calendar = match field("calendar_method") {
        None => None,
        Some(method) => Some(CalendarPart { method: CalendarMethod::of_wire(method)?, text: parse::base64_bytes(field("calendar_text")?)? }),
    };
    let count: usize = field("attachments").map_or(Some(0), |count| count.parse().ok())?;
    let file = |n: usize| Some(AttachedFile { name: field(&format!("attachment_{n}_name"))?.clone(), media_type: field(&format!("attachment_{n}_type"))?.clone(), bytes: parse::base64_bytes(field(&format!("attachment_{n}_bytes"))?)? });
    Some((calendar, (0..count).map(file).collect::<Option<Vec<_>>>()?))
}

fn parts_unreadable() -> Refusal {
    Refusal::new(words::MESSAGE_UNREADABLE, "the parts of the draft do not read: put them again")
}

/// `mail.draft.put_parts`: the next revision of a draft that has not left, with the words of the revision named
/// and exactly the parts handed in. Every ceiling and rule of a part refuses before anything is written. It is a
/// revision like any other: the outgoing row and the record change, so an approval of the earlier one sends nothing.
pub(super) fn draft_put_parts(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DraftParts) -> Result<Answer, Refusal> {
    parse::check_parts(args.calendar.as_ref(), &args.attachments, &PartBounds::DEFAULT).map_err(|refused| {
        let word = match refused {
            PartRefusal::TooManyAttachments => words::TOO_MANY_ATTACHMENTS,
            PartRefusal::PartTooLarge => words::PART_TOO_LARGE,
            PartRefusal::PartsTooLarge => words::PARTS_TOO_LARGE,
            PartRefusal::BadFileName => words::BAD_FILE_NAME,
            PartRefusal::BadMediaType => words::BAD_MEDIA_TYPE,
            PartRefusal::BadCalendarText => words::BAD_CALENDAR_TEXT,
        };
        Refusal::new(word, refused.why())
    })?;
    let (stored, old) = outgoing(cx, view, args.outgoing)?;
    if !matches!(old.state, OutgoingState::Drafted | OutgoingState::Discarded | OutgoingState::Failed) {
        return Err(Refusal::new(words::WRONG_STATE, "this outgoing message has left, or may have: it takes no new revision"));
    }
    if old.revision != args.revision {
        return Err(Refusal::new(words::DRAFT_CHANGED, "this outgoing message has another revision than the one named: read it again"));
    }
    let (_, account) = account_row(cx, view, old.account)?;
    let current = record_of(view, core, old.draft).ok_or_else(draft_not_shown)?;
    let revision = old.revision + 1;
    let mut fields = current.fields;
    fields.insert("revision".to_string(), revision.to_string());
    part_fields(&mut fields, &args);
    let origin = Id::of(purposes::DRAFT, &[&args.outgoing.to_stored(), &revision.to_be_bytes()]).to_stored().to_vec();
    let new = NewRecord { place: cx.place, text: current.text, fields, source: Source::Generated, level: level::PRIVATE, written_from: Vec::new(), origin };
    let (RecordId(draft), put) = core.memory().put_record(view, body.kind(&kinds::DRAFT), &write_context(cx, WriterClass::Agent), new)?;
    let row = OutgoingRow { account: old.account, login: account.login, revision, draft, answers: old.answers, state: OutgoingState::Drafted, sent_under: None, message_id: None, provider_id: None, provider_thread: None, failed_with: None, settled_at: None };
    let key = outgoing_key(args.outgoing);
    done(&DraftOutput { outgoing: args.outgoing, revision }, put.expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::OUTGOING, cx.place, &row)))
}

/// `mail.draft.read_parts`: the parts of the current revision.
pub(super) fn draft_read_parts(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OutgoingRef) -> Result<Answer, Refusal> {
    let (_, row) = outgoing(cx, view, args.outgoing)?;
    let draft = record_of(view, core, row.draft).ok_or_else(draft_not_shown)?;
    let (calendar, attachments) = parts_of(&draft).ok_or_else(parts_unreadable)?;
    done(&DraftParts { outgoing: args.outgoing, revision: row.revision, calendar, attachments }, Batch::new())
}

fn view_of(view: &dyn View, core: &dyn CoreCalls, id: Id, stored: &Row, row: &OutgoingRow) -> Result<DraftView, Refusal> {
    let record = core.memory().read_row(view, &record_key(RecordId(row.draft))).ok_or_else(draft_not_shown)?;
    let draft: RecordBody = record.read().ok_or_else(draft_not_shown)?;
    let subject = draft.fields.get("subject").cloned().unwrap_or_default();
    Ok(DraftView { outgoing: id, version: stored.version(), revision: row.revision, draft: row.draft, draft_version: record.version(), state: row.state, recipients: recipients_of(&draft), subject, text: draft.text, message_id: row.message_id.clone(), provider_id: row.provider_id.clone() })
}

/// `mail.draft.read`: the outgoing message as it stands, with the version of its row that a send names.
pub(super) fn draft_read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OutgoingRef) -> Result<Answer, Refusal> {
    let (stored, row) = outgoing(cx, view, args.outgoing)?;
    done(&view_of(view, core, args.outgoing, &stored, &row)?, Batch::new())
}

/// `mail.draft.discard`: a draft that has not left is set aside; `mail.draft.put` takes it up again. It answers
/// ids only: a write's answer is kept by the Gate, and a kept answer must hold no word of a draft.
pub(super) fn draft_discard(cx: &ActContext, view: &dyn View, args: OutgoingRef) -> Result<Answer, Refusal> {
    let (stored, mut row) = outgoing(cx, view, args.outgoing)?;
    if row.state != OutgoingState::Drafted {
        return Err(Refusal::new(words::WRONG_STATE, "only a draft that has not left is discarded"));
    }
    row.state = OutgoingState::Discarded;
    let key = outgoing_key(args.outgoing);
    done(&DraftOutput { outgoing: args.outgoing, revision: row.revision }, Batch::new().expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::OUTGOING, stored.place, &row)))
}

/// `mail.message.send`: the current revision leaves to the outgoing row's recipients, from its account. The
/// Message-ID is drawn from the act's id and the revision, so the same act always carries the same one.
///
/// What was approved is two versions the caller names, never versions found now. The outgoing row's: the body
/// refuses, at the call and again at a resume, a row that another act wrote since (a new revision, a discard).
/// The draft record's: the envelope is bound to the record that holds the words, so the Gate refuses a record
/// that changed or is gone, at admission and again before the request leaves, and an erase of the record drops
/// what the send's intent kept and stops a send that has not left.
pub(super) fn send(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SendArgs) -> Result<Answer, Refusal> {
    let (stored, mut row) = outgoing(cx, view, args.outgoing)?;
    if row.state != OutgoingState::Drafted {
        return Err(Refusal::new(words::WRONG_STATE, "this outgoing message is not a draft: a message that left is not sent again"));
    }
    if stored.version() != args.version {
        return Err(Refusal::new(words::DRAFT_CHANGED, "this outgoing message changed since the version the send names: it is not sent under that approval"));
    }
    let (_, account) = account_row(cx, view, row.account)?;
    if !account.connected {
        return Err(Refusal::new(words::NOT_CONNECTED, "the account this message leaves from is not connected"));
    }
    // What was approved is the account as it was when the revision was drafted, at the call and at a resume.
    if account.login != row.login {
        return Err(Refusal::new(words::ACCOUNT_CHANGED, "the account's kept login is another than the one this revision was drafted under: draft it again"));
    }
    // Nothing leaves under an account's name from another person's mailbox: the profile is read at every send, at
    // the call and again when an approved send is taken up, because a login can be rotated under the same handle.
    super::fetch::own_mailbox(core, row.account, &account)?;
    let draft = record_of(view, core, row.draft).ok_or_else(draft_not_shown)?;
    let recipients = recipients_of(&draft);
    if recipients.is_empty() {
        return Err(Refusal::new(words::NO_RECIPIENT, "the draft names no recipient"));
    }
    // A reply leaves with the message it answers: its headers and its thread are read from that message now, so a
    // reply whose message is gone is refused, never sent as a new thread.
    let gone = || Refusal::new(words::ANSWERED_MESSAGE_GONE, "the message this reply answers is not there any more");
    let answered = row.answers.map(|record| record_of(view, core, record).ok_or_else(gone)).transpose()?;
    let field = |name: &str| answered.as_ref().and_then(|a| a.fields.get(name)).cloned();
    let bounds = body.send_bounds(cx);
    let in_reply_to = field("message_id");
    let parents: Vec<String> = field("references").iter().flat_map(|r| r.split(' ')).map(str::to_string).collect();
    let thread = field("thread").and_then(|key| key.strip_prefix("service:").map(str::to_string));
    let message_id = parse::message_id_for_revision(&cx.act.to_stored(), &row.revision.to_be_bytes(), &account.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "the account's address does not read as a mail address"))?;
    let subject = draft.fields.get("subject").map(String::as_str).unwrap_or_default();
    let render = DraftToRender { from: &account.address, recipients: &recipients, subject, text: &draft.text, message_id: &message_id, in_reply_to: in_reply_to.as_deref(), references: &parents, at: cx.at };
    let (calendar, files) = parts_of(&draft).ok_or_else(parts_unreadable)?;
    let raw = parse::draft_bytes_with_parts(&render, calendar.as_ref(), &files, &bounds).map_err(|why| Refusal::new(words::MESSAGE_UNREADABLE, format!("the draft does not render as mail: {why}")))?;
    let key = outgoing_key(args.outgoing);
    let envelope = BoundEnvelope { row: record_key(RecordId(row.draft)), revision: args.draft_version, recipients, account: row.account, attachments: Vec::new() };
    // The send carries its look-up (the search of the sent mail for this Message-ID): the Gate asks it, with the
    // send's login, when nobody heard the send's answer.
    let request = with_login(gmail::send(&raw, thread.as_deref(), &message_id), row.account, &account);
    let journalled = core.call_port(&PortCall::new(ports::SERVICE, ports::SEND), &request.encode(), Some(&envelope)).journalled()?;
    row.state = OutgoingState::Sending;
    row.sent_under = Some((journalled.act, journalled.number));
    row.message_id = Some(message_id.clone());
    done(&SendOutput { outgoing: args.outgoing, message_id }, Batch::new().expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::OUTGOING, stored.place, &row)))
}

/// `mail.message.outcome`: the core tells how a send ended; the entry proposes the outgoing row's settlement and
/// keeps what mail needs later of the far side's answer (its id of the message and of the thread). An outcome
/// nobody could confirm, or a "sent" whose answer names no message, settles the row as "not confirmed": the pack
/// never sends it again.
pub(super) fn outcome(cx: &ActContext, view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
    let sending = view.scan(&kinds::TABLE_OUTGOING, b"").into_iter().find_map(|(key, stored)| {
        let row = stored.read::<OutgoingRow>().filter(|row| row.sent_under == Some((told.act, told.request)))?;
        Some((Id::from_stored(&key)?, stored, row))
    });
    let Some((id, stored, mut row)) = sending else { return Ok(Answer::default()) };
    if row.state != OutgoingState::Sending {
        return Ok(Answer::default());
    }
    match told.outcome {
        OutsideOutcome::Sent { answer } => {
            // "Sent" is written only when the answer proves it: the service's name of the message, from its answer
            // to the send or from the match a look-up found. A success that names no message settles as not
            // confirmed, with its word.
            let named = FarAnswer::read(&answer).and_then(|answer| gmail::read_sent(&answer).or_else(|| gmail::read_found_sent(&answer)));
            match named {
                Some(sent) => (row.state, row.provider_id, row.provider_thread) = (OutgoingState::Sent, Some(sent.id), sent.thread),
                None => (row.state, row.failed_with) = (OutgoingState::NotConfirmed, Some(words::SENT_NOT_PROVED)),
            }
        }
        OutsideOutcome::Failed { word } => (row.state, row.failed_with) = (OutgoingState::Failed, Some(word)),
        OutsideOutcome::NotConfirmed => row.state = OutgoingState::NotConfirmed,
    }
    row.settled_at = Some(cx.at);
    let key = outgoing_key(id);
    Ok(Answer { batch: Batch::new().expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::OUTGOING, stored.place, &row)), ..Answer::default() })
}
