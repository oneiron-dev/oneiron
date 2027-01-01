//! Connection key binding seam: one fresh verified key handshake suffices for successive
//! distinct host calls on a connection, without caching authorization, proof standing,
//! or act signatures. Every call re-resolves the key's live standing and judges grants
//! against the current Gate and vault state.

use super::{
    FirstProof, FromOuter, Turned, admit_with_outer, as_its_caller_sees, resume_held_step,
    through_the_door, yes_holds_for,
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

    /// Validate the open instance and resolve the original holder against live standing.
    pub(super) fn resolve_for(&self, read: &ReadState, boot: Id) -> Result<ProvedActor, Refusal> {
        if self.vault != read.folded.vault.vault()
            || self.machine != read.machine
            || self.boot != boot
        {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the bound key does not belong to this vault",
            ));
        }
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
    match admit_with_outer(
        gate,
        req,
        Origin::Host,
        FirstProof::default(),
        Some(bound),
        FromOuter::default(),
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
        bound
            .resolve_for(&self.read_state(times), self.boot)
            .map(drop)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in crate::call) use crate::call::tests::at;
    use crate::call::tests::{
        args_frame as frame, done, refused,
        rooted::{
            Caller::{Device, Owner},
            open_args,
        },
    };
    use crate::core_body::part_a::setting as setting_verbs;
    use crate::core_body::part_b::{people as people_verbs, vault as vault_verbs};
    use crate::open::{OpenArgs, StoreAt, vault_place};
    use crate::types::ReceiptEnd;
    use core_base::register::Name;
    use core_people::{
        PersonId, PersonKind,
        words::{BAD_PROOF, KEY_NOT_BOUND},
    };
    use core_secret::Keystore;
    use serde::Serialize;

    pub(in crate::call) fn open_bench() -> Gate {
        Gate::open(open_args(vec![], vec![])).expect("rooted vault")
    }

    fn bind(gate: &Gate, ms: u64) -> BoundKey {
        let call = CallId::of(&[b"handshake"]);
        let proof = gate.present_signing_key(call, at(ms)).expect("owner proof");
        gate.bind_key(call, &proof, at(ms))
            .expect("fresh handshake")
    }

    fn check_refused(gate: &mut Gate, bound: &BoundKey, tag: &str, ms: u64, expected: Name) {
        let seq = gate.seq();
        let checked = gate
            .check_bound(bound, at(ms))
            .expect_err("check must fail");
        assert_eq!(checked.word, expected, "{tag}");
        let req = bound_req(tag, vault_verbs::READ, &());
        let (refusal, receipt) = refused(gate.call_bound(bound, req, at(ms)));
        assert_eq!(checked, refusal, "{tag}");
        assert!(receipt.is_none(), "{tag}");
        assert_eq!(gate.seq(), seq, "{tag} committed");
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
            place: vault_place(),
        }
    }

    #[test]
    fn ws_server_gate_bind_one_proved_key_public() {
        let mut gate = open_bench();
        let ann = gate.first_person().expect("first person");
        let bound = bind(&gate, 1_100);
        let key = gate
            .keystore
            .public(&gate.signing_key.expect("owner"))
            .expect("public key");
        assert_eq!(bound.key(), key);
        for (tag, verb, ms) in [
            ("read one", vault_verbs::READ, 1_110),
            ("read two", setting_verbs::LIST, 1_120),
        ] {
            let seq = gate.seq();
            gate.check_bound(&bound, at(ms)).expect("key stands");
            assert_eq!(gate.seq(), seq);
            let req = bound_req(tag, verb.clone(), &());
            let (out, receipt) = done(gate.call_bound(&bound, req.clone(), at(ms)));
            assert!(!out.is_empty());
            assert_eq!(receipt.call, req.call);
            assert_eq!(receipt.verb, verb);
            assert_eq!(receipt.actor, Holder::person(ann));
            assert_eq!(receipt.end, ReceiptEnd::Applied);
        }

        let mut other = open_bench();
        check_refused(&mut other, &bound, "different vault", 1_125, BAD_PROOF);
        let owner = other.first_person().expect("other owner");
        Arc::make_mut(&mut other.folded).people.bind_key(owner, key);
        check_refused(
            &mut other,
            &bound,
            "same key in another vault",
            1_130,
            BAD_PROOF,
        );

        Arc::make_mut(&mut gate.folded).people.unbind_key(&key);
        check_refused(&mut gate, &bound, "revoked", 1_140, KEY_NOT_BOUND);
        let bob = PersonId::of(&[b"bob"]);
        let people = &mut Arc::make_mut(&mut gate.folded).people;
        people.admit(bob, PersonKind::Human);
        people.bind_key(bob, key);
        check_refused(&mut gate, &bound, "remapped", 1_150, KEY_NOT_BOUND);
    }

    #[test]
    fn bind_key_refuses_bad_signature_mismatched_replayed_unregistered_and_wrong_vault() {
        let mut gate = open_bench();
        let handshake = CallId::of(&[b"handshake"]);
        let t = at(1_100);
        let mut stranger = Keystore::in_memory();
        let key = stranger.generate();
        let outsider =
            Device(&stranger, &key).request(&gate, handshake, vault_verbs::READ, frame(&()), t);
        for (label, proof, word) in [
            ("no key", Presented::OneMachine, BAD_PROOF),
            (
                "wrong call",
                gate.present_signing_key(CallId::of(&[b"other"]), t)
                    .unwrap(),
                BAD_PROOF,
            ),
            (
                "wrong moment",
                gate.present_signing_key(handshake, at(1_050)).unwrap(),
                BAD_PROOF,
            ),
            (
                "wrong vault",
                open_bench().present_signing_key(handshake, t).unwrap(),
                BAD_PROOF,
            ),
            ("unknown key", outsider.presented, KEY_NOT_BOUND),
        ] {
            assert_eq!(
                gate.bind_key(handshake, &proof, t).unwrap_err().word,
                word,
                "{label}"
            );
        }
        let read = Owner.request(&gate, handshake, vault_verbs::READ, frame(&()), t);
        done(gate.call(read.clone(), t));
        assert_eq!(
            gate.bind_key(handshake, &read.presented, t)
                .unwrap_err()
                .word,
            crate::words::CALL_ID_REUSED
        );
    }

    #[test]
    fn a_handshake_with_a_spent_nonce_cannot_bind_a_connection() {
        use crate::core_body::part_b::secret as secret_verbs;
        use crate::tick::{CoreCommit, land};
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
        let write_call = CallId::of(&[b"bound write"]);
        let req = Owner.request(
            &gate,
            write_call,
            secret_verbs::PUT,
            frame(&put_args),
            at(1_520),
        );
        done(gate.call(req, at(1_520)));
        assert!(
            gate.store
                .snapshot()
                .get(&core_grant::replay::nonce_key(owner_key.id(), write_call.0))
                .is_some(),
            "the write spent the nonce"
        );
        // Isolate the spent nonce from the ordinary call-id replay check.
        let drop = CoreCommit::new(&gate, Name::new("test.setup"), b"drop call key")
            .batch(Batch::new().delete(RowKey::by_id(crate::kinds::TABLE_CALL, write_call.0)));
        land(&mut gate, drop, at(1_540)).expect("remove call row");
        assert!(commit::find_call(&gate.store.snapshot(), &write_call).is_none());
        let replayed = gate
            .present_signing_key(write_call, at(1_545))
            .expect("owner signs");
        let err = gate
            .bind_key(write_call, &replayed, at(1_545))
            .expect_err("spent write nonce cannot bind a connection");
        assert_eq!(err.word, core_grant::words::NONCE_SPENT);
    }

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

    #[test]
    fn an_observing_port_is_shown_a_bound_callers_commit_as_any_host_calls() {
        let mut gate = open_bench();
        let observer = std::sync::Arc::new(Observer::default());
        let port = Name::new("test.observer");
        gate.ports.outside.insert(port, observer.clone());
        let shown = || std::mem::take(&mut *observer.0.lock().expect("one thread"));
        let bound = bind(&gate, 1_100);

        assert_eq!(shown(), [0; 0], "a handshake commits nothing");

        let face = |face| people_verbs::SetOwnFaceArgs { face: Some(face) };
        let verb = people_verbs::SET_OWN_FACE;
        done(Owner.call(&mut gate, "face one", verb, frame(&face(1)), at(1_110)));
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

    #[test]
    fn a_plain_reads_proof_binds_no_connection_after_the_vault_is_opened_again() {
        let dir = tempfile::tempdir().expect("a folder");
        let open = |times: Times| {
            Gate::open(OpenArgs {
                store: StoreAt::Folder(dir.path().join("vault")),
                keystore: Keystore::open(&dir.path().join("keys")).expect("a keystore"),
                times,
                ..open_args(vec![], vec![])
            })
            .expect("the vault opens")
        };
        let mut gate = open(at(1_000));
        let call = CallId::of(&[b"before reopen"]);
        let read = Owner.request(&gate, call, vault_verbs::READ, frame(&()), at(1_200));
        let seen_on_its_way = read.presented.clone();
        done(gate.call(read, at(1_200)));
        drop(gate);

        let gate = open(at(2_000));
        let err = gate
            .bind_key(call, &seen_on_its_way, at(1_200))
            .expect_err("the proof of a read binds no connection");
        assert_eq!(err.word, crate::words::CALL_ID_REUSED);
        bind(&gate, 2_100);
    }

    #[test]
    fn repeated_plain_read_at_later_moment_stays_refused_after_eviction() {
        use proofs_harness::proptest::{prop_assert_eq, test_runner::TestRunner};
        let mut gate = open_bench();
        let seq = gate.seq();
        let target = CallId::of(&[b"target"]);
        let shard = ReadsAnswered::shard_index(&target);
        let mut calls = (0usize..)
            .map(|n| CallId::of(&[&n.to_le_bytes()]))
            .filter(|id| *id != target && ReadsAnswered::shard_index(id) == shard);
        let fresh = calls.next().unwrap();
        let read = |gate: &mut Gate, call, ms| {
            let req = Owner.request(gate, call, vault_verbs::READ, frame(&()), at(ms));
            let proof = req.presented.clone();
            done(gate.call(req, at(ms)));
            proof
        };
        let check = |gate: &Gate, call, ms| {
            let proof = gate.present_signing_key(call, at(ms)).expect("owner signs");
            gate.bind_key(call, &proof, at(ms))
                .map(drop)
                .map_err(|r| r.word)
        };
        let reused = Err(crate::words::CALL_ID_REUSED);
        read(&mut gate, target, 1_100);
        let others: Vec<_> = calls.by_ref().take(READS_PER_SHARD_MAX - 1).collect();
        for &call in &others {
            read(&mut gate, call, 1_100);
        }
        let proof = read(&mut gate, target, 1_200);
        read(&mut gate, target, 1_150);
        assert_eq!(check(&gate, fresh, 1_000), reused);
        assert_eq!(check(&gate, fresh, 1_100), Ok(()), "repeats must not evict");
        assert_eq!(check(&gate, target, 1_201), reused);

        let last = calls.next().unwrap();
        read(&mut gate, last, 1_300);
        assert_eq!(gate.seq(), seq);
        assert!(commit::find_call(&gate.store.snapshot(), &target).is_none());
        assert_eq!(
            gate.bind_key(target, &proof, at(1_200)).unwrap_err().word,
            crate::words::CALL_ID_REUSED
        );
        for call in [fresh, target] {
            assert_eq!(check(&gate, call, 1_200), reused);
            assert_eq!(check(&gate, call, 1_201), Ok(()));
        }
        for call in others.into_iter().chain([last]) {
            assert_eq!(check(&gate, call, 1_301), reused);
        }
        // Eviction preserves the latest observed time regardless of read arrival order.
        TestRunner::default()
            .run(&(1_001u64..1_500), |ms| {
                let expected = if ms <= 1_200 { reused.clone() } else { Ok(()) };
                prop_assert_eq!(check(&gate, fresh, ms), expected);
                Ok(())
            })
            .unwrap();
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

    #[test]
    fn a_key_bound_on_one_machine_is_refused_on_another_machine_of_the_same_vault() {
        let mut gate = open_bench();
        let bound = bind(&gate, 1_100);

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
        check_refused(&mut gate, &bound, "another machine", 1_120, BAD_PROOF);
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

        let sealed = |signature, channel_binding| Presented::SealedKey {
            key,
            signature,
            channel_binding,
        };
        for proof in [
            sealed(plain_sig, b1),
            Presented::Key {
                key,
                signature: sealed_sig.clone(),
            },
            sealed(sealed_sig.clone(), b2),
        ] {
            assert_eq!(gate.bind_key(call, &proof, t).unwrap_err().word, BAD_PROOF);
        }
        let bound = gate
            .bind_key(call, &sealed(sealed_sig, b1), t)
            .expect("matching channel");
        assert_eq!(bound.key(), key);
    }
}
