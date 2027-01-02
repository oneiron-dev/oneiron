//! How this pack reads source content: a turn, a note or an entity document.
// The core's kinds (need G50): a turn is a row of the kind `memory.turn` whose form is the core's `TurnBody` (its own
// text, its author, its band); a later message of a turn is a row of the kind `memory.message`, `MessageBody` (its
// turn, its order, its text, its band), keyed under its turn's key. THIS FILE IS THE ONE PLACE that knows the form.
// Who spoke is read from PROOF: a turn's words (and its later messages') are the person's own only when the row's
// proved writer is the turn's author and a human; an agent's only when that writer is an agent.
// The Gate proves the writer of each row, regardless of who is reading it.
// An IMPORTED turn is no exception to that: whoever ran the import wrote its rows and said none of its words, so its
// parts are read by `body/imported.rs`, each under its own record, and no speaker is taken from the writer.
// A message is read through a turn only when it names that turn and lies inside the turn's place, checked for every
// message shown BEFORE any text is read.

use crate::body::imported::{self, ImportedPart};
use crate::forms::Speaker;
use crate::note_policy::note_read;
use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::{MessageBody, TurnBody, turn_key};
use core_pack_api::rows::memory::{
    EntityBody, EntityId, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD, WriterClass,
};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::CoreCalls;
use std::collections::{BTreeMap, BTreeSet};

/// One piece of text of a row of source content: the row whose text it is, its own place, who said it, and the
/// words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSeen {
    pub text_row: RowKey,
    /// The text row's own place (a message's, inside its turn's): a candidate of it names this place.
    pub place: Place,
    /// The highest sensitivity level of the row read and of its text row (a turn's and its message's).
    pub level: u8,
    /// The text row's version as read.
    pub version: Id,
    pub speaker: Speaker,
    pub text: String,
    /// Which part of an imported message this is; `None` for live material.
    pub imported: Option<ImportedPart>,
}

/// Why a row of source content gives no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoText {
    /// A kind the pack does not read.
    NotRead,
    /// Kept out by the note's policy in force (`notes.private_note`, or a `notes.note` `note_policy` gives no read of).
    Excluded,
    /// The turn names a message that does not name that turn back, or lies outside the turn's place.
    NotOfTheTurn,
}

/// Most messages of one LIVE turn the pack reads: a turn that names more is read as none (a ceiling in code; the turn's
/// list is the writer's). An imported turn is read whole.
pub const TURN_MESSAGES_AT_MOST: usize = 4096;

/// The fingerprint of a text as read: what an owed row keeps of each text row it was scored from.
pub fn said_of(text: &str) -> Id {
    Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.text_read"), &[text.as_bytes()])
}

/// Read document text only through Memory, applying the note policy before the read.
fn read_entity_text(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    row: &Row,
) -> Result<(EntityBody, String), NoText> {
    if key.table != TABLE_ENTITY {
        return Err(NoText::NotRead);
    }
    if row.kind == theirs::NOTES_PRIVATE_NOTE {
        return Err(NoText::Excluded);
    }
    let body = row.read::<EntityBody>().ok_or(NoText::NotRead)?;
    let read_as = if row.kind == theirs::NOTES_NOTE {
        Some(note_read(view, core, key, row, &body.fields).ok_or(NoText::Excluded)?)
    } else {
        None
    };
    let id = Id::from_stored(&key.key).ok_or(NoText::NotRead)?;
    let text = core
        .memory()
        .read_document(view, EntityId(id))
        .ok_or(NoText::NotRead)?;
    match read_as {
        Some(read_as) => Ok((body, read_as.of(&text).into_owned())),
        None if text.trim().is_empty() => Err(NoText::NotRead),
        None => Ok((body, text)),
    }
}

/// A note stored as a Record, the shape from before a note was an entity: under the same policy as an entity. One that
/// carries no fact at all names no kind and no policy to judge by: it was written before notes had either, and is read.
fn read_record_note(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    row: &Row,
) -> Result<RecordBody, NoText> {
    let mut body = row.read::<RecordBody>().ok_or(NoText::NotRead)?;
    if !body.fields.is_empty() {
        let read_as = note_read(view, core, key, row, &body.fields).ok_or(NoText::Excluded)?;
        body.text = read_as.of(&body.text).into_owned();
    }
    Ok(body)
}

/// A text row as it stands now through the view: its version and the fingerprint of its text (a note's entity document
/// or stand-in record, the record of an imported part, a turn's or a message's own text). `None`: not shown, or not a
/// text row of a kind the pack reads.
pub fn said_now(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<(Id, Id)> {
    let row = view.get(key)?;
    let text = if key.table == TABLE_ENTITY {
        read_entity_text(view, core, key, &row).ok()?.1
    } else if key.table == TABLE_RECORD && row.kind == theirs::NOTES_NOTE {
        read_record_note(view, core, key, &row).ok()?.text
    } else if key.table == TABLE_RECORD && row.kind == theirs::CONVERSATION_PART {
        row.read::<RecordBody>()?.text
    } else if row.kind == theirs::TURN {
        row.read_in_form::<TurnBody>().ok()?.text
    } else if row.kind == theirs::MESSAGE {
        row.read_in_form::<MessageBody>().ok()?.text
    } else {
        return None;
    };
    Some((row.version(), said_of(&text)))
}

/// The key of the turn a message is of: its turn's key, from the message's form.
pub fn turn_of_message(message: &Row) -> Option<RowKey> {
    let body = message.read_in_form::<MessageBody>().ok()?;
    Some(turn_key(body.conversation, body.turn))
}

/// The author field alone cannot speak for someone other than the row's stamped writer.
fn proved_speaker(
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
    row: &Row,
    author: Id,
) -> Speaker {
    if row.stamp.who != author {
        return Speaker::Unknown;
    }
    let class = core.row_writer_class(view, key).or_else(|| {
        core.memory().writer().filter(|w| w.id == row.stamp.who).map(|w| w.class)
    });
    speaker_of(class)
}

fn speaker_of(class: Option<WriterClass>) -> Speaker {
    match class {
        Some(WriterClass::Human) => Speaker::Person,
        Some(WriterClass::Agent) => Speaker::Agent,
        _ => Speaker::Unknown,
    }
}

/// A note's speaker, from its PROOF: the record's writer is its stamp's, and its recorded provenance is that
/// writer's own statement (a human's `UserStated`, an agent's `Generated`). A note an admitted writer wrote as a
/// tool's output is a tool's; one written as an import, observed or inferred names no speaker.
fn note_speaker(row: &Row, body: &RecordBody) -> Speaker {
    if body.writer.id != row.stamp.who {
        return Speaker::Unknown;
    }
    match (body.writer.class, body.source) {
        (WriterClass::Human, Source::UserStated) => Speaker::Person,
        (WriterClass::Agent, Source::Generated) => Speaker::Agent,
        (_, Source::ToolOutput) => Speaker::Tool,
        _ => Speaker::Unknown,
    }
}

/// An entity note's speaker, from the PROOF Memory gives of who wrote its text (`MemoryCalls::document_authorship`):
/// every operation the text read was made of names ONE writer, of the class the vault's People hold for that person,
/// under ONE label, and that label is the writer's own statement (a human's `UserStated`, an agent's `Generated`), as
/// [`note_speaker`] reads a record's. So the Dreamer reads a note its Owner wrote as the Owner's words, and not by the
/// stamp of the entity's row, which names whoever put that row last. A text an admitted writer wrote as a tool's
/// output is a tool's. NO speaker (`Unknown`, which the consolidation holds as tainted evidence) where Memory proves
/// none: a text two writers made (a person's note an agent edited, or the other way round), one under two labels, a
/// writer whose class is not the one its rows name, an operation that does not prove itself, a label that is not the
/// writer's own statement (`Observed`, `Inferred`, `Imported`, `PeerStated`), and a Memory that answers nothing.
fn document_speaker(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Speaker {
    let Some(id) = Id::from_stored(&key.key) else {
        return Speaker::Unknown;
    };
    match core.memory().document_authorship(view, EntityId(id)) {
        Some((writer, Source::UserStated)) if writer.class == WriterClass::Human => Speaker::Person,
        Some((writer, Source::Generated)) if writer.class == WriterClass::Agent => Speaker::Agent,
        Some((_, Source::ToolOutput)) => Speaker::Tool,
        _ => Speaker::Unknown,
    }
}

/// The text pieces shown by the act's view. `heard` names the messages of this sweep's stretch.
pub fn texts_of(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    row: &Row,
    heard: &BTreeSet<RowKey>,
) -> Result<Vec<TextSeen>, NoText> {
    if key.table == TABLE_ENTITY {
        let (body, text) = read_entity_text(view, core, key, row)?;
        // A note's speaker is PROVED from its document (child 2 §8.6, phase 2), whoever reads it. An importer is not
        // proof of a document's speaker: every other entity names none.
        let speaker = if row.kind == theirs::NOTES_NOTE {
            document_speaker(view, core, key)
        } else {
            Speaker::Unknown
        };
        return Ok(vec![TextSeen {
            text_row: key.clone(),
            place: row.place,
            level: body.level,
            version: row.version(),
            speaker,
            text,
            imported: None,
        }]);
    }
    if row.kind == theirs::NOTES_NOTE && key.table == TABLE_RECORD {
        let body = read_record_note(view, core, key, row)?;
        return Ok(vec![TextSeen {
            text_row: key.clone(),
            place: row.place,
            level: body.level,
            version: row.version(),
            speaker: note_speaker(row, &body),
            text: body.text,
            imported: None,
        }]);
    }
    if row.kind != theirs::TURN {
        return Err(NoText::NotRead);
    }
    let body = row.read_in_form::<TurnBody>().map_err(|_| NoText::NotRead)?;
    let stated = imported::stated(&body);
    // The turn's later messages are keyed under its key: a scan reads them from inside the conversation's place, and
    // `known_by_key` reads tied and freshly heard messages directly by key when standing outside (such as `extract.sweep`).
    let mut shown: Vec<(RowKey, Row, MessageBody)> = Vec::new();
    let scanned = view.scan(&theirs::MESSAGE, &key.key).into_iter();
    let mut messages: BTreeMap<RowKey, Row> = scanned
        .map(|(k, message)| (RowKey::new(theirs::MESSAGE, k), message))
        .collect();
    messages.extend(imported::known_by_key(view, key, heard));
    for (k, message) in messages.into_iter().filter(|(_, r)| r.kind == theirs::MESSAGE) {
        if stated.is_none() && shown.len() == TURN_MESSAGES_AT_MOST {
            return Ok(Vec::new());
        }
        // Every message shown is checked first: it names this turn, and lies inside the turn's place.
        let named = message.read_in_form::<MessageBody>().ok().filter(|m| &turn_key(m.conversation, m.turn) == key && message.place.is_inside(&row.place));
        let Some(named) = named else { return Err(NoText::NotOfTheTurn) };
        shown.push((k, message, named));
    }
    if let Some(stated) = stated {
        return Ok(imported::texts_of(view, &body, &stated, shown));
    }
    shown.sort_by_key(|(_, _, m)| m.order);
    let own = (!body.text.is_empty()).then(|| TextSeen {
        text_row: key.clone(),
        place: row.place,
        level: body.level,
        version: row.version(),
        speaker: proved_speaker(core, view, key, row, body.author),
        text: body.text.clone(),
        imported: None,
    });
    let later = shown.into_iter().filter(|(_, _, m)| !m.text.is_empty()).map(|(k, message, m)| TextSeen {
        speaker: proved_speaker(core, view, &k, &message, body.author),
        text_row: k,
        place: message.place,
        level: body.level.max(m.level),
        version: message.version(),
        text: m.text,
        imported: None,
    });
    Ok(own.into_iter().chain(later).collect())
}
