//! A note as its rows give it: the entity, its facts, the rows that hang on it, and the defaults in force for it.

use super::writes::SealRow;
use super::{Act, no_such_note};
use crate::forms::{NoteSeen, Status};
use crate::note_kinds::{
    Extraction, KindDefaults, Level, NoteOverrides, Retention, Seal,
};
pub(super) use crate::note_kinds::note_defaults;
use crate::note_lifecycle::place_at_or_above;
use crate::{kinds, verbs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use std::collections::BTreeMap;

/// The names of a note's facts in its entity's `fields`.
pub mod field {
    pub const KIND: &str = "kind";
    pub const TAGS: &str = "tags";
    pub const ABOUT: &str = "about";
    pub const RUN: &str = "run";
    pub const EXTRACTION: &str = "extraction";
    pub const LEVEL: &str = "level";
    pub const RETENTION: &str = "retention";
    pub const ARCHIVE_AFTER_DAYS: &str = "archive_after_days";
    pub const FORK_OF: &str = "fork_of";
}

/// The scratchpad's kind.
pub const PAD_KIND: &str = "scratchpad";

/// The key of a note's entity row.
pub fn note_key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

/// The bytes of a stored id (`Id::to_stored`): the head of the key of every row that hangs on a note.
pub const STORED_ID_BYTES: usize = 33;

/// The note a hanging row's key names, and the part after its id (`/seal`, `/cite/<id>`, `/aged`).
pub fn note_and_part(key: &[u8]) -> Option<(Id, &[u8])> {
    let (id, part) = key.split_at_checked(STORED_ID_BYTES)?;
    Some((Id::from_stored(id)?, part))
}

/// The key of a row that hangs on a note: the note's stored id, then a part that begins with `/`.
pub fn hangs_on(kind: Name, note: Id, part: &str) -> RowKey {
    RowKey::new(kind, [note.to_stored().as_slice(), part.as_bytes()].concat())
}

/// The words of the three values a kind and a note carry, as a Setting and a field spell them.
pub const EXTRACTIONS: [(&str, Extraction); 4] = [("allowed", Extraction::Allowed), ("after_seal", Extraction::AfterSeal), ("private_only", Extraction::PrivateOnly), ("disabled", Extraction::Disabled)];
pub const LEVELS: [(&str, Level); 4] = [("writer_only", Level::WriterOnly), ("relationship", Level::Relationship), ("vault", Level::Vault), ("explicit_only", Level::ExplicitOnly)];
pub const RETENTIONS: [(&str, Retention); 3] = [("durable", Retention::Durable), ("session_sealed", Retention::SessionSealed), ("archive_after_days", Retention::ArchiveAfterDays)];
pub const SEALS: [(&str, Seal); 2] = [("writer", Seal::Writer), ("granted", Seal::Granted)];

pub fn word_of<T: Copy + PartialEq>(table: &[(&'static str, T)], value: T) -> &'static str {
    table.iter().find(|(_, v)| *v == value).map_or("", |(word, _)| word)
}

pub fn of_word<T: Copy>(table: &[(&'static str, T)], word: &str) -> Option<T> {
    table.iter().find(|(w, _)| *w == word).map(|(_, value)| *value)
}

/// A note the act's view gave.
pub struct Note {
    pub id: Id,
    pub row: Row,
    pub body: EntityBody,
}

impl Note {
    pub fn kind(&self) -> &str {
        self.body.fields.get(field::KIND).map_or("", String::as_str)
    }

    pub fn is_pad(&self) -> bool {
        self.kind() == PAD_KIND
    }

    fn lines(&self, name: &str) -> Vec<String> {
        self.body.fields.get(name).map(|text| text.lines().map(str::to_owned).collect()).unwrap_or_default()
    }

    pub fn tags(&self) -> Vec<String> {
        self.lines(field::TAGS)
    }

    pub fn about(&self) -> Vec<Id> {
        self.lines(field::ABOUT).iter().filter_map(|hex| id_of_hex(hex)).collect()
    }

    pub fn fork_of(&self) -> Option<Id> {
        self.body.fields.get(field::FORK_OF).and_then(|hex| id_of_hex(hex))
    }

    /// The note's own overrides of its kind's defaults, as its fields hold them.
    pub fn overrides(&self) -> NoteOverrides {
        let word = |name: &str| self.body.fields.get(name).map(String::as_str);
        NoteOverrides {
            extraction: word(field::EXTRACTION).and_then(|w| of_word(&EXTRACTIONS, w)),
            level: word(field::LEVEL).and_then(|w| of_word(&LEVELS, w)),
            retention: word(field::RETENTION).and_then(|w| of_word(&RETENTIONS, w)),
            archive_after_days: word(field::ARCHIVE_AFTER_DAYS).and_then(|days| days.parse().ok()),
        }
    }

    pub fn seen(&self, status: Status, approval: Option<(Id, Moment)>, writer_only: bool) -> NoteSeen {
        // The newest version and its pin are a read's to fill (`Act::edited_and_version`): here the row alone.
        let (approved_by, approved_at) = approval.unzip();
        NoteSeen {
            note: self.id,
            kind: self.kind().to_owned(),
            title: self.body.label.clone(),
            tags: self.tags(),
            about: self.about(),
            status,
            written: self.row.stamp.when,
            writer: self.row.stamp.who,
            edited: self.row.stamp.when,
            editor: self.row.stamp.who,
            version: None,
            pin: None,
            key: RowKey::by_id(TABLE_ENTITY, self.id),
            place: self.row.place,
            approved: approved_by.is_some(),
            approved_by,
            approved_at,
            fork_of: self.fork_of(),
            writer_only,
        }
    }
}

/// The fields of a new note: a fact that is empty is left out.
pub fn fields_of(kind: &str, tags: &[String], about: &[Id], overrides: &NoteOverrides, run: Option<Id>) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    let mut put = |name: &str, value: String| {
        if !value.is_empty() {
            fields.insert(name.to_owned(), value);
        }
    };
    put(field::KIND, kind.to_owned());
    put(field::TAGS, tags.iter().map(|tag| tag.replace(['\n', '\r'], " ")).collect::<Vec<_>>().join("\n"));
    put(field::ABOUT, about.iter().map(Id::to_hex).collect::<Vec<_>>().join("\n"));
    put(field::RUN, run.as_ref().map(Id::to_hex).unwrap_or_default());
    put(field::EXTRACTION, overrides.extraction.map(|e| word_of(&EXTRACTIONS, e).to_owned()).unwrap_or_default());
    put(field::LEVEL, overrides.level.map(|l| word_of(&LEVELS, l).to_owned()).unwrap_or_default());
    put(field::RETENTION, overrides.retention.map(|r| word_of(&RETENTIONS, r).to_owned()).unwrap_or_default());
    put(field::ARCHIVE_AFTER_DAYS, overrides.archive_after_days.map(|days| days.to_string()).unwrap_or_default());
    fields
}

/// The fields of a forked draft note: the same fields as [`fields_of`], plus `fork_of`.
pub fn fields_of_fork(
    kind: &str,
    tags: &[String],
    about: &[Id],
    overrides: &NoteOverrides,
    fork_of: Id,
) -> BTreeMap<String, String> {
    let mut fields = fields_of(kind, tags, about, overrides, None);
    fields.insert(field::FORK_OF.to_owned(), fork_of.to_hex());
    fields
}

/// An id from the hex a field holds, read by the core's own decoder: a word that is not the lower-case hex of a
/// stored id reads as none.
pub fn id_of_hex(hex: &str) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode::<STORED_ID_BYTES>(hex)?)
}

/// The two kinds of row a note is stored as.
pub const ROW_KINDS: [Name; 2] = [kinds::NOTE, kinds::PRIVATE_NOTE];

/// The kind of row a note is BORN as: a locked one, put for its writer alone, is a row only its holders read, so the
/// core keeps it from every other reader of its place, in this pack's reads and in every other.
pub fn row_kind(writer_only: bool) -> Name {
    if writer_only { kinds::PRIVATE_NOTE } else { kinds::NOTE }
}

fn note_of(id: Id, row: Row) -> Option<Note> {
    if !ROW_KINDS.contains(&row.kind) {
        return None;
    }
    let body = row.read::<EntityBody>()?;
    Some(Note { id, row, body })
}

impl Act<'_> {
    /// A note of the view's row at `key`, where it is a note inside the call's place.
    pub fn note_from(&self, key: &RowKey, row: Row) -> Option<Note> {
        if !row.place.is_inside(&self.cx.place) {
            return None;
        }
        note_of(Id::from_stored(&key.key)?, row)
    }

    /// A note of the view's row at `key`, where it is at, inside, or above the call's place
    /// (along its axes or `ancestors` from `project.read_parent_chain`).
    pub fn note_at_or_above(&self, key: &RowKey, row: Row, ancestors: &[Place]) -> Option<Note> {
        if !place_at_or_above(&self.cx.place, &row.place, ancestors) {
            return None;
        }
        note_of(Id::from_stored(&key.key)?, row)
    }

    /// One note by its id, as this act's view gives it inside the call's place; a note out of reach is one that
    /// is not there. A locked note is given to its writer alone.
    pub fn note(&self, id: Id) -> Result<Note, Refusal> {
        self.note_read_by(id, self.cx.actor.id)
    }

    /// The person a port's answer is for. The Gate hands a port's entry the first holder of the chain of calls
    /// as `cx.actor` (the calling pack, when its job asked) and the person the outer act is for as `cx.for_whom`:
    /// a fill is cut by the second. In a call by hand of a person the two are one.
    pub fn answer_is_for(&self) -> Id {
        self.cx.for_whom.id
    }

    /// One note by its id, cut for `reader`: a locked note is given when `reader` wrote it, and to nobody else.
    pub fn note_read_by(&self, id: Id, reader: Id) -> Result<Note, Refusal> {
        let note = self.note_whoever_wrote_it(id)?;
        if note.row.stamp.who != reader && self.try_writer_only(&note)? {
            return Err(no_such_note());
        }
        Ok(note)
    }

    /// The same, without the cut to the writer: for `notes.diary.read`, a review's verdict and a landing's own note.
    pub fn note_whoever_wrote_it(&self, id: Id) -> Result<Note, Refusal> {
        let key = note_key(id);
        self.core
            .memory()
            .read_row(self.view, &key)
            .and_then(|row| self.note_from(&key, row))
            .ok_or_else(no_such_note)
    }

    /// The defaults in force for one note: its kind's (with the Settings at the kind's row), then its own overrides.
    /// A note of a kind that is no longer in force keeps the defaults of a kind nobody registered.
    pub fn try_defaults_of(&self, note: &Note) -> Result<KindDefaults, Refusal> {
        Ok(note_defaults(self.kind_defaults_of(note)?, &note.overrides()))
    }

    /// Writes and jobs without row Settings keep the conservative defaults.
    pub fn defaults_of(&self, note: &Note) -> KindDefaults {
        self.try_defaults_of(note).unwrap_or_else(|_| KindDefaults {
            level: Level::WriterOnly,
            ..crate::note_kinds::unregistered_kind_defaults()
        })
    }

    /// What the note's kind gives it before its own overrides: the kind as it stands for the NOTE'S place, wherever
    /// the note is read from (the Owner's list at the root reads the notes of every company).
    pub fn kind_defaults_of(&self, note: &Note) -> Result<KindDefaults, Refusal> {
        let kind = self.read_kind_in_force(note.kind(), &note.row.place)?;
        Ok(kind.unwrap_or_else(crate::note_kinds::unregistered_kind_defaults))
    }

    /// The level in force of one note. A row born for its writer alone stays so: Memory holds it for that writer, and
    /// no later change of a kind's level (a Setting's, or the one a kind ships with) opens what was written as private.
    pub fn try_level_of(&self, note: &Note) -> Result<Level, Refusal> {
        if note.row.kind == kinds::PRIVATE_NOTE {
            return Ok(Level::WriterOnly);
        }
        Ok(self.try_defaults_of(note)?.level)
    }

    /// Whether a note is locked: put for its writer alone, its level in force `writer_only`.
    pub fn try_writer_only(&self, note: &Note) -> Result<bool, Refusal> {
        Ok(self.try_level_of(note)? == Level::WriterOnly)
    }

    pub fn writer_only(&self, note: &Note) -> bool {
        self.try_writer_only(note).unwrap_or(true)
    }

    /// Whether this act's caller opens a locked note of ANOTHER writer.
    pub fn try_opens_anothers_lock(&self, note: &Note) -> Result<bool, Refusal> {
        Ok(note.row.stamp.who != self.cx.actor.id && self.try_writer_only(note)?)
    }

    pub fn sealed(&self, note: Id) -> bool {
        self.view.get(&hangs_on(kinds::SEAL, note, "/seal")).is_some()
    }

    /// The stored seal row of `note`, if any.
    pub fn seal_row(&self, note: Id) -> Option<SealRow> {
        self.view
            .get(&hangs_on(kinds::SEAL, note, "/seal"))?
            .read_in_form::<SealRow>()
            .ok()
    }

    /// If `note` currently holds an unsuperseded approval (`notes.approve`), returns `(who, when)`.
    pub fn approval(&self, note: Id) -> Option<(Id, Moment)> {
        let seal = self.seal_row(note)?;
        if seal.superseded_by.is_some() {
            return None;
        }
        Some((seal.approved_by?, seal.at))
    }

    /// Status and approval of `note` in one store lookup.
    pub fn seal_info(&self, note: Id) -> (Status, Option<(Id, Moment)>) {
        let Some(row) = self.view.get(&hangs_on(kinds::SEAL, note, "/seal")) else {
            return (Status::Active, None);
        };
        let approval = row
            .read_in_form::<SealRow>()
            .ok()
            .filter(|seal| seal.superseded_by.is_none())
            .and_then(|seal| Some((seal.approved_by?, seal.at)));
        (Status::Sealed, approval)
    }

    /// Whether the proved actor (and who it acts for, if different) holds `notes.approve` at this act's place.
    pub fn can_approve(&self) -> bool {
        let holds = |person| self.core.person_has_own_power(person, &verbs::APPROVE);
        [self.cx.actor, self.cx.for_whom]
            .iter()
            .all(|who| who.person_id().is_some_and(holds))
    }

    pub fn status(&self, note: Id) -> Status {
        if self.sealed(note) { Status::Sealed } else { Status::Active }
    }
}
