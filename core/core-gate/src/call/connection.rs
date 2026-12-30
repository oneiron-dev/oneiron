//! Connection key binding seam: one fresh verified key handshake suffices for successive
//! distinct host calls on a connection, without caching authorization, proof standing,
//! or act signatures. Every call re-resolves the key's live standing and judges grants
//! against the current Gate and vault state.

use super::{
    FirstProof, Turned, admit_with, as_its_caller_sees, resume_held_step, through_the_door,
    yes_holds_for,
};
use crate::Gate;
use crate::commit;
use crate::judge::{self, ProvedActor};
use crate::types::{CallAnswer, CallId, CallReq, Origin, ReadState, ReceiptId, Times};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::grant::Holder;
use core_people::Presented;
use core_rows::scope::Moment;
use core_rows::store::View;
use core_rows::time::Step;
use core_secret::PublicKey;
use core_vault::VaultId;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A caller key proved once by a fresh challenge handshake against one open Gate.
///
/// Bound to the verified [`PublicKey`], the exact vault/machine/open identity of the Gate
/// that verified the handshake, and the holder the key spoke for at handshake time (checked
/// on each call solely to prevent an actor switch if the key is later remapped). Holds no
/// cached proof strength, owner grade, authorization, Grant, or signing handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundKey {
    key: PublicKey,
    vault: Option<VaultId>,
    machine: Id,
    boot: Id,
    bound_holder: Holder,
    handshake: (core_people::Challenge, Presented),
}

impl BoundKey {
    /// The verified public key bound to this connection.
    pub fn key(&self) -> PublicKey {
        self.key
    }

    /// Evaluation identity key for deduplicating read-only subscription evaluations at a single
    /// commit. Captures every field that influences authorization, disconnection, or output.
    pub fn eval_identity(&self) -> (PublicKey, Option<Id>, Id, Id, Holder, bool) {
        (
            self.key,
            self.vault.map(|v| v.0),
            self.machine,
            self.boot,
            self.bound_holder,
            matches!(self.handshake.1, Presented::SealedKey { .. }),
        )
    }

    pub(super) fn handshake(&self) -> &(core_people::Challenge, Presented) {
        &self.handshake
    }

    /// Re-resolves this bound key live against `gate` and `read`, rejecting vault/instance
    /// mismatches, revoked/unbound keys, departed persons/machines, and remapped actors.
    pub(super) fn resolve_for(
        &self,
        gate: &dyn super::Authority,
        read: &ReadState,
    ) -> Result<ProvedActor, Refusal> {
        if self.vault != read.folded.vault.vault()
            || self.machine != read.machine
            || self.boot != gate.boot()
        {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the bound key does not belong to this vault",
            ));
        }
        self.resolve_actor(read)
    }

    /// Check the same vault, machine, and open instance when no Gate is lent to the reader.
    pub(super) fn resolve_for_read(
        &self,
        read: &ReadState,
        boot: Id,
    ) -> Result<ProvedActor, Refusal> {
        if self.vault != read.folded.vault.vault()
            || self.machine != read.machine
            || self.boot != boot
        {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the bound key does not belong to this vault",
            ));
        }
        self.resolve_actor(read)
    }

    fn resolve_actor(&self, read: &ReadState) -> Result<ProvedActor, Refusal> {
        let actor = resolve_key_actor(&read.folded, &self.key)?;
        if actor.holder() != self.bound_holder {
            return Err(Refusal::new(
                core_people::words::KEY_NOT_BOUND,
                "the bound key no longer resolves to the actor it was bound for",
            ));
        }
        Ok(actor)
    }
}

/// Resolves a verified key's live standing against the folded state (machine key or person key).
fn resolve_key_actor(
    folded: &crate::folded::Folded,
    key: &PublicKey,
) -> Result<ProvedActor, Refusal> {
    if let Some(machine) = folded.machine.machine_of_key(key) {
        if !core_machine::pairing::holder_stands(&folded.machine, &Holder::machine(machine.0)) {
            return Err(Refusal::new(
                judge::words::MACHINE_NOT_STANDING,
                "the machine that signed is not in the vault",
            ));
        }
        return Ok(ProvedActor::Machine(machine));
    }
    core_people::proof::resolve_key(&folded.people, key).map(ProvedActor::Person)
}

/// Runs a host call through the normal Gate host-call wrapper (step profile, own-key
/// tracking, execution, caller receipt view filtering, and the ports that observe the
/// vault told of what the call committed).
pub(super) fn dispatch_host_call(
    gate: &mut Gate,
    req: CallReq,
    bound: Option<&BoundKey>,
    times: Times,
) -> CallAnswer {
    let before = gate.seq();
    // The step profile (row step-profile-of-notes-find-and-create): the handle the host armed
    // for this one call, taken as it enters; none when the host hands no observer, and then
    // nothing below reads the clock for it.
    let steps = gate
        .ports
        .steps
        .as_ref()
        .and_then(|observer| observer.take_armed());
    Step::Admission.begins(steps.as_ref());
    let call = req.call;
    gate.steps_now = steps.clone().map(|steps| (call, steps));
    gate.own_key.runs(call);
    // What this call reads is asked for before its answer; what was read before it is not its own.
    gate.unread_asked = gate.store.unread_so_far();
    let answer = match bound {
        Some(bound) => run_bound(gate, bound, req, times),
        None => super::run(gate, req, Origin::Host, times),
    };
    let answer = read_whole(gate, answer);
    let still_asked = matches!(
        &answer,
        CallAnswer::Refused { refusal, receipt: None }
            if refusal.word == crate::words::SIGN_THIS_FIRST
    );
    gate.own_key.ran(call, still_asked);
    gate.steps_now = None;
    Step::ReceiptView.begins(steps.as_ref());
    let seen = as_its_caller_sees(gate, answer, times);
    Step::Reply.begins(steps.as_ref());
    if gate.seq() != before {
        gate.notify_observing_ports(times);
    }
    seen
}

/// The ask before an answer: `answer` as it is when every read of the call was given; the Store's refusal in its
/// place (with the receipt of what landed, if a commit landed before the read) when a page could not be read, so
/// that "could not be read" is never answered as "no such row".
fn read_whole(gate: &mut Gate, answer: CallAnswer) -> CallAnswer {
    let Err(refusal) = crate::commit::nothing_unread(gate) else {
        return answer;
    };
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => Some(receipt),
        CallAnswer::Refused { receipt, .. } => receipt,
    };
    CallAnswer::Refused { refusal, receipt }
}

const READS_SHARDS: usize = 16;
const READS_PER_SHARD_MAX: usize = 512;

/// The plain reads an open Gate answered, which leave nothing in the store (row plain-reads-leave-no-signed-receipt).
/// The proof of a call and a handshake sign the same challenge, so the proof of a read, seen on its way, must bind no
/// connection ([`Gate::bind_key`]). A call always selects the same shard: only that shard needs to remember how late
/// a read it let go could have been asked.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadsAnswered {
    shards: Arc<[Mutex<ReadsShard>; READS_SHARDS]>,
}

#[derive(Debug, Default)]
struct ReadsShard {
    index: HashMap<CallId, Moment>,
    fifo: VecDeque<CallId>,
    let_go: Moment,
}

impl ReadsAnswered {
    /// Of a Gate opened at `opened`: every read before this open was asked no later.
    pub(crate) fn since(opened: Moment) -> ReadsAnswered {
        ReadsAnswered {
            shards: Arc::new(std::array::from_fn(|_| {
                Mutex::new(ReadsShard {
                    let_go: opened,
                    ..ReadsShard::default()
                })
            })),
        }
    }

    fn shard_index(call: &CallId) -> usize {
        (call.0.as_bytes()[0] as usize) & (READS_SHARDS - 1)
    }

    fn shard(&self, call: &CallId) -> MutexGuard<'_, ReadsShard> {
        self.shards[Self::shard_index(call)]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The plain read `call` was answered at `answered`, with nothing stored.
    /// Returns false for a call already in the shard. Recording and testing are atomic.
    pub(crate) fn keep(&self, call: CallId, answered: Moment) -> bool {
        let mut s = self.shard(&call);
        if let Some(prev) = s.index.get_mut(&call) {
            *prev = (*prev).max(answered);
            return false;
        }
        if s.fifo.len() >= READS_PER_SHARD_MAX
            && let Some(evicted_id) = s.fifo.pop_front()
            && let Some(evicted_at) = s.index.remove(&evicted_id)
        {
            s.let_go = s.let_go.max(evicted_at);
        }
        s.index.insert(call, answered);
        s.fifo.push_back(call);
        true
    }

    /// True when a plain read was asked under `call`, or may have been: it was asked at `asked`, no later than a read
    /// that is no longer in its shard.
    pub(crate) fn may_have(&self, call: &CallId, asked: Moment) -> bool {
        let s = self.shard(call);
        asked <= s.let_go || s.index.contains_key(call)
    }
}

/// True when this machine has already recorded any receipt for `call` (covers acts that keep no
/// `gate.call` row: a refused act, a read that put a row). A plain read leaves none ([`ReadsAnswered`]).
fn has_receipt_for_call(view: &dyn View, machine: &Id, call: &CallId) -> bool {
    (1u8..=9u8).any(|tag| {
        let id = ReceiptId::of(&[
            &machine.to_stored(),
            &call.0.to_stored(),
            &[tag],
            &0u32.to_le_bytes(),
        ]);
        view.get(&commit::receipt_key(&id)).is_some()
    })
}

fn run_bound(gate: &mut Gate, bound: &BoundKey, req: CallReq, times: Times) -> CallAnswer {
    let mut asked = Vec::new();
    match admit_with(
        gate,
        req,
        Origin::Host,
        FirstProof::default(),
        Some(bound),
        times,
    ) {
        Ok(flight) => through_the_door(gate, flight, times, &mut asked),
        Err(Turned {
            answer: CallAnswer::Held { held, .. },
            ..
        }) if yes_holds_for(gate, held, times) => resume_held_step(gate, held, Vec::new(), times).0,
        Err(turned) => turned.answer,
    }
}

impl Gate {
    /// Verifies one fresh key handshake (`presented` signed over [`Gate::challenge_for`]
    /// for `call` at `asked` on this Gate's vault) and returns a [`BoundKey`] bound to
    /// that key and this vault.
    ///
    /// Refuses non-key proofs, wrong signatures, mismatched/stale challenges, replayed
    /// call ids or spent nonces, invalid/unregistered keys, non-serving vaults, and wrong
    /// vaults. Never caches a pre-judged actor, proof standing, or Grant.
    pub fn bind_key(
        &self,
        call: CallId,
        presented: &Presented,
        asked: Times,
    ) -> Result<BoundKey, Refusal> {
        self.serves()?;
        let challenge = self.challenge_for(call, asked);
        let (key, purpose, message, signature) = match presented {
            Presented::Key { key, signature } => (
                key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                challenge.message(),
                signature,
            ),
            Presented::SealedKey {
                key,
                signature,
                channel_binding,
            } => (
                key,
                core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
                challenge.sealed_message(channel_binding),
                signature,
            ),
            _ => {
                return Err(Refusal::new(
                    core_people::words::BAD_PROOF,
                    "a connection binding requires a key proof",
                ));
            }
        };
        if !core_secret::verify(key, purpose, &message, signature) {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the signature over the handshake challenge does not verify",
            ));
        }
        let snapshot = self.store.snapshot();
        if snapshot
            .get(&core_grant::replay::nonce_key(key.id(), call.0))
            .is_some()
        {
            return Err(Refusal::new(
                core_grant::words::NONCE_SPENT,
                "the handshake proof nonce was already spent",
            ));
        }
        if commit::find_call(&snapshot, &call).is_some()
            || has_receipt_for_call(&snapshot, &self.machine, &call)
            || self.reads_answered.may_have(&call, asked.authority)
        {
            return Err(Refusal::new(
                crate::words::CALL_ID_REUSED,
                "the handshake call id was already used, or asked too long ago to say it was not",
            ));
        }
        let actor = resolve_key_actor(&self.folded, key)?;
        Ok(BoundKey {
            key: *key,
            vault: self.folded.vault.vault(),
            machine: self.machine,
            boot: self.boot,
            bound_holder: actor.holder(),
            handshake: (challenge, presented.clone()),
        })
    }

    /// Executes a host call on behalf of a connection's [`BoundKey`] through the normal
    /// Gate pipeline, re-resolving the key's live standing and judging all permissions
    /// against current Gate state on every call.
    pub fn call_bound(&mut self, bound: &BoundKey, req: CallReq, times: Times) -> CallAnswer {
        dispatch_host_call(self, req, Some(bound), times)
    }

    /// Whether `bound` still speaks for the caller it was bound to, on this Gate as it stands
    /// now: the resolution [`Gate::call_bound`] makes of it for every call, asked alone. The
    /// refusal is the one such a call would be answered with; a host that reads it here ends the
    /// connection. A call's own refusal does not say so: a held act told again, or an earlier
    /// refusal kept for the call, can carry the same word while the caller still stands.
    pub fn check_bound(&self, bound: &BoundKey, times: Times) -> Result<(), Refusal> {
        bound.resolve_for(self, &self.read_state(times)).map(drop)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::core_body::part_a::setting as setting_verbs;
    use crate::core_body::part_b::people as people_verbs;

    use crate::core_body::part_b::vault as vault_verbs;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::{Ports, Receipt, ReceiptEnd};
    use core_base::register::Name;

    use core_pack_api::ActInput;
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::{Moment, Place};

    use core_secret::{KeyHandle, Keystore};

    use serde::Serialize;

    pub(in crate::call) fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn place() -> Place {
        core_vault::log::log_place()
    }

    fn frame<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("test args encode"),
            ..Default::default()
        }
        .encode()
    }

    pub(in crate::call) fn open_bench() -> Gate {
        Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("isolated start A bench opens")
    }

    fn sign_challenge(
        gate: &Gate,
        ks: &Keystore,
        handle: &KeyHandle,
        call: CallId,
        asked: Times,
    ) -> Presented {
        let key = ks.public(handle).expect("public key");
        let message = gate.challenge_for(call, asked).message();
        let signature = ks
            .sign(handle, core_people::proof::PURPOSE_CALLER_PROOF, &message)
            .expect("key signs challenge");
        Presented::Key { key, signature }
    }

    fn bound_req<T: Serialize>(name: &str, verb: Name, args: &T) -> CallReq {
        CallReq {
            call: CallId::of(&[name.as_bytes()]),
            verb,
            input: frame(args),
            // Rooted vaults always reject Presented::OneMachine on Gate::call; passing it here
            // proves call_bound relies on BoundKey rather than a second handshake proof.
            presented: Presented::OneMachine,
            for_whom: None,
            place: place(),
        }
    }

    fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
        match answer {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("expected Done, got {other:?}"),
        }
    }

    fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
        match answer {
            CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
            other => panic!("expected Refused, got {other:?}"),
        }
    }

    fn owner_call<T: Serialize>(
        gate: &mut Gate,
        name: &str,
        verb: Name,
        args: &T,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[name.as_bytes()]);
        let presented = gate
            .present_signing_key(call, t)
            .expect("owner key is on this bench");
        gate.call(
            CallReq {
                call,
                verb,
                input: frame(args),
                presented,
                for_whom: None,
                place: place(),
            },
            t,
        )
    }

    #[test]
    fn ws_server_gate_bind_one_proved_key_public() {
        let mut gate_a = open_bench();
        let mut gate_b = open_bench();
        let ann = gate_a.first_person().expect("first person");
        let owner_key = gate_a
            .keystore
            .public(&gate_a.signing_key.expect("owner signing key"))
            .expect("owner public key");

        // Bind a real key once via a fresh handshake challenge.
        let handshake = CallId::of(&[b"ws handshake"]);
        let presented = gate_a
            .present_signing_key(handshake, at(1_100))
            .expect("owner signs handshake");
        let bound = gate_a
            .bind_key(handshake, &presented, at(1_100))
            .expect("fresh handshake binds key");
        assert_eq!(bound.key(), owner_key);

        // Two differently named reads via call_bound with no second handshake.
        let read_one_req = bound_req("read one", vault_verbs::READ, &());
        let (out_one, receipt_one) =
            done(gate_a.call_bound(&bound, read_one_req.clone(), at(1_110)));
        assert!(!out_one.is_empty());
        assert_eq!(receipt_one.call, read_one_req.call);
        assert_eq!(receipt_one.verb, vault_verbs::READ);
        assert_eq!(receipt_one.actor, Holder::person(ann));
        assert_eq!(receipt_one.end, ReceiptEnd::Applied);

        let read_two_req = bound_req("read two", setting_verbs::LIST, &());
        let (out_two, receipt_two) =
            done(gate_a.call_bound(&bound, read_two_req.clone(), at(1_120)));
        assert!(!out_two.is_empty());
        assert_eq!(receipt_two.call, read_two_req.call);
        assert_eq!(receipt_two.verb, setting_verbs::LIST);
        assert_eq!(receipt_two.actor, Holder::person(ann));
        assert_eq!(receipt_two.end, ReceiptEnd::Applied);

        // Vault isolation: the bound key is rejected on a different vault even if the same
        // public key is bound to a standing person there.
        let other_owner = gate_b.first_person().expect("other vault first person");
        std::sync::Arc::make_mut(&mut gate_b.folded)
            .people
            .bind_key(other_owner, owner_key);
        let seq_b = gate_b.seq();
        let (refusal, receipt) = refused(gate_b.call_bound(
            &bound,
            bound_req("cross-vault read", vault_verbs::READ, &()),
            at(1_130),
        ));
        assert_eq!(refusal.word, core_people::words::BAD_PROOF);
        assert!(receipt.is_none());
        assert_eq!(gate_b.seq(), seq_b);

        // Revocation denial: unbinding the key causes live re-resolution to refuse.
        std::sync::Arc::make_mut(&mut gate_a.folded)
            .people
            .unbind_key(&owner_key);
        let seq_a = gate_a.seq();
        let (refusal, receipt) = refused(gate_a.call_bound(
            &bound,
            bound_req("after revoke", vault_verbs::READ, &()),
            at(1_140),
        ));
        assert_eq!(refusal.word, core_people::words::KEY_NOT_BOUND);
        assert!(receipt.is_none());
        assert_eq!(gate_a.seq(), seq_a);

        // Remap denial: remapping the same key to another person never allows an actor switch.
        let bob = PersonId::of(&[b"bob"]);
        std::sync::Arc::make_mut(&mut gate_a.folded)
            .people
            .admit(bob, PersonKind::Human);
        std::sync::Arc::make_mut(&mut gate_a.folded)
            .people
            .bind_key(bob, owner_key);
        let (refusal, receipt) = refused(gate_a.call_bound(
            &bound,
            bound_req("after remap", vault_verbs::READ, &()),
            at(1_150),
        ));
        assert_eq!(refusal.word, core_people::words::KEY_NOT_BOUND);
        assert!(receipt.is_none());
        assert_eq!(gate_a.seq(), seq_a);
    }

    #[test]
    fn bind_key_refuses_bad_signature_mismatched_replayed_unregistered_and_wrong_vault() {
        let mut gate_a = open_bench();
        let gate_b = open_bench();
        let handshake = CallId::of(&[b"handshake"]);

        // Non-key proof refused.
        let err = gate_a
            .bind_key(handshake, &Presented::OneMachine, at(1_100))
            .expect_err("non-key proof must fail");
        assert_eq!(err.word, core_people::words::BAD_PROOF);

        // Wrong signature (signed for another call id) refused.
        let wrong_call = gate_a
            .present_signing_key(CallId::of(&[b"other call"]), at(1_100))
            .expect("owner signs");
        let err = gate_a
            .bind_key(handshake, &wrong_call, at(1_100))
            .expect_err("mismatched call challenge must fail");
        assert_eq!(err.word, core_people::words::BAD_PROOF);

        // Stale / mismatched timestamp challenge refused.
        let stale = gate_a
            .present_signing_key(handshake, at(1_050))
            .expect("owner signs stale");
        let err = gate_a
            .bind_key(handshake, &stale, at(1_100))
            .expect_err("stale challenge timestamp must fail");
        assert_eq!(err.word, core_people::words::BAD_PROOF);

        // Wrong vault challenge refused.
        let other_vault_proof = gate_b
            .present_signing_key(handshake, at(1_100))
            .expect("other vault signs");
        let err = gate_a
            .bind_key(handshake, &other_vault_proof, at(1_100))
            .expect_err("wrong vault challenge must fail");
        assert_eq!(err.word, core_people::words::BAD_PROOF);

        // Valid signature by an unregistered key refused.
        let mut stranger = Keystore::in_memory();
        let stranger_key = stranger.generate();
        let stranger_proof =
            sign_challenge(&gate_a, &stranger, &stranger_key, handshake, at(1_100));
        let err = gate_a
            .bind_key(handshake, &stranger_proof, at(1_100))
            .expect_err("unregistered key must fail");
        assert_eq!(err.word, core_people::words::KEY_NOT_BOUND);

        // Replayed call id from a previously committed call refused.
        let used_name = "previously committed read";
        done(owner_call(
            &mut gate_a,
            used_name,
            vault_verbs::READ,
            &(),
            at(1_200),
        ));
        let used_call = CallId::of(&[used_name.as_bytes()]);
        let replayed = gate_a
            .present_signing_key(used_call, at(1_200))
            .expect("owner signs");
        let err = gate_a
            .bind_key(used_call, &replayed, at(1_200))
            .expect_err("replayed committed call id must fail");
        assert_eq!(err.word, crate::words::CALL_ID_REUSED);
    }

    // Guards against a spent write proof being replayed to bind a connection for its key.
    #[test]
    fn a_handshake_with_a_spent_nonce_cannot_bind_a_connection() {
        use crate::core_body::part_b::secret as secret_verbs;
        use crate::types::{ActHeader, CommitPlan, Origin};
        use core_rows::store::{Batch, RowKey};
        use core_secret::broker::{Binding, Destination, Placement};
        let mut gate = open_bench();
        let owner_key = gate
            .keystore
            .public(&gate.signing_key.expect("owner key"))
            .expect("owner pub");
        let put_args = secret_verbs::PutArgs {
            bindings: vec![Binding {
                account: Id::of(crate::judge::PURPOSE_EFFECT, &[b"acct"]),
                destination: Destination {
                    host: "api.example.com".into(),
                    subdomains: false,
                },
                purpose: Name::new("test.purpose"),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: b"connection-bound-secret-value-0123456789".to_vec(),
        };
        done(owner_call(
            &mut gate,
            "bound write",
            secret_verbs::PUT,
            &put_args,
            at(1_520),
        ));
        let write_call = CallId::of(&[b"bound write"]);
        assert!(
            gate.store
                .snapshot()
                .get(&core_grant::replay::nonce_key(owner_key.id(), write_call.0))
                .is_some(),
            "the write spent the nonce"
        );
        let actor = Holder::machine(gate.machine);
        let drop = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"drop call key"]),
                verb: Name::new("test.setup"),
                actor,
                for_whom: actor,
                place: place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new().delete(RowKey::by_id(crate::kinds::TABLE_CALL, write_call.0)),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(&mut gate, drop, at(1_540)).expect("setup deletes call key");
        let replayed = gate
            .present_signing_key(write_call, at(1_545))
            .expect("owner signs");
        let err = gate
            .bind_key(write_call, &replayed, at(1_545))
            .expect_err("spent write nonce cannot bind a connection");
        assert_eq!(err.word, core_grant::words::NONCE_SPENT);
    }

    /// `check_bound` says of a key what the next `call_bound` with it is answered, word and
    /// sentence, and writes nothing: a key that stands, one taken off, one that speaks for
    /// somebody else now, and one bound on another vault's Gate.
    #[test]
    fn check_bound_says_what_the_next_bound_call_is_refused_with() {
        let mut gate = open_bench();
        let mut other = open_bench();
        let handshake = CallId::of(&[b"checked handshake"]);
        let presented = gate
            .present_signing_key(handshake, at(1_100))
            .expect("owner signs");
        let bound = gate
            .bind_key(handshake, &presented, at(1_100))
            .expect("owner binds");
        let agreed = |gate: &mut Gate, name: &str, ms: u64| {
            let seq = gate.seq();
            let checked = gate.check_bound(&bound, at(ms));
            assert_eq!(gate.seq(), seq, "{name}: a check writes nothing");
            let req = bound_req(name, vault_verbs::READ, &());
            match (checked, gate.call_bound(&bound, req, at(ms))) {
                (Ok(()), CallAnswer::Done { .. }) => None,
                (Err(checked), answer) => {
                    let (refusal, receipt) = refused(answer);
                    assert_eq!(checked, refusal, "{name}");
                    assert!(receipt.is_none(), "{name}");
                    Some(refusal.word)
                }
                (Ok(()), answer) => panic!("{name}: a key that stands, and {answer:?}"),
            }
        };

        assert_eq!(agreed(&mut gate, "stands", 1_110), None);
        let bad_proof = Some(core_people::words::BAD_PROOF);
        assert_eq!(agreed(&mut other, "another vault", 1_120), bad_proof);

        let not_bound = Some(core_people::words::KEY_NOT_BOUND);
        std::sync::Arc::make_mut(&mut gate.folded)
            .people
            .unbind_key(&bound.key());
        assert_eq!(agreed(&mut gate, "taken off", 1_130), not_bound);
        let bob = PersonId::of(&[b"bob"]);
        std::sync::Arc::make_mut(&mut gate.folded)
            .people
            .admit(bob, PersonKind::Human);
        std::sync::Arc::make_mut(&mut gate.folded)
            .people
            .bind_key(bob, bound.key());
        assert_eq!(agreed(&mut gate, "somebody else's", 1_140), not_bound);
    }

    /// Keeps the commit number of every look at the vault the Gate hands it.
    #[derive(Default)]
    struct Observer(std::sync::Mutex<Vec<u64>>);

    impl crate::effect::OutsidePort for Observer {
        fn send(&self, _: Id, _: &[u8]) -> crate::effect::SendOutcome {
            panic!("an observer sends nothing")
        }
        fn look_up(&self, _: Id, _: &[u8]) -> crate::effect::LookUp {
            panic!("an observer sent nothing")
        }
        fn observes_vault(&self) -> bool {
            true
        }
        fn observe_vault(&self, read: &ReadState) {
            self.0.lock().expect("one thread").push(read.snapshot.seq());
        }
    }

    /// A port that observes the vault is shown what a bound caller's act committed before the
    /// answer is out, as it is for a call proved by itself; a call that commits nothing shows it
    /// nothing.
    #[test]
    fn an_observing_port_is_shown_a_bound_callers_commit_as_any_host_calls() {
        let mut gate = open_bench();
        let observer = std::sync::Arc::new(Observer::default());
        let port = Name::new("test.observer");
        gate.ports.outside.insert(port, observer.clone());
        let shown = || std::mem::take(&mut *observer.0.lock().expect("one thread"));
        let handshake = CallId::of(&[b"observed handshake"]);
        let presented = gate
            .present_signing_key(handshake, at(1_100))
            .expect("owner signs");
        let bound = gate
            .bind_key(handshake, &presented, at(1_100))
            .expect("owner binds");
        assert_eq!(shown(), [0; 0], "a handshake commits nothing");

        let face = |face| people_verbs::SetOwnFaceArgs { face: Some(face) };
        let verb = people_verbs::SET_OWN_FACE;
        done(owner_call(&mut gate, "face one", verb, &face(1), at(1_110)));
        let by_itself = gate.seq();
        assert_eq!(shown(), [by_itself]);

        let req = bound_req("face two", people_verbs::SET_OWN_FACE, &face(2));
        done(gate.call_bound(&bound, req, at(1_120)));
        assert!(gate.seq() > by_itself, "the bound act committed");
        assert_eq!(shown(), [gate.seq()]);

        let req = bound_req("no verb", Name::new("no.such.verb"), &());
        refused(gate.call_bound(&bound, req, at(1_130)));
        assert_eq!(shown(), [0; 0], "a refusal commits nothing");
    }

    /// A plain read leaves no receipt that would tell its call id was used: after the vault was closed and opened
    /// again, its proof still binds no connection, since it was asked before the open. One asked after it binds.
    #[test]
    fn a_plain_reads_proof_binds_no_connection_after_the_vault_is_opened_again() {
        let dir = tempfile::tempdir().expect("a folder");
        let open = |times: Times| {
            Gate::open(OpenArgs {
                store: StoreAt::Folder(dir.path().join("vault")),
                keystore: Keystore::open(&dir.path().join("keys")).expect("a keystore"),
                compiled: Vec::new(),
                bodies: Vec::new(),
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Ann".into(),
                times,
            })
            .expect("the vault opens")
        };
        let mut gate = open(at(1_000));
        let name = "a read before the stop";
        done(owner_call(
            &mut gate,
            name,
            vault_verbs::READ,
            &(),
            at(1_200),
        ));
        let call = CallId::of(&[name.as_bytes()]);
        let seen_on_its_way = gate
            .present_signing_key(call, at(1_200))
            .expect("owner signs");
        drop(gate);

        let gate = open(at(2_000));
        let err = gate
            .bind_key(call, &seen_on_its_way, at(1_200))
            .expect_err("the proof of a read binds no connection");
        assert_eq!(err.word, crate::words::CALL_ID_REUSED);
        let handshake = CallId::of(&[b"a handshake after the open"]);
        let presented = gate
            .present_signing_key(handshake, at(2_100))
            .expect("owner signs");
        gate.bind_key(handshake, &presented, at(2_100))
            .expect("a handshake asked after the open binds");
    }

    /// Each shard is bounded and fails closed: with its oldest read let go, a handshake in the shard asked no
    /// later is refused whatever its call id, and one asked later is told by its call id alone.
    #[test]
    fn a_read_let_go_from_the_list_refuses_the_handshakes_asked_no_later() {
        let fresh = CallId::of(&[b"fresh"]);
        let shard = ReadsAnswered::shard_index(&fresh);
        let mut reads = (0usize..)
            .map(|n| CallId::of(&[&n.to_le_bytes()]))
            .filter(|id| ReadsAnswered::shard_index(id) == shard);
        let answered = ReadsAnswered::since(Moment(50));
        let first = reads.next().unwrap();
        let second = reads.next().unwrap();
        answered.keep(first, Moment(100));
        answered.keep(second, Moment(100));
        for read in reads.by_ref().take(READS_PER_SHARD_MAX - 2) {
            answered.keep(read, Moment(100));
        }
        // A repeat raises the kept moment without displacing any read.
        answered.keep(first, Moment(200));
        assert!(answered.may_have(&first, Moment(200)));
        assert!(answered.may_have(&fresh, Moment(50)), "before the open");
        assert!(!answered.may_have(&fresh, Moment(100)), "all are listed");

        let last = reads.next().unwrap();
        answered.keep(last, Moment(300));
        {
            let s = answered.shard(&fresh);
            assert_eq!(s.fifo.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.index.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.fifo.front(), Some(&second));
            assert!(!s.index.contains_key(&first));
            assert_eq!(s.let_go, Moment(200));
        }
        assert!(answered.may_have(&first, Moment(200)), "the one let go");
        assert!(!answered.may_have(&first, Moment(201)));
        assert!(answered.may_have(&fresh, Moment(200)), "it may be that one");
        assert!(!answered.may_have(&fresh, Moment(201)));
        assert!(answered.may_have(&second, Moment(201)), "still listed");
        assert!(answered.may_have(&last, Moment(301)));
    }

    #[test]
    fn repeated_plain_read_at_later_moment_stays_refused_after_eviction() {
        // 1. A repeated keep raises the stored moment (and an earlier out-of-order keep does not
        // lower it) without displacing any other read in the shard.
        let target = CallId::of(&[b"repeated read target"]);
        let shard = ReadsAnswered::shard_index(&target);
        let mut shard_ids = (0usize..)
            .map(|n| CallId::of(&[b"repeat-shard", &n.to_le_bytes()]))
            .filter(|id| *id != target && ReadsAnswered::shard_index(id) == shard);
        let answered = ReadsAnswered::since(Moment(50));
        answered.keep(target, Moment(100));
        let others: Vec<CallId> = shard_ids.by_ref().take(READS_PER_SHARD_MAX - 1).collect();
        for &id in &others {
            answered.keep(id, Moment(100));
        }

        answered.keep(target, Moment(250));
        {
            let s = answered.shard(&target);
            assert_eq!(s.index.get(&target), Some(&Moment(250)));
            assert_eq!(s.fifo.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.index.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.let_go, Moment(50));
            assert!(others.iter().all(|id| s.index.contains_key(id)));
        }

        answered.keep(target, Moment(150));
        {
            let s = answered.shard(&target);
            assert_eq!(s.index.get(&target), Some(&Moment(250)));
            assert_eq!(s.fifo.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.index.len(), READS_PER_SHARD_MAX);
            assert_eq!(s.let_go, Moment(50));
            assert!(others.iter().all(|id| s.index.contains_key(id)));
        }

        let evictor = shard_ids.next().unwrap();
        answered.keep(evictor, Moment(300));
        {
            let s = answered.shard(&target);
            assert!(!s.index.contains_key(&target));
            assert_eq!(s.let_go, Moment(250));
        }
        assert!(answered.may_have(&target, Moment(250)));
        assert!(!answered.may_have(&target, Moment(251)));
        assert!(others.iter().all(|id| answered.may_have(id, Moment(251))));

        // 2. Through a real Gate, a plain read repeated at t2 > t1 and evicted from its shard by
        // READS_PER_SHARD_MAX distinct plain reads still refuses bind_key for proof_at_t2, while a
        // fresh handshake at t2 + 1 in the same shard binds.
        let mut gate = open_bench();
        let seq = gate.seq();
        let call = CallId::of(&[b"repeated plain read call"]);
        let call_shard = ReadsAnswered::shard_index(&call);
        let t1 = 1_100;
        let t2 = 1_200;

        let proof_at_t1 = gate
            .present_signing_key(call, at(t1))
            .expect("owner signs t1");
        done(gate.call(
            CallReq {
                call,
                verb: vault_verbs::READ,
                input: frame(&()),
                presented: proof_at_t1,
                for_whom: None,
                place: place(),
            },
            at(t1),
        ));

        let proof_at_t2 = gate
            .present_signing_key(call, at(t2))
            .expect("owner signs t2");
        done(gate.call(
            CallReq {
                call,
                verb: vault_verbs::READ,
                input: frame(&()),
                presented: proof_at_t2.clone(),
                for_whom: None,
                place: place(),
            },
            at(t2),
        ));

        let mut gate_shard_calls = (0usize..)
            .map(|n| CallId::of(&[b"gate-evict-read", &n.to_le_bytes()]))
            .filter(|id| *id != call && ReadsAnswered::shard_index(id) == call_shard);
        for evict_call in gate_shard_calls.by_ref().take(READS_PER_SHARD_MAX) {
            let presented = gate
                .present_signing_key(evict_call, at(t2 + 10))
                .expect("owner signs evicting read");
            done(gate.call(
                CallReq {
                    call: evict_call,
                    verb: vault_verbs::READ,
                    input: frame(&()),
                    presented,
                    for_whom: None,
                    place: place(),
                },
                at(t2 + 10),
            ));
        }
        assert_eq!(gate.seq(), seq, "plain reads leave nothing in the store");
        assert!(
            commit::find_call(&gate.store.snapshot(), &call).is_none(),
            "plain read leaves no call row"
        );
        assert!(
            !gate.reads_answered.shard(&call).index.contains_key(&call),
            "repeated plain read must be evicted from its shard"
        );

        let err = gate
            .bind_key(call, &proof_at_t2, at(t2))
            .expect_err("replayed plain-read proof at t2 must be refused after eviction");
        assert_eq!(err.word, crate::words::CALL_ID_REUSED);

        let fresh_call = gate_shard_calls.next().unwrap();
        let fresh_proof = gate
            .present_signing_key(fresh_call, at(t2 + 1))
            .expect("owner signs fresh handshake");
        gate.bind_key(fresh_call, &fresh_proof, at(t2 + 1))
            .expect("fresh handshake at t2 + 1 in the same shard still binds");
    }

    #[test]
    fn sharded_reads_answered_handles_16_concurrent_threads_with_zero_replay_window() {
        let mut shards = [const { Vec::new() }; READS_SHARDS];
        for n in 0..2 * READS_SHARDS * READS_PER_SHARD_MAX {
            let call = CallId::of(&[&n.to_le_bytes()]);
            let ids = &mut shards[ReadsAnswered::shard_index(&call)];
            if ids.len() <= READS_PER_SHARD_MAX {
                ids.push(call);
            }
        }
        assert_eq!(shards.len(), 16);
        assert!(
            shards
                .iter()
                .all(|ids| ids.len() == READS_PER_SHARD_MAX + 1)
        );

        // Every worker puts distinct calls into every shard. Leave one id per shard for eviction.
        let answered = ReadsAnswered::since(Moment(50));
        let start = std::sync::Barrier::new(READS_SHARDS);
        std::thread::scope(|scope| {
            for worker in 0..READS_SHARDS {
                let (answered, start, shards) = (&answered, &start, &shards);
                scope.spawn(move || {
                    start.wait();
                    for ids in shards {
                        for i in (worker..READS_PER_SHARD_MAX).step_by(READS_SHARDS) {
                            answered.keep(ids[i], Moment(100));
                            assert!(answered.may_have(&ids[i], Moment(101)));
                        }
                    }
                });
            }
        });
        for ids in shards {
            let (extra, kept) = ids.split_last().unwrap();
            assert!(!answered.may_have(extra, Moment(100)));
            assert!(kept.iter().all(|id| answered.may_have(id, Moment(101))));
            answered.keep(*extra, Moment(200));
            assert!(ids.iter().all(|id| answered.may_have(id, Moment(100))));
            assert_eq!(
                kept.iter()
                    .filter(|id| !answered.may_have(id, Moment(101)))
                    .count(),
                1
            );
        }
    }

    // A key handed in on another machine is no key for this machine, same vault or not.
    #[test]
    fn a_key_bound_on_one_machine_is_refused_on_another_machine_of_the_same_vault() {
        let mut gate = open_bench();
        let handshake = CallId::of(&[b"bound on one machine"]);
        let presented = gate
            .present_signing_key(handshake, at(1_100))
            .expect("owner signs");
        let bound = gate
            .bind_key(handshake, &presented, at(1_100))
            .expect("owner binds");
        done(gate.call_bound(
            &bound,
            bound_req("on its own machine", vault_verbs::READ, &()),
            at(1_110),
        ));
        gate.machine = Id::of(
            core_base::fingerprint::Purpose::new("test.other_machine"),
            &[b"another machine"],
        );
        assert_ne!(
            gate.machine, bound.machine,
            "the Gate now stands on another machine"
        );
        let seq = gate.seq();
        let (refusal, receipt) = refused(gate.call_bound(
            &bound,
            bound_req("on another machine", vault_verbs::READ, &()),
            at(1_120),
        ));
        assert_eq!(
            refusal.word,
            core_people::words::BAD_PROOF,
            "a key bound on one machine is refused on another"
        );
        assert!(receipt.is_none());
        assert_eq!(gate.seq(), seq, "its refusal writes nothing");
    }

    #[test]
    fn bind_key_enforces_plain_and_sealed_channel_separation() {
        let gate = open_bench();
        let owner = gate.signing_key.expect("owner signing key");
        let key = gate.keystore.public(&owner).expect("owner public key");
        let t = at(1_100);
        let b1 = [0x31u8; 32];
        let b2 = [0x42u8; 32];

        let call = CallId::of(&[b"channel separation"]);
        let challenge = gate.challenge_for(call, t);
        let plain_sig = gate
            .keystore
            .sign(
                &owner,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("plain sig");
        let sealed_sig = gate
            .keystore
            .sign(
                &owner,
                core_people::proof::PURPOSE_SEALED_CALLER_PROOF,
                &challenge.sealed_message(&b1),
            )
            .expect("sealed sig");

        // Plain signature cannot bind as SealedKey.
        assert_eq!(
            gate.bind_key(
                call,
                &Presented::SealedKey {
                    key,
                    signature: plain_sig.clone(),
                    channel_binding: b1,
                },
                t,
            )
            .unwrap_err()
            .word,
            core_people::words::BAD_PROOF
        );
        // Sealed signature cannot bind as plain Key or under another channel binding.
        assert_eq!(
            gate.bind_key(
                call,
                &Presented::Key {
                    key,
                    signature: sealed_sig.clone(),
                },
                t,
            )
            .unwrap_err()
            .word,
            core_people::words::BAD_PROOF
        );
        assert_eq!(
            gate.bind_key(
                call,
                &Presented::SealedKey {
                    key,
                    signature: sealed_sig.clone(),
                    channel_binding: b2,
                },
                t,
            )
            .unwrap_err()
            .word,
            core_people::words::BAD_PROOF
        );
        // Matching SealedKey binds cleanly.
        let bound = gate
            .bind_key(
                call,
                &Presented::SealedKey {
                    key,
                    signature: sealed_sig,
                    channel_binding: b1,
                },
                t,
            )
            .expect("matching sealed proof binds");
        assert_eq!(bound.key(), key);
    }
}
