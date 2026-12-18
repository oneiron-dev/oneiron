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
use core_rows::store::View;
use core_rows::time::Step;
use core_secret::PublicKey;
use core_vault::VaultId;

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
}

impl BoundKey {
    /// The verified public key bound to this connection.
    pub fn key(&self) -> PublicKey {
        self.key
    }

    /// Re-resolves this bound key live against `gate` and `read`, rejecting vault/instance
    /// mismatches, revoked/unbound keys, departed persons/machines, and remapped actors.
    pub(super) fn resolve_for(
        &self,
        gate: &Gate,
        read: &ReadState,
    ) -> Result<ProvedActor, Refusal> {
        if self.vault != read.folded.vault.vault()
            || self.machine != read.machine
            || self.boot != gate.boot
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
/// tracking, execution, and caller receipt view filtering).
pub(super) fn dispatch_host_call(
    gate: &mut Gate,
    req: CallReq,
    bound: Option<&BoundKey>,
    times: Times,
) -> CallAnswer {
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
    let answer = match bound {
        Some(bound) => run_bound(gate, bound, req, times),
        None => super::run(gate, req, Origin::Host, times),
    };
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
    seen
}

/// True when this machine has already recorded any receipt for `call` (covers plain reads,
/// which keep no `gate.call` row alongside writes and held acts).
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
        let Presented::Key { key, signature } = presented else {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "a connection binding requires a key proof",
            ));
        };
        let challenge = self.challenge_for(call, asked);
        if !core_secret::verify(
            key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &challenge.message(),
            signature,
        ) {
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
        {
            return Err(Refusal::new(
                crate::words::CALL_ID_REUSED,
                "the handshake call id was already used",
            ));
        }
        let actor = resolve_key_actor(&self.folded, key)?;
        Ok(BoundKey {
            key: *key,
            vault: self.folded.vault.vault(),
            machine: self.machine,
            boot: self.boot,
            bound_holder: actor.holder(),
        })
    }

    /// Executes a host call on behalf of a connection's [`BoundKey`] through the normal
    /// Gate pipeline, re-resolving the key's live standing and judging all permissions
    /// against current Gate state on every call.
    pub fn call_bound(&mut self, bound: &BoundKey, req: CallReq, times: Times) -> CallAnswer {
        dispatch_host_call(self, req, Some(bound), times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::setting as setting_verbs;
    use crate::core_body::part_b::grant as grant_verbs;
    use crate::core_body::part_b::people as people_verbs;
    use crate::core_body::part_b::secret as secret_verbs;
    use crate::core_body::part_b::vault as vault_verbs;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::{ActHeader, CommitPlan, Ports, Receipt, ReceiptEnd};
    use core_base::register::Name;
    use core_grant::fold::{Give, TakeBack};
    use core_grant::{GrantKind, Reach};
    use core_pack_api::ActInput;
    use core_people::{PersonId, PersonKind};
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, RowKey};
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::{KeyHandle, Keystore};
    use core_vault::SignedAct;
    use serde::Serialize;
    use std::collections::BTreeMap;

    fn at(ms: u64) -> Times {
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

    fn open_bench() -> Gate {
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

    fn admit_member_with_device_key(
        gate: &mut Gate,
        label: &str,
        t: Times,
    ) -> (PersonId, Keystore, KeyHandle) {
        let invite_args = people_verbs::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: true,
            asks_account: false,
        };
        let (out, _) = done(owner_call(
            gate,
            &format!("invite {label}"),
            people_verbs::INVITE,
            &invite_args,
            t,
        ));
        let handed: super::super::HandedValue =
            postcard::from_bytes(&out).expect("handed link secret");
        let invited: people_verbs::Invited =
            postcard::from_bytes(&handed.answer).expect("invited payload");
        let secret: [u8; 32] = handed.value.as_slice().try_into().expect("32-byte secret");

        let mut device = Keystore::in_memory();
        let key = device.generate();
        let accept_time = at(t.authority.0 + 1);
        let ans = super::super::invitee::accept_on_own_proof(
            gate,
            &device,
            &key,
            invited.invitation,
            secret,
            &format!("accept {label}"),
            place(),
            accept_time,
        )
        .expect("invitee accept prepares");
        done(ans);
        (invited.person, device, key)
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
        gate_b.folded.people.bind_key(other_owner, owner_key);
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
        gate_a.folded.people.unbind_key(&owner_key);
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
        gate_a.folded.people.admit(bob, PersonKind::Human);
        gate_a.folded.people.bind_key(bob, owner_key);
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

    #[test]
    fn call_bound_preserves_verb_checks_write_spend_idempotency_and_grant_revocation() {
        let mut gate = open_bench();
        let owner_key = gate
            .keystore
            .public(&gate.signing_key.expect("owner key"))
            .expect("owner pub");

        let owner_hs = CallId::of(&[b"owner ws"]);
        let owner_presented = gate
            .present_signing_key(owner_hs, at(1_500))
            .expect("owner signs");
        let owner_bound = gate
            .bind_key(owner_hs, &owner_presented, at(1_500))
            .expect("owner binds");

        // Unknown verb refused before admission, writing nothing.
        let seq = gate.seq();
        let (refusal, receipt) = refused(gate.call_bound(
            &owner_bound,
            bound_req("unknown verb", Name::new("no.such.verb"), &()),
            at(1_510),
        ));
        assert_eq!(refusal.word, crate::words::NO_SUCH_VERB);
        assert!(receipt.is_none());
        assert_eq!(gate.seq(), seq);

        // Write spend + replay/idempotency protection via call_bound.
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
        let put_req = bound_req("bound write", secret_verbs::PUT, &put_args);
        let (first_out, first_receipt) =
            done(gate.call_bound(&owner_bound, put_req.clone(), at(1_520)));
        let nonce_row = core_grant::replay::nonce_key(owner_key.id(), put_req.call.0);
        assert!(
            first_receipt.changed.contains(&nonce_row),
            "write spend lands in admitting commit"
        );
        assert!(gate.store.snapshot().get(&nonce_row).is_some());

        // Exact repeat returns first answer with no double-commit.
        let seq_after_write = gate.seq();
        let (repeat_out, repeat_receipt) =
            done(gate.call_bound(&owner_bound, put_req.clone(), at(1_530)));
        assert_eq!(repeat_out, first_out);
        assert_eq!(repeat_receipt.id, first_receipt.id);
        assert_eq!(gate.seq(), seq_after_write, "repeat must not double-commit");

        // Reusing the same call id with another request is refused.
        let reused_req = CallReq {
            verb: vault_verbs::READ,
            input: frame(&()),
            ..put_req.clone()
        };
        let (refusal, receipt) = refused(gate.call_bound(&owner_bound, reused_req, at(1_535)));
        assert_eq!(refusal.word, crate::words::CALL_ID_REUSED);
        assert!(receipt.is_none());

        // If the call-key row is gone, the spent write nonce still blocks replay.
        let actor = Holder::machine(gate.machine);
        let drop_call_key = CommitPlan {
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
            batch: Batch::new().delete(RowKey::by_id(crate::kinds::TABLE_CALL, put_req.call.0)),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(&mut gate, drop_call_key, at(1_540)).expect("setup deletes call key");
        let (refusal, _) = refused(gate.call_bound(&owner_bound, put_req.clone(), at(1_545)));
        assert_eq!(refusal.word, core_grant::words::NONCE_SPENT);

        // And that spent write nonce also cannot be replayed into bind_key.
        let spent_presented = gate
            .present_signing_key(put_req.call, at(1_545))
            .expect("owner signs");
        let err = gate
            .bind_key(put_req.call, &spent_presented, at(1_545))
            .expect_err("spent write nonce cannot bind a connection");
        assert_eq!(err.word, core_grant::words::NONCE_SPENT);

        // Grant revocation: a member's bound connection loses access immediately when their
        // Grant is taken back.
        let (bob, bob_device, bob_key) = admit_member_with_device_key(&mut gate, "Bob", at(2_000));
        let give_bob = Give {
            holder: Holder::person(bob),
            role: None,
            powers: [core_decls::grant::powers::READ].into_iter().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(owner_call(
            &mut gate,
            "give bob read",
            grant_verbs::GIVE,
            &give_bob,
            at(2_010),
        ));
        let bob_grant = gate
            .folded
            .grant
            .standing_of(&Holder::person(bob))
            .into_iter()
            .next()
            .expect("bob holds read grant")
            .id;

        let bob_hs = CallId::of(&[b"bob ws"]);
        let bob_presented = sign_challenge(&gate, &bob_device, &bob_key, bob_hs, at(2_020));
        let bob_bound = gate
            .bind_key(bob_hs, &bob_presented, at(2_020))
            .expect("bob binds key");

        // Bob reads before revocation.
        done(gate.call_bound(
            &bob_bound,
            bound_req("bob reads before revoke", setting_verbs::LIST, &()),
            at(2_030),
        ));

        // Owner takes back Bob's Grant.
        done(owner_call(
            &mut gate,
            "take back bob read",
            grant_verbs::TAKE_BACK,
            &TakeBack { grant: bob_grant },
            at(2_040),
        ));

        // Bob's next call on the SAME BoundKey is refused with Grant's word.
        let (refusal, _) = refused(gate.call_bound(
            &bob_bound,
            bound_req("bob reads after grant taken back", setting_verbs::LIST, &()),
            at(2_050),
        ));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    }

    #[test]
    fn call_bound_never_substitutes_for_caller_act_signature() {
        let mut gate = open_bench();
        let (bob, bob_device, bob_key) = admit_member_with_device_key(&mut gate, "Bob", at(2_000));
        let bob_pub = bob_device.public(&bob_key).expect("bob pub");

        // Give Bob power to give Grants (which drafts a SignedAct that Bob's own device must sign).
        let give_bob = Give {
            holder: Holder::person(bob),
            role: None,
            powers: [
                core_decls::grant::powers::READ,
                core_decls::grant::powers::GIVE,
            ]
            .into_iter()
            .collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(owner_call(
            &mut gate,
            "give bob give power",
            grant_verbs::GIVE,
            &give_bob,
            at(2_010),
        ));

        // Bind Bob's device key once.
        let bob_hs = CallId::of(&[b"bob device ws"]);
        let bob_presented = sign_challenge(&gate, &bob_device, &bob_key, bob_hs, at(2_020));
        let bob_bound = gate
            .bind_key(bob_hs, &bob_presented, at(2_020))
            .expect("bob binds device key");

        // Bob tries to grant READ to a pack via call_bound without handing in a SignedAct.
        let sub_give = Give {
            holder: crate::judge::pack_holder(&Name::new("notes")),
            role: None,
            powers: [core_decls::grant::powers::READ].into_iter().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let act_req = bound_req("bob drafts act", grant_verbs::GIVE, &sub_give);
        let held = match gate.call_bound(&bob_bound, act_req.clone(), at(2_030)) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Check-in hold for member grant.give, got {other:?}"),
        };

        // Owner approves the ask; Bob retries via call_bound and must still sign the act itself.
        let (held_row, _) =
            crate::call::read_held(&gate.store.snapshot(), &held).expect("held row exists");
        let answer_args = crate::core_body::part_b::checkin::AnswerArgs {
            ask: held_row.ask,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
            effect: held_row.effect,
        };
        done(owner_call(
            &mut gate,
            "owner approves bob give",
            Name::new("checkin.answer"),
            &answer_args,
            at(2_032),
        ));

        let seq_before = gate.seq();
        let (refusal, receipt) = refused(gate.call_bound(&bob_bound, act_req.clone(), at(2_035)));
        assert_eq!(refusal.word, crate::words::SIGN_THIS_FIRST);
        assert!(receipt.is_none());
        assert_eq!(
            gate.seq(),
            seq_before,
            "nothing written without act signature"
        );

        // Bob reads the framed ActBody, signs it with his device key, hands it in, and retries.
        let read_proof = sign_challenge(&gate, &bob_device, &bob_key, act_req.call, at(2_035));
        let frames = gate.acts_to_sign(act_req.call, &read_proof, at(2_035));
        let [frame_body] = frames.as_slice() else {
            panic!("expected one framed act to sign, got {frames:?}");
        };
        assert_eq!(frame_body.signer, bob_pub);

        let signed =
            SignedAct::sign(frame_body.clone(), &bob_device, &bob_key).expect("device signs act");
        gate.hand_signed_acts(act_req.call, vec![signed.clone()]);
        let (_, receipt) = done(gate.call_bound(&bob_bound, act_req, at(2_040)));
        assert_eq!(receipt.acts, vec![signed.id()]);
        assert_eq!(receipt.actor, Holder::person(bob));
    }
}
