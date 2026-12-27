//! Narrow CPU admission, not execution. The peer supplies only a signed v2 payload.
//! The Gate supplies local policy, a bound operation channel and a locked journal.
//! No legacy device reservation, initial live receipt, or automatic dispatch.

use super::v2::{self, Body, Fence, Header, Job, Lease, LeaseCore, Request, digest};
use super::{
    Authority, ContentHash, Error, Id, MachineId, Node, Peer, Protocol, ProvedMachine, PublicKey,
    PurposeSigner, Resource,
};
use serde::{Deserialize, Serialize};

/// Verified projection and current qualification, read locally under the writer lock.
/// Not deserializable from a peer. The template fixes one task, one CPU, no network,
/// input/output names and ABI; the caller must resolve the pin before constructing it.
pub struct Grant {
    pub tenant: Id,
    pub issuer: MachineId,
    pub target: MachineId,
    pub generation: u64,
    pub endpoint_epoch: u64,
    pub grant_ref: Id,
    pub projection_hash: ContentHash,
    pub starter: Id,
    pub starter_key: PublicKey,
    pub policy_rev: u64,
    pub pin: ContentHash,
    pub base: ContentHash,
    pub payload: ContentHash,
    pub contract: ContentHash,
    pub proof_digest: ContentHash,
    pub fence_floor: Fence,
    pub selected: Fence,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub max_input: u64,
    pub max_secs: u64,
    pub expires_ms: u64,
    pub enabled: bool,
}

/// One operation only. Never fill these fields from the request itself.
pub struct Access<'a> {
    pub grant: &'a Grant,
    pub session: [u8; 32],
    pub challenge: [u8; 32],
    pub valid_until_ms: u64,
    pub lease_signer: &'a PurposeSigner,
}

/// One slot. Expiry alone never clears a hold; only terminal evidence may
/// return it to Idle, preserving the fence and the journal's used-key set.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    Idle {
        last_fence: u64,
    },
    Held {
        job: Box<Job>,
        lease: Lease,
        staged: Option<Vec<u8>>,
    },
    Running {
        job: Box<Job>,
        lease: Lease,
        data: Vec<u8>,
        cutoff_ms: u64,
    },
}

/// Exclusive transaction at the durable boundary. There is deliberately no
/// default/in-memory production journal. `commit` must recheck the writer,
/// grant, budget, proof, clock and stop state, consume the pending channel
/// nonce and fresh request ID, reject retired keys, and persist the transition
/// atomically before success. Denials consume the channel too; the adapter
/// owns closing it and recording refusals. No launch on ambiguous commit.
pub trait Journal {
    fn slot(&self) -> &Slot;
    fn commit(&mut self, header: &Header, now_ms: u64, next: Slot) -> Result<(), Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Held(Lease),
    Staged(ContentHash),
    Running { key: Id, fence: u64, cutoff_ms: u64 },
}

impl Node {
    /// Process one authenticated Reserve, Stage or Submit. The transport has
    /// already checked EOF and the session binding. A caller still needs the
    /// last-send permit, qualified scope and durable close path before effects.
    pub fn admit_cpu(
        &mut self,
        auth: &Authority,
        peer: &Peer,
        payload: &[u8],
        access: Access<'_>,
        journal: &mut impl Journal,
        now_ms: u64,
    ) -> Result<Admission, Error> {
        let Request {
            header: h,
            body,
            peer_signature,
        } = Request::decode(payload)?;
        if !matches!(
            body,
            Body::Reserve(_) | Body::Stage { .. } | Body::Submit(..)
        ) {
            return Err(Error::WrongProtocol);
        }
        let caller = auth.authenticate_peer(peer, Protocol::Job)?;
        auth.check_right(caller.machine, &caller.key, Protocol::JobStatus)?;
        for route in [Protocol::Job, Protocol::JobStatus] {
            auth.check_right(self.machine, &self.public, route)?;
        }
        let g = access.grant;
        if caller.machine != auth.issuer || h.issuer != auth.issuer || h.issuer != g.issuer {
            return Err(Error::StaleIssuer);
        }
        if h.target != self.machine || h.target != g.target || !auth.machines[&self.machine].is_node
        {
            return Err(Error::WrongMachine);
        }
        self.highest_generation = self.highest_generation.max(auth.generation);
        if h.generation != auth.generation
            || h.generation != self.highest_generation
            || h.generation != g.generation
            || h.endpoint_epoch != g.endpoint_epoch
        {
            return Err(Error::StaleGeneration);
        }
        if !g.enabled
            || h.tenant != g.tenant
            || h.grant_ref != g.grant_ref
            || h.projection_hash != g.projection_hash
            || h.session == [0; 32]
            || h.session != access.session
            || h.challenge32 == [0; 32]
            || h.challenge32 != access.challenge
            || access.lease_signer.purpose() != v2::LEASE
            || access.lease_signer.public() != self.public
        {
            return Err(Error::Unauthorized);
        }
        if now_ms >= access.valid_until_ms
            || h.expires_ms <= now_ms
            || h.expires_ms - now_ms > 30_000
            || h.expires_ms > g.expires_ms
        {
            return Err(Error::Expired);
        }
        if !core_secret::verify(
            &caller.key,
            v2::REQUEST,
            &v2::request_bytes(&h, &body)?,
            &peer_signature,
        ) {
            return Err(Error::InvalidSignature);
        }
        let slot = journal.slot();
        let (next, answer) = match body {
            Body::Reserve(job) => {
                self.check_cpu_job(auth, caller, g, &job, now_ms)?;
                let submit = &job.signed_submit.submit;
                let last_fence = match slot {
                    Slot::Idle { last_fence } => last_fence,
                    Slot::Held { job, .. } | Slot::Running { job, .. } => {
                        return Err(if job.signed_submit.submit.key == submit.key {
                            Error::Conflict
                        } else {
                            Error::DeviceBusy
                        });
                    }
                };
                let core = LeaseCore {
                    key: submit.key,
                    job_hash: digest(&job)?,
                    target: self.machine,
                    generation: h.generation,
                    endpoint_epoch: h.endpoint_epoch,
                    fence: last_fence.checked_add(1).ok_or(Error::Conflict)?,
                    hold_ref: job.plan.hold_ref,
                    issued_ms: now_ms,
                    expires_ms: submit.not_after_ms,
                };
                let signature = access.lease_signer.sign(&core.signing_bytes()?);
                let lease = Lease { core, signature };
                (
                    Slot::Held {
                        job,
                        lease: lease.clone(),
                        staged: None,
                    },
                    Admission::Held(lease),
                )
            }
            Body::Stage { key, fence, data } => {
                let Slot::Held { job, lease, staged } = slot else {
                    return Err(Error::NotFound);
                };
                if staged.is_some() || key != lease.core.key || fence != lease.core.fence {
                    return Err(Error::Conflict);
                }
                self.check_cpu_job(auth, caller, g, job, now_ms)?;
                self.check_lease(lease, job, &h, &data, now_ms)?;
                (
                    Slot::Held {
                        job: job.clone(),
                        lease: lease.clone(),
                        staged: Some(data),
                    },
                    Admission::Staged(job.plan.inputs_root),
                )
            }
            Body::Submit(job, lease) => {
                let Slot::Held {
                    job: held,
                    lease: issued,
                    staged: Some(data),
                } = slot
                else {
                    return Err(Error::NotFound);
                };
                // Structural equality is byte equality after canonical decode.
                if &job != held || &lease != issued {
                    return Err(Error::Conflict);
                }
                self.check_cpu_job(auth, caller, g, &job, now_ms)?;
                self.check_lease(&lease, &job, &h, data, now_ms)?;
                let secs = job.plan.intent.maximum_secs;
                let cutoff_ms = now_ms + (lease.core.expires_ms - now_ms).min(secs * 1000);
                let answer = Admission::Running {
                    key: lease.core.key,
                    fence: lease.core.fence,
                    cutoff_ms,
                };
                (
                    Slot::Running {
                        job,
                        lease,
                        data: data.clone(),
                        cutoff_ms,
                    },
                    answer,
                )
            }
            _ => return Err(Error::WrongProtocol),
        };
        journal.commit(&h, now_ms, next)?;
        Ok(answer)
    }

    fn check_cpu_job(
        &self,
        auth: &Authority,
        caller: ProvedMachine,
        g: &Grant,
        job: &Job,
        now: u64,
    ) -> Result<(), Error> {
        self.validate_signed(auth, caller, &job.signed_submit, now)?;
        let s = &job.signed_submit.submit;
        let p = &job.plan;
        let i = &p.intent;
        if s.resource != Resource::Cpu
            || !(1..=60).contains(&s.maximum_secs)
            || s.maximum_secs > g.max_secs
            || !(32..=128).contains(&p.memory_mib)
            || p.memory_mib != g.memory_mib
            || p.disk_mib != 1
            || p.disk_mib != g.disk_mib
            || i.input.length > g.max_input.min(v2::MAX_INPUT as u64)
            || p.selected == Fence::None
            || p.selected < p.fence_floor
        {
            return Err(Error::WrongResource);
        }
        if now >= s.not_after_ms
            || s.not_after_ms > i.expires_ms
            || i.expires_ms > g.expires_ms
            || s.not_after_ms - s.issued_at_ms < s.maximum_secs * 1000
        {
            return Err(Error::Expired);
        }
        if i.target != s.machine
            || i.starter != g.starter
            || i.grant_ref != g.grant_ref
            || i.projection_hash != g.projection_hash
            || i.pin != g.pin
            || p.policy_rev != g.policy_rev
            || p.base != g.base
            || p.payload != g.payload
            || p.contract != g.contract
            || p.proof_digest != g.proof_digest
            || p.fence_floor != g.fence_floor
            || p.selected != g.selected
        {
            return Err(Error::Unauthorized);
        }
        if s.order != i.order
            || s.starter != i.starter
            || s.pin != i.pin
            || s.maximum_secs != i.maximum_secs
            || !(1..=4).contains(&p.attempt)
            || s.key != v2::attempt_key(s.order, p.attempt)
            || p.inputs_root != digest(&std::slice::from_ref(&i.input))?
            || p.hold_ref != digest(&(i.projection_hash, s.key, s.maximum_secs))?
        {
            return Err(Error::InvalidSubmit);
        }
        if self.reservations.contains_key(&s.key) || self.jobs.contains_key(&s.key) {
            return Err(Error::Conflict);
        }
        if !core_secret::verify(
            &g.starter_key,
            v2::INTENT,
            &i.signing_bytes()?,
            &p.starter_signature,
        ) {
            return Err(Error::InvalidSignature);
        }
        Ok(())
    }

    fn check_lease(
        &self,
        lease: &Lease,
        job: &Job,
        h: &Header,
        data: &[u8],
        now: u64,
    ) -> Result<(), Error> {
        let c = &lease.core;
        let s = &job.signed_submit.submit;
        if c.issued_ms < s.issued_at_ms
            || c.issued_ms > now
            || c.expires_ms != s.not_after_ms
            || c.key != s.key
            || c.fence == 0
            || c.target != self.machine
            || c.generation != h.generation
            || c.endpoint_epoch != h.endpoint_epoch
            || c.hold_ref != job.plan.hold_ref
            || c.job_hash != digest(job)?
        {
            return Err(Error::Conflict);
        }
        if !core_secret::verify(
            &self.public,
            v2::LEASE,
            &c.signing_bytes()?,
            &lease.signature,
        ) {
            return Err(Error::InvalidSignature);
        }
        let input = &job.plan.intent.input;
        if data.len() as u64 != input.length
            || ContentHash::of(data) != input.blake3
            || ring::digest::digest(&ring::digest::SHA256, data).as_ref() != input.sha256
        {
            return Err(Error::InvalidSubmit);
        }
        Ok(())
    }
}
