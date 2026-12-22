//! One installed dispatch wire probe. It has no access to Setting rows and no
//! precedence walk: the only standing choice it can use is its ActContext.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{GrantKind, Holder, Reach, powers};
use core_gate::call::call_across_change;
use core_gate::core_body::part_a::setting::{self, RowSlot, RowSlotValue, SlotValue};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::view::run_sight::RunSight;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, SettingsInForce, Undo, VerbDecl, Version,
};
use core_people::PersonKind;
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, View};
use core_secret::Keystore;
use core_setting::{
    CompareRule, PlaceKind, ReadAt, SettingPlace, SlotStanding, Source, Sync, Value, ValueType,
    row_place,
};
use core_store::Store;
use pack_agent_definitions::forms::{Definition, DialValue};
use pack_tasks::{fork_choice, keys::FORK_TEMPLATE as KEY, kinds::TASK};
use serde::Serialize;
use std::sync::Arc;

const DISPATCH: Name = Name::new("dispatch");
const SPAWN: Name = Name::new("dispatch.spawn");
const OTHER: Name = Name::new("dispatch.other");
const NEED: Name = Name::new("test.need");
const SAMPLE: &str = "red team reader";

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.fork"), &[label.as_bytes()])
}

fn encode(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn names(rows: &[(&str, &str)]) -> Value {
    Value::Map(
        rows.iter()
            .map(|(kind, name)| (kind.to_string(), Value::Text(name.to_string())))
            .collect(),
    )
}

fn dispatch() -> Declaration {
    let mut d = Declaration::new(DISPATCH, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("dispatch.rows");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    let form = Name::new("dispatch.form.spawn");
    d.verbs.push(VerbDecl::write(
        SPAWN,
        form.clone(),
        Name::new("dispatch.form.spawned"),
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: SPAWN },
        &[effect],
    ));
    d.verbs.push(VerbDecl::read(OTHER, form.clone(), form));
    d
}

struct Probe;

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        dispatch().pin()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer {
            output: encode(&(cx.actor.id, &cx.settings)),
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
        Ok(Vec::new())
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn request(gate: &Gate, ms: u64, verb: Name, place: Place, args: Vec<u8>) -> CallReq {
    let call = CallId::of(&[&ms.to_le_bytes(), verb.as_str().as_bytes()]);
    let challenge = gate.challenge_for(call, at(ms));
    let (person, account) = if [SPAWN, OTHER, setting::SET].contains(&verb) {
        (scout(gate), id("agent"))
    } else {
        (gate.first_person().unwrap(), id("owner"))
    };
    let presented = gate.vouch_for_sign_in(&challenge, person, account).unwrap();
    let from_input =
        gate.tables.verbs.get(&verb).unwrap().decl.place == core_pack_api::PlaceFrom::Input;
    CallReq {
        call,
        verb,
        input: ActInput {
            args,
            place: from_input.then_some(place),
            ..Default::default()
        }
        .encode(),
        presented,
        for_whom: None,
        place,
    }
}

fn done(gate: &mut Gate, ms: u64, verb: Name, place: Place, args: Vec<u8>) -> Vec<u8> {
    let req = request(gate, ms, verb.clone(), place, args);
    match gate.call(req, at(ms)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("{verb}: {other:?}"),
    }
}

fn install(gate: &mut Gate, ms: u64, pack: Declaration) {
    use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
    let verb = core_pack::verbs::INSTALL;
    let req = request(gate, ms, verb, vault_place(), pack.encode());
    match gate.call(req, at(ms)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            let (row, _) = core_gate::call::read_held(&gate.store_snapshot(), &held).unwrap();
            let answer = AnswerArgs {
                ask: row.ask,
                reply: core_checkin::Reply::ApproveOnce,
                proof: core_checkin::ProofKind::ConfirmByHand,
                effect: row.effect,
            };
            done(gate, ms + 1, ANSWER, row.place, encode(&answer));
            let report = gate.tick(at(ms + 2), TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }
        other => panic!("install: {other:?}"),
    }
}

fn open(install_tasks: bool) -> Gate {
    let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1000))
        .start(Start::HostedFor {
            account: id("owner"),
        })
        .first_person("Owner")
        .compiled(vec![dispatch(), pack_tasks::declaration()])
        .bodies(vec![Arc::new(Probe), Arc::new(pack_tasks::body())])
        .open()
        .unwrap();
    install(&mut gate, 1100, dispatch());
    if install_tasks {
        install(&mut gate, 1200, pack_tasks::declaration());
    }
    let report = gate.tick(at(1300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(gate.verbs.runs_here(&DISPATCH));
    assert_eq!(gate.verbs.runs_here(&pack_tasks::PACK), install_tasks);
    admit(&mut gate);
    gate
}

fn scout(gate: &Gate) -> core_people::PersonId {
    let people = &gate.folded.people;
    people
        .everyone_in()
        .into_iter()
        .find(|p| people.kind(p) == Some(PersonKind::Agent))
        .unwrap()
}

/// A separate account: the human Owner installs Tasks, creates the task and
/// gives the signed-in agent ordinary powers on its named machine.
fn admit(gate: &mut Gate) {
    use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
    use core_gate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
    use core_gate::core_body::part_b::machine::NAME_AGENT;
    use core_gate::core_body::part_b::people::{ACCEPT_INVITE, AcceptArgs, AcceptWith};
    let here = vault_place();
    let about = Subject::Class(core_checkin::classes::MEMBER_ADD);
    let author = Author::PolicyHolder(gate.first_person().unwrap());
    let mode = ModeChange::Put(ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
        about,
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author,
    });
    done(gate, 1310, WRITE_MODE_ROW, here, encode(&mode));
    let (invited, secret) = invite(gate, 1320, PersonKind::Agent, "Scout");
    let call = CallId::of(&[b"join"]);
    let subject = id("agent");
    let presented = gate
        .vouch_for_invitee_sign_in(
            &gate.challenge_for(call, at(1330)),
            &invited.invitation,
            invited.person,
            subject,
        )
        .unwrap();
    let accept = AcceptArgs {
        invitation: invited.invitation,
        secret,
        with: AcceptWith::Account { subject },
    };
    let req = CallReq {
        call,
        verb: ACCEPT_INVITE,
        input: ActInput {
            args: encode(&accept),
            ..Default::default()
        }
        .encode(),
        presented,
        for_whom: None,
        place: here,
    };
    let joined = gate.call(req, at(1330));
    assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
    assert_eq!(scout(gate), invited.person);
    let named = core_machine::acts::AgentNamed {
        agent: invited.person,
        machine: gate.folded.machine.first_machine().unwrap(),
        moved_from: None,
    };
    done(gate, 1340, NAME_AGENT, here, encode(&named));
    give(
        gate,
        1350,
        invited.person,
        &[SPAWN, OTHER, powers::READ, setting::SET],
    );
}

fn invite(gate: &mut Gate, ms: u64, kind: PersonKind, label: &str) -> (Invited, [u8; 32]) {
    let invite = InviteArgs {
        kind,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: kind == PersonKind::Agent,
    };
    let output = done(gate, ms, INVITE, vault_place(), encode(&invite));
    let link: core_gate::call::HandedValue = postcard::from_bytes(&output).unwrap();
    let invited = postcard::from_bytes(&link.answer).unwrap();
    (invited, link.value.as_slice().try_into().unwrap())
}

fn give(gate: &mut Gate, ms: u64, person: core_people::PersonId, powers: &[Name]) {
    let grant = core_grant::fold::Give {
        holder: Holder::person(person),
        role: None,
        powers: powers.iter().cloned().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(gate, ms, GIVE, vault_place(), encode(&grant));
}

// The root stands at the whole vault. A project with its own axis needs
// a birth signed by its maker, not the hosted vault's machine.
fn start_project(gate: &mut Gate) {
    use core_gate::core_body::part_a::project::{CardProposal, PROPOSE, START, StartInput};
    let (maker, secret) = invite(gate, 1360, PersonKind::Human, "Librarian");
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let answer = core_gate::call::invitee::accept_on_own_proof(
        gate,
        &device,
        &key,
        maker.invitation,
        secret,
        "join project",
        vault_place(),
        at(1370),
    )
    .unwrap();
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    let owner = maker.person;
    give(
        gate,
        1380,
        owner,
        &[powers::READ, powers::WORK, core_project::powers::START],
    );
    let signed = |gate: &mut Gate, ms, verb: Name, args| {
        let mut req = request(gate, ms, verb.clone(), vault_place(), args);
        let message = gate.challenge_for(req.call, at(ms)).message();
        req.presented = core_people::Presented::Key {
            key: device.public(&key).unwrap(),
            signature: device
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .unwrap(),
        };
        match gate.call(req, at(ms)) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("{verb}: {other:?}"),
        }
    };
    let root = core_project::read::root_project(&gate.store_snapshot()).unwrap();
    let proposal = CardProposal {
        shown_to: owner,
        card: core_project::moves::NewCard {
            name: "Library".into(),
            goal: None,
            lead: None,
            board: vec![owner],
            members: vec![],
            parents: vec![root],
            world: vault_place().world,
            slice: core_project::Slice::default(),
        },
    };
    let out = signed(gate, 1390, PROPOSE, encode(&proposal));
    let card = postcard::from_bytes(&out).unwrap();
    let row = core_project::moves::card(&gate.store_snapshot(), card).unwrap();
    let birth = core_project::moves::birth_of(&row);
    let revision = core_project::SignedRevision::sign(birth, owner, &device, &key).unwrap();
    let start = StartInput {
        card,
        signed: Some(revision),
    };
    signed(gate, 1391, START, encode(&start));
}

fn project(gate: &Gate) -> Place {
    let view = gate.store_snapshot();
    let root = core_project::read::root_project(&view).unwrap();
    let child = core_project::read::descendants(&view, root)[0];
    core_project::read::read_in_force(&view, child)
        .unwrap()
        .place
}

fn set(gate: &mut Gate, ms: u64, place: SettingPlace, value: Value) {
    let at = match place {
        SettingPlace::Project(_) => project(gate),
        _ => vault_place(),
    };
    done(
        gate,
        ms,
        setting::SET,
        at,
        encode(&SlotValue {
            key: KEY,
            place,
            value,
        }),
    );
}

fn set_task(gate: &mut Gate, ms: u64, row: &RowKey, value: Value) {
    let at = RowSlot {
        key: KEY,
        kind: TASK,
        row: row.clone(),
        person: None,
    };
    let slot = RowSlotValue { at, value };
    done(gate, ms, setting::SET_AT_ROW, project(gate), encode(&slot));
}

fn live_task(gate: &mut Gate) -> RowKey {
    use pack_tasks::forms::{CreateArgs, Created};
    start_project(gate);
    let args = CreateArgs::line("Review the design");
    let output = done(
        gate,
        1400,
        pack_tasks::verbs::CREATE,
        project(gate),
        encode(&args),
    );
    let created: Created = postcard::from_bytes(&output).unwrap();
    let row = RowKey::by_id(TABLE_ENTITY, created.task);
    assert_eq!(gate.store_snapshot().get(&row).unwrap().kind, TASK);
    row
}

fn wire(kind: &str, prompt: &RowKey) -> Vec<u8> {
    encode(&(
        2u8,
        kind,
        None::<String>,
        None::<()>,
        NEED,
        prompt,
        Some((vec![SPAWN], vec![vault_place()])),
        Some(id("child")),
    ))
}

fn probe(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>) -> Option<Value> {
    let output = done(gate, ms, verb, vault_place(), args);
    let (actor, mut settings): (Id, SettingsInForce) = postcard::from_bytes(&output).unwrap();
    assert_eq!(actor, scout(gate).0);
    let choice = settings.remove(&KEY);
    assert!(
        settings.is_empty(),
        "no other Tasks key crosses to dispatch"
    );
    choice
}

fn spawn(gate: &mut Gate, ms: u64, kind: &str, prompt: &RowKey) -> Option<Value> {
    probe(gate, ms, SPAWN, wire(kind, prompt))
}

#[test]
fn declaration_is_one_open_name_map_for_these_places() {
    use PlaceKind::{Person, Project, Row, Vault};
    let d = pack_tasks::declaration();
    assert_eq!(KEY.as_str(), "tasks.fork_template");
    assert_eq!(KEY, core_setting::KEY_FORK_TEMPLATE);
    let key = d.keys.iter().find(|k| k.name == KEY).unwrap();
    assert_eq!(key.value_type, ValueType::Map);
    assert_eq!(key.default, names(&[]));
    assert_eq!(key.strictest, names(&[]));
    assert_eq!(key.rule, CompareRule::NotComparable);
    assert_eq!(key.places, [Vault, Project, Person, Row]);
    assert_eq!(key.row_kinds, [TASK]);
    assert_eq!(key.sync, Sync::Install);
    assert!(!d.verbs.iter().any(|v| v.name == KEY));
    let nested = Value::Map([("solo".into(), names(&[("instructions", "body")]))].into());
    assert!(!core_setting::value_fits(key, &nested));
    assert!(!core_setting::value_fits(key, &Value::Absent));
}

#[test]
fn one_task_four_sources_then_the_agents_dial_then_own() {
    let mut gate = open(true);
    let prompt = live_task(&mut gate);
    let agent = scout(&gate).0;
    let Axis::One(p) = project(&gate).project else {
        unreachable!()
    };
    let vault = SettingPlace::Vault;
    let project = SettingPlace::Project(p);
    let person = SettingPlace::Person(agent);
    set(
        &mut gate,
        1500,
        vault,
        names(&[("solo", "Staff"), ("function", "Common")]),
    );
    set(
        &mut gate,
        1600,
        project,
        names(&[(SAMPLE, "Critic"), ("function", "Project")]),
    );
    set(
        &mut gate,
        1700,
        person,
        names(&[("scribe", "Writer"), ("function", "Personal")]),
    );
    let initial = names(&[("research", "Scholar")]);
    let local = fork_choice::update(initial, "function", Some("Builder")).unwrap();
    set_task(&mut gate, 1800, &prompt, local.clone());

    let view = gate.store_snapshot();
    let task = row_place(&TASK, &prompt, view.get(&prompt).as_ref(), None).unwrap();
    let keys = &gate.tables.keys;
    let slot = task.slot(keys.get(&KEY).unwrap(), None).unwrap();
    let at = ReadAt {
        chain: core_project::parent_chain(&view, core_project::ProjectId(p)).unwrap(),
        row: Some(task),
        person: Some(agent),
        ..ReadAt::vault()
    };
    let cases = [
        ("function", "Builder", slot),
        ("research", "Scholar", slot),
        ("scribe", "Writer", person),
        (SAMPLE, "Critic", project),
        ("solo", "Staff", vault),
    ];
    for (kind, name, source) in cases {
        let got = at.member_in_force(&view, keys, &KEY, kind).unwrap();
        assert_eq!(got.value, Value::Text(name.into()), "{kind}");
        assert_eq!(got.source, Source::Row(source), "{kind}");
        assert_eq!(got.standing, SlotStanding::Settled);
    }
    for (i, (kind, name, _)) in cases.into_iter().enumerate() {
        let selected = spawn(&mut gate, 1900 + i as u64, kind, &prompt);
        assert_eq!(selected, Some(names(&[(kind, name)])));
    }
    let cleared = fork_choice::update(local, "function", None).unwrap();
    set_task(&mut gate, 2000, &prompt, cleared);
    assert_eq!(
        spawn(&mut gate, 2100, "research", &prompt),
        Some(names(&[("research", "Scholar")]))
    );
    assert_eq!(
        spawn(&mut gate, 2200, "function", &prompt),
        Some(names(&[("function", "Personal")]))
    );

    // Dispatch's side of the seam is a fixture: one admitted definition for
    // this authenticated agent. It consumes only the projected member and dial.
    let admitted = [(
        agent,
        Definition {
            name: "Scout".into(),
            dials: vec![DialValue {
                key: KEY,
                value: names(&[("copy editor", "Editor"), ("function", "Dial")]),
            }],
            ..Definition::default()
        },
    )];
    let mut choose = |ms, kind: &str| {
        let choice = spawn(&mut gate, ms, kind, &prompt);
        let who = scout(&gate).0;
        let (_, own) = admitted.iter().find(|(id, _)| *id == who).unwrap();
        let dial = own.dials.iter().find(|d| d.key == KEY).unwrap();
        choice
            .as_ref()
            .unwrap_or(&dial.value)
            .as_map()
            .unwrap()
            .get(kind)
            .and_then(Value::as_text)
            .filter(|s| !s.is_empty())
            .unwrap_or(&own.name)
            .to_string()
    };
    assert_eq!(choose(2300, "function"), "Personal");
    assert_eq!(choose(2400, "copy editor"), "Editor");
    assert_eq!(choose(2500, "illustrator"), "Scout");
}

#[test]
fn the_prompt_must_be_a_task_visible_in_the_narrowed_view() {
    let mut gate = open(true);
    let task = live_task(&mut gate);
    let Axis::One(p) = project(&gate).project else {
        unreachable!()
    };
    let wide = names(&[("solo", "Common")]);
    let local = names(&[("solo", "Task")]);
    set(&mut gate, 1500, SettingPlace::Vault, wide.clone());
    set(
        &mut gate,
        1600,
        SettingPlace::Project(p),
        names(&[("solo", "Project")]),
    );
    set_task(&mut gate, 1700, &task, local.clone());
    let other = RowKey::by_id(TABLE_ENTITY, p);
    assert_ne!(gate.store_snapshot().get(&other).unwrap().kind, TASK);
    assert_eq!(spawn(&mut gate, 1800, "solo", &other), Some(wide.clone()));
    let args = wire("solo", &task);
    let req = request(&gate, 1900, SPAWN, vault_place(), args);
    let read = gate.read_state(at(1900));
    let answer = call_across_change(
        &mut gate,
        req,
        at(1900),
        |judged| {
            assert_eq!(judged.settings.get(&KEY), Some(&local));
            let mut restricted = judged.clone();
            let sight = RunSight {
                places: Some(Default::default()),
                frozen_readers: vec![],
                incarnation: id("run"),
            };
            restricted
                .project_fork_choice(&read, |view| {
                    let view = view.with_run_sight(sight);
                    assert!(view.get(&task).is_none());
                    view
                })
                .unwrap();
            assert_eq!(restricted.context().settings.get(&KEY), Some(&wide));
        },
        |_| {},
    );
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
}

#[test]
fn projection_is_only_for_installed_unnamed_spawn() {
    let mut gate = open(false);
    let prompt = RowKey::by_id(TABLE_ENTITY, id("unrelated"));
    set(
        &mut gate,
        1500,
        SettingPlace::Vault,
        names(&[("solo", "Not installed")]),
    );
    assert_eq!(spawn(&mut gate, 1600, "solo", &prompt), None);
    let mut gate = open(true);
    set(
        &mut gate,
        1500,
        SettingPlace::Vault,
        names(&[("solo", "Standing")]),
    );
    let bytes = wire("solo", &prompt);
    assert_eq!(probe(&mut gate, 1600, OTHER, bytes.clone()), None);
    let old = encode(&(
        id("definition"),
        None::<u32>,
        NEED,
        &prompt,
        None::<()>,
        None::<Id>,
    ));
    assert_eq!(probe(&mut gate, 1700, SPAWN, old), None);
    let mut anchored = encode(&(3u8, id("definition"), Some(1u32)));
    anchored.extend_from_slice(&bytes[1..]);
    assert_eq!(probe(&mut gate, 1800, SPAWN, anchored), None);
    assert_eq!(
        probe(&mut gate, 1900, SPAWN, bytes),
        Some(names(&[("solo", "Standing")]))
    );
}

#[test]
fn commit_checks_the_choice_used_by_the_body() {
    let mut gate = open(true);
    let row = live_task(&mut gate);
    let req = request(&gate, 1500, SPAWN, vault_place(), wire("solo", &row));
    let answer = call_across_change(
        &mut gate,
        req,
        at(1500),
        |judged| {
            assert!(!judged.settings.contains_key(&KEY));
        },
        |gate| {
            set_task(gate, 1501, &row, names(&[("solo", "Changed")]));
        },
    );
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(refusal.word, core_gate::words::STALE);
}

#[test]
fn a_remade_task_does_not_recover_a_removed_tasks_choice() {
    let decl = pack_tasks::declaration()
        .keys
        .into_iter()
        .find(|k| k.name == KEY)
        .unwrap();
    let keys = core_setting::KeyTable::build([(pack_tasks::PACK, decl)]).unwrap();
    let (store, mut writer) = Store::open_in_memory();
    let mut apply = |batch, basis| {
        let stamp = Stamp {
            who: id("agent"),
            when: Moment(1),
            basis: id(basis),
            machine: id("here"),
        };
        writer.apply(Change::from_batch(batch, &stamp)).unwrap();
    };
    let task = EntityId::of(&[b"task"]);
    let key = RowKey::by_id(TABLE_ENTITY, task.0);
    let make = |line| entity_draft(task, vault_place(), &EntityBody::new(TASK, line));
    let standing = || row_place(&TASK, &key, store.snapshot().get(&key).as_ref(), None);
    apply(
        core_setting::first_commit(&keys).put(make("first")),
        "first",
    );
    let slot = standing()
        .unwrap()
        .slot(keys.get(&KEY).unwrap(), None)
        .unwrap();
    let local = names(&[("solo", "First")]);
    apply(
        core_setting::set(&store.snapshot(), &keys, &KEY, slot, local).unwrap(),
        "set",
    );
    let get = || {
        ReadAt {
            row: standing(),
            ..ReadAt::vault()
        }
        .member_in_force(&store.snapshot(), &keys, &KEY, "solo")
        .unwrap()
    };
    assert_eq!(get().source, Source::Row(slot));
    let (clear, _) = core_setting::end_values_at_row(
        &store.snapshot(),
        &keys,
        None,
        &TASK,
        &key,
        None,
        core_setting::RowLeaves::Removed,
    );
    apply(clear.delete(key.clone()), "remove");
    assert!(standing().is_none());
    assert_eq!(get().value, Value::Absent);
    apply(Batch::new().put(make("again")), "remake");
    assert!(standing().is_some());
    assert_eq!(get().value, Value::Absent);
}
