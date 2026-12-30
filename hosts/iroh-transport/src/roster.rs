//! The roster desk: the machines this mesh knows a binding of, and the host's judgement of each against the vault's
//! live `MACHINE` roster and its grants. The mesh never judges a machine itself: it asks, and admits nothing that
//! was not judged in (fail closed). The host hands its judge at every turn of its loop ([`crate::Mesh::follow`]);
//! a machine that falls out is cut there.

use crate::identity::{BindingFault, EndpointBinding};
use crate::words;
use core_machine::MachineId;
use core_secret::PublicKey;
use iroh::EndpointId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::watch;

/// The host's word on one machine: admitted with the protocols (ALPNs) its grants carry, or refused with a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judgement {
    Admitted(BTreeSet<Vec<u8>>),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Bound, not judged yet.
    Waiting,
    Judged(Judgement),
    /// Admitted once, then judged out: never admitted again in this process (a removed machine never pairs again,
    /// MA-2), and its connections were cut.
    Revoked(String),
}

struct Bound {
    key: PublicKey,
    endpoint: EndpointId,
    standing: Standing,
}

#[derive(Default)]
struct Desk {
    machine_of: BTreeMap<EndpointId, MachineId>,
    bound: BTreeMap<MachineId, Bound>,
    revision: u64,
}

pub(crate) struct RosterDesk {
    desk: Mutex<Desk>,
    changed: watch::Sender<u64>,
}

impl RosterDesk {
    pub(crate) fn new() -> RosterDesk {
        RosterDesk {
            desk: Mutex::new(Desk::default()),
            changed: watch::channel(0).0,
        }
    }
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Takes in a binding whose signature checks; the machine waits for the host's judgement unless it was judged
    /// with that same binding before. `true` when the desk did not hold it.
    pub(crate) fn offer(
        &self,
        binding: &EndpointBinding,
    ) -> Result<(MachineId, bool), BindingFault> {
        let endpoint = binding.check()?;
        let machine = binding.machine;
        let mut desk = self.desk();
        if let Some(held) = desk.bound.get(&machine)
            && held.key == binding.key
            && held.endpoint == endpoint
        {
            return Ok((machine, false));
        }
        if let Some(old) = desk.bound.insert(
            machine,
            Bound {
                key: binding.key,
                endpoint,
                standing: Standing::Waiting,
            },
        ) {
            desk.machine_of.remove(&old.endpoint);
        }
        desk.machine_of.insert(endpoint, machine);
        Ok((machine, true))
    }
    pub(crate) fn machine_of(&self, endpoint: &EndpointId) -> Option<MachineId> {
        self.desk().machine_of.get(endpoint).copied()
    }
    pub(crate) fn endpoint_of(&self, machine: MachineId) -> Option<EndpointId> {
        self.desk().bound.get(&machine).map(|b| b.endpoint)
    }
    /// Whether the endpoint may open `alpn`: the machine it is bound to, or the word of the refusal.
    pub(crate) fn admits(&self, endpoint: &EndpointId, alpn: &[u8]) -> Result<MachineId, String> {
        let desk = self.desk();
        let Some(machine) = desk.machine_of.get(endpoint).copied() else {
            return Err(words::ENDPOINT_UNKNOWN.into());
        };
        let bound = desk
            .bound
            .get(&machine)
            .expect("an endpoint's machine is bound");
        match &bound.standing {
            Standing::Judged(Judgement::Admitted(protocols)) if protocols.contains(alpn) => {
                Ok(machine)
            }
            Standing::Judged(Judgement::Admitted(_)) => Err(words::PROTOCOL_NOT_GRANTED.into()),
            Standing::Judged(Judgement::Refused(word)) => Err(word.clone()),
            Standing::Revoked(_) => Err(words::MACHINE_REVOKED.into()),
            Standing::Waiting => Err(words::AWAITING_JUDGEMENT.into()),
        }
    }
    /// Whether the machine is admitted to the protocol now.
    pub(crate) fn admits_machine(&self, machine: MachineId, alpn: &[u8]) -> Result<(), String> {
        let endpoint = self
            .endpoint_of(machine)
            .ok_or_else(|| words::NO_ROUTE.to_string())?;
        self.admits(&endpoint, alpn).map(|_| ())
    }
    pub(crate) fn standing(&self, machine: MachineId) -> Option<Standing> {
        self.desk().bound.get(&machine).map(|b| b.standing.clone())
    }
    /// Whether some bound machine waits for a judgement.
    pub(crate) fn any_waiting(&self) -> bool {
        self.desk()
            .bound
            .values()
            .any(|b| b.standing == Standing::Waiting)
    }
    /// Judges every bound machine again with the host's judge; the machines that were admitted and are not now
    /// (revoked: cut by the caller) are given back.
    pub(crate) fn follow(
        &self,
        judge: &mut dyn FnMut(MachineId, &PublicKey) -> Judgement,
    ) -> Vec<MachineId> {
        let mut lost = Vec::new();
        let revision = {
            let mut desk = self.desk();
            for (machine, bound) in desk.bound.iter_mut() {
                if let Standing::Revoked(_) = bound.standing {
                    continue;
                }
                let now = judge(*machine, &bound.key);
                let was_admitted =
                    matches!(bound.standing, Standing::Judged(Judgement::Admitted(_)));
                bound.standing = match now {
                    Judgement::Refused(word) if was_admitted => {
                        lost.push(*machine);
                        Standing::Revoked(word)
                    }
                    judged => Standing::Judged(judged),
                };
            }
            desk.revision += 1;
            desk.revision
        };
        self.changed.send_replace(revision);
        lost
    }
    /// Waits until the machine is no longer waiting for a judgement, at most `wait`.
    pub(crate) async fn judged(&self, machine: MachineId, wait: Duration) -> Standing {
        let mut changes = self.changed.subscribe();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            match self.standing(machine) {
                Some(Standing::Waiting) => {}
                Some(standing) => return standing,
                None => {
                    return Standing::Judged(Judgement::Refused(words::ENDPOINT_UNKNOWN.into()));
                }
            }
            if tokio::time::timeout_at(deadline, changes.changed())
                .await
                .is_err()
            {
                return Standing::Waiting;
            }
        }
    }
}
