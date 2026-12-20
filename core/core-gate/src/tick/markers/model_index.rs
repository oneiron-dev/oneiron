//! Bound home embedder resolution and exact live source verification for `WORK_VECTOR`.
//!
//! `Ports::embedder` is a synchronous host port with no journal or remote admission: only the
//! installed embedder object bound via [`Gate::bind_index_embedder`] to a proved home
//! [`ModelChannel`] (`InProcess`, `Supervised`, or live `Paired` as `Yours` for this vault and
//! owner) may embed, and only after verifying the exact live index source revision and transitive
//! lineage (`NarrowedView::word_sources`) on the same stable snapshot.

use super::{CoreCommit, land};
use crate::Gate;
use crate::host::model_channel::{
    ChannelKind, Facts, Link, ModelChannel, ModelPath, Registry, Transport,
};
use crate::types::{CommitDone, ReadState, Times};
use crate::view::{BodyOf, NarrowedView, Reader};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate_read::model_routes::{self, Destination};
use core_machine::MachineId;
use core_memory::index::{
    Embedder, INDEX_PREFIX, TextEntry, VectorFill, WORK_VECTOR, decode_row_key, encode_row_key,
    text_fingerprint, text_key, vector_fill,
};
use core_memory::keys::{document_key_parts, mark_key_of, row_of_side_key};
use core_memory::shapes::{
    ClaimBody, DocumentEdit, RecordBody, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_RECORD,
};
use core_memory::stored::Body;
use core_memory::{
    ApprovalState, EntityBody, EntityId, Held, PresenceState, SourceMark, TABLE_ENTITY,
    enters_shared_index, lineage_held, lineage_key, presence,
};
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Expectation, Expected, Marker, Row, RowKey, View};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

type GateKey = (Id, Id);

struct BoundEmbedder {
    embedder: Weak<dyn Embedder + Send + Sync>,
    registry: Arc<Registry>,
    path: ModelPath,
}

struct ProvedHome {
    registry: Arc<Registry>,
    path: ModelPath,
    vault: Id,
    owner: PersonId,
    channel: ModelChannel,
}

pub(super) enum IndexSourceState {
    NothingOwed,
    Live(Vec<Expectation>),
    Blocked,
}

static INDEX_EMBEDDERS: OnceLock<Mutex<BTreeMap<GateKey, BoundEmbedder>>> = OnceLock::new();

fn bindings() -> &'static Mutex<BTreeMap<GateKey, BoundEmbedder>> {
    INDEX_EMBEDDERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn gate_key(gate: &Gate) -> GateKey {
    (gate.copy.storage, gate.boot)
}

impl Gate {
    /// Binds the installed `Ports::embedder` object to `link` when `embedder` is the exact
    /// installed object and `link` targets `(ports::EMBEDDER, WORK_VECTOR)`.
    pub fn bind_index_embedder(
        &mut self,
        embedder: Arc<dyn Embedder + Send + Sync>,
        link: Link,
    ) -> bool {
        let Some(installed) = self.ports.embedder.as_ref() else {
            return false;
        };
        if !std::ptr::addr_eq(Arc::as_ptr(installed), Arc::as_ptr(&embedder)) {
            return false;
        }
        if link.path.call.port != crate::tables::ports::EMBEDDER
            || link.path.call.operation != WORK_VECTOR
        {
            return false;
        }
        let path = link.path.clone();
        let entry = BoundEmbedder {
            embedder: Arc::downgrade(&embedder),
            registry: Arc::new(Registry::new(vec![link])),
            path,
        };
        let mut map = bindings().lock().expect("index embedder bindings");
        map.retain(|_, value| value.embedder.strong_count() > 0);
        map.insert(gate_key(self), entry);
        true
    }
}

/// Returns the installed embedder when it is bound and currently proves a home channel.
pub(super) fn bound_home_embedder(gate: &Gate) -> Option<Arc<dyn Embedder + Send + Sync>> {
    let installed = gate.ports.embedder.clone()?;
    prove_home_channel(gate, &installed).map(|_| installed)
}

/// True when `gate` has a proved home embedder and at least one runnable `WORK_VECTOR` marker.
pub(crate) fn has_runnable_vector_work(gate: &Gate, snap: &Snapshot) -> bool {
    let markers = snap.markers(&WORK_VECTOR);
    if markers.is_empty() {
        return false;
    }
    let Some(installed) = gate.ports.embedder.as_ref() else {
        return false;
    };
    let Some(proved) = prove_home_channel(gate, installed) else {
        return false;
    };
    let times = Times {
        recording: Moment(0),
        authority: Moment(0),
    };
    markers.iter().any(|m| {
        !matches!(
            resolve_live_source(gate, snap, &m.key, proved.owner, times),
            IndexSourceState::Blocked
        )
    })
}

/// True when `marker` is actionable (live or nothing-owed) under `gate`'s current snapshot.
pub(super) fn marker_is_runnable(gate: &Gate, marker: &Marker, times: Times) -> bool {
    let Some(owner) = live_vault_owner(gate) else {
        return false;
    };
    let snap = gate.store.snapshot();
    !matches!(
        resolve_live_source(gate, &snap, &marker.key, owner, times),
        IndexSourceState::Blocked
    )
}

/// Drains one `WORK_VECTOR` marker only through the bound installed home embedder and exact live
/// source revision; returns `Ok(None)` without calling `embed` when unbound, remote, unattested,
/// or stale.
pub(super) fn vector_one_bound(
    gate: &mut Gate,
    marker: &Marker,
    embedder: &dyn Embedder,
    times: Times,
) -> Result<Option<CommitDone>, Refusal> {
    let Some(installed) = gate.ports.embedder.clone() else {
        return Ok(None);
    };
    if !std::ptr::addr_eq(
        installed.as_ref() as *const dyn Embedder,
        embedder as *const dyn Embedder,
    ) {
        return Ok(None);
    }
    let Some(proved) = prove_home_channel(gate, &installed) else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let expects = match resolve_live_source(gate, &snap, &marker.key, proved.owner, times) {
        IndexSourceState::NothingOwed => {
            let commit =
                CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
            return land(gate, commit, times).map(Some);
        }
        IndexSourceState::Blocked => return Ok(None),
        IndexSourceState::Live(expects) => expects,
    };
    let facts = Facts {
        path: &proved.path,
        vault: proved.vault,
        owner: proved.owner,
        machines: &gate.folded.machine,
    };
    let Some(filled) = proved
        .registry
        .with_channel(proved.channel, &facts, |transport, _| {
            matches!(transport, Transport::Runtime(_))
                .then(|| vector_fill(&snap, &marker.key, installed.as_ref()))
        })
        .flatten()
    else {
        return Ok(None);
    };
    let commit = CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
    let commit = match filled {
        VectorFill::Filled(mut batch) => {
            append_expects(&mut batch, expects);
            commit.batch(batch)
        }
        VectorFill::NothingOwed => commit,
        VectorFill::NoAnswer => return Ok(None),
    };
    land(gate, commit, times).map(Some)
}

fn live_vault_owner(gate: &Gate) -> Option<PersonId> {
    let candidate = gate
        .folded
        .machine
        .owner_of(&MachineId(gate.machine))
        .or_else(|| gate.first_person())?;
    let live = gate.folded.people.is_in(&candidate) && gate.folded.owners().contains(&candidate);
    live.then_some(candidate)
}

fn is_home_channel(kind: ChannelKind) -> bool {
    matches!(
        kind,
        ChannelKind::InProcess | ChannelKind::Supervised | ChannelKind::Paired(_)
    )
}

fn installed_binding(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<(Arc<Registry>, ModelPath)> {
    let map = bindings().lock().expect("index embedder bindings");
    let entry = map.get(&gate_key(gate))?;
    let bound = entry.embedder.upgrade()?;
    std::ptr::addr_eq(Arc::as_ptr(&bound), Arc::as_ptr(installed))
        .then(|| (entry.registry.clone(), entry.path.clone()))
}

fn prove_home_channel(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<ProvedHome> {
    let (registry, path) = installed_binding(gate, installed)?;
    let vault = gate.folded.vault.vault()?.0;
    let owner = live_vault_owner(gate)?;
    let facts = Facts {
        path: &path,
        vault,
        owner,
        machines: &gate.folded.machine,
    };
    let channel = registry.resolve(&facts)?;
    is_home_channel(channel.kind()).then_some(ProvedHome {
        registry,
        path,
        vault,
        owner,
        channel,
    })
}

fn resolve_live_source(
    gate: &Gate,
    snap: &Snapshot,
    marker_key: &[u8],
    owner: PersonId,
    times: Times,
) -> IndexSourceState {
    let Some(row) = decode_row_key(marker_key).filter(|r| encode_row_key(r) == marker_key) else {
        return IndexSourceState::NothingOwed;
    };
    let Some(text_row) = snap.get(&text_key(marker_key)) else {
        return IndexSourceState::NothingOwed;
    };
    let Some(text_entry) = text_row.body::<TextEntry>() else {
        return IndexSourceState::NothingOwed;
    };
    let Some(source_row) = live_source_row(gate, snap, &row, &text_row, &text_entry) else {
        return IndexSourceState::Blocked;
    };
    if !matches_live_content(snap, &row, &source_row, &text_row, &text_entry) {
        return IndexSourceState::Blocked;
    }
    if !home_route_admits_word_sources(gate, snap, &row, &source_row, owner, times) {
        return IndexSourceState::Blocked;
    }
    IndexSourceState::Live(source_expectations(snap, &row, &source_row))
}

fn live_source_row(
    gate: &Gate,
    snap: &Snapshot,
    row: &RowKey,
    text_row: &Row,
    text_entry: &TextEntry,
) -> Option<Row> {
    if text_entry.of.row != *row
        || text_entry.fingerprint != text_fingerprint(&text_entry.text)
        || row.table.is_under(&INDEX_PREFIX)
        || row_of_side_key(row).is_some()
    {
        return None;
    }
    let source_row = snap.get(row)?;
    if presence(snap, row) != Some(PresenceState::Shown) {
        return None;
    }
    let kind = gate.tables.kinds.get(&source_row.kind)?;
    if !enters_shared_index(kind) || !kind.indexed.vector {
        return None;
    }
    let same_meta = text_entry.of.place == source_row.place
        && text_row.place == source_row.place
        && text_entry.of.written == source_row.stamp.when
        && text_row.stamp.when >= source_row.stamp.when;
    same_meta.then_some(source_row)
}

fn matches_live_content(
    snap: &Snapshot,
    row: &RowKey,
    source_row: &Row,
    text_row: &Row,
    text_entry: &TextEntry,
) -> bool {
    if row.table == TABLE_RECORD {
        let Some(body) = source_row.body::<RecordBody>() else {
            return false;
        };
        body.text == text_entry.text
            && body.level == text_entry.of.level
            && lineage_marks_of(snap, row).is_some_and(|m| m == text_entry.of.sources)
    } else if row.table == TABLE_CLAIM {
        let Some(body) = source_row.body::<ClaimBody>() else {
            return false;
        };
        body.approval == ApprovalState::Approved
            && body.value == text_entry.text
            && body.level == text_entry.of.level
            && lineage_marks_of(snap, row).is_some_and(|m| m == text_entry.of.sources)
    } else if row.table == TABLE_ENTITY {
        matches_live_entity(snap, row, source_row, text_entry)
    } else {
        text_row.stamp == source_row.stamp
            && lineage_marks_of(snap, row).is_some_and(|m| m == text_entry.of.sources)
    }
}

fn matches_live_entity(
    snap: &Snapshot,
    row: &RowKey,
    source_row: &Row,
    text_entry: &TextEntry,
) -> bool {
    let Some(body) = source_row.body::<EntityBody>() else {
        return false;
    };
    let Some(id) = Id::from_stored(&row.key).map(EntityId) else {
        return false;
    };
    if body.level != text_entry.of.level {
        return false;
    }
    if entity_live_text(snap, id, &body) != text_entry.text {
        return false;
    }
    entity_live_sources(snap, row, id, body.level).is_some_and(|m| m == text_entry.of.sources)
}

fn entity_live_text(snap: &Snapshot, id: EntityId, body: &EntityBody) -> String {
    let mut parts = vec![body.label.clone()];
    parts.extend(body.fields.values().cloned());
    let doc = core_memory::moves::document_text(snap, id);
    if !doc.is_empty() {
        parts.push(doc);
    }
    parts.join(" ")
}

fn entity_document_rows(snap: &Snapshot, id: EntityId) -> Vec<(RowKey, Row)> {
    snap.scan(&TABLE_DOCUMENT, &id.0.to_stored())
        .into_iter()
        .map(|(k, row)| (RowKey::new(TABLE_DOCUMENT, k), row))
        .filter(|(key, row)| {
            document_key_parts(key).is_some_and(|_| row.body::<DocumentEdit>().is_some())
                || core_memory::text_ops::op_of_key(key).is_some()
                || core_memory::layout_ops::layout_op_of_key(key).is_some()
        })
        .collect()
}

fn entity_live_sources(
    snap: &Snapshot,
    row: &RowKey,
    id: EntityId,
    level: u8,
) -> Option<Vec<SourceMark>> {
    let mut marks: BTreeSet<SourceMark> = lineage_marks_of(snap, row)?.into_iter().collect();
    for (doc_key, doc_row) in entity_document_rows(snap, id) {
        marks.insert(SourceMark::Seen {
            place: doc_row.place,
            written: doc_row.stamp.when,
            level,
        });
        marks.extend(lineage_marks_of(snap, &doc_key)?);
    }
    Some(marks.into_iter().collect())
}

fn lineage_marks_of(snap: &Snapshot, row: &RowKey) -> Option<Vec<SourceMark>> {
    match lineage_held(snap, row) {
        Held::Ground => Some(Vec::new()),
        Held::Lineage(lin) if lin.sealed.is_none() => Some(lin.marks()),
        Held::Lineage(_) | Held::Unreadable => None,
    }
}

fn home_route_admits_word_sources(
    gate: &Gate,
    snap: &Snapshot,
    row: &RowKey,
    source_row: &Row,
    owner: PersonId,
    times: Times,
) -> bool {
    let read = ReadState {
        snapshot: snap.clone(),
        folded: gate.folded.clone(),
        tables: gate.tables.clone(),
        verbs: gate.verbs.clone(),
        copy: gate.copy,
        machine: gate.machine,
        times,
    };
    let narrowed = NarrowedView::new(
        &read,
        BodyOf::Core,
        Reader::Everything {
            reader: owner.0,
            at: times.authority,
        },
        Vec::new(),
    );
    let Some(served) = View::get(&narrowed, row) else {
        return false;
    };
    if served.version() != source_row.version() {
        return false;
    }
    let Some(ws) = narrowed.word_sources(row, served.version()) else {
        return false;
    };
    if ws.shown.is_empty() {
        return false;
    }
    let visible: Vec<_> = ws.shown.iter().map(|s| s.place).collect();
    let (route, _) = model_routes::read(
        snap,
        &gate.tables.keys,
        &WORK_VECTOR,
        Destination::Home,
        &visible,
    );
    route.check_all(&ws.shown).is_ok()
}

fn expect_row(snap: &Snapshot, key: RowKey) -> Expectation {
    let is = match snap.get(&key) {
        Some(r) => Expected::Version(r.version()),
        None => Expected::Absent,
    };
    Expectation { key, is }
}

fn source_expectations(snap: &Snapshot, row: &RowKey, source_row: &Row) -> Vec<Expectation> {
    let mut expects = vec![
        Expectation {
            key: row.clone(),
            is: Expected::Version(source_row.version()),
        },
        expect_row(snap, lineage_key(row)),
        expect_row(snap, mark_key_of(row)),
    ];
    if row.table == TABLE_ENTITY
        && let Some(id) = Id::from_stored(&row.key).map(EntityId)
    {
        for (doc_key, doc_row) in entity_document_rows(snap, id) {
            expects.push(Expectation {
                key: doc_key,
                is: Expected::Version(doc_row.version()),
            });
        }
    }
    expects
}

fn append_expects(batch: &mut Batch, expects: Vec<Expectation>) {
    for exp in expects {
        if !batch.expects.iter().any(|existing| existing.key == exp.key) {
            batch.expects.push(exp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::{TickBudget, markers::vector_one};
    use crate::types::Ports;
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_decls::grant::{Holder, HolderKind};
    use core_memory::index::{
        Query, VectorEntry, node_key, search_narrowed, unnamed_space, vector_key,
    };
    use core_memory::shapes::{KIND_LINEAGE, KIND_RECORD};
    use core_memory::stored::draft;
    use core_memory::{
        Lineage, NewRecord, SealCause, Source, WriteContext, Writer, WriterClass, put_record,
        record_key,
    };
    use core_pack_api::{
        ActContext, Answer, CompiledBody, ContentHash, CoreCalls, HookOutcome, HookPoint, Pin,
        PortCall, Version,
    };
    use core_rows::scope::{Place, level};
    use core_secret::Keystore;
    use std::sync::Mutex;

    const TEST_PURPOSE: Purpose = Purpose::new("test.model_index");
    const PACK_HOME: Name = Name::new("standin.model_index_home");
    const ENTRY_EMBED: Name = Name::new("standin.embed");
    const UNUSED: Name = Name::new("standin.unused");

    fn test_id(label: &str) -> Id {
        Id::of(TEST_PURPOSE, &[label.as_bytes()])
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn world() -> Place {
        Place::whole_world(test_id("world"))
    }

    struct StubBody(Pin);

    impl CompiledBody for StubBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }

        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Err(Refusal::new(UNUSED, "unused"))
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    struct StubPort;

    impl crate::host::model_channel::ModelPort for StubPort {
        fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
            Some(bytes.to_vec())
        }
    }

    struct SpyEmbedder {
        space: Id,
        vec: Vec<f32>,
        calls: Mutex<Vec<String>>,
    }

    impl SpyEmbedder {
        fn new(space: Id, vec: Vec<f32>) -> Arc<Self> {
            Arc::new(Self {
                space,
                vec,
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Embedder for SpyEmbedder {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(text.to_string());
            Some(self.vec.clone())
        }

        fn space(&self) -> Id {
            self.space
        }
    }

    fn bound_gate(embedder: Arc<SpyEmbedder>) -> Gate {
        let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(10))
            .ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            })
            .start(Start::OwnersKey)
            .first_person("Local Owner")
            .open()
            .expect("open gate");
        let _ = gate.tick(at(11), TickBudget::default());
        let vault = gate.folded.vault.vault().expect("vault").0;
        let pin = Pin {
            name: PACK_HOME,
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"home-body"),
        };
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(pin.clone()));
        let transport = Transport::Runtime(Arc::new(StubPort));
        let session_transport = transport.clone();
        let generation = test_id("gen");
        let link = Link {
            path: ModelPath {
                call: PortCall::new(crate::tables::ports::EMBEDDER, WORK_VECTOR)
                    .filled_by(PACK_HOME),
                entry: ENTRY_EMBED,
                pin,
                body,
                transport,
                outside: Vec::new(),
            },
            expected: ChannelKind::InProcess,
            attest: Some(Arc::new(move || {
                Some(crate::host::model_channel::Session {
                    vault,
                    generation,
                    kind: ChannelKind::InProcess,
                    transport: session_transport.clone(),
                })
            })),
        };
        assert!(gate.bind_index_embedder(embedder, link));
        gate
    }

    fn land_batch(gate: &mut Gate, tag: &[u8], batch: Batch, ms: u64) {
        let owner = gate.first_person().expect("owner");
        let mut commit =
            CoreCommit::new(gate, Name::new("gate.test_model_index"), tag).batch(batch);
        commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        commit.place = world();
        land(gate, commit, at(ms)).expect("core commit lands");
    }

    fn write_record(gate: &mut Gate, tag: &str, text: &str, band: u8, ms: u64) -> RowKey {
        let owner = gate.first_person().expect("owner");
        let kind = gate
            .tables
            .kinds
            .get(&KIND_RECORD)
            .expect("record kind")
            .clone();
        let cx = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(ms),
        };
        let (rid, batch) = put_record(
            &gate.store.snapshot(),
            &kind,
            &cx,
            NewRecord {
                place: world(),
                text: text.to_string(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: band,
                written_from: Vec::new(),
                origin: tag.as_bytes().to_vec(),
            },
        )
        .expect("put_record");
        land_batch(gate, tag.as_bytes(), batch, ms);
        record_key(rid)
    }

    #[test]
    fn stale_text_revision_and_sealed_lineage_block_embed_without_spin() {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        let key = write_record(
            &mut gate,
            "stale-rec",
            "old private text",
            level::PRIVATE,
            20,
        );
        let encoded = encode_row_key(&key);

        // Overwrite the live record body without updating TABLE_TEXT: TextEntry is now stale.
        let mut body = gate
            .store
            .snapshot()
            .get(&key)
            .and_then(|r| r.body::<RecordBody>())
            .expect("record body");
        body.text = "newer live text".to_string();
        let stale_batch = Batch::new().put(draft(key.clone(), KIND_RECORD, world(), &body));
        land_batch(&mut gate, b"overwrite-record", stale_batch, 21);

        assert!(!gate.owes_work(), "stale text revision must not spin");
        let report = gate.tick(at(22), TickBudget::default());
        assert!(report.refused.is_empty());
        assert!(!report.more);
        assert_ne!(report.next_wake, Some(Moment(22)));
        assert!(
            embedder.calls().is_empty(),
            "stale text must never reach embed"
        );
        assert_eq!(
            gate.store.markers(&WORK_VECTOR).len(),
            1,
            "marker kept pending"
        );

        // Ordinary word search remains intact over the existing word index.
        let hits = search_narrowed(
            &gate.store.snapshot(),
            &Query {
                words: Some("private".to_string()),
                limit: 8,
                ..Query::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].row, key);

        // Sealed lineage (`SourceErased`) on a fresh record also blocks embed without spin.
        let key2 = write_record(
            &mut gate,
            "sealed-rec",
            "sealed secret text",
            level::RESTRICTED,
            30,
        );
        let lin_key = lineage_key(&key2);
        let lin = Lineage {
            sealed: Some(SealCause::SourceErased),
            ..Lineage::default()
        };
        let seal_batch = Batch::new().put(draft(lin_key, KIND_LINEAGE, world(), &lin));
        land_batch(&mut gate, b"seal-lineage", seal_batch, 31);
        assert!(!gate.owes_work(), "sealed lineage must not spin");
        let report = gate.tick(at(32), TickBudget::default());
        assert!(report.refused.is_empty());
        assert!(
            embedder.calls().is_empty(),
            "sealed lineage must never reach embed"
        );
        assert!(gate.store.snapshot().get(&vector_key(&encoded)).is_none());
    }

    #[test]
    fn cache_identity_space_switch_and_uninstalled_embedder_check() {
        let space_a = test_id("space-a");
        let emb_a = SpyEmbedder::new(space_a, vec![1.0, 0.0]);
        let mut gate = bound_gate(emb_a.clone());
        let key = write_record(
            &mut gate,
            "cache-rec",
            "exact live text",
            level::PRIVATE,
            40,
        );
        let encoded = encode_row_key(&key);

        // Calling vector_one directly with an uninstalled embedder object must not embed.
        let marker = gate.store.markers(&WORK_VECTOR).remove(0);
        let impostor = SpyEmbedder::new(space_a, vec![0.0, 1.0]);
        assert!(
            vector_one(&mut gate, &marker, impostor.as_ref(), at(41))
                .expect("ok none")
                .is_none()
        );
        assert!(impostor.calls().is_empty());

        // Normal tick embeds once in space_a and links node_key(&space_a, &encoded).
        let report = gate.tick(at(42), TickBudget::default());
        assert!(report.refused.is_empty());
        assert_eq!(emb_a.calls(), vec!["exact live text".to_string()]);
        let snap = gate.store.snapshot();
        let entry = snap
            .get(&vector_key(&encoded))
            .and_then(|r| r.body::<VectorEntry>())
            .expect("vector entry");
        assert_eq!(entry.space, space_a);
        assert!(snap.get(&node_key(&space_a, &encoded)).is_some());

        // Re-owing WORK_VECTOR in the same space reuses cache with zero extra embed calls.
        land_batch(
            &mut gate,
            b"reowe-same",
            Batch::new().owe(WORK_VECTOR, encoded.clone()),
            43,
        );
        let report = gate.tick(at(44), TickBudget::default());
        assert!(report.refused.is_empty());
        assert_eq!(emb_a.calls().len(), 1, "cache hit must not re-call embed");
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());
    }
}
