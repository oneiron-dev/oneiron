//! The Setting `tasks.fork_template` as `dispatch.spawn` is handed it: the one name the Setting holds for the kind
//! asked for, from the nearest of the task, the person, the project and the vault, and no other key of Tasks.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::classes::REVERSIBLE_WORK;
use core_decls::grant::powers;
use core_decls::setting::Value;
use core_gate::call::call_across_change;
use core_gate::core_body::part_a::setting::{self, RowSlot, RowSlotValue, SlotValue};
use core_gate::open::vault_place;
use core_gate::view::run_sight::RunSight;
use core_pack_api::definition::ContextPatch;
use core_pack_api::{SettingsInForce, Undo, VerbDecl};
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, View};
use core_setting::{ReadAt, SettingPlace, row_place};
use core_store::Store;
use laboratory::*;
use pack_tasks::forms::{CreateArgs, Created};
use pack_tasks::{keys::FORK_TEMPLATE as KEY, kinds::TASK};

const DISPATCH: Name = Name::new("dispatch");
const SPAWN: Name = Name::new("dispatch.spawn");
const WAKE: Name = Name::new("dispatch.wake");
const OTHER: Name = Name::new("dispatch.other");

fn names(rows: &[(&str, &str)]) -> Value {
    let text = |(kind, name): &(&str, &str)| (kind.to_string(), Value::Text(name.to_string()));
    Value::Map(rows.iter().map(text).collect())
}

/// A stand-in for dispatch: it answers the Settings it is handed. Tasks asks the power of the wake, so the wake is here
/// too, declared as the real pack declares it.
fn dispatch() -> Pack {
    let mut d = declared(DISPATCH, &[OTHER]);
    let spawn = writes(&DISPATCH, &SPAWN);
    let [asked, woken] = ["dispatch.form.wake", "dispatch.form.woken"].map(Name::new);
    let effects = &spawn.effects;
    let wake = VerbDecl::write(WAKE, asked, woken, REVERSIBLE_WORK, Undo::Unstated, effects);
    d.verbs.extend([spawn, wake]);
    pack_of(d, |run| Ok(says(&run.cx.settings)))
}

fn tasks() -> Pack {
    Pack(
        pack_tasks::declaration(),
        std::sync::Arc::new(pack_tasks::body()),
    )
}

/// The arguments of a spawn as dispatch's wire has them.
fn wire(kind: &str, prompt: &RowKey) -> impl serde::Serialize {
    let need = Name::new("test.need");
    let bounds = Some((vec![SPAWN], vec![vault_place()]));
    let (none, no_id) = (None::<String>, None::<()>);
    (
        2u8,
        kind.to_string(),
        none,
        no_id,
        need,
        prompt.clone(),
        bounds,
        Some(id("child")),
    )
}

struct Desk {
    lab: Lab,
    scout: Device,
    project: (core_project::ProjectId, Place),
    task: RowKey,
}

impl Desk {
    fn new() -> Desk {
        let mut lab = Lab::with_packs(vec![dispatch(), tasks()]);
        let scout = lab.let_in_agent("Scout", &[SPAWN, OTHER, powers::READ]);
        let project = lab.start_project("Library", None);
        let line = CreateArgs::line("Review the design");
        let made = lab.call_at(OWNER, pack_tasks::verbs::CREATE, &line, project.1);
        let made: Created = decode(&done(made).0);
        let task = RowKey::by_id(TABLE_ENTITY, made.task);
        Desk {
            lab,
            scout,
            project,
            task,
        }
    }

    fn set(&mut self, place: SettingPlace, rows: &[(&str, &str)]) {
        let at = match place {
            SettingPlace::Project(_) => self.project.1,
            _ => vault_place(),
        };
        let value = names(rows);
        let slot = SlotValue {
            key: KEY,
            place,
            value,
        };
        let who = matches!(place, SettingPlace::Person(_)).then_some(&self.scout);
        done(self.lab.call_at(who, setting::SET, &slot, at));
    }

    fn set_at_task(&mut self, rows: &[(&str, &str)]) {
        let slot = at_task(&self.task, rows);
        done(
            self.lab
                .call_at(OWNER, setting::SET_AT_ROW, &slot, self.project.1),
        );
    }

    fn spawn(&mut self, kind: &str, prompt: &RowKey) -> Option<Value> {
        chosen(&mut self.lab, &self.scout, SPAWN, &wire(kind, prompt))
    }
}

fn at_task(task: &RowKey, rows: &[(&str, &str)]) -> RowSlotValue {
    let at = RowSlot {
        key: KEY,
        kind: TASK,
        row: task.clone(),
        person: None,
    };
    let value = names(rows);
    RowSlotValue { at, value }
}

fn chosen(lab: &mut Lab, who: &Device, verb: Name, args: &impl serde::Serialize) -> Option<Value> {
    let mut settings: SettingsInForce = lab.read(who, verb, args);
    let choice = settings.remove(&KEY);
    assert!(settings.is_empty(), "no other key of Tasks crosses");
    choice
}

#[test]
fn one_task_four_sources_then_the_agents_dial_then_own() {
    let mut desk = Desk::new();
    let (task, scout) = (desk.task.clone(), desk.scout.person.0);
    desk.lab.give(desk.scout.holder(), &[setting::SET]);
    let project = SettingPlace::Project(desk.project.0.0);
    desk.set(SettingPlace::Vault, &[("d", "vault"), ("a", "vault")]);
    desk.set(project, &[("c", "project"), ("a", "project")]);
    desk.set(
        SettingPlace::Person(scout),
        &[("b", "person"), ("a", "person")],
    );
    desk.set_at_task(&[("a", "task")]);
    for (kind, name) in [
        ("a", "task"),
        ("b", "person"),
        ("c", "project"),
        ("d", "vault"),
    ] {
        assert_eq!(desk.spawn(kind, &task), Some(names(&[(kind, name)])));
    }
    assert_eq!(desk.spawn("nobody named", &task), None);
    // Cleared at the task, the next nearest is in force.
    desk.set_at_task(&[]);
    assert_eq!(desk.spawn("a", &task), Some(names(&[("a", "person")])));
}

#[test]
fn the_prompt_must_be_a_task_visible_in_the_narrowed_view() {
    let mut desk = Desk::new();
    let (wide, near) = ([("solo", "vault")], [("solo", "task")]);
    desk.set(SettingPlace::Vault, &wide);
    desk.set_at_task(&near);
    let no_task = RowKey::by_id(TABLE_ENTITY, desk.project.0.0);
    assert_eq!(desk.spawn("solo", &no_task), Some(names(&wide)));

    let (mut lab, task) = (desk.lab, desk.task);
    let frame = lab.frame(&SPAWN, encode(&wire("solo", &task)), vault_place());
    let mut req = lab.request(SPAWN, frame, vault_place());
    let t = lab.next();
    req.presented = lab.proof(Some(&desk.scout), req.call, t);
    let read = lab.gate.read_state(t);
    let check = |judged: &mut core_gate::judge::Judged| {
        assert_eq!(judged.settings.get(&KEY), Some(&names(&near)));
        let sight = RunSight {
            places: Some(Default::default()),
            frozen_readers: vec![],
            incarnation: id("run"),
            case_sources: None,
        };
        let mut narrowed = judged.clone();
        let out_of_sight = narrowed.project_fork_choice(&read, |view| view.with_run_sight(sight));
        out_of_sight.unwrap();
        assert_eq!(narrowed.context().settings.get(&KEY), Some(&names(&wide)));
    };
    done(call_across_change(&mut lab.gate, req, t, check, |_| {}));
}

#[test]
fn projection_is_only_for_installed_unnamed_spawn() {
    let mut desk = Desk::new();
    let task = desk.task.clone();
    desk.set(SettingPlace::Vault, &[("solo", "vault")]);
    let (lab, scout) = (&mut desk.lab, &desk.scout);
    assert_eq!(chosen(lab, scout, OTHER, &wire("solo", &task)), None);
    let (need, nothing) = (Name::new("test.need"), None::<()>);
    let named = (
        id("definition"),
        None::<u32>,
        need,
        &task,
        nothing,
        None::<core_base::fingerprint::Id>,
    );
    assert_eq!(chosen(lab, scout, SPAWN, &named), None);

    let mut lab = Lab::with_packs(vec![dispatch()]);
    let scout = lab.let_in_agent("Scout", &[SPAWN]);
    assert_eq!(chosen(&mut lab, &scout, SPAWN, &wire("solo", &task)), None);
}

/// A change of the view its child is given picks no definition: the choice that stands for the kind is handed on beside
/// it, and to a start from a named definition none is, as ever.
#[test]
fn a_start_that_changes_the_view_is_handed_the_same_choice() {
    let mut desk = Desk::new();
    let task = desk.task.clone();
    desk.set(SettingPlace::Vault, &[("solo", "vault")]);
    let (lab, scout) = (&mut desk.lab, &desk.scout);
    let (none, nothing, need) = (None::<&str>, None::<()>, Name::new("test.need"));
    let fields = ("solo", none, nothing, need, &task, nothing, nothing);
    let change = ContextPatch::default();
    let unnamed = (4_u8, &fields, &change);
    let standing = Some(names(&[("solo", "vault")]));
    assert_eq!(chosen(lab, scout, SPAWN, &unnamed), standing);
    let named = (5_u8, (id("definition"), None::<u32>), &fields, &change);
    assert_eq!(chosen(lab, scout, SPAWN, &named), None);
}

#[test]
fn commit_checks_the_choice_used_by_the_body() {
    let Desk {
        mut lab,
        scout,
        project,
        task,
    } = Desk::new();
    let ready = |lab: &mut Lab, verb: Name, args: Vec<u8>, place| {
        let frame = lab.frame(&verb, args, place);
        lab.request(verb, frame, place)
    };
    let changed = encode(&at_task(&task, &[("solo", "changed")]));
    let mut set = ready(&mut lab, setting::SET_AT_ROW, changed, project.1);
    let mut spawn = ready(&mut lab, SPAWN, encode(&wire("solo", &task)), vault_place());
    let t = lab.next();
    set.presented = lab.proof(OWNER, set.call, t);
    spawn.presented = lab.proof(Some(&scout), spawn.call, t);
    let change = |gate: &mut core_gate::Gate| {
        done(gate.call(set, t));
    };
    let answer = call_across_change(&mut lab.gate, spawn, t, |_| {}, change);
    assert_eq!(refused(answer).word, core_gate::words::STALE);
}

#[test]
fn a_remade_task_does_not_recover_a_removed_tasks_choice() {
    let of_tasks = pack_tasks::declaration().keys;
    let decl = of_tasks.into_iter().find(|k| k.name == KEY).unwrap();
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
    let row = || row_place(&TASK, &key, store.snapshot().get(&key).as_ref(), None);
    let in_force = || {
        let at = ReadAt {
            row: row(),
            ..ReadAt::vault()
        };
        let read = at.member_in_force(&store.snapshot(), &keys, &KEY, "solo");
        read.unwrap().value
    };
    apply(
        core_setting::first_commit(&keys).put(make("first")),
        "first",
    );
    let slot = row().unwrap().slot(keys.get(&KEY).unwrap(), None).unwrap();
    let choice = names(&[("solo", "First")]);
    apply(
        core_setting::set(&store.snapshot(), &keys, &KEY, slot, choice).unwrap(),
        "set",
    );
    assert_eq!(in_force(), Value::Text("First".into()));
    let removed = core_setting::RowLeaves::Removed;
    let view = store.snapshot();
    let (clear, _) =
        core_setting::end_values_at_row(&view, &keys, None, &TASK, &key, None, removed);
    apply(clear.delete(key.clone()), "remove");
    apply(Batch::new().put(make("again")), "remake");
    assert!(row().is_some());
    assert_eq!(in_force(), Value::Absent);
}
