//! A Lens proposal is already a frozen JSON document. A pointer starts at that entity,
//! not at a second file created by exporting or uploading it.

use super::versions::{of_slot, slot_of};
use super::{LensBody, done, encode, no_such, no_such_entry};
use crate::forms::{
    ArtifactAsked, Carried, CarryAsked, EntryAsked, EntryMade, FileMade, LensFile, Pinned, Unit,
    VersionAsked, VersionSeen,
};
use crate::{fills, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, MemoryCalls, TABLE_ENTITY};
use core_pack_api::rows::store::{Batch, BlobHash, RowKey, Stamp, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::borrow::Cow;
use std::collections::BTreeMap;

const MEDIA_TYPE: &str = "application/vnd.oneiron.lens+json";

/// Only built from an entity and document shown by Memory at the call's place.
struct Artifact<'a> {
    name: String,
    first: String,
    versions: BTreeMap<u64, (EntityId, Stamp)>,
    view: &'a dyn View,
    memory: &'a dyn MemoryCalls,
}

impl<'a> Artifact<'a> {
    fn open(
        key: &RowKey,
        requested: &[u64],
        cx: &ActContext,
        view: &'a dyn View,
        memory: &'a dyn MemoryCalls,
    ) -> Result<Self, Refusal> {
        let absent = || no_such("lens");
        if key.table != TABLE_ENTITY {
            return Err(absent());
        }
        let id = EntityId(Id::from_stored(&key.key).ok_or_else(absent)?);
        let row = memory
            .read_row(view, key)
            .filter(|row| row.kind == kinds::LENS && row.place.is_inside(&cx.place))
            .ok_or_else(absent)?;
        let slot = row
            .read::<EntityBody>()
            .as_ref()
            .and_then(slot_of)
            .ok_or_else(absent)?;
        let first = memory.read_document(view, id).ok_or_else(absent)?;
        // The named freeze is always version 1. Later freezes of its slot at exactly this
        // place use the Gate's recording moment, not a rank that changes on withdrawal.
        // Never guess between simultaneous proposals or cross a different set of readers.
        let mut artifact = Self {
            name: format!("{}.lens.json", slot.view),
            first,
            versions: BTreeMap::from([(1, (id, row.stamp))]),
            view,
            memory,
        };
        // Reading or pinning the original needs no scan of other entities.
        if !requested.is_empty() && requested.iter().all(|&v| v == 1) {
            return Ok(artifact);
        }
        let filter = Filter {
            kinds: vec![kinds::LENS],
            inside: Some(row.place),
            ..Filter::default()
        };
        for seen in memory.read_rows(view, &TABLE_ENTITY, &filter, 0) {
            let next = seen.row;
            if next.place != row.place
                || next.readers != row.readers
                || next.stamp.when <= row.stamp.when
                || (!requested.is_empty() && !requested.contains(&next.stamp.when.0))
                || !next
                    .read::<EntityBody>()
                    .is_some_and(|body| of_slot(&body, &slot))
            {
                continue;
            }
            let id = EntityId(Id::from_stored(&seen.key.key).ok_or_else(absent)?);
            if artifact
                .versions
                .insert(next.stamp.when.0, (id, next.stamp))
                .is_some()
            {
                return Err(no_such("unambiguous version"));
            }
        }
        Ok(artifact)
    }

    fn document(&self, version: u64) -> Result<Cow<'_, str>, Refusal> {
        if version == 1 {
            return Ok(self.first.as_str().into());
        }
        let (id, _) = self
            .versions
            .get(&version)
            .ok_or_else(|| no_such("version"))?;
        self.memory
            .read_document(self.view, *id)
            .map(Into::into)
            .ok_or_else(|| no_such("version"))
    }

    fn file(self, version: u64) -> Result<FileMade, Refusal> {
        let text = if version == 1 {
            self.first
        } else {
            self.document(version)?.into_owned()
        };
        Ok(FileMade {
            name: self.name,
            media_type: MEDIA_TYPE.into(),
            bytes: text.into_bytes(),
        })
    }

    fn versions(&self) -> Result<Vec<VersionSeen>, Refusal> {
        let mut list = Vec::new();
        let mut before = None;
        for (&number, (_, stamp)) in &self.versions {
            let text = self.document(number)?;
            list.push(VersionSeen {
                number,
                hash: BlobHash::of(text.as_bytes()),
                bytes: text.len() as u64,
                before,
                made_from: None,
                name: self.name.clone(),
                media_type: MEDIA_TYPE.into(),
                archived: false,
                writer: stamp.who,
                written: stamp.when,
            });
            before = Some(number);
        }
        Ok(list)
    }
}

/// A validated tree has unique atom ids. The address includes the position in document
/// order, so moving a named node is distinguishable from leaving it in place.
struct Node {
    id: String,
    unit: Unit,
}

fn carry(from: &[Node], to: &[Node], asked: CarryAsked) -> Result<Carried, Refusal> {
    let old = from
        .iter()
        .find(|node| node.unit.locator == asked.locator)
        .ok_or_else(|| no_such("unit"))?;
    if let Some(same) = to
        .iter()
        .find(|node| node.id == old.id && node.unit.text == old.unit.text)
    {
        return Ok(if same.unit.locator == asked.locator {
            Carried::Kept
        } else {
            Carried::Moved {
                locator: same.unit.locator.clone(),
            }
        });
    }
    // Exact words without the node's identity are offers, never proof of a move.
    let offers = to
        .iter()
        .filter(|node| node.unit.text == old.unit.text)
        .take(asked.max_offers as usize)
        .map(|node| node.unit.locator.clone())
        .collect();
    Ok(Carried::Detached {
        text: old.unit.text.clone(),
        offers,
    })
}

impl LensBody {
    fn nodes(&self, cx: &ActContext, json: &str) -> Result<Vec<Node>, Refusal> {
        let file: LensFile = serde_json::from_str(json).map_err(|_| no_such("version"))?;
        let checked = self.checked(cx, &file)?;
        let mut pending = vec![checked.lens.root()];
        let mut nodes = Vec::new();
        while let Some(node) = pending.pop() {
            let id = node.id.as_str();
            let unit = Unit {
                locator: encode(&(nodes.len() as u64, id)),
                text: Some(node.fallback_text.as_str().to_owned()),
            };
            nodes.push(Node {
                id: id.to_owned(),
                unit,
            });
            pending.extend(node.children.iter().rev());
        }
        Ok(nodes)
    }

    pub(super) fn fill_artifact(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let open = |key: &RowKey, requested: &[u64]| {
            Artifact::open(key, requested, cx, view, core.memory())
        };
        if name == &fills::VERSIONS {
            let asked: ArtifactAsked = self.args(name, cx, input)?;
            return done(&open(&asked.artifact, &[])?.versions()?, Batch::new());
        }
        if name == &fills::CARRY {
            let asked: CarryAsked = self.args(name, cx, input)?;
            let artifact = open(&asked.artifact, &[asked.from, asked.to])?;
            let from = self.nodes(cx, &artifact.document(asked.from)?)?;
            let to = self.nodes(cx, &artifact.document(asked.to)?)?;
            return done(&carry(&from, &to, asked)?, Batch::new());
        }
        if name == &fills::ENTRY {
            let asked: EntryAsked = self.args(name, cx, input)?;
            let artifact = open(&asked.artifact, &[asked.version])?;
            if asked.path != artifact.name {
                return Err(Refusal::new(
                    words::NO_SUCH_ENTRY,
                    "no such entry in this lens",
                ));
            }
            let bytes = artifact.file(asked.version)?.bytes;
            return done(&EntryMade { bytes }, Batch::new());
        }
        if name != &fills::FILE && name != &fills::PIN && name != &fills::UNITS {
            return Err(no_such_entry(name));
        }
        let asked: VersionAsked = self.args(name, cx, input)?;
        let artifact = open(&asked.artifact, &[asked.version])?;
        if name == &fills::FILE {
            return done(&artifact.file(asked.version)?, Batch::new());
        }
        let text = artifact.document(asked.version)?;
        if name == &fills::UNITS {
            let units: Vec<_> = self
                .nodes(cx, &text)?
                .into_iter()
                .map(|node| node.unit)
                .collect();
            done(&units, Batch::new())
        } else {
            let pin = Pinned::File {
                hash: BlobHash::of(text.as_bytes()),
                bytes: text.len() as u64,
            };
            done(&pin, Batch::new())
        }
    }
}
