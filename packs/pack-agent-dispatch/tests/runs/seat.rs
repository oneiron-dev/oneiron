use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{BodyForm, EffectDecl, Undo, VerbDecl, Version};
use core_pack_api::{CompiledBody, Declaration};
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, BindArgs, Bound, Definition, MadeSeen, SaveArgs, Saved, VersionRef,
};
use pack_agent_definitions::verbs as agentdef_verbs;
use pack_agent_dispatch::forms::{SpawnArgs, Spawned, names};
use pack_agent_dispatch::ports;
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::body::carry::{CarriedCall, LocalStepInput, LocalStepPlan, LocalStepSource};
use pack_agent_loop::forms::{SeatEnd, SeatRun};
use pack_notes::forms::{CreateArgs, Created, Overrides};
use proofs_host::{Build, Vault, decode, models::encode};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

#[path = "../../../test_agent_pack.rs"]
pub mod harness;
pub use harness::{Call, answer, probe};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("dispatch.runs.test"), &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("dispatch.runs.test"), &[b"elsewhere"]))
}

#[derive(Clone, Default)]
pub struct ScriptedSeat {
    inner: Arc<Mutex<SeatState>>,
}

#[derive(Default)]
struct SeatState {
    per_child: BTreeMap<Id, VecDeque<LocalStepPlan>>,
    seen: Vec<SeatRun>,
}

impl ScriptedSeat {
    pub fn script_child(&self, child: Id, steps: Vec<LocalStepPlan>) {
        let mut guard = self.inner.lock().expect("seat lock");
        guard.per_child.entry(child).or_default().extend(steps);
    }

    pub fn seen_runs(&self) -> Vec<SeatRun> {
        self.inner.lock().expect("seat lock").seen.clone()
    }
}

impl LocalStepSource for ScriptedSeat {
    fn next_step(&self, input: &LocalStepInput) -> LocalStepPlan {
        let mut guard = self.inner.lock().expect("seat lock");
        guard.seen.push(input.run.clone());
        if let Some(plan) = guard
            .per_child
            .get_mut(&input.run.id)
            .and_then(VecDeque::pop_front)
        {
            return plan;
        }
        LocalStepPlan {
            call: None,
            narrowing_place: None,
            end: SeatEnd::Ended,
        }
    }
}

pub fn scripted(seat: ScriptedSeat, dispatch: impl CompiledBody + Send + Sync + 'static) -> Build {
    Build::default()
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(pack_agent_dispatch::declaration(), dispatch)
        .with_pack(
            pack_agent_loop::declaration(),
            pack_agent_loop::body::body_with_local_steps(seat),
        )
        .with_pack(pack_notes::declaration(), pack_notes::body())
}

pub fn installed(build: Build) -> Vault {
    let mut vault = harness::installed(build);
    vault.never_ask_for_reversible_work();
    vault
}

pub fn open_vault(seat: ScriptedSeat) -> Vault {
    installed(scripted(seat, pack_agent_dispatch::body()))
}

pub fn definition_fields(name: &str, verbs: Vec<Name>, seat: Option<Name>) -> Definition {
    Definition {
        name: name.to_string(),
        description: format!("test definition {name}"),
        instructions: format!("instructions for {name}"),
        seat,
        bound: Bound {
            verbs,
            places: Vec::new(),
            propose_only: false,
        },
        ..Definition::default()
    }
}

pub fn save(vault: &mut Vault, fields: impl Serialize, place: Place) -> Saved {
    vault.owner(
        agentdef_verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields,
        },
        place,
    )
}

pub fn bind(vault: &mut Vault, agent: Id, version: &VersionRef, place: Place) {
    let bind = BindArgs {
        agent,
        definition: version.definition,
        version: version.version,
    };
    let made: Vec<MadeSeen> = vault.owner(agentdef_verbs::BIND, &bind, place);
    assert!(made.iter().any(|m| m.made == agent && m.from == *version));
}

pub fn save_and_admit(vault: &mut Vault, fields: impl Serialize, place: Place) -> (Saved, Id) {
    let saved = save(vault, fields, place);
    let admit_ans = vault.owner_answer(
        agentdef_verbs::ADMIT,
        &AdmitArgs {
            definition: saved.made.definition,
            version: saved.made.version,
        },
        place,
    );
    let agent = match admit_ans {
        CallAnswer::Done { output, .. } => decode::<Admitted>(&output).agent,
        CallAnswer::Held { .. } => {
            vault.confirm_the_one_open_ask();
            let made: Vec<pack_agent_definitions::forms::MadeSeen> = vault.owner(
                agentdef_verbs::MADE_FROM,
                &pack_agent_definitions::forms::MadeFromArgs {
                    definition: saved.made.definition,
                },
                place,
            );
            made.into_iter()
                .find(|m| m.from == saved.made)
                .expect("admitted resident")
                .made
        }
        other => panic!("unexpected admit answer: {other:?}"),
    };
    vault.name_agent(PersonId(agent));
    (saved, agent)
}

pub fn create_note(vault: &mut Vault, title: &str, text: &str, place: Place) -> RowKey {
    let mut args = note_create_args(title, text);
    args.source = Some(Source::UserStated);
    let created: Created = vault.owner(pack_notes::verbs::CREATE, &args, place);
    RowKey::by_id(TABLE_ENTITY, created.note)
}

pub fn note_create_args(title: &str, text: &str) -> CreateArgs {
    CreateArgs {
        kind: "observation".to_string(),
        title: title.to_string(),
        text: text.to_string(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Some(Source::Generated),
        written_from: Vec::new(),
        origin: None,
    }
}

pub fn action(verb: Name, args: Vec<u8>, place: Place, end: SeatEnd) -> LocalStepPlan {
    LocalStepPlan {
        call: Some(CarriedCall {
            verb,
            args,
            place: None,
        }),
        narrowing_place: Some(place),
        end,
    }
}

pub fn step(verb: Name, args: Vec<u8>, place: Place) -> LocalStepPlan {
    let next = SeatEnd::Parked {
        after_ms: 0,
        left: b"next".to_vec(),
    };
    action(verb, args, place, next)
}

pub fn note_step(title: &str, text: &str, place: Place, end: SeatEnd) -> LocalStepPlan {
    let args = note_create_args(title, text);
    action(pack_notes::verbs::CREATE, encode(&args), place, end)
}

pub fn named(version: &VersionRef, prompt: &RowKey) -> SpawnArgs {
    SpawnArgs {
        definition: version.definition,
        version: Some(version.version),
        need: Name::new("dispatch.test_need"),
        prompt: prompt.clone(),
        narrowing: None,
        id: None,
    }
}

pub fn start_child(
    vault: &mut Vault,
    caller: Option<proofs_host::LetIn>,
    args: &SpawnArgs,
    place: Place,
) -> Spawned {
    vault.done_by(
        caller.map(|who| who.key),
        dispatch_verbs::SPAWN,
        args,
        place,
    )
}

pub struct Receipts(BTreeMap<Name, Vec<Receipt>>);

impl Receipts {
    pub fn read(rows: &[(RowKey, Row)]) -> Self {
        let mut receipts: BTreeMap<Name, Vec<Receipt>> = BTreeMap::new();
        for (_, row) in rows.iter().filter(|(key, _)| key.table == TABLE_RECEIPT) {
            let receipt: Receipt = row.read_in_form().unwrap();
            receipts
                .entry(receipt.verb.clone())
                .or_default()
                .push(receipt);
        }
        Self(receipts)
    }

    pub fn get(&self, verb: &Name) -> &[Receipt] {
        self.0.get(verb).map_or(&[], Vec::as_slice)
    }

    #[track_caller]
    pub fn expect(&self, actor: Option<Id>, verb: Name, applied: usize, denied: &[(&str, usize)]) {
        let who = actor.map(Holder::person);
        let mut passed = 0;
        let mut refused: BTreeMap<&str, usize> = BTreeMap::new();
        for r in self
            .get(&verb)
            .iter()
            .filter(|r| who.is_none_or(|who| r.actor == who))
        {
            match r.end {
                ReceiptEnd::Applied => passed += 1,
                ReceiptEnd::Refused => {
                    *refused
                        .entry(r.word.as_ref().unwrap().as_str())
                        .or_default() += 1
                }
                _ => panic!("unexpected receipt for {verb}: {r:?}"),
            }
        }
        assert_eq!(passed, applied, "applied {verb} by {actor:?}");
        assert_eq!(
            refused,
            denied.iter().copied().collect(),
            "refused {verb} by {actor:?}"
        );
    }
}

pub fn stored_note_titles(vault: &mut Vault) -> Vec<String> {
    let mut titles = Vec::new();
    for (key, row) in vault.stored_rows() {
        if key.table == TABLE_ENTITY
            && row.kind == pack_notes::kinds::NOTE
            && let Some(entity) = row.read::<core_pack_api::rows::memory::EntityBody>()
        {
            titles.push(entity.label);
        }
    }
    titles
}

pub fn write(name: Name, args: Name, output: Name, effects: &[Name]) -> VerbDecl {
    VerbDecl::write(name, args, output, REVERSIBLE_WORK, Undo::Unstated, effects)
}

pub fn effect(name: Name) -> EffectDecl {
    EffectDecl {
        name,
        guarded: false,
    }
}

pub fn entry(pack: &Name, operation: &str) -> Name {
    Name::parse(&format!("{pack}.{operation}")).unwrap()
}

pub fn seat_declaration(pack: Name, writable: bool, powers: &[Name]) -> Declaration {
    let verb = |suffix: &str| entry(&pack, suffix);
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![ports::SEAT];
    let run = if writable {
        d.effects = vec![effect(verb("fx"))];
        write(
            verb("run"),
            names::SEAT_RUN,
            names::SEAT_ENDED,
            &[verb("fx")],
        )
    } else {
        VerbDecl::read(verb("run"), names::SEAT_RUN, names::SEAT_ENDED)
    };
    d.verbs = vec![
        VerbDecl::read(verb("desc"), names::SEAT_NOTHING, names::SEAT_DESCRIBED)
            .filling(ports::SEAT, ports::SEAT_DESCRIBE),
        run.filling(ports::SEAT, ports::SEAT_RUN),
        VerbDecl::read(verb("note"), names::SEAT_NOTE, names::SEAT_NOTED)
            .filling(ports::SEAT, ports::SEAT_NOTE),
    ];
    d.grant_asked.powers = d
        .verbs
        .iter()
        .map(|v| v.name.clone())
        .chain(powers.iter().cloned())
        .collect();
    d.words.error_words = vec![verb("err")];
    d
}
