//! The instructions of a definition as a tree of blocks: edited by stable id, judged whole and
//! rendered as one text.
//!
//! [`Definition::fork_tree`] is the one builder: the code that stores a version and the code that
//! reads one both go through it, and so does the old one-text document, as a single block.
//!
//! Beside it stands the block pool of a version, for the code that owns the version's rows.
//! [`Tree::stage`] stages each distinct text once, [`StagedBlocks::attach`] makes the new version's
//! form row their user, and [`BlockIndex::hydrate`] reads them back by that row's key. The row
//! keeps the [`BlockIndex`], which holds no text of a block.

use crate::forms::Definition;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ContentHash, CoreCalls};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fmt;

/// The id of the one block that the old one-text instructions become.
pub const LEGACY_ID: &str = "instructions";

/// One entry of a tree, as a caller writes it. The order of the fields is the wire's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Stable: an edit names the entry by it.
    pub id: String,
    /// The zone it stands in; `None`: the root.
    pub parent: Option<String>,
    /// Its position among its siblings, which stand in the order of (key, id).
    pub key: String,
    pub labels: Vec<String>,
    /// The text of a block; `None`: a zone, which holds entries.
    pub text: Option<String>,
}

/// One edit of a tree. The order of the variants is the wire's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    /// The block with this id gets this text; its id, position and labels stay.
    Replace(String, String),
    /// The entry with this id goes, and it alone: a zone goes in one save with what stands in it.
    Drop(String),
    /// A new entry.
    Add(Entry),
}

/// An entry as a version keeps it: the text of a block is named by its hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalEntry {
    pub id: String,
    pub parent: Option<String>,
    pub key: String,
    pub labels: Vec<String>,
    pub text: Option<ContentHash>,
}

/// A sound tree. Only [`Definition::fork_tree`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tree {
    /// Depth first, siblings by (key, id): one tree has one list, whatever order it was given in.
    pub entries: Vec<CanonicalEntry>,
    /// Each distinct text of its blocks, once.
    pub texts: BTreeMap<ContentHash, String>,
    /// The texts of its blocks in the order of `entries`, joined by one line feed.
    pub rendered: String,
}

impl Definition {
    /// The instruction tree after `edits`, or a refusal that says where it is malformed.
    ///
    /// The edits start from `entries`; `None` is a definition that still holds one text, which
    /// stands as the root block [`LEGACY_ID`], empty or not. They are applied in turn, and the tree
    /// is judged once, after the last of them. The definition itself is not changed.
    pub fn fork_tree(
        &self,
        entries: Option<Vec<Entry>>,
        edits: Vec<Edit>,
    ) -> Result<Tree, Refusal> {
        let one_text = || Entry {
            id: LEGACY_ID.into(),
            parent: None,
            key: LEGACY_ID.into(),
            labels: Vec::new(),
            text: Some(self.instructions.clone()),
        };
        let standing = edited(entries.unwrap_or_else(|| vec![one_text()]), edits)?;
        Ok(built(&walked(&standing)?))
    }
}

/// Where the caller wrote an entry or an edit. A refusal points there and repeats no word of it.
/// The edits come before the entries: of several places at fault, the edit is the one named.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct At(&'static str, usize);

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}]", self.0, self.1)
    }
}

type Placed = (At, Entry);

fn malformed(why: String) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("the instruction tree is malformed: {why}"),
    )
}

/// The entries that stand after the last edit, by id. Until then two may stand under one id, and an
/// edit names the one that has stood longest: a block added elsewhere under its own id and dropped
/// after that has moved, as when it is dropped first.
fn edited(entries: Vec<Entry>, edits: Vec<Edit>) -> Result<BTreeMap<String, Placed>, Refusal> {
    let mut standing: BTreeMap<String, VecDeque<Placed>> = BTreeMap::new();
    let given = entries.into_iter().map(Edit::Add).enumerate();
    let given = given.map(|(n, entry)| (At("entries", n), entry));
    let edits = edits.into_iter().enumerate();
    for (at, edit) in given.chain(edits.map(|(n, edit)| (At("edits", n), edit))) {
        let unknown = || malformed(format!("{at} names an id that no entry has"));
        match edit {
            Edit::Replace(id, text) => {
                let named = standing.get_mut(&id).and_then(VecDeque::front_mut);
                let (_, entry) = named.ok_or_else(unknown)?;
                let zone = || malformed(format!("{at} gives a text to a zone"));
                *entry.text.as_mut().ok_or_else(zone)? = text;
            }
            Edit::Drop(id) => {
                let named = standing.get_mut(&id).and_then(VecDeque::pop_front);
                named.ok_or_else(unknown)?;
            }
            Edit::Add(entry) => {
                let same_id = standing.entry(entry.id.clone()).or_default();
                same_id.push_back((at, entry));
            }
        }
    }
    let mut by_id = BTreeMap::new();
    for (id, same_id) in standing {
        let mut same_id = same_id.into_iter();
        let Some(placed) = same_id.next() else {
            continue;
        };
        if let Some((again, _)) = same_id.next() {
            let first = placed.0;
            return Err(malformed(format!("{first} and {again} have one id")));
        }
        by_id.insert(id, placed);
    }
    Ok(by_id)
}

/// The entries depth first, siblings by (key, id). The walk keeps its own stack: a tree may be as
/// deep as its author made it.
fn walked(standing: &BTreeMap<String, Placed>) -> Result<Vec<&Entry>, Refusal> {
    let mut inside: BTreeMap<Option<&str>, BTreeMap<(&str, &str), &Entry>> = BTreeMap::new();
    for (at, entry) in standing.values() {
        let zone = entry.parent.as_deref();
        if let Some(parent) = zone {
            let gone = || malformed(format!("{at} names a parent that is not in the tree"));
            let (_, parent) = standing.get(parent).ok_or_else(gone)?;
            if parent.text.is_some() {
                let why = format!("{at} stands in a block, and only a zone holds entries");
                return Err(malformed(why));
            }
        }
        let siblings = inside.entry(zone).or_default();
        siblings.insert((entry.key.as_str(), entry.id.as_str()), entry);
    }
    let mut order = Vec::with_capacity(standing.len());
    let mut next: Vec<Option<&Entry>> = vec![None];
    while let Some(entry) = next.pop() {
        order.extend(entry);
        let entries = inside.remove(&entry.map(|zone| zone.id.as_str()));
        let entries = entries.into_iter().flat_map(BTreeMap::into_values);
        next.extend(entries.rev().map(Some));
    }
    // Every parent is a zone of the tree, so what the walk did not reach hangs from a ring.
    let unreached = inside.into_values().flat_map(BTreeMap::into_keys);
    match unreached.map(|(_, id)| standing[id].0).min() {
        Some(at) => {
            let why = format!("{at} stands in zones that hold each other, apart from the root");
            Err(malformed(why))
        }
        None => Ok(order),
    }
}

/// The tree of entries that stand in the order of the walk.
fn built(order: &[&Entry]) -> Tree {
    let mut texts = BTreeMap::new();
    let mut blocks = Vec::new();
    let mut entries = Vec::with_capacity(order.len());
    for entry in order {
        let text = entry.text.as_ref().map(|text| {
            let hash = ContentHash::of(text.as_bytes());
            texts.entry(hash).or_insert_with(|| text.clone());
            blocks.push(text.as_str());
            hash
        });
        entries.push(CanonicalEntry {
            id: entry.id.clone(),
            parent: entry.parent.clone(),
            key: entry.key.clone(),
            labels: entry.labels.clone(),
            text,
        });
    }
    let rendered = blocks.join("\n");
    Tree {
        entries,
        texts,
        rendered,
    }
}

/// One text of a version's pool: the large bytes that hold it, and their length. The hash is the
/// text's [`ContentHash`] too: both are the plain hash of the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PooledText {
    pub blob: BlobHash,
    pub len: u64,
}

/// What a version's form row keeps of its tree: the entries, and where each distinct text is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockIndex {
    pub entries: Vec<CanonicalEntry>,
    pub texts: Vec<PooledText>,
}

/// The index of a tree whose texts THIS act staged: the one value that makes a row their user. An
/// index read back from a row is no such value, so a new version stages all its texts again.
#[derive(Debug)]
pub struct StagedBlocks(BlockIndex);

impl Tree {
    /// Stages each distinct text of the tree once, for the act that writes a version of it.
    pub fn stage(&self, core: &dyn CoreCalls) -> Result<StagedBlocks, Refusal> {
        let mut texts = Vec::with_capacity(self.texts.len());
        for text in self.texts.values() {
            let blob = core.stage_blob(text.as_bytes())?;
            let len = text.len() as u64;
            texts.push(PooledText { blob, len });
        }
        let entries = self.entries.clone();
        Ok(StagedBlocks(BlockIndex { entries, texts }))
    }
}

impl StagedBlocks {
    /// The index, for the body of the version's form row.
    pub fn index(&self) -> &BlockIndex {
        &self.0
    }

    /// The same batch, in which the row at `form` uses every text staged. `form` is the key of the
    /// new version's form row, which this batch puts.
    pub fn attach(self, batch: Batch, form: &RowKey) -> Batch {
        let texts = self.0.texts.into_iter();
        texts.fold(batch, |batch, text| batch.use_blob(form.clone(), text.blob))
    }
}

impl BlockIndex {
    /// The entries with their texts, as [`Definition::fork_tree`] takes them to render the version
    /// or to fork it. Each distinct text is read once, through `view`, by the key of the version's
    /// form row: a version the act is not shown gives none.
    pub fn hydrate(
        &self,
        core: &dyn CoreCalls,
        view: &dyn View,
        form: &RowKey,
    ) -> Result<Vec<Entry>, Refusal> {
        let unreadable = || {
            Refusal::new(
                words::STORED_UNREADABLE,
                "the stored blocks of a version are not the texts its index names",
            )
        };
        let mut texts = BTreeMap::new();
        for PooledText { blob, len } in &self.texts {
            let whole = ByteRange { from: 0, len: *len };
            let bytes = core.read_blob(view, form, blob, whole)?;
            let hash = ContentHash::of(&bytes);
            if hash.0 != blob.0 {
                return Err(unreadable());
            }
            let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
            texts.insert(hash, text);
        }
        let with_text = |entry: &CanonicalEntry| {
            let text = entry.text.map(|hash| texts.get(&hash).cloned());
            Ok(Entry {
                id: entry.id.clone(),
                parent: entry.parent.clone(),
                key: entry.key.clone(),
                labels: entry.labels.clone(),
                text: text.map(|text| text.ok_or_else(unreadable)).transpose()?,
            })
        };
        self.entries.iter().map(with_text).collect()
    }
}
