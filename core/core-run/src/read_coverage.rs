//! Read coverage (kind `run.read_coverage`): how much of one source a try was asked to read and
//! how much of it the core's view served that try. One row per try and source, written once, in
//! the commit that closes the try; that commit's receipt names the row's key among what changed.
//! `asked` is told by the pack; `read` is witnessed by the core, from what the view served
//! (`run.served`), so the row is joined before those rows are dropped.
//!
//! Not stored, each worked out by a lens: the unread parts (asked less read); why a reader stopped
//! (the try's `closed_as`); the children (each child try writes its own row; the tree is the
//! record's parent). A try that did not close as ended counts as not read: its row still says
//! what it was served. A missing row means "not known", never "complete".

use crate::record::{Served, served};
use crate::rows::{TryRow, try_key};
use crate::{KIND_READ_COVERAGE, TABLE_READ_COVERAGE, TryId, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{Batch, Draft, Expected, RowKey, View, Want};
use serde::{Deserialize, Serialize};

/// Parts of one source: ranges `(from, up to)` in the source's unit, in order, none touching the
/// next. `None`: the whole source.
pub type Parts = Option<Vec<(u64, u64)>>;

/// The unit a source's parts are counted in.
// TRIAL[run-23]: "items of a set in key order" is not built: a served row does not say where it stood in the set as it was listed, and the closing view may hold another set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadUnit {
    BytesOfOneRow,
}

/// What a try was asked to read of one source, as its pack tells it at the close. For a root try
/// the default is the whole source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub source: RowKey,
    /// The version of the source the plan was made for: a served row of another version is not a
    /// read of this one.
    pub version: Id,
    pub parts: Parts,
}

/// The read coverage of one source by one try. The try is in the row's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadCoverage {
    pub source: RowKey,
    #[serde(with = "core_rows::form::id33")]
    pub version: Id,
    pub unit: ReadUnit,
    pub asked: Parts,
    pub read: Parts,
}

/// The ranges in order, those that touch or overlap made one; an empty range is left out.
pub(crate) fn merged(mut ranges: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    ranges.retain(|(from, up_to)| from < up_to);
    ranges.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::new();
    for (from, up_to) in ranges {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(up_to),
            _ => out.push((from, up_to)),
        }
    }
    out
}

/// What the view served of `source` at `version`: the whole row once it was served whole.
fn read_of(served: &[Served], source: &RowKey, version: Id) -> Parts {
    let of_source: Vec<&Served> = served.iter().filter(|s| s.key == *source && s.version == version).collect();
    if of_source.iter().any(|s| s.part.is_none()) {
        return None;
    }
    Some(merged(of_source.iter().filter_map(|s| s.part).collect()))
}

/// The source as a key prefix: its table, 0x00, its key's length, its key. A longer key never
/// matches a shorter one.
fn source_prefix(source: &RowKey) -> Vec<u8> {
    let mut key = source.table.as_str().as_bytes().to_vec();
    key.push(0);
    key.extend_from_slice(&(source.key.len() as u32).to_be_bytes());
    key.extend_from_slice(&source.key);
    key
}

/// Key: the source, its version, the try. One scan by source gives every try that read it.
pub fn read_coverage_key(source: &RowKey, version: Id, try_id: TryId) -> RowKey {
    let mut key = source_prefix(source);
    key.extend_from_slice(&version.to_stored());
    key.extend_from_slice(&try_id.0.to_stored());
    RowKey::new(TABLE_READ_COVERAGE, key)
}

/// Every try's read coverage of one source, in key order (the version, then the try).
pub fn read_coverage_of(view: &dyn View, source: &RowKey) -> Vec<(TryId, ReadCoverage)> {
    view.scan(&TABLE_READ_COVERAGE, &source_prefix(source))
        .into_iter()
        .filter_map(|(key, row)| {
            let try_id = Id::from_stored(key.get(key.len().checked_sub(33)?..)?)?;
            Some((TryId(try_id), row.read_in_form().ok()?))
        })
        .collect()
}

/// Joins the try's read coverage to `closing`, a batch that closes it: one row per source in
/// `asked`, with what the view served the try of that source. Each row must not exist: it is
/// written once. Nothing asked: the try reads no named source and the batch is given back as it
/// was. Refused for a batch that does not leave the try closed.
pub fn close_read(view: &dyn View, try_id: TryId, asked: &[Asked], closing: Batch) -> Result<Batch, Refusal> {
    let place = closing
        .wants
        .iter()
        .find_map(|want| match want {
            Want::Put(draft) if draft.key == try_key(try_id) => Some(draft),
            _ => None,
        })
        .filter(|draft| postcard::from_bytes::<TryRow>(&draft.body).is_ok_and(|tr| !tr.state().is_open()))
        .map(|draft| draft.place)
        .ok_or_else(|| Refusal::new(words::NOT_A_CLOSE, "read coverage is written in the commit that closes its try"))?;
    let served = served(view, try_id);
    asked.iter().try_fold(closing, |batch, asked| {
        let row = ReadCoverage {
            source: asked.source.clone(),
            version: asked.version,
            unit: ReadUnit::BytesOfOneRow,
            asked: asked.parts.clone().map(merged),
            read: read_of(&served, &asked.source, asked.version),
        };
        let key = read_coverage_key(&asked.source, asked.version, try_id);
        let draft = Draft::in_form(key.clone(), KIND_READ_COVERAGE, place, &row)
            .map_err(|e| Refusal::new(words::UNREADABLE_ROW, e.to_string()))?;
        Ok(batch.expect(key, Expected::Absent).put(draft))
    })
}
