//! Integration test for `index-uses-only-a-bound-embedder`:
//! verifies that synchronous index embedding (`WORK_VECTOR`) runs only through the installed
//! `Ports::embedder` object bound via `Gate::bind_index_embedder` to a live proved home
//! `ModelChannel` (`InProcess`, `Supervised`, or live `Paired` as `Yours` for this vault and
//! owner) over an exact live source revision, and keeps word search intact without spinning
//! when unbound, remote, revoked, erased, or stale.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_a::memory::{
    ERASE, PUT_RECORD, PutRecordInput, REDACT, Redaction, SEARCH, SearchHit, SearchQuery,
};
use core_gate::core_body::part_b::checkin::{
    ANSWER as CHECKIN_ANSWER, AnswerArgs as CheckinAnswerArgs, OPEN_ASKS, OpenAskSeen,
};
use core_gate::core_body::part_b::machine::{
    ANSWER, AnswerArgs, MachineArgs, REDEEM, REMOVE, SHOW_LINK, ShowLinkArgs,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::host::Ports;
use core_gate::host::model_channel::{ChannelKind, Link, ModelPath, ModelPort, Session, Transport};
use core_gate::open::{FORMAT_STAMP, OpenArgs, OpenRequest, Start, StoreAt};
use core_gate::tables::ports;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId};
use core_memory::index::{
    Embedder, IndexDoc, TABLE_TEXT, TextEntry, Upkeep, WORK_INDEX_OWED, WORK_VECTOR,
    encode_row_key, text_fingerprint, text_key, unnamed_space,
};
use core_memory::keys::document_key_parts;
use core_memory::moves::{DocumentChange, edit_document};
use core_memory::shapes::{
    DocumentEdit, KIND_RECORD, RecordBody, TABLE_DOCUMENT, TABLE_RECORD, entity_key,
};
use core_memory::stored::{Body, bytes, draft};
use core_memory::{
    EntityBody, EntityId, Held, NewRecord, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
    entity_id, lineage_held, put_entity, record_key,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version,
};
use core_replica::{CarriedRow, MergeRule, Unit, encode};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{
    Batch, Change, DocumentForm, Indexed, KindDecl, Op, Row, RowKey, Shape, Stamp, View, Want,
};
use core_secret::{FILE_KEY_NAME_FILE, FileKeyName, Keystore};
use core_store::Store;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

const PURPOSE_TEST: Purpose = Purpose::new("test.index_bound_embedder");
const PACK_HOME: Name = Name::new("standin.home_embedder");
const PACK_REMOTE: Name = Name::new("standin.remote_embedder");
const ENTRY_EMBED: Name = Name::new("standin.embed");
const OUTSIDE_PORT: Name = Name::new("standin.outside");
const OUTSIDE_OP: Name = Name::new("standin.outside.send");
const UNUSED_WORD: Name = Name::new("standin.unused");
const PACK_PROBE: Name = Name::new("standin.index_probe");
const KIND_PROBE_NOTE: Name = Name::new("standin.index_probe.note");
const VERB_PROBE_WRITE: Name = Name::new("standin.index_probe.write");
const VERB_PROBE_OVERWRITE: Name = Name::new("standin.index_probe.overwrite_source_only");
const VERB_PROBE_RECONCILE: Name = Name::new("standin.index_probe.reconcile_without_reowe");
const VERB_PROBE_REOWE: Name = Name::new("standin.index_probe.reowe_same_record");
const VERB_PROBE_INSPECT: Name = Name::new("standin.index_probe.inspect");
const FORM_PROBE: Name = Name::new("standin.index_probe.form");
const EFFECT_PROBE: Name = Name::new("standin.index_probe.write_note");

fn test_id(label: &str) -> Id {
    Id::of(PURPOSE_TEST, &[label.as_bytes()])
}

fn times(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn private_world() -> Place {
    Place::whole_world(test_id("private-world"))
}

struct RecordingEmbedder {
    space: Id,
    vector: Vec<f32>,
    seen: Mutex<Vec<String>>,
}

impl RecordingEmbedder {
    fn new(space: Id, vector: Vec<f32>) -> Arc<Self> {
        Arc::new(Self {
            space,
            vector,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().expect("seen lock").clone()
    }
}

impl Embedder for RecordingEmbedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.seen.lock().expect("seen lock").push(text.to_string());
        Some(self.vector.clone())
    }

    fn space(&self) -> Id {
        self.space
    }
}

struct StandInBody {
    pin: Pin,
}

impl StandInBody {
    fn new(name: Name, tag: &[u8]) -> (Pin, Arc<dyn CompiledBody + Send + Sync>) {
        let pin = Pin {
            name,
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(tag),
        };
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(Self { pin: pin.clone() });
        (pin, body)
    }
}

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn core_rows::store::View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(UNUSED_WORD, "stand-in body"))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn core_rows::store::View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct DummyModelPort;

impl ModelPort for DummyModelPort {
    fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.to_vec())
    }
}

struct CountingOutsidePort {
    sends: Mutex<usize>,
}

impl CountingOutsidePort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            sends: Mutex::new(0),
        })
    }

    fn sends(&self) -> usize {
        *self.sends.lock().expect("sends lock")
    }
}

impl OutsidePort for CountingOutsidePort {
    fn send(&self, _intent: Id, _request: &[u8]) -> SendOutcome {
        *self.sends.lock().expect("sends lock") += 1;
        SendOutcome::Unknown
    }

    fn look_up(&self, _intent: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn open_vault(
    embedder: Option<Arc<dyn Embedder + Send + Sync>>,
    outside: BTreeMap<Name, Arc<dyn OutsidePort + Send + Sync>>,
) -> Gate {
    let ports = Ports {
        embedder,
        outside,
        ..Ports::default()
    };
    let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(10))
        .ports(ports)
        .start(Start::OwnersKey)
        .first_person("Builder Person")
        .open()
        .expect("owners-key vault opens");
    let _ = gate.tick(times(11), TickBudget::default());
    gate
}

fn open_joining() -> Gate {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(10))
        .start(Start::Joining)
        .open()
        .expect("joining copy opens")
}

fn call_verb<A: Serialize, R: DeserializeOwned>(
    gate: &mut Gate,
    label: &str,
    verb: Name,
    args: &A,
    place: Place,
    input_place: Option<Place>,
    at: u64,
) -> R {
    let call = CallId::of(&[label.as_bytes(), &at.to_le_bytes()]);
    let presented = gate
        .present_signing_key(call, times(at))
        .expect("owner signing key");
    let input = ActInput {
        args: postcard::to_allocvec(args).expect("encode args"),
        place: input_place,
        ..ActInput::default()
    }
    .encode();
    let answer = gate.call(
        CallReq {
            call,
            verb: verb.clone(),
            input,
            presented,
            for_whom: None,
            place,
        },
        times(at),
    );
    match answer {
        CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("decode output"),
        other => panic!("{verb} ({label}) did not finish: {other:?}"),
    }
}

fn put_private_record(gate: &mut Gate, label: &str, text: &str, level: u8, at: u64) -> RowKey {
    put_derived_record(gate, label, text, level, Vec::new(), at)
}

fn put_derived_record(
    gate: &mut Gate,
    label: &str,
    text: &str,
    level: u8,
    written_from: Vec<RowKey>,
    at: u64,
) -> RowKey {
    let args = PutRecordInput {
        kind: KIND_RECORD,
        text: text.to_string(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level,
        written_from,
        origin: label.as_bytes().to_vec(),
    };
    call_verb(
        gate,
        label,
        PUT_RECORD,
        &args,
        private_world(),
        Some(private_world()),
        at,
    )
}

fn search_words(gate: &mut Gate, label: &str, words: &str, at: u64) -> Vec<SearchHit> {
    let query = SearchQuery {
        words: Some(words.to_string()),
        vector: None,
        tables: Vec::new(),
        limit: 16,
    };
    call_verb(gate, label, SEARCH, &query, private_world(), None, at)
}

fn search_vector(gate: &mut Gate, label: &str, vector: Vec<f32>, at: u64) -> Vec<SearchHit> {
    let query = SearchQuery {
        words: None,
        vector: Some(vector),
        tables: Vec::new(),
        limit: 16,
    };
    call_verb(gate, label, SEARCH, &query, private_world(), None, at)
}

fn home_link(
    vault: Id,
    expected: ChannelKind,
    port: Name,
    operation: Name,
    outside: Vec<PortCall>,
    live_session: Arc<Mutex<Option<ChannelKind>>>,
) -> Link {
    let (pin, body) = StandInBody::new(PACK_HOME, b"home-embedder-body");
    let transport = Transport::Runtime(Arc::new(DummyModelPort));
    let session_transport = transport.clone();
    let generation = test_id("home-session-gen");
    Link {
        path: ModelPath {
            call: PortCall::new(port, operation).filled_by(PACK_HOME),
            entry: ENTRY_EMBED,
            pin,
            body,
            transport,
            outside,
        },
        expected,
        attest: Some(Arc::new(move || {
            let kind = (*live_session.lock().expect("session lock"))?;
            Some(Session {
                vault,
                generation,
                kind,
                transport: session_transport.clone(),
            })
        })),
    }
}

fn remote_http_link(vault: Id, dest: Id, outside_port: Arc<dyn OutsidePort + Send + Sync>) -> Link {
    let (pin, body) = StandInBody::new(PACK_REMOTE, b"remote-embedder-body");
    let transport = Transport::Http(outside_port);
    let session_transport = transport.clone();
    let generation = test_id("remote-session-gen");
    Link {
        path: ModelPath {
            call: PortCall::new(ports::EMBEDDER, WORK_VECTOR).filled_by(PACK_REMOTE),
            entry: ENTRY_EMBED,
            pin,
            body,
            transport,
            outside: vec![PortCall::new(OUTSIDE_PORT, OUTSIDE_OP)],
        },
        expected: ChannelKind::External(dest),
        attest: Some(Arc::new(move || {
            Some(Session {
                vault,
                generation,
                kind: ChannelKind::External(dest),
                transport: session_transport.clone(),
            })
        })),
    }
}

fn pair_peer(primary: &mut Gate, class: MachineClass, at: u64) -> MachineId {
    let owner = primary.first_person().expect("first person");
    let mut peer = open_joining();
    let offer: ChallengeBoundPin = call_verb(
        primary,
        "pair-show-link",
        SHOW_LINK,
        &ShowLinkArgs {
            reach: Reach::Vault,
            answer: Some(LinkAnswer { owner, class }),
            temporary: None,
        },
        core_vault::log::log_place(),
        None,
        at,
    );
    let answer = peer
        .answer_pairing(&offer, times(at + 1))
        .expect("peer answers pairing");
    {
        let call = CallId::of(&[b"pair-redeem", &at.to_le_bytes()]);
        let presented = primary
            .present_signing_key(call, times(at + 2))
            .expect("owner key");
        let input = ActInput {
            args: postcard::to_allocvec(&answer).expect("encode answer"),
            ..ActInput::default()
        }
        .encode();
        match primary.call(
            CallReq {
                call,
                verb: REDEEM,
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            times(at + 2),
        ) {
            CallAnswer::Done { .. } => {}
            other => panic!("redeem failed: {other:?}"),
        }
    };
    MachineId(peer.machine())
}

fn reclassify_peer(primary: &mut Gate, peer: MachineId, class: MachineClass, at: u64) {
    let owner = primary.first_person().expect("first person");
    let call = CallId::of(&[b"pair-answer", &at.to_le_bytes()]);
    let presented = primary
        .present_signing_key(call, times(at))
        .expect("owner key");
    let input = ActInput {
        args: postcard::to_allocvec(&AnswerArgs {
            machine: peer,
            owner,
            class,
        })
        .expect("encode answer args"),
        ..ActInput::default()
    }
    .encode();
    match primary.call(
        CallReq {
            call,
            verb: ANSWER,
            input,
            presented,
            for_whom: None,
            place: private_world(),
        },
        times(at),
    ) {
        CallAnswer::Done { .. } => {}
        other => panic!("answer failed: {other:?}"),
    }
}

fn remove_peer(primary: &mut Gate, peer: MachineId, at: u64) {
    let call = CallId::of(&[b"pair-remove", &at.to_le_bytes()]);
    let presented = primary
        .present_signing_key(call, times(at))
        .expect("owner key");
    let input = ActInput {
        args: postcard::to_allocvec(&MachineArgs { machine: peer }).expect("encode machine args"),
        ..ActInput::default()
    }
    .encode();
    match primary.call(
        CallReq {
            call,
            verb: REMOVE,
            input,
            presented,
            for_whom: None,
            place: private_world(),
        },
        times(at),
    ) {
        CallAnswer::Done { .. } => {}
        other => panic!("remove failed: {other:?}"),
    }
}

fn erase_and_approve(gate: &mut Gate, key: &RowKey, at: u64) {
    let call = CallId::of(&[b"erase-src", &at.to_le_bytes()]);
    let presented = gate
        .present_signing_key(call, times(at))
        .expect("owner key");
    let input = ActInput {
        args: postcard::to_allocvec(key).expect("encode key"),
        place: Some(private_world()),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        CallReq {
            call,
            verb: ERASE,
            input,
            presented,
            for_whom: None,
            place: private_world(),
        },
        times(at),
    ) {
        CallAnswer::Done { .. } => return,
        CallAnswer::Held { .. } => {}
        other => panic!("erase failed: {other:?}"),
    }
    let asks: Vec<OpenAskSeen> = call_verb(
        gate,
        "list-open-asks",
        OPEN_ASKS,
        &(),
        core_vault::log::log_place(),
        None,
        at + 1,
    );
    let ask = asks.last().expect("erase ask is open");
    let answer_call = CallId::of(&[b"approve-erase", &at.to_le_bytes()]);
    let presented = gate
        .present_signing_key(answer_call, times(at + 2))
        .expect("owner key");
    let input = ActInput {
        args: postcard::to_allocvec(&CheckinAnswerArgs {
            ask: ask.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: ask.effect,
        })
        .expect("encode checkin answer"),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        CallReq {
            call: answer_call,
            verb: CHECKIN_ANSWER,
            input,
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        times(at + 2),
    ) {
        CallAnswer::Done { .. } => {}
        other => panic!("checkin.answer failed: {other:?}"),
    }
}

fn check_valid_home_and_erasure_and_space_identity() {
    // 1a. InProcess bound home embedder embeds current private text and serves vector search.
    let embedder = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut gate = open_vault(Some(embedder.clone()), BTreeMap::new());
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));

    // Reject wrong embedder Arc and wrong port/operation on bind_index_embedder.
    let impostor = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let valid_link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session.clone(),
    );
    assert!(
        !gate.bind_index_embedder(impostor, valid_link.clone()),
        "must not bind an embedder object different from Ports::embedder"
    );
    let wrong_port_link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::MODEL_SLOT,
        WORK_VECTOR,
        Vec::new(),
        session.clone(),
    );
    assert!(
        !gate.bind_index_embedder(embedder.clone(), wrong_port_link),
        "must not bind a link whose port is not EMBEDDER"
    );
    assert!(
        gate.bind_index_embedder(embedder.clone(), valid_link),
        "binding installed embedder with (EMBEDDER, WORK_VECTOR) succeeds"
    );

    let key = put_private_record(
        &mut gate,
        "rec-private-home",
        "obsidian lantern ledger",
        level::PRIVATE,
        100,
    );
    assert!(gate.owes_work(), "bound home embedder owes vector work");
    let report = gate.tick(times(101), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(embedder.seen(), vec!["obsidian lantern ledger".to_string()]);
    assert!(!gate.owes_work(), "no spin after draining vector work");
    assert_ne!(report.next_wake, Some(Moment(101)));

    let vec_hits = search_vector(&mut gate, "vec-search-home", vec![1.0, 0.0], 102);
    assert_eq!(vec_hits.len(), 1);
    assert_eq!(vec_hits[0].key, key);

    // 1b. Erasure before tick: erased source and derived record never reach embed.
    let src_key = put_private_record(
        &mut gate,
        "rec-erased-src",
        "amber secret phrase",
        level::RESTRICTED,
        110,
    );
    let _derived_key = put_derived_record(
        &mut gate,
        "rec-erased-derived",
        "summary of amber secret",
        level::RESTRICTED,
        vec![src_key.clone()],
        111,
    );
    erase_and_approve(&mut gate, &src_key, 112);
    let count_before = embedder.seen().len();
    let report = gate.tick(times(116), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(
        embedder.seen().len(),
        count_before,
        "erased source and derived record must never reach embed"
    );

    // 1c. Vector-space identity: a custom embedding space stays isolated from unnamed queries.
    let custom_space = test_id("custom-embed-space");
    let spaced_embedder = RecordingEmbedder::new(custom_space, vec![0.0, 1.0]);
    let mut spaced_gate = open_vault(Some(spaced_embedder.clone()), BTreeMap::new());
    let spaced_vault = spaced_gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let sup_session = Arc::new(Mutex::new(Some(ChannelKind::Supervised)));
    let sup_link = home_link(
        spaced_vault,
        ChannelKind::Supervised,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        sup_session,
    );
    assert!(spaced_gate.bind_index_embedder(spaced_embedder.clone(), sup_link));
    let _ = put_private_record(
        &mut spaced_gate,
        "rec-custom-space",
        "cobalt compass chart",
        level::PRIVATE,
        120,
    );
    let report = spaced_gate.tick(times(121), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(
        spaced_embedder.seen(),
        vec!["cobalt compass chart".to_string()]
    );
    // Plain unnamed-space vector query must not cross-match custom_space vectors.
    let wrong_space_hits = search_vector(&mut spaced_gate, "wrong-space-vec", vec![0.0, 1.0], 122);
    assert!(
        wrong_space_hits.is_empty(),
        "vector-space identity isolation stays intact"
    );
    let word_hits = search_words(&mut spaced_gate, "custom-space-words", "cobalt", 123);
    assert_eq!(word_hits.len(), 1);

    // 1d. Cache-identity reuse: re-owing identical work in the same space reuses the cached vector.
    check_cache_identity_reuse_in_space(unnamed_space(), ChannelKind::InProcess, vec![1.0, 0.0]);
    check_cache_identity_reuse_in_space(custom_space, ChannelKind::Supervised, vec![0.0, 1.0]);
}

fn check_paired_home_and_revocation() {
    let embedder = RecordingEmbedder::new(unnamed_space(), vec![0.6, 0.8]);
    let mut gate = open_vault(Some(embedder.clone()), BTreeMap::new());
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;

    let peer = pair_peer(&mut gate, MachineClass::Yours, 200);
    let session = Arc::new(Mutex::new(Some(ChannelKind::Paired(peer))));
    let paired_link = home_link(
        vault,
        ChannelKind::Paired(peer),
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session.clone(),
    );
    assert!(gate.bind_index_embedder(embedder.clone(), paired_link));

    let _ = put_private_record(
        &mut gate,
        "rec-paired-yours",
        "cedar notebook entry",
        level::PRIVATE,
        210,
    );
    assert!(gate.owes_work());
    let report = gate.tick(times(211), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(embedder.seen(), vec!["cedar notebook entry".to_string()]);
    assert!(!gate.owes_work());

    // Reclassifying the peer from Yours to Work/Hosted stops embedding without spinning.
    reclassify_peer(&mut gate, peer, MachineClass::Work, 220);
    let _ = put_private_record(
        &mut gate,
        "rec-paired-work",
        "birch confidential memo",
        level::PRIVATE,
        221,
    );
    assert!(!gate.owes_work(), "Work peer is not home: must not spin");
    let report = gate.tick(times(222), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!report.more);
    assert_ne!(report.next_wake, Some(Moment(222)));
    assert_eq!(embedder.seen().len(), 1, "Work peer must not embed");

    reclassify_peer(&mut gate, peer, MachineClass::Hosted, 230);
    let report = gate.tick(times(231), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!gate.owes_work());
    assert_eq!(embedder.seen().len(), 1, "Hosted peer must not embed");

    // Removing the peer keeps embed blocked and ordinary word search intact.
    remove_peer(&mut gate, peer, 240);
    let report = gate.tick(times(241), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!gate.owes_work());
    assert_eq!(embedder.seen().len(), 1, "removed peer must not embed");
    let hits = search_words(&mut gate, "words-after-remove", "birch", 242);
    assert_eq!(hits.len(), 1, "word search remains intact");
}

fn check_stale_and_superseded_revisions() {
    let embedder = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut gate = open_vault(Some(embedder.clone()), BTreeMap::new());
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));
    let link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session,
    );
    assert!(gate.bind_index_embedder(embedder.clone(), link));

    // Write a private record and supersede it via redaction before tick:
    // old text must never reach embed.
    let key = put_private_record(
        &mut gate,
        "rec-superseded",
        "stale confidential original",
        level::RESTRICTED,
        300,
    );
    let _: RowKey = call_verb(
        &mut gate,
        "redact-superseded",
        REDACT,
        &Redaction {
            key: key.clone(),
            text: "current redacted revision".to_string(),
        },
        private_world(),
        Some(private_world()),
        301,
    );
    let report = gate.tick(times(302), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(
        embedder.seen(),
        vec!["current redacted revision".to_string()]
    );
    assert!(!gate.owes_work());
    assert_ne!(report.next_wake, Some(Moment(302)));

    check_pending_stale_and_same_moment_rewrites();
}

fn check_absent_unbound_and_remote_adapters() {
    // 3a. Absent embedder: zero embed calls, no spin, word search intact.
    let mut absent_gate = open_vault(None, BTreeMap::new());
    let key = put_private_record(
        &mut absent_gate,
        "rec-absent",
        "granite ledger private",
        level::PRIVATE,
        400,
    );
    assert!(!absent_gate.owes_work(), "absent embedder must not spin");
    let report = absent_gate.tick(times(401), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!report.more);
    assert_ne!(report.next_wake, Some(Moment(401)));
    let hits = search_words(&mut absent_gate, "words-absent", "granite", 402);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, key);

    // 3b. Installed but UNBOUND embedder: zero embed calls, no spin, word search intact.
    let unbound_emb = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut unbound_gate = open_vault(Some(unbound_emb.clone()), BTreeMap::new());
    let key = put_private_record(
        &mut unbound_gate,
        "rec-unbound",
        "marble archive private",
        level::PRIVATE,
        410,
    );
    assert!(!unbound_gate.owes_work(), "unbound embedder must not spin");
    let report = unbound_gate.tick(times(411), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!report.more);
    assert_ne!(report.next_wake, Some(Moment(411)));
    assert!(
        unbound_emb.seen().is_empty(),
        "unbound embedder must get 0 calls"
    );
    let hits = search_words(&mut unbound_gate, "words-unbound", "marble", 412);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, key);

    // 3c. Remote External adapter over Http: zero embed calls, zero outside sends,
    // no spin, and ordinary word search stays intact.
    let remote_emb = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let outside_port = CountingOutsidePort::new();
    let mut outside_map: BTreeMap<Name, Arc<dyn OutsidePort + Send + Sync>> = BTreeMap::new();
    outside_map.insert(OUTSIDE_PORT, outside_port.clone());
    let mut remote_gate = open_vault(Some(remote_emb.clone()), outside_map);
    let remote_vault = remote_gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let ext_link = remote_http_link(
        remote_vault,
        test_id("cloud-embed-endpoint"),
        outside_port.clone(),
    );
    let _ = remote_gate.bind_index_embedder(remote_emb.clone(), ext_link);
    let key = put_private_record(
        &mut remote_gate,
        "rec-remote",
        "quartz vault private",
        level::PRIVATE,
        420,
    );
    assert!(!remote_gate.owes_work(), "remote adapter must not spin");
    let report = remote_gate.tick(times(421), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(!report.more);
    assert_ne!(report.next_wake, Some(Moment(421)));
    assert!(
        remote_emb.seen().is_empty(),
        "remote adapter must get 0 embed calls"
    );
    assert_eq!(outside_port.sends(), 0, "no cloud/hosted detour");
    let hits = search_words(&mut remote_gate, "words-remote", "quartz", 422);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, key);

    // 3d. InProcess link declaring outbound capability must be rejected (no outbound on home path).
    let leaky_emb = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut leaky_gate = open_vault(Some(leaky_emb.clone()), BTreeMap::new());
    let leaky_vault = leaky_gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let leaky_session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));
    let leaky_link = home_link(
        leaky_vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        vec![PortCall::new(OUTSIDE_PORT, OUTSIDE_OP)],
        leaky_session,
    );
    let _ = leaky_gate.bind_index_embedder(leaky_emb.clone(), leaky_link);
    let _ = put_private_record(
        &mut leaky_gate,
        "rec-leaky",
        "slate secret record",
        level::RESTRICTED,
        430,
    );
    assert!(
        !leaky_gate.owes_work(),
        "home link with outside port must not spin"
    );
    let report = leaky_gate.tick(times(431), TickBudget::default());
    assert!(report.refused.is_empty());
    assert!(
        leaky_emb.seen().is_empty(),
        "outbound-capable in-process embedder must get 0 calls"
    );
    let hits = search_words(&mut leaky_gate, "words-leaky", "slate", 432);
    assert_eq!(hits.len(), 1);
}

#[derive(Serialize, Deserialize)]
struct ProbeWriteArgs {
    tag: String,
    text: String,
    level: u8,
}

#[derive(Serialize, Deserialize)]
struct ProbeOverwriteArgs {
    key: RowKey,
    new_text: Option<String>,
    new_field: Option<(String, String)>,
    observed: bool,
}

fn probe_kind() -> KindDecl {
    let mut kind = KindDecl::new(KIND_PROBE_NOTE, TABLE_RECORD, Shape::Record)
        .stays_on_one_machine("local probe note for index verification");
    kind.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    kind
}

fn probe_declaration() -> Declaration {
    let mut decl = Declaration::new(PACK_PROBE, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.kinds = vec![probe_kind()];
    decl.effects = vec![EffectDecl {
        name: EFFECT_PROBE,
        guarded: false,
    }];
    let class = core_checkin::classes::REVERSIBLE_WORK;
    decl.verbs = vec![
        VerbDecl::write(
            VERB_PROBE_WRITE,
            FORM_PROBE,
            FORM_PROBE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_PROBE],
        ),
        VerbDecl::write(
            VERB_PROBE_OVERWRITE,
            FORM_PROBE,
            FORM_PROBE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_PROBE],
        ),
        VerbDecl::write(
            VERB_PROBE_RECONCILE,
            FORM_PROBE,
            FORM_PROBE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_PROBE],
        ),
        VerbDecl::write(
            VERB_PROBE_REOWE,
            FORM_PROBE,
            FORM_PROBE,
            class,
            Undo::OneWay,
            &[EFFECT_PROBE],
        ),
        VerbDecl::read(VERB_PROBE_INSPECT, FORM_PROBE, FORM_PROBE),
    ];
    decl
}

struct ProbeBody;

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        probe_declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(UNUSED_WORD, "bad probe input frame"))?;
        let kind = probe_kind();
        if *name == VERB_PROBE_INSPECT {
            let key: RowKey = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad probe inspect args"))?;
            let row = view
                .get(&key)
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "missing probe row"))?;
            let body = row
                .body::<RecordBody>()
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "bad probe record body"))?;
            let meta = (row.stamp.when, row.version(), body.text, body.level);
            return Ok(Answer {
                output: postcard::to_allocvec(&meta).expect("encode meta"),
                ..Answer::default()
            });
        }
        if *name == VERB_PROBE_WRITE {
            let args: ProbeWriteArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad probe write args"))?;
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            let (rid, batch) = core.memory().put_record(
                view,
                &kind,
                &wcx,
                NewRecord {
                    place: cx.place,
                    text: args.text,
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: args.level,
                    written_from: Vec::new(),
                    origin: args.tag.into_bytes(),
                },
            )?;
            let key = record_key(rid);
            return Ok(Answer {
                output: postcard::to_allocvec(&key).expect("encode key"),
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_PROBE_OVERWRITE {
            let args: ProbeOverwriteArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad probe overwrite args"))?;
            let row = view
                .get(&args.key)
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "missing probe row"))?;
            let mut body = row
                .body::<RecordBody>()
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "bad probe record body"))?;
            if let Some(new_text) = args.new_text {
                body.text = new_text;
            }
            if let Some((k, v)) = args.new_field {
                body.fields.insert(k, v);
            }
            if args.observed {
                body.source = Source::Observed;
            }
            let batch = Batch::new().put(draft(args.key, KIND_PROBE_NOTE, row.place, &body));
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("encode unit"),
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_PROBE_RECONCILE || *name == VERB_PROBE_REOWE {
            let key: RowKey = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad probe key args"))?;
            let row = view
                .get(&key)
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "missing probe row"))?;
            let body = row
                .body::<RecordBody>()
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "bad probe record body"))?;
            let sources = match lineage_held(view, &key) {
                Held::Ground => Vec::new(),
                Held::Lineage(lin) => lin.marks(),
                Held::Unreadable => Vec::new(),
            };
            let mut doc = IndexDoc::new(key.clone(), row.place, cx.at, body.level);
            doc.text = Some(body.text.clone());
            doc.sources = sources;
            let mut ix = Upkeep::new(view);
            ix.index(&doc, &kind.indexed);
            let mut index_batch = ix.finish();
            let wants_snapshot = index_batch.wants.clone();
            index_batch.expects.retain(|e| {
                wants_snapshot.iter().any(|w| match w {
                    Want::Put(d) => d.key == e.key,
                    Want::Delete(k) => *k == e.key,
                    Want::Owe { .. } => false,
                })
            });
            if *name == VERB_PROBE_RECONCILE {
                index_batch
                    .wants
                    .retain(|w| !matches!(w, Want::Owe { work, .. } if *work == WORK_VECTOR));
            }
            let mut batch = Batch::new()
                .put(draft(key.clone(), KIND_PROBE_NOTE, row.place, &body))
                .and(index_batch);
            if *name == VERB_PROBE_REOWE {
                batch = batch.owe(WORK_VECTOR, encode_row_key(&key));
            }
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("encode unit"),
                batch,
                ..Answer::default()
            });
        }
        Err(Refusal::new(UNUSED_WORD, "unknown probe verb"))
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

struct SwitchingEmbedder {
    space: Id,
    answer: Mutex<Option<Vec<f32>>>,
    seen: Mutex<Vec<String>>,
}

impl SwitchingEmbedder {
    fn new(space: Id, answer: Option<Vec<f32>>) -> Arc<Self> {
        Arc::new(Self {
            space,
            answer: Mutex::new(answer),
            seen: Mutex::new(Vec::new()),
        })
    }

    fn set_answer(&self, answer: Option<Vec<f32>>) {
        *self.answer.lock().expect("answer lock") = answer;
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().expect("seen lock").clone()
    }
}

impl Embedder for SwitchingEmbedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.seen.lock().expect("seen lock").push(text.to_string());
        self.answer.lock().expect("answer lock").clone()
    }

    fn space(&self) -> Id {
        self.space
    }
}

struct DualEmbedderPort {
    space: Id,
    vector: Vec<f32>,
    seen: Mutex<Vec<String>>,
}

impl DualEmbedderPort {
    fn new(space: Id, vector: Vec<f32>) -> Arc<Self> {
        Arc::new(Self {
            space,
            vector,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().expect("seen lock").clone()
    }
}

impl Embedder for DualEmbedderPort {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.seen.lock().expect("seen lock").push(text.to_string());
        Some(self.vector.clone())
    }

    fn space(&self) -> Id {
        self.space
    }
}

impl ModelPort for DualEmbedderPort {
    fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.to_vec())
    }
}

fn open_vault_with_probe(embedder: Option<Arc<dyn Embedder + Send + Sync>>) -> Gate {
    let decl = probe_declaration();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody);
    let ports = Ports {
        embedder,
        ..Ports::default()
    };
    let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(10))
        .compiled(vec![decl.clone()])
        .bodies(vec![body])
        .ports(ports)
        .start(Start::OwnersKey)
        .first_person("Builder Person")
        .open()
        .expect("probe vault opens");
    let _ = gate.tick(times(11), TickBudget::default());

    let call = CallId::of(&[b"install-index-probe"]);
    let presented = gate
        .present_signing_key(call, times(12))
        .expect("owner signing key");
    let input = ActInput {
        args: decl.encode(),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        CallReq {
            call,
            verb: Name::new("pack.install"),
            input,
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        times(12),
    ) {
        CallAnswer::Done { .. } => {}
        other => panic!("pack.install failed: {other:?}"),
    }
    let _ = gate.tick(times(13), TickBudget::default());
    gate
}

fn check_cache_identity_reuse_in_space(space: Id, expected_kind: ChannelKind, vector: Vec<f32>) {
    let embedder = RecordingEmbedder::new(space, vector.clone());
    let mut gate = open_vault_with_probe(Some(embedder.clone()));
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let session = Arc::new(Mutex::new(Some(expected_kind)));
    let link = home_link(
        vault,
        expected_kind,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session,
    );
    assert!(gate.bind_index_embedder(embedder.clone(), link));

    let key: RowKey = call_verb(
        &mut gate,
        "probe-write-cache",
        VERB_PROBE_WRITE,
        &ProbeWriteArgs {
            tag: "cache-reuse-note".to_string(),
            text: "quartz compass cached ledger".to_string(),
            level: level::PRIVATE,
        },
        private_world(),
        None,
        150,
    );
    assert!(gate.owes_work());
    let first = gate.tick(times(151), TickBudget::default());
    assert!(first.refused.is_empty());
    assert_eq!(first.drained, 1);
    assert_eq!(
        embedder.seen(),
        vec!["quartz compass cached ledger".to_string()]
    );
    assert!(!gate.owes_work());

    // Re-owe identical work in the same embedding space: vector_fill must reuse the cached vector
    // with zero extra adapter calls and clear the marker cleanly.
    let (): () = call_verb(
        &mut gate,
        "probe-reowe-cache",
        VERB_PROBE_REOWE,
        &key,
        private_world(),
        None,
        152,
    );
    assert!(gate.owes_work(), "re-owed vector marker must be runnable");
    let second = gate.tick(times(153), TickBudget::default());
    assert!(second.refused.is_empty());
    assert_eq!(
        second.drained, 1,
        "cache-hit vector marker must drain and clear cleanly"
    );
    assert!(!gate.owes_work(), "cleared cache-hit marker must not spin");
    assert_ne!(second.next_wake, Some(Moment(153)));
    assert_eq!(
        embedder.seen().len(),
        1,
        "re-owing identical work in the same space must reuse cached vector without calling embed"
    );
    if space == unnamed_space() {
        let hits = search_vector(&mut gate, "cache-reuse-vec-search", vector, 154);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, key);
    }
}

fn check_pending_stale_and_same_moment_rewrites() {
    let embedder = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut gate = open_vault_with_probe(Some(embedder.clone()));
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));
    let link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session,
    );
    assert!(gate.bind_index_embedder(embedder.clone(), link));

    // 4a. Source-only text overwrite leaves TABLE_TEXT stale: must be Blocked (zero adapter calls,
    // no spin, marker retained pending rather than cleared as NothingOwed).
    let k_text: RowKey = call_verb(
        &mut gate,
        "probe-write-stale-text",
        VERB_PROBE_WRITE,
        &ProbeWriteArgs {
            tag: "stale-text-note".to_string(),
            text: "stale original text".to_string(),
            level: level::PRIVATE,
        },
        private_world(),
        None,
        310,
    );
    assert!(gate.owes_work());
    let (): () = call_verb(
        &mut gate,
        "probe-overwrite-stale-text",
        VERB_PROBE_OVERWRITE,
        &ProbeOverwriteArgs {
            key: k_text.clone(),
            new_text: Some("newer live replacement text".to_string()),
            new_field: None,
            observed: false,
        },
        private_world(),
        None,
        311,
    );
    assert!(
        !gate.owes_work(),
        "stale pending text entry must not advertise runnable work"
    );
    let blocked = gate.tick(times(312), TickBudget::default());
    assert!(blocked.refused.is_empty());
    assert!(!blocked.more);
    assert_ne!(blocked.next_wake, Some(Moment(312)));
    assert_eq!(
        blocked.drained, 0,
        "stale text entry must be blocked, not drained/cleared"
    );
    assert!(
        !blocked.receipts.iter().any(|r| r.verb == WORK_VECTOR),
        "stale text entry must not commit a WORK_VECTOR clear receipt"
    );
    assert!(
        embedder.seen().is_empty(),
        "stale text entry must never reach embed"
    );

    // Reconcile TABLE_TEXT to the live source WITHOUT re-owing WORK_VECTOR: proves the stale
    // marker was retained pending (a buggy clear/NothingOwed leaves owes_work() false here).
    let (): () = call_verb(
        &mut gate,
        "probe-reconcile-stale-text",
        VERB_PROBE_RECONCILE,
        &k_text,
        private_world(),
        None,
        313,
    );
    assert!(
        gate.owes_work(),
        "retained pending stale marker must wake once TABLE_TEXT matches live source"
    );
    let healed = gate.tick(times(314), TickBudget::default());
    assert!(healed.refused.is_empty());
    assert_eq!(healed.drained, 1, "retained marker drains once reconciled");
    assert_eq!(
        embedder.seen(),
        vec!["newer live replacement text".to_string()]
    );
    assert!(!gate.owes_work());

    // 4b. Same-Moment non-text version rewrite: text, level, place, lineage and Moment stay equal,
    // while non-text fields and row version advance without updating TABLE_TEXT.
    let k_same: RowKey = call_verb(
        &mut gate,
        "probe-write-same-moment",
        VERB_PROBE_WRITE,
        &ProbeWriteArgs {
            tag: "same-moment-note".to_string(),
            text: "same moment steady words".to_string(),
            level: level::PRIVATE,
        },
        private_world(),
        None,
        320,
    );
    let (before_when, before_ver, before_text, before_level): (Moment, Id, String, u8) = call_verb(
        &mut gate,
        "probe-inspect-before",
        VERB_PROBE_INSPECT,
        &k_same,
        private_world(),
        None,
        320,
    );
    let (): () = call_verb(
        &mut gate,
        "probe-overwrite-same-moment",
        VERB_PROBE_OVERWRITE,
        &ProbeOverwriteArgs {
            key: k_same.clone(),
            new_text: None,
            new_field: Some(("rev".to_string(), "2".to_string())),
            observed: true,
        },
        private_world(),
        None,
        320,
    );
    let (after_when, after_ver, after_text, after_level): (Moment, Id, String, u8) = call_verb(
        &mut gate,
        "probe-inspect-after",
        VERB_PROBE_INSPECT,
        &k_same,
        private_world(),
        None,
        320,
    );
    assert_eq!(
        after_when, before_when,
        "same-Moment non-text rewrite must keep the exact same stamp Moment"
    );
    assert_ne!(
        after_ver, before_ver,
        "same-Moment non-text rewrite must advance the source row version"
    );
    assert_eq!(after_text, before_text);
    assert_eq!(after_level, before_level);
    assert!(
        !gate.owes_work(),
        "same-Moment non-text rewrite must block stale text entry without spin"
    );
    let blocked_same = gate.tick(times(321), TickBudget::default());
    assert!(blocked_same.refused.is_empty());
    assert!(!blocked_same.more);
    assert_ne!(blocked_same.next_wake, Some(Moment(321)));
    assert_eq!(
        blocked_same.drained, 0,
        "same-Moment stale marker must stay pending, not drain or clear"
    );
    assert!(
        !blocked_same.receipts.iter().any(|r| r.verb == WORK_VECTOR),
        "same-Moment stale entry must emit no WORK_VECTOR receipt"
    );
    assert_eq!(
        embedder.seen().len(),
        1,
        "same-Moment non-text rewrite must never reach embed"
    );

    // Reconcile without re-owing to confirm marker retention on same-Moment stale block too.
    let (): () = call_verb(
        &mut gate,
        "probe-reconcile-same-moment",
        VERB_PROBE_RECONCILE,
        &k_same,
        private_world(),
        None,
        322,
    );
    assert!(
        gate.owes_work(),
        "retained pending marker wakes after same-Moment rewrite is reconciled"
    );
    let healed_same = gate.tick(times(323), TickBudget::default());
    assert!(healed_same.refused.is_empty());
    assert_eq!(healed_same.drained, 1);
    assert_eq!(embedder.seen().len(), 2);
    assert_eq!(embedder.seen()[1], "same moment steady words");
    assert!(!gate.owes_work());
}

fn check_no_answer_and_gate_drop_release() {
    // NoAnswer keeps the marker pending without spin until readiness/binding changes.
    let switching = SwitchingEmbedder::new(unnamed_space(), None);
    let mut gate = open_vault(Some(switching.clone()), BTreeMap::new());
    let vault = gate
        .open_report()
        .expect("open report")
        .vault
        .expect("vault")
        .0;
    let session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));
    let link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session.clone(),
    );
    assert!(gate.bind_index_embedder(switching.clone(), link));

    let _ = put_private_record(
        &mut gate,
        "rec-no-answer",
        "obsidian quiet draft",
        level::PRIVATE,
        500,
    );
    assert!(gate.owes_work());
    let r1 = gate.tick(times(501), TickBudget::default());
    assert!(r1.refused.is_empty());
    assert_eq!(r1.drained, 0);
    assert!(!r1.more);
    assert_ne!(r1.next_wake, Some(Moment(501)));
    assert_eq!(switching.seen(), vec!["obsidian quiet draft".to_string()]);
    assert!(
        !gate.owes_work(),
        "owes_work must return false after NoAnswer without readiness/source change"
    );

    let r2 = gate.tick(times(502), TickBudget::default());
    assert!(r2.refused.is_empty());
    assert_eq!(
        switching.seen().len(),
        1,
        "repeated tick must not spin-call adapter after NoAnswer"
    );

    // Rebinding after adapter becomes ready wakes the pending marker and drains it once.
    switching.set_answer(Some(vec![1.0, 0.0]));
    let rebind_link = home_link(
        vault,
        ChannelKind::InProcess,
        ports::EMBEDDER,
        WORK_VECTOR,
        Vec::new(),
        session,
    );
    assert!(gate.bind_index_embedder(switching.clone(), rebind_link));
    assert!(gate.owes_work(), "rebind wakes pending NoAnswer marker");
    let r3 = gate.tick(times(503), TickBudget::default());
    assert!(r3.refused.is_empty());
    assert_eq!(r3.drained, 1);
    assert_eq!(switching.seen().len(), 2);
    assert!(!gate.owes_work());

    // Dropping Gate releases a shared Arc implementing both Embedder and ModelPort.
    let dual = DualEmbedderPort::new(unnamed_space(), vec![1.0, 0.0]);
    let weak: Weak<DualEmbedderPort> = Arc::downgrade(&dual);
    {
        let mut dual_gate = open_vault(Some(dual.clone()), BTreeMap::new());
        let dual_vault = dual_gate
            .open_report()
            .expect("open report")
            .vault
            .expect("vault")
            .0;
        let (pin, body) = StandInBody::new(PACK_HOME, b"dual-embedder-body");
        let transport = Transport::Runtime(dual.clone());
        let session_transport = transport.clone();
        let generation = test_id("dual-session-gen");
        let dual_link = Link {
            path: ModelPath {
                call: PortCall::new(ports::EMBEDDER, WORK_VECTOR).filled_by(PACK_HOME),
                entry: ENTRY_EMBED,
                pin,
                body,
                transport,
                outside: Vec::new(),
            },
            expected: ChannelKind::InProcess,
            attest: Some(Arc::new(move || {
                Some(Session {
                    vault: dual_vault,
                    generation,
                    kind: ChannelKind::InProcess,
                    transport: session_transport.clone(),
                })
            })),
        };
        assert!(dual_gate.bind_index_embedder(dual.clone(), dual_link));
        let _ = put_private_record(
            &mut dual_gate,
            "rec-dual-drop",
            "silver harbour note",
            level::PRIVATE,
            510,
        );
        let r = dual_gate.tick(times(511), TickBudget::default());
        assert!(r.refused.is_empty());
        assert_eq!(dual.seen(), vec!["silver harbour note".to_string()]);
        drop(dual);
        assert!(weak.strong_count() > 0);
    }
    assert_eq!(
        weak.strong_count(),
        0,
        "dropping Gate must release shared Embedder + Transport::Runtime Arc"
    );
}

const PACK_DURABLE_PROBE: Name = Name::new("standin.durable_witness_probe");
const KIND_DURABLE_RECORD: Name = Name::new("standin.durable_witness_probe.record");
const KIND_DURABLE_ENTITY: Name = Name::new("standin.durable_witness_probe.entity");
const KIND_DURABLE_CUSTOM: Name = Name::new("standin.durable_witness_probe.custom");
const TABLE_DURABLE_CUSTOM: Name = Name::new("standin.durable_witness_probe.custom");
const VERB_DURABLE_PUT_REC: Name = Name::new("standin.durable_witness_probe.put_rec");
const VERB_DURABLE_OVERWRITE_REC: Name = Name::new("standin.durable_witness_probe.overwrite_rec");
const VERB_DURABLE_REOWE_ONLY: Name = Name::new("standin.durable_witness_probe.reowe_only");
const VERB_DURABLE_PUT_ENTITY: Name = Name::new("standin.durable_witness_probe.put_entity");
const VERB_DURABLE_EDIT_DOC: Name = Name::new("standin.durable_witness_probe.edit_doc");
const FORM_DURABLE: Name = Name::new("standin.durable_witness_probe.form");
const EFFECT_DURABLE: Name = Name::new("standin.durable_witness_probe.write");

#[derive(Serialize, Deserialize)]
struct DurableEntityArgs {
    tag: String,
    label: String,
    field_key: String,
    field_val: String,
}

#[derive(Serialize, Deserialize)]
struct DurableEditDocArgs {
    entity: EntityId,
    insert: String,
}

fn durable_record_kind() -> KindDecl {
    let mut kind = KindDecl::new(KIND_DURABLE_RECORD, TABLE_RECORD, Shape::Record)
        .stays_on_one_machine("durable witness probe record");
    kind.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    kind
}

fn durable_entity_kind() -> KindDecl {
    let mut kind = KindDecl::new(
        KIND_DURABLE_ENTITY,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .stays_on_one_machine("durable witness probe entity");
    kind.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    kind
}

fn durable_custom_kind() -> KindDecl {
    let mut kind = KindDecl::new(KIND_DURABLE_CUSTOM, TABLE_DURABLE_CUSTOM, Shape::Table)
        .stays_on_one_machine("durable witness probe custom table");
    kind.indexed = Indexed {
        words: false,
        vector: true,
        graph: false,
    };
    kind
}

fn durable_probe_declaration() -> Declaration {
    let mut decl = Declaration::new(PACK_DURABLE_PROBE, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.kinds = vec![
        durable_record_kind(),
        durable_entity_kind(),
        durable_custom_kind(),
    ];
    decl.effects = vec![EffectDecl {
        name: EFFECT_DURABLE,
        guarded: false,
    }];
    let class = core_checkin::classes::REVERSIBLE_WORK;
    decl.verbs = vec![
        VerbDecl::write(
            VERB_DURABLE_PUT_REC,
            FORM_DURABLE,
            FORM_DURABLE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_DURABLE],
        ),
        VerbDecl::write(
            VERB_DURABLE_OVERWRITE_REC,
            FORM_DURABLE,
            FORM_DURABLE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_DURABLE],
        ),
        VerbDecl::write(
            VERB_DURABLE_REOWE_ONLY,
            FORM_DURABLE,
            FORM_DURABLE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_DURABLE],
        ),
        VerbDecl::write(
            VERB_DURABLE_PUT_ENTITY,
            FORM_DURABLE,
            FORM_DURABLE,
            class.clone(),
            Undo::OneWay,
            &[EFFECT_DURABLE],
        ),
        VerbDecl::write(
            VERB_DURABLE_EDIT_DOC,
            FORM_DURABLE,
            FORM_DURABLE,
            class,
            Undo::OneWay,
            &[EFFECT_DURABLE],
        ),
    ];
    decl
}

struct DurableProbeBody;

impl CompiledBody for DurableProbeBody {
    fn pin(&self) -> Pin {
        durable_probe_declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(UNUSED_WORD, "bad durable probe frame"))?;
        let wcx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        if *name == VERB_DURABLE_PUT_REC {
            let args: ProbeWriteArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad durable rec args"))?;
            let (rid, batch) = core.memory().put_record(
                view,
                &durable_record_kind(),
                &wcx,
                NewRecord {
                    place: cx.place,
                    text: args.text,
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: args.level,
                    written_from: Vec::new(),
                    origin: args.tag.into_bytes(),
                },
            )?;
            return Ok(Answer {
                output: postcard::to_allocvec(&record_key(rid)).expect("encode key"),
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_DURABLE_OVERWRITE_REC {
            let args: ProbeOverwriteArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad durable overwrite args"))?;
            let row = view
                .get(&args.key)
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "missing durable rec row"))?;
            let mut body = row
                .body::<RecordBody>()
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "bad durable rec body"))?;
            if let Some(new_text) = args.new_text {
                body.text = new_text;
            }
            if let Some((k, v)) = args.new_field {
                body.fields.insert(k, v);
            }
            if args.observed {
                body.source = Source::Observed;
            }
            let batch = Batch::new().put(draft(args.key, KIND_DURABLE_RECORD, row.place, &body));
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("encode unit"),
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_DURABLE_REOWE_ONLY {
            let key: RowKey = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad reowe key"))?;
            let row = view
                .get(&key)
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "missing row to reowe"))?;
            let body = row
                .body::<RecordBody>()
                .ok_or_else(|| Refusal::new(UNUSED_WORD, "bad reowe body"))?;
            let batch = Batch::new()
                .put(draft(key.clone(), KIND_DURABLE_RECORD, row.place, &body))
                .owe(WORK_VECTOR, encode_row_key(&key));
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("encode unit"),
                batch,
                ..Answer::default()
            });
        }
        let retain_written_expects = |batch: &mut Batch| {
            let wants_snapshot = batch.wants.clone();
            batch.expects.retain(|e| {
                wants_snapshot.iter().any(|w| match w {
                    Want::Put(d) => d.key == e.key,
                    Want::Delete(k) => *k == e.key,
                    Want::Owe { .. } => false,
                })
            });
        };
        if *name == VERB_DURABLE_PUT_ENTITY {
            let args: DurableEntityArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad durable entity args"))?;
            let eid = entity_id(&KIND_DURABLE_ENTITY, args.tag.as_bytes());
            let mut body = EntityBody::new(KIND_DURABLE_ENTITY, args.label)
                .with(&args.field_key, args.field_val);
            body.level = level::PRIVATE;
            let mut batch = put_entity(
                view,
                &durable_entity_kind(),
                &wcx,
                eid,
                cx.place,
                &body,
                &[],
            )?;
            retain_written_expects(&mut batch);
            return Ok(Answer {
                output: postcard::to_allocvec(&eid).expect("encode entity id"),
                batch,
                ..Answer::default()
            });
        }
        if *name == VERB_DURABLE_EDIT_DOC {
            let args: DurableEditDocArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(UNUSED_WORD, "bad durable edit doc args"))?;
            let mut batch = edit_document(
                view,
                &durable_entity_kind(),
                &wcx,
                args.entity,
                DocumentChange {
                    offset: 0,
                    remove: 0,
                    insert: args.insert,
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )?;
            retain_written_expects(&mut batch);
            return Ok(Answer {
                output: postcard::to_allocvec(&()).expect("encode unit"),
                batch,
                ..Answer::default()
            });
        }
        Err(Refusal::new(UNUSED_WORD, "unknown durable probe verb"))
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

fn open_folder_with_durable_probe(
    folder: &std::path::Path,
    keys: &std::path::Path,
    embedder: Option<Arc<dyn Embedder + Send + Sync>>,
) -> Gate {
    let decl = durable_probe_declaration();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(DurableProbeBody);
    let ks = Keystore::open(keys).expect("open keystore");
    let mut gate = OpenArgs::new(StoreAt::Folder(folder.to_path_buf()), ks, times(10))
        .compiled(vec![decl.clone()])
        .bodies(vec![body])
        .ports(Ports {
            embedder,
            ..Ports::default()
        })
        .start(Start::OwnersKey)
        .first_person("Local Owner")
        .open()
        .expect("durable probe vault opens");
    let _ = gate.tick(times(11), TickBudget::default());

    let call = CallId::of(&[b"install-durable-probe"]);
    let presented = gate
        .present_signing_key(call, times(12))
        .expect("owner signing key");
    let input = ActInput {
        args: decl.encode(),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        CallReq {
            call,
            verb: Name::new("pack.install"),
            input,
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        times(12),
    ) {
        CallAnswer::Done { .. } => {}
        other => panic!("durable pack.install failed: {other:?}"),
    }
    let _ = gate.tick(times(13), TickBudget::default());
    gate
}

fn reopen_folder_with_durable_probe(
    folder: &std::path::Path,
    keys: &std::path::Path,
    embedder: Option<Arc<dyn Embedder + Send + Sync>>,
    at: u64,
) -> Gate {
    let decl = durable_probe_declaration();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(DurableProbeBody);
    let ks = Keystore::open(keys).expect("reopen keystore");
    let args = OpenArgs::new(StoreAt::Folder(folder.to_path_buf()), ks, times(at))
        .compiled(vec![decl])
        .bodies(vec![body])
        .ports(Ports {
            embedder: embedder.clone(),
            ..Ports::default()
        });
    let mut gate = Gate::open_existing(OpenRequest::from(args)).expect("reopen durable vault");
    if let Some(emb) = embedder {
        let vault = gate
            .open_report()
            .expect("open report")
            .vault
            .expect("vault")
            .0;
        let session = Arc::new(Mutex::new(Some(ChannelKind::InProcess)));
        let link = home_link(
            vault,
            ChannelKind::InProcess,
            ports::EMBEDDER,
            WORK_VECTOR,
            Vec::new(),
            session,
        );
        assert!(gate.bind_index_embedder(emb, link));
    }
    gate
}

fn apply_raw_store(
    folder: &std::path::Path,
    keys: &std::path::Path,
    f: impl FnOnce(&core_store::Snapshot) -> Change,
) {
    let text = std::fs::read_to_string(folder.join(FILE_KEY_NAME_FILE)).expect("file key name");
    let name = FileKeyName::from_text(&text).expect("parse file key name");
    let ks = Keystore::open(keys).expect("open keystore");
    let key = ks.file_key_named(&name).expect("file key");
    let (store, mut writer) = Store::open(folder, key, FORMAT_STAMP).expect("open raw store");
    let snap = store.snapshot();
    let change = f(&snap);
    writer.apply(change).expect("raw store apply");
}

fn check_durable_witness_across_prune_reopen_and_reowe() {
    // Part A: All 4 paths + non-record/claim/entity mismatch fail closed after prune_feed + reopen,
    // AND re-owing WORK_VECTOR (new marker.token) keeps stale entries Blocked on same Gate & reopen.
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("vault-stale");
    let keys = dir.path().join("keys-stale");

    let mut gate = open_folder_with_durable_probe(&folder, &keys, None);
    let owner = gate.first_person().expect("owner");
    let machine = gate.machine();
    let peer = pair_peer(&mut gate, MachineClass::Yours, 20);

    // Path 4: write record at Moment(100), rebuild via WORK_INDEX_OWED (index_one) at Moment(100),
    // then rewrite source row at the SAME Moment(100) with a non-text change.
    let p4_key = put_private_record(
        &mut gate,
        "int-p4",
        "int path four text",
        level::PRIVATE,
        100,
    );
    drop(gate);
    apply_raw_store(&folder, &keys, |snap| {
        let mut rm = Upkeep::new(snap);
        rm.remove(&p4_key);
        let batch = rm.finish().owe(WORK_INDEX_OWED, encode_row_key(&p4_key));
        Change::from_batch(
            batch,
            &Stamp {
                who: owner.0,
                when: Moment(100),
                basis: test_id("int-p4-rm"),
                machine,
            },
        )
    });
    let mut gate = reopen_folder_with_durable_probe(&folder, &keys, None, 100);
    let r = gate.tick(times(100), TickBudget::default());
    assert!(r.refused.is_empty());
    assert!(
        gate.store_snapshot()
            .markers(&WORK_VECTOR)
            .iter()
            .any(|m| m.key == encode_row_key(&p4_key)),
        "index_one rebuilt TABLE_TEXT and owed WORK_VECTOR"
    );

    // Path 2a & 2b: entity edit_document at Moment(115), then same-Moment entity & doc rewrites.
    let e2a: EntityId = call_verb(
        &mut gate,
        "int-p2a-put",
        VERB_DURABLE_PUT_ENTITY,
        &DurableEntityArgs {
            tag: "int-e2a".to_string(),
            label: "int entity two a".to_string(),
            field_key: "k1".to_string(),
            field_val: "steady".to_string(),
        },
        private_world(),
        None,
        110,
    );
    let (): () = call_verb(
        &mut gate,
        "int-p2a-edit",
        VERB_DURABLE_EDIT_DOC,
        &DurableEditDocArgs {
            entity: e2a,
            insert: "doc two a".to_string(),
        },
        private_world(),
        None,
        115,
    );
    let e2b: EntityId = call_verb(
        &mut gate,
        "int-p2b-put",
        VERB_DURABLE_PUT_ENTITY,
        &DurableEntityArgs {
            tag: "int-e2b".to_string(),
            label: "int entity two b".to_string(),
            field_key: "k1".to_string(),
            field_val: "steady".to_string(),
        },
        private_world(),
        None,
        110,
    );
    let (): () = call_verb(
        &mut gate,
        "int-p2b-edit",
        VERB_DURABLE_EDIT_DOC,
        &DurableEditDocArgs {
            entity: e2b,
            insert: "doc two b".to_string(),
        },
        private_world(),
        None,
        115,
    );

    // Path 1: put_entity at Moment(115) while document exists, then same-Moment doc rewrite.
    let e1: EntityId = call_verb(
        &mut gate,
        "int-p1-put-init",
        VERB_DURABLE_PUT_ENTITY,
        &DurableEntityArgs {
            tag: "int-e1".to_string(),
            label: "int entity one".to_string(),
            field_key: "k1".to_string(),
            field_val: "steady".to_string(),
        },
        private_world(),
        None,
        110,
    );
    let (): () = call_verb(
        &mut gate,
        "int-p1-edit",
        VERB_DURABLE_EDIT_DOC,
        &DurableEditDocArgs {
            entity: e1,
            insert: "doc one".to_string(),
        },
        private_world(),
        None,
        115,
    );
    let _: EntityId = call_verb(
        &mut gate,
        "int-p1-put-again",
        VERB_DURABLE_PUT_ENTITY,
        &DurableEntityArgs {
            tag: "int-e1".to_string(),
            label: "int entity one updated".to_string(),
            field_key: "k1".to_string(),
            field_val: "steady".to_string(),
        },
        private_world(),
        None,
        115,
    );

    // Path 3: Gate::receive peer record v1 at Moment(120), then overwrite with peer v2 same Moment.
    let p3_key = record_key(core_rows::memory::RecordId(test_id("int-p3-peer")));
    let p3_body_v1 = RecordBody {
        writer: Writer {
            id: owner.0,
            class: WriterClass::Human,
        },
        text: "int peer steady words".to_string(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
    };
    let p3_row_v1 = Row::new(
        KIND_RECORD,
        private_world(),
        Stamp {
            who: owner.0,
            when: Moment(120),
            basis: test_id("int-p3-basis-v1"),
            machine: peer.0,
        },
        bytes(&p3_body_v1),
    );
    let recv = gate.receive(
        peer,
        vec![encode(&Unit::Row(CarriedRow::new(
            p3_key.clone(),
            p3_row_v1,
            MergeRule::LaterStamp,
            Vec::new(),
        )))],
        times(120),
    );
    assert!(recv.refused.is_empty());
    assert_eq!(recv.taken, 1);

    // Same-Gate re-owe target via durable probe record (overwritten without touching TABLE_TEXT).
    let reowe_key: RowKey = call_verb(
        &mut gate,
        "int-reowe-put",
        VERB_DURABLE_PUT_REC,
        &ProbeWriteArgs {
            tag: "int-reowe-rec".to_string(),
            text: "int reowe steady words".to_string(),
            level: level::PRIVATE,
        },
        private_world(),
        None,
        125,
    );
    let (): () = call_verb(
        &mut gate,
        "int-reowe-overwrite",
        VERB_DURABLE_OVERWRITE_REC,
        &ProbeOverwriteArgs {
            key: reowe_key.clone(),
            new_text: None,
            new_field: Some(("rev".to_string(), "2".to_string())),
            observed: true,
        },
        private_world(),
        None,
        125,
    );
    drop(gate);

    // Apply all same-Moment non-text rewrites + unverified custom non-record/claim/entity entry.
    let custom_key = RowKey::new(TABLE_DURABLE_CUSTOM, b"int-custom-1".to_vec());
    apply_raw_store(&folder, &keys, |snap| {
        let mut ops = Vec::new();
        // Path 4 same-Moment non-text rewrite.
        let p4_old = snap.get(&p4_key).expect("p4 row");
        let mut p4_body = p4_old.body::<RecordBody>().expect("p4 body");
        p4_body.source = Source::Observed;
        p4_body.fields.insert("rev".to_string(), "2".to_string());
        ops.push(Op::Put {
            key: p4_key.clone(),
            row: Row::new(
                p4_old.kind,
                p4_old.place,
                Stamp {
                    basis: test_id("int-p4-ow-basis"),
                    ..p4_old.stamp
                },
                bytes(&p4_body),
            ),
        });
        // Path 2a same-Moment entity_row non-text rewrite.
        let e2a_key = entity_key(e2a);
        let e2a_old = snap.get(&e2a_key).expect("e2a row");
        let mut e2a_body =
            EntityBody::new(KIND_DURABLE_ENTITY, "int entity two a").with("k2", "steady");
        e2a_body.level = level::PRIVATE;
        ops.push(Op::Put {
            key: e2a_key,
            row: Row::new(
                e2a_old.kind,
                e2a_old.place,
                Stamp {
                    basis: test_id("int-p2a-ow-basis"),
                    ..e2a_old.stamp
                },
                bytes(&e2a_body),
            ),
        });
        // Path 2b same-Moment doc_row non-text rewrite.
        let (doc2b_k, doc2b_old) = snap
            .scan(&TABLE_DOCUMENT, &e2b.0.to_stored())
            .into_iter()
            .map(|(k, r)| (RowKey::new(TABLE_DOCUMENT, k), r))
            .find(|(k, _)| document_key_parts(k).is_some())
            .expect("e2b doc");
        let mut doc2b = doc2b_old.body::<DocumentEdit>().expect("doc2b edit");
        doc2b.source = Source::Observed;
        ops.push(Op::Put {
            key: doc2b_k,
            row: Row::new(
                doc2b_old.kind,
                doc2b_old.place,
                Stamp {
                    basis: test_id("int-p2b-ow-basis"),
                    ..doc2b_old.stamp
                },
                bytes(&doc2b),
            ),
        });
        // Path 1 same-Moment doc_row non-text rewrite.
        let (doc1_k, doc1_old) = snap
            .scan(&TABLE_DOCUMENT, &e1.0.to_stored())
            .into_iter()
            .map(|(k, r)| (RowKey::new(TABLE_DOCUMENT, k), r))
            .find(|(k, _)| document_key_parts(k).is_some())
            .expect("e1 doc");
        let mut doc1 = doc1_old.body::<DocumentEdit>().expect("doc1 edit");
        doc1.source = Source::Observed;
        ops.push(Op::Put {
            key: doc1_k,
            row: Row::new(
                doc1_old.kind,
                doc1_old.place,
                Stamp {
                    basis: test_id("int-p1-ow-basis"),
                    ..doc1_old.stamp
                },
                bytes(&doc1),
            ),
        });
        // Path 3 peer v1 -> peer v2 same-Moment overwrite.
        let p3_old = snap.get(&p3_key).expect("p3 row");
        let mut p3_body_v2 = p3_old.body::<RecordBody>().expect("p3 body");
        p3_body_v2.source = Source::Observed;
        p3_body_v2
            .fields
            .insert("peer_rev".to_string(), "2".to_string());
        ops.push(Op::Put {
            key: p3_key.clone(),
            row: Row::new(
                p3_old.kind,
                p3_old.place,
                Stamp {
                    basis: test_id("int-p3-basis-v2"),
                    ..p3_old.stamp
                },
                bytes(&p3_body_v2),
            ),
        });
        // Non-record/claim/entity custom table with unverified TABLE_TEXT + WORK_VECTOR.
        let custom_stamp = Stamp {
            who: owner.0,
            when: Moment(126),
            basis: test_id("int-custom-basis"),
            machine,
        };
        let custom_enc = encode_row_key(&custom_key);
        let custom_text = "custom unverified text".to_string();
        let custom_entry = TextEntry {
            of: core_memory::index::IndexedRow {
                row: custom_key.clone(),
                place: private_world(),
                written: Moment(126),
                level: level::PRIVATE,
                sources: Vec::new(),
            },
            fingerprint: text_fingerprint(&custom_text),
            text: custom_text,
        };
        ops.push(Op::Put {
            key: custom_key.clone(),
            row: Row::new(
                KIND_DURABLE_CUSTOM,
                private_world(),
                custom_stamp,
                bytes(&"custom-body".to_string()),
            ),
        });
        ops.push(Op::Put {
            key: text_key(&custom_enc),
            row: Row::new(
                TABLE_TEXT,
                private_world(),
                custom_stamp,
                bytes(&custom_entry),
            ),
        });
        ops.push(Op::Owe {
            work: WORK_VECTOR,
            key: custom_enc,
        });
        Change {
            expects: Vec::new(),
            ops,
        }
    });

    // Reopen unbound, run tick to execute store_upkeep (prune_feed), drop Gate completely.
    let mut gate = reopen_folder_with_durable_probe(&folder, &keys, None, 130);
    let seq_before_prune = gate.seq();
    let prune = gate.tick(times(130), TickBudget::default());
    assert!(prune.refused.is_empty());
    assert!(
        gate.feed_pruned_through() >= seq_before_prune,
        "prune_feed must trim feed before reopen check"
    );
    drop(gate);

    // Reopen with bound home embedder: ALL 7 stale/unverified entries must fail closed.
    let embedder = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut reopened =
        reopen_folder_with_durable_probe(&folder, &keys, Some(embedder.clone()), 140);
    assert_eq!(reopened.store_snapshot().markers(&WORK_VECTOR).len(), 7);
    assert!(
        !reopened.owes_work(),
        "stale entries must not advertise runnable work after prune_feed + reopen"
    );
    let blocked = reopened.tick(times(141), TickBudget::default());
    assert!(blocked.refused.is_empty());
    assert!(!blocked.more);
    assert_eq!(blocked.drained, 0);
    assert!(embedder.seen().is_empty());
    assert_eq!(reopened.store_snapshot().markers(&WORK_VECTOR).len(), 7);

    // Re-owe WORK_VECTOR on the SAME open Gate (assigns new marker.token without rewriting text):
    // must remain Blocked!
    let old_token = reopened
        .store_snapshot()
        .markers(&WORK_VECTOR)
        .into_iter()
        .find(|m| m.key == encode_row_key(&reowe_key))
        .expect("reowe marker")
        .token;
    let (): () = call_verb(
        &mut reopened,
        "int-reowe-same-gate",
        VERB_DURABLE_REOWE_ONLY,
        &reowe_key,
        private_world(),
        None,
        142,
    );
    let new_token = reopened
        .store_snapshot()
        .markers(&WORK_VECTOR)
        .into_iter()
        .find(|m| m.key == encode_row_key(&reowe_key))
        .expect("reowe marker after re-owe")
        .token;
    assert_ne!(
        new_token, old_token,
        "re-owing WORK_VECTOR assigns a new token"
    );
    assert!(
        !reopened.owes_work(),
        "new marker.token on same open Gate must keep stale entry Blocked"
    );
    let blocked_reowe = reopened.tick(times(143), TickBudget::default());
    assert!(blocked_reowe.refused.is_empty());
    assert_eq!(blocked_reowe.drained, 0);
    assert!(embedder.seen().is_empty());
    assert_eq!(reopened.store_snapshot().markers(&WORK_VECTOR).len(), 7);
    drop(reopened);

    // Re-owe WORK_VECTOR via raw Store::open (new token) + reopen: must STILL remain Blocked.
    apply_raw_store(&folder, &keys, |_snap| {
        Change::from_batch(
            Batch::new().owe(WORK_VECTOR, encode_row_key(&p4_key)),
            &Stamp {
                who: owner.0,
                when: Moment(144),
                basis: test_id("int-raw-reowe-p4"),
                machine,
            },
        )
    });
    let mut reopened2 =
        reopen_folder_with_durable_probe(&folder, &keys, Some(embedder.clone()), 145);
    assert!(!reopened2.owes_work());
    let blocked2 = reopened2.tick(times(146), TickBudget::default());
    assert!(blocked2.refused.is_empty());
    assert_eq!(blocked2.drained, 0);
    assert!(embedder.seen().is_empty());
    assert_eq!(reopened2.store_snapshot().markers(&WORK_VECTOR).len(), 7);

    // Part B: Legitimate Path 1, 2, 3, and 4 writes ALL drain cleanly after prune_feed + reopen.
    let dir_ok = tempfile::tempdir().expect("tempdir ok");
    let folder_ok = dir_ok.path().join("vault-ok");
    let keys_ok = dir_ok.path().join("keys-ok");
    let mut gate_ok = open_folder_with_durable_probe(&folder_ok, &keys_ok, None);
    let owner_ok = gate_ok.first_person().expect("owner ok");
    let machine_ok = gate_ok.machine();
    let peer_ok = pair_peer(&mut gate_ok, MachineClass::Yours, 20);

    // Path 1: direct write.
    let _legit1 = put_private_record(
        &mut gate_ok,
        "legit-p1",
        "int legit one",
        level::PRIVATE,
        100,
    );

    // Path 2: entity + edit_document.
    let legit_e: EntityId = call_verb(
        &mut gate_ok,
        "legit-p2-put",
        VERB_DURABLE_PUT_ENTITY,
        &DurableEntityArgs {
            tag: "legit-e2".to_string(),
            label: "int legit two".to_string(),
            field_key: "k".to_string(),
            field_val: "val".to_string(),
        },
        private_world(),
        None,
        101,
    );
    let (): () = call_verb(
        &mut gate_ok,
        "legit-p2-edit",
        VERB_DURABLE_EDIT_DOC,
        &DurableEditDocArgs {
            entity: legit_e,
            insert: "doc".to_string(),
        },
        private_world(),
        None,
        102,
    );

    // Path 3: Gate::receive peer record.
    let legit3_key = record_key(core_rows::memory::RecordId(test_id("int-legit-p3")));
    let legit3_row = Row::new(
        KIND_RECORD,
        private_world(),
        Stamp {
            who: owner_ok.0,
            when: Moment(103),
            basis: test_id("int-legit-p3-basis"),
            machine: peer_ok.0,
        },
        bytes(&RecordBody {
            writer: Writer {
                id: owner_ok.0,
                class: WriterClass::Human,
            },
            text: "int legit three".to_string(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
        }),
    );
    let recv_ok = gate_ok.receive(
        peer_ok,
        vec![encode(&Unit::Row(CarriedRow::new(
            legit3_key,
            legit3_row,
            MergeRule::LaterStamp,
            Vec::new(),
        )))],
        times(103),
    );
    assert!(recv_ok.refused.is_empty());
    assert_eq!(recv_ok.taken, 1);

    // Path 4: deferred index_one rebuild via WORK_INDEX_OWED.
    let legit4_key = put_private_record(
        &mut gate_ok,
        "legit-p4",
        "int legit four",
        level::PRIVATE,
        104,
    );
    drop(gate_ok);
    apply_raw_store(&folder_ok, &keys_ok, |snap| {
        let mut rm = Upkeep::new(snap);
        rm.remove(&legit4_key);
        let batch = rm
            .finish()
            .owe(WORK_INDEX_OWED, encode_row_key(&legit4_key));
        Change::from_batch(
            batch,
            &Stamp {
                who: owner_ok.0,
                when: Moment(105),
                basis: test_id("int-legit-p4-rm"),
                machine: machine_ok,
            },
        )
    });
    let mut gate_ok = reopen_folder_with_durable_probe(&folder_ok, &keys_ok, None, 106);
    let r_idx = gate_ok.tick(times(106), TickBudget::default());
    assert!(r_idx.refused.is_empty());
    assert_eq!(gate_ok.store_snapshot().markers(&WORK_VECTOR).len(), 4);

    // Prune feed past retention and reopen with bound home embedder.
    let past_retention = 8 * 24 * 60 * 60 * 1000;
    let seq_ok = gate_ok.seq();
    let prune_ok = gate_ok.tick(times(110 + past_retention), TickBudget::default());
    assert!(prune_ok.refused.is_empty());
    assert!(gate_ok.feed_pruned_through() >= seq_ok);
    drop(gate_ok);

    let embedder_ok = RecordingEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let mut reopened_ok = reopen_folder_with_durable_probe(
        &folder_ok,
        &keys_ok,
        Some(embedder_ok.clone()),
        120 + past_retention,
    );
    assert!(
        reopened_ok.owes_work(),
        "legitimate Path 1/2/3/4 entries must owe work after prune_feed + reopen"
    );
    let drained_ok = reopened_ok.tick(times(121 + past_retention), TickBudget::default());
    assert!(drained_ok.refused.is_empty());
    assert_eq!(drained_ok.drained, 4);
    assert!(
        reopened_ok
            .store_snapshot()
            .markers(&WORK_VECTOR)
            .is_empty()
    );
    assert!(!reopened_ok.owes_work());
    let mut seen_ok = embedder_ok.seen();
    seen_ok.sort();
    assert_eq!(
        seen_ok,
        vec![
            "int legit four".to_string(),
            "int legit one".to_string(),
            "int legit three".to_string(),
            "int legit two val doc".to_string(),
        ]
    );
    let hits = search_vector(
        &mut reopened_ok,
        "int-legit-vec",
        vec![1.0, 0.0],
        122 + past_retention,
    );
    assert_eq!(
        hits.len(),
        4,
        "all 4 legitimate vectors must be searchable after prune_feed + reopen"
    );
}

#[test]
fn index_uses_only_a_bound_embedder() {
    check_valid_home_and_erasure_and_space_identity();
    check_paired_home_and_revocation();
    check_stale_and_superseded_revisions();
    check_absent_unbound_and_remote_adapters();
    check_no_answer_and_gate_drop_release();
    check_durable_witness_across_prune_reopen_and_reowe();
}
