//! The Owner's labels are display text. Pair a computer and a phone through their Gates,
//! and keep the profiles, Grant holders and peer addresses as witnesses across a reopen.

use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::machine::{
    MachineArgs, MachineSeen, NameArgs, READ, REDEEM, REMOVE, SET_NAME, SET_RESIDENCE, SHOW_LINK,
    ShowLinkArgs,
};
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::words;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::Reach;
use core_machine::acts::{KIND_NAME_SET, KIND_PAIRED};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::rows::{TABLE_DISPLAY_NAME, TABLE_MACHINE};
use core_machine::{DeviceClass, MachineClass, MachineId, MachineStanding};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonKind, Presented};
use core_replica::path::{peer_proof_message, peer_proved};
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::{KeyHandle, Keystore};
use core_vault::log;
use serde::Serialize;
use tempfile::TempDir;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open(dir: &TempDir, start: Start, ms: u64) -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).unwrap(),
        compiled: vec![],
        bodies: vec![],
        ports: Ports::default(),
        start,
        first_person: "Ann".into(),
        times: at(ms),
    })
    .unwrap()
}

struct Caller(Keystore, KeyHandle);

fn call(
    gate: &mut Gate,
    caller: Option<&Caller>,
    verb: Name,
    args: &impl Serialize,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let t = at(ms);
    let presented = match caller {
        None => gate.present_signing_key(call, t).unwrap(),
        Some(Caller(keys, key)) => {
            let msg = gate.challenge_for(call, t).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: keys.public(key).unwrap(),
                signature: keys.sign(key, purpose, &msg).unwrap(),
            }
        }
    };
    let place = vault_place();
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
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
        place,
    };
    gate.call(req, t)
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done, got {other:?}"),
    }
}

fn pair(a: &mut Gate, b: &mut Gate) -> MachineId {
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: a.folded.people.first_person().unwrap(),
            class: MachineClass::Work,
        }),
        temporary: None,
    };
    let offered = done(call(a, None, SHOW_LINK, &link, 1100));
    let pin: ChallengeBoundPin = postcard::from_bytes(&offered).unwrap();
    let reply = b
        .answer_pairing_as(&pin, DeviceClass::Phone, at(1101))
        .unwrap();
    let id = postcard::from_bytes(&done(call(a, None, REDEEM, &reply, 1102))).unwrap();
    assert_eq!(MachineId(b.machine()), id);
    id
}

fn read(gate: &mut Gate, ms: u64) -> Vec<MachineSeen> {
    let bytes = done(call(gate, None, READ, &(), ms));
    postcard::from_bytes(&bytes).unwrap()
}

fn label(gate: &Gate, machine: MachineId) -> Option<String> {
    let key = RowKey::by_id(TABLE_DISPLAY_NAME, machine.0);
    let row = gate.store.snapshot().get(&key)?;
    Some(row.read_in_form().unwrap())
}

fn rename(gate: &mut Gate, machine: MachineId, text: &str, ms: u64) {
    let args = NameArgs {
        machine,
        name: text.into(),
    };
    let before = log::acts(&gate.store.snapshot());
    done(call(gate, None, SET_NAME, &args, ms));
    assert_eq!(label(gate, machine).as_deref(), Some(text.trim()));
    let after = log::acts(&gate.store.snapshot());
    assert_eq!(after.len(), before.len() + 1);
    let act = after.iter().find(|act| !before.contains(act)).unwrap();
    assert_eq!(act.body.kind, KIND_NAME_SET);
    assert!(act.verify());
    let owner = before
        .iter()
        .find(|act| act.body.kind == KIND_PAIRED)
        .unwrap();
    assert_eq!(act.body.signer, owner.body.signer);
    let signed: NameArgs = postcard::from_bytes(&act.body.payload).unwrap();
    assert_eq!(
        (signed.machine, signed.name.as_str()),
        (machine, text.trim())
    );
}

fn profiles(gate: &Gate) -> Vec<core_vault::SignedAct> {
    log::acts(&gate.store.snapshot())
        .into_iter()
        .filter(|act| act.body.kind != KIND_NAME_SET)
        .collect()
}

#[test]
fn labels_follow_ids_and_never_replace_them() {
    let disk = TempDir::new().unwrap();
    let other = TempDir::new().unwrap();
    let mut a = open(&disk, Start::OwnersKey, 1000);
    let mut b = open(&other, Start::Joining, 1001);
    let home = MachineId(a.machine());
    let phone = pair(&mut a, &mut b);
    assert_ne!(home, phone);
    let ids = a.folded.machine.everyone_in();
    let mut expected = read(&mut a, 1200);
    assert_eq!(expected.len(), 2);
    assert_eq!(expected.iter().map(|m| m.machine).collect::<Vec<_>>(), ids);
    for seen in &expected {
        let device = if seen.machine == phone {
            DeviceClass::Phone
        } else {
            DeviceClass::Computer
        };
        assert_eq!(seen.device, device);
        assert_eq!(seen.home, seen.machine == home);
        assert_eq!(seen.name, None);
        assert_eq!(label(&a, seen.machine), None);
        assert!(serde_json::to_value(seen).unwrap().get("name").is_none());
    }
    let signed = profiles(&a);
    let rows = a.store.snapshot().scan(&TABLE_MACHINE, b"");
    let grants = a.folded.grant.clone();
    assert_eq!(grants.standing_of(&Holder::machine(phone.0)).len(), 1);
    let route = peer_proof_message(home, phone, b"challenge");
    let proof = b.peer_signer().unwrap().sign(&route);

    let limit = "界".repeat(64);
    rename(&mut a, phone, &format!("  {limit}  "), 1300);
    let target = expected.iter_mut().find(|m| m.machine == phone).unwrap();
    target.name = Some(limit);
    assert_eq!(read(&mut a, 1301), expected);
    rename(&mut a, phone, "  Desk  ", 1400);
    let target = expected.iter_mut().find(|m| m.machine == phone).unwrap();
    target.name = Some("Desk".into());
    assert_eq!(read(&mut a, 1401), expected);
    drop(a);
    let mut a = open(&disk, Start::OwnersKey, 1500);
    assert_eq!(read(&mut a, 1501), expected);
    assert_eq!(label(&a, phone).as_deref(), Some("Desk"));
    rename(&mut a, home, "Desk", 1600);
    for seen in &mut expected {
        seen.name = Some("Desk".into());
    }
    let both = read(&mut a, 1601);
    assert_eq!(both, expected);
    for seen in &both {
        assert_eq!(serde_json::to_value(seen).unwrap()["name"], "Desk");
        let record = a.folded.machine.record(&seen.machine).unwrap();
        assert_eq!(MachineId::of_key(&record.key), seen.machine);
        assert_eq!(record.standing, MachineStanding::In);
    }
    assert_eq!(profiles(&a), signed);
    assert_eq!(a.store.snapshot().scan(&TABLE_MACHINE, b""), rows);
    assert_eq!(a.folded.grant, grants);
    let key = a.folded.machine.record(&phone).unwrap().key;
    assert!(peer_proved(
        MachineId(a.machine()),
        phone,
        b"challenge",
        &key,
        &proof
    ));

    // Only the signed acts travel. The other Gate builds its own rows from them.
    let sync = core_gate::receive::exchange_until_quiet(&mut a, &mut b, at(1650), 8);
    assert!(sync.quiet);
    assert_eq!(label(&b, home).as_deref(), Some("Desk"));
    assert_eq!(label(&b, phone).as_deref(), Some("Desk"));

    let removal = MachineArgs { machine: phone };
    done(call(&mut a, None, REMOVE, &removal, 1700));
    assert_eq!(label(&a, phone), None);
    expected.retain(|m| m.machine == home);
    assert_eq!(read(&mut a, 1701), expected);
    assert_eq!(
        refused(&mut a, None, phone, "Again", 1702),
        words::MACHINE_NOT_IN
    );
}

fn invite(gate: &mut Gate, kind: PersonKind, label: &str, ms: u64) -> Caller {
    let invite = InviteArgs {
        kind,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(call(gate, None, INVITE, &invite, ms));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let accepted = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        secret,
        label,
        vault_place(),
        at(ms + 1),
    );
    done(accepted.unwrap());
    assert_eq!(gate.folded.people.kind(&invited.person), Some(kind));
    assert!(!gate.folded.owners().contains(&invited.person));
    Caller(keys, key)
}

fn refused(
    gate: &mut Gate,
    caller: Option<&Caller>,
    machine: MachineId,
    name: &str,
    ms: u64,
) -> Name {
    let args = NameArgs {
        machine,
        name: name.into(),
    };
    let before = gate.store.snapshot();
    let answer = call(gate, caller, SET_NAME, &args, ms);
    let after = gate.store.snapshot();
    assert_eq!(log::acts(&after), log::acts(&before));
    assert_eq!(
        after.scan(&TABLE_DISPLAY_NAME, b""),
        before.scan(&TABLE_DISPLAY_NAME, b"")
    );
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected a direct refusal, got {other:?}"),
    }
}

#[test]
fn only_an_owner_can_set_a_well_formed_name_on_a_current_machine() {
    let disk = TempDir::new().unwrap();
    let mut a = open(&disk, Start::OwnersKey, 1000);
    let home = MachineId(a.machine());
    let human = invite(&mut a, PersonKind::Human, "Bob", 1100);
    let agent = invite(&mut a, PersonKind::Agent, "Scout", 1200);
    refused(&mut a, Some(&human), home, "Mine", 1300);
    refused(&mut a, Some(&agent), home, "Mine", 1301);
    let unknown = MachineId::of(&[b"not paired"]);
    assert_eq!(
        refused(&mut a, None, unknown, "New", 1302),
        words::MACHINE_NOT_IN
    );
    for (i, bad) in [" \t ", &"x".repeat(65), "a\nb", "a\u{7f}b"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            refused(&mut a, None, home, bad, 1400 + i as u64),
            words::INPUT_UNREADABLE
        );
    }
    assert_eq!(read(&mut a, 1500)[0].name, None);
}

#[test]
fn name_forms_and_risk_are_declared_at_the_same_door_as_residence() {
    let verbs = core_gate_bodies::core_body::all();
    let decl = |name| &verbs.iter().find(|v| v.decl.name == name).unwrap().decl;
    let name = decl(SET_NAME);
    let residence = decl(SET_RESIDENCE);
    let core_pack_api::Access::Write { class, .. } = &residence.access else {
        panic!("setting residence is a write");
    };
    assert_eq!(
        name.access,
        core_pack_api::Access::Write {
            class: class.clone(),
            undo: core_pack_api::Undo::ByVerb { verb: SET_NAME },
        }
    );
    assert_eq!(name.power, SET_NAME);
    assert_eq!(name.place, residence.place);
    assert_eq!(name.effects, residence.effects);
    assert_eq!(name.losses, residence.losses);
    assert_eq!(name.output, residence.output);
    let mut forms = FormNames::default();
    core_gate_bodies::forms::all(&mut forms);
    assert!(forms.twice().is_empty());
    let typed = Walked::Form(std::any::type_name::<NameArgs>());
    assert!(forms.0.contains(&(name.input.clone(), typed)));
    assert!(forms.names().contains(&name.output));
}
