//! Draft, send and the outcome of a send.
//!
//! A draft is a record for each revision (its words, its subject and its recipients), so an approval covers exact
//! words and an erase of the record takes all of them. Its parts (a calendar part, files) stand in a row of that
//! revision, written in the batch of its record and FROM it, and the record names them by their hash: a new
//! revision moves them to a row of its own and deletes the earlier one, so a file's bytes stand once. A send
//! names its recipients in the frame, is bound to its envelope (the outgoing row at the version that was
//! approved, every recipient, the account's login, the attachments) and leaves as an effect outside: nothing is sent while the body runs. The
//! outcome is heard at the entry only the core calls, which proposes the outgoing row's settlement. A send whose
//! outcome nobody could confirm is not sent again by the pack: the Gate looks it up, and after that a person decides.

use super::{MailBody, account_key, account_row, done, outgoing_key, with_login, write_context};
use crate::forms::{DraftArgs, DraftOutput, DraftParts, DraftView, FileShown, OutgoingRef, OutgoingRow, OutgoingState, PartsRow, SendArgs, SendOutput};
use crate::parse::{self, AddressHeaders, DraftToRender, PartBounds, PartRefusal};
use crate::wire::gmail;
use crate::{keys, kinds, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordBody, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, AttachmentEvidence, BoundEnvelope, CoreCalls, FarAnswer, OutcomeTold, OutsideOutcome, PortCall, Recipient, RecipientRole};
use std::collections::BTreeMap;

/// The outgoing row inside the call's place; a row out of reach is answered exactly as one that is not there.
fn outgoing(cx: &ActContext, view: &dyn View, id: Id) -> Result<(Row, OutgoingRow), Refusal> {
    let row = view.get(&outgoing_key(id)).filter(|row| row.kind == kinds::OUTGOING && row.place.is_inside(&cx.place));
    row.and_then(|row| row.read::<OutgoingRow>().map(|read| (row, read))).ok_or_else(|| Refusal::new(words::NO_SUCH_OUTGOING, "no outgoing message with that id is shown here"))
}

fn record_of(view: &dyn View, core: &dyn CoreCalls, record: Id) -> Option<RecordBody> {
    core.memory().read_row(view, &record_key(RecordId(record)))?.read()
}

/// The message a reply answers: its record, or the one an archive's import put in that record's place since.
fn answered_message(view: &dyn View, core: &dyn CoreCalls, record: Id) -> Option<RecordBody> {
    record_of(view, core, record).or_else(|| {
        let led = super::fetch::in_place_of(view, record)?;
        record_of(view, core, led)
    })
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
    let (expected, revision, earlier) = match args.outgoing {
        None => (Expected::Absent, 1, None),
        Some(id) => {
            let (stored, old) = outgoing(cx, view, id)?;
            // A send that failed did not happen: a new revision makes it a draft again, and its send is a new act.
            if !matches!(old.state, OutgoingState::Drafted | OutgoingState::Discarded | OutgoingState::Failed) {
                return Err(Refusal::new(words::WRONG_STATE, "this outgoing message has left, or may have: it takes no new revision"));
            }
            (Expected::Version(stored.version()), old.revision + 1, Some(old.draft))
        }
    };
    let mut recipients = Vec::new();
    for recipient in &args.recipients {
        let address = parse::normal_address(&recipient.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "a recipient's address does not read as a mail address"))?;
        recipients.push(Recipient { role: recipient.role, address });
    }
    let answered = args
        .answers
        .and_then(|record| answered_message(view, core, record));
    if let (true, Some(answered)) = (recipients.is_empty(), answered) {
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
    // A put carries the parts of the current revision forward to the new one (`with_parts`). The new revision is
    // written from the rows the parts were written from, so the erase of one of them takes it as it takes them.
    let carried = earlier.and_then(|draft| parts_row(cx, view, id, draft)).unwrap_or_default();
    let mut written_from = Vec::new();
    if !carried.is_empty() {
        fields.insert(PARTS.to_string(), hex::encode(&carried.hash().to_stored()));
        written_from = carried.sources();
    }
    let origin = Id::of(purposes::DRAFT, &[&id.to_stored(), &revision.to_be_bytes()]).to_stored().to_vec();
    let new = NewRecord {
        place: cx.place,
        text: args.text,
        fields,
        source: Source::Generated,
        level: level::PRIVATE,
        written_from,
        origin,
        occurred: None,
    };
    let (RecordId(draft), put) = core.memory().put_record(view, body.kind(&kinds::DRAFT), &write_context(cx, WriterClass::Agent), new)?;
    let row = OutgoingRow { account: args.account, login: account.login, revision, draft, answers: args.answers, state: OutgoingState::Drafted, sent_under: None, message_id: None, provider_id: None, provider_thread: None, failed_with: None, settled_at: None };
    // The outgoing row is written from its account's row: whoever may read the account at the row's place may read
    // it. Not from the revision's record: the erase of a draft's words leaves the row and the end of its send.
    let key = outgoing_key(id);
    let drafted = Draft::of(key.clone(), kinds::OUTGOING, cx.place, &row);
    let beside = core.memory().put_table_row_in_batch(view, body.kind(&kinds::OUTGOING), &write_context(cx, WriterClass::Agent), drafted, &[account_key(args.account)], &put)?;
    let batch = put.expect(key, expected).and(beside);
    let batch = match earlier {
        Some(earlier) => with_parts(body, cx, view, core, id, earlier, draft, &carried, batch)?,
        None => batch,
    };
    done(&DraftOutput { outgoing: id, revision }, batch)
}

/// The field of a draft revision's record that names its parts: the hash of the parts' row, in hex. A revision
/// with no part has no such field, so its record holds the bytes it held before a draft could carry parts.
const PARTS: &str = "parts";
/// The most rows the parts of one draft are written from, all parts together. A ceiling of the code.
const MOST_SOURCES: usize = 64;

/// The key of a revision's parts: the outgoing row's id (so the erase of that row takes them, by its declaration),
/// then the id of the revision's record. Each revision's parts stand at a key of their own, and a key an erase
/// shut is never asked for again: the next revision's parts land at a new one.
fn parts_key(outgoing: Id, draft: Id) -> RowKey {
    RowKey::new(kinds::TABLE_DRAFT_PARTS, [outgoing.to_stored(), draft.to_stored()].concat())
}

/// The parts' row of a revision inside the call's place, read as the outgoing row beside it is. `None`: the
/// revision has no part, or the row is gone (the erase of the draft, of the revision's record, or of a row a part
/// was written from took it).
fn parts_row(cx: &ActContext, view: &dyn View, outgoing: Id, draft: Id) -> Option<PartsRow> {
    view.get(&parts_key(outgoing, draft)).filter(|row| row.kind == kinds::DRAFT_PARTS && row.place.is_inside(&cx.place))?.read()
}

/// The batch that writes a new revision (its record and its outgoing row, handed whole) with the revision's parts'
/// row joined: at a key of that revision, written FROM the revision's record and from the rows its parts name, no
/// others. So the erase of that record takes its parts, the erase of a part's source takes the parts that hold
/// that part and no other revision's, and the earlier revision's row, deleted in the same batch, leaves a file's
/// bytes standing once. No part: no row.
#[allow(clippy::too_many_arguments)]
fn with_parts(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, outgoing: Id, earlier: Id, draft: Id, parts: &PartsRow, batch: Batch) -> Result<Batch, Refusal> {
    let earlier = parts_key(outgoing, earlier);
    let batch = if view.get(&earlier).is_some() { batch.delete(earlier) } else { batch };
    if parts.is_empty() {
        return Ok(batch);
    }
    let sources = [vec![record_key(RecordId(draft))], parts.sources()].concat();
    let row = Draft::of(parts_key(outgoing, draft), kinds::DRAFT_PARTS, cx.place, parts);
    let beside = core.memory().put_table_row_in_batch(view, body.kind(&kinds::DRAFT_PARTS), &write_context(cx, WriterClass::Agent), row, &sources, &batch)?;
    Ok(batch.and(beside))
}

/// The parts a revision was written with: none when its record names none, else the parts' row, which must still
/// stand and hash to what the record names. A revision never leaves, and is never shown, with other parts.
fn parts_of(cx: &ActContext, view: &dyn View, outgoing: Id, draft_id: Id, draft: &RecordBody) -> Result<PartsRow, Refusal> {
    let Some(named) = draft.fields.get(PARTS) else { return Ok(PartsRow::default()) };
    parts_row(cx, view, outgoing, draft_id).filter(|parts| hex::encode(&parts.hash().to_stored()) == *named).ok_or_else(|| Refusal::new(words::DRAFT_CHANGED, "the parts this revision was written with are gone or changed: put the parts again"))
}

/// What the envelope of a send says of its parts: the hash and the length of the calendar text and of each file.
fn evidence_of(parts: &PartsRow) -> Vec<AttachmentEvidence> {
    let bytes = parts.calendar.iter().map(|c| &c.text).chain(parts.attachments.iter().map(|f| &f.bytes));
    bytes.map(|bytes| AttachmentEvidence { hash: BlobHash::of(bytes), len: bytes.len() as u64 }).collect()
}

/// `mail.draft.put_parts`: the next revision of a draft that has not left, with the words of the revision named
/// and exactly the parts handed in (none: the draft's parts are taken away). Every ceiling and rule of a part
/// refuses before anything is written. The parts' row of the new revision is written from its record and from the
/// rows the caller names as the parts' sources (`with_parts`); the outgoing row and the record change, so an
/// approval of the earlier revision sends nothing.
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
    // A draft a person set aside is taken up again by a put of words, never by a put of parts.
    if !matches!(old.state, OutgoingState::Drafted | OutgoingState::Failed) {
        return Err(Refusal::new(words::WRONG_STATE, "this outgoing message was discarded, has left, or may have: it takes no parts"));
    }
    if old.revision != args.revision {
        return Err(Refusal::new(words::DRAFT_CHANGED, "this outgoing message has another revision than the one named: read it again"));
    }
    let (_, account) = account_row(cx, view, old.account)?;
    let current = record_of(view, core, old.draft).ok_or_else(draft_not_shown)?;
    let parts = PartsRow { calendar: args.calendar, attachments: args.attachments };
    let sources = parts.sources();
    if sources.len() > MOST_SOURCES {
        return Err(Refusal::new(words::PARTS_TOO_LARGE, "the parts name more rows they were written from than one draft carries (64)"));
    }
    let revision = old.revision + 1;
    let mut fields = current.fields;
    fields.insert("revision".to_string(), revision.to_string());
    fields.remove(PARTS);
    if !parts.is_empty() {
        fields.insert(PARTS.to_string(), hex::encode(&parts.hash().to_stored()));
    }
    let writer = write_context(cx, WriterClass::Agent);
    let origin = Id::of(purposes::DRAFT, &[&args.outgoing.to_stored(), &revision.to_be_bytes()]).to_stored().to_vec();
    // The revision is written from the parts' sources as the parts' row is: the erase of one of them takes the words
    // that would carry it (the envelope's row), so a send already journalled does not leave with the part either.
    let new = NewRecord {
        place: cx.place,
        text: current.text,
        fields,
        source: Source::Generated,
        level: level::PRIVATE,
        written_from: sources,
        origin,
        occurred: None,
    };
    let (RecordId(draft), put) = core.memory().put_record(view, body.kind(&kinds::DRAFT), &writer, new)?;
    let row = OutgoingRow { account: old.account, login: account.login, revision, draft, answers: old.answers, state: OutgoingState::Drafted, sent_under: None, message_id: None, provider_id: None, provider_thread: None, failed_with: None, settled_at: None };
    let key = outgoing_key(args.outgoing);
    let batch = put.expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::OUTGOING, cx.place, &row));
    done(&DraftOutput { outgoing: args.outgoing, revision }, with_parts(body, cx, view, core, args.outgoing, old.draft, draft, &parts, batch)?)
}

/// `mail.draft.read_parts`: the parts of the current revision, each with the rows it was written from. What an
/// approval of that revision covers beside its words: an approval surface shows them from here.
pub(super) fn draft_read_parts(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OutgoingRef) -> Result<Answer, Refusal> {
    let (_, row) = outgoing(cx, view, args.outgoing)?;
    let draft = record_of(view, core, row.draft).ok_or_else(draft_not_shown)?;
    let parts = parts_of(cx, view, args.outgoing, row.draft, &draft)?;
    done(&DraftParts { outgoing: args.outgoing, revision: row.revision, calendar: parts.calendar, attachments: parts.attachments }, Batch::new())
}

fn view_of(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, id: Id, stored: &Row, row: &OutgoingRow) -> Result<DraftView, Refusal> {
    let record = core.memory().read_row(view, &record_key(RecordId(row.draft))).ok_or_else(draft_not_shown)?;
    let draft: RecordBody = record.read().ok_or_else(draft_not_shown)?;
    let subject = draft.fields.get("subject").cloned().unwrap_or_default();
    // What an approval covers beside the words. Parts that are gone are shown as none: such a revision never leaves.
    let parts = parts_of(cx, view, id, row.draft, &draft).unwrap_or_default();
    let files = parts.attachments.iter().map(|f| FileShown { name: f.name.clone(), media_type: f.media_type.clone(), size: f.bytes.len() as u64 }).collect();
    let calendar_method = parts.calendar.as_ref().map(|c| c.method);
    Ok(DraftView { outgoing: id, version: stored.version(), revision: row.revision, draft: row.draft, draft_version: record.version(), state: row.state, recipients: recipients_of(&draft), subject, text: draft.text, message_id: row.message_id.clone(), provider_id: row.provider_id.clone(), calendar_method, files })
}

/// `mail.draft.read`: the outgoing message as it stands, with the version of its row that a send names.
pub(super) fn draft_read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: OutgoingRef) -> Result<Answer, Refusal> {
    let (stored, row) = outgoing(cx, view, args.outgoing)?;
    done(&view_of(cx, view, core, args.outgoing, &stored, &row)?, Batch::new())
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
    let answered = row
        .answers
        .map(|record| answered_message(view, core, record).ok_or_else(gone))
        .transpose()?;
    let field = |name: &str| answered.as_ref().and_then(|a| a.fields.get(name)).cloned();
    let bounds = body.send_bounds(cx);
    let in_reply_to = field("message_id");
    let parents: Vec<String> = field("references").iter().flat_map(|r| r.split(' ')).map(str::to_string).collect();
    let thread = field("thread").and_then(|key| key.strip_prefix("service:").map(str::to_string));
    let message_id = parse::message_id_for_revision(&cx.act.to_stored(), &row.revision.to_be_bytes(), &account.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "the account's address does not read as a mail address"))?;
    let subject = draft.fields.get("subject").map(String::as_str).unwrap_or_default();
    let render = DraftToRender { from: &account.address, recipients: &recipients, subject, text: &draft.text, message_id: &message_id, in_reply_to: in_reply_to.as_deref(), references: &parents, at: cx.at };
    // The parts are read from the revision's row and must be the parts this revision names: a row that is gone (the
    // erase of a row a part was written from) or another refuses the send, at the call and at a resume.
    let parts = parts_of(cx, view, args.outgoing, row.draft, &draft)?;
    let raw = parse::draft_bytes_with_parts(&render, parts.calendar.as_ref(), &parts.attachments, &bounds).map_err(|why| Refusal::new(words::MESSAGE_UNREADABLE, format!("the draft does not render as mail: {why}")))?;
    let key = outgoing_key(args.outgoing);
    let envelope = BoundEnvelope { row: record_key(RecordId(row.draft)), revision: args.draft_version, recipients, account: row.account, attachments: evidence_of(&parts) };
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
