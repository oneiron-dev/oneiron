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
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tables::ports;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId};
use core_memory::index::{Embedder, IndexDoc, Upkeep, WORK_VECTOR, encode_row_key, unnamed_space};
use core_memory::shapes::{KIND_RECORD, RecordBody, TABLE_RECORD};
use core_memory::stored::{Body, draft};
use core_memory::{
    Held, NewRecord, Source, WriteContext, Writer, WriterClass, lineage_held, record_key,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Indexed, KindDecl, RowKey, Shape, View, Want};
use core_secret::Keystore;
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

#[test]
fn index_uses_only_a_bound_embedder() {
    check_valid_home_and_erasure_and_space_identity();
    check_paired_home_and_revocation();
    check_stale_and_superseded_revisions();
    check_absent_unbound_and_remote_adapters();
    check_no_answer_and_gate_drop_release();
}
