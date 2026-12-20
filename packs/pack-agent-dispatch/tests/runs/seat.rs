//! Shared scripted real-loop seat harness and `start_child` helper for `tests/runs`.

use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{CallAnswer, Receipt};
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Declaration};
use pack_agent_definitions::forms::{AdmitArgs, Admitted, Bound, Definition, SaveArgs, Saved};
use pack_agent_definitions::verbs as agentdef_verbs;
use pack_agent_dispatch::forms::{SpawnArgs, Spawned};
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::body::carry::{CarriedCall, LocalStepInput, LocalStepPlan, LocalStepSource};
use pack_agent_loop::forms::{SeatEnd, SeatRun};
use pack_notes::forms::{CreateArgs, Created, Overrides};
use proofs_host::{Build, Vault, done};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// Standard world place used across `runs` tests.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("dispatch.runs.test"), &[b"home"]))
}

/// A second disjoint world place used to test place-cut refusals.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("dispatch.runs.test"), &[b"elsewhere"]))
}

/// Shared thread-safe scripted step source installed into the real `pack-agent-loop` seat.
/// Holds scripts outside the vault as stand-in behavior; only Gate facts decide admission.
#[derive(Clone, Default)]
pub struct ScriptedSeat {
    inner: Arc<Mutex<SeatState>>,
}

#[derive(Default)]
struct SeatState {
    per_child: BTreeMap<Id, VecDeque<LocalStepPlan>>,
    fallback: VecDeque<LocalStepPlan>,
    seen: Vec<SeatRun>,
}

impl ScriptedSeat {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues steps for a specific child id (executed in order across tries).
    pub fn script_child(&self, child: Id, steps: Vec<LocalStepPlan>) {
        let mut guard = self.inner.lock().expect("seat lock");
        guard.per_child.entry(child).or_default().extend(steps);
    }

    /// Returns every `SeatRun` handed to the seat in order.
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
        guard.fallback.pop_front().unwrap_or(LocalStepPlan {
            call: None,
            narrowing_place: None,
            end: SeatEnd::Ended,
        })
    }
}

/// Opens a fresh rooted base-host vault with real `agentdef`, `dispatch`, `loop` (with the
/// host-installed pure local step source), and `notes`, plus optional extra real packs.
pub fn open_vault_with(
    seat: ScriptedSeat,
    extra: Vec<(
        Declaration,
        Box<dyn core_pack_api::CompiledBody + Send + Sync>,
    )>,
) -> Vault {
    let mut build = Build::default()
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(
            pack_agent_loop::declaration(),
            pack_agent_loop::body::body_with_local_steps(seat),
        )
        .with_pack(pack_notes::declaration(), pack_notes::body());
    let mut decls = vec![
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        pack_agent_loop::declaration(),
        pack_notes::declaration(),
    ];
    for (decl, body) in extra {
        struct BoxedBody(Box<dyn core_pack_api::CompiledBody + Send + Sync>);
        impl core_pack_api::CompiledBody for BoxedBody {
            fn pin(&self) -> core_pack_api::Pin {
                self.0.pin()
            }
            fn call(
                &self,
                name: &Name,
                cx: &core_pack_api::ActContext,
                view: &dyn core_pack_api::rows::store::View,
                input: &[u8],
                core: &dyn core_pack_api::CoreCalls,
            ) -> Result<core_pack_api::Answer, core_pack_api::base::register::Refusal> {
                self.0.call(name, cx, view, input, core)
            }
            fn hook(
                &self,
                hook: &Name,
                cx: &core_pack_api::ActContext,
                view: &dyn core_pack_api::rows::store::View,
                point: &core_pack_api::HookPoint,
            ) -> Result<Vec<core_pack_api::HookOutcome>, core_pack_api::base::register::Refusal>
            {
                self.0.hook(hook, cx, view, point)
            }
            fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
                self.0.reads_input(verb, input)
            }
        }
        decls.push(decl.clone());
        build = build.with_pack(decl, BoxedBody(body));
    }
    let mut vault = Vault::open(build);
    for decl in &decls {
        vault.install(decl);
    }
    vault.never_ask_for_reversible_work();
    vault
}

pub fn open_vault(seat: ScriptedSeat) -> Vault {
    open_vault_with(seat, Vec::new())
}

/// Registers an admitted agent on this vault's executor machine via `machine.name_agent`
/// so reversible writes execute automatically under GR-8.
pub fn register_agent_on_executor(vault: &mut Vault, agent: Id) {
    let machine = MachineId(vault.this_machine().id);
    let ans = vault.owner_answer(
        NAME_AGENT,
        &AgentNamed {
            agent: PersonId(agent),
            machine,
            moved_from: None,
        },
        core_vault::log::log_place(),
    );
    vault.done_or_confirmed(ans, &NAME_AGENT);
}

/// Builds a definition targeting the real `loop` seat (or `None` for the default seat).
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

/// Saves a definition at `place`, admits that version, and registers the resident agent on the
/// executor machine.
pub fn save_and_admit(vault: &mut Vault, fields: Definition, place: Place) -> (Saved, Admitted) {
    let saved: Saved = vault.owner(
        agentdef_verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields,
        },
        place,
    );
    let admit_ans = vault.owner_answer(
        agentdef_verbs::ADMIT,
        &AdmitArgs {
            definition: saved.made.definition,
            version: saved.made.version,
        },
        place,
    );
    let admitted: Admitted = match admit_ans {
        CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("admitted"),
        CallAnswer::Held { .. } => {
            vault.confirm_the_one_open_ask();
            let made: Vec<pack_agent_definitions::forms::MadeSeen> = vault.owner(
                agentdef_verbs::MADE_FROM,
                &pack_agent_definitions::forms::MadeFromArgs {
                    definition: saved.made.definition,
                },
                place,
            );
            let resident = made
                .into_iter()
                .find(|m| m.from == saved.made)
                .expect("admitted resident");
            Admitted {
                agent: resident.made,
                from: saved.made,
                digest: core_pack_api::ContentHash([0; 32]),
                definition_stopped: None,
            }
        }
        other => panic!("unexpected admit answer: {other:?}"),
    };
    register_agent_on_executor(vault, admitted.agent);
    (saved, admitted)
}

/// Creates a real note row at `place` as the human Owner and returns its `RowKey`.
pub fn create_note(vault: &mut Vault, title: &str, text: &str, place: Place) -> RowKey {
    let mut args = note_create_args(title, text);
    args.source = Source::UserStated;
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
        source: Source::Generated,
        written_from: Vec::new(),
        origin: None,
    }
}

pub fn note_step(title: &str, text: &str, place: Place, end: SeatEnd) -> LocalStepPlan {
    LocalStepPlan {
        call: Some(CarriedCall {
            verb: pack_notes::verbs::CREATE,
            args: postcard::to_allocvec(&note_create_args(title, text)).expect("encodes"),
            place: None,
        }),
        narrowing_place: Some(place),
        end,
    }
}

/// Calls `dispatch.spawn` through the real base host as `caller` (or Owner when `None`)
/// and decodes `Spawned`.
pub fn start_child(
    vault: &mut Vault,
    caller: Option<proofs_host::LetIn>,
    args: &SpawnArgs,
    place: Place,
) -> Spawned {
    let ans = match caller {
        Some(who) => vault.call_as(&who.key, dispatch_verbs::SPAWN, args, place),
        None => vault.owner_answer(dispatch_verbs::SPAWN, args, place),
    };
    let (bytes, _) = done(ans, &dispatch_verbs::SPAWN);
    postcard::from_bytes(&bytes).expect("Spawned decodes")
}

/// Calls `dispatch.spawn` as Owner with an explicit `RunCut` outer frame and returns the raw
/// `CallAnswer`.
pub fn call_owner_spawn_with_cut(
    vault: &mut Vault,
    tag: &str,
    args: &SpawnArgs,
    cut: &core_pack_api::carry::RunCut,
    place: Place,
) -> CallAnswer {
    let entry = ActInput {
        args: postcard::to_allocvec(args).expect("encodes"),
        ..ActInput::default()
    };
    let call = core_gate::types::CallId::of(&[b"dispatch.runs.cut", tag.as_bytes()]);
    vault
        .host()
        .call_with_this_machines_key(call, dispatch_verbs::SPAWN, cut.frame(&entry), place)
        .expect("machine key signs")
}

/// Reads all stored receipts for `verb` directly from `TABLE_RECEIPT`.
pub fn receipts_for(vault: &mut Vault, verb: &Name) -> Vec<Receipt> {
    let mut out = Vec::new();
    for (key, row) in vault.stored_rows() {
        if key.table == TABLE_RECEIPT
            && let Ok(receipt) = row.read_in_form::<Receipt>()
            && receipt.verb == *verb
        {
            out.push(receipt);
        }
    }
    out
}

/// Returns all `notes.note` titles stored in the vault.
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
