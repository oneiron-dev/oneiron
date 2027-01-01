//! The host supplies the current MACHINE roster judgement on each `Mesh::follow`.
//! Bindings identify endpoints but never grant access.

use crate::identity::{BindingFault, EndpointBinding};
use crate::words;
use core_machine::MachineId;
use core_secret::PublicKey;
use iroh::EndpointId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

/// Maximum unpinned (inbound `alpn::BIND`) machines allowed to wait concurrently for host judgement.
const MAX_WAITING_STRANGERS: usize = 64;
/// Maximum unpinned machines kept in memory after being refused (LRU-evicted; not re-judged every tick).
const MAX_REFUSED_STRANGERS: usize = 64;

/// Why an offered binding was not accepted into the roster desk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OfferFault {
    Binding(BindingFault),
    /// Too many unpinned strangers are already waiting for judgement.
    DeskFull,
}

impl From<BindingFault> for OfferFault {
    fn from(fault: BindingFault) -> OfferFault {
        OfferFault::Binding(fault)
    }
}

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
    /// True once this machine has ever been admitted in this process; preserved across endpoint rotations so
    /// moving `Admitted -> Waiting` before removal cannot bypass MA-2 sticky revocation.
    ever_admitted: bool,
    /// Added locally via `add_peer` (ticketed peer), rather than learned solely from an unauthenticated `BIND`.
    pinned: bool,
    /// Monotonic counter for evicting the oldest unpinned refused strangers.
    touched: u64,
}

impl Bound {
    fn was_admitted(&self) -> bool {
        self.ever_admitted || matches!(self.standing, Standing::Judged(Judgement::Admitted(_)))
    }

    fn refused_stranger(&self) -> bool {
        !self.pinned && matches!(self.standing, Standing::Judged(Judgement::Refused(_)))
    }
}

#[derive(Default)]
struct Desk {
    machine_of: BTreeMap<EndpointId, MachineId>,
    bound: BTreeMap<MachineId, Bound>,
    revision: u64,
    touch_seq: u64,
}

impl Desk {
    fn binding(&self, endpoint: &EndpointId) -> Option<(MachineId, &Standing)> {
        let &machine = self.machine_of.get(endpoint)?;
        let bound = self
            .bound
            .get(&machine)
            .expect("an endpoint's machine is bound");
        Some((machine, &bound.standing))
    }

    fn next_touch(&mut self) -> u64 {
        self.touch_seq = self.touch_seq.saturating_add(1);
        self.touch_seq
    }
    fn waiting_unpinned(&self) -> usize {
        self.bound
            .values()
            .filter(|b| !b.pinned && b.standing == Standing::Waiting)
            .count()
    }
    fn evict_excess_refused(&mut self) {
        let mut refused: Vec<(u64, MachineId)> = self
            .bound
            .iter()
            .filter(|(_, b)| b.refused_stranger())
            .map(|(m, b)| (b.touched, *m))
            .collect();
        if refused.len() <= MAX_REFUSED_STRANGERS {
            return;
        }
        refused.sort_unstable_by_key(|(touched, _)| *touched);
        let drop_count = refused.len() - MAX_REFUSED_STRANGERS;
        for (_, machine) in refused.into_iter().take(drop_count) {
            if let Some(old) = self.bound.remove(&machine) {
                self.machine_of.remove(&old.endpoint);
            }
        }
    }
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
    /// Takes in a binding whose signature checks; `pinned` is true for locally added peer tickets and false for
    /// inbound `alpn::BIND` presentations. A revoked machine's standing is never overwritten (MA-2), an endpoint
    /// already bound to a different machine is never clobbered, and unpinned waiting strangers are capped.
    pub(crate) fn offer(
        &self,
        binding: &EndpointBinding,
        pinned: bool,
    ) -> Result<(MachineId, bool), OfferFault> {
        let endpoint = binding.check()?;
        let machine = binding.machine;
        let mut desk = self.desk();
        let touch = desk.next_touch();
        let full = !pinned && desk.waiting_unpinned() >= MAX_WAITING_STRANGERS;
        if let Some(held) = desk.bound.get_mut(&machine) {
            // MA-2 survives both re-presentation and endpoint rotation.
            if matches!(held.standing, Standing::Revoked(_)) {
                held.pinned |= pinned;
                return Ok((machine, false));
            }
            if held.key == binding.key && held.endpoint == endpoint {
                let recheck = held.refused_stranger();
                if recheck && full {
                    return Err(OfferFault::DeskFull);
                }
                held.ever_admitted = held.was_admitted();
                held.pinned |= pinned;
                held.touched = touch;
                if recheck {
                    held.standing = Standing::Waiting;
                }
                return Ok((machine, recheck));
            }
        }

        let previous = desk.bound.get(&machine);
        if desk
            .machine_of
            .get(&endpoint)
            .is_some_and(|&owner| owner != machine || previous.is_none())
        {
            return Err(OfferFault::Binding(BindingFault::NotAnEndpoint));
        }
        // Rotating an unpinned waiting peer consumes no additional waiting slot.
        let pinned = pinned || previous.is_some_and(|held| held.pinned);
        if full && !pinned && !previous.is_some_and(|held| held.standing == Standing::Waiting) {
            return Err(OfferFault::DeskFull);
        }
        let next = Bound {
            key: binding.key,
            endpoint,
            standing: Standing::Waiting,
            ever_admitted: previous.is_some_and(Bound::was_admitted),
            pinned,
            touched: touch,
        };
        if let Some(previous) = desk.bound.insert(machine, next) {
            desk.machine_of.remove(&previous.endpoint);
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
    fn admits(machine: MachineId, standing: &Standing, alpn: &[u8]) -> Result<MachineId, String> {
        match standing {
            Standing::Judged(Judgement::Admitted(protocols)) if protocols.contains(alpn) => {
                Ok(machine)
            }
            Standing::Judged(Judgement::Admitted(_)) => Err(words::PROTOCOL_NOT_GRANTED.into()),
            Standing::Judged(Judgement::Refused(word)) => Err(word.clone()),
            Standing::Revoked(_) => Err(words::MACHINE_REVOKED.into()),
            Standing::Waiting => Err(words::AWAITING_JUDGEMENT.into()),
        }
    }
    pub(crate) fn admits_endpoint(
        &self,
        endpoint: &EndpointId,
        alpn: &[u8],
    ) -> Result<MachineId, String> {
        let desk = self.desk();
        let (machine, standing) = desk.binding(endpoint).ok_or(words::ENDPOINT_UNKNOWN)?;
        Self::admits(machine, standing, alpn)
    }

    /// A BIND presentation requires at least one granted protocol. All other
    /// dials require their specific protocol, just as incoming streams do.
    pub(crate) fn allows_dial(
        &self,
        endpoint: &EndpointId,
        alpn: &[u8],
    ) -> Result<MachineId, (Option<MachineId>, String)> {
        let desk = self.desk();
        let Some((machine, standing)) = desk.binding(endpoint) else {
            return Err((None, words::ENDPOINT_UNKNOWN.into()));
        };
        if alpn == crate::alpn::BIND
            && let Standing::Judged(Judgement::Admitted(protocols)) = standing
            && !protocols.is_empty()
        {
            return Ok(machine);
        }
        Self::admits(machine, standing, alpn).map_err(|word| (Some(machine), word))
    }

    /// Whether the machine is admitted to the protocol now (single lock acquisition).
    pub(crate) fn admits_machine(&self, machine: MachineId, alpn: &[u8]) -> Result<(), String> {
        let desk = self.desk();
        let Some(bound) = desk.bound.get(&machine) else {
            return Err(words::NO_ROUTE.into());
        };
        Self::admits(machine, &bound.standing, alpn).map(drop)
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
    /// Judges every active bound machine with the host's judge; the machines that were admitted and are not now
    /// (revoked: cut by the caller) are given back. Unpinned refused strangers are not re-judged on every tick
    /// (they are re-checked if they present again) and are LRU-evicted past [`MAX_REFUSED_STRANGERS`].
    pub(crate) fn follow(
        &self,
        judge: &mut dyn FnMut(MachineId, &PublicKey) -> Judgement,
    ) -> Vec<MachineId> {
        let mut lost = Vec::new();
        let revision = {
            let mut desk = self.desk();
            let mut judged_any = false;
            for (machine, bound) in desk.bound.iter_mut() {
                if matches!(bound.standing, Standing::Revoked(_)) || bound.refused_stranger() {
                    continue;
                }
                judged_any = true;
                let now = judge(*machine, &bound.key);
                let was_admitted = bound.was_admitted();
                bound.standing = match now {
                    Judgement::Refused(word) if was_admitted => {
                        lost.push(*machine);
                        Standing::Revoked(word)
                    }
                    Judgement::Admitted(protocols) => {
                        bound.ever_admitted = true;
                        Standing::Judged(Judgement::Admitted(protocols))
                    }
                    judged => Standing::Judged(judged),
                };
            }
            desk.evict_excess_refused();
            if judged_any {
                desk.revision = desk.revision.saturating_add(1);
            }
            desk.revision
        };
        self.changed.send_replace(revision);
        lost
    }
    /// Waits until the machine is no longer waiting for a judgement, until `deadline`.
    pub(crate) async fn judged_until(
        &self,
        machine: MachineId,
        deadline: tokio::time::Instant,
    ) -> Standing {
        let mut changes = self.changed.subscribe();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alpn;
    use crate::identity::TransportIdentity;
    use core_replica::path::{PURPOSE_TRANSPORT_BINDING, transport_binding_message};
    use core_secret::Keystore;
    use iroh::SecretKey;

    fn fresh_binding() -> (core_secret::PurposeSigner, EndpointBinding) {
        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let signer = ks.signer_for(&handle, PURPOSE_TRANSPORT_BINDING).unwrap();
        let id = TransportIdentity::of_machine(&signer).unwrap();
        (signer, id.binding().clone())
    }

    #[test]
    fn revoked_machine_cannot_reset_standing_with_a_fresh_endpoint_binding() {
        let desk = RosterDesk::new();
        let (signer, binding1) = fresh_binding();
        let machine = binding1.machine;
        assert_eq!(desk.offer(&binding1, false), Ok((machine, true)));

        let replica = BTreeSet::from([alpn::REPLICA.to_vec()]);
        assert!(
            desk.follow(&mut |_, _| Judgement::Admitted(replica.clone()))
                .is_empty()
        );
        assert!(desk.admits_machine(machine, alpn::REPLICA).is_ok());

        // Revoke the machine.
        assert_eq!(
            desk.follow(&mut |_, _| Judgement::Refused("machine.removed".into())),
            vec![machine]
        );
        assert_eq!(
            desk.admits_machine(machine, alpn::REPLICA),
            Err(words::MACHINE_REVOKED.into())
        );

        // The revoked machine signs a brand-new endpoint id using its own machine key and offers it.
        let alt_secret = SecretKey::from_bytes(&[42u8; 32]);
        let alt_endpoint = *alt_secret.public().as_bytes();
        let alt_sig = signer.sign(&transport_binding_message(machine, &alt_endpoint));
        let binding2 = EndpointBinding {
            machine,
            key: signer.public(),
            endpoint: alt_endpoint,
            signature: alt_sig,
        };
        assert!(binding2.check().is_ok());

        assert_eq!(desk.offer(&binding2, false), Ok((machine, false)));
        assert!(
            matches!(desk.standing(machine), Some(Standing::Revoked(_))),
            "MA-2: revocation must remain sticky"
        );
        assert!(
            desk.machine_of(&alt_secret.public()).is_none(),
            "revoked machine must not bind a new endpoint"
        );
        assert_eq!(
            desk.admits_machine(machine, alpn::REPLICA),
            Err(words::MACHINE_REVOKED.into())
        );
    }

    #[test]
    fn admitted_machine_remains_revocable_after_repeated_endpoint_rotations() {
        let desk = RosterDesk::new();
        let (signer, binding1) = fresh_binding();
        let machine = binding1.machine;
        assert_eq!(desk.offer(&binding1, false), Ok((machine, true)));

        let replica = BTreeSet::from([alpn::REPLICA.to_vec()]);
        assert!(
            desk.follow(&mut |_, _| Judgement::Admitted(replica.clone()))
                .is_empty()
        );
        assert!(desk.admits_machine(machine, alpn::REPLICA).is_ok());

        // Rotate endpoint twice before the host judges again (Admitted -> Waiting -> Waiting).
        for seed in [51u8, 52u8] {
            let alt_secret = SecretKey::from_bytes(&[seed; 32]);
            let alt_endpoint = *alt_secret.public().as_bytes();
            let rotated = EndpointBinding {
                machine,
                key: signer.public(),
                endpoint: alt_endpoint,
                signature: signer.sign(&transport_binding_message(machine, &alt_endpoint)),
            };
            assert_eq!(desk.offer(&rotated, false), Ok((machine, true)));
            assert_eq!(desk.standing(machine), Some(Standing::Waiting));
        }

        // Removing the machine now must still revoke it (MA-2) and report it in `lost`.
        assert_eq!(
            desk.follow(&mut |_, _| Judgement::Refused("machine.removed".into())),
            vec![machine]
        );
        assert_eq!(
            desk.standing(machine),
            Some(Standing::Revoked("machine.removed".into()))
        );
        assert_eq!(
            desk.admits_machine(machine, alpn::REPLICA),
            Err(words::MACHINE_REVOKED.into())
        );

        // A third rotated endpoint and a later Admitted judgement cannot clear MA-2 revocation.
        let alt3_secret = SecretKey::from_bytes(&[53u8; 32]);
        let alt3_endpoint = *alt3_secret.public().as_bytes();
        let rotated3 = EndpointBinding {
            machine,
            key: signer.public(),
            endpoint: alt3_endpoint,
            signature: signer.sign(&transport_binding_message(machine, &alt3_endpoint)),
        };
        assert_eq!(desk.offer(&rotated3, false), Ok((machine, false)));
        assert!(desk.machine_of(&alt3_secret.public()).is_none());
        assert!(
            desk.follow(&mut |_, _| Judgement::Admitted(replica.clone()))
                .is_empty()
        );
        assert!(matches!(desk.standing(machine), Some(Standing::Revoked(_))));
    }

    #[test]
    fn unpinned_strangers_are_bounded_and_not_rejudged_every_tick() {
        let desk = RosterDesk::new();
        for _ in 0..MAX_WAITING_STRANGERS {
            let (_, b) = fresh_binding();
            assert!(desk.offer(&b, false).is_ok());
        }
        let (_, overflow) = fresh_binding();
        assert_eq!(desk.offer(&overflow, false), Err(OfferFault::DeskFull));

        let mut judge_calls = 0usize;
        desk.follow(&mut |_, _| {
            judge_calls += 1;
            Judgement::Refused("machine.unknown_machine".into())
        });
        assert_eq!(judge_calls, MAX_WAITING_STRANGERS);

        // Next tick does NOT re-judge the refused unpinned strangers.
        judge_calls = 0;
        desk.follow(&mut |_, _| {
            judge_calls += 1;
            Judgement::Refused("machine.unknown_machine".into())
        });
        assert_eq!(judge_calls, 0);

        // Another wave of strangers evicts older refused ones so memory remains strictly capped.
        for _ in 0..MAX_WAITING_STRANGERS {
            let (_, b) = fresh_binding();
            assert!(desk.offer(&b, false).is_ok());
        }
        desk.follow(&mut |_, _| Judgement::Refused("machine.unknown_machine".into()));
        let locked = desk.desk();
        assert!(locked.bound.len() <= MAX_REFUSED_STRANGERS);
        assert_eq!(locked.bound.len(), locked.machine_of.len());
    }

    #[test]
    fn outbound_dial_authorization_fails_closed_on_unknown_waiting_refused_and_revoked_peers() {
        let desk = RosterDesk::new();
        let (_, binding) = fresh_binding();
        let machine = binding.machine;
        let endpoint = binding.check().unwrap();

        assert_eq!(
            desk.allows_dial(&endpoint, alpn::BIND),
            Err((None, words::ENDPOINT_UNKNOWN.into()))
        );
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::REPLICA),
            Err((None, words::ENDPOINT_UNKNOWN.into()))
        );

        assert_eq!(desk.offer(&binding, true), Ok((machine, true)));
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::BIND),
            Err((Some(machine), words::AWAITING_JUDGEMENT.into()))
        );
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::REPLICA),
            Err((Some(machine), words::AWAITING_JUDGEMENT.into()))
        );

        desk.follow(&mut |_, _| Judgement::Refused("machine.unknown_machine".into()));
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::BIND),
            Err((Some(machine), "machine.unknown_machine".into()))
        );
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::REPLICA),
            Err((Some(machine), "machine.unknown_machine".into()))
        );

        let other_only = BTreeSet::from([b"oneiron/other/1".to_vec()]);
        desk.follow(&mut |_, _| Judgement::Admitted(other_only.clone()));
        assert_eq!(desk.allows_dial(&endpoint, alpn::BIND), Ok(machine));
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::REPLICA),
            Err((Some(machine), words::PROTOCOL_NOT_GRANTED.into()))
        );

        let replica = BTreeSet::from([alpn::REPLICA.to_vec()]);
        desk.follow(&mut |_, _| Judgement::Admitted(replica.clone()));
        assert_eq!(desk.allows_dial(&endpoint, alpn::BIND), Ok(machine));
        assert_eq!(desk.allows_dial(&endpoint, alpn::REPLICA), Ok(machine));

        assert_eq!(
            desk.follow(&mut |_, _| Judgement::Refused("machine.removed".into())),
            vec![machine]
        );
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::BIND),
            Err((Some(machine), words::MACHINE_REVOKED.into()))
        );
        assert_eq!(
            desk.allows_dial(&endpoint, alpn::REPLICA),
            Err((Some(machine), words::MACHINE_REVOKED.into()))
        );
    }
}
