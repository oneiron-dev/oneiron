//! E0 postcard payloads (§1.2/1.4). Variant and field order are wire ABI.
//! Transport owns BE32 framing/EOF. Use `decode`, not bare `from_bytes`, at ingress.
//! Decoding is NOT authorization; in particular, a structural Signature is opaque.

use super::{
    ContentHash, Error, Id, MachineId, PROTOCOL_JOB, PROTOCOL_JOB_STATUS, Purpose, Receipt,
    Signature, SignedReceipt, SignedSubmit, Submit,
};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

pub const MAX_FRAME: usize = 1_048_576;
pub const MAX_INPUT: usize = 1_044_480;
const MAX_SIGNATURE: usize = 4096;
pub const REQUEST: Purpose = Purpose::new("host.job.e0.request");
pub const INTENT: Purpose = Purpose::new("host.job.e0.intent");
pub const LEASE: Purpose = Purpose::new("host.job.e0.lease");
pub const RESPONSE: Purpose = Purpose::new("host.job.e0.response");
pub const EVENT: Purpose = Purpose::new("host.job.e0.event");
const ATTEMPT: Purpose = Purpose::new("host.job.e0.attempt");

pub fn attempt_key(order: Id, attempt: u32) -> Id {
    Id::of(ATTEMPT, &[&order.to_stored(), &attempt.to_be_bytes()])
}

pub(super) fn bytes(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    postcard::to_allocvec(value).map_err(|_| Error::InvalidSubmit)
}

pub(super) fn digest(value: &impl Serialize) -> Result<ContentHash, Error> {
    Ok(ContentHash::of(&bytes(value)?))
}

// Fixed non-recursive schemas. Check lengths on borrowed slices, before copying.
fn blob<'de, D: Deserializer<'de>, const MAX: usize>(de: D) -> Result<&'de [u8], D::Error> {
    let data = <&[u8]>::deserialize(de)?;
    if data.len() > MAX {
        return Err(D::Error::custom("length_overflow"));
    }
    Ok(data)
}

fn input<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<u8>, D::Error> {
    blob::<D, MAX_INPUT>(de).map(<[u8]>::to_vec)
}
fn output<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<u8>, D::Error> {
    blob::<D, 32>(de).map(<[u8]>::to_vec)
}

#[derive(Deserialize)]
struct Sig(#[serde(deserialize_with = "signature")] Signature);
fn signature<'de, D: Deserializer<'de>>(de: D) -> Result<Signature, D::Error> {
    Signature::from_stored(blob::<D, MAX_SIGNATURE>(de)?)
        .ok_or_else(|| D::Error::custom("bad_bytes_length"))
}
fn signed_submit<'de, D: Deserializer<'de>>(de: D) -> Result<SignedSubmit, D::Error> {
    let (submit, Sig(signature)) = <(Submit, Sig)>::deserialize(de)?;
    check_device::<D::Error>(&submit)?;
    Ok(SignedSubmit { submit, signature })
}
fn check_device<E: serde::de::Error>(submit: &Submit) -> Result<(), E> {
    if submit.resource.device().is_some_and(|s| s.len() > 255) {
        return Err(E::custom("length_overflow"));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub v: u8,
    pub protocol: String,
    pub session: [u8; 32],
    pub challenge32: [u8; 32],
    pub request_id: Id,
    pub issuer: MachineId,
    pub target: MachineId,
    pub tenant: Id,
    pub generation: u64,
    pub endpoint_epoch: u64,
    pub grant_ref: Id,
    pub projection_hash: ContentHash,
    pub expires_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub length: u64,
    pub blake3: ContentHash,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub order: Id,
    pub starter: Id,
    pub target: MachineId,
    pub grant_ref: Id,
    pub projection_hash: ContentHash,
    pub pin: ContentHash,
    pub input: File,
    pub maximum_secs: u64,
    pub expires_ms: u64,
}
impl Intent {
    pub fn signing_bytes(&self) -> Result<Vec<u8>, Error> {
        bytes(&("oneiron/job-intent/v2", self))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Fence {
    None,
    InProgram,
    Container,
    MicroVM,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub intent: Intent,
    #[serde(deserialize_with = "signature")]
    pub starter_signature: Signature,
    pub attempt: u32,
    pub base: ContentHash,
    pub payload: ContentHash,
    pub contract: ContentHash,
    pub proof_digest: ContentHash,
    pub policy_rev: u64,
    pub hold_ref: ContentHash,
    pub fence_floor: Fence,
    pub selected: Fence,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub inputs_root: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    #[serde(deserialize_with = "signed_submit")]
    pub signed_submit: SignedSubmit,
    pub plan: Plan,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseCore {
    pub key: Id,
    pub job_hash: ContentHash,
    pub target: MachineId,
    pub generation: u64,
    pub endpoint_epoch: u64,
    pub fence: u64,
    pub hold_ref: ContentHash,
    pub issued_ms: u64,
    pub expires_ms: u64,
}
impl LeaseCore {
    pub fn signing_bytes(&self) -> Result<Vec<u8>, Error> {
        bytes(&("oneiron/job-lease/v2", self))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub core: LeaseCore,
    #[serde(deserialize_with = "signature")]
    pub signature: Signature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expected {
    Held,
    Running,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Graceful,
    Force,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Body {
    Open {
        binding_id: Id,
        client_nonce: [u8; 32],
        channel_transcript_proof: ContentHash,
    },
    Bind {
        binding_id: Id,
        session_binding: ContentHash,
        owner_checkpoint: ContentHash,
    },
    Reserve(Box<Job>),
    Stage {
        key: Id,
        fence: u64,
        #[serde(deserialize_with = "input")]
        data: Vec<u8>,
    },
    Submit(Box<Job>, Lease),
    Find {
        key: Id,
    },
    Stop {
        key: Id,
        fence: u64,
        expected: Expected,
        mode: Mode,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub header: Header,
    pub body: Body,
    #[serde(deserialize_with = "signature")]
    pub peer_signature: Signature,
}

fn canonical<'a, T: Deserialize<'a> + Serialize>(payload: &'a [u8]) -> Result<T, Error> {
    if !(1..=MAX_FRAME).contains(&payload.len()) {
        return Err(Error::InvalidSubmit);
    }
    let (value, tail) =
        postcard::take_from_bytes::<T>(payload).map_err(|_| Error::InvalidSubmit)?;
    if !tail.is_empty() || bytes(&value)? != payload {
        return Err(Error::InvalidSubmit);
    }
    Ok(value)
}

pub fn request_bytes(header: &Header, body: &Body) -> Result<Vec<u8>, Error> {
    bytes(&("oneiron/job-request/v2", header, body))
}
impl Request {
    pub fn decode(payload: &[u8]) -> Result<Self, Error> {
        let request: Self = canonical(payload)?;
        if request.header.v != 2 {
            return Err(Error::InvalidSubmit);
        }
        let route = request.header.protocol.as_str();
        let ok = match request.body {
            Body::Open { .. } | Body::Bind { .. } => {
                matches!(route, PROTOCOL_JOB | PROTOCOL_JOB_STATUS)
            }
            Body::Reserve(_) | Body::Stage { .. } | Body::Submit(..) => route == PROTOCOL_JOB,
            Body::Find { .. } | Body::Stop { .. } => route == PROTOCOL_JOB_STATUS,
        };
        if !ok {
            return Err(Error::WrongProtocol);
        }
        Ok(request)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub machine: MachineId,
    pub epoch: u64,
    pub boot: Id,
    pub seq: u64,
    pub prev_hash: ContentHash,
    pub event_hash: ContentHash,
    pub closed_watermark: u64,
}

// In this profile outputs has zero or one element. Those two count
// encodings are exactly Option's tags. Reject anything else before allocating.
fn signed_receipt<'de, D: Deserializer<'de>>(de: D) -> Result<SignedReceipt, D::Error> {
    let (
        submit,
        seq,
        boot_id,
        boot_interval_ms,
        cause,
        scope,
        release,
        outputs,
        occupied_secs,
        Sig(signature),
    ) = <(
        Submit,
        u64,
        Id,
        (u64, u64),
        Option<&str>,
        &str,
        bool,
        Option<ContentHash>,
        u64,
        Sig,
    )>::deserialize(de)?;
    check_device::<D::Error>(&submit)?;
    if scope.len() > 255 || cause.is_some_and(|s| s.len() > 255) {
        return Err(D::Error::custom("length_overflow"));
    }
    Ok(SignedReceipt {
        receipt: Receipt {
            submit,
            seq,
            boot_id,
            boot_interval_ms,
            cause: cause.map(str::to_owned),
            scope: scope.to_owned(),
            release,
            outputs: outputs.into_iter().collect(),
            occupied_secs,
        },
        signature,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub job_hash: ContentHash,
    pub lease_hash: ContentHash,
    #[serde(deserialize_with = "signed_receipt")]
    pub signed_receipt: SignedReceipt,
    pub started: bool,
    pub measured_ms: u64,
    pub output: Option<File>,
    pub selected: Fence,
    pub proof_digest: ContentHash,
    pub release_evidence: ContentHash,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub event: Event,
    pub event_head: Head,
    #[serde(deserialize_with = "signature")]
    pub signature: Signature,
    #[serde(deserialize_with = "output")]
    pub output: Vec<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    StaleGeneration,
    StaleFence,
    GrantNotLive,
    Expired,
    Replay,
    NoScope,
    AboveCeiling,
    InputMismatch,
    Conflict,
    NotReserved,
    AttemptUnconfirmed,
    HistoryLost,
    Busy,
}

// Exactly one nonce, with the vector count (not a bare array on the wire).
mod singleton {
    use super::*;
    pub fn serialize<S: serde::Serializer>(nonce: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        (1u64, nonce).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[u8; 32], D::Error> {
        let (count, nonce) = <(u64, [u8; 32])>::deserialize(de)?;
        if count != 1 {
            return Err(D::Error::custom("length_overflow"));
        }
        Ok(nonce)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Challenge {
        binding_id: Id,
        driver_nonce: [u8; 32],
        session_binding: ContentHash,
    },
    Ready {
        binding_id: Id,
        session_binding: ContentHash,
        #[serde(with = "singleton")]
        operation_nonce: [u8; 32],
    },
    Held(Lease),
    Staged(ContentHash),
    Status {
        state: Expected,
        fence: u64,
    },
    Closed(Box<Evidence>),
    Refused(Refusal),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub request_hash: ContentHash,
    pub header_hash: ContentHash,
    pub result: Outcome,
    pub head: Head,
    #[serde(deserialize_with = "signature")]
    pub machine_signature: Signature,
}
impl Response {
    pub fn decode(payload: &[u8]) -> Result<Self, Error> {
        canonical(payload).map_err(|_| Error::InvalidReceipt)
    }
    pub fn signing_bytes(&self) -> Result<Vec<u8>, Error> {
        bytes(&(
            "oneiron/job-response/v2",
            self.request_hash,
            self.header_hash,
            &self.result,
            &self.head,
        ))
    }
}
