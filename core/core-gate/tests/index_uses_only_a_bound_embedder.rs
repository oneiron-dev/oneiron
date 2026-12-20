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
use core_memory::Source;
use core_memory::index::{Embedder, WORK_VECTOR, unnamed_space};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, ContentHash, CoreCalls, HookOutcome, HookPoint,
    Pin, PortCall, Version,
};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::RowKey;
use core_secret::Keystore;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const PURPOSE_TEST: Purpose = Purpose::new("test.index_bound_embedder");
const PACK_HOME: Name = Name::new("standin.home_embedder");
const PACK_REMOTE: Name = Name::new("standin.remote_embedder");
const ENTRY_EMBED: Name = Name::new("standin.embed");
const OUTSIDE_PORT: Name = Name::new("standin.outside");
const OUTSIDE_OP: Name = Name::new("standin.outside.send");
const UNUSED_WORD: Name = Name::new("standin.unused");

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

#[test]
fn index_uses_only_a_bound_embedder() {
    check_valid_home_and_erasure_and_space_identity();
    check_paired_home_and_revocation();
    check_stale_and_superseded_revisions();
    check_absent_unbound_and_remote_adapters();
}
