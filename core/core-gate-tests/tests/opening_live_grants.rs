//! Live Grant openings through the Gate, with separate authority and recording clocks.

use core_base::register::Name;
use core_decls::grant::{Holder, keys, owner_open_key, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::grant::{GIVE, GrantOpening, SHOW, Shown, TAKE_BACK};
use core_gate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Reach, setting_key_power};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonKind, Presented};
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;

fn times(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms + 100),
    }
}

fn open(start: Start) -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![],
        bodies: vec![],
        ports: Ports::default(),
        start,
        first_person: "Owner".into(),
        times: times(1000),
    })
    .unwrap()
}

struct Device(Keystore, KeyHandle);

fn call(
    gate: &mut Gate,
    device: Option<&Device>,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> Vec<u8> {
    let place = vault_place();
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let t = times(ms);
    let presented = match device {
        Some(Device(keys, key)) => Presented::Key {
            key: keys.public(key).unwrap(),
            signature: keys
                .sign(
                    key,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &gate.challenge_for(call, t).message(),
                )
                .unwrap(),
        },
        None => gate
            .present_signing_key(call, t)
            .unwrap_or(Presented::OneMachine),
    };
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    }
    .encode();
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    match gate.call(req, t) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected a completed call: {other:?}"),
    }
}

fn reader(gate: &mut Gate) -> (Holder, Option<Device>) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "Reader".into(),
        lasts: 86_400_000,
        by_link: gate.folded.rooted,
        asks_account: false,
    };
    let bytes = call(gate, None, INVITE, &invite, 1100);
    if !gate.folded.rooted {
        let invited: Invited = postcard::from_bytes(&bytes).unwrap();
        let args = InvitationArgs {
            invitation: invited.invitation,
        };
        call(gate, None, ACCEPT, &args, 1200);
        return (Holder::person(invited.person), None);
    }
    let handed: HandedValue = postcard::from_bytes(&bytes).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let accepted = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        "reader joins",
        vault_place(),
        times(1200),
    );
    assert!(matches!(accepted.unwrap(), CallAnswer::Done { .. }));
    (Holder::person(invited.person), Some(Device(keys, key)))
}

fn show(gate: &mut Gate, ms: u64) -> Shown {
    postcard::from_bytes(&call(gate, None, SHOW, &(), ms)).unwrap()
}

fn edge(grant: GrantId, key: &Name, ms: u64) -> GrantOpening {
    GrantOpening {
        grant,
        key: key.clone(),
        since: Some(Moment(ms)),
    }
}

fn check_wire(shown: &Shown) {
    let legacy = postcard::to_allocvec(&(&shown.grants, &shown.ends)).unwrap();
    let old: Shown = postcard::from_bytes(&legacy).unwrap();
    assert!(old.openings.is_empty());
    assert_eq!(old.grants, shown.grants);
    assert_eq!(old.ends, shown.ends);
    let mut bytes = postcard::to_allocvec(shown).unwrap();
    assert!(bytes.starts_with(&legacy));
    assert_eq!(postcard::from_bytes::<Shown>(&bytes).unwrap(), *shown);
    bytes.pop();
    assert!(postcard::from_bytes::<Shown>(&bytes).is_err());
    let mut json = serde_json::to_value(shown).unwrap();
    assert_eq!(
        json["openings"],
        serde_json::to_value(&shown.openings).unwrap()
    );
    json.as_object_mut().unwrap().remove("openings");
    assert_eq!(serde_json::from_value::<Shown>(json).unwrap(), old);
}

fn narrow(gate: &mut Gate, grant: GrantId, key: &Name, at: Reach, ms: u64) {
    use core_gate::tick::{CoreCommit, land};
    use core_grant::{act_kinds, fold, rows};
    let change = fold::Narrow {
        grant,
        at,
        removes: [setting_key_power(key).unwrap()].into(),
        lower_maxima: Default::default(),
    };
    let place = vault_place();
    let (next, batch) = rows::apply_on_one_machine(
        &gate.store.snapshot(),
        &gate.folded.grant,
        gate.folded.people.first_person(),
        &act_kinds::NARROW,
        &fold::payload(&change),
        CallId::of(&[&ms.to_le_bytes()]).0,
        Moment(ms),
        &gate.folded.people,
        gate.folded.role_value(),
        &core_scope::ParentChain::alone(place),
        &place,
    )
    .unwrap();
    let commit = CoreCommit::new(gate, act_kinds::NARROW, &ms.to_le_bytes()).batch(batch);
    land(gate, commit, times(ms)).unwrap();
    gate.folded.grant = next;
}

fn check_cuts(gate: &mut Gate, id: GrantId, key: &Name) {
    let cut = Reach::At(vault_place());
    narrow(gate, id, key, cut, 2000);
    let partial = show(gate, 2100);
    assert_eq!(partial.openings, [edge(id, key, 1500)]);
    let (grant, _) = partial.grants.iter().find(|(g, _)| g.id == id).unwrap();
    assert_eq!(grant.narrowings[0].at, cut);
    assert!(
        grant.narrowings[0]
            .removes
            .contains(&setting_key_power(key).unwrap())
    );
    narrow(gate, id, key, Reach::Vault, 2200);
    assert!(show(gate, 2300).openings.is_empty());
}

fn check_projection(start: Start) {
    let mut gate = open(start);
    let (holder, device) = reader(&mut gate);
    let receipts = owner_open_key("vault.receipts").unwrap();
    let memory = owner_open_key("memory.owner_access").unwrap();
    let unknown = owner_open_key("vault.nonexistent").unwrap();
    let powers = [
        powers::READ,
        setting_key_power(&receipts).unwrap(),
        setting_key_power(&unknown).unwrap(),
        setting_key_power(&keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS).unwrap(),
        memory.clone(),
    ];
    let give = Give::new(
        holder,
        None,
        powers.into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    call(&mut gate, None, GIVE, &give, 1300);
    let first = gate.folded.grant.standing_of(&holder)[0].id;
    assert_eq!(
        show(&mut gate, 1350).openings,
        [edge(first, &receipts, 1300)]
    );

    let mut wider = give.clone().widening(first);
    wider.powers.insert(setting_key_power(&memory).unwrap());
    call(&mut gate, None, GIVE, &wider, 1400);
    call(&mut gate, None, GIVE, &give, 1500);
    let grants = gate.folded.grant.standing_of(&holder);
    let second = grants.iter().find(|g| g.id != first).unwrap().id;
    let mut expected = [
        edge(first, &memory, 1400),
        edge(first, &receipts, 1300),
        edge(second, &receipts, 1500),
    ];
    expected.sort_by_key(|e| (e.grant, e.key.clone()));
    let mut shown = show(&mut gate, 1600);
    assert_eq!(shown.openings, expected);
    check_wire(&shown);
    if let Some(device) = device {
        shown.openings.clear();
        let bytes = call(&mut gate, Some(&device), SHOW, &(), 1700);
        assert_eq!(bytes, postcard::to_allocvec(&shown).unwrap());
    }
    call(&mut gate, None, TAKE_BACK, &TakeBack { grant: first }, 1800);
    let after = show(&mut gate, 1900);
    assert_eq!(after.openings, [edge(second, &receipts, 1500)]);
    assert_eq!(after.ends[0].grant, first);
    if !gate.folded.rooted {
        check_cuts(&mut gate, second, &receipts);
    }
}

#[test]
fn opening_live_grants() {
    check_projection(Start::OwnersKey);
    check_projection(Start::NoRootYet);
}
