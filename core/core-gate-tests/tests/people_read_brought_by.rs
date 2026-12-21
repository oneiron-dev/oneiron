//! Admission history follows the signed acts, not the current Grants or standing of the inviter.

use core_base::register::{Name, Refusal};
use core_checkin::classes::{MEMBER_ADD, REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
use core_decls::grant::{Give, GrantKind, Holder, Reach, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::{checkin, grant, machine, people};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, ResidenceLevel};
use core_pack_api::{
    ADMIT_AGENT, ActContext, ActInput, AdmitAgentArgs, AgentBrought, Answer, BodyForm,
    CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint,
    InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_people::acts::PutOutHow;
use core_people::person::read_person;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use std::sync::Arc;

const ADMIT: Name = Name::new("scouts.admit");

// The install names one agent. The pack forwards the admission to the Gate.
fn scouts() -> Declaration {
    let mut pack = Declaration::new(Name::new("scouts"), Version::new(0, 1, 0));
    let effect = Name::new("scouts.roster");
    pack.body = BodyForm::Compiled;
    pack.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    pack.verbs = vec![VerbDecl::write(
        ADMIT,
        Name::new("scouts.agent"),
        Name::new("scouts.person"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )];
    pack.grant_asked = GrantAsked {
        powers: [ADMIT, powers::INVITE].into(),
    };
    pack.agents = vec![AgentBrought {
        name: Name::new("scouts.reader"),
        label: "Reader".into(),
        definition: "Reads the notes.".into(),
        grant: GrantAsked {
            powers: [powers::READ].into(),
        },
    }];
    pack
}

struct Scouts(Pin);

impl CompiledBody for Scouts {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(*name, ADMIT);
        match core.call_verb(&ADMIT_AGENT, input) {
            InnerCall::Done(output) => Ok(Answer {
                output,
                ..Answer::default()
            }),
            InnerCall::Refused(r) => Err(r),
            other => panic!("expected an admission: {other:?}"),
        }
    }

    fn hook(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open(start: Start) -> Gate {
    let pack = scouts();
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        bodies: vec![Arc::new(Scouts(pack.pin()))],
        compiled: vec![pack],
        ports: Ports::default(),
        start,
        first_person: "Iris".into(),
        times: at(1_000),
    })
    .unwrap()
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected Done: {other:?}"),
    }
}

fn call_raw(gate: &mut Gate, verb: Name, args: Vec<u8>, ms: u64) -> Vec<u8> {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let place = vault_place();
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    }
    .encode();
    let presented = if gate.folded.rooted {
        gate.present_signing_key(call, at(ms)).unwrap()
    } else {
        Presented::OneMachine
    };
    let req = CallReq {
        call,
        verb,
        presented,
        input,
        for_whom: None,
        place,
    };
    done(gate.call(req, at(ms)))
}

fn call(gate: &mut Gate, verb: Name, args: &impl Serialize, ms: u64) -> Vec<u8> {
    call_raw(gate, verb, postcard::to_allocvec(args).unwrap(), ms)
}

fn admit_agent(gate: &mut Gate) -> PersonId {
    let pack = scouts();
    call_raw(gate, Name::new("pack.install"), pack.encode(), 1_100);
    let report = gate.tick(at(1_200), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    for (i, class) in [MEMBER_ADD, REVERSIBLE_WORK, WIDEN_OTHERS_GRANT]
        .into_iter()
        .enumerate()
    {
        let about = Subject::Class(class);
        let author = Author::PolicyHolder(gate.first_person().unwrap());
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        call(
            gate,
            checkin::WRITE_MODE_ROW,
            &checkin::ModeChange::Put(row),
            1_300 + i as u64,
        );
    }
    let agent = &pack.agents[0];
    let args = AdmitAgentArgs {
        agent: agent.name.clone(),
        digest: agent.digest(),
    };
    postcard::from_bytes(&call(gate, ADMIT, &args, 1_400)).unwrap()
}

fn invite(gate: &mut Gate, label: &str, keys: &mut Keystore, ms: u64) -> (PersonId, KeyHandle) {
    let args = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = call(gate, people::INVITE, &args, ms);
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: people::Invited = postcard::from_bytes(&handed.answer).unwrap();
    let key = keys.generate();
    let answer = accept_on_own_proof(
        gate,
        keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        label,
        vault_place(),
        at(ms + 1),
    )
    .unwrap();
    done(answer);
    (invited.person, key)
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
    let pin = postcard::from_bytes(&call(a, machine::SHOW_LINK, &link, 2_000)).unwrap();
    let reply = b.answer_pairing(&pin, at(2_001)).unwrap();
    let machine = postcard::from_bytes(&call(a, machine::REDEEM, &reply, 2_002)).unwrap();
    let residence = machine::ResidenceArgs {
        machine,
        level: ResidenceLevel::FullCopy,
    };
    call(a, machine::SET_RESIDENCE, &residence, 2_003);
    sync(a, b, 2_100);
}

fn sync(a: &mut Gate, b: &mut Gate, ms: u64) {
    let exchanged = exchange_until_quiet(a, b, at(ms), 8);
    assert!(exchanged.quiet);
    assert_eq!(a.folded.order(), b.folded.order());
}

fn put_out(gate: &mut Gate, person: PersonId, ms: u64) {
    let args = people::PutOutArgs {
        person,
        how: PutOutHow::Remove,
    };
    call(gate, people::PUT_OUT, &args, ms);
}

// Check both original fields against the roster and stored rows on every read.
fn read(gate: &mut Gate, ms: u64) -> people::WhoIsIn {
    let who: people::WhoIsIn = postcard::from_bytes(&call(gate, people::READ, &(), ms)).unwrap();
    let part = &gate.folded.people;
    let view = gate.store.snapshot();
    let roster = part.everyone_in();
    let mut people = Vec::new();
    let mut labels = Vec::new();
    for person in roster {
        people.push((person, part.kind(&person).unwrap()));
        let label = read_person(&view, &person)
            .map(|r| r.label)
            .unwrap_or_default();
        labels.push((person, label));
    }
    assert_eq!(who.people, people);
    assert_eq!(who.labels, labels);
    who
}

#[test]
fn people_read_brought_by() {
    let mut a = open(Start::OwnersKey);
    let first = a.first_person().unwrap();
    assert!(a.folded.rooted);
    assert!(read(&mut a, 1_050).brought_by.is_empty());
    let agent = admit_agent(&mut a);

    let mut b = open(Start::Joining);
    let (second, key) = invite(&mut a, "Remy", &mut b.keystore, 1_500);
    let give = Give::new(
        Holder::person(second),
        None,
        [powers::INVITE, powers::READ].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    call(&mut a, grant::GIVE, &give, 1_600);
    pair(&mut a, &mut b);

    // The second person's device now signs the next invitation, not the first person's.
    b.signing_key = Some(key);
    let (third, _) = invite(&mut b, "Sora", &mut Keystore::in_memory(), 2_200);
    sync(&mut a, &mut b, 2_300);
    let before = read(&mut a, 2_400);
    assert!(before.people.contains(&(first, PersonKind::Human)));
    assert!(before.people.contains(&(agent, PersonKind::Agent)));
    let mut expected = vec![(second, first), (agent, first), (third, second)];
    expected.sort_by_key(|(p, _)| before.people.iter().position(|(id, _)| id == p).unwrap());
    assert_eq!(before.brought_by, expected);
    assert_eq!(read(&mut b, 2_401).brought_by, before.brought_by);

    put_out(&mut a, third, 2_500);
    let out = read(&mut a, 2_600);
    assert!(!out.people.iter().any(|(p, _)| *p == third));
    assert!(!out.brought_by.iter().any(|(p, _)| *p == third));
    let back = people::LetBackInArgs {
        person: third,
        role: roles::MEMBER,
    };
    call(&mut a, people::LET_BACK_IN, &back, 2_700);
    assert_eq!(read(&mut a, 2_800).brought_by, before.brought_by);

    put_out(&mut a, second, 2_900);
    let after = read(&mut a, 3_000);
    assert!(!after.people.iter().any(|(p, _)| *p == second));
    expected.retain(|(p, _)| *p != second);
    assert_eq!(after.brought_by, expected);

    let mut local = open(Start::NoRootYet);
    assert!(!local.folded.rooted);
    let (guest, _) = invite(&mut local, "Robin", &mut Keystore::in_memory(), 1_100);
    let who = read(&mut local, 1_200);
    assert!(who.people.contains(&(guest, PersonKind::Human)));
    assert!(who.brought_by.is_empty());
}
