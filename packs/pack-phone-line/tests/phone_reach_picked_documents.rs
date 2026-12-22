//! Owner-picked references, using the real Gate with stand-ins for the bridge and voice.

use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, ShownTo, Undo, VerbDecl, Version,
};
use identity::forms::{
    AddressShape, Changed, Described, Face, ProvisionRequest, Provisioned, RequestArgs, names,
};
use pack_channel_identity as identity;
use pack_phone_line as phone;
use phone::forms::{CallChanged, CallRef, CallRow, CallState, Report, Reported, voice};
use phone::reach::{self, CallReach, WHOLE_VAULT};
use proofs_host::{Build, LetIn, Vault, decode, done};
use proptest::prelude::*;

const SET: Name = Name::new("setting.set");

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("phone.test"), &[b"home"]))
}

fn open() -> (Vault, LetIn) {
    let numbers = numbers();
    let voice = voice();
    let build = Build::default()
        .with_pack(identity::declaration(), identity::body())
        .with_pack(numbers.clone(), StandIn(numbers.pin()))
        .with_pack(pack_channels::declaration(), pack_channels::body())
        .with_pack(phone::declaration(), phone::body())
        .with_pack(voice.clone(), StandIn(voice.pin()));
    let mut vault = Vault::open(build);
    vault.install(&voice);
    vault.install(&identity::declaration());
    vault.install(&pack_channels::declaration());
    vault.install(&numbers);
    vault.install(&phone::declaration());
    let agent = vault.let_in_agent("Line agent", Some(home()));
    let holder = Holder::person(agent.person);
    vault.give(
        holder,
        None,
        &[
            phone::verbs::ANSWER,
            identity::verbs::READ_OWN,
            voice::SESSION,
        ],
        Reach::At(home()),
    );
    // The setting's item row lives at vault level, not in the call's world.
    vault.give(holder, None, &[powers::READ], Reach::Vault);
    done(
        vault.set(None, phone::keys::LINE_ON, Value::Bool(true)),
        &SET,
    );
    (vault, agent)
}

fn provision(vault: &mut Vault, agent: &LetIn, number: &str) -> Id {
    let request = RequestArgs {
        provider: NUMBERS,
        platform: phone::body::PLATFORM,
        address: number.into(),
        shape: AddressShape::OwnAddress,
        face: Face::AgentNamedAddress,
        speaks_for: agent.person.id(),
        facet: None,
    };
    let made: Changed = vault.owner(identity::verbs::REQUEST, &request, home());
    made.identity
}

fn answer(vault: &mut Vault, agent: &LetIn, line: Id, call: &str) -> RowKey {
    let report = Report {
        line,
        call: call.into(),
        caller: Some("+15550199".into()),
        what: Reported::Rang,
    };
    let _: () = vault.owner(HOLD, &report, home());
    vault.ticks(1);
    let key = phone::call_key(agent.person.id(), phone::call_id(line, call));
    let asked = CallRef {
        call: key.clone(),
        sample_rate: 8_000,
        channels: 1,
        language: "en".into(),
    };
    let answer = vault.call_as(&agent.key, phone::verbs::ANSWER, &asked, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    vault.confirm_the_one_open_ask(); // phone.answer
    vault.confirm_the_one_open_ask(); // voice.session
    key
}

fn stored(vault: &mut Vault, key: &RowKey) -> CallRow {
    let rows = vault.stored_rows();
    vault.reopen();
    let (_, row) = rows.into_iter().find(|(k, _)| k == key).expect("the call");
    let call = row.read_in_form::<CallRow>().expect("stored call");
    assert_eq!(call.state, CallState::Answered);
    call
}

fn documents(refs: &[&str]) -> Value {
    Value::List(refs.iter().map(|s| Value::Text((*s).into())).collect())
}

#[test]
fn picks_are_only_the_nonempty_text_entries_of_a_list() {
    let mixed = Value::List(vec![Value::Text("alpha".into()), Value::Bool(true)]);
    assert_eq!(reach::picked_documents_of(Some(&mixed)), ["alpha"]);
    let malformed = Value::List(vec![Value::Text(String::new()), Value::Bool(true)]);
    assert!(reach::picked_documents_of(Some(&malformed)).is_empty());
    assert!(reach::picked_documents_of(Some(&Value::Text("alpha".into()))).is_empty());
}

#[test]
fn only_the_confined_side_contributes_picks_against_a_wider_scope() {
    let picks = vec!["beta".into(), "alpha".into(), "alpha".into(), String::new()];
    let history = CallReach::of_with_picked(None, picks.clone());
    assert_eq!(history.picked_documents, ["alpha", "beta"]);
    for name in [WHOLE_VAULT, Name::new("work_docs")] {
        let wider = CallReach::of_with_picked(Some(&Value::Name(name)), picks.clone());
        assert!(wider.picked_documents.is_empty());
        assert!(wider.meet(&wider).picked_documents.is_empty());
        let force = reach::in_force(&history, &wider);
        assert_eq!(force.picked_documents, history.picked_documents);
        assert_eq!(force, wider.meet(&history));
        assert!(force.within(&history) && force.within(&wider));
    }
}

proptest! {}

// A provider of already-held numbers. Only its own job can report a call to phone.bridge.
const NUMBERS: Name = Name::new("numbers");
const DESCRIBE: Name = Name::new("numbers.describe");
const PROVISION: Name = Name::new("numbers.provision");
const HOLD: Name = Name::new("numbers.hold");
const RING: Name = Name::new("numbers.ring");
const REPORT: Name = Name::new("numbers.report");

fn numbers() -> Declaration {
    use identity::port;
    const ROWS: Name = Name::new("numbers.rows");
    const FORM: Name = Name::new("numbers.form");
    let mut d = Declaration::new(NUMBERS, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REPORT, REPORT, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    d.ports_filled = vec![port::PROVIDER];
    d.jobs = vec![
        JobDecl::new(RING, When::PerArming)
            .at_its_subject()
            .under_power(powers::WORK),
    ];
    let work = |verb| VerbDecl::write(verb, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, names::NOTHING, names::DESCRIBED)
            .filling(port::PROVIDER, port::DESCRIBE),
        VerbDecl::read(PROVISION, names::PROVISION_REQUEST, names::PROVISIONED)
            .filling(port::PROVIDER, port::PROVISION),
        work(HOLD),
        work(RING).calling(phone::port::BRIDGE, phone::port::ARRIVED),
    ];
    d.grant_asked.powers = d
        .verbs
        .iter()
        .map(|v| v.name.clone())
        .chain([powers::WORK, identity::verbs::READ])
        .collect();
    d
}

fn voice() -> Declaration {
    const SOUND: Name = Name::new("voice.sound_handed_out");
    let mut d = Declaration::new(Name::new("voice"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: SOUND,
        guarded: false,
    }];
    let session = VerbDecl::write(
        voice::SESSION,
        Name::new("voice.form.session_part"),
        Name::new("voice.form.session_parts"),
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[SOUND],
    );
    d.verbs = vec![VerbDecl {
        answer_not_kept: true,
        shows_to: ShownTo::Input {
            people: true,
            contacts: true,
        },
        ..session
    }];
    d
}

struct StandIn(Pin);

fn output(value: &impl serde::Serialize) -> Answer {
    Answer {
        output: postcard::to_allocvec(value).expect("a stand-in's answer"),
        ..Answer::default()
    }
}

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &RING {
            let key = core_pack_api::armed_about(input)?;
            let report: Vec<u8> = view.get(&key).unwrap().read().unwrap();
            let to =
                PortCall::new(phone::port::BRIDGE, phone::port::ARRIVED).filled_by(phone::PACK);
            let arrival = core.call_port(&to, &report, None);
            let PortAnswer::Answered(bytes) = arrival else {
                panic!("{arrival:?}")
            };
            assert_eq!(decode::<CallChanged>(&bytes).state, CallState::Rang);
            return Ok(Answer {
                batch: Batch::new().delete(key),
                ..Answer::default()
            });
        }
        let frame: ActInput = decode(input);
        if name == &HOLD {
            let key = RowKey::by_id(REPORT, cx.act);
            let row = Draft::of(key.clone(), REPORT, cx.place, &frame.args);
            let kept = Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            };
            return Ok(kept.arming(RING, key, cx.at));
        }
        if name == &DESCRIBE {
            return Ok(output(&Described {
                platform: phone::body::PLATFORM,
                shapes: vec![AddressShape::OwnAddress],
                rotates: false,
                price_minor: None,
                currency: None,
            }));
        }
        if name == &PROVISION {
            let request: ProvisionRequest = decode(&frame.args);
            return Ok(output(&Provisioned::Held {
                login: None,
                reference: request.identity.as_bytes().to_vec(),
            }));
        }
        assert_eq!(name, &voice::SESSION);
        let part: voice::SessionPart = decode(&frame.args);
        assert!(part.state.is_none());
        let voice::PartIn::Start(start) = part.part;
        assert_eq!(start.sample_rate, 8_000);
        // SessionParts: the session state followed by an empty list of output parts.
        Ok(output(&(cx.act.as_bytes().to_vec(), Vec::<()>::new())))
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
