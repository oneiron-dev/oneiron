//! A face belongs to the proved person, not to a Grant or to a machine.

use core_base::register::Name;
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_decls::grant::{Give, GrantKind, Holder, Reach, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_b::{checkin, grant, machine, people};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_machine::acts::AgentNamed;
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, ResidenceLevel};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::acts::PutOutHow;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open(start: Start) -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start,
        first_person: "Orla".into(),
        times: at(1_000),
    })
    .unwrap()
}

struct Member {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

enum Caller<'a> {
    Owner,
    Member(&'a Member),
    Machine,
}

fn call(
    gate: &mut Gate,
    caller: Caller<'_>,
    verb: Name,
    args: &impl Serialize,
    for_whom: Option<Holder>,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let place = vault_place();
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = match caller {
        Caller::Owner => gate.present_signing_key(call, at(ms)).unwrap(),
        Caller::Machine => gate.present_machine_key(call, at(ms)).unwrap(),
        Caller::Member(m) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: m.keys.public(&m.key).unwrap(),
                signature: m.keys.sign(&m.key, purpose, &message).unwrap(),
            }
        }
    };
    gate.call(
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom,
            place,
        },
        at(ms),
    )
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected Done: {other:?}"),
    }
}

fn owner(gate: &mut Gate, verb: Name, args: &impl Serialize, ms: u64) -> Vec<u8> {
    done(call(gate, Caller::Owner, verb, args, None, ms)).0
}

fn invite(gate: &mut Gate, label: &str, kind: PersonKind, ms: u64) -> Member {
    let args = people::InviteArgs {
        label: label.into(),
        kind,
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = owner(gate, people::INVITE, &args, ms);
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: people::Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let answer = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        label,
        vault_place(),
        at(ms + 1),
    )
    .unwrap();
    done(answer);
    let id = invited.person;
    assert_eq!(gate.folded.people.kind(&id), Some(kind));
    assert!(
        gate.folded
            .grant
            .standing_of(&Holder::person(id))
            .is_empty()
    );
    Member { id, keys, key }
}

fn pair(a: &mut Gate, b: &mut Gate) {
    let link = machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: a.first_person().unwrap(),
            class: MachineClass::Yours,
        }),
        temporary: None,
    };
    let pin = postcard::from_bytes(&owner(a, machine::SHOW_LINK, &link, 2_000)).unwrap();
    let reply = b.answer_pairing(&pin, at(2_001)).unwrap();
    let machine = postcard::from_bytes(&owner(a, machine::REDEEM, &reply, 2_002)).unwrap();
    let residence = machine::ResidenceArgs {
        machine,
        level: ResidenceLevel::FullCopy,
    };
    owner(a, machine::SET_RESIDENCE, &residence, 2_003);
    sync(a, b, 2_100);
}

fn sync(a: &mut Gate, b: &mut Gate, ms: u64) {
    let exchanged = exchange_until_quiet(a, b, at(ms), 8);
    assert!(exchanged.quiet);
    assert_eq!(a.folded.order(), b.folded.order());
}

fn read(gate: &mut Gate, reader: &Member, ms: u64) -> people::WhoIsIn {
    let (out, receipt) = done(call(
        gate,
        Caller::Member(reader),
        people::READ,
        &(),
        None,
        ms,
    ));
    assert_eq!(receipt.actor, Holder::person(reader.id));
    postcard::from_bytes(&out).unwrap()
}

fn set(gate: &mut Gate, member: &Member, face: Option<u32>, ms: u64) {
    let args = people::SetOwnFaceArgs { face };
    let (out, receipt) = done(call(
        gate,
        Caller::Member(member),
        people::SET_OWN_FACE,
        &args,
        None,
        ms,
    ));
    assert!(out.is_empty());
    assert_eq!(receipt.actor, Holder::person(member.id));
    assert_eq!(receipt.for_whom, receipt.actor);
    assert!(receipt.under.is_empty());
    assert!(receipt.acts.is_empty());
}

fn erase(gate: &mut Gate, person: PersonId) {
    let key = RowKey::by_id(TABLE_ENTITY, person.0);
    assert!(gate.store.snapshot().get(&key).is_some());
    let answer = call(
        gate,
        Caller::Owner,
        Name::new("memory.erase"),
        &key,
        None,
        4_000,
    );
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected erase to wait for confirmation: {answer:?}");
    };
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    let yes = checkin::AnswerArgs {
        ask: row.ask,
        effect: row.effect,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
    };
    owner(gate, checkin::ANSWER, &yes, 4_001);
    gate.tick(at(4_002), TickBudget::default());
    assert!(gate.store.snapshot().get(&key).is_none());
}

#[test]
fn people_set_own_face() {
    let mut a = open(Start::OwnersKey);
    assert!(a.folded.rooted);
    let member = invite(&mut a, "Mika", PersonKind::Human, 1_100);
    let reader = invite(&mut a, "Vera", PersonKind::Human, 1_200);
    let agent = invite(&mut a, "Pip", PersonKind::Agent, 1_300);
    let named = AgentNamed {
        agent: agent.id,
        machine: a.folded.machine.first_machine().unwrap(),
        moved_from: None,
    };
    owner(&mut a, machine::NAME_AGENT, &named, 1_400);
    let give = Give::new(
        Holder::person(reader.id),
        None,
        [powers::READ].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    owner(&mut a, grant::GIVE, &give, 1_500);
    // Run reversible work immediately, without giving the writers any Grant.
    let about = Subject::Class(classes::REVERSIBLE_WORK);
    let author = Author::PolicyHolder(a.first_person().unwrap());
    let mode = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
        about,
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author,
    };
    owner(
        &mut a,
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(mode),
        1_600,
    );
    let mut b = open(Start::Joining);
    pair(&mut a, &mut b);
    let mut expected = read(&mut a, &reader, 2_150);
    assert!(expected.faces.is_empty());

    // Only the last field changes. The same reader sees the same number on both copies.
    for (ms, face) in [(2_200, Some(7)), (2_300, Some(42)), (2_400, None)] {
        set(&mut a, &member, face, ms);
        expected.faces = face.map(|n| (member.id, n)).into_iter().collect();
        assert_eq!(read(&mut a, &reader, ms + 1), expected);
        sync(&mut a, &mut b, ms + 2);
        assert_eq!(read(&mut b, &reader, ms + 3), expected);
    }

    set(&mut a, &agent, Some(0), 2_500);
    assert_eq!(read(&mut a, &reader, 2_501).faces, [(agent.id, 0)]);
    set(&mut a, &agent, None, 2_510);
    assert_eq!(read(&mut a, &reader, 2_511), expected);

    set(&mut a, &member, Some(19), 2_600);
    expected.faces = vec![(member.id, 19)];
    let other = Some(Holder::person(member.id));
    let clear = people::SetOwnFaceArgs { face: None };
    for (ms, caller, target) in [
        (2_610, Caller::Member(&reader), other),
        (2_620, Caller::Owner, other),
        (2_630, Caller::Machine, None),
    ] {
        let answer = call(&mut a, caller, people::SET_OWN_FACE, &clear, target, ms);
        let CallAnswer::Refused { refusal, .. } = answer else {
            panic!("expected refusal: {answer:?}");
        };
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
        assert_eq!(read(&mut a, &reader, ms + 1), expected);
    }

    let remove = people::PutOutArgs {
        person: member.id,
        how: PutOutHow::Remove,
    };
    owner(&mut a, people::PUT_OUT, &remove, 3_000);
    let out = read(&mut a, &reader, 3_001);
    assert!(!out.people.iter().any(|(p, _)| *p == member.id));
    assert!(out.faces.is_empty());
    let answer = call(
        &mut a,
        Caller::Member(&member),
        people::SET_OWN_FACE,
        &clear,
        None,
        3_002,
    );
    assert!(matches!(answer, CallAnswer::Refused { .. }), "{answer:?}");
    let back = people::LetBackInArgs {
        person: member.id,
        role: roles::MEMBER,
    };
    owner(&mut a, people::LET_BACK_IN, &back, 3_100);
    assert_eq!(read(&mut a, &reader, 3_101), expected);

    erase(&mut a, member.id);
    assert!(read(&mut a, &reader, 4_100).faces.is_empty());
}
