//! The compiled body of the import pack. A body does not write: it answers output bytes and a batch.
//!
//! Every row of the pack's own tables holds ids, hashes, counts, states and moments, never a word of the material:
//! the words are in the document (an Entity of Memory's, which an erase reaches) and in its large bytes.

pub(crate) mod adapters;
pub(crate) mod chunk;
mod corpus;
mod delta;
mod read;
mod run;
pub(crate) mod session;

use crate::declaration::declaration;
use crate::forms::{
    Adapter, Attach, BatchState, Counts, DescribeAsked, Described, Format, ItemState, RetractMode,
    RouteField, RouteMatch, RoutePreset, RouteRule, RouteTest, SourceNamed, SourceState,
    SourceStated, UploadNamed, UploadPut, Uploaded,
};
use crate::route::{self, RouteSet};
use crate::{keys, kinds, port, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, PowerRequirement, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A ceiling in code on one file handed in: it keeps the process alive and is no policy.
pub const UPLOAD_BYTES_CEILING: usize = 1 << 30;

/// A file handed in: the large bytes it uses, their length, who handed it in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UploadRow {
    pub len: u64,
    pub hash: BlobHash,
    pub by: Id,
    /// The documents landed from the file while a run kept it: the row is written from each of them (and from its
    /// source), so an erase of any takes the file. Ids alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub written_from: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SourceRow {
    pub adapter: Adapter,
    pub standing: bool,
    pub state: SourceState,
    pub by: Id,
    /// What a filler said of itself at the attach: it names the readers of its items. An item of such a source
    /// that comes with no reader is left out: it is never landed for the whole place on the filler's silence.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub names_its_readers: bool,
    /// The shipped rule set the source was attached with: its kinds, tags and projects ([`crate::route`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<RoutePreset>,
    /// The source's own routing rules, read before its preset's. Rules an Owner said at the attach: no word of
    /// the material.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route_rules: Vec<RouteRule>,
    /// The project (by name) of an item no rule routes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_project: Option<String>,
    /// What a missing item does to its document: archived, or kept readable with the ledger alone saying it is gone.
    #[serde(default, skip_serializing_if = "archives")]
    pub retract_mode: RetractMode,
}

fn archives(mode: &RetractMode) -> bool {
    *mode == RetractMode::Archive
}

/// A ceiling in code on the rules one source or the Setting carries, and on the values of one test.
pub const ROUTE_RULES_CEILING: usize = 256;
/// A ceiling in code on the bytes of one word of a rule (a value, a tag, a project's name).
pub const ROUTE_WORD_BYTES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BatchRow {
    pub source: Id,
    pub by: Id,
    pub at: Moment,
    pub counts: Counts,
    pub complete: bool,
    pub state: BatchState,
    /// Conversation and session ids where the keeper landed new messages in this run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keeper_sessions: Vec<(Id, Id)>,
}

/// The version an item had before the batch that wrote its row last: what that batch's undo brings back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Earlier {
    pub document: Id,
    pub batch: Id,
    /// The `grew` of the row it names: that batch grew the document (its undo cuts it), not landed it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grew: bool,
}

/// One item of a source, keyed by the source and the source's own id of it (as a fingerprint: the id itself, a
/// path or a title, is content and is not kept here). Ids and a state alone: the row stays after an erase of the
/// document, and by it the erased item does not land again from this source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ItemRow {
    /// The document the item's newest version became.
    pub document: Id,
    pub state: ItemState,
    /// The batch that wrote this row last.
    pub batch: Id,
    /// What that batch's undo brings back: the version it archived, or for a retraction the same document with
    /// the batch that had landed it.
    pub before: Option<Earlier>,
    /// The `before` of the rows this one replaced, oldest first: each undo takes the last one out again, so
    /// batches undone in order walk back one version at a time. Ids alone, as the rest of the row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub older: Vec<Earlier>,
    /// The batch GREW the document (one version more of the same document): its undo cuts it back to the version
    /// before. A fact kept when the batch writes the row, never read from the row's shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grew: bool,
    /// The tombstone of an item its source no longer gives: when the retraction found it gone, and the hash its
    /// text had then. Both go when the item lands again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retracted_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_hash: Option<ContentHash>,
    /// The retraction archived nothing: the source keeps the documents of its missing items
    /// ([`RetractMode::Keep`]), or the document was put away before. Its return and its undo restore nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// The number of the rolling draft that stands as this item (`...-DRAFT-<n>`): a lower one does not land.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<u32>,
}

impl ItemRow {
    /// Every earlier state of the item this row remembers, oldest first.
    fn history(&self) -> impl DoubleEndedIterator<Item = &Earlier> {
        self.older.iter().chain(&self.before)
    }

    fn chain(&self) -> Vec<Earlier> {
        self.history().cloned().collect()
    }

    /// This row as the version a later batch's undo brings back.
    pub fn earlier(&self) -> Earlier {
        Earlier {
            document: self.document,
            batch: self.batch,
            grew: self.grew,
        }
    }
}

/// An item's row as the view gave it, with its version.
pub(crate) struct Kept {
    pub row: ItemRow,
    pub version: Id,
}

impl std::ops::Deref for Kept {
    type Target = ItemRow;
    fn deref(&self) -> &ItemRow {
        &self.row
    }
}

/// What a run compares an item's words with, keyed under the document it became (`<id>/landed`), so that the
/// document's erase takes it: the hash of the document's text as it landed, and the hash a filler listed for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LandedRow {
    pub hash: ContentHash,
    pub listed: Option<ContentHash>,
    /// The digest of everything the source gave for the item (its title, its text, its original bytes): what a
    /// run compares to call an item known. `hash`, of the text alone, stays the baseline of a person's edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<ContentHash>,
    /// The side list of a document of turns: (segment id, model) for each turn whose source states its model. Kept
    /// here and not in the document, so a run that states it keeps the document's version and bytes, and the
    /// document's erase takes it with the row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<(String, String)>,
    /// The versions of a document of turns, oldest first: the batch that landed each and how many turns it holds.
    /// A run whose turns only grew adds one (`Ran::grown`); empty for a document landed before they were kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<VersionRow>,
    /// The chunks this version's text is cut into, in order: which rows of `import.chunk` are its own. A chunk
    /// whose words the next version keeps is the same row there. Hashes and ids alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chunks: Vec<ChunkRow>,
    /// The SHA-256 of the file the version landed from, where a host's folder delta gave one: what the host's
    /// manifest names the file by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<[u8; 32]>,
}

/// One chunk of a landed version: its name (`{hash of its text}:{occurrence}`), that hash, and its Entity, with
/// what the Entity's id is made from beside its item: the batch that first landed it and its place in that version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChunkRow {
    pub segment: String,
    pub hash: ContentHash,
    pub chunk: Id,
    pub born: Id,
    pub ordinal: u32,
}

/// A project's repository, by the name the Git organ serves it under. Keyed by the project, at the project's own
/// place. A name, an id, a flag and who bound it: where the repository's files are is no word of the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RepoBindingRow {
    pub project: Id,
    pub repo_name: String,
    pub read_only: bool,
    pub by: Id,
}

pub(crate) fn repo_binding_key(project: Id) -> RowKey {
    RowKey::by_id(kinds::REPO_BINDING, project)
}

/// One version of a document of turns: version N holds the first `turns` turns of every later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VersionRow {
    pub batch: Id,
    pub turns: u32,
}

/// A tool call found in the history a document was landed from: the turn that made it and the tool's name. Keyed
/// under the document (`<id>/call/<n>`), so that the document's erase takes it. Nothing reads it but `import.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FoundRow {
    pub turn: u32,
    pub tool: String,
}

pub(crate) const FOUND_UNDER: &[u8] = b"/call/";

pub(crate) fn found_key(document: Id, n: u32) -> RowKey {
    RowKey::new(
        kinds::FOUND_CALL,
        [
            document.to_stored().as_slice(),
            FOUND_UNDER,
            &n.to_be_bytes(),
        ]
        .concat(),
    )
}

/// The stable segment id of a document's turn: its item (the page of `Read::Document`'s ids) and its place.
pub(crate) fn turn_segment(page: &str, turn: u32) -> String {
    crate::normalized::docs_extraction_id("import", page, &format!("turn/{turn}"))
}

pub(crate) fn landed_key(document: Id) -> RowKey {
    RowKey::new(
        kinds::LANDED,
        [document.to_stored().as_slice(), b"/landed"].concat(),
    )
}

pub(crate) fn document_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

pub(crate) fn source_key(source: Id) -> RowKey {
    RowKey::by_id(kinds::SOURCE, source)
}

/// The key of an item: its source first, so that one source's items are one prefix.
pub(crate) fn item_key(source: Id, item: Id) -> RowKey {
    RowKey::new(kinds::ITEM, [source.to_stored(), item.to_stored()].concat())
}

pub(crate) fn item_id(source: Id, own_id: &str) -> Id {
    Id::of(
        purposes::ITEM_KEY,
        &[&source.to_stored(), own_id.as_bytes()],
    )
}

pub(crate) fn refuse<T>(word: Name, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(word, why.into()))
}

pub(crate) fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    })
}

/// Whether an upload at this act's place is readable by this caller (`Bytes`), absent at this
/// place (`Missing`), or held by another importer without Owner access (`NotTheirs`).
pub(crate) enum UploadAccess {
    Bytes(RowKey, Vec<u8>),
    Missing,
    NotTheirs,
}

/// What the body reads through: the act's context, its narrowed view and the core's calls.
pub(crate) struct Act<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    /// Where this act reads and writes the pack's rows: the call's place; for the pack's own job, which is judged
    /// for the whole vault, the place of the source it rescans (a row its view gave it in this act).
    pub place: Place,
}

impl Act<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.decl
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// The pack's own job, as the core started it: inside the pack's own act, another pack's body that calls back
    /// into the pack chose its arguments, and is not the job.
    pub fn own_job(&self) -> bool {
        self.cx.is_own_act_of(&crate::PACK) && !self.core.called_by_a_body()
    }

    /// The proved writer of this act and its moment, for every row the act writes.
    pub fn writer(&self) -> WriteContext {
        WriteContext {
            writer: self.core.memory().writer().unwrap_or(Writer {
                id: self.cx.actor.id,
                class: WriterClass::Outside,
            }),
            at: self.cx.at,
        }
    }

    /// A row of one of the pack's own tables, in its stored form by name, at the act's place.
    pub fn row<T: Serialize>(&self, key: RowKey, kind: Name, value: &T) -> Result<Draft, Refusal> {
        Draft::in_form(key, kind.clone(), self.place, value).or_else(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                format!("a row of {kind} does not encode"),
            )
        })
    }

    /// A row of the pack's own by its key, as this act's view gives it and inside the act's place: a row out of
    /// reach is one that is not there.
    pub fn own<T: Serialize + DeserializeOwned>(&self, key: &RowKey) -> Option<T> {
        self.placed(key).map(|(_, value)| value)
    }

    /// [`Act::own`] with the place the row stands at.
    pub fn placed<T: Serialize + DeserializeOwned>(&self, key: &RowKey) -> Option<(Place, T)> {
        let row = self
            .view
            .get(key)
            .filter(|row| row.place.is_inside(&self.place))?;
        Some((row.place, row.read_in_form().ok()?))
    }

    /// This act at a place inside its own: the place of the source or the batch it works on. What a run lands
    /// stands where its source stands, never at the wider place of the call.
    pub fn at(&self, place: Place) -> Act<'_> {
        Act {
            decl: self.decl,
            cx: self.cx,
            view: self.view,
            core: self.core,
            place,
        }
    }

    pub fn is_theirs(&self, by: Id) -> bool {
        by == self.cx.actor.id || self.core.grant_basis().is_granted()
    }

    /// What a person handed in, attached or ran is theirs: it is taken, detached, discarded or undone by that
    /// person or with Owner access, whoever else holds the verb. The pack's own job takes nothing of a person's.
    pub fn theirs(&self, by: Id, what: &str) -> Result<(), Refusal> {
        if self.is_theirs(by) {
            return Ok(());
        }
        refuse(
            words::NOT_THE_IMPORTERS,
            format!("{what} is another importer's: its importer or an Owner does this"),
        )
    }

    /// Every row of one of the pack's own tables under a prefix, inside the call's place, with the rest of its key.
    pub fn own_under<T: Serialize + DeserializeOwned>(
        &self,
        table: &Name,
        prefix: &[u8],
    ) -> Vec<(Vec<u8>, T)> {
        let rows = self.view.scan(table, prefix).into_iter();
        rows.filter(|(_, row)| row.place.is_inside(&self.place))
            .filter_map(|(key, row)| Some((key[prefix.len()..].to_vec(), row.read_in_form().ok()?)))
            .collect()
    }

    /// What stands of a landed document's words. `None` once the document was erased or deleted: the row went
    /// with it.
    pub fn landed(&self, document: Id) -> Option<LandedRow> {
        self.own(&landed_key(document))
    }

    /// The items of one source, by their id, each with the version a batch expects when it writes the row again.
    pub fn ledger(&self, source: Id) -> BTreeMap<Id, Kept> {
        let prefix = source.to_stored();
        let rows = self
            .view
            .scan(&kinds::ITEM, &prefix)
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&self.place));
        rows.filter_map(|(key, row)| {
            Some((
                Id::from_stored(&key[prefix.len()..])?,
                Kept {
                    version: row.version(),
                    row: row.read_in_form().ok()?,
                },
            ))
        })
        .collect()
    }

    /// An item's row in a batch, expected as this act read it (absent, or at that version): of two runs of one
    /// source at one moment the second is refused stale, so no item lands twice.
    pub fn put_item(
        &self,
        batch: Batch,
        source: Id,
        item: Id,
        read: Option<&Kept>,
        row: &ItemRow,
    ) -> Result<Batch, Refusal> {
        let key = item_key(source, item);
        let expected = read.map_or(Expected::Absent, |kept| Expected::Version(kept.version));
        Ok(batch
            .expect(key.clone(), expected)
            .put(self.row(key, kinds::ITEM, row)?))
    }

    /// True while the view gives the document: not archived, not erased, not out of this reader's reach.
    pub fn stands(&self, document: Id) -> bool {
        self.view.get(&document_key(document)).is_some()
    }

    /// One bound of `import.parse.bounds`: the value in force. One the map does not name is not set, and is no bound;
    /// one that is no count lets nothing through.
    pub fn bound(&self, name: &str) -> usize {
        let set = match self.cx.settings.get(&keys::PARSE_BOUNDS) {
            None => None,
            Some(Value::Map(bounds)) => bounds.get(name),
            Some(_) => return 0,
        };
        set.map_or(usize::MAX, |value| {
            let count = value.as_int().and_then(|n| usize::try_from(n).ok());
            count.unwrap_or(0)
        })
    }

    /// `import.archive.entries_ask`: the most entries an archive may declare. No cap while nobody has set one; one
    /// that is no count lets nothing through.
    pub fn archive_entries(&self) -> u64 {
        match self.cx.settings.get(&keys::ARCHIVE_ENTRIES_ASK) {
            None | Some(Value::Absent) => u64::MAX,
            Some(set) => set
                .as_int()
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(0),
        }
    }

    pub fn tools_land(&self) -> bool {
        self.cx
            .settings
            .get(&keys::TOOLS_LAND)
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }

    /// Look up an upload standing AT this act's place and authorize this caller before reading its
    /// bytes. Absent and unauthorized uploads stay distinct as [`UploadAccess`] variants so writes
    /// refuse each by its word while `import.plan` answers the same empty plan for both.
    pub fn upload_access(&self, upload: Id) -> Result<UploadAccess, Refusal> {
        let key = RowKey::by_id(kinds::UPLOAD, upload);
        let Some((_, row)) = self
            .placed::<UploadRow>(&key)
            .filter(|(place, _)| *place == self.place)
        else {
            return Ok(UploadAccess::Missing);
        };
        if !self.is_theirs(row.by) {
            return Ok(UploadAccess::NotTheirs);
        }
        let bytes = self.core.read_blob(
            self.view,
            &key,
            &row.hash,
            core_pack_api::rows::store::ByteRange {
                from: 0,
                len: row.len,
            },
        )?;
        Ok(UploadAccess::Bytes(key, bytes))
    }

    /// The bytes of an upload this act's view gives, when the upload stands AT the act's place (a run's place is
    /// its source's: a file handed in at a narrower place is no upload of a wider source) and is the caller's own
    /// or the act has Owner access.
    pub fn upload_bytes(&self, upload: Id) -> Result<(RowKey, Vec<u8>), Refusal> {
        match self.upload_access(upload)? {
            UploadAccess::Bytes(key, bytes) => Ok((key, bytes)),
            UploadAccess::Missing => refuse(
                words::NO_SUCH_UPLOAD,
                "no upload with that id at this place: a file is handed in at the place of the source that reads it",
            ),
            UploadAccess::NotTheirs => refuse(
                words::NOT_THE_IMPORTERS,
                "the upload is another importer's: its importer or an Owner does this",
            ),
        }
    }

    fn upload_put(&self, args: UploadPut) -> Result<Answer, Refusal> {
        if args.bytes.is_empty() || args.bytes.len() > UPLOAD_BYTES_CEILING {
            return refuse(
                words::OVER_CEILING,
                format!(
                    "a file handed in has at least one byte and at most {UPLOAD_BYTES_CEILING} (the ceiling of one upload)"
                ),
            );
        }
        let upload = Id::of(purposes::UPLOAD, &[&self.cx.act.to_stored()]);
        let key = RowKey::by_id(kinds::UPLOAD, upload);
        let len = args.bytes.len() as u64;
        let hash = self.core.stage_blob(&args.bytes)?;
        let row = self.row(
            key.clone(),
            kinds::UPLOAD,
            &UploadRow {
                len,
                hash,
                by: self.cx.actor.id,
                written_from: Vec::new(),
            },
        )?;
        done(
            &Uploaded { upload, len },
            Batch::new().put(row).use_blob(key, hash),
        )
    }

    fn upload_discard(&self, args: UploadNamed) -> Result<Answer, Refusal> {
        let key = RowKey::by_id(kinds::UPLOAD, args.upload);
        let Some(row) = self.own::<UploadRow>(&key) else {
            return refuse(
                words::NO_SUCH_UPLOAD,
                "no upload with that id at this place",
            );
        };
        self.theirs(row.by, "the upload")?;
        done(
            &Uploaded {
                upload: args.upload,
                len: row.len,
            },
            Batch::new().delete(key),
        )
    }

    /// A shipped adapter is attached as it is named. A filler is asked to describe itself first: a pack that does
    /// not fill the port is no adapter, and a source that cannot stay attached is not attached as standing.
    fn source_attach(&self, args: Attach) -> Result<Answer, Refusal> {
        let source = Id::of(purposes::SOURCE, &[&self.cx.act.to_stored()]);
        let mut names_its_readers = false;
        // An attach that states rules names them with its adapter; the source is kept as the format's, and the
        // rules as its own.
        let (adapter, asked) = match args.adapter {
            Adapter::Routed { format, route } => (Adapter::Shipped(format), route),
            plain => (plain, crate::forms::SourceRoute::default()),
        };
        match &adapter {
            Adapter::Shipped(_) | Adapter::Routed { .. } => {}
            Adapter::Filler(pack) => match run::ask::<Described>(
                self,
                pack,
                port::DESCRIBE,
                encode(&DescribeAsked { source }),
            )? {
                Err(held) => return Ok(Answer::waiting_on(held)),
                Ok(described) if args.standing && !described.can_stay_attached => {
                    return refuse(
                        words::CANNOT_STAY_ATTACHED,
                        format!(
                            "the source of the pack {pack} says it cannot stay attached: attach it for one run"
                        ),
                    );
                }
                Ok(described) => names_its_readers = described.names_its_readers,
            },
        }
        check_rules(&asked.rules)?;
        if asked
            .default_project
            .as_ref()
            .is_some_and(|name| name.trim().is_empty() || name.len() > ROUTE_WORD_BYTES)
        {
            return refuse(
                words::OVER_CEILING,
                format!("a project's name has 1 to {ROUTE_WORD_BYTES} bytes"),
            );
        }
        let row = SourceRow {
            adapter,
            standing: args.standing,
            state: SourceState::Attached,
            by: self.cx.actor.id,
            names_its_readers,
            preset: asked.preset,
            route_rules: asked.rules,
            default_project: asked.default_project,
            // Said at the attach, else the preset's own, else a missing item's document is archived.
            retract_mode: asked
                .retract_mode
                .or_else(|| {
                    asked
                        .preset
                        .map(|preset| route::preset(preset).retract_mode)
                })
                .unwrap_or_default(),
        };
        done(
            &SourceStated {
                source,
                state: row.state,
            },
            Batch::new().put(self.row(source_key(source), kinds::SOURCE, &row)?),
        )
    }

    /// The rules in force for one source: its own first, then its preset's, then the vault's (`import.route.rules`).
    /// `None` where nobody said any: what the source gives lands as it states it.
    pub fn route_of(&self, source: &SourceRow) -> Option<RouteSet> {
        let vault = self.vault_rules();
        if source.preset.is_none()
            && source.route_rules.is_empty()
            && source.default_project.is_none()
            && vault.is_empty()
        {
            return None;
        }
        let mut set = source.preset.map(route::preset).unwrap_or_default();
        let preset = std::mem::take(&mut set.rules);
        set.rules = source
            .route_rules
            .iter()
            .cloned()
            .chain(preset)
            .chain(vault)
            .collect();
        if source.default_project.is_some() {
            set.default_project = source.default_project.clone();
        }
        set.retract_mode = source.retract_mode;
        Some(set)
    }

    /// `import.route.rules` as rules: a list of maps, each `{field, contains | starts_with | equals | shape, project,
    /// tag}` (`field` is `name`, `text`, `type` or `tag`; `name` where it is not said). An entry that does not read
    /// as one routes nothing: a rule is never guessed.
    fn vault_rules(&self) -> Vec<RouteRule> {
        let Some(Value::List(entries)) = self.cx.settings.get(&keys::ROUTE_RULES) else {
            return Vec::new();
        };
        let word = |value: &Value| {
            value
                .as_text()
                .map(str::to_owned)
                .or_else(|| value.as_name().map(|name| name.as_str().to_owned()))
                .filter(|text| !text.trim().is_empty() && text.len() <= ROUTE_WORD_BYTES)
        };
        let words = |value: &Value| match value {
            Value::List(values) => values.iter().filter_map(word).collect::<Vec<_>>(),
            one => word(one).into_iter().collect(),
        };
        entries
            .iter()
            .take(ROUTE_RULES_CEILING)
            .filter_map(|entry| {
                let entry = entry.as_map()?;
                let field = match entry.get("field").and_then(word).as_deref() {
                    None | Some("name") => RouteField::Name,
                    Some("text") | Some("sniff") => RouteField::Sniff,
                    Some("type") => RouteField::Type,
                    Some("tag") => RouteField::Tag,
                    Some(_) => return None,
                };
                let (is, values) = [
                    ("contains", RouteMatch::Contains),
                    ("starts_with", RouteMatch::StartsWith),
                    ("equals", RouteMatch::Equals),
                    ("shape", RouteMatch::Shape),
                ]
                .into_iter()
                .find_map(|(key, is)| Some((is, words(entry.get(key)?))))?;
                let project = entry.get("project").and_then(word);
                let tags = entry.get("tag").map(words).unwrap_or_default();
                if values.is_empty() || (project.is_none() && tags.is_empty()) {
                    return None;
                }
                Some(RouteRule {
                    when: vec![RouteTest {
                        field,
                        is,
                        values: values.into_iter().take(ROUTE_RULES_CEILING).collect(),
                        not: false,
                    }],
                    project,
                    tags,
                })
            })
            .collect()
    }

    /// A detach keeps every row the source brought; a run of a detached source is refused.
    fn source_detach(&self, args: SourceNamed) -> Result<Answer, Refusal> {
        let key = source_key(args.source);
        let Some((place, mut row)) = self.placed::<SourceRow>(&key) else {
            return refuse(
                words::NO_SUCH_SOURCE,
                "no source with that id at this place",
            );
        };
        self.theirs(row.by, "the source")?;
        row.state = SourceState::Detached;
        done(
            &SourceStated {
                source: args.source,
                state: row.state,
            },
            Batch::new().put(self.at(place).row(key, kinds::SOURCE, &row)?),
        )
    }
}

/// The rules a source is attached with are bounded: their count, and the bytes of each word in them.
fn check_rules(rules: &[RouteRule]) -> Result<(), Refusal> {
    let short = |text: &String| !text.is_empty() && text.len() <= ROUTE_WORD_BYTES;
    let fits = rules.len() <= ROUTE_RULES_CEILING
        && rules.iter().all(|rule| {
            rule.when.len() <= ROUTE_RULES_CEILING
                && rule.tags.len() <= route::TAGS_CEILING
                && rule.tags.iter().all(short)
                && rule.project.as_ref().is_none_or(short)
                && rule.when.iter().all(|test| {
                    !test.values.is_empty()
                        && test.values.len() <= ROUTE_RULES_CEILING
                        && test.values.iter().all(short)
                })
        });
    if fits {
        return Ok(());
    }
    refuse(
        words::OVER_CEILING,
        format!(
            "a source carries at most {ROUTE_RULES_CEILING} routing rules, each of at most {ROUTE_RULES_CEILING} tests and values, and every word of one has 1 to {ROUTE_WORD_BYTES} bytes"
        ),
    )
}

/// True for the adapter a host's folder deltas feed: its material comes by `import.folder.delta`, never by a run.
pub(crate) fn takes_deltas(adapter: &Adapter) -> bool {
    matches!(adapter, Adapter::Shipped(Format::FolderDelta))
}

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from there.
#[derive(Clone, Debug)]
pub struct ImportBody {
    declaration: Declaration,
    pin: Pin,
}

impl ImportBody {
    pub fn new() -> ImportBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ImportBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// Production delta selection for resumed/growing sessions: compares normalized `ParsedMessage`
    /// JSON objects extended with `parts` and `model` by `(platformSource, messageId/aliases)`,
    /// checking `role`, `speakerId`, `content`, and ordered `parts` (not `conversationId`,
    /// `occurredAt`, or `recordedAt`), returning zero-based incoming positions to land in order.
    pub fn session_delta(
        &self,
        known: &[serde_json::Value],
        incoming: &[serde_json::Value],
    ) -> Vec<usize> {
        crate::session::session_delta(known, incoming)
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args` as the form.
    fn args_of<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let args = frame_args(&self.declaration, verb, cx, input)?;
        decode_args(verb, &args)
    }
}

fn frame_args(
    declaration: &Declaration,
    name: &Name,
    cx: &ActContext,
    input: &[u8],
) -> Result<Vec<u8>, Refusal> {
    let verb = declaration
        .verbs
        .iter()
        .find(|v| &v.name == name)
        .ok_or_else(|| no_such_entry(name))?;
    Ok(read_input(verb, &cx.place, input)?.args)
}

fn decode_args<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).or_else(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            format!("the arguments of {verb} do not read as its input form"),
        )
    })
}

/// Every row used to select power must be visible here and bound at the
/// version that supplied its importer. A malformed row is never absent.
struct PowerRows<'a> {
    view: &'a dyn View,
    place: Place,
    bound: Vec<(RowKey, Id)>,
}

impl PowerRows<'_> {
    fn read<T: DeserializeOwned + Serialize>(
        &mut self,
        key: RowKey,
        kind: &str,
    ) -> Result<Option<T>, Refusal> {
        let Some(row) = self
            .view
            .get(&key)
            .filter(|r| r.place.is_inside(&self.place))
        else {
            return Ok(None);
        };
        let value = row
            .read_in_form()
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("unreadable {kind}")))?;
        self.bound.push((key, row.version()));
        Ok(Some(value))
    }

    fn source(&mut self, id: Id) -> Result<SourceRow, Refusal> {
        self.read(source_key(id), "source")?.ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_SOURCE,
                "no source with that id at this place",
            )
        })
    }

    fn upload(&mut self, id: Id) -> Result<Option<UploadRow>, Refusal> {
        self.read(RowKey::by_id(kinds::UPLOAD, id), "upload")
    }
}

impl Default for ImportBody {
    fn default() -> ImportBody {
        ImportBody::new()
    }
}

impl CompiledBody for ImportBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        let mut rows = PowerRows {
            view,
            place: cx.place,
            bound: Vec::new(),
        };
        let missing_upload = || {
            Refusal::new(
                words::NO_SUCH_UPLOAD,
                "no upload with that id at this place",
            )
        };
        let actor = cx.actor.id;
        let foreign = if name == &verbs::UPLOAD_DISCARD {
            let args: UploadNamed = self.args_of(name, cx, input)?;
            rows.upload(args.upload)?.ok_or_else(missing_upload)?.by != actor
        } else if name == &verbs::SOURCE_DETACH {
            let args: SourceNamed = self.args_of(name, cx, input)?;
            rows.source(args.source)?.by != actor
        } else if name == &verbs::BATCH_UNDO {
            let args: crate::forms::BatchNamed = self.args_of(name, cx, input)?;
            let key = RowKey::by_id(kinds::BATCH, args.batch);
            let Some(batch) = rows.read::<BatchRow>(key, "batch")? else {
                return Ok(PowerRequirement::ordinary());
            };
            batch.by != actor
        } else if name == &verbs::FOLDER_DELTA {
            let args: crate::forms::FolderDelta = self.args_of(name, cx, input)?;
            rows.source(args.source)?.by != actor
        } else if name == &verbs::PLAN || name == &verbs::RUN {
            let args: crate::forms::Run = self.args_of(name, cx, input)?;
            let source = rows.source(args.source)?;
            let plan = name == &verbs::PLAN;
            // Plans only list a filler. A shipped plan can proceed without
            // access to an upload, but a run needs both rows.
            if plan && matches!(source.adapter, Adapter::Filler(_)) {
                return Ok(PowerRequirement::ordinary_bound(rows.bound));
            }
            let mut foreign = !plan && source.by != actor;
            if let Some(id) = args.upload {
                match rows.upload(id)? {
                    Some(upload) => foreign |= upload.by != actor,
                    None if !plan => return Err(missing_upload()),
                    None => {}
                }
            }
            if plan && foreign {
                return Ok(PowerRequirement::optional_act_power_bound(rows.bound));
            }
            foreign
        } else {
            return Ok(PowerRequirement::ordinary());
        };
        Ok(if foreign {
            PowerRequirement::act_power_bound(rows.bound)
        } else {
            PowerRequirement::ordinary_bound(rows.bound)
        })
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act = Act {
            decl: &self.declaration,
            cx,
            view,
            core,
            place: cx.place,
        };
        if name == &verbs::UPLOAD_PUT {
            act.upload_put(self.args_of(name, cx, input)?)
        } else if name == &verbs::UPLOAD_DISCARD {
            act.upload_discard(self.args_of(name, cx, input)?)
        } else if name == &verbs::SOURCE_ATTACH {
            act.source_attach(self.args_of(name, cx, input)?)
        } else if name == &verbs::SOURCE_DETACH {
            act.source_detach(self.args_of(name, cx, input)?)
        } else if name == &verbs::RUN {
            run::run_from_input(&act, input)
        } else if name == &crate::JOB_RESCAN {
            run::rescan(&act)
        } else if name == &verbs::PLAN {
            run::plan(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::BATCH_UNDO {
            run::undo(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::READ {
            read::read(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::OKF_WRITE {
            let _: crate::forms::OkfAsked = self.args_of(name, cx, input)?;
            read::okf_write(&act)
        } else if name == &verbs::ARCHIVE_CHECK {
            read::archive_check(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::SESSION {
            session::import_session(&act, input)
        } else if name == &verbs::FOLDER_DELTA {
            delta::folder_delta(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::SEARCH {
            corpus::search(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::REPO_BIND {
            corpus::repo_bind(&act, self.args_of(name, cx, input)?)
        } else if name == &verbs::REPO_LIST {
            let _: crate::forms::RepoListAsked = self.args_of(name, cx, input)?;
            corpus::repo_list(&act)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the import pack has no verb, job or hook {name}"),
    )
}
