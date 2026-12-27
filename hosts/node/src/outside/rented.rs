//! One paired scope, supplied through `Opening.ports.outside`. The provider is a
//! resource session, never a replica, a source of authority or an HTTP fallback.

mod custody;

use core_base::{Id, Purpose, register::Name};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use core_rows::scope::Moment;
use core_rows::store::BlobHash;
use core_secret::{PublicKey, PurposeSigner, Signature};
use custody::Journal;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::Mutex;

pub const AUTHORIZE: Purpose = Purpose::new("rented.assignment");
pub const OBSERVE: Purpose = Purpose::new("rented.observation");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub account: Id,
    pub key: Id,
    pub label: String,
    pub resource: String,
    pub box_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub vault: Id,
    pub place: Id,
    pub machine: Id,
    pub asset: Asset,
    pub act: Id,
    pub number: u16,
    pub pin: BlobHash,
    pub device: String,
    pub lease: Id,
    pub until: u64,
    pub generation: u64,
    pub disposable: bool,
}

#[derive(Clone)]
pub struct Ready {
    pub asset: Asset,
    pub device: String,
    pub generation: u64,
    pub cutoff: u64,
    pub tree_kill: bool,
    pub empty_proof: bool,
    pub isolated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    pub hash: BlobHash,
    pub bytes: u64,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    pub at: u64,
    pub cause: Name,
    pub code: Option<i32>,
    pub stream_complete: bool,
    pub outputs: Vec<Object>,
}

#[derive(Clone)]
pub struct Inventory {
    pub complete: bool,
    pub assets: Vec<Asset>,
    pub linked: Vec<String>,
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub assignment: Assignment,
    pub released: u64,
    pub end: Exit,
    pub loss: bool,
    pub success: bool,
    pub proofs: Vec<(String, Id)>,
}

// A provider session for this resource; no signing, policy or home authority.
pub trait Transport: Send + Sync {
    fn ready(&self) -> Option<Ready>;
    fn start(&self, asset: &Asset, launch: &[u8], until: u64);
    fn signal(&self, asset: &Asset, signal: &[u8]);
    fn stop(&self, asset: &Asset);
    /// Kills the whole job at once, also while it is stopping. A provider with no such call is asked to stop again.
    fn kill(&self, asset: &Asset) {
        self.stop(asset);
    }
    fn end(&self) -> Option<Exit>;
    fn range(&self, name: &str, from: u64, len: u64) -> Option<Vec<u8>>;
    fn inventory(&self) -> Inventory;
    fn delete(&self, asset: &Asset, linked: &[String]) -> bool;
}

// One issuer-protected assignment slot and private durable journal per job.
pub trait Custody: Send + Sync {
    fn assignment(&self) -> Option<(Assignment, Signature)>;
    fn issuer(&self) -> PublicKey;
    fn signer(&self) -> &PurposeSigner;
    fn now(&self) -> u64;
    fn paused(&self) -> bool;
    fn revoked(&self) -> bool;
    fn public_input(&self, launch: &[u8]) -> bool;
    fn scan(&self, name: &str, data: &[u8]) -> bool;
    fn committed(&self, key: Id, object: &Object, receipt: Id) -> bool;
    fn load(&self) -> Option<Vec<u8>>;
    fn save(&self, record: &[u8]);
}

/// Share one handle for a job. Serialize the private slot's read/modify/save
/// across both Gate requests and the host's independent clock ticks.
pub struct RentedScope {
    key: Id,
    provider: Arc<dyn Transport>,
    home: Arc<dyn Custody>,
    access: Mutex<()>,
}

// Postcard layouts of gpu.scope (the host does not link a pack). The launch
// is decoded for its bindings, never reconstructed to pin it or start it.
#[derive(Deserialize)]
struct ScopeLaunch {
    key: Id,
    _scope_form: Name,
    _spec: Vec<u8>,
    _args: Vec<String>,
    _request: Request,
    devices: Vec<String>,
    _cutoff_at: Option<Moment>,
    _require: Vec<Name>,
    _network: Name,
    outputs: Vec<String>,
}

#[derive(Deserialize)]
struct Request {
    _threads: u32,
    _memory_mib: u64,
    _disk_mib: u64,
    _devices: Vec<(Name, u32, u64, Vec<String>, Sharing)>,
    _tools: Vec<(String, String)>,
    _whole_machine: bool,
}

#[derive(Deserialize)]
enum Sharing {
    Exclusive,
    Shared,
}

#[derive(Deserialize)]
struct ScopeSignal {
    key: Id,
    _signal: Signal,
}

#[derive(Deserialize)]
enum Signal {
    Checkpoint { _percent: u8 },
    Warning,
}

#[derive(Deserialize)]
struct ScopeOutputAsk {
    key: Id,
    name: String,
    from: u64,
    len: u64,
}

#[derive(Serialize)]
struct ScopeFacts {
    machine: Id,
    scopes: Vec<Name>,
    bounds: Vec<Name>,
    tools: Vec<(String, String)>,
    warm: Vec<String>,
    devices: Vec<(String, Name, u64, Vec<String>, Option<Id>, Option<Moment>)>,
    threads_total: u32,
    threads_free: u32,
    memory_total_mib: u64,
    memory_free_mib: u64,
    disk_free_mib: u64,
    running: Vec<(Id, Option<Moment>)>,
    ended: Vec<Id>,
    ready: bool,
    drained_since: Option<Moment>,
}

#[derive(Serialize)]
enum ScopeState<'a> {
    NotKnown,
    Running {
        cutoff_at: Option<Moment>,
    },
    Stopping,
    Ended {
        end: End<'a>,
        outputs: Vec<ScopeOutput<'a>>,
    },
    CannotTell,
}

#[derive(Serialize)]
struct End<'a> {
    cause: &'a Name,
    occupied_ms: u64,
    exit: Option<i32>,
    checkpoint: Option<BlobHash>,
}

#[derive(Serialize)]
struct ScopeOutput<'a> {
    name: &'a str,
    hash: BlobHash,
    bytes: u64,
}

fn encode(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("scope records are plain data")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (value, rest) = postcard::take_from_bytes(bytes).ok()?;
    rest.is_empty().then_some(value)
}

// ScopeStop: the key, then the kind of the stop when the request names one (0 graceful, 1 force).
fn stop_of(body: &[u8]) -> Option<(Id, bool)> {
    if let Some(key) = decode::<Id>(body) {
        return Some((key, false));
    }
    match decode::<(Id, Option<u8>)>(body)? {
        (key, Some(0)) => Some((key, false)),
        (key, Some(1)) => Some((key, true)),
        _ => None,
    }
}

fn wire(act: Id, bytes: &[u8]) -> Option<WireRequest> {
    let request: WireRequest = decode(bytes)?;
    (request.act == act && !request.destination.is_empty()).then_some(request)
}

fn answer(body: Vec<u8>) -> Vec<u8> {
    FarAnswer {
        status: 200,
        body,
        headers: vec![],
    }
    .encode()
}

impl RentedScope {
    pub fn new(key: Id, provider: Arc<dyn Transport>, home: Arc<dyn Custody>) -> Self {
        Self {
            key,
            provider,
            home,
            access: Mutex::new(()),
        }
    }

    fn describe(&self, job: Option<&Journal>) -> ScopeFacts {
        // There is no offer of general capacity on this pre-scoped session.
        let mut facts = ScopeFacts {
            machine: self.home.signer().public().id(),
            scopes: vec![Name::new("gpu.rented")],
            bounds: vec![],
            tools: vec![],
            warm: vec![],
            devices: vec![],
            threads_total: 0,
            threads_free: 0,
            memory_total_mib: 0,
            memory_free_mib: 0,
            disk_free_mib: 0,
            running: vec![],
            ended: vec![],
            ready: job.is_none() && self.authorized().is_some(),
            drained_since: None,
        };
        if let Some(job) = job {
            match job.state() {
                ScopeState::Running { .. } | ScopeState::Stopping => {
                    facts
                        .running
                        .push((self.key, Some(Moment(job.assignment.until))));
                }
                ScopeState::Ended { .. } if !job.forgotten() => facts.ended.push(self.key),
                _ => {}
            }
        }
        facts
    }

    fn post(&self, request: &WireRequest) -> Option<Vec<u8>> {
        if request.method != "POST" || request.is_look_up || !request.query.is_empty() {
            return None;
        }
        let op = request.path.strip_prefix("/scope/")?;
        let body = &request.payload;
        let _guard = self.access.lock().ok()?;
        let mut job = self.load()?;
        match op {
            "describe" if body.is_empty() => Some(encode(&self.describe(job.as_ref()))),
            "launch" => {
                let launch: ScopeLaunch = decode(body)?;
                if launch.key != self.key {
                    return None;
                }
                self.launch(job, request, launch)
            }
            // ScopeKey is a single Id.
            "look_up" if decode::<Id>(body)? == self.key => {
                let Some(job) = &mut job else {
                    return Some(encode(&ScopeState::NotKnown));
                };
                self.refresh(job);
                Some(encode(&job.state()))
            }
            "signal" if decode::<ScopeSignal>(body)?.key == self.key => {
                self.effect(job?, op, request)
            }
            "stop" if stop_of(body)?.0 == self.key => self.effect(job?, op, request),
            "forget" if decode::<Id>(body)? == self.key => self.effect(job?, op, request),
            "output" => {
                let ask: ScopeOutputAsk = decode(body)?;
                if ask.key != self.key {
                    return None;
                }
                self.output(job?, ask)
            }
            _ => None,
        }
    }

    fn receipt(&self, request: &WireRequest) -> Option<Vec<u8>> {
        if !request.is_look_up
            || request.method != "GET"
            || request.path != "/scope/receipt"
            || !request.payload.is_empty()
        {
            return None;
        }
        let [key, op, act] = request.query.as_slice() else {
            return None;
        };
        if key != &("key".into(), self.key.to_hex())
            || op.0 != "op"
            || act != &("act".into(), request.act.to_hex())
        {
            return None;
        }
        let _guard = self.access.lock().ok()?;
        let job = self.load()??;
        job.confirmed(&op.1, request).then(|| encode(&job.state()))
    }
}

impl OutsidePort for RentedScope {
    fn serialized_egress(&self) -> bool {
        true
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let send = || wire(act, request).and_then(|r| self.post(&r));
        // The whole synchronous custody transition, including provider.start,
        // is serialized with the witness cut. A local pre-assigned session has
        // only the signed assignment; it cannot create a new paid asset.
        let sent = match core_gate::effect::SendPermit::current() {
            Some(p) => match super::paired_job::present(&p, act, send) {
                Ok(outcome) => outcome,
                Err(reason) => {
                    return SendOutcome::Failed {
                        why: reason.to_string(),
                    };
                }
            },
            None => send(),
        };
        match sent {
            Some(body) => SendOutcome::Sent {
                answer: answer(body),
            },
            None => SendOutcome::Failed {
                why: "rented scope refused the request".into(),
            },
        }
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        match wire(act, request).and_then(|r| self.receipt(&r)) {
            Some(body) => LookUp::Answered {
                answer: answer(body),
            },
            None => LookUp::CannotTell,
        }
    }
}

/// A confirmed provider offer for *new* spend, including creation of a
/// machine. Existing signed assignments in RentedScope have an asset already;
/// Transport::start is not a provision-or-buy operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub id: Id,
    pub order: Id,
    pub peer: Id,
    pub slot: Id,
    pub generation: u64,
    pub until: Moment,
    pub amount: u64,
    pub unit: core_line::Unit,
    pub line: core_line::LineId,
    pub payer: Id,
}

/// Supplied by the Line issuer and the confirmation desk, never by a
/// capacity advertisement. Hold and quote are checked under the booking lock.
pub struct Funding<'a> {
    pub confirmed: &'a Quote,
    pub book: &'a dyn core_rows::store::View,
    pub issuer: core_line::ThisMachine<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub quote: Quote,
    pub hold: core_line::HoldId,
    pub take: u32,
}

impl Funding<'_> {
    pub(super) fn reservation(
        &self,
        order: Id,
        place: core_rows::scope::Place,
        now: Moment,
        max: u64,
    ) -> Option<Reservation> {
        use core_line::{HeldFor, HoldStage, read_hold_row, read_line};
        let q = self.confirmed;
        let line = read_line(self.book, &q.line)?;
        let for_act = HeldFor::Act(order);
        let hold = read_hold_row(self.book, &for_act.hold_id())?;
        if q.order != order
            || q.amount == 0
            || q.amount > max
            || now >= q.until
            || line.place != place
            || line.unit != q.unit
            || line.payer != q.payer
            || hold.line != q.line
            || hold.payer != q.payer
            || hold.held_for != for_act
            || hold.stage != HoldStage::Held
            || hold.amount < q.amount
            || core_line::check_issuer(self.book, &q.line, hold.generation, &self.issuer).is_err()
        {
            return None;
        }
        Some(Reservation {
            quote: q.clone(),
            hold: hold.hold,
            take: hold.take,
        })
    }
}

impl Reservation {
    pub(super) fn covers(&self, report: &super::local_scope::measure::CapacityReport) -> bool {
        use super::local_scope::measure::Supply;
        let q = &self.quote;
        report.supply == Supply::Paid(q.id)
            && report.peer == q.peer
            && report.slot == q.slot
            && report.generation == q.generation
    }

    /// The issuer commits this batch on the provider's definitive ACK. Never
    /// give a hold back for a lost ACK. Line's conditional update is idempotent
    /// even across a crash between its commit and journal reconciliation.
    pub(super) fn debit(
        &self,
        funding: &Funding<'_>,
    ) -> Result<core_rows::store::Batch, core_base::register::Refusal> {
        if funding.confirmed != &self.quote
            || !core_line::read_hold_row(funding.book, &self.hold).is_some_and(|h| {
                h.take == self.take
                    && h.line == self.quote.line
                    && h.amount >= self.quote.amount
                    && h.held_for.id() == self.quote.order
            })
        {
            return Err(core_base::register::Refusal::new(
                crate::pool::booking::FUNDING,
                "different quote or hold take",
            ));
        }
        core_line::settle(
            funding.book,
            &funding.issuer,
            &self.hold,
            Some(self.quote.amount),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pack_gpu_jobs::forms::{ScopeStop, StopKind};

    /// The bytes of a stop as the pack that asks for it writes them. A kind this scope does not know is no stop.
    #[test]
    fn a_stop_is_read_as_the_pack_writes_it() {
        let key = Id::of(Purpose::new("test.rented_scope"), &[b"job"]);
        for (kind, by_force) in [
            (None, false),
            (Some(StopKind::Graceful), false),
            (Some(StopKind::Force), true),
        ] {
            let bytes = encode(&ScopeStop { key, kind });
            assert_eq!(stop_of(&bytes), Some((key, by_force)), "{kind:?}");
        }
        assert_eq!(stop_of(&encode(&(key, Some(2u8)))), None);
        assert_eq!(stop_of(&encode(&(key, Some(1u8), 0u8))), None);
    }
}
