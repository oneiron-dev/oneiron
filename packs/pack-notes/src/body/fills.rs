//! The `artifacts.kind` filler for notes and briefs. Artifact numbers name successive
//! writes to the document head; Memory alone folds their text.

use super::{Act, by_rule, no_such_note, read};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, DocumentOp, DocumentRead, OpId, Version};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, document_op_key};
use core_pack_api::rows::store::{BlobHash, RowKey, Stamp};
use std::collections::BTreeSet;

pub use forms_artifacts::{
    ArtifactAsked, Carried, CarryAsked, FileMade, Pinned, TextSpan, Unit, VersionAsked, VersionSeen,
};

const MEDIA_TYPE: &str = "text/markdown";

struct History {
    document: DocumentId,
    name: String,
    revisions: Vec<(Version, Stamp)>,
}

/// Follow only the visible head's causes. An imported fork enters the history at its
/// import, not as a series of separate edits made to the head.
fn predecessor(
    act: &Act,
    document: DocumentId,
    id: OpId,
) -> Result<Option<(Version, Stamp)>, Refusal> {
    let key = document_op_key(document.entity, id);
    if let Some(row) = act.view.get(&key) {
        let op: DocumentOp = row.read().ok_or_else(no_such_note)?;
        return Ok((op.document == document && !op.opens_fork).then_some((op.cause, row.stamp)));
    }
    // Memory puts the birth text as a document edit, not an operation. Match the
    // link by its key as in core_memory::text_ops::link_id, not by the current entity stamp.
    let (_, birth) = act
        .view
        .scan(&key.table, &document.entity.0.to_stored())
        .into_iter()
        .find(|(key, row)| {
            row.kind.as_str() == "memory.document_edit" && OpId::of(&[b"legacy", key]) == id
        })
        .ok_or_else(no_such_note)?;
    Ok(Some((Version::default(), birth.stamp)))
}

/// Visit causes before their edits, in the frontier's stable id order for concurrent
/// branches. Record the resulting frontier once per act, even for a multi-operation insert.
fn revisions(
    act: &Act,
    document: DocumentId,
    head: Version,
) -> Result<Vec<(Version, Stamp)>, Refusal> {
    enum Step {
        Visit(OpId),
        Apply(OpId, Version, Stamp),
    }
    let mut todo: Vec<_> = head.heads.into_iter().map(Step::Visit).collect();
    let mut visited = BTreeSet::new();
    let mut frontier = BTreeSet::new();
    let mut revisions: Vec<(Version, Stamp)> = Vec::new();
    while let Some(step) = todo.pop() {
        match step {
            Step::Visit(id) => {
                if visited.insert(id)
                    && let Some((cause, stamp)) = predecessor(act, document, id)?
                {
                    todo.push(Step::Apply(id, cause.clone(), stamp));
                    todo.extend(cause.heads.into_iter().map(Step::Visit));
                }
            }
            Step::Apply(id, cause, stamp) => {
                for parent in cause.heads {
                    frontier.remove(&parent);
                }
                frontier.insert(id);
                if revisions
                    .last()
                    .is_some_and(|(_, prior)| prior.basis == stamp.basis)
                {
                    revisions.pop();
                }
                revisions.push((Version::of(frontier.iter().copied()), stamp));
            }
        }
    }
    Ok(revisions)
}

fn history(act: &Act, artifact: &RowKey) -> Result<History, Refusal> {
    let id = (artifact.table == TABLE_ENTITY)
        .then(|| Id::from_stored(&artifact.key))
        .flatten()
        .ok_or_else(no_such_note)?;
    // Cut by the person the answer is for, never by the calling pack.
    let note = act.note_read_by(id, act.answer_is_for())?;
    let document = DocumentId::head(EntityId(id));
    let (head, _) = act.core.memory().head_edited(act.view, document.entity);
    let revisions = revisions(act, document, head.ok_or_else(no_such_note)?)?;
    Ok(History {
        document,
        name: file_name(&note.body.label),
        revisions,
    })
}

impl History {
    fn note_text(&self, act: &Act, number: u64) -> Result<DocumentRead, Refusal> {
        let (version, _) = number
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.revisions.get(index))
            .ok_or_else(|| by_rule("no such version of the note"))?;
        act.core
            .memory()
            .read_at(act.view, self.document, Some(version))
            .ok_or_else(no_such_note)
    }
}

fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| if c.is_control() || c == '/' { ' ' } else { c })
        .collect();
    format!(
        "{}.md",
        if name.trim().is_empty() {
            "note"
        } else {
            name.trim()
        }
    )
}

pub fn versions(act: &Act, asked: ArtifactAsked) -> Result<Answer, Refusal> {
    let note = history(act, &asked.artifact)?;
    let mut versions = Vec::with_capacity(note.revisions.len());
    for (index, (_, stamp)) in note.revisions.iter().enumerate() {
        let number = index as u64 + 1;
        let text = note.note_text(act, number)?.text;
        versions.push(VersionSeen {
            number,
            hash: BlobHash::of(text.as_bytes()),
            bytes: text.len() as u64,
            before: (number > 1).then_some(number - 1),
            made_from: None,
            name: note.name.clone(),
            media_type: MEDIA_TYPE.into(),
            archived: false,
            writer: stamp.who,
            written: stamp.when,
        });
    }
    read(&versions)
}

fn locator(start: u64, end: u64) -> Vec<u8> {
    postcard::to_allocvec(&TextSpan { start, end }).expect("plain data")
}

/// The units of a note are its lines; a unit's locator is the span of its characters.
pub fn units(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let text = history(act, &asked.artifact)?
        .note_text(act, asked.version)?
        .text;
    let mut at = 0u64;
    let units: Vec<Unit> = text
        .split_inclusive('\n')
        .map(|line| {
            let (start, shown) = (at, line.trim_end_matches(['\n', '\r']));
            at += line.chars().count() as u64;
            Unit {
                locator: locator(start, start + shown.chars().count() as u64),
                text: Some(shown.to_owned()),
            }
        })
        .collect();
    read(&units)
}

/// A surviving run of character ids distinguishes repeated lines. A whole-text
/// rewrite can replace the ids too: only a unique match on both sides is unambiguous.
fn remap(before: &DocumentRead, after: &DocumentRead, span: TextSpan, limit: usize) -> Carried {
    if span.start >= span.end || span.end > before.places.len() as u64 {
        return Carried::Detached {
            text: None,
            offers: Vec::new(),
        };
    }
    let places = &before.places[span.start as usize..span.end as usize];
    let width = places.len() as u64;
    let moved = |start| {
        if start == span.start {
            Carried::Kept
        } else {
            Carried::Moved {
                locator: locator(start, start + width),
            }
        }
    };
    if let Some(at) = after.places.iter().position(|p| *p == places[0])
        && after.places[at..].starts_with(places)
    {
        return moved(at as u64);
    }
    let text: String = before
        .text
        .chars()
        .skip(span.start as usize)
        .take(places.len())
        .collect();
    let mut offers = Vec::new();
    if !text.trim().is_empty() {
        if let Some(at) = after.text.find(&text)
            && Some(at) == after.text.rfind(&text)
            && before.text.find(&text) == before.text.rfind(&text)
        {
            return moved(after.text[..at].chars().count() as u64);
        }
        let (mut byte, mut start) = (0, 0);
        for (at, _) in after.text.match_indices(&text).take(limit) {
            start += after.text[byte..at].chars().count() as u64;
            offers.push(locator(start, start + width));
            start += width;
            byte = at + text.len();
        }
    }
    Carried::Detached {
        text: Some(text),
        offers,
    }
}

pub fn carry(act: &Act, asked: CarryAsked) -> Result<Answer, Refusal> {
    let note = history(act, &asked.artifact)?;
    let before = note.note_text(act, asked.from)?;
    let after = note.note_text(act, asked.to)?;
    let span = postcard::from_bytes(&asked.locator)
        .map_err(|_| by_rule("a note locator is a text span"))?;
    read(&remap(&before, &after, span, asked.max_offers as usize))
}

pub fn file(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let note = history(act, &asked.artifact)?;
    let text = note.note_text(act, asked.version)?.text;
    read(&FileMade {
        name: note.name,
        media_type: MEDIA_TYPE.into(),
        bytes: text.into_bytes(),
    })
}

pub fn pin(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let text = history(act, &asked.artifact)?
        .note_text(act, asked.version)?
        .text;
    read(&Pinned::File {
        hash: BlobHash::of(text.as_bytes()),
        bytes: text.len() as u64,
    })
}
