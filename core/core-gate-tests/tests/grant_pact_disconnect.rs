//! The local Owner signs one end. Both shares and the guest's authority stop in this fold.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{
    GuestPower, Holder, PURPOSE_PACT_TERMS, PactEndKind, PactEnding, PactId, PactParty, PactProof,
    PactShare, PactState, PactTerms,
};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::{
    grant::GIVE,
    grant_pact_disconnect::PACT_DISCONNECT,
    people::{INVITE, InviteArgs, Invited},
    words::OWNERS_ONLY,
};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Receipt, ReceiptEnd, Times};
use core_grant::fold::{Give, GuestGive, payload};
use core_grant::pact::{PactEndV2, PactSignedTerms};
use core_grant::{GrantKind, GrantState, Reach, act_kinds, judge_guest, words};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, Pin, VerbDecl, Version, forms::FormNames,
};
use core_people::{PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, View};
use core_secret::{KeyHandle, Keystore};
use core_vault::{ActBody, SignedAct, log};
use std::collections::BTreeSet;
use std::sync::Arc;

fn check_declaration() {
    let decl = core_gate::tables::core_decl().unwrap();
    let verb = decl
        .verbs
        .iter()
        .find(|v| v.name == PACT_DISCONNECT)
        .unwrap();
    assert_eq!(verb.name, Name::new("grant.pact_disconnect"));
    assert_eq!(verb.power, verb.name);
    assert_eq!(verb.input, Name::new("grant.pact_disconnect_id"));
    assert_eq!(verb.output, Name::new("grant.nothing"));
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let typed = core_pack_api::forms::Walked::Form(std::any::type_name::<PactId>());
    assert!(walked.0.contains(&(verb.input.clone(), typed)));
    let named = decl.verbs.into_iter().flat_map(|v| [v.input, v.output]);
    assert!(walked.twice().is_empty());
    assert_eq!(walked.names(), named.collect());
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn vault() -> OpenArgs {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1000))
        .start(Start::OwnersKey)
        .first_person("Owner")
}

fn call(
    gate: &mut Gate,
    ms: u64,
    verb: Name,
    args: Vec<u8>,
    device: Option<(&Keystore, KeyHandle)>,
) -> CallAnswer {
    let call = CallId::of(&[&ms.to_le_bytes()]);
    let presented = match device {
        None => gate.present_signing_key(call, at(ms)).unwrap(),
        Some((keys, key)) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: keys.public(&key).unwrap(),
                signature: keys.sign(&key, purpose, &message).unwrap(),
            }
        }
    };
    let req = CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented,
        for_whom: None,
        place: vault_place(),
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected done: {answer:?}")
    };
    (output, receipt)
}

fn refused(answer: CallAnswer, word: Name) {
    let CallAnswer::Refused { refusal, receipt } = answer else {
        panic!("expected {word}: {answer:?}")
    };
    assert_eq!(refusal.word, word);
    assert!(receipt.is_none_or(|r| r.acts.is_empty()));
}

// The pack has the power too, but it cannot decide inside the Owner's call.
const VIA_PACK: Name = Name::new("probe.disconnect");
struct Probe(Pin);

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let InnerCall::Refused(r) = core.call_verb(&PACT_DISCONNECT, input) else {
            panic!("a pack cannot disconnect for the Owner")
        };
        assert_eq!(r.word, OWNERS_ONLY);
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("the probe declares no hooks")
    }
}

fn with_probe() -> Gate {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(VIA_PACK, VIA_PACK, VIA_PACK));
    d.grant_asked.powers.insert(PACT_DISCONNECT);
    let mut gate = vault()
        .compiled(vec![d.clone()])
        .bodies(vec![Arc::new(Probe(d.pin()))])
        .open()
        .unwrap();
    done(call(
        &mut gate,
        1100,
        Name::new("pack.install"),
        d.encode(),
        None,
    ));
    let report = gate.tick(at(1150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

// A local non-Owner who explicitly holds the power. The power alone must not suffice.
fn member(gate: &mut Gate) -> (Keystore, KeyHandle) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "Member".into(),
        lasts: 60_000,
        by_link: true,
        asks_account: false,
    };
    let (out, _) = done(call(gate, 1200, INVITE, payload(&invite), None));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        "join",
        vault_place(),
        at(1300),
    );
    done(joined.unwrap());
    let give = Give::new(
        Holder::person(invited.person),
        Some(core_decls::grant::roles::MEMBER),
        [PACT_DISCONNECT].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    done(call(gate, 1400, GIVE, payload(&give), None));
    (keys, key)
}

fn vault_id(gate: &Gate) -> Id {
    gate.folded.vault.vault().unwrap().0
}

fn disclosure(gate: &Gate) -> (PactParty, BTreeSet<PactShare>) {
    let vault = vault_id(gate);
    let public = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    let party = PactParty {
        vault,
        key: public.to_stored().to_vec(),
    };
    let share = PactShare {
        place: Place::whole_world(vault),
        powers: [GuestPower::Read].into(),
    };
    (party, [share].into())
}

fn proof(gate: &Gate, terms: &PactTerms) -> PactProof {
    let key = gate.signing_key.unwrap();
    let sig = gate
        .keystore
        .sign(&key, PURPOSE_PACT_TERMS, &terms.signed_bytes())
        .unwrap();
    PactProof {
        vault: vault_id(gate),
        signature: sig.to_stored(),
    }
}

// Only the two precursors use the test commit door. Each knows the previous log heads.
fn precursor(gate: &mut Gate, ms: u64, kind: Name, payload: Vec<u8>) {
    let view = gate.store.snapshot();
    let key = gate.signing_key.unwrap();
    let signer = gate.keystore.public(&key).unwrap();
    let mut parents = log::heads(&view);
    parents.sort();
    let body = ActBody {
        vault: gate.folded.vault.vault(),
        kind: kind.clone(),
        payload,
        signer,
        seq: log::signer_seq(&view, &signer).unwrap().last + 1,
        parents,
        at: Moment(ms),
        actor: None,
    };
    let mut plan = plan_of(
        CallId::of(&[kind.as_str().as_bytes()]),
        kind,
        Holder::person(gate.folded.people.first_person().unwrap()),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    );
    plan.acts
        .push(SignedAct::sign(body, &gate.keystore, &key).unwrap());
    commit_at(gate, plan, at(ms)).unwrap();
}

fn live_pact(gate: &mut Gate, peer: &Gate) -> GuestGive {
    let opening = Id::of(Purpose::new("test.disconnect"), &[b"opening"]);
    let terms = PactTerms::new(opening, 1, disclosure(gate), disclosure(peer));
    let pact = terms.pact_id();
    let matched = PactSignedTerms {
        peer_vault: vault_id(peer),
        proofs: [proof(gate, &terms), proof(peer, &terms)],
        terms,
    };
    precursor(gate, 1500, act_kinds::PACT_MATCH, payload(&matched));
    let give = GuestGive {
        pact,
        guest: peer.folded.people.first_person().unwrap().0,
        powers: [GuestPower::Read].into(),
        place: Place::whole_world(vault_id(gate)),
    };
    precursor(gate, 1600, act_kinds::GUEST_GIVE, payload(&give));
    let live = gate.folded.grant.pact_view(&pact).unwrap();
    assert_eq!(live.state, PactState::Live);
    assert!(
        live.in_force
            .unwrap()
            .shows
            .iter()
            .all(|side| !side.is_empty())
    );
    give
}

fn check_end(gate: &Gate, receipt: Receipt, pact: PactId, peer_vault: Id) {
    let owner = gate.folded.people.first_person().unwrap();
    assert_eq!(receipt.verb, PACT_DISCONNECT);
    assert_eq!(receipt.actor, Holder::person(owner));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let [id] = receipt.acts.as_slice() else {
        panic!("one signed end")
    };
    let act = log::act(&gate.store.snapshot(), id).unwrap();
    assert_eq!(act.id(), *id);
    assert!(act.verify());
    assert_eq!(
        gate.folded.people.person_of_key(&act.body.signer),
        Some(owner)
    );
    assert_eq!(act.body.kind, act_kinds::PACT_END_V2);
    let end: PactEndV2 = postcard::from_bytes(&act.body.payload).unwrap();
    assert_eq!(end.peer_vault, peer_vault);
    assert_eq!(
        end.ending,
        PactEnding {
            pact,
            kind: PactEndKind::Disconnect
        }
    );
    assert_eq!(end.proof, None);
}

#[test]
fn grant_pact_disconnect() {
    check_declaration();
    let mut gate = with_probe();
    let peer = vault().open().unwrap();
    let (keys, key) = member(&mut gate);
    let GuestGive {
        pact, guest, place, ..
    } = live_pact(&mut gate, &peer);
    let read = |g: &Gate| judge_guest(pact, guest, GuestPower::Read, &place, &g.folded.grant);
    let grant = read(&gate).expect("the peer's guest can read");
    let status = |g: &Gate| g.folded.grant.pact(&pact).unwrap().guests[&grant].state;
    assert_eq!(status(&gate), GrantState::Standing);

    let heads = log::heads(&gate.store.snapshot());
    let unknown = PactId::of(&[b"unknown"]);
    let disconnect =
        |g: &mut Gate, ms, id, device| call(g, ms, PACT_DISCONNECT, payload(&id), device);
    refused(
        disconnect(&mut gate, 1700, unknown, None),
        words::UNKNOWN_PACT,
    );
    assert!(gate.folded.grant.pact(&unknown).is_none());
    refused(
        disconnect(&mut gate, 1800, pact, Some((&keys, key))),
        core_gate::words::OPENING_REQUIRED,
    );
    refused(
        disconnect(&mut gate, 1850, unknown, Some((&keys, key))),
        core_gate::words::OPENING_REQUIRED,
    );
    let guest_key = (&peer.keystore, peer.signing_key.unwrap());
    refused(
        disconnect(&mut gate, 1900, pact, Some(guest_key)),
        core_people::words::KEY_NOT_BOUND,
    );
    done(call(&mut gate, 2000, VIA_PACK, payload(&pact), None));
    assert_eq!(log::heads(&gate.store.snapshot()), heads);
    assert_eq!(read(&gate).unwrap(), grant);

    let (output, receipt) = done(disconnect(&mut gate, 2100, pact, None));
    assert!(output.is_empty());
    check_end(&gate, receipt, pact, vault_id(&peer));
    let ended = gate.folded.grant.pact_view(&pact).unwrap();
    assert_eq!(ended.state, PactState::Disconnected);
    assert_eq!(
        ended.in_force, None,
        "neither direction has effective shares"
    );
    assert_eq!(status(&gate), GrantState::Ended);
    assert_eq!(read(&gate).unwrap_err().word, words::PACT_NOT_STANDING);
}
