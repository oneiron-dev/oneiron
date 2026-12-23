//! A change of a view that is kept apart from it ([`ContextPatch`]): what the start of an agent changes of the view the
//! agent is given, block by block and field by field. One start says it in its call; a definition of an agent keeps it
//! beside what it says of the agent itself, for every start that selects the definition.
//!
//! A definition keeps it in blocks of its own document, one for each block of the view it speaks of: the words of a
//! text block stand in the document's text, where an erase reaches them, and all else in one cell. The ids and the cell
//! are of the pack whose kind the definition is, so whoever is shown the document finds them by that kind alone.
//!
//! Nothing here judges who is shown what: a change is read as any definition is ([`super::DefinitionReader`]).

use super::{
    Block, BlockId, BlockKind, Cut, Definition, DefinitionError, Field, FieldValue, Fields, Kept,
    Placed, Reference, Sparse,
};
use crate::declaration::ContentHash;
use core_base::hex;
use core_base::register::Name;
use core_rows::form;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What a start changes of the view its agent is given, and nothing else of it. Left out as text: nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextPatch {
    /// The very version of a view that all it leaves unsaid is taken from. `None`: from the view that is given, which is
    /// the one the starter was shown.
    pub pin: Option<Cut>,
    /// The rest is [`Sparse`]'s, by the same names.
    pub placed: Vec<Placed>,
    pub removed: BTreeSet<BlockId>,
    pub deleted: BTreeMap<BlockId, BTreeSet<Field>>,
    pub said: BTreeMap<BlockId, Fields>,
}

impl ContextPatch {
    /// The change as a layer lays it.
    pub fn says(&self) -> Sparse {
        Sparse {
            placed: self.placed.clone(),
            removed: self.removed.clone(),
            deleted: self.deleted.clone(),
            said: self.said.clone(),
        }
    }

    /// True where it changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == ContextPatch::default()
    }
}

/// The changes a version of a definition keeps, each made on what those before it left, and where they are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptPatches {
    /// The document of that definition, at its very cut.
    pub at: Reference,
    pub says: Vec<ContextPatch>,
}

/// What a start changes of a view, as the pack that keeps the definitions answers it beside its choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkedContext {
    /// The kind of view that is changed.
    pub view: Name,
    /// What the versions keep that the start is made of, the root first.
    pub kept: Vec<KeptPatches>,
    /// What the call says; it is laid last.
    pub call: Option<ContextPatch>,
}

/// The digest `changes` are held to wherever they are read again.
pub fn digest_of(changes: &[ContextPatch]) -> ContentHash {
    ContentHash::of(&postcard::to_allocvec(changes).expect("plain data"))
}

// ---------------------------------------------------------------------------------------------
// In a document
// ---------------------------------------------------------------------------------------------

/// What a change says of one block of the view, beside its words: the cell of the block that keeps it.
#[derive(Default, Serialize, Deserialize)]
struct Part {
    /// Where it is put, each with its place in the order of the change.
    placed: Vec<(u32, Placed)>,
    removed: bool,
    deleted: BTreeSet<Field>,
    said: Fields,
    /// Its words are said too: they are the text of the block that keeps this.
    words: bool,
}

/// What the ids of the blocks that keep changes begin with in a definition of `kind`, and the name of their cell. After
/// it stands the number of the change and, but for its pin, `/` and the block of the view.
fn own_names(kind: &Name) -> (String, String) {
    let pack = kind.as_str().split('.').next().unwrap_or_default();
    (format!("{pack}.context/"), format!("{pack}.value"))
}

/// `changes`, each made on what those before it left, as blocks of a definition kept as `kind`.
pub fn patches_as_blocks(
    kind: &Name,
    changes: &[ContextPatch],
) -> Result<(Vec<Block>, Kept), DefinitionError> {
    let (own, cell) = own_names(kind);
    let (mut blocks, mut kept) = (Vec::new(), Kept::new());
    let mut keep = |id: String, words: Option<FieldValue>, value: Vec<u8>| {
        let block = Block::new(&id, BlockKind::Text);
        let value = BTreeMap::from([(cell.clone(), hex::encode(&value))]);
        kept.insert(block.id.clone(), value);
        blocks.push(match words {
            Some(words) => block.with(words),
            None => block,
        });
    };
    for (number, change) in changes.iter().enumerate() {
        if let Some(pin) = &change.pin {
            keep(format!("{own}{number}"), None, form::encode(pin)?);
        }
        for (block, mut part) in parts(change) {
            let words = part.said.get(Field::Text).cloned();
            part.words = words.is_some();
            part.said.clear(Field::Text);
            let id = format!("{own}{number}/{}", block.0);
            keep(id, words, form::encode(&part)?);
        }
    }
    Ok((blocks, kept))
}

fn parts(change: &ContextPatch) -> BTreeMap<BlockId, Part> {
    let mut parts: BTreeMap<BlockId, Part> = BTreeMap::new();
    let mut of = |id: &BlockId, say: &dyn Fn(&mut Part)| {
        say(parts.entry(id.clone()).or_default());
    };
    for (place, placed) in (0_u32..).zip(&change.placed) {
        of(&placed.block, &|part| {
            part.placed.push((place, placed.clone()));
        });
    }
    for id in &change.removed {
        of(id, &|part| part.removed = true);
    }
    for (id, fields) in &change.deleted {
        of(id, &|part| part.deleted.clone_from(fields));
    }
    for (id, fields) in &change.said {
        of(id, &|part| part.said = fields.clone());
    }
    parts
}

/// The changes that `definition` keeps, in the order they are made in.
pub fn patches_in(definition: &Definition) -> Result<Vec<ContextPatch>, DefinitionError> {
    let (own, cell) = own_names(&definition.kind);
    type Put = BTreeMap<(u32, BlockId), Placed>;
    let mut changes: BTreeMap<u32, (ContextPatch, Put)> = BTreeMap::new();
    for block in &definition.blocks {
        let Some(id) = block.id.0.strip_prefix(&own) else {
            continue;
        };
        let unreadable = || DefinitionError::Unreadable {
            block: block.id.clone(),
            field: Field::Text,
        };
        let (number, of) = match id.split_once('/') {
            Some((number, of)) => (number, Some(BlockId::from(of))),
            None => (id, None),
        };
        let number = number.parse().map_err(|_| unreadable())?;
        let kept = definition.kept.get(&block.id);
        let value = kept.and_then(|kept| hex::decode_vec(kept.get(&cell)?));
        let value = value.ok_or_else(unreadable)?;
        let (change, put) = changes.entry(number).or_default();
        let Some(of) = of else {
            change.pin = Some(form::decode(&value)?);
            continue;
        };
        let mut part: Part = form::decode(&value)?;
        if part.words {
            let words = block.fields.get(Field::Text).cloned();
            let words = words.unwrap_or(FieldValue::Text(String::new()));
            part.said.set(words);
        }
        for (place, placed) in part.placed {
            put.insert((place, placed.block.clone()), placed);
        }
        if part.removed {
            change.removed.insert(of.clone());
        }
        if !part.deleted.is_empty() {
            change.deleted.insert(of.clone(), part.deleted);
        }
        if part.said != Fields::default() {
            change.said.insert(of, part.said);
        }
    }
    let changes = changes.into_values().map(|(change, put)| ContextPatch {
        placed: put.into_values().collect(),
        ..change
    });
    Ok(changes.collect())
}
