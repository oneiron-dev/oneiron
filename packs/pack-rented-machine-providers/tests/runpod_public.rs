//! The RunPod pack's finite public check: direct-body judge-contract tests covering every rule of
//! the contract (fresh body per call, `VerbDecl::logged_in`, `core_secret::broker::classify`,
//! `first_secret_pattern`, `ArmMove`, `OutcomeTold`, `Row::to_stored`/`Row::from_stored`),
//! Gate recording-host tests over a loopback stand-in, and proptest property tests.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::{CompareRule, SetBy, Value as V, ValueType};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expected, Row, RowKey, Stamp, View, Want,
};
use core_pack_api::{
    ActContext, ActInput, ArmMove, BoundEnvelope, CompiledBody, CoreCalls, Declaration, FarAnswer,
    FormNames, FormWalker, InnerCall, NameTable, NameTables, OutcomeTold, OutsideOutcome,
    PortAnswer, PortCall, Reach, ReadLogged, RequestFrame, RequestKey, VerbDecl,
};
use core_secret::broker::{Classified, OutsideRequest, classify};
use pack_rented_machine_providers::rent_port::*;
use pack_rented_machine_providers::runpod::forms::Statement;
use pack_rented_machine_providers::runpod::{self, keys, kinds, purposes, verbs, wire, words};
use proofs_host::{Build, Route, Seen, Service, done, refused};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const TEST: Purpose = Purpose::new("rented.runpod.public_check");
const PACKAGE: &str = "ghcr.io/example/public-check:1.0";
const MODEL: &str = "example/public-model-7b";
const BILLED: u64 = 61;
const HALF_HOUR_MS: u64 = 1_800_000;
const FAR_FUTURE_MS: u64 = 4_000_000_000_000;
const LINK_CANARY: &[u8] = b"bearer link-canary-never-forward-xyz";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn a_key(what: &str) -> Id {
    Id::of(TEST, &[what.as_bytes()])
}

fn account() -> Id {
    Id::of(TEST, &[b"the issuer account"])
}

fn other_account() -> Id {
    Id::of(TEST, &[b"another issuer account"])
}

fn one_card_request(disk_mib: u64) -> Request {
    Request {
        disk_mib,
        devices: vec![DeviceClaim {
            kind: Name::new("gpu.device.any"),
            count: 1,
            memory_mib: 48 * 1024,
            features: vec!["fp16".into()],
            sharing: Sharing::Exclusive,
        }],
        ..Request::default()
    }
}

fn listing(class: &str, region: &str, cents: u64) -> Value {
    json!({ "class": class, "region": region, "cents": cents })
}

type PolicyFields = BTreeMap<String, V>;

fn public_policy(owner_cents: i64) -> PolicyFields {
    BTreeMap::from([
        ("owner_cents".into(), V::Int(owner_cents)),
        ("rate_cents".into(), V::Int(120)),
        ("run_min_ms".into(), V::Int(600_000)),
        ("run_max_ms".into(), V::Int(3_600_000)),
        ("committed".into(), V::Int(0)),
        ("outstanding".into(), V::Int(0)),
        ("grant_until".into(), V::Int(FAR_FUTURE_MS as i64)),
        ("classes".into(), V::List(Vec::new())),
        ("package".into(), V::Text(PACKAGE.into())),
        ("model".into(), V::Text(MODEL.into())),
        ("public_package".into(), V::Bool(true)),
        ("public_model".into(), V::Bool(true)),
        ("reproducible".into(), V::Bool(true)),
        ("stream".into(), V::Bool(true)),
    ])
}

fn with_field(mut fields: PolicyFields, key: &str, value: Option<V>) -> PolicyFields {
    match value {
        Some(v) => {
            fields.insert(key.into(), v);
        }
        None => {
            fields.remove(key);
        }
    }
    fields
}

fn class_list(names: &[&str]) -> V {
    V::List(names.iter().map(|c| V::Text((*c).into())).collect())
}

// ---------------------------------------------------------------------------
// Direct-body judge-style harness mirroring ROW.md "What the check calls"
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MemStore {
    rows: BTreeMap<(Name, Vec<u8>), Vec<u8>>,
    seq: u64,
}

impl MemStore {
    fn commit(&mut self, batch: &Batch, who: Id, at: Moment, basis: Id) {
        let machine = Id::of(TEST, &[b"machine"]);
        for exp in &batch.expects {
            let cur = self.get(&exp.key);
            match exp.is {
                Expected::Absent => assert!(cur.is_none(), "expected absent: {:?}", exp.key),
                Expected::Present => assert!(cur.is_some(), "expected present: {:?}", exp.key),
                Expected::Version(v) => {
                    let row = cur.expect("expected versioned row");
                    assert_eq!(row.version(), v, "version mismatch: {:?}", exp.key);
                }
            }
        }
        for want in &batch.wants {
            match want {
                Want::Put(draft) => {
                    let stamp = Stamp {
                        who,
                        when: at,
                        basis,
                        machine,
                    };
                    let row = Row::new(draft.kind.clone(), draft.place, stamp, draft.body.clone());
                    let stored = row.to_stored();
                    let _ = Row::from_stored(&stored).expect("row roundtrip");
                    self.rows
                        .insert((draft.key.table.clone(), draft.key.key.clone()), stored);
                }
                Want::Delete(key) => {
                    self.rows.remove(&(key.table.clone(), key.key.clone()));
                }
                Want::Owe { .. } => panic!("only Want::Put and Want::Delete are allowed"),
            }
        }
        self.seq += 1;
    }
}

impl View for MemStore {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let bytes = self.rows.get(&(key.table.clone(), key.key.clone()))?;
        Row::from_stored(bytes).ok()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows
            .iter()
            .filter(|((t, k), _)| t == table && k.starts_with(prefix))
            .map(|((_, k), v)| (k.clone(), Row::from_stored(v).expect("stored row")))
            .collect()
    }

    fn seq(&self) -> u64 {
        self.seq
    }
}

#[derive(Clone, Debug)]
struct MockPod {
    account: String,
    key: String,
    id: String,
    rate: u64,
}

struct MockFar {
    catalogue: Vec<Value>,
    expires: u64,
    end: bool,
    balance: Option<u64>,
    pods: Vec<MockPod>,
    bills: Vec<(String, u64)>,
    gets: usize,
    posts: Vec<Value>,
    deletes: Vec<String>,
    lose_next_post_reply: bool,
    auto_remove_on_delete: bool,
    bill_on_remove: Option<u64>,
    next_id: u64,
    secret_trigger: Option<String>,
    secret_calls: Vec<Vec<u8>>,
    seen_link_bytes: Vec<Vec<u8>>,
}

impl MockFar {
    fn new() -> Self {
        Self {
            catalogue: vec![
                listing("A40", "EU-1", 100),
                listing("A40", "US-1", 120),
                listing("H100", "US-1", 250),
                listing("A100", "EU-1", 0),
            ],
            expires: FAR_FUTURE_MS,
            end: true,
            balance: Some(10_000),
            pods: Vec::new(),
            bills: Vec::new(),
            gets: 0,
            posts: Vec::new(),
            deletes: Vec::new(),
            lose_next_post_reply: false,
            auto_remove_on_delete: false,
            bill_on_remove: Some(BILLED),
            next_id: 0,
            secret_trigger: None,
            secret_calls: Vec::new(),
            seen_link_bytes: Vec::new(),
        }
    }

    fn snapshot_json(&self) -> Vec<u8> {
        let pods: Vec<Value> = self
            .pods
            .iter()
            .map(|p| {
                json!({
                    "account": p.account,
                    "key": p.key,
                    "id": p.id,
                    "rate": p.rate,
                })
            })
            .collect();
        let bills: Vec<Value> = self
            .bills
            .iter()
            .map(|(id, cents)| json!({ "id": id, "cents": cents }))
            .collect();
        serde_json::to_vec(&json!({
            "catalogue": self.catalogue,
            "expires": self.expires,
            "end": self.end,
            "balance": self.balance,
            "pods": pods,
            "bills": bills,
        }))
        .unwrap()
    }
}

struct JournalledCall {
    key: RequestKey,
    port: PortCall,
    frame: RequestFrame,
    snapshot_pods: Vec<MockPod>,
}

struct DirectCore<'a> {
    decl: &'a Declaration,
    verb: &'a VerbDecl,
    act: Id,
    far: &'a RefCell<MockFar>,
    journalled: RefCell<Vec<JournalledCall>>,
    act_snapshot_pods: RefCell<Option<Vec<MockPod>>>,
}

const FORBIDDEN_FRAME_WORDS: [&str; 8] = [
    "authorization",
    "password",
    "bearer ",
    "api_key",
    "private_key",
    "secret=",
    "ssh-rsa",
    "ingress=1",
];

fn assert_clean_frame_bytes(bytes: &[u8], links: &[Vec<u8>]) {
    let lower: Vec<u8> = bytes.iter().map(u8::to_ascii_lowercase).collect();
    for word in FORBIDDEN_FRAME_WORDS {
        let needle = word.as_bytes();
        assert!(
            !lower.windows(needle.len()).any(|w| w == needle),
            "forbidden word `{word}` leaked into RequestFrame"
        );
    }
    for link in links {
        if !link.is_empty() {
            let l: Vec<u8> = link.iter().map(u8::to_ascii_lowercase).collect();
            assert!(
                !lower.windows(l.len()).any(|w| w == l.as_slice()),
                "RentUp.link leaked into RequestFrame"
            );
        }
    }
}

impl CoreCalls for DirectCore<'_> {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> InnerCall {
        panic!("check does not serve call_verb ({verb})")
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        _bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        // Must name a port of Declaration.ports_offered and one of its operations,
        // and be listed in VerbDecl.ports.
        let offered = self
            .decl
            .ports_offered
            .iter()
            .find(|p| p.name == call.port)
            .unwrap_or_else(|| panic!("port {} not in ports_offered", call.port));
        let op = offered
            .operations
            .iter()
            .find(|o| o.name == call.operation)
            .unwrap_or_else(|| panic!("operation {} not in port {}", call.operation, call.port));
        assert!(
            self.verb
                .ports
                .iter()
                .any(|p| p.port == call.port && p.operation == call.operation),
            "verb {} did not declare port call {} / {}",
            self.verb.name,
            call.port,
            call.operation
        );
        let frame =
            RequestFrame::read(request).expect("every port call bytes must be RequestFrame");
        {
            let far = self.far.borrow();
            assert_clean_frame_bytes(request, &far.seen_link_bytes);
        }
        let outside = OutsideRequest {
            host: frame.host.clone(),
            method: frame.method.clone(),
            path: frame.path.clone(),
        };
        let classified = classify(&self.decl.requests, &outside);
        match op.reach {
            Reach::ReadOutside => {
                assert_eq!(frame.method, "GET");
                assert_eq!(classified, Classified::Listed(RequestClass::Read));
                let mut far = self.far.borrow_mut();
                far.gets += 1;
                *self.act_snapshot_pods.borrow_mut() = Some(far.pods.clone());
                let ans = FarAnswer {
                    status: 200,
                    headers: Vec::new(),
                    body: far.snapshot_json(),
                };
                PortAnswer::Answered(ans.encode())
            }
            Reach::EffectOutside => {
                assert!(matches!(frame.method.as_str(), "POST" | "DELETE"));
                if frame.method == "POST" {
                    assert_eq!(classified, Classified::Listed(RequestClass::Pay));
                    assert!(frame.headers.is_empty(), "POST headers must be empty");
                    assert!(frame.query.is_empty(), "POST query must be empty");
                } else {
                    assert!(matches!(classified, Classified::Listed(_)));
                    assert!(frame.body.is_empty(), "DELETE body must be empty");
                }
                let mut list = self.journalled.borrow_mut();
                let number = list.len() as u32;
                let key = RequestKey {
                    act: self.act,
                    number,
                };
                let snapshot_pods = self.act_snapshot_pods.borrow().clone().unwrap_or_default();
                list.push(JournalledCall {
                    key,
                    port: call.clone(),
                    frame,
                    snapshot_pods,
                });
                PortAnswer::Journalled(key)
            }
            other => panic!("unexpected reach {other:?}"),
        }
    }

    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("check does not serve stage_blob")
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        panic!("check does not serve read_blob")
    }

    fn memory(&self) -> &dyn MemoryCalls {
        panic!("check does not serve memory")
    }

    fn calling_pack(&self) -> Option<Name> {
        Some(OFFERER)
    }

    fn called_by_a_body(&self) -> bool {
        true
    }

    fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn first_secret_pattern(&self, bytes: &[u8]) -> Result<Option<Name>, Refusal> {
        let mut far = self.far.borrow_mut();
        far.secret_calls.push(bytes.to_vec());
        if let Some(trigger) = &far.secret_trigger {
            let needle = trigger.as_bytes();
            if bytes.windows(needle.len()).any(|w| w == needle) {
                return Ok(Some(Name::new("secret.test_pattern")));
            }
        }
        Ok(None)
    }
}

struct DirectHarness {
    decl: Declaration,
    store: MemStore,
    settings: BTreeMap<Name, V>,
    far: RefCell<MockFar>,
    now: u64,
    act_seq: u64,
    armed: BTreeMap<(Name, RowKey), Moment>,
}

impl DirectHarness {
    fn new() -> Self {
        let decl = runpod::declaration();
        let mut settings = BTreeMap::new();
        for key in &decl.keys {
            settings.insert(key.name.clone(), key.default.clone());
        }
        settings.insert(keys::POLICY, V::Map(public_policy(10_000)));
        Self {
            decl,
            store: MemStore::default(),
            settings,
            far: RefCell::new(MockFar::new()),
            now: 1_000_000,
            act_seq: 0,
            armed: BTreeMap::new(),
        }
    }

    fn set_policy(&mut self, fields: PolicyFields) {
        self.settings.insert(keys::POLICY, V::Map(fields));
    }

    fn set_key(&mut self, key: Name, value: V) {
        self.settings.insert(key, value);
    }

    fn next_act(&mut self) -> Id {
        self.act_seq += 1;
        Id::of(TEST, &[b"act", &self.act_seq.to_be_bytes()])
    }

    fn verb_decl(&self, name: &Name) -> &VerbDecl {
        self.decl
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("declared verb")
    }

    fn call_raw(
        &mut self,
        verb_name: Name,
        args: Vec<u8>,
        own_actor: bool,
    ) -> Result<Vec<u8>, Refusal> {
        let act = self.next_act();
        let holder = if own_actor {
            pack_holder(&runpod::PACK)
        } else {
            pack_holder(&OFFERER)
        };
        let cx = ActContext {
            actor: holder,
            for_whom: holder,
            place: home(),
            settings: self.settings.clone(),
            at: Moment(self.now),
            act,
            scope: ScopeValue::nothing(Id::of(TEST, &[b"machine"]), Moment(self.now)),
        };
        let input = ActInput {
            args: args.clone(),
            ..Default::default()
        }
        .encode();
        let verb = self.verb_decl(&verb_name).clone();
        let body = runpod::body(); // Fresh body every call!
        let (ans, journalled) = {
            let core = DirectCore {
                decl: &self.decl,
                verb: &verb,
                act,
                far: &self.far,
                journalled: RefCell::new(Vec::new()),
                act_snapshot_pods: RefCell::new(None),
            };
            let res = body.call(&verb_name, &cx, &self.store, &input, &core)?;
            assert!(res.waits_on.is_none(), "waits_on must be None");
            (res, core.journalled.into_inner())
        };
        // Commit Answer.batch + logged_in if applicable.
        let mut commit_batch = ans.batch.clone();
        if let Some(kind_name) = &verb.logged_in
            && !verb.is_write()
        {
            let table = self
                .decl
                .kinds
                .iter()
                .find(|k| &k.name == kind_name)
                .expect("logged_in kind declared")
                .table
                .clone();
            let logged = ReadLogged {
                verb: verb_name.clone(),
                actor: holder,
                for_whom: holder,
                at: Moment(self.now),
                asked: args,
            };
            let draft = Draft::in_form(
                RowKey::by_id(table, act),
                kind_name.clone(),
                home(),
                &logged,
            )
            .expect("logged draft");
            commit_batch = commit_batch.put(draft);
        }
        self.store
            .commit(&commit_batch, holder.id, Moment(self.now), act);

        // Apply ArmMoves and verify invariants from ROW.md.
        for mv in &ans.arms {
            match mv {
                ArmMove::Arm { job, about, due_at } => {
                    assert!(
                        self.decl.jobs.iter().any(|j| &j.name == job),
                        "armed unknown job {job}"
                    );
                    assert!(
                        self.store.get(about).is_some(),
                        "armed about row must exist after batch"
                    );
                    assert!(
                        due_at.0 <= self.now + 30_000,
                        "due_at {} exceeded now {} + 30_000",
                        due_at.0,
                        self.now
                    );
                    self.armed.insert((job.clone(), about.clone()), *due_at);
                }
                ArmMove::Disarm { job, about } => {
                    self.armed.remove(&(job.clone(), about.clone()));
                }
            }
        }

        // Send journalled requests in order and deliver OutcomeTold.
        for item in journalled {
            let outcome = self.deliver_outside(&item);
            if let Some(on_outcome) = &verb.on_outcome {
                let told = OutcomeTold {
                    act: item.key.act,
                    request: item.key.number,
                    port: item.port.port,
                    outcome,
                };
                self.call_raw(
                    on_outcome.clone(),
                    postcard::to_allocvec(&told).unwrap(),
                    true,
                )
                .expect("on_outcome must answer Ok");
            }
        }

        Ok(ans.output)
    }

    fn deliver_outside(&mut self, item: &JournalledCall) -> OutsideOutcome {
        let mut far = self.far.borrow_mut();
        if item.frame.method == "POST" {
            let body: Value = serde_json::from_slice(&item.frame.body).expect("POST JSON");
            let obj = body.as_object().expect("POST JSON object");
            for k in obj.keys() {
                assert!(
                    matches!(
                        k.as_str(),
                        "account"
                            | "key"
                            | "class"
                            | "region"
                            | "stopAt"
                            | "package"
                            | "gpuCount"
                            | "scratchGiB"
                            | "stream"
                    ),
                    "unexpected POST key: {k}"
                );
            }
            assert_eq!(obj.len(), 9, "POST must have exact 9 keys");
            assert_eq!(obj.get("stream"), Some(&Value::Bool(true)));
            far.posts.push(body.clone());
            let acct = obj["account"].as_str().unwrap().to_string();
            let key = obj["key"].as_str().unwrap().to_string();
            let class = obj["class"].as_str().unwrap().to_string();
            let region = obj["region"].as_str().unwrap().to_string();
            let rate = far
                .catalogue
                .iter()
                .find(|r| r["class"] == class && r["region"] == region)
                .and_then(|r| r["cents"].as_u64())
                .unwrap_or(100);
            far.next_id += 1;
            let id = format!("pod-{}", far.next_id);
            let pod = MockPod {
                account: acct.clone(),
                key: key.clone(),
                id: id.clone(),
                rate,
            };
            far.pods.push(pod);
            if far.lose_next_post_reply {
                far.lose_next_post_reply = false;
                return OutsideOutcome::NotConfirmed;
            }
            let ans = FarAnswer {
                status: 200,
                headers: Vec::new(),
                body: serde_json::to_vec(&json!({
                    "id": id,
                    "key": key,
                    "account": acct,
                    "rate": rate,
                }))
                .unwrap(),
            };
            OutsideOutcome::Sent {
                answer: ans.encode(),
            }
        } else {
            let pod_id = item
                .frame
                .path
                .rsplit('/')
                .next()
                .expect("DELETE path component")
                .to_string();
            assert!(
                item.snapshot_pods.iter().any(|p| p.id == pod_id),
                "DELETE named pod {pod_id} not in same act's snapshot"
            );
            assert!(
                !far.deletes.contains(&pod_id),
                "second DELETE sent for pod {pod_id}"
            );
            far.deletes.push(pod_id.clone());
            if far.auto_remove_on_delete {
                far.pods.retain(|p| p.id != pod_id);
                if let Some(cents) = far.bill_on_remove {
                    far.bills.push((pod_id, cents));
                }
            }
            let ans = FarAnswer {
                status: 200,
                headers: Vec::new(),
                body: serde_json::to_vec(&json!({ "accepted": true })).unwrap(),
            };
            OutsideOutcome::Sent {
                answer: ans.encode(),
            }
        }
    }

    fn call_typed<A: Serialize, R: DeserializeOwned>(
        &mut self,
        verb: Name,
        ask: &A,
    ) -> Result<R, Refusal> {
        let bytes = self.call_raw(verb, postcard::to_allocvec(ask).unwrap(), false)?;
        Ok(postcard::from_bytes(&bytes).expect("decode output"))
    }

    fn quote(&mut self, ask: &RentQuoteAsk) -> Result<RentTerms, Refusal> {
        let bytes = self.call_raw(verbs::QUOTE, postcard::to_allocvec(ask).unwrap(), false)?;
        Ok(RentTerms::read(&bytes).expect("RentTerms::read"))
    }

    fn up(&mut self, ask: &RentUp) -> Result<RentState, Refusal> {
        self.far.borrow_mut().seen_link_bytes.push(ask.link.clone());
        self.call_typed(verbs::UP, ask)
    }

    fn down(&mut self, ask: &RentDown) -> Result<RentState, Refusal> {
        self.call_typed(verbs::DOWN, ask)
    }

    fn look_up(&mut self, ask: &RentLookUp) -> Result<RentState, Refusal> {
        self.call_typed(verbs::LOOK_UP, ask)
    }

    fn statement_json(&mut self, key: Id, acct: Id) -> Result<Value, Refusal> {
        let ask = RentLookUp {
            key,
            account: acct,
            up_told: None,
        };
        let bytes = self.call_raw(
            verbs::STATEMENT,
            postcard::to_allocvec(&ask).unwrap(),
            false,
        )?;
        let st: Statement = postcard::from_bytes(&bytes).expect("Statement postcard");
        Ok(serde_json::to_value(st).unwrap())
    }

    fn fire_guard_once(&mut self, at: u64) -> usize {
        self.now = at;
        let due: Vec<(Name, RowKey)> = self
            .armed
            .iter()
            .filter(|(_, due_at)| due_at.0 <= at)
            .map(|(k, _)| k.clone())
            .collect();
        for (job, about) in &due {
            self.armed.remove(&(job.clone(), about.clone()));
            self.call_raw(job.clone(), postcard::to_allocvec(about).unwrap(), true)
                .expect("guard firing must answer Ok");
        }
        due.len()
    }
}

fn quote_ask_with(class: &str, disk_mib: u64) -> RentQuoteAsk {
    RentQuoteAsk {
        account: account(),
        request: one_card_request(disk_mib),
        class: class.into(),
        region: String::new(),
    }
}

fn up_from_terms(terms: &RentTerms, key: Id, run_ms: u64) -> RentUp {
    RentUp {
        key,
        account: account(),
        class: terms.class.clone(),
        region: terms.region.clone(),
        ends_at: Moment(terms.quoted_at.0 + wire::OVERHEAD_MS + run_ms),
        link: LINK_CANARY.to_vec(),
        terms: Some(terms.clone()),
    }
}

// ---------------------------------------------------------------------------
// Direct-body test scenarios
// ---------------------------------------------------------------------------

fn direct_quote_pricing_and_end() {
    let mut h = DirectHarness::new();

    // 1. Wildcard "" and "any" treat policy.classes as allow-list ONLY (not ordering preference),
    // picking lowest eligible listed rate with deterministic tie-break by class, then region.
    h.far.borrow_mut().catalogue = vec![
        listing("Z90", "US-1", 100),
        listing("A40", "US-2", 100),
        listing("A40", "EU-1", 100),
        listing("H100", "US-1", 200),
        listing("L4", "EU-1", 50),
        listing("A100", "EU-1", 0),
    ];
    let mut p = with_field(public_policy(10_000), "rate_cents", None);
    // Listed in reverse rate order + an unknown class that allows nothing and refuses nothing.
    p.insert(
        "classes".into(),
        class_list(&["MISSING", "H100", "Z90", "A40"]),
    );
    h.set_policy(p);

    for wildcard in ["", "any"] {
        let terms = h
            .quote(&quote_ask_with(wildcard, 40 * 1024))
            .expect("wildcard quote");
        assert_eq!(
            (terms.class.as_str(), terms.region.as_str()),
            ("A40", "EU-1")
        );
        assert!(terms.rate > 0, "RentTerms.rate must be > 0");
        assert!(terms.provider_ends_box);
        assert_eq!(terms.quoted_at, Moment(h.now));
        assert_eq!(terms.kept_disk_rate, None);
    }

    // Unknown-only classes list allows nothing and refuses nothing about the unknown name itself.
    let mut p_none = public_policy(10_000);
    p_none.insert("classes".into(), class_list(&["ONLY-MISSING"]));
    h.set_policy(p_none);
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());

    // Explicit caller class list preserves caller order.
    let p_open = with_field(public_policy(10_000), "rate_cents", None);
    h.set_policy(p_open.clone());
    let ordered = h
        .quote(&quote_ask_with("H100,A40", 40 * 1024))
        .expect("explicit order");
    assert_eq!(ordered.class, "H100");

    // 0 cents is unpriced and refused even when rate_cents is absent.
    assert!(h.quote(&quote_ask_with("A100", 40 * 1024)).is_err());

    // rate_cents boundary: equal eligible, above ineligible.
    h.set_policy(with_field(
        public_policy(10_000),
        "rate_cents",
        Some(V::Int(100)),
    ));
    let eq_terms = h
        .quote(&quote_ask_with("A40", 40 * 1024))
        .expect("equal to rate_cents");
    assert_eq!(eq_terms.class, "A40");
    h.set_policy(with_field(
        public_policy(10_000),
        "rate_cents",
        Some(V::Int(99)),
    ));
    assert!(h.quote(&quote_ask_with("A40", 40 * 1024)).is_err());

    // 2. Pricing example: 100 cents/h, 40 GiB, 0.5 h -> opening 135, booked 144, priced 100.
    // Restrict to A40/EU-1 @ 100 only so dearest == 100.
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
    h.set_policy(public_policy(10_000));
    h.now = 2_000_000;
    let t1 = h
        .quote(&quote_ask_with("", 40 * 1024))
        .expect("quote 40 GiB");
    let k1 = a_key("example-135-144");
    let up1 = h
        .up(&up_from_terms(&t1, k1, HALF_HOUR_MS))
        .expect("up 40 GiB");
    assert_eq!(up1, RentState::Asked);
    assert_eq!(h.armed.len(), 1, "one armed guard per booking");
    let post0 = h.far.borrow().posts.last().unwrap().clone();
    assert_eq!(post0["gpuCount"], json!(1));
    assert_eq!(post0["scratchGiB"], json!(40));
    assert_eq!(post0["package"], json!(PACKAGE));
    assert_eq!(
        post0["stopAt"],
        json!(t1.quoted_at.0 + wire::OVERHEAD_MS + HALF_HOUR_MS)
    );

    // Verify first_secret_pattern was called with bytes holding package before POST.
    assert!(
        h.far
            .borrow()
            .secret_calls
            .iter()
            .any(|b| b.windows(PACKAGE.len()).any(|w| w == PACKAGE.as_bytes())),
        "first_secret_pattern must see policy package before POST"
    );

    // Statement shows opening=135, booked=144, measured=null, priced=100.
    let st1 = h.statement_json(k1, account()).expect("statement");
    assert_eq!(
        st1,
        json!({"opening": 135, "booked": 144, "measured": null, "priced": 100})
    );

    // LookUp shows RentState::Up with pod id and listed rate in cents/h.
    let pod1_id = h.far.borrow().pods[0].id.clone();
    let seen = h
        .look_up(&RentLookUp {
            key: k1,
            account: account(),
            up_told: None,
        })
        .expect("look_up");
    assert_eq!(
        seen,
        RentState::Up {
            resource: pod1_id.clone(),
            rate: 100,
            machine: None,
        }
    );

    // Bill present while pod still in pods must NOT be measured yet!
    h.far.borrow_mut().bills.push((pod1_id.clone(), 200));
    assert_eq!(
        h.statement_json(k1, account()).unwrap()["measured"],
        Value::Null
    );

    // Down sends 1 DELETE; accepted DELETE is NOT proof gone; 2nd down sends NO 2nd DELETE.
    let down_ask = RentDown {
        key: k1,
        account: account(),
        resource: Some(pod1_id.clone()),
        up_told: None,
    };
    let d1 = h.down(&down_ask).expect("down 1");
    assert!(!matches!(d1, RentState::Gone { .. }));
    assert_eq!(h.far.borrow().deletes.len(), 1);
    let d2 = h.down(&down_ask).expect("down 2");
    assert!(!matches!(d2, RentState::Gone { .. }));
    assert_eq!(h.far.borrow().deletes.len(), 1, "no second DELETE");

    // Guard firing while pod lingers in pods sends NO second DELETE and re-arms <= 30s.
    h.fire_guard_once(h.now + 30_000);
    assert_eq!(h.far.borrow().deletes.len(), 1);
    assert_eq!(h.armed.len(), 1);

    // Remove pod from pods (without bill first): down returns Gone, but lease stays open & armed!
    h.far.borrow_mut().bills.clear();
    h.far.borrow_mut().pods.retain(|p| p.id != pod1_id);
    let d3 = h.down(&down_ask).expect("down after gone");
    assert!(matches!(d3, RentState::Gone { .. }));
    assert_eq!(
        h.statement_json(k1, account()).unwrap()["measured"],
        Value::Null
    );
    h.fire_guard_once(h.now + 30_000);
    assert_eq!(h.armed.len(), 1, "still armed until bill is measured");

    // Now add unclamped bill > booked (200 > 144): guard measures and disarms!
    h.far.borrow_mut().bills.push((pod1_id.clone(), 200));
    h.fire_guard_once(h.now + 30_000);
    assert!(
        h.armed.is_empty(),
        "guard must disarm once bill is measured"
    );
    assert_eq!(
        h.statement_json(k1, account()).unwrap(),
        json!({"opening": 135, "booked": 144, "measured": 200, "priced": 100})
    );

    // Once measured, look_up and down answer from stored row and send NOTHING.
    let gets_before = h.far.borrow().gets;
    let posts_before = h.far.borrow().posts.len();
    let dels_before = h.far.borrow().deletes.len();
    assert!(matches!(
        h.look_up(&RentLookUp {
            key: k1,
            account: account(),
            up_told: None,
        })
        .unwrap(),
        RentState::Gone { .. }
    ));
    assert!(matches!(h.down(&down_ask).unwrap(), RentState::Gone { .. }));
    assert_eq!(h.far.borrow().gets, gets_before);
    assert_eq!(h.far.borrow().posts.len(), posts_before);
    assert_eq!(h.far.borrow().deletes.len(), dels_before);
}

fn direct_disk_mib_and_dearest_and_devices() {
    // Test scratchGiB = ceil(disk_mib / 1024) for 0, 1, 1024, 1025, 50*1024 (NEVER hardcoded 40!).
    for (disk_mib, expected_gib) in [(0u64, 0u64), (1, 1), (1024, 1), (1025, 2), (50 * 1024, 50)] {
        let mut h = DirectHarness::new();
        h.far.borrow_mut().catalogue =
            vec![listing("A40", "EU-1", 100), listing("H100", "US-1", 200)];
        h.set_policy(with_field(public_policy(10_000), "rate_cents", None));
        let terms = h.quote(&quote_ask_with("", disk_mib)).expect("quote");
        assert_eq!(terms.class, "A40");
        let k = a_key(&format!("disk-{disk_mib}"));
        h.up(&up_from_terms(&terms, k, HALF_HOUR_MS)).expect("up");
        let post = h.far.borrow().posts.last().unwrap().clone();
        assert_eq!(post["scratchGiB"], json!(expected_gib));
        // Dearest eligible candidate is H100 @ 200 -> priced=200, opening & booked from 200!
        let span = wire::OVERHEAD_MS + HALF_HOUR_MS;
        let exp_opening = wire::opening(200, expected_gib, span);
        let exp_booked = wire::booked(exp_opening);
        assert_eq!(
            h.statement_json(k, account()).unwrap(),
            json!({
                "opening": exp_opening,
                "booked": exp_booked,
                "measured": null,
                "priced": 200
            })
        );
    }

    // Request.devices: anything other than one DeviceClaim with count == 1 makes NO paid POST.
    let mut h = DirectHarness::new();
    let bad_requests = [
        Request {
            disk_mib: 40 * 1024,
            devices: Vec::new(),
            ..Request::default()
        },
        Request {
            disk_mib: 40 * 1024,
            devices: vec![DeviceClaim {
                kind: Name::new("gpu.device.any"),
                count: 2,
                memory_mib: 0,
                features: Vec::new(),
                sharing: Sharing::Exclusive,
            }],
            ..Request::default()
        },
        Request {
            disk_mib: 40 * 1024,
            devices: vec![
                DeviceClaim {
                    kind: Name::new("gpu.device.a"),
                    count: 1,
                    memory_mib: 0,
                    features: Vec::new(),
                    sharing: Sharing::Exclusive,
                },
                DeviceClaim {
                    kind: Name::new("gpu.device.b"),
                    count: 1,
                    memory_mib: 0,
                    features: Vec::new(),
                    sharing: Sharing::Exclusive,
                },
            ],
            ..Request::default()
        },
    ];
    for req in bad_requests {
        let ask = RentQuoteAsk {
            account: account(),
            request: req,
            class: String::new(),
            region: String::new(),
        };
        assert!(h.quote(&ask).is_err());
    }
    assert!(h.far.borrow().posts.is_empty());

    // Quoted (class, region) disappearing before `up` refuses with NO fallback to another row.
    let mut h = DirectHarness::new();
    let terms = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    assert_eq!(
        (terms.class.as_str(), terms.region.as_str()),
        ("A40", "EU-1")
    );
    h.far.borrow_mut().catalogue = vec![listing("A40", "US-1", 120)];
    assert!(
        h.up(&up_from_terms(&terms, a_key("vanished"), HALF_HOUR_MS))
            .is_err()
    );
    assert!(h.far.borrow().posts.is_empty());
}

fn direct_policy_and_snapshot_refusals() {
    let mut h = DirectHarness::new();

    // Missing owner_cents, owner_cents == 0, wrong types, forbidden keys, non-true flags,
    // expired grant_until, and secrets ALL refuse before any send.
    let bad_policies: Vec<PolicyFields> = vec![
        with_field(public_policy(10_000), "owner_cents", None),
        public_policy(0),
        with_field(
            public_policy(10_000),
            "owner_cents",
            Some(V::Text("100".into())),
        ),
        with_field(public_policy(10_000), "rate_cents", Some(V::Int(-1))),
        with_field(
            public_policy(10_000),
            "package",
            Some(V::Map(BTreeMap::new())),
        ),
        with_field(
            public_policy(10_000),
            "classes",
            Some(V::Text("A40".into())),
        ),
        with_field(public_policy(10_000), "volume", Some(V::Bool(true))),
        with_field(public_policy(10_000), "restart", Some(V::Bool(true))),
        with_field(public_policy(10_000), "ingress", Some(V::Bool(true))),
        with_field(public_policy(10_000), "gpu_count", Some(V::Int(1))),
        with_field(public_policy(10_000), "scratch_gib", Some(V::Int(40))),
        with_field(
            public_policy(10_000),
            "public_package",
            Some(V::Bool(false)),
        ),
        with_field(public_policy(10_000), "public_model", Some(V::Bool(false))),
        with_field(public_policy(10_000), "reproducible", Some(V::Bool(false))),
        with_field(public_policy(10_000), "stream", Some(V::Bool(false))),
        with_field(public_policy(10_000), "public_package", Some(V::Int(1))),
        with_field(
            public_policy(10_000),
            "grant_until",
            Some(V::Int(h.now as i64 - 1)),
        ),
        with_field(
            public_policy(10_000),
            "package",
            Some(V::Text("pkg?secret=abc".into())),
        ),
    ];
    for p in bad_policies {
        h.set_policy(p);
        assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());
    }
    assert_eq!(h.far.borrow().gets, 0, "policy refusals must not even GET");
    assert!(h.far.borrow().posts.is_empty());

    // CoreCalls::first_secret_pattern returning Ok(Some(_)) on package refuses before any send.
    h.set_policy(public_policy(10_000));
    h.far.borrow_mut().secret_trigger = Some("public-check".into());
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());
    assert_eq!(h.far.borrow().gets, 0);
    h.far.borrow_mut().secret_trigger = None;

    // Snapshot refusals: expires < now, end == false, balance == null.
    h.far.borrow_mut().expires = h.now - 1;
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());
    h.far.borrow_mut().expires = h.now; // equal to now is NOT before now -> accepted!
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_ok());

    h.far.borrow_mut().end = false;
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());
    h.far.borrow_mut().end = true;

    h.far.borrow_mut().balance = None;
    assert!(h.quote(&quote_ask_with("", 40 * 1024)).is_err());
    h.far.borrow_mut().balance = Some(10_000);
    assert!(h.far.borrow().posts.is_empty());

    // Run length boundaries (both ends inclusive) + late up preserves stopAt and span.
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
    h.far.borrow_mut().expires = FAR_FUTURE_MS;
    let t = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    // Too short (599_999 < 600_000) and too long (3_600_001 > 3_600_000) refuse.
    assert!(h.up(&up_from_terms(&t, a_key("short"), 599_999)).is_err());
    assert!(h.up(&up_from_terms(&t, a_key("long"), 3_600_001)).is_err());
    // Both exact boundaries allowed; advance clock 600s (late up!) and verify stopAt unchanged!
    h.now += 600_000;
    let late_up = up_from_terms(&t, a_key("min-edge"), 600_000);
    let expected_stop = late_up.ends_at.0;
    h.up(&late_up).expect("exact run_min_ms + late up");
    assert_eq!(
        h.far.borrow().posts.last().unwrap()["stopAt"],
        json!(expected_stop)
    );
    let expected_open = wire::opening(100, 40, wire::OVERHEAD_MS + 600_000);
    assert_eq!(
        h.statement_json(a_key("min-edge"), account()).unwrap()["opening"],
        json!(expected_open)
    );
    h.up(&up_from_terms(&t, a_key("max-edge"), 3_600_000))
        .expect("exact run_max_ms");
}

fn direct_headroom_counts_and_permission() {
    let mut h = DirectHarness::new();
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
    // opening = 135, booked = 144 for 100 cents/h, 40 GiB, 0.5h.
    // Permission narrower than owner_cents: 143 refuses, 144 fits!
    h.set_policy(with_field(
        public_policy(10_000),
        "permission",
        Some(V::Int(143)),
    ));
    let t1 = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    assert!(
        h.up(&up_from_terms(&t1, a_key("p-deny"), HALF_HOUR_MS))
            .is_err()
    );
    assert!(h.far.borrow().posts.is_empty());

    h.set_policy(with_field(
        public_policy(10_000),
        "permission",
        Some(V::Int(144)),
    ));
    h.up(&up_from_terms(&t1, a_key("p-fit"), HALF_HOUR_MS))
        .expect("exact permission fits");

    // Changing owner_cents binds immediately; open lease booked (144) counts on top of policy
    // committed & outstanding.
    let mut p = public_policy(300);
    p.insert("committed".into(), V::Int(13)); // 300 - (13 + 144) = 143 < 144 -> refuses!
    h.set_policy(p);
    assert!(
        h.up(&up_from_terms(&t1, a_key("cap-tight"), HALF_HOUR_MS))
            .is_err()
    );

    let mut p2 = public_policy(300);
    p2.insert("committed".into(), V::Int(12)); // 300 - (12 + 144) = 144 == 144 -> fits!
    h.set_policy(p2);
    h.up(&up_from_terms(&t1, a_key("cap-exact"), HALF_HOUR_MS))
        .expect("exact headroom fits");

    // Verified balance & policy.outstanding: open lease booked (144) counts against balance too.
    {
        let mut hb = DirectHarness::new();
        hb.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
        hb.far.borrow_mut().balance = Some(387);
        let mut pb = public_policy(10_000);
        pb.insert("outstanding".into(), V::Int(100));
        hb.set_policy(pb);
        let tb = hb.quote(&quote_ask_with("", 40 * 1024)).expect("quote bal");
        hb.up(&up_from_terms(&tb, a_key("bal-1"), HALF_HOUR_MS))
            .expect("bal 1 fits: 387 - 100 = 287 >= 144");
        // Remaining balance headroom = 387 - (100 + 144) = 143 < 144 -> refuses!
        assert!(
            hb.up(&up_from_terms(&tb, a_key("bal-2-no"), HALF_HOUR_MS))
                .is_err()
        );
        // Raising balance to 388 gives 388 - (100 + 144) = 144 == 144 -> fits!
        hb.far.borrow_mut().balance = Some(388);
        hb.up(&up_from_terms(&tb, a_key("bal-2-yes"), HALF_HOUR_MS))
            .expect("exact balance headroom fits");
    }

    // Now 2 open leases == max_open(2) -> 3rd refuses even if max_new raised!
    h.set_policy(public_policy(10_000));
    h.set_key(keys::MAX_NEW, V::Int(3));
    assert!(
        h.up(&up_from_terms(&t1, a_key("open-3"), HALF_HOUR_MS))
            .is_err()
    );

    // Disappear pod 1 WITHOUT bill: lease 1 is STILL open until bill is measured!
    let p1 = h.far.borrow().pods[0].id.clone();
    h.far.borrow_mut().pods.retain(|p| p.id != p1);
    assert!(
        h.up(&up_from_terms(&t1, a_key("still-open"), HALF_HOUR_MS))
            .is_err(),
        "lease remains open until bill is measured"
    );

    // Add bill for pod 1 (e.g. 50 cents): now lease 1 settles closed on up, freeing max_open
    // and balance, counting 50 against owner_cents, and still counting toward max_new!
    h.far.borrow_mut().bills.push((p1, 50));
    h.up(&up_from_terms(&t1, a_key("third-ok"), HALF_HOUR_MS))
        .expect("settled closed lease frees max_open");

    // Now 3 leases ever made == max_new(3): closing another frees max_open, NOT max_new!
    let p2 = h.far.borrow().pods[0].id.clone();
    h.far.borrow_mut().pods.retain(|p| p.id != p2);
    h.far.borrow_mut().bills.push((p2, 50));
    assert!(
        h.up(&up_from_terms(
            &t1,
            a_key("fourth-over-max-new"),
            HALF_HOUR_MS
        ))
        .is_err(),
        "max_new counts closed leases too"
    );
}

fn direct_guard_overpricing_stop_at_and_lost_reply() {
    // 1. Overpricing stop rule: listed=100 -> threshold 100 * 1.05 + 1 = 106.
    // rate == 106 stops nothing; rate == 107 triggers 1 DELETE and still records bill!
    let mut h = DirectHarness::new();
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
    let t1 = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    let k1 = a_key("overprice");
    h.up(&up_from_terms(&t1, k1, HALF_HOUR_MS)).expect("up");
    h.far.borrow_mut().pods[0].rate = 106;
    h.fire_guard_once(h.now + 30_000);
    assert!(
        h.far.borrow().deletes.is_empty(),
        "equal to threshold stops nothing"
    );

    h.far.borrow_mut().pods[0].rate = 107;
    h.fire_guard_once(h.now + 30_000);
    assert_eq!(
        h.far.borrow().deletes.len(),
        1,
        "above threshold sends 1 DELETE"
    );
    let p1 = h.far.borrow().pods[0].id.clone();
    h.far.borrow_mut().pods.retain(|p| p.id != p1);
    h.far.borrow_mut().bills.push((p1, 180));
    h.fire_guard_once(h.now + 30_000);
    assert!(h.armed.is_empty());
    assert_eq!(
        h.statement_json(k1, account()).unwrap()["measured"],
        json!(180)
    );

    // 2. Firing at or after stopAt sends 1 DELETE; firing before stopAt within rate stops nothing.
    let mut h = DirectHarness::new();
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100)];
    let t2 = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    let k2 = a_key("stop-at");
    let up2 = up_from_terms(&t2, k2, HALF_HOUR_MS);
    let stop_at = up2.ends_at.0;
    h.up(&up2).expect("up");
    h.fire_guard_once(stop_at - 1);
    assert!(h.far.borrow().deletes.is_empty());
    h.fire_guard_once(stop_at);
    assert_eq!(h.far.borrow().deletes.len(), 1);
    let p2 = h.far.borrow().pods[0].id.clone();
    h.far.borrow_mut().pods.retain(|p| p.id != p2);
    h.far.borrow_mut().bills.push((p2, 130));
    h.fire_guard_once(stop_at + 30_000);
    assert!(h.armed.is_empty());

    // 3. Lost create reply (OutsideOutcome::NotConfirmed): correlate by (account, key) & stored id,
    // never duplicate POST, wrong account never answers Up!
    let mut h = DirectHarness::new();
    h.far.borrow_mut().catalogue = vec![listing("A40", "EU-1", 100), listing("H100", "US-1", 200)];
    h.set_policy(with_field(public_policy(10_000), "rate_cents", None));
    let t3 = h.quote(&quote_ask_with("", 40 * 1024)).expect("quote");
    let k3 = a_key("lost-reply");
    let up3 = up_from_terms(&t3, k3, HALF_HOUR_MS);
    h.far.borrow_mut().lose_next_post_reply = true;
    h.up(&up3).expect("up with lost reply");
    assert_eq!(h.far.borrow().posts.len(), 1);

    // Hide the created pod temporarily + add a noise pod from another account.
    let created_pod = h.far.borrow_mut().pods.pop().unwrap();
    h.far.borrow_mut().pods.push(MockPod {
        account: other_account().to_hex(),
        key: k3.to_hex(),
        id: "other-acct-pod".into(),
        rate: 100,
    });

    // While pods shows no pod for (account, k3): look_up is neither Gone nor NotThere,
    // and restart up sends NO duplicate POST!
    let st_missing = h
        .look_up(&RentLookUp {
            key: k3,
            account: account(),
            up_told: None,
        })
        .expect("look_up missing");
    assert!(!matches!(
        st_missing,
        RentState::Gone { .. } | RentState::NotThere | RentState::Up { .. }
    ));
    let retry = h.up(&up3).expect("restart up");
    assert!(!matches!(
        retry,
        RentState::Gone { .. } | RentState::NotThere
    ));
    assert_eq!(
        h.far.borrow().posts.len(),
        1,
        "no duplicate POST on restart"
    );

    // Now the pod appears in pods: look_up adopts & keeps its id!
    h.far.borrow_mut().pods.push(created_pod.clone());
    let found = h
        .look_up(&RentLookUp {
            key: k3,
            account: account(),
            up_told: None,
        })
        .expect("look_up found");
    assert_eq!(
        found,
        RentState::Up {
            resource: created_pod.id.clone(),
            rate: 100,
            machine: None,
        }
    );

    // Wrong account look_up and down NEVER answer Up and send NO DELETE!
    let wrong_look = h.look_up(&RentLookUp {
        key: k3,
        account: other_account(),
        up_told: None,
    });
    assert!(!matches!(wrong_look, Ok(RentState::Up { .. })));
    let wrong_down = h.down(&RentDown {
        key: k3,
        account: other_account(),
        resource: Some(created_pod.id.clone()),
        up_told: None,
    });
    assert!(!matches!(wrong_down, Ok(RentState::Up { .. })));
    assert!(h.far.borrow().deletes.is_empty());
}

// ---------------------------------------------------------------------------
// Gate recording-host tests (proofs_host::Vault + loopback Service)
// ---------------------------------------------------------------------------

mod calling {
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::read_input;
    use core_pack_api::rows::store::View;
    use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration};
    use core_pack_api::{EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer};
    use core_pack_api::{PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
    use pack_rented_machine_providers::rent_port::*;
    use pack_rented_machine_providers::runpod::PACK as FILLER;

    pub const PACK: Name = Name::new("gpu");
    pub const CALL_QUOTE: Name = Name::new("gpu.call.quote");
    pub const CALL_UP: Name = Name::new("gpu.call.up");
    pub const CALL_DOWN: Name = Name::new("gpu.call.down");
    pub const CALL_LOOK_UP: Name = Name::new("gpu.call.look_up");
    const EFFECT: Name = Name::new("gpu.call_rows");
    const WORD: Name = Name::new("gpu.call_refused");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFFECT,
            guarded: false,
        }];
        let operation = |name: Name, ask: Name, answer: Name| {
            PortOperation::new(name, Reach::Inside, ask, answer)
        };
        d.ports_offered = vec![
            PortDecl::new(PORT, FORM_UP, FORM_STATE)
                .with(operation(QUOTE, FORM_QUOTE_ASK, FORM_TERMS))
                .with(operation(UP, FORM_UP, FORM_STATE))
                .with(operation(DOWN, FORM_DOWN, FORM_STATE))
                .with(operation(LOOK_UP, FORM_LOOK_UP, FORM_STATE)),
        ];
        let write = |name: Name, input: Name| {
            VerbDecl::write(
                name,
                input,
                FORM_STATE,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT],
            )
        };
        d.verbs = vec![
            VerbDecl::read(CALL_QUOTE, FORM_QUOTE_ASK, FORM_TERMS).calling(PORT, QUOTE),
            write(CALL_UP, FORM_UP).calling(PORT, UP),
            write(CALL_DOWN, FORM_DOWN).calling(PORT, DOWN),
            write(CALL_LOOK_UP, FORM_LOOK_UP).calling(PORT, LOOK_UP),
        ];
        d.words.error_words = vec![WORD];
        d
    }

    pub struct CallingBody(Declaration);

    pub fn body() -> CallingBody {
        CallingBody(declaration())
    }

    impl CompiledBody for CallingBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let verb = self
                .0
                .verbs
                .iter()
                .find(|v| &v.name == name)
                .ok_or_else(|| Refusal::new(WORD, "no such verb"))?;
            let args = read_input(verb, &cx.place, input)?.args;
            let op = match name {
                n if n == &CALL_QUOTE => QUOTE,
                n if n == &CALL_UP => UP,
                n if n == &CALL_DOWN => DOWN,
                n if n == &CALL_LOOK_UP => LOOK_UP,
                _ => return Err(Refusal::new(WORD, "no such verb")),
            };
            let call = PortCall::new(PORT, op).filled_by(FILLER);
            match core.call_port(&call, &args, None) {
                PortAnswer::Answered(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                PortAnswer::Refused(r) => Err(r),
                _ => Err(Refusal::new(WORD, "unexpected port answer")),
            }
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
}

struct GateRunPod {
    catalogue: Vec<Value>,
    pods: Vec<MockPod>,
    bills: Vec<(String, u64)>,
    next_id: u64,
    deletes: usize,
    remove_on_delete: bool,
}

impl GateRunPod {
    fn new() -> Self {
        Self {
            catalogue: vec![listing("A40", "EU-1", 100)],
            pods: Vec::new(),
            bills: Vec::new(),
            next_id: 0,
            deletes: 0,
            remove_on_delete: true,
        }
    }
}

fn gate_routes(far: &Arc<Mutex<GateRunPod>>) -> Vec<Route> {
    let snap_far = Arc::clone(far);
    let post_far = Arc::clone(far);
    let del_far = Arc::clone(far);
    fn lock(m: &Arc<Mutex<GateRunPod>>) -> MutexGuard<'_, GateRunPod> {
        m.lock().expect("mock lock")
    }
    vec![
        Route::new("GET", "/v1/snapshot", move |_seen: &Seen| {
            let s = lock(&snap_far);
            let pods: Vec<Value> = s
                .pods
                .iter()
                .map(|p| json!({"account": p.account, "key": p.key, "id": p.id, "rate": p.rate}))
                .collect();
            let bills: Vec<Value> = s
                .bills
                .iter()
                .map(|(id, cents)| json!({"id": id, "cents": cents}))
                .collect();
            let body = serde_json::to_vec(&json!({
                "catalogue": s.catalogue,
                "expires": FAR_FUTURE_MS,
                "end": true,
                "balance": 10_000,
                "pods": pods,
                "bills": bills,
            }))
            .unwrap();
            proofs_host::Answer::new(200, body)
        }),
        Route::new("POST", "/v1/pods", move |seen: &Seen| {
            let mut s = lock(&post_far);
            let req: Value = serde_json::from_slice(&seen.body).unwrap();
            let acct = req["account"].as_str().unwrap().to_string();
            let key = req["key"].as_str().unwrap().to_string();
            s.next_id += 1;
            let id = format!("gate-pod-{}", s.next_id);
            let rate = 100;
            s.pods.push(MockPod {
                account: acct.clone(),
                key: key.clone(),
                id: id.clone(),
                rate,
            });
            let body = serde_json::to_vec(&json!({
                "id": id,
                "key": key,
                "account": acct,
                "rate": rate,
            }))
            .unwrap();
            proofs_host::Answer::new(200, body)
        }),
        Route::new("DELETE", "/v1/pods/*", move |seen: &Seen| {
            let mut s = lock(&del_far);
            let id = seen.path.rsplit('/').next().unwrap().to_string();
            s.deletes += 1;
            if s.remove_on_delete {
                s.pods.retain(|p| p.id != id);
                s.bills.push((id, BILLED));
            }
            proofs_host::Answer::new(200, serde_json::to_vec(&json!({"accepted": true})).unwrap())
        }),
    ]
}

fn gate_quote_up_and_end() {
    let far = Arc::new(Mutex::new(GateRunPod::new()));
    let service = Service::start(gate_routes(&far));
    let build = Build::default()
        .with_pack(calling::declaration(), calling::body())
        .with_pack(runpod::declaration(), runpod::body())
        .reaching(wire::HOST, &service);
    let mut vault = proofs_host::Vault::open(build);
    vault.install(&calling::declaration());
    vault.install(&runpod::declaration());
    let set = vault.set(None, keys::POLICY, V::Map(public_policy(10_000)));
    vault.done_or_confirmed(set, &Name::new("setting.set"));

    let q_bytes = done(
        vault.owner_answer(calling::CALL_QUOTE, &quote_ask_with("", 40 * 1024), home()),
        &calling::CALL_QUOTE,
    )
    .0;
    let terms = RentTerms::read(&q_bytes).expect("RentTerms");
    assert_eq!(
        (terms.class.as_str(), terms.region.as_str()),
        ("A40", "EU-1")
    );
    assert!(terms.rate > 0);

    let key = a_key("gate-e2e");
    let up_state: RentState = vault.owner(
        calling::CALL_UP,
        &up_from_terms(&terms, key, HALF_HOUR_MS),
        home(),
    );
    assert_eq!(up_state, RentState::Asked);

    let deadline = Instant::now() + Duration::from_secs(10);
    while far.lock().unwrap().pods.is_empty() && Instant::now() < deadline {
        vault.ticks(2);
    }
    assert_eq!(far.lock().unwrap().pods.len(), 1);
    let pod_id = far.lock().unwrap().pods[0].id.clone();

    let st_open: Statement = vault.owner(
        verbs::STATEMENT,
        &RentLookUp {
            key,
            account: account(),
            up_told: None,
        },
        home(),
    );
    assert_eq!(
        st_open,
        Statement {
            opening: 135,
            booked: 144,
            measured: None,
            priced: 100,
        }
    );

    let down_ans = vault.owner_answer(
        calling::CALL_DOWN,
        &RentDown {
            key,
            account: account(),
            resource: Some(pod_id),
            up_told: None,
        },
        home(),
    );
    let _ = vault.done_or_confirmed(down_ans, &calling::CALL_DOWN);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !far.lock().unwrap().pods.is_empty() && Instant::now() < deadline {
        vault.ticks(2);
    }
    assert!(far.lock().unwrap().pods.is_empty());
    let st_closed: Statement = vault.owner(
        verbs::STATEMENT,
        &RentLookUp {
            key,
            account: account(),
            up_told: None,
        },
        home(),
    );
    assert_eq!(st_closed.measured, Some(BILLED));
}

struct CoreAndGpuJobs;

impl NameTables for CoreAndGpuJobs {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Port => name == &PORT,
            _ => false,
        }
    }
}

struct StatementWalker {
    statement_form: Name,
    statement_json: Option<Value>,
}

impl FormWalker for StatementWalker {
    fn bytes(&mut self, _name: Name) {}
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name == self.statement_form {
            let sample = Statement {
                opening: 135,
                booked: 144,
                measured: None,
                priced: 100,
            };
            let bytes = postcard::to_allocvec(&sample).unwrap();
            let decoded: T = postcard::from_bytes(&bytes).expect("statement type matches");
            self.statement_json = Some(serde_json::to_value(decoded).unwrap());
        }
    }
}

// ---------------------------------------------------------------------------
// Required top-level tests (done.sh checks these exact three names)
// ---------------------------------------------------------------------------

#[test]
fn installed_forms() {
    // GCE exports stay intact.
    let gce_decl = pack_rented_machine_providers::declaration();
    assert_eq!(gce_decl.name, Name::new("rented.gce"));
    assert_eq!(pack_rented_machine_providers::body().pin(), gce_decl.pin());

    // RunPod declaration, pin, canonical round-trip, validation, and forms.
    let decl = runpod::declaration();
    assert_eq!(decl.name, Name::new("rented.runpod"));
    assert_eq!(runpod::declaration(), decl);
    assert!(decl.ports_filled.contains(&PORT));
    core_pack::validate(&decl).expect("RunPod declaration validates");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&CoreAndGpuJobs), Vec::new());
    assert_eq!(runpod::body().pin(), decl.pin());

    // Every gpu.rent fill matches pack_gpu_jobs::declaration().
    let gpu_decl = pack_gpu_jobs::declaration();
    let gpu_port = gpu_decl
        .ports_offered
        .iter()
        .find(|p| p.name == PORT)
        .expect("gpu.rent offered by pack-gpu-jobs");
    for op_name in [QUOTE, UP, LOOK_UP, DOWN] {
        let op = gpu_port
            .operations
            .iter()
            .find(|o| o.name == op_name)
            .expect("gpu.rent op");
        let matching: Vec<&VerbDecl> = decl
            .verbs
            .iter()
            .filter(|v| {
                v.fills
                    .as_ref()
                    .is_some_and(|f| f.port == PORT && f.operation == op_name)
            })
            .collect();
        assert_eq!(matching.len(), 1, "exactly one verb fills {op_name}");
        assert_eq!(matching[0].input, op.request);
        assert_eq!(matching[0].output, op.answer);
        assert_eq!(matching[0].callers, core_pack_api::Callers::CoreOnly);
    }

    // Statement verb exists with fills == None, and walked form serializes to the 4 keys.
    let st_verb = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STATEMENT)
        .expect("statement verb");
    assert!(st_verb.fills.is_none());

    let mut walked = FormNames::default();
    runpod::forms(&mut walked);
    assert_eq!(walked.against(&decl), Ok(12));

    let mut st_walker = StatementWalker {
        statement_form: st_verb.output.clone(),
        statement_json: None,
    };
    runpod::forms(&mut st_walker);
    let st_obj = st_walker.statement_json.expect("statement form walked");
    assert_eq!(
        st_obj,
        json!({"opening": 135, "booked": 144, "measured": null, "priced": 100})
    );

    // Keys and defaults.
    for count in [keys::MAX_OPEN, keys::MAX_NEW] {
        let key = decl
            .keys
            .iter()
            .find(|k| k.name == count)
            .expect("count key");
        assert_eq!(
            (&key.default, key.rule),
            (&V::Int(2), CompareRule::SmallerIsStricter)
        );
    }
    let pol = decl
        .keys
        .iter()
        .find(|k| k.name == keys::POLICY)
        .expect("policy key");
    assert_eq!((pol.value_type, pol.set_by), (ValueType::Map, SetBy::Risky));

    // RequestTable classification via core_secret::broker::classify.
    for (method, path, expected) in [
        ("GET", "/v1/snapshot", RequestClass::Read),
        ("POST", "/v1/pods", RequestClass::Pay),
        ("DELETE", "/v1/pods/pod-1", RequestClass::Write),
    ] {
        let req = OutsideRequest {
            host: wire::HOST.into(),
            method: method.into(),
            path: path.into(),
        };
        assert_eq!(classify(&decl.requests, &req), Classified::Listed(expected));
    }

    // Gate installation smoke check + JOB_ONLY guard check.
    let far = Arc::new(Mutex::new(GateRunPod::new()));
    let service = Service::start(gate_routes(&far));
    let build = Build::default()
        .with_pack(calling::declaration(), calling::body())
        .with_pack(runpod::declaration(), runpod::body())
        .reaching(wire::HOST, &service);
    let mut vault = proofs_host::Vault::open(build);
    vault.install(&calling::declaration());
    vault.install(&runpod::declaration());
    let ask = RentLookUp {
        key: a_key("never-booked"),
        account: account(),
        up_told: None,
    };
    assert_eq!(
        refused(vault.owner_answer(verbs::STATEMENT, &ask, home())).word,
        words::NO_SUCH_LEASE
    );
    let about = RowKey::by_id(
        kinds::LEASE,
        Id::of(
            purposes::LEASE,
            &[account().as_bytes(), a_key("x").as_bytes()],
        ),
    );
    assert_eq!(
        refused(vault.owner_answer(verbs::GUARD, &about, home())).word,
        words::JOB_ONLY
    );
}

#[test]
fn public_quote_and_end() {
    direct_quote_pricing_and_end();
    direct_disk_mib_and_dearest_and_devices();
    gate_quote_up_and_end();

    // Property checks on pure pricing, stop-rule, scratchGiB, and headroom laws.
    proptest!(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() }, |(
        listed in 1u64..100_000,
        disk_mib in 0u64..1_000_000,
        span_ms in 1u64..100_000_000,
        owner in 0u64..1_000_000,
        committed in 0u64..1_000_000,
        balance in 0u64..1_000_000,
        outstanding in 0u64..1_000_000,
        perm in prop::option::of(0u64..1_000_000),
    )| {
        let gib = wire::scratch_gib(disk_mib);
        prop_assert_eq!(gib, if disk_mib == 0 { 0 } else { (disk_mib + 1023) / 1024 });
        let op = wire::opening(listed, gib, span_ms);
        let bk = wire::booked(op);
        prop_assert!(op >= 1);
        prop_assert!(bk >= op + 2);
        prop_assert!(wire::rate_per_second(listed, gib) >= 1);
        // Stop rule: listed * 1.05 + 1 threshold.
        let floor_thresh = (u128::from(listed) * 105 + 100) / 100;
        prop_assert!(!wire::overpriced(listed, floor_thresh as u64));
        prop_assert!(wire::overpriced(listed, (floor_thresh + 1) as u64));
        // Headroom matches min(owner - committed, balance - outstanding, perm).
        let limits = wire::Limits {
            owner_cents: owner,
            committed,
            outstanding,
            permission: perm,
        };
        let own = wire::Ledger::default();
        let expected = owner.saturating_sub(committed)
            .min(balance.saturating_sub(outstanding))
            .min(perm.unwrap_or(u64::MAX));
        prop_assert_eq!(wire::headroom(&limits, balance, &own), expected);
    });
}

#[test]
fn guard_and_find() {
    direct_policy_and_snapshot_refusals();
    direct_headroom_counts_and_permission();
    direct_guard_overpricing_stop_at_and_lost_reply();
}
