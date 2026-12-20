//! The host Owner reads hosted guest grants in their pact namespaces apart from vault members.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::GuestPower::{Propose, Read};
use core_decls::grant::{
    Give, GrantId, GrantKind, Holder, OwnerAccess, PURPOSE_PACT_TERMS, PactEndKind, PactEnding,
    PactParty, PactProof, PactShare, PactState, PactTerms, Reach, powers,
};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::core_body::part_b::grant_hosted_guests::{HOSTED_GUESTS, HostedGuestRow};
use core_gate::core_body::part_b::people::{
    INVITE, InviteArgs, Invited, READ as PEOPLE_READ, WhoIsIn,
};
use core_gate::open::{OpenArgs, Start, StoreAt, plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd, Times};
use core_gate_read::types::{CoreAnswer, CoreFacts};
use core_grant::fold::{GuestGive, GuestTakeBack, payload};
use core_grant::pact::{PactEndV2, PactOffer, PactSignedTerms};
use core_grant::{GrantState, GuestGrant, act_kinds, judge_guest, words};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, InnerCall, Pin, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, View};
use core_scope::ScopeValue;
use core_secret::{KeyHandle, Keystore};
use core_vault::{ActBody, ActId, SignedAct, log};
use serde::Serialize;
use std::any::type_name;
use std::collections::BTreeSet;
use std::sync::Arc;

const VIA_PACK: Name = Name::new("probe.hosted_guests");

fn check_declaration() {
    let core = core_gate::tables::core_decl().unwrap();
    let expected = VerbDecl {
        power: HOSTED_GUESTS,
        ..VerbDecl::read(
            Name::new("grant.hosted_guests"),
            Name::new("grant.nothing"),
            Name::new("grant.hosted_guest_rows"),
        )
    };
    assert!(core.verbs.contains(&expected));
    assert!(!expected.is_write());
    assert!(expected.effects.is_empty());
    assert!(expected.losses.is_empty());

    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    let named: BTreeSet<Name> = core
        .verbs
        .into_iter()
        .flat_map(|v| [v.input, v.output])
        .collect();
    assert!(walked.twice().is_empty());
    assert_eq!(walked.names(), named);
    assert!(walked.0.contains(&(
        Name::new("grant.hosted_guest_rows"),
        Walked::Form(type_name::<Vec<HostedGuestRow>>()),
    )));
}

fn check_row_wire_shape(row: &HostedGuestRow) {
    // Exact postcard field order: (pact, peer_vault, pact_state, grant).
    let tuple = (row.pact, row.peer_vault, row.pact_state, row.grant.clone());
    assert_eq!(
        postcard::to_allocvec(row).unwrap(),
        postcard::to_allocvec(&tuple).unwrap()
    );
    // Exact named JSON keys for the FormWalker seam.
    let json = serde_json::to_value(row).unwrap();
    let obj = json.as_object().unwrap();
    assert_eq!(obj.len(), 4);
    assert!(obj.contains_key("pact"));
    assert!(obj.contains_key("peer_vault"));
    assert!(obj.contains_key("pact_state"));
    assert!(obj.contains_key("grant"));
    let back: HostedGuestRow = serde_json::from_value(json).unwrap();
    assert_eq!(back, *row);
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn test_id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.grant_hosted_guests"),
        &[label.as_bytes()],
    )
}

fn open(owner: &str) -> Gate {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1_000))
        .start(Start::OwnersKey)
        .first_person(owner)
        .open()
        .unwrap()
}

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
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let input = ActInput::default().encode();
        let InnerCall::Done(bytes) = core.call_verb(&HOSTED_GUESTS, &input) else {
            panic!("pack inner call to grant.hosted_guests must answer Applied empty list")
        };
        Ok(Answer {
            output: bytes,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("probe declares no hooks")
    }
}

fn open_with_probe(owner: &str) -> Gate {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(VIA_PACK, VIA_PACK, VIA_PACK));
    d.grant_asked.powers.insert(HOSTED_GUESTS);
    let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1_000))
        .start(Start::OwnersKey)
        .first_person(owner)
        .compiled(vec![d.clone()])
        .bodies(vec![Arc::new(Probe(d.pin()))])
        .open()
        .unwrap();
    call_raw(
        &mut gate,
        None,
        None,
        Name::new("pack.install"),
        d.encode(),
        1_020,
    )
    .unwrap();
    let report = gate.tick(at(1_030), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

fn party(gate: &Gate) -> PactParty {
    let key = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    PactParty {
        vault: gate.folded.vault.vault().unwrap().0,
        key: key.to_stored().to_vec(),
    }
}

fn commit(gate: &mut Gate, kind: Name, value: &impl Serialize, ms: u64) -> ActId {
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
    let act_id = act.id();
    let mut plan = plan_of(
        CallId::of(&[&act_id.0.to_stored()]),
        kind,
        Holder::person(gate.folded.people.first_person().unwrap()),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new(),
    );
    plan.acts.push(act);
    commit_at(gate, plan, at(ms)).unwrap();
    act_id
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

fn call_raw(
    gate: &mut Gate,
    device: Option<(&Keystore, KeyHandle)>,
    for_whom: Option<Holder>,
    verb: Name,
    args: Vec<u8>,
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
    let req = CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented,
        for_whom,
        place: vault_place(),
    };
    match gate.call(req, times) {
        CallAnswer::Done { output, receipt } => {
            assert_eq!(receipt.end, ReceiptEnd::Applied);
            if receipt.verb == HOSTED_GUESTS {
                assert!(receipt.acts.is_empty());
                assert!(receipt.changed.is_empty());
            }
            Ok(output)
        }
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        other => panic!("unexpected answer: {other:?}"),
    }
}

fn call(
    gate: &mut Gate,
    device: Option<(&Keystore, KeyHandle)>,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> Result<Vec<u8>, Name> {
    call_raw(
        gate,
        device,
        None,
        verb,
        postcard::to_allocvec(args).unwrap(),
        ms,
    )
}

fn read_hosted_guests(gate: &mut Gate, ms: u64) -> Vec<HostedGuestRow> {
    let bytes = call(gate, None, HOSTED_GUESTS, &(), ms).unwrap();
    postcard::from_bytes(&bytes).unwrap()
}

fn run_body_direct(
    gate: &Gate,
    actor: Holder,
    for_whom: Holder,
    called_by: Option<&Name>,
    owner_access: OwnerAccess,
    ms: u64,
) -> CoreAnswer {
    let verb = core_gate_bodies::core_body::all()
        .into_iter()
        .find(|v| v.decl.name == HOSTED_GUESTS)
        .expect("grant.hosted_guests registered");
    let times = at(ms);
    let view = gate.store.snapshot();
    let cx = ActContext {
        actor,
        for_whom,
        place: vault_place(),
        settings: Default::default(),
        at: times.recording,
        act: Id::of(
            Purpose::new("test.grant_hosted_guests.direct"),
            &[&ms.to_le_bytes()],
        ),
        scope: ScopeValue::nothing(actor.id, times.authority),
    };
    let input = ActInput::default().encode();
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| owner_access,
    };
    let answer = (verb.run)(&cx, &view, &input, &facts).expect("body must return Applied");
    assert!(answer.batch.is_empty());
    assert!(answer.acts.is_empty());
    answer
}

fn invite_member(gate: &mut Gate, label: &str, ms: u64) -> (PersonId, Keystore, KeyHandle) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let bytes = call(gate, None, INVITE, &invite, ms).unwrap();
    let handed: HandedValue = postcard::from_bytes(&bytes).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        "member joins",
        vault_place(),
        at(ms + 10),
    )
    .unwrap();
    assert!(matches!(joined, CallAnswer::Done { .. }));
    (invited.person, keys, key)
}

fn check_guests_not_members(
    home: &mut Gate,
    peer_a: &Gate,
    guest_ids: &[Id],
    grant_ids: &[GrantId],
) {
    let who_bytes = call(home, None, PEOPLE_READ, &(), 1_410).unwrap();
    let who: WhoIsIn = postcard::from_bytes(&who_bytes).unwrap();
    for guest in guest_ids {
        assert!(!who.people.iter().any(|(p, _)| p.0 == *guest));
        assert!(!home.folded.people.is_in(&PersonId(*guest)));
        assert!(!core_grant::is_owner(
            PersonId(*guest),
            &home.folded.grant,
            &home.folded.people,
        ));
    }

    // `grant.show` remains unchanged and never lists hosted guest grants.
    let shown_bytes = call(home, None, SHOW, &(), 1_420).unwrap();
    let shown: Shown = postcard::from_bytes(&shown_bytes).unwrap();
    for gid in grant_ids {
        assert!(!shown.grants.iter().any(|(g, _)| g.id == *gid));
    }

    // A peer guest key cannot call host Owner verbs or re-share through `grant.give`.
    let peer_device = Some((&peer_a.keystore, peer_a.signing_key.unwrap()));
    assert_eq!(
        call(home, peer_device, HOSTED_GUESTS, &(), 1_430),
        Err(core_people::words::KEY_NOT_BOUND)
    );
    let reshare = Give::new(
        Holder::person(PersonId(guest_ids[0])),
        None,
        [powers::READ].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    assert_eq!(
        call(home, peer_device, GIVE, &reshare, 1_440),
        Err(core_people::words::KEY_NOT_BOUND)
    );
}

fn check_non_owner_boundaries(
    home: &mut Gate,
    guest: Id,
    empty_bytes: &[u8],
    expected_rows: &[HostedGuestRow],
) {
    let owner = home.folded.people.first_person().unwrap();
    let (member, member_keys, member_key) = invite_member(home, "Member", 1_500);
    let member_dev = Some((&member_keys, member_key));

    // Own-name power check: a local member with only `powers::READ` is refused before lookup.
    let give = |powers: BTreeSet<Name>| {
        Give::new(
            Holder::person(member),
            None,
            powers,
            Reach::Vault,
            GrantKind::Ordinary,
        )
    };
    call(home, None, GIVE, &give([powers::READ].into()), 1_520).unwrap();
    assert_eq!(
        call(home, member_dev, HOSTED_GUESTS, &(), 1_530),
        Err(words::MISSING_POWER)
    );

    // Even when explicitly given `grant.hosted_guests`, a non-Owner gets Applied empty bytes.
    call(home, None, GIVE, &give([HOSTED_GUESTS].into()), 1_540).unwrap();
    let member_out = call(home, member_dev, HOSTED_GUESTS, &(), 1_550).unwrap();
    assert_eq!(member_out, empty_bytes);

    // Owner asking for another via Gate::call gets Applied empty bytes.
    let owner_for_other = call_raw(
        home,
        None,
        Some(Holder::person(member)),
        HOSTED_GUESTS,
        Vec::new(),
        1_560,
    )
    .unwrap();
    assert_eq!(owner_for_other, empty_bytes);

    // A pack body running inside the Owner's own call gets Applied empty bytes.
    let via_pack = call(home, None, VIA_PACK, &(), 1_570).unwrap();
    assert_eq!(via_pack, empty_bytes);

    // Direct body checks for every non-Owner caller class and OwnerAccess::SettingOpen.
    let pack_name = Name::new("probe");
    let non_owner_cases = [
        (
            Holder::person(member),
            Holder::person(member),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::person(PersonId(guest)),
            Holder::person(PersonId(guest)),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::person(PersonId(guest)),
            Holder::person(owner),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::machine(home.machine),
            Holder::machine(home.machine),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::pack(test_id("pack")),
            Holder::pack(test_id("pack")),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::person(owner),
            Holder::person(owner),
            Some(&pack_name),
            OwnerAccess::Closed,
        ),
        (
            Holder::person(owner),
            Holder::person(member),
            None,
            OwnerAccess::Closed,
        ),
        (
            Holder::person(member),
            Holder::person(owner),
            None,
            OwnerAccess::Closed,
        ),
    ];
    for (idx, (actor, for_whom, called_by, oa)) in non_owner_cases.into_iter().enumerate() {
        let ans = run_body_direct(home, actor, for_whom, called_by, oa, 1_600 + idx as u64);
        assert_eq!(
            ans.output, empty_bytes,
            "case {idx} must return empty vault bytes"
        );
    }

    // Direct Owner call returns the exact hosted guest rows.
    let direct_owner = run_body_direct(
        home,
        Holder::person(owner),
        Holder::person(owner),
        None,
        OwnerAccess::Direct,
        1_650,
    );
    let decoded: Vec<HostedGuestRow> = postcard::from_bytes(&direct_owner.output).unwrap();
    assert_eq!(decoded, expected_rows);

    // Direct member call with OwnerAccess::SettingOpen returns the same bytes as the direct Owner.
    let setting_open_member = run_body_direct(
        home,
        Holder::person(member),
        Holder::person(member),
        None,
        OwnerAccess::SettingOpen,
        1_651,
    );
    assert_eq!(setting_open_member.output, direct_owner.output);
}

#[test]
fn grant_hosted_guests() {
    check_declaration();
    let mut home = open_with_probe("Alice");
    let peer_a = open("Bob");
    let peer_b = open("Carol");

    // Empty vault baseline bytes.
    let empty_bytes = call(&mut home, None, HOSTED_GUESTS, &(), 1_050).unwrap();
    assert_eq!(
        empty_bytes,
        postcard::to_allocvec(&Vec::<HostedGuestRow>::new()).unwrap()
    );

    let place_a = Place::whole_world(test_id("world-a"));
    let place_b = Place::whole_world(test_id("world-b"));
    let peer_share = PactShare {
        place: Place::whole_world(test_id("peer-world")),
        powers: [Read].into(),
    };
    let ours = party(&home);
    let make_terms = |tag: &str, peer: &Gate, place: Place, powers: BTreeSet<_>| {
        PactTerms::new(
            test_id(tag),
            1,
            (ours.clone(), [PactShare { place, powers }].into()),
            (party(peer), [peer_share.clone()].into()),
        )
    };

    // An offered-only pact with no guest grants produces no rows.
    let offered_terms = make_terms("pact-offered", &peer_a, place_a, [Read].into());
    commit(
        &mut home,
        act_kinds::PACT_OFFER,
        &PactOffer {
            peer_vault: party(&peer_a).vault,
            terms: offered_terms,
        },
        1_080,
    );
    assert_eq!(
        call(&mut home, None, HOSTED_GUESTS, &(), 1_090).unwrap(),
        empty_bytes
    );

    let terms_a = make_terms("pact-a", &peer_a, place_a, [Read, Propose].into());
    let terms_a_conflict = make_terms("pact-a", &peer_a, place_a, [Read].into());
    let terms_b = make_terms("pact-b", &peer_b, place_b, [Read].into());
    let pact_a = terms_a.pact_id();
    let pact_b = terms_b.pact_id();
    match_terms(&mut home, &peer_a, &terms_a, 1_100);
    match_terms(&mut home, &peer_b, &terms_b, 1_120);

    let guest_a1 = peer_a.folded.people.first_person().unwrap().0;
    let guest_a2 = test_id("peer-a-second-guest");
    let guest_b1 = peer_b.folded.people.first_person().unwrap().0;

    let act_a1 = commit(
        &mut home,
        act_kinds::GUEST_GIVE,
        &GuestGive {
            pact: pact_a,
            guest: guest_a1,
            powers: [Read].into(),
            place: place_a,
        },
        1_200,
    );
    let act_a2 = commit(
        &mut home,
        act_kinds::GUEST_GIVE,
        &GuestGive {
            pact: pact_a,
            guest: guest_a2,
            powers: [Read, Propose].into(),
            place: place_a,
        },
        1_210,
    );
    let act_b1 = commit(
        &mut home,
        act_kinds::GUEST_GIVE,
        &GuestGive {
            pact: pact_b,
            guest: guest_b1,
            powers: [Read].into(),
            place: place_b,
        },
        1_220,
    );
    let gid_a1 = GrantId::of(&[&act_a1.0.to_stored()]);
    let gid_a2 = GrantId::of(&[&act_a2.0.to_stored()]);
    let gid_b1 = GrantId::of(&[&act_b1.0.to_stored()]);

    judge_guest(pact_a, guest_a1, Read, &place_a, &home.folded.grant).unwrap();
    judge_guest(pact_b, guest_b1, Read, &place_b, &home.folded.grant).unwrap();

    let mut expected = vec![
        HostedGuestRow {
            pact: pact_a,
            peer_vault: party(&peer_a).vault,
            pact_state: PactState::Live,
            grant: GuestGrant {
                id: gid_a1,
                guest: guest_a1,
                powers: [Read].into(),
                place: place_a,
                state: GrantState::Standing,
            },
        },
        HostedGuestRow {
            pact: pact_a,
            peer_vault: party(&peer_a).vault,
            pact_state: PactState::Live,
            grant: GuestGrant {
                id: gid_a2,
                guest: guest_a2,
                powers: [Read, Propose].into(),
                place: place_a,
                state: GrantState::Standing,
            },
        },
        HostedGuestRow {
            pact: pact_b,
            peer_vault: party(&peer_b).vault,
            pact_state: PactState::Live,
            grant: GuestGrant {
                id: gid_b1,
                guest: guest_b1,
                powers: [Read].into(),
                place: place_b,
                state: GrantState::Standing,
            },
        },
    ];
    expected.sort_by_key(|row| (row.pact, row.grant.id));

    let rows = read_hosted_guests(&mut home, 1_300);
    assert_eq!(rows, expected);
    check_row_wire_shape(&rows[0]);
    check_guests_not_members(
        &mut home,
        &peer_a,
        &[guest_a1, guest_a2, guest_b1],
        &[gid_a1, gid_a2, gid_b1],
    );
    check_non_owner_boundaries(&mut home, guest_a1, &empty_bytes, &expected);

    // Taking back one guest grant retains its row as `Ended` while the pact stays `Live`.
    commit(
        &mut home,
        act_kinds::GUEST_TAKE_BACK,
        &GuestTakeBack {
            pact: pact_a,
            grant: gid_a2,
        },
        1_700,
    );
    let after_end = read_hosted_guests(&mut home, 1_710);
    let row_a2 = after_end.iter().find(|r| r.grant.id == gid_a2).unwrap();
    assert_eq!(row_a2.pact_state, PactState::Live);
    assert_eq!(row_a2.grant.state, GrantState::Ended);
    let row_a1 = after_end.iter().find(|r| r.grant.id == gid_a1).unwrap();
    assert_eq!(row_a1.pact_state, PactState::Live);
    assert_eq!(row_a1.grant.state, GrantState::Standing);

    // Suspending pact_a keeps grant standing separate from pact status:
    // guest_a1 remains `Standing` in the row, while `judge_guest` refuses authorization.
    match_terms(&mut home, &peer_a, &terms_a_conflict, 1_800);
    let suspended = read_hosted_guests(&mut home, 1_810);
    let susp_a1 = suspended.iter().find(|r| r.grant.id == gid_a1).unwrap();
    assert_eq!(susp_a1.pact_state, PactState::Suspended);
    assert_eq!(susp_a1.grant.state, GrantState::Standing);
    assert_eq!(
        judge_guest(pact_a, guest_a1, Read, &place_a, &home.folded.grant)
            .unwrap_err()
            .word,
        words::PACT_NOT_STANDING
    );
    let susp_a2 = suspended.iter().find(|r| r.grant.id == gid_a2).unwrap();
    assert_eq!(susp_a2.pact_state, PactState::Suspended);
    assert_eq!(susp_a2.grant.state, GrantState::Ended);

    // Ending pact_a disconnects it and ends its standing guest grant, retaining all rows.
    commit(
        &mut home,
        act_kinds::PACT_END_V2,
        &PactEndV2 {
            peer_vault: party(&peer_a).vault,
            ending: PactEnding {
                pact: pact_a,
                kind: PactEndKind::Disconnect,
            },
            proof: None,
        },
        1_900,
    );
    let disconnected = read_hosted_guests(&mut home, 1_910);
    assert_eq!(disconnected.len(), 3);
    assert!(
        disconnected
            .windows(2)
            .all(|w| (w[0].pact, w[0].grant.id) < (w[1].pact, w[1].grant.id))
    );
    let disc_a1 = disconnected.iter().find(|r| r.grant.id == gid_a1).unwrap();
    assert_eq!(disc_a1.pact_state, PactState::Disconnected);
    assert_eq!(disc_a1.grant.state, GrantState::Ended);
    let live_b1 = disconnected.iter().find(|r| r.grant.id == gid_b1).unwrap();
    assert_eq!(live_b1.pact_state, PactState::Live);
    assert_eq!(live_b1.grant.state, GrantState::Standing);
}
