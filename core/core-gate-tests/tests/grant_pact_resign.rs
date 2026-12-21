//! A re-signing goes through the Gate, including the two proof checks in the signed-act fold.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects};
use core_decls::grant::{
    GuestPower::{self, Propose, Read},
    Holder, PURPOSE_PACT_TERMS, PactParty, PactProof, PactShare, PactState, PactTerms,
};
use core_decls::setting::Loss;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::{
    self,
    people::{INVITE, InviteArgs, Invited},
};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd, Times};
use core_grant::fold::{self, Give, GuestGive, PactEnd};
use core_grant::pact::{PactOffer, PactSignedTerms};
use core_grant::words::{
    GUEST_NEVER_WIDENS, PACT_NOT_STANDING, PACT_PROOF_INVALID, PACT_TERMS_MALFORMED, UNKNOWN_PACT,
};
use core_grant::{GrantKind, Reach, act_kinds, judge_guest};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonKind, Presented};
use core_rows::scope::Moment;
use core_rows::store::{Batch, View};
use core_secret::Keystore;
use core_vault::{ActBody, SignedAct, log};
use serde::Serialize;
use std::sync::Arc;

const RESIGN: Name = Name::new("grant.pact_resign");
const ARGS: Name = Name::new("grant.pact_resign_args");
const RELAY: Name = Name::new("probe.relay");

fn declaration() {
    let decl = core_gate::tables::core_decl().unwrap();
    let verb = decl.verbs.iter().find(|v| v.name == RESIGN).unwrap();
    let expected = VerbDecl {
        losses: vec![Loss::SecretLeaving],
        ..VerbDecl::write(
            RESIGN,
            ARGS,
            Name::new("grant.nothing"),
            classes::WIDEN_OTHERS_GRANT,
            Undo::OneWay,
            &[part_b::effects::GRANTS, effects::WORLD_WIDENING],
        )
    };
    assert_eq!(verb, &expected);
    let mut forms = FormNames::default();
    core_gate_bodies::forms::all(&mut forms);
    // The core walk lists verb forms. The declaration also names separate port protocols.
    let named = decl
        .verbs
        .into_iter()
        .flat_map(|v| [v.input, v.output])
        .collect();
    assert!(forms.twice().is_empty());
    assert_eq!(forms.names(), named);
    let signed = Walked::Form(std::any::type_name::<PactSignedTerms>());
    assert!(forms.0.contains(&(ARGS, signed)));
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

fn call(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>, caller: Option<&Gate>) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let device = caller.unwrap_or(gate);
    let key = device.signing_key.unwrap();
    let message = gate.challenge_for(call, at(ms)).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let presented = Presented::Key {
        key: device.keystore.public(&key).unwrap(),
        signature: device.keystore.sign(&key, purpose, &message).unwrap(),
    };
    let req = CallReq {
        call,
        verb,
        presented,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        for_whom: None,
        place: vault_place(),
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected the act to count: {answer:?}")
    };
    output
}

fn refused(
    gate: &mut Gate,
    ms: u64,
    verb: Name,
    signed: &PactSignedTerms,
    caller: Option<&Gate>,
    word: Name,
) {
    let before = gate.folded.grant.clone();
    let answer = call(gate, ms, verb, fold::payload(signed), caller);
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("expected {word}: {answer:?}")
    };
    assert_eq!(refusal.word, word, "{refusal}");
    assert_eq!(
        gate.folded.grant, before,
        "a refusal must not change any pact"
    );
}

fn owner_refused(gate: &mut Gate, ms: u64, signed: &PactSignedTerms, word: Name) {
    refused(gate, ms, RESIGN, signed, None, word);
}

/// Even with its own Grant, a pack inside an Owner call cannot decide for the Owner.
struct Relay(Pin);

impl CompiledBody for Relay {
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
        match core.call_verb(&RESIGN, input) {
            InnerCall::Refused(r) => Err(r),
            other => panic!("a nested re-signing must be refused: {other:?}"),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_relay() -> Gate {
    let mut pack = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    pack.body = BodyForm::Compiled;
    let effect = Name::new("probe.forward");
    pack.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    pack.verbs.push(VerbDecl::write(
        RELAY,
        RELAY,
        RELAY,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[effect],
    ));
    pack.grant_asked.powers.insert(RESIGN);
    let mut gate = vault()
        .compiled(vec![pack.clone()])
        .bodies(vec![Arc::new(Relay(pack.pin()))])
        .open()
        .unwrap();
    done(call(
        &mut gate,
        1100,
        Name::new("pack.install"),
        pack.encode(),
        None,
    ));
    let report = gate.tick(at(1150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// Sign the Owner's next precursor over the actual log heads. The commit door folds it.
fn commit(gate: &mut Gate, ms: u64, kind: Name, payload: &impl Serialize) {
    let key = gate.signing_key.unwrap();
    let signer = gate.keystore.public(&key).unwrap();
    let view = gate.store.snapshot();
    let body = ActBody {
        vault: gate.folded.vault.vault(),
        kind: kind.clone(),
        payload: fold::payload(payload),
        signer,
        seq: log::signer_seq(&view, &signer).unwrap().last + 1,
        parents: log::heads(&view),
        at: Moment(ms),
        actor: None,
    };
    let act = SignedAct::sign(body, &gate.keystore, &key).unwrap();
    let id = act.id();
    // The log records a counted end as a proof of the loss of standing.
    let expected = if kind == act_kinds::PACT_END {
        log::Verdict::Proved
    } else {
        log::Verdict::Counted
    };
    let mut plan = plan_of(
        CallId::of(&[&id.0.to_stored()]),
        kind,
        Holder::person(gate.folded.people.first_person().unwrap()),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    );
    plan.acts.push(act);
    commit_at(gate, plan, at(ms)).unwrap();
    assert_eq!(log::verdict(&gate.store.snapshot(), &id), Some(expected));
}

fn party(gate: &Gate) -> PactParty {
    let key = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    PactParty {
        vault: gate.folded.vault.vault().unwrap().0,
        key: key.to_stored().to_vec(),
    }
}

fn signed(here: &Gate, peer: &Gate, epoch: u64, powers: &[GuestPower]) -> PactSignedTerms {
    let share = PactShare {
        place: vault_place(),
        powers: powers.iter().copied().collect(),
    };
    let terms = PactTerms::new(
        Id::of(Purpose::new("test.pact"), &[b"opening"]),
        epoch,
        (party(here), [share].into()),
        (party(peer), Default::default()),
    );
    let message = terms.signed_bytes();
    let proofs = [here, peer].map(|gate| PactProof {
        vault: gate.folded.vault.vault().unwrap().0,
        signature: gate
            .keystore
            .sign(&gate.signing_key.unwrap(), PURPOSE_PACT_TERMS, &message)
            .unwrap()
            .to_stored(),
    });
    PactSignedTerms {
        peer_vault: proofs[1].vault,
        terms,
        proofs,
    }
}

fn live(gate: &Gate, signed: &PactSignedTerms) {
    let view = gate
        .folded
        .grant
        .pact_view(&signed.terms.pact_id())
        .unwrap();
    assert_eq!(view.state, PactState::Live);
    assert_eq!(view.epoch, signed.terms.epoch);
    assert_eq!(view.ceiling.as_ref(), Some(&signed.terms));
    assert_eq!(view.in_force, view.ceiling);
}

/// A local membership with the verb's explicit power is still not ownership.
fn admit_non_owner(gate: &mut Gate, device: &Gate) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "Member".into(),
        lasts: 60_000,
        by_link: true,
        asks_account: false,
    };
    let output = done(call(gate, 2000, INVITE, fold::payload(&invite), None));
    let link: HandedValue = postcard::from_bytes(&output).unwrap();
    let invited: Invited = postcard::from_bytes(&link.answer).unwrap();
    done(
        accept_on_own_proof(
            gate,
            &device.keystore,
            &device.signing_key.unwrap(),
            invited.invitation,
            link.value.as_slice().try_into().unwrap(),
            "join",
            vault_place(),
            at(2100),
        )
        .unwrap(),
    );
    let give = Give {
        holder: Holder::person(invited.person),
        role: Some(core_decls::grant::roles::MEMBER),
        powers: [RESIGN].into(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    commit(gate, 2200, act_kinds::GIVE, &give);
}

fn check_callers(gate: &mut Gate, peer: &Gate, widened: &PactSignedTerms) -> GuestGive {
    let guest = GuestGive {
        pact: widened.terms.pact_id(),
        guest: peer.folded.people.first_person().unwrap().0,
        powers: [Read, Propose].into(),
        place: vault_place(),
    };
    commit(gate, 1600, act_kinds::GUEST_GIVE, &guest);
    judge_guest(
        guest.pact,
        guest.guest,
        Read,
        &guest.place,
        &gate.folded.grant,
    )
    .unwrap();
    refused(
        gate,
        1700,
        RESIGN,
        widened,
        Some(peer),
        core_people::words::KEY_NOT_BOUND,
    );
    refused(gate, 1800, RELAY, widened, None, part_b::words::OWNERS_ONLY);
    admit_non_owner(gate, peer);
    refused(
        gate,
        2300,
        RESIGN,
        widened,
        Some(peer),
        core_gate::words::OPENING_REQUIRED,
    );
    guest
}

fn check_approvals(
    gate: &mut Gate,
    peer: &Gate,
    first: &PactSignedTerms,
    widened: &PactSignedTerms,
) {
    let mut wrong_peer = widened.clone();
    wrong_peer.peer_vault = first.proofs[0].vault;
    owner_refused(gate, 2400, &wrong_peer, PACT_TERMS_MALFORMED);

    let mut reused = widened.clone();
    reused.proofs[0] = first.proofs[0].clone();
    owner_refused(gate, 2500, &reused, PACT_PROOF_INVALID);

    let mut different_scope = widened.clone();
    different_scope.proofs[1] = signed(gate, peer, 2, &[Read]).proofs[1].clone();
    owner_refused(gate, 2600, &different_scope, PACT_PROOF_INVALID);
}

fn widen(gate: &mut Gate, widened: &PactSignedTerms, guest: &GuestGive) {
    let propose = |gate: &Gate| {
        judge_guest(
            guest.pact,
            guest.guest,
            Propose,
            &guest.place,
            &gate.folded.grant,
        )
    };
    assert_eq!(propose(gate).unwrap_err().word, GUEST_NEVER_WIDENS);
    let payload = fold::payload(widened);
    let output = done(call(gate, 2700, RESIGN, payload.clone(), None));
    assert!(output.is_empty());
    live(gate, widened);
    propose(gate).expect("the new signed ceiling now permits proposing");
    let view = gate.store.snapshot();
    let heads = log::heads(&view);
    assert_eq!(heads.len(), 1);
    let act = log::act(&view, &heads[0]).unwrap();
    assert!(act.verify());
    assert_eq!(act.body.kind, act_kinds::PACT_RESIGN);
    assert_eq!(act.body.payload, payload);
    assert_eq!(log::verdict(&view, &act.id()), Some(log::Verdict::Counted));
}

#[test]
fn grant_pact_resign() {
    declaration();
    let mut gate = with_relay();
    let peer = vault().open().unwrap();
    let first = signed(&gate, &peer, 1, &[Read]);
    let widened = signed(&gate, &peer, 2, &[Read, Propose]);
    let pact = first.terms.pact_id();
    assert_eq!(pact, widened.terms.pact_id());
    owner_refused(&mut gate, 1200, &widened, UNKNOWN_PACT);
    let offer = PactOffer {
        peer_vault: widened.peer_vault,
        terms: widened.terms.clone(),
    };
    commit(&mut gate, 1300, act_kinds::PACT_OFFER, &offer);
    owner_refused(&mut gate, 1400, &widened, PACT_NOT_STANDING);
    commit(&mut gate, 1500, act_kinds::PACT_MATCH, &first);
    live(&gate, &first);

    let guest = check_callers(&mut gate, &peer, &widened);
    check_approvals(&mut gate, &peer, &first, &widened);
    widen(&mut gate, &widened, &guest);

    // Both proofs are valid, but the fold alone would accept a second epoch 2.
    let equal = signed(&gate, &peer, 2, &[Read]);
    owner_refused(&mut gate, 2800, &equal, PACT_TERMS_MALFORMED);
    owner_refused(&mut gate, 2900, &first, PACT_TERMS_MALFORMED);
    live(&gate, &widened);
    commit(&mut gate, 3000, act_kinds::PACT_END, &PactEnd { pact });
    let ended = gate.folded.grant.pact_view(&pact).unwrap();
    assert!(ended.state.is_ended());
    assert!(ended.ceiling.is_none());
    let third = signed(&gate, &peer, 3, &[Read, Propose]);
    owner_refused(&mut gate, 3100, &third, PACT_NOT_STANDING);
}
