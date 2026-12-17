//! Owner-picked references, using the real Gate with stand-ins for the bridge and voice.

use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{SettingPlace, SlotStanding, Source, Value, ValueInForce};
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
use phone::forms::{CallChanged, CallRef, CallRow, CallState, Report, Reported, setting, voice};
use phone::reach::{self, CALLER_HISTORY, CallReach, WHOLE_VAULT};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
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

fn pick(vault: &mut Vault, line: Id, refs: &[&str]) {
    let place = SettingPlace::Item(line);
    let set = vault.set_signed_at(None, phone::keys::REACH_DOCUMENTS, place, documents(refs));
    done(set, &SET);
}

fn read_picks(vault: &mut Vault, item: Id, expected: &[&str]) -> Vec<String> {
    let key = setting::ItemKey {
        key: phone::keys::REACH_DOCUMENTS,
        item,
    };
    let found: ValueInForce = vault.owner(setting::READ_ITEM, &key, home());
    assert_eq!(found.key, key.key);
    assert_eq!(found.value, documents(expected));
    let picked = reach::picked_for_line(Some(&found), item);
    assert_eq!(picked, expected);
    picked
}

#[test]
fn picks_are_per_line_and_deselection_changes_the_next_answer() {
    let (mut vault, agent) = open();
    let first = provision(&mut vault, &agent, "+15550100");
    let second = provision(&mut vault, &agent, "+15550101");
    pick(&mut vault, first, &["doc-alpha"]);
    read_picks(&mut vault, first, &["doc-alpha"]);
    read_picks(&mut vault, second, &[]);
    let a = answer(&mut vault, &agent, first, "a");
    let b = answer(&mut vault, &agent, second, "b");
    let row = stored(&mut vault, &a);
    assert_eq!(row.reach_at_answer, Some(CALLER_HISTORY));
    assert_eq!(row.picked_documents_at_answer, ["doc-alpha"]);
    assert!(stored(&mut vault, &b).picked_documents_at_answer.is_empty());

    pick(&mut vault, first, &[]);
    read_picks(&mut vault, first, &[]);
    let c = answer(&mut vault, &agent, first, "c");
    assert!(stored(&mut vault, &c).picked_documents_at_answer.is_empty());
    assert_eq!(stored(&mut vault, &a), row);
}

#[test]
fn an_agent_cannot_add_a_pick_and_owner_changes_only_narrow_an_answered_call() {
    let (mut vault, agent) = open();
    let line = provision(&mut vault, &agent, "+15550100");
    pick(&mut vault, line, &["doc-alpha"]);
    let key = answer(&mut vault, &agent, line, "ongoing");
    let row = stored(&mut vault, &key);
    let name = Value::Name(row.reach_at_answer.unwrap());
    let at_answer = CallReach::of_with_picked(Some(&name), row.picked_documents_at_answer);
    assert_eq!(at_answer.picked_documents, ["doc-alpha"]);

    // Give the agent the verb: the risky key itself must prevent this change.
    vault.give(
        Holder::person(agent.person),
        None,
        &[SET],
        Reach::At(core_vault::log::log_place()),
    );
    let wider = ["doc-alpha", "doc-beta"];
    let attempt = vault.set_signed_at(
        Some(agent.key),
        phone::keys::REACH_DOCUMENTS,
        SettingPlace::Item(line),
        documents(&wider),
    );
    assert_eq!(
        refused(attempt).word,
        Name::new("setting.risky_needs_owner")
    );
    read_picks(&mut vault, line, &["doc-alpha"]);

    pick(&mut vault, line, &wider);
    let now = CallReach::of_with_picked(None, read_picks(&mut vault, line, &wider));
    assert_eq!(reach::in_force(&at_answer, &now), at_answer);
    pick(&mut vault, line, &["doc-beta"]);
    let now = CallReach::of_with_picked(None, read_picks(&mut vault, line, &["doc-beta"]));
    assert!(
        reach::in_force(&at_answer, &now)
            .picked_documents
            .is_empty()
    );
}

#[test]
fn wider_scopes_do_not_record_picks() {
    let (mut vault, agent) = open();
    let line = provision(&mut vault, &agent, "+15550100");
    pick(&mut vault, line, &["doc-alpha"]);
    for scope in [WHOLE_VAULT, Name::new("work_docs")] {
        let place = SettingPlace::Item(line);
        let value = Value::Name(scope.clone());
        done(
            vault.set_signed_at(None, phone::keys::REACH, place, value),
            &SET,
        );
        let key = answer(&mut vault, &agent, line, scope.as_str());
        let row = stored(&mut vault, &key);
        assert_eq!(row.reach_at_answer, Some(scope));
        assert!(row.picked_documents_at_answer.is_empty());
    }
}

#[test]
fn only_an_unconflicted_item_row_for_this_line_supplies_references() {
    let line = Id::of(Purpose::new("phone.test"), &[b"line"]);
    let other = Id::of(Purpose::new("phone.test"), &[b"other"]);
    let mut found = ValueInForce {
        key: phone::keys::REACH_DOCUMENTS,
        value: documents(&["beta", "", "alpha", "beta"]),
        source: Source::Row(SettingPlace::Item(line)),
        standing: SlotStanding::Settled,
        mark: None,
    };
    assert_eq!(
        reach::picked_for_line(Some(&found), line),
        ["alpha", "beta"]
    );
    assert!(reach::picked_for_line(Some(&found), other).is_empty());
    assert!(reach::picked_for_line(None, line).is_empty());
    found.standing = SlotStanding::Conflict;
    assert!(reach::picked_for_line(Some(&found), line).is_empty());
    found.standing = SlotStanding::Settled;
    for source in [
        Source::Row(SettingPlace::Vault),
        Source::Row(SettingPlace::Project(line)),
        Source::Row(SettingPlace::Person(line)),
        Source::Conflict,
        Source::Default,
    ] {
        found.source = source;
        assert!(reach::picked_for_line(Some(&found), line).is_empty());
    }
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

proptest! {
    #[test]
    fn running_calls_keep_exactly_the_common_picks(
        mut a in prop::collection::vec("[a-f]", 0..16),
        b in prop::collection::vec("[a-f]", 0..16),
    ) {
        let at_answer = CallReach::of_with_picked(None, a.clone());
        let now = CallReach::of_with_picked(None, b.clone());
        let force = reach::in_force(&at_answer, &now);
        a.retain(|doc| b.contains(doc));
        a.sort();
        a.dedup();
        prop_assert_eq!(&force.picked_documents, &a);
        prop_assert_eq!(&force, &now.meet(&at_answer));
        prop_assert!(force.within(&at_answer) && force.within(&now));
    }
}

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
