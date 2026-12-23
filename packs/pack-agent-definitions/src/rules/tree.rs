//! The instructions of a definition as a tree of blocks: edited by stable id, judged whole and
//! rendered as one text.
//!
//! [`Definition::fork_tree`] is the one builder: the code that stores a version and the code that
//! reads one both go through it, and so does the old one-text document, as a single block. It lays
//! nothing out itself: the shared planner of definitions (`core_pack_api::definition::resolve`)
//! says where each entry stands, and this module names the entry a refusal is about.
//!
//! Beside it stands the block pool of a version, for the code that owns the version's rows.
//! [`Tree::stage`] stages each distinct text once, [`StagedBlocks::attach`] makes the new version's
//! form row their user, and [`BlockIndex::hydrate`] reads them back by that row's key. The row
//! keeps the [`BlockIndex`], which holds no text of a block.

use crate::forms::Definition;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::definition::{
    Block, BlockId, BlockKind, Field, FieldValue, Fields, Layers, Placed, Room, Sparse, resolve,
};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ContentHash, CoreCalls};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
        let items = match entries {
            Some(entries) => entries.into_iter().map(Item::from).collect(),
            None => vec![Item::one_text(self.instructions.clone())],
        };
        planned(items, edits.into_iter().map(Change::from).collect()).map(|items| built(&items))
    }
}

/// One thing that stands in a definition: an entry of its instructions, or a block that a reader asks for when it
/// shows it. Both stand in one tree, in the one order of (key, id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub id: String,
    pub parent: Option<String>,
    pub key: String,
    pub labels: Vec<String>,
    pub what: What,
    /// What is said of how it is shown, and of a live block what it asks. An entry says nothing of it.
    pub fields: Fields,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum What {
    /// It holds others.
    Zone,
    Words(String),
    /// A query, a program or a reference. Nothing in this pack runs one: it is data here.
    Live(BlockKind),
}

/// [`Edit`], of anything that stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Replace(String, String),
    Drop(String),
    Add(Item),
}

impl Item {
    /// The one block that a definition of one text is.
    pub(crate) fn one_text(words: String) -> Item {
        Item {
            id: LEGACY_ID.into(),
            parent: None,
            key: LEGACY_ID.into(),
            labels: Vec::new(),
            what: What::Words(words),
            fields: Fields::default(),
        }
    }

    pub(crate) fn words(&self) -> Option<&str> {
        match &self.what {
            What::Words(words) => Some(words),
            What::Zone | What::Live(_) => None,
        }
    }

    /// Two entries were added under one id where nobody knew of the other: what the second says stands under what this
    /// one does.
    pub(crate) fn and_the_words_of(&mut self, other: &Item) {
        if let (What::Words(words), Some(others)) = (&mut self.what, other.words())
            && words != others
        {
            words.push('\n');
            words.push_str(others);
        }
    }

    /// The block it is to a reader of definitions.
    pub(crate) fn block(&self) -> Block {
        let mut fields = self.fields.clone();
        let kind = match &self.what {
            What::Zone => None,
            What::Words(words) => {
                fields.set(FieldValue::Text(words.clone()));
                Some(BlockKind::Text)
            }
            What::Live(kind) => Some(*kind),
        };
        let zone = self.parent.as_deref().map_or(BlockId::WHOLE, BlockId::from);
        let id = BlockId(self.id.clone());
        Block {
            id,
            kind,
            zone,
            fields,
        }
    }

    /// The entry it is; `None`: a live block, which no list of entries has a place for.
    pub(crate) fn entry(&self) -> Option<Entry> {
        (!matches!(self.what, What::Live(_))).then(|| Entry {
            id: self.id.clone(),
            parent: self.parent.clone(),
            key: self.key.clone(),
            labels: self.labels.clone(),
            text: self.words().map(str::to_owned),
        })
    }
}

impl From<Entry> for Item {
    fn from(entry: Entry) -> Item {
        Item {
            id: entry.id,
            parent: entry.parent,
            key: entry.key,
            labels: entry.labels,
            what: entry.text.map_or(What::Zone, What::Words),
            fields: Fields::default(),
        }
    }
}

/// A block says no key: it has its id for one.
impl From<Block> for Item {
    fn from(block: Block) -> Item {
        let mut fields = block.fields;
        let words = match fields.get(Field::Text) {
            Some(FieldValue::Text(words)) => words.clone(),
            _ => String::new(),
        };
        fields.clear(Field::Text);
        Item {
            key: block.id.0.clone(),
            id: block.id.0,
            parent: (!block.zone.is_whole()).then_some(block.zone.0),
            labels: Vec::new(),
            what: match block.kind {
                None => What::Zone,
                Some(BlockKind::Text) => What::Words(words),
                Some(kind) => What::Live(kind),
            },
            fields,
        }
    }
}

impl Change {
    /// The id of what it changes.
    pub(crate) fn id(&self) -> &str {
        match self {
            Change::Replace(id, _) | Change::Drop(id) => id,
            Change::Add(item) => &item.id,
        }
    }
}

impl From<Edit> for Change {
    fn from(edit: Edit) -> Change {
        match edit {
            Edit::Replace(id, words) => Change::Replace(id, words),
            Edit::Drop(id) => Change::Drop(id),
            Edit::Add(entry) => Change::Add(entry.into()),
        }
    }
}

/// The instructions as one text: the texts of the blocks in their order, joined by one line feed.
pub(crate) fn rendered(items: &[Item]) -> String {
    let texts: Vec<&str> = items.iter().filter_map(Item::words).collect();
    texts.join("\n")
}

/// Where the caller wrote an entry or an edit. A refusal points there and repeats no word of it.
/// The edits come before the entries: of several places at fault, the edit is the one named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct At(&'static str, usize);

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}]", self.0, self.1)
    }
}

pub(crate) fn malformed(why: String) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("the instruction tree is malformed: {why}"),
    )
}

/// What stands after the last change, in the one order: depth first, siblings by (key, id).
///
/// Here only the names are followed: which of the things given each change is of. Until the last change two may stand
/// under one id, and a change names the one that has stood longest: a block added elsewhere under its own id and
/// dropped after that has moved, as when it is dropped first. Where each stands, and what cannot stand where it asks
/// to, is the shared planner's to say ([`laid`]).
pub(crate) fn planned(items: Vec<Item>, changes: Vec<Change>) -> Result<Vec<Item>, Refusal> {
    let mut standing: BTreeMap<String, VecDeque<(At, Item)>> = BTreeMap::new();
    let given = items.into_iter().map(Change::Add).enumerate();
    let given = given.map(|(n, item)| (At("entries", n), item));
    let changes = changes.into_iter().enumerate();
    for (at, change) in given.chain(changes.map(|(n, change)| (At("edits", n), change))) {
        let unknown = || malformed(format!("{at} names an id that no entry has"));
        match change {
            Change::Replace(id, words) => {
                let named = standing.get_mut(&id).and_then(VecDeque::front_mut);
                let (_, item) = named.ok_or_else(unknown)?;
                if !matches!(item.what, What::Words(_)) {
                    return Err(malformed(format!("{at} gives a text to a zone")));
                }
                item.what = What::Words(words);
            }
            Change::Drop(id) => {
                let named = standing.get_mut(&id).and_then(VecDeque::pop_front);
                named.ok_or_else(unknown)?;
            }
            Change::Add(item) => {
                let same_id = standing.entry(item.id.clone()).or_default();
                same_id.push_back((at, item));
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
    laid(by_id)
}

/// `standing` as the shared planner orders it (`definition::resolve`), for a reader that is shown everything: one call
/// that lays every item at the top, then each in its zone. A live block is laid as what it is to a list, a place in the
/// order: nothing of it is asked here.
fn laid(mut standing: BTreeMap<String, (At, Item)>) -> Result<Vec<Item>, Refusal> {
    let block = |id: &str| BlockId(format!("={id}"));
    let first_in = |id: &str| BlockId(format!("<{id}"));
    let mut siblings: Vec<(&String, &Item)> =
        standing.iter().map(|(id, (_, item))| (id, item)).collect();
    siblings.sort_by(|(one, a), (other, b)| (&a.key, one).cmp(&(&b.key, other)));
    let mut call = Sparse::default();
    for (id, item) in &siblings {
        let is_zone = item.what == What::Zone;
        let placed = |block, kind, zone| Placed {
            block,
            new: true,
            kind,
            zone,
            after: Vec::new(),
        };
        let kind = (!is_zone).then_some(BlockKind::Text);
        call.placed.push(placed(block(id), kind, BlockId::WHOLE));
        // A plan lists what is shown: a zone is found in it by a mark that stands first in the zone.
        let shown = if is_zone {
            let mark = Some(BlockKind::Text);
            call.placed.push(placed(first_in(id), mark, block(id)));
            first_in(id)
        } else {
            block(id)
        };
        call = call.saying(&shown.0, FieldValue::Text(String::new()));
    }
    let mut before: BTreeMap<Option<&str>, BlockId> = BTreeMap::new();
    for (id, item) in &siblings {
        let zone = item.parent.as_deref();
        let first = zone.map(first_in);
        let after = before.insert(zone, block(id)).or(first);
        call.placed.push(Placed {
            block: block(id),
            new: false,
            kind: None,
            zone: zone.map_or(BlockId::WHOLE, block),
            after: after.into_iter().collect(),
        });
    }
    let layers = Layers {
        call,
        ..Layers::default()
    };
    let plan = resolve(&layers, &Room::default(), &|_| Ok(None))
        .map_err(|why| malformed(why.to_string()))?;
    let id_of = |block: &BlockId| block.0[1..].to_owned();
    let unplaced = plan.left_out.iter().filter_map(|left| left.path.last());
    let unplaced: BTreeSet<String> = unplaced.map(id_of).collect();
    for id in &unplaced {
        let (at, item) = &standing[id];
        let zone = item.parent.as_ref().and_then(|zone| standing.get(zone));
        match zone {
            None => {
                let why = format!("{at} names a parent that is not in the tree");
                return Err(malformed(why));
            }
            Some((_, zone)) if zone.what != What::Zone => {
                let why = format!("{at} stands in a block, and only a zone holds entries");
                return Err(malformed(why));
            }
            Some(_) => {}
        }
    }
    // The planner leaves one zone of a ring where it stood; all that hangs from that one is apart from the root.
    let apart = |path: &[BlockId]| path.iter().any(|block| unplaced.contains(&id_of(block)));
    let apart = plan.blocks.iter().filter(|block| apart(&block.path));
    let apart = apart.filter_map(|block| standing.get(&id_of(block.path.last()?)));
    if let Some(at) = apart.map(|(at, _)| *at).min() {
        let why = format!("{at} stands in zones that hold each other, apart from the root");
        return Err(malformed(why));
    }
    let order = plan.blocks.iter().filter_map(|block| block.path.last());
    let order: Vec<String> = order.map(id_of).collect();
    let items = order.iter().filter_map(|id| standing.remove(id));
    Ok(items.map(|(_, item)| item).collect())
}

/// `changes` as they fit `items`: for what was saved and is read again beside something that moved since, by a base
/// that is followed or by two saves joined. Nothing is refused, so what stands can be read and mended. What a change
/// names and is gone stays gone; what was added and has lost its zone stands at the top, where it is seen; what the
/// items hold in a zone that was dropped went with it.
pub(crate) fn fitting(items: &[Item], changes: Vec<Change>) -> Vec<Change> {
    let base: BTreeMap<&str, &Item> = items.iter().map(|item| (&*item.id, item)).collect();
    let mut dropped: BTreeSet<String> = BTreeSet::new();
    let (mut words, mut added) = (Vec::new(), Vec::new());
    for change in changes {
        match change {
            Change::Drop(id) if base.contains_key(&*id) => {
                dropped.insert(id);
            }
            Change::Drop(_) => {}
            Change::Replace(id, text) => words.push((id, text)),
            Change::Add(item) => added.push(item),
        }
    }
    let twice = added.iter().filter(|item| base.contains_key(&*item.id));
    dropped.extend(twice.map(|item| item.id.clone()));
    let zone = |item: &Item| (item.what == What::Zone).then(|| item.id.clone());
    loop {
        let stays = items.iter().filter(|item| !dropped.contains(&item.id));
        let zones: BTreeSet<String> = stays.clone().chain(&added).filter_map(zone).collect();
        let lost = |item: &&Item| item.parent.as_ref().is_some_and(|p| !zones.contains(p));
        let gone: Vec<String> = stays.filter(lost).map(|item| item.id.clone()).collect();
        if gone.is_empty() {
            let lost = added.iter_mut().filter(|item| lost(&&**item));
            lost.for_each(|item| item.parent = None);
            break;
        }
        dropped.extend(gone);
    }
    // Two saves joined can put two zones in each other: the first added of a ring stands at the top.
    loop {
        let stays = items.iter().filter(|item| !dropped.contains(&item.id));
        let parents: BTreeMap<&str, Option<&str>> = stays
            .chain(&added)
            .map(|item| (&*item.id, item.parent.as_deref()))
            .collect();
        let in_ring = |item: &Item| {
            let mut around = item.parent.as_deref();
            for _ in 0..parents.len() {
                match around {
                    None => return false,
                    Some(zone) if zone == item.id => return true,
                    Some(zone) => around = parents.get(zone).copied().flatten(),
                }
            }
            false
        };
        let Some(first) = added.iter().position(in_ring) else {
            break;
        };
        added[first].parent = None;
    }
    let is_text = |id: &str| base.get(id).is_some_and(|item| item.words().is_some());
    let words = words.into_iter();
    let words = words.filter(|(id, _)| is_text(id) && !dropped.contains(id));
    let words = words.map(|(id, text)| Change::Replace(id, text));
    let changes = dropped.iter().cloned().map(Change::Drop);
    changes
        .chain(words)
        .chain(added.into_iter().map(Change::Add))
        .collect()
}

/// The tree of the entries among `items`, which stand in their order.
fn built(items: &[Item]) -> Tree {
    let mut texts = BTreeMap::new();
    let entries = items.iter().filter_map(Item::entry).map(|entry| {
        let text = entry.text.map(|text| {
            let hash = ContentHash::of(text.as_bytes());
            texts.entry(hash).or_insert(text);
            hash
        });
        CanonicalEntry {
            id: entry.id,
            parent: entry.parent,
            key: entry.key,
            labels: entry.labels,
            text,
        }
    });
    let entries = entries.collect();
    let rendered = rendered(items);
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
