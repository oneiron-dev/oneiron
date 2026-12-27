//! Authenticated two-protocol job transport and issuer/node boundary over proved machine keys.
//!
//! Enforces ARCH-0084 §7.1, §7.2, §7.7, §8.5, and §8.7:
//! - Every peer identity is bound strictly to its proved `PublicKey` / `MachineId` from the live
//!   paired authority; self-asserted `describe` fields are never trusted.
//! - New work admission (`PROTOCOL_JOB`) and key status/stop/fetch (`PROTOCOL_JOB_STATUS`) are
//!   strictly separated protocol rights.
//! - Submits (`SUBMIT_DOMAIN`) and receipts (`RECEIPT_DOMAIN`) carry domain-separated Ed25519
//!   signatures over the full tuple, monotonic sequence numbers, boot identity, end cause, and
//!   declared output hashes.
//! - After startup or restore on a new generation, the issuer fails closed until every paired node
//!   answers `Keys`, every live orphan is stopped and confirmed, and orphan seconds are recorded
//!   once per key against its submit generation.

pub mod cpu;
pub mod v2;
#[cfg(test)]
mod admission_tests;
#[cfg(test)]
mod vectors;

use crate::outside::job_journal::Resource;
use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_secret::{KeyHandle, Keystore, PublicKey, PurposeSigner, Signature};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The last synchronous transport operation, not admission or enqueue. The
/// caller holds the original permit across any wait, not a second epoch token.
pub(super) fn present<T>(
    permit: &core_gate::effect::SendPermit,
    order: Id,
    write: impl FnOnce() -> T,
) -> Result<T, core_base::register::Refusal> {
    let stale = || {
        core_base::register::Refusal::new(
            crate::pool::booking::FENCED,
            "Home or executor no longer holds the dispatch slot",
        )
    };
    if permit.binding().slot != order {
        return Err(stale());
    }
    permit.present(write).ok_or_else(stale)
}

pub const PROTOCOL_JOB: &str = "oneiron/job/1";
pub const PROTOCOL_JOB_STATUS: &str = "oneiron/job-status/1";
pub const SUBMIT_DOMAIN: &str = "oneiron/job-submit/v1";
pub const RECEIPT_DOMAIN: &str = "oneiron/job-receipt/v1";

const SUBMIT_PURPOSE: Purpose = Purpose::new("host.paired_job.submit");
const RECEIPT_PURPOSE: Purpose = Purpose::new("host.paired_job.receipt");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Protocol {
    Job,
    JobStatus,
}

impl Protocol {
    fn parse(name: &str) -> Option<Self> {
        match name {
            PROTOCOL_JOB => Some(Self::Job),
            PROTOCOL_JOB_STATUS => Some(Self::JobStatus),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unauthorized,
    ProtocolRevoked,
    WrongProtocol,
    InvalidSubmit,
    Expired,
    WrongMachine,
    WrongResource,
    StaleGeneration,
    InvalidSignature,
    DeviceBusy,
    Conflict,
    NotFound,
    StillLive,
    AlreadyEnded,
    NotReconciled,
    NodeUnreachable,
    StaleIssuer,
    InvalidReceipt,
    StaleSequence,
    OrphanNotConfirmed,
    UnexpectedAnswer,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Error {}

/// A peer identity proved by its key against live [`Authority`]. Structurally ignores `describe`.
#[derive(Clone, Copy, Debug)]
struct ProvedMachine {
    machine: MachineId,
    key: PublicKey,
}

#[derive(Clone, Debug)]
struct PairedMachine {
    key: PublicKey,
    is_node: bool,
    protocols: BTreeSet<Protocol>,
}

/// Live machine pairing, protocol rights, and authoritative issuer/generation state.
#[derive(Clone, Debug)]
pub struct Authority {
    issuer: MachineId,
    generation: u64,
    machines: BTreeMap<MachineId, PairedMachine>,
}

impl Authority {
    pub fn new(issuer: MachineId, generation: u64) -> Authority {
        Authority {
            issuer,
            generation,
            machines: BTreeMap::new(),
        }
    }

    pub fn pair(&mut self, key: PublicKey) -> MachineId {
        self.pair_with(key, false)
    }

    pub fn pair_node(&mut self, key: PublicKey) -> MachineId {
        self.pair_with(key, true)
    }

    pub fn grant(&mut self, machine: MachineId, protocol: &str) {
        let Some(proto) = Protocol::parse(protocol) else {
            return;
        };
        if let Some(entry) = self.machines.get_mut(&machine) {
            entry.protocols.insert(proto);
        }
    }

    pub fn revoke(&mut self, machine: MachineId, protocol: &str) {
        let Some(proto) = Protocol::parse(protocol) else {
            return;
        };
        if let Some(entry) = self.machines.get_mut(&machine) {
            entry.protocols.remove(&proto);
        }
    }

    pub fn remove(&mut self, machine: MachineId) {
        self.machines.remove(&machine);
    }

    pub fn set_issuer(&mut self, issuer: MachineId, generation: u64) {
        self.issuer = issuer;
        self.generation = generation;
    }

    fn pair_with(&mut self, key: PublicKey, is_node: bool) -> MachineId {
        let machine = MachineId::of_key(&key);
        let both = BTreeSet::from([Protocol::Job, Protocol::JobStatus]);
        match self.machines.get_mut(&machine) {
            Some(entry) => {
                entry.key = key;
                entry.is_node = entry.is_node || is_node;
                entry.protocols = both;
            }
            None => {
                self.machines.insert(
                    machine,
                    PairedMachine {
                        key,
                        is_node,
                        protocols: both,
                    },
                );
            }
        }
        machine
    }

    fn verify_standing(&self, machine: MachineId, key: &PublicKey) -> Result<(), Error> {
        let entry = self.machines.get(&machine).ok_or(Error::Unauthorized)?;
        if entry.key != *key {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }

    fn check_right(
        &self,
        machine: MachineId,
        key: &PublicKey,
        protocol: Protocol,
    ) -> Result<(), Error> {
        let entry = self.machines.get(&machine).ok_or(Error::Unauthorized)?;
        if entry.key != *key {
            return Err(Error::Unauthorized);
        }
        if !entry.protocols.contains(&protocol) {
            return Err(Error::ProtocolRevoked);
        }
        Ok(())
    }

    fn authenticate_peer(&self, peer: &Peer, protocol: Protocol) -> Result<ProvedMachine, Error> {
        let machine = MachineId::of_key(&peer.proved);
        self.check_right(machine, &peer.proved, protocol)?;
        Ok(ProvedMachine {
            machine,
            key: peer.proved,
        })
    }

    fn paired_nodes(&self) -> Vec<(MachineId, PublicKey)> {
        self.machines
            .iter()
            .filter(|(_, entry)| entry.is_node)
            .map(|(machine, entry)| (*machine, entry.key))
            .collect()
    }
}

/// Transport peer presentation: `proved` is cryptographically verified; `describe` is untrusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub proved: PublicKey,
    pub describe: MachineId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submit {
    pub issuer: MachineId,
    pub generation: u64,
    pub key: Id,
    pub order: Id,
    pub pin: ContentHash,
    pub starter: Id,
    pub machine: MachineId,
    pub resource: Resource,
    pub maximum_secs: u64,
    pub issued_at_ms: u64,
    pub not_after_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedSubmit {
    pub submit: Submit,
    pub signature: Signature,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub submit: Submit,
    pub seq: u64,
    pub boot_id: Id,
    pub boot_interval_ms: (u64, u64),
    pub cause: Option<String>,
    pub scope: String,
    pub release: bool,
    pub outputs: Vec<ContentHash>,
    pub occupied_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedReceipt {
    pub receipt: Receipt,
    pub signature: Signature,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Node,
    Availability,
    Reserve(SignedSubmit),
    Release { key: Id },
    Submit(SignedSubmit),
    Find { key: Id },
    Status { key: Id },
    Signal { key: Id },
    Stop { key: Id },
    Keys,
    Fetch { key: Id },
    Ack { key: Id },
}

impl Request {
    fn protocol(&self) -> Protocol {
        match self {
            Self::Node
            | Self::Availability
            | Self::Reserve(_)
            | Self::Release { .. }
            | Self::Submit(_) => Protocol::Job,
            Self::Find { .. }
            | Self::Status { .. }
            | Self::Signal { .. }
            | Self::Stop { .. }
            | Self::Keys
            | Self::Fetch { .. }
            | Self::Ack { .. } => Protocol::JobStatus,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Node {
        machine: MachineId,
        boot_id: Id,
        devices: Vec<String>,
    },
    Availability {
        free_devices: Vec<String>,
    },
    Reserved,
    Released,
    Receipt(SignedReceipt),
    Keys(Vec<SignedReceipt>),
    Outputs(Vec<Vec<u8>>),
    Signaled,
    Acked,
}

fn submit_bytes(submit: &Submit) -> Option<Vec<u8>> {
    postcard::to_allocvec(&(SUBMIT_DOMAIN, submit)).ok()
}

fn receipt_bytes(receipt: &Receipt) -> Option<Vec<u8>> {
    postcard::to_allocvec(&(RECEIPT_DOMAIN, receipt)).ok()
}

pub fn sign_submit(submit: &Submit, keys: &Keystore, key: &KeyHandle) -> Option<SignedSubmit> {
    let bytes = submit_bytes(submit)?;
    let signature = keys.sign(key, SUBMIT_PURPOSE, &bytes)?;
    Some(SignedSubmit {
        submit: submit.clone(),
        signature,
    })
}

pub fn sign_receipt(receipt: &Receipt, keys: &Keystore, key: &KeyHandle) -> Option<SignedReceipt> {
    let bytes = receipt_bytes(receipt)?;
    let signature = keys.sign(key, RECEIPT_PURPOSE, &bytes)?;
    Some(SignedReceipt {
        receipt: receipt.clone(),
        signature,
    })
}

fn verify_submit(key: &PublicKey, signed: &SignedSubmit) -> bool {
    let Some(bytes) = submit_bytes(&signed.submit) else {
        return false;
    };
    core_secret::verify(key, SUBMIT_PURPOSE, &bytes, &signed.signature)
}

fn verify_receipt(key: &PublicKey, signed: &SignedReceipt) -> bool {
    let Some(bytes) = receipt_bytes(&signed.receipt) else {
        return false;
    };
    core_secret::verify(key, RECEIPT_PURPOSE, &bytes, &signed.signature)
}

fn check_window(submit: &Submit, now_ms: u64) -> Result<(), Error> {
    if submit.issued_at_ms > submit.not_after_ms
        || now_ms < submit.issued_at_ms
        || now_ms > submit.not_after_ms
    {
        return Err(Error::Expired);
    }
    Ok(())
}

fn elapsed_live_secs(started_at_ms: u64, now_ms: u64) -> u64 {
    now_ms.saturating_sub(started_at_ms).div_ceil(1000)
}

fn elapsed_end_secs(started_at_ms: u64, now_ms: u64) -> u64 {
    now_ms.saturating_sub(started_at_ms).div_ceil(1000).max(1)
}

#[derive(Debug)]
struct Reservation {
    submit: Submit,
}

#[derive(Debug)]
enum JobState {
    Live,
    Ended { outputs: Vec<Vec<u8>>, acked: bool },
}

#[derive(Debug)]
struct JobEntry {
    submit: Submit,
    scope: String,
    started_at_ms: u64,
    occupied_secs: u64,
    state: JobState,
    latest_receipt: SignedReceipt,
}

impl JobEntry {
    fn is_live(&self) -> bool {
        matches!(self.state, JobState::Live)
    }
}

#[derive(Debug)]
pub struct Node {
    signer: PurposeSigner,
    public: PublicKey,
    machine: MachineId,
    boot_id: Id,
    devices: BTreeSet<String>,
    next_seq: u64,
    highest_generation: u64,
    reservations: BTreeMap<Id, Reservation>,
    jobs: BTreeMap<Id, JobEntry>,
}

impl Node {
    pub fn new(keys: &Keystore, key: &KeyHandle, boot_id: Id, devices: Vec<String>) -> Node {
        let signer = keys
            .signer_for(key, RECEIPT_PURPOSE)
            .expect("node signing key must be kept in keystore");
        let public = signer.public();
        let machine = MachineId::of_key(&public);
        Node {
            signer,
            public,
            machine,
            boot_id,
            devices: devices.into_iter().collect(),
            next_seq: 1,
            highest_generation: 0,
            reservations: BTreeMap::new(),
            jobs: BTreeMap::new(),
        }
    }

    pub fn serve(
        &mut self,
        auth: &Authority,
        peer: &Peer,
        protocol: &str,
        request: Request,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        let proto = Protocol::parse(protocol).ok_or(Error::WrongProtocol)?;
        if request.protocol() != proto {
            return Err(Error::WrongProtocol);
        }
        let caller = auth.authenticate_peer(peer, proto)?;
        auth.check_right(self.machine, &self.public, proto)?;
        self.highest_generation = self.highest_generation.max(auth.generation);
        match proto {
            Protocol::Job => self.serve_job(auth, caller, request, now_ms),
            Protocol::JobStatus => self.serve_status(caller, request, now_ms),
        }
    }

    pub fn finish(
        &mut self,
        key: Id,
        cause: &str,
        outputs: Vec<Vec<u8>>,
        now_ms: u64,
    ) -> Result<SignedReceipt, Error> {
        let (submit, scope, started_at_ms, occupied_secs) = {
            let job = self.jobs.get(&key).ok_or(Error::NotFound)?;
            if !job.is_live() {
                return Err(Error::AlreadyEnded);
            }
            let occupied = job
                .occupied_secs
                .max(elapsed_end_secs(job.started_at_ms, now_ms));
            (
                job.submit.clone(),
                job.scope.clone(),
                job.started_at_ms,
                occupied,
            )
        };
        let hashes: Vec<ContentHash> = outputs.iter().map(|b| ContentHash::of(b)).collect();
        let receipt = self.sign_new_receipt(
            submit,
            scope,
            (started_at_ms, now_ms.max(started_at_ms)),
            Some(cause.to_owned()),
            true,
            hashes,
            occupied_secs,
        )?;
        let job = self.jobs.get_mut(&key).ok_or(Error::NotFound)?;
        job.occupied_secs = occupied_secs;
        job.state = JobState::Ended {
            outputs,
            acked: false,
        };
        job.latest_receipt = receipt.clone();
        Ok(receipt)
    }

    fn serve_job(
        &mut self,
        auth: &Authority,
        caller: ProvedMachine,
        request: Request,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        match request {
            Request::Node => Ok(Answer::Node {
                machine: self.machine,
                boot_id: self.boot_id,
                devices: self.devices.iter().cloned().collect(),
            }),
            Request::Availability => Ok(Answer::Availability {
                free_devices: self.free_devices(now_ms),
            }),
            Request::Reserve(signed) => self.handle_reserve(auth, caller, signed, now_ms),
            Request::Release { key } => self.handle_release(caller, key),
            Request::Submit(signed) => {
                let start = || self.handle_submit(auth, caller, signed, now_ms);
                match core_gate::effect::SendPermit::current() {
                    Some(permit) => permit.present(start).ok_or(Error::StaleIssuer)?,
                    None => start(), // Receiving end of an independently signed peer message.
                }
            }
            _ => Err(Error::WrongProtocol),
        }
    }

    fn serve_status(
        &mut self,
        caller: ProvedMachine,
        request: Request,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        match request {
            Request::Find { key } => Ok(Answer::Receipt(
                self.owned_job(key, caller)?.latest_receipt.clone(),
            )),
            Request::Status { key } => self.handle_status(caller, key, now_ms),
            Request::Signal { key } => self.handle_signal(caller, key),
            Request::Stop { key } => self.handle_stop(caller, key, now_ms),
            Request::Keys => Ok(Answer::Keys(self.issuer_keys(caller.machine))),
            Request::Fetch { key } => self.handle_fetch(caller, key),
            Request::Ack { key } => self.handle_ack(caller, key),
            _ => Err(Error::WrongProtocol),
        }
    }

    fn validate_submit(
        &self,
        auth: &Authority,
        caller: ProvedMachine,
        signed: &SignedSubmit,
        now_ms: u64,
    ) -> Result<String, Error> {
        self.validate_signed(auth, caller, signed, now_ms)?;
        self.offered_device(&signed.submit.resource)
    }

    // Common identity and signature checks only. The old device path stays
    // device-only; a bare SignedSubmit cannot authorize CPU work.
    fn validate_signed(
        &self,
        auth: &Authority,
        caller: ProvedMachine,
        signed: &SignedSubmit,
        now_ms: u64,
    ) -> Result<(), Error> {
        let submit = &signed.submit;
        if submit.issuer != auth.issuer || caller.machine != auth.issuer {
            return Err(Error::StaleIssuer);
        }
        if submit.generation != auth.generation || submit.generation < self.highest_generation {
            return Err(Error::StaleGeneration);
        }
        if !verify_submit(&caller.key, signed) {
            return Err(Error::InvalidSignature);
        }
        if submit.machine != self.machine {
            return Err(Error::WrongMachine);
        }
        check_window(submit, now_ms)
    }

    fn offered_device(&self, resource: &Resource) -> Result<String, Error> {
        match resource {
            Resource::WholeDevice(dev) if !dev.is_empty() && self.devices.contains(dev) => {
                Ok(dev.clone())
            }
            _ => Err(Error::WrongResource),
        }
    }

    fn device_busy(&self, dev: &str, exclude_key: Option<Id>, now_ms: u64) -> bool {
        let target = Resource::WholeDevice(dev.to_owned());
        self.reservations.iter().any(|(k, res)| {
            Some(*k) != exclude_key
                && now_ms <= res.submit.not_after_ms
                && res.submit.resource == target
        }) || self.jobs.iter().any(|(k, job)| {
            Some(*k) != exclude_key && job.is_live() && job.submit.resource == target
        })
    }

    fn free_devices(&self, now_ms: u64) -> Vec<String> {
        self.devices
            .iter()
            .filter(|dev| !self.device_busy(dev, None, now_ms))
            .cloned()
            .collect()
    }

    fn handle_reserve(
        &mut self,
        auth: &Authority,
        caller: ProvedMachine,
        signed: SignedSubmit,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        let dev = self.validate_submit(auth, caller, &signed, now_ms)?;
        let key = signed.submit.key;
        if let Some(job) = self.jobs.get(&key) {
            return check_existing_job(job, &signed.submit).map(|()| Answer::Reserved);
        }
        if let Some(res) = self.reservations.get(&key) {
            return if res.submit == signed.submit {
                Ok(Answer::Reserved)
            } else {
                Err(Error::Conflict)
            };
        }
        if self.device_busy(&dev, Some(key), now_ms) {
            return Err(Error::DeviceBusy);
        }
        self.reservations.insert(
            key,
            Reservation {
                submit: signed.submit,
            },
        );
        Ok(Answer::Reserved)
    }

    fn handle_release(&mut self, caller: ProvedMachine, key: Id) -> Result<Answer, Error> {
        let res = self.reservations.get(&key).ok_or(Error::NotFound)?;
        if res.submit.issuer != caller.machine {
            return Err(Error::Unauthorized);
        }
        self.reservations.remove(&key);
        Ok(Answer::Released)
    }

    fn handle_submit(
        &mut self,
        auth: &Authority,
        caller: ProvedMachine,
        signed: SignedSubmit,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        let dev = self.validate_submit(auth, caller, &signed, now_ms)?;
        let key = signed.submit.key;
        if let Some(job) = self.jobs.get(&key) {
            check_existing_job(job, &signed.submit)?;
            return Ok(Answer::Receipt(job.latest_receipt.clone()));
        }
        if let Some(res) = self.reservations.get(&key)
            && res.submit != signed.submit
        {
            return Err(Error::Conflict);
        }
        if self.device_busy(&dev, Some(key), now_ms) {
            return Err(Error::DeviceBusy);
        }
        self.reservations.remove(&key);
        let scope = format!("oneiron-job-{}", key.to_hex());
        let receipt = self.sign_new_receipt(
            signed.submit.clone(),
            scope.clone(),
            (now_ms, now_ms),
            None,
            false,
            Vec::new(),
            0,
        )?;
        self.jobs.insert(
            key,
            JobEntry {
                submit: signed.submit,
                scope,
                started_at_ms: now_ms,
                occupied_secs: 0,
                state: JobState::Live,
                latest_receipt: receipt.clone(),
            },
        );
        Ok(Answer::Receipt(receipt))
    }

    fn owned_job(&self, key: Id, caller: ProvedMachine) -> Result<&JobEntry, Error> {
        let job = self.jobs.get(&key).ok_or(Error::NotFound)?;
        if job.submit.issuer != caller.machine {
            return Err(Error::Unauthorized);
        }
        Ok(job)
    }

    fn owned_job_mut(&mut self, key: Id, caller: ProvedMachine) -> Result<&mut JobEntry, Error> {
        let job = self.jobs.get_mut(&key).ok_or(Error::NotFound)?;
        if job.submit.issuer != caller.machine {
            return Err(Error::Unauthorized);
        }
        Ok(job)
    }

    fn handle_status(
        &mut self,
        caller: ProvedMachine,
        key: Id,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        let (submit, scope, started_at_ms, occupied_secs) = {
            let job = self.owned_job(key, caller)?;
            if !job.is_live() {
                return Ok(Answer::Receipt(job.latest_receipt.clone()));
            }
            let occupied = job
                .occupied_secs
                .max(elapsed_live_secs(job.started_at_ms, now_ms));
            (
                job.submit.clone(),
                job.scope.clone(),
                job.started_at_ms,
                occupied,
            )
        };
        let receipt = self.sign_new_receipt(
            submit,
            scope,
            (started_at_ms, now_ms.max(started_at_ms)),
            None,
            false,
            Vec::new(),
            occupied_secs,
        )?;
        let job = self.owned_job_mut(key, caller)?;
        job.occupied_secs = occupied_secs;
        job.latest_receipt = receipt.clone();
        Ok(Answer::Receipt(receipt))
    }

    fn handle_signal(&self, caller: ProvedMachine, key: Id) -> Result<Answer, Error> {
        let job = self.owned_job(key, caller)?;
        if !job.is_live() {
            return Err(Error::AlreadyEnded);
        }
        Ok(Answer::Signaled)
    }

    fn handle_stop(
        &mut self,
        caller: ProvedMachine,
        key: Id,
        now_ms: u64,
    ) -> Result<Answer, Error> {
        let (submit, scope, started_at_ms, occupied_secs) = {
            let job = self.owned_job(key, caller)?;
            if !job.is_live() {
                return Ok(Answer::Receipt(job.latest_receipt.clone()));
            }
            let occupied = job
                .occupied_secs
                .max(elapsed_end_secs(job.started_at_ms, now_ms));
            (
                job.submit.clone(),
                job.scope.clone(),
                job.started_at_ms,
                occupied,
            )
        };
        let receipt = self.sign_new_receipt(
            submit,
            scope,
            (started_at_ms, now_ms.max(started_at_ms)),
            Some("stopped".to_owned()),
            true,
            Vec::new(),
            occupied_secs,
        )?;
        let job = self.owned_job_mut(key, caller)?;
        job.occupied_secs = occupied_secs;
        job.state = JobState::Ended {
            outputs: Vec::new(),
            acked: false,
        };
        job.latest_receipt = receipt.clone();
        Ok(Answer::Receipt(receipt))
    }

    fn issuer_keys(&self, issuer: MachineId) -> Vec<SignedReceipt> {
        self.jobs
            .values()
            .filter(|job| job.submit.issuer == issuer)
            .map(|job| job.latest_receipt.clone())
            .collect()
    }

    fn handle_fetch(&self, caller: ProvedMachine, key: Id) -> Result<Answer, Error> {
        let job = self.owned_job(key, caller)?;
        match &job.state {
            JobState::Live => Err(Error::StillLive),
            JobState::Ended { outputs, .. } => Ok(Answer::Outputs(outputs.clone())),
        }
    }

    fn handle_ack(&mut self, caller: ProvedMachine, key: Id) -> Result<Answer, Error> {
        let job = self.owned_job_mut(key, caller)?;
        match &mut job.state {
            JobState::Live => Err(Error::StillLive),
            JobState::Ended { acked, .. } => {
                *acked = true;
                Ok(Answer::Acked)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sign_new_receipt(
        &mut self,
        submit: Submit,
        scope: String,
        boot_interval_ms: (u64, u64),
        cause: Option<String>,
        release: bool,
        outputs: Vec<ContentHash>,
        occupied_secs: u64,
    ) -> Result<SignedReceipt, Error> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.checked_add(1).ok_or(Error::InvalidReceipt)?;
        let receipt = Receipt {
            submit,
            seq,
            boot_id: self.boot_id,
            boot_interval_ms,
            cause,
            scope,
            release,
            outputs,
            occupied_secs,
        };
        let bytes = receipt_bytes(&receipt).ok_or(Error::InvalidReceipt)?;
        let signature = self.signer.sign(&bytes);
        Ok(SignedReceipt { receipt, signature })
    }
}

fn check_existing_job(job: &JobEntry, submit: &Submit) -> Result<(), Error> {
    if job.submit != *submit {
        return Err(Error::Conflict);
    }
    if !job.is_live() {
        return Err(Error::AlreadyEnded);
    }
    Ok(())
}

fn verify_node_receipt(
    node_machine: MachineId,
    node_key: &PublicKey,
    issuer_machine: MachineId,
    signed: &SignedReceipt,
) -> Result<(), Error> {
    let receipt = &signed.receipt;
    if receipt.seq == 0 {
        return Err(Error::StaleSequence);
    }
    if receipt.submit.machine != node_machine || receipt.submit.issuer != issuer_machine {
        return Err(Error::InvalidReceipt);
    }
    if !verify_receipt(node_key, signed) {
        return Err(Error::InvalidSignature);
    }
    Ok(())
}

#[derive(Debug)]
pub struct Issuer {
    signer: PurposeSigner,
    public: PublicKey,
    machine: MachineId,
    generation: u64,
    reconciled: bool,
    known: BTreeMap<Id, Submit>,
    last_seq: BTreeMap<Id, u64>,
    confirmed: BTreeSet<Id>,
    orphans: BTreeSet<Id>,
    orphan_recorded: BTreeSet<Id>,
    orphan_secs_by_gen: BTreeMap<u64, u64>,
}

impl Issuer {
    pub fn new(keys: &Keystore, key: &KeyHandle, generation: u64, known: Vec<Submit>) -> Issuer {
        let signer = keys
            .signer_for(key, SUBMIT_PURPOSE)
            .expect("issuer signing key must be kept in keystore");
        let public = signer.public();
        let machine = MachineId::of_key(&public);
        let known_map = known.into_iter().map(|s| (s.key, s)).collect();
        Issuer {
            signer,
            public,
            machine,
            generation,
            reconciled: false,
            known: known_map,
            last_seq: BTreeMap::new(),
            confirmed: BTreeSet::new(),
            orphans: BTreeSet::new(),
            orphan_recorded: BTreeSet::new(),
            orphan_secs_by_gen: BTreeMap::new(),
        }
    }

    pub fn reconcile(
        &mut self,
        auth: &Authority,
        nodes: &mut [Node],
        now_ms: u64,
    ) -> Result<(), Error> {
        self.reconciled = false;
        if self.machine != auth.issuer || self.generation != auth.generation {
            return Err(Error::StaleIssuer);
        }
        auth.check_right(self.machine, &self.public, Protocol::JobStatus)?;
        let issuer_peer = Peer {
            proved: self.public,
            describe: self.machine,
        };
        for (node_machine, node_key) in auth.paired_nodes() {
            let node = nodes
                .iter_mut()
                .find(|n| n.machine == node_machine)
                .ok_or(Error::NodeUnreachable)?;
            self.reconcile_node(auth, node, node_machine, node_key, &issuer_peer, now_ms)?;
        }
        self.reconciled = true;
        Ok(())
    }

    pub fn issue(
        &mut self,
        auth: &Authority,
        submit: Submit,
        now_ms: u64,
    ) -> Result<SignedSubmit, Error> {
        if !self.reconciled {
            return Err(Error::NotReconciled);
        }
        if self.machine != auth.issuer || self.generation != auth.generation {
            return Err(Error::StaleIssuer);
        }
        auth.verify_standing(self.machine, &self.public)?;
        if submit.issuer != self.machine || submit.generation != self.generation {
            return Err(Error::InvalidSubmit);
        }
        check_window(&submit, now_ms)?;
        self.check_known_slot(&submit)?;
        let bytes = submit_bytes(&submit).ok_or(Error::InvalidSubmit)?;
        let signature = self.signer.sign(&bytes);
        self.known.insert(submit.key, submit.clone());
        Ok(SignedSubmit { submit, signature })
    }

    pub fn accept(
        &mut self,
        auth: &Authority,
        peer: &Peer,
        receipt: &SignedReceipt,
    ) -> Result<(), Error> {
        let sender = auth.authenticate_peer(peer, Protocol::JobStatus)?;
        auth.check_right(self.machine, &self.public, Protocol::JobStatus)?;
        verify_node_receipt(sender.machine, &sender.key, self.machine, receipt)?;
        let key = receipt.receipt.submit.key;
        let expected = self.known.get(&key).ok_or(Error::NotFound)?;
        if receipt.receipt.submit != *expected {
            return Err(Error::InvalidReceipt);
        }
        if self.confirmed.contains(&key) {
            return Err(Error::AlreadyEnded);
        }
        if self
            .last_seq
            .get(&key)
            .is_some_and(|&prev| receipt.receipt.seq <= prev)
        {
            return Err(Error::StaleSequence);
        }
        self.last_seq.insert(key, receipt.receipt.seq);
        if receipt.receipt.cause.is_some() {
            self.confirmed.insert(key);
        }
        Ok(())
    }

    pub fn is_orphan(&self, key: Id) -> bool {
        self.orphans.contains(&key)
    }

    pub fn orphan_secs(&self, generation: u64) -> u64 {
        self.orphan_secs_by_gen
            .get(&generation)
            .copied()
            .unwrap_or(0)
    }

    pub fn unconfirmed(&self) -> Vec<Id> {
        self.known
            .keys()
            .filter(|key| !self.confirmed.contains(*key))
            .copied()
            .collect()
    }

    fn check_known_slot(&self, submit: &Submit) -> Result<(), Error> {
        if let Some(existing) = self.known.get(&submit.key) {
            if self.confirmed.contains(&submit.key) {
                return Err(Error::AlreadyEnded);
            }
            if existing != submit {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }

    fn reconcile_node(
        &mut self,
        auth: &Authority,
        node: &mut Node,
        node_machine: MachineId,
        node_key: PublicKey,
        issuer_peer: &Peer,
        now_ms: u64,
    ) -> Result<(), Error> {
        let answer = node.serve(
            auth,
            issuer_peer,
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            now_ms,
        )?;
        let Answer::Keys(receipts) = answer else {
            return Err(Error::UnexpectedAnswer);
        };
        for receipt in receipts {
            self.reconcile_receipt(
                auth,
                node,
                node_machine,
                &node_key,
                issuer_peer,
                receipt,
                now_ms,
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn reconcile_receipt(
        &mut self,
        auth: &Authority,
        node: &mut Node,
        node_machine: MachineId,
        node_key: &PublicKey,
        issuer_peer: &Peer,
        signed: SignedReceipt,
        now_ms: u64,
    ) -> Result<(), Error> {
        verify_node_receipt(node_machine, node_key, self.machine, &signed)?;
        let key = signed.receipt.submit.key;
        if let Some(expected) = self.known.get(&key) {
            if signed.receipt.submit != *expected {
                return Err(Error::InvalidReceipt);
            }
            self.advance_seq(key, signed.receipt.seq);
            if signed.receipt.cause.is_some() {
                self.confirmed.insert(key);
            }
            return Ok(());
        }
        self.orphans.insert(key);
        if signed.receipt.cause.is_none() {
            return self.stop_orphan(
                auth,
                node,
                node_machine,
                node_key,
                issuer_peer,
                &signed,
                now_ms,
            );
        }
        self.advance_seq(key, signed.receipt.seq);
        self.record_orphan_secs(
            key,
            signed.receipt.submit.generation,
            signed.receipt.occupied_secs,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn stop_orphan(
        &mut self,
        auth: &Authority,
        node: &mut Node,
        node_machine: MachineId,
        node_key: &PublicKey,
        issuer_peer: &Peer,
        live: &SignedReceipt,
        now_ms: u64,
    ) -> Result<(), Error> {
        let key = live.receipt.submit.key;
        let stop_answer = node.serve(
            auth,
            issuer_peer,
            PROTOCOL_JOB_STATUS,
            Request::Stop { key },
            now_ms,
        )?;
        let Answer::Receipt(end) = stop_answer else {
            return Err(Error::UnexpectedAnswer);
        };
        verify_node_receipt(node_machine, node_key, self.machine, &end)?;
        if end.receipt.submit != live.receipt.submit
            || end.receipt.seq <= live.receipt.seq
            || end.receipt.cause.is_none()
        {
            return Err(Error::OrphanNotConfirmed);
        }
        self.advance_seq(key, end.receipt.seq);
        self.record_orphan_secs(
            key,
            end.receipt.submit.generation,
            end.receipt.occupied_secs,
        );
        Ok(())
    }

    fn advance_seq(&mut self, key: Id, seq: u64) {
        let next = self.last_seq.get(&key).copied().unwrap_or(0).max(seq);
        self.last_seq.insert(key, next);
    }

    fn record_orphan_secs(&mut self, key: Id, generation: u64, occupied_secs: u64) {
        self.orphans.insert(key);
        if self.orphan_recorded.insert(key) {
            let entry = self.orphan_secs_by_gen.entry(generation).or_insert(0);
            *entry = entry.saturating_add(occupied_secs);
        }
    }
}
