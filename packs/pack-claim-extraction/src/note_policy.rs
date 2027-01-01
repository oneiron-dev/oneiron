//! Whether a note's text may be read for extraction: the policy IN FORCE for that one note, resolved as the pack
//! `notes` resolves it (`pack-notes`, `note_kinds.rs`, `body/kinds.rs`, `body/note.rs`; its own read for the Dreamer,
//! `notes.review.next`, asks the same question). In order: the kind's defaults (a shipped kind's own, else those of its
//! registered row at the note's place), the Setting `notes.kind.extraction` of the kind, then the note's own override.
//! A kind of `after_seal` is read only while the note's `notes.seal` row stands.
//!
//! It fails closed. A word this file does not know, a kind nobody registered and a Setting that stands but is not
//! shown to this act each keep the note out. Only a vault with no such key at all (the pack `notes` is not installed)
//! reads as a Setting nobody set.

use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{Value, ValueInForce};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// When a note of a kind may be read (`notes.kind.extraction`), by the words of the pack `notes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NotePolicy {
    Allowed,
    AfterSeal,
    /// A diary: kept from extraction.
    PrivateOnly,
    /// `never` is the same policy by another word.
    #[serde(alias = "never")]
    Disabled,
}

impl NotePolicy {
    /// `None`: no word of the pack `notes`.
    pub(crate) fn of_word(word: &str) -> Option<NotePolicy> {
        Some(match word {
            "allowed" => NotePolicy::Allowed,
            "after_seal" => NotePolicy::AfterSeal,
            "private_only" => NotePolicy::PrivateOnly,
            "disabled" | "never" => NotePolicy::Disabled,
            _ => return None,
        })
    }

    /// The kinds the pack `notes` ships (`SHIPPED_KINDS`). A registered row cannot change these.
    pub(crate) fn shipped(kind: &str) -> Option<NotePolicy> {
        Some(match kind {
            "observation" => NotePolicy::Allowed,
            "scratchpad" | "handoff" | "research" | "reflection" | "conduct" => NotePolicy::AfterSeal,
            "diary" => NotePolicy::PrivateOnly,
            _ => return None,
        })
    }
}

/// The word a kind's Setting holds while nobody set it.
const AS_THE_KIND_SAYS: &str = "kind";
/// The fields of a note's row this policy reads.
const KIND: &str = "kind";
const LEVEL: &str = "level";
const EXTRACTION: &str = "extraction";
const PAD_KIND: &str = "scratchpad";

/// The part of a registered kind's defaults this policy asks for.
#[derive(Deserialize)]
struct KindDefaults {
    extraction: NotePolicy,
}

/// What `setting.read_at_row` takes (the core's `RowSlot`).
#[derive(Serialize)]
struct RowSlot<'a> {
    key: Name,
    kind: Name,
    row: &'a RowKey,
    person: Option<Id>,
}

/// The rows that register `kind` for a note at `place`, nearest first: the place's own home (its project, or the world
/// outside every project), then the world's, then the two keys from before a project was in one.
fn registrations(view: &dyn View, kind: &str, place: &Place) -> Vec<(RowKey, Row)> {
    let world = place.world.to_stored();
    let home_key = |project: &Axis| {
        let project = match project {
            Axis::One(project) => project.to_stored().to_vec(),
            Axis::Whole => Vec::new(),
        };
        [kind.as_bytes(), &[0], &world, &[0], &project].concat()
    };
    let at = |key: Vec<u8>| {
        let key = RowKey::new(theirs::NOTES_KIND, key);
        let row = view.get(&key).filter(|row| row.kind == theirs::NOTES_KIND)?;
        Some((key, row))
    };
    let own = at(home_key(&place.project));
    let outside = (place.project != Axis::Whole).then(|| home_key(&Axis::Whole));
    let older = [[kind.as_bytes(), &[0], &world].concat(), kind.as_bytes().to_vec()];
    let mut broader: Vec<_> = outside.into_iter().chain(older).filter_map(at).collect();
    broader.sort_by_key(|(_, row)| {
        let made_here = row.place.world == place.world && row.place.project == place.project;
        let made_outside = row.place.world == place.world && row.place.project == Axis::Whole;
        (!made_here, !made_outside)
    });
    own.into_iter().chain(broader).collect()
}

/// One read of the kind's Setting. The seam's own read of a Setting at a row answers a pack for its OWN keys alone, so
/// another pack's is asked of the core's read verb, which judges the act's reach. `Ok(None)`: nobody set it.
fn setting(core: &dyn CoreCalls, verb: &Name, args: &impl Serialize) -> Result<Option<NotePolicy>, ()> {
    let args = postcard::to_allocvec(args).map_err(drop)?;
    match core.call_verb(verb, &ActInput { args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => match postcard::from_bytes::<ValueInForce>(&bytes).map_err(drop)?.value {
            Value::Text(word) if word == AS_THE_KIND_SAYS => Ok(None),
            Value::Text(word) => NotePolicy::of_word(&word).map(Some).ok_or(()),
            _ => Err(()),
        },
        InnerCall::Refused(refusal) if refusal.word == theirs::SETTING_UNKNOWN_KEY => Ok(None),
        _ => Err(()),
    }
}

/// The Setting in force for a kind: at its standing rows (every one for a shipped kind, the nearest alone for a
/// registered one), else the vault's.
fn kind_setting(core: &dyn CoreCalls, shipped: bool, rows: &[(RowKey, Row)]) -> Result<Option<NotePolicy>, ()> {
    for (row, _) in rows.iter().take(if shipped { usize::MAX } else { 1 }) {
        let slot = RowSlot { key: theirs::NOTES_KIND_EXTRACTION, kind: theirs::NOTES_KIND, row, person: None };
        if let Some(set) = setting(core, &theirs::SETTING_READ_AT_ROW, &slot)? {
            return Ok(Some(set));
        }
    }
    setting(core, &theirs::SETTING_READ, &theirs::NOTES_KIND_EXTRACTION)
}

/// The policy of a kind at a place, before the note's own override.
fn kind_policy(view: &dyn View, core: &dyn CoreCalls, kind: &str, place: &Place) -> NotePolicy {
    let rows = registrations(view, kind, place);
    let shipped = NotePolicy::shipped(kind);
    let registered = || {
        let (_, row) = rows.first()?;
        // The field is written only where the kind is archived.
        let archived = row.field_in_form::<bool>("archived").unwrap_or(false);
        row.field_in_form::<KindDefaults>("defaults").ok().filter(|_| !archived).map(|d| d.extraction)
    };
    let Some(default) = shipped.or_else(registered) else { return NotePolicy::Disabled };
    match kind_setting(core, shipped.is_some(), &rows) {
        Ok(set) => set.unwrap_or(default),
        Err(()) => NotePolicy::Disabled,
    }
}

/// The note whose seal a row is: a seal is keyed by its note's stored id, then `/seal`.
pub(crate) fn sealed_note(seal: &RowKey) -> Option<RowKey> {
    let id = seal.key.strip_suffix(b"/seal").filter(|_| seal.table == theirs::NOTES_SEAL)?;
    Some(RowKey::by_id(TABLE_ENTITY, Id::from_stored(id)?))
}

/// Whether the note's seal stands. Only the entity of a note is ever sealed: nothing seals a record.
fn is_sealed(view: &dyn View, note: &RowKey) -> bool {
    note.table == TABLE_ENTITY
        && view
            .get(&RowKey::new(theirs::NOTES_SEAL, [note.key.as_slice(), b"/seal"].concat()))
            .is_some_and(|row| row.kind == theirs::NOTES_SEAL)
}

/// How the text of a note is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadAs {
    Whole,
    /// A sealed pad: its scratch lines are never offered.
    SealedPad,
}

impl ReadAs {
    /// The text as it may be read. Every byte keeps its offset, so a quote's span still indexes the stored text.
    pub(crate) fn of(self, text: &str) -> Cow<'_, str> {
        let scratch = |line: &str| line.starts_with("[scratch] ") || line.starts_with("[pin scratch] ");
        if self == ReadAs::Whole || !text.split_inclusive('\n').any(scratch) {
            return Cow::Borrowed(text);
        }
        let mut read = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let body = line.strip_suffix('\n').unwrap_or(line);
            if scratch(line) {
                read.extend(std::iter::repeat_n(' ', body.len()));
                read.push_str(&line[body.len()..]);
            } else {
                read.push_str(line);
            }
        }
        Cow::Owned(read)
    }
}

/// How the note at `key` may be read, `None` where its policy in force keeps it from extraction. `fields` are the facts
/// its row carries.
pub(crate) fn note_read(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    row: &Row,
    fields: &BTreeMap<String, String>,
) -> Option<ReadAs> {
    let field = |name: &str| fields.get(name).map(String::as_str);
    if field(LEVEL) == Some("writer_only") {
        return None;
    }
    let kind = field(KIND).unwrap_or_default();
    let policy = match field(EXTRACTION) {
        Some(word) => NotePolicy::of_word(word).unwrap_or(NotePolicy::Disabled),
        None => kind_policy(view, core, kind, &row.place),
    };
    match policy {
        NotePolicy::Allowed => Some(ReadAs::Whole),
        NotePolicy::AfterSeal if is_sealed(view, key) => {
            Some(if kind == PAD_KIND { ReadAs::SealedPad } else { ReadAs::Whole })
        }
        NotePolicy::AfterSeal | NotePolicy::PrivateOnly | NotePolicy::Disabled => None,
    }
}
