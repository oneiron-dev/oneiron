//! The filler of `artifacts.kind` for the kind `notes.note`: a note and a brief as an artifact. The forms of the
//! port are spelt again here from the names of the pack `artifacts`. A note has ONE version here, number 1, its
//! text as it stands: the versions of a document are the core's, and its door for a body is not joined.
// NAMES[artifacts]

use super::{Act, by_rule, read};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactAsked {
    pub artifact: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionAsked {
    pub artifact: RowKey,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSeen {
    pub number: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    pub before: Option<u64>,
    pub made_from: Option<VersionAsked>,
    pub name: String,
    pub media_type: String,
    pub archived: bool,
    pub writer: Id,
    pub written: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub locator: Vec<u8>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryAsked {
    pub artifact: RowKey,
    pub from: u64,
    pub to: u64,
    pub locator: Vec<u8>,
    pub max_offers: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Carried {
    Kept,
    Moved { locator: Vec<u8> },
    Detached { text: Option<String>, offers: Vec<Vec<u8>> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMade {
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pinned {
    File { hash: BlobHash, bytes: u64 },
    Tree { entries: Vec<TreeEntry> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    pub path: String,
    pub hash: BlobHash,
    pub bytes: u64,
}

/// A span of a note's text: a half-open span in characters, as a plain text file's locator is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpan {
    pub start: u64,
    pub end: u64,
}

const MEDIA_TYPE: &str = "text/markdown";

/// The note behind an artifact's key, with its text as it stands, at version 1.
fn note_text(act: &Act, artifact: &RowKey, version: Option<u64>) -> Result<(super::note::Note, String), Refusal> {
    let id = (artifact.table == TABLE_ENTITY).then(|| Id::from_stored(&artifact.key)).flatten().ok_or_else(super::no_such_note)?;
    // Cut by the person the answer is for, as the board's filler is: never by the calling pack.
    let note = act.note_read_by(id, act.answer_is_for())?;
    if version.is_some_and(|version| version != 1) {
        return Err(by_rule("a note has one version here, number 1: its text as it stands"));
    }
    let text = act.memory().read_document(act.view, EntityId(id)).ok_or_else(super::no_such_note)?;
    Ok((note, text))
}

fn file_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || c == '/' { ' ' } else { c }).collect();
    format!("{}.md", if name.trim().is_empty() { "note" } else { name.trim() })
}

pub fn versions(act: &Act, asked: ArtifactAsked) -> Result<Answer, Refusal> {
    let (note, text) = note_text(act, &asked.artifact, None)?;
    read(&vec![VersionSeen { number: 1, hash: BlobHash::of(text.as_bytes()), bytes: text.len() as u64, before: None, made_from: None, name: file_name(&note.body.label), media_type: MEDIA_TYPE.into(), archived: false, writer: note.row.stamp.who, written: note.row.stamp.when }])
}

/// The units of a note are its lines; a unit's locator is the span of its characters.
pub fn units(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let (_, text) = note_text(act, &asked.artifact, Some(asked.version))?;
    let mut at = 0u64;
    let units: Vec<Unit> = text.split_inclusive('\n').map(|line| {
        let (start, shown) = (at, line.trim_end_matches(['\n', '\r']));
        at += line.chars().count() as u64;
        Unit { locator: postcard::to_allocvec(&TextSpan { start, end: start + shown.chars().count() as u64 }).expect("plain data"), text: Some(shown.to_owned()) }
    }).collect();
    read(&units)
}

/// With one version, a carry is from it to itself: the same locator names the same unit.
pub fn carry(act: &Act, asked: CarryAsked) -> Result<Answer, Refusal> {
    note_text(act, &asked.artifact, Some(asked.from))?;
    note_text(act, &asked.artifact, Some(asked.to))?;
    read(&Carried::Kept)
}

pub fn file(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let (note, text) = note_text(act, &asked.artifact, Some(asked.version))?;
    read(&FileMade { name: file_name(&note.body.label), media_type: MEDIA_TYPE.into(), bytes: text.into_bytes() })
}

pub fn pin(act: &Act, asked: VersionAsked) -> Result<Answer, Refusal> {
    let (_, text) = note_text(act, &asked.artifact, Some(asked.version))?;
    read(&Pinned::File { hash: BlobHash::of(text.as_bytes()), bytes: text.len() as u64 })
}
