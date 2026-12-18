//! The Owner sees the signed ceiling, effective shares and pending offers separately.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::GuestPower::{Propose, Read};
use core_decls::grant::{
    Give, GrantKind, Holder, PURPOSE_PACT_TERMS, PactEndKind, PactEnding, PactId, PactParty,
    PactProof, PactShare, PactState, PactTerms, PactView, Reach, powers,
};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::grant_pact_scoped::PACT_SCOPED;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd, Times};
use core_grant::fold::{GuestGive, payload};
use core_grant::pact::{PactEndV2, PactNarrow, PactOffer, PactSignedTerms};
use core_grant::{act_kinds, words};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActInput, VerbDecl};
use core_people::{PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::Batch;
use core_secret::{KeyHandle, Keystore};
use core_vault::{ActBody, SignedAct, log};
use serde::Serialize;
use std::any::type_name;

fn check_declaration() {
    let core = core_gate::tables::core_decl().unwrap();
    let query = Name::new("grant.pact_query");
    let view = Name::new("grant.pact_view");
    let read = VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(Name::new("grant.pact_scoped"), query.clone(), view.clone())
    };
    assert!(core.verbs.contains(&read));
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let named = core.verbs.into_iter().flat_map(|v| [v.input, v.output]);
    assert!(walked.twice().is_empty());
    assert_eq!(walked.names(), named.collect());
    assert!(
        walked
            .0
            .contains(&(query, Walked::Form(type_name::<PactId>())))
    );
    assert!(
        walked
            .0
            .contains(&(view, Walked::Form(type_name::<Option<PactView>>())))
    );
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open(owner: &str) -> Gate {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1_000))
        .start(Start::OwnersKey)
        .first_person(owner)
        .open()
        .unwrap()
}

fn party(gate: &Gate) -> PactParty {
    let key = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    PactParty {
        vault: gate.folded.vault.vault().unwrap().0,
        key: key.to_stored().to_vec(),
    }
}

fn match_terms(home: &mut Gate, peer: &Gate, terms: &PactTerms, ms: u64) {
    let bytes = terms.signed_bytes();
    let proof = |gate: &Gate| {
        let key = gate.signing_key.unwrap();
        let signature = gate
            .keystore
            .sign(&key, PURPOSE_PACT_TERMS, &bytes)
            .unwrap();
        PactProof {
            vault: party(gate).vault,
            signature: signature.to_stored(),
        }
    };
    let signed = PactSignedTerms {
        peer_vault: party(peer).vault,
        terms: terms.clone(),
        proofs: [proof(home), proof(peer)],
    };
    commit(home, act_kinds::PACT_MATCH, &signed, ms);
}

/// Append one precursor as the local Owner, after the log's actual heads.
fn commit(gate: &mut Gate, kind: Name, value: &impl Serialize, ms: u64) {
    let key = gate.signing_key.unwrap();
    let signer = gate.keystore.public(&key).unwrap();
    let view = gate.store.snapshot();
    let mut parents = log::heads(&view);
    parents.sort();
    let body = ActBody {
        vault: gate.folded.vault.vault(),
        kind: kind.clone(),
        payload: payload(value),
        signer,
        seq: log::signer_seq(&view, &signer).unwrap().last + 1,
        parents,
        at: Moment(ms),
        actor: None,
    };
    let act = SignedAct::sign(body, &gate.keystore, &key).unwrap();
    let mut plan = plan_of(
        CallId::of(&[&act.id().0.to_stored()]),
        kind,
        Holder::person(gate.folded.people.first_person().unwrap()),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    );
    plan.acts.push(act);
    commit_at(gate, plan, at(ms)).unwrap();
}

/// The local Owner unless a caller signs the Gate's challenge on their own device.
fn call(
    gate: &mut Gate,
    device: Option<(&Keystore, KeyHandle)>,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> Result<Vec<u8>, Name> {
    let call = CallId::of(&[&ms.to_le_bytes()]);
    let times = at(ms);
    let (keys, key) = device.unwrap_or((&gate.keystore, gate.signing_key.unwrap()));
    let message = gate.challenge_for(call, times).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let presented = Presented::Key {
        key: keys.public(&key).unwrap(),
        signature: keys.sign(&key, purpose, &message).unwrap(),
    };
    let input = ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place: vault_place(),
    };
    match gate.call(req, times) {
        CallAnswer::Done { output, receipt } => {
            assert_eq!(receipt.end, ReceiptEnd::Applied);
            if receipt.verb == PACT_SCOPED {
                assert!(receipt.acts.is_empty());
                assert!(receipt.changed.is_empty());
            }
            Ok(output)
        }
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        other => panic!("unexpected answer: {other:?}"),
    }
}

fn read(gate: &mut Gate, pact: PactId, ms: u64) -> PactView {
    let output = call(gate, None, PACT_SCOPED, &pact, ms).unwrap();
    postcard::from_bytes::<Option<PactView>>(&output)
        .unwrap()
        .expect("the Owner sees this pact")
}

fn check_guest(home: &mut Gate, peer: &Gate, pact: PactId, place: Place) {
    let guest = peer.folded.people.first_person().unwrap().0;
    let give = GuestGive {
        pact,
        guest,
        place,
        powers: [Read].into(),
    };
    commit(home, act_kinds::GUEST_GIVE, &give, 1_600);
    core_grant::judge_guest(pact, guest, Read, &place, &home.folded.grant).unwrap();
    let device = Some((&peer.keystore, peer.signing_key.unwrap()));
    let answer = call(home, device, PACT_SCOPED, &pact, 1_610);
    assert_eq!(answer, Err(core_people::words::KEY_NOT_BOUND));
}

fn check_non_owner(home: &mut Gate, peer: &Gate, pact: PactId) {
    let unknown = PactId::of(&[b"unknown"]);
    let absent = call(home, None, PACT_SCOPED, &unknown, 1_650).unwrap();
    assert_eq!(absent, postcard::to_allocvec(&None::<PactView>).unwrap());

    // Bind the guest's key locally so the same caller can reach the read as a member.
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "Reader".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let bytes = call(home, None, INVITE, &invite, 1_700).unwrap();
    let link: HandedValue = postcard::from_bytes(&bytes).unwrap();
    let invited: Invited = postcard::from_bytes(&link.answer).unwrap();
    let keys = &peer.keystore;
    let key = peer.signing_key.unwrap();
    let joined = accept_on_own_proof(
        home,
        keys,
        &key,
        invited.invitation,
        link.value.as_slice().try_into().unwrap(),
        "reader joins",
        vault_place(),
        at(1_710),
    )
    .unwrap();
    assert!(matches!(joined, CallAnswer::Done { .. }));
    let give = |power| {
        Give::new(
            Holder::person(invited.person),
            None,
            [power].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        )
    };
    let device = Some((keys, key));
    // The guest grant is not the local READ power.
    assert_eq!(
        call(home, device, PACT_SCOPED, &pact, 1_715),
        Err(words::MISSING_POWER)
    );
    call(home, None, GIVE, &give(powers::READ), 1_720).unwrap();
    assert_eq!(
        call(home, device, PACT_SCOPED, &pact, 1_730).unwrap(),
        absent
    );

    // Even an explicit grant by name cannot make this reader the Owner.
    call(home, None, GIVE, &give(PACT_SCOPED), 1_740).unwrap();
    assert_eq!(
        call(home, device, PACT_SCOPED, &pact, 1_750).unwrap(),
        absent
    );
    assert_eq!(
        call(home, device, PACT_SCOPED, &unknown, 1_760).unwrap(),
        absent
    );
}

#[test]
fn grant_pact_scoped() {
    check_declaration();
    let (mut home, peer) = (open("Alice"), open("Bob"));
    let peer_vault = party(&peer).vault;
    let id = |s: &str| Id::of(Purpose::new("test.grant_pact_scoped"), &[s.as_bytes()]);
    let place = Place::whole_world(id("ours"));
    let theirs = PactShare {
        place: Place::whole_world(id("theirs")),
        powers: [Read].into(),
    };
    let ours = party(&home);
    let terms = |epoch, powers| {
        PactTerms::new(
            id("opening"),
            epoch,
            (ours.clone(), [PactShare { place, powers }].into()),
            (party(&peer), [theirs.clone()].into()),
        )
    };
    let ceiling = terms(1, [Read, Propose].into());
    let narrowed = terms(1, [Read].into());
    let offered = terms(2, [Propose].into());
    let pact = ceiling.pact_id();
    let offer = |terms| PactOffer { peer_vault, terms };
    commit(
        &mut home,
        act_kinds::PACT_OFFER,
        &offer(ceiling.clone()),
        1_050,
    );
    let pending = read(&mut home, pact, 1_060);
    assert_eq!((pending.state, pending.epoch), (PactState::Offered, 0));
    assert_eq!(pending.in_force, None);
    assert_eq!(pending.offered, vec![ceiling.clone()]);

    match_terms(&mut home, &peer, &ceiling, 1_100);
    let narrow = PactNarrow {
        peer_vault,
        terms: narrowed.clone(),
        proof: None,
    };
    commit(&mut home, act_kinds::PACT_NARROW, &narrow, 1_200);
    commit(
        &mut home,
        act_kinds::PACT_OFFER,
        &offer(offered.clone()),
        1_300,
    );

    let live = read(&mut home, pact, 1_400);
    assert_eq!(live.pact, pact);
    assert_eq!(live.peer_vault, peer_vault);
    assert_eq!((live.state, live.epoch), (PactState::Live, 1));
    assert_eq!(live.ceiling, Some(ceiling));
    assert_eq!(live.in_force, Some(narrowed.clone()));
    assert_eq!(live.offered, vec![offered]);
    check_guest(&mut home, &peer, pact, place);
    check_non_owner(&mut home, &peer, pact);

    // Two different matches of the same epoch suspend it. An end then outranks both.
    match_terms(&mut home, &peer, &narrowed, 1_800);
    let conflict = read(&mut home, pact, 1_810);
    assert_eq!(conflict.state, PactState::Suspended);
    assert_eq!(conflict.in_force, None);
    let end = PactEndV2 {
        peer_vault,
        ending: PactEnding {
            pact,
            kind: PactEndKind::Disconnect,
        },
        proof: None,
    };
    commit(&mut home, act_kinds::PACT_END_V2, &end, 1_900);
    let ended = read(&mut home, pact, 1_910);
    assert_eq!(ended.state, PactState::Disconnected);
    assert_eq!(ended.in_force, None);
}
