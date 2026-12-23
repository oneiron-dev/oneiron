//! A project with a run under way in it, and what a test has that run do.

use crate::definitions::{Asked, Definitions, Desk, Patch, RESOLVE, bytes};
use crate::seat::*;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{CompiledBody, Declaration};
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, SwitchArgs, VersionRef};
use pack_agent_definitions::rules::tree::{Edit, Entry};
use pack_agent_definitions::verbs as saved;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::{SeatEnd, SeatRun};
use pack_notes::forms::NoteNamed;
use pack_notes::verbs::{ARCHIVE, CREATE};
use pack_tasks::keys::FORK_TEMPLATE;
use proofs_host::{Build, Vault, done};

pub const NEED: Name = Name::new("dispatch.test_need");
const HOUR: u64 = 3_600_000;
/// The words of an inline change: no other text of these vaults holds them.
pub const WORDS: &str = "Count the herons twice before you answer.";

pub fn id(text: &str) -> Id {
    Id::of(Purpose::new("dispatch.fork.test"), &[text.as_bytes()])
}

/// The arguments of an unnamed fork, in the order they are published: the tag, the kind, the template, the change,
/// the need, the prompt, the narrowing, the repeat key.
pub type Unnamed = (
    u8,
    String,
    Option<String>,
    Option<Patch>,
    Name,
    RowKey,
    Option<Narrowing>,
    Option<Id>,
);

/// What a launch chooses by: its kind, a template by name, one change.
pub type Choice<'a> = (&'a str, Option<&'a str>, Option<Patch>);

pub fn unnamed((kind, template, change): Choice<'_>, prompt: &RowKey, key: &str) -> Unnamed {
    let template = template.map(str::to_owned);
    let (kind, key) = (kind.to_owned(), Some(id(key)));
    let prompt = prompt.clone();
    (2, kind, template, change, NEED, prompt, None, key)
}

/// The same launch from a named definition: its own tag, the definition and its version, then the same fields.
pub fn anchored(anchor: (Id, Option<u32>), launch: &Unnamed) -> Vec<u8> {
    [bytes(&(3u8, anchor)), bytes(launch)[1..].to_vec()].concat()
}

/// One block more, at the root.
pub fn added(text: &str) -> Patch {
    let entry = Entry {
        id: "one-shot".into(),
        parent: None,
        key: "note".into(),
        labels: Vec::new(),
        text: Some(text.into()),
    };
    Patch {
        edits: vec![Edit::Add(entry)],
        ..Patch::default()
    }
}

// ---- what a run does ----

/// One forwarded call, after which the run goes on at once.
pub fn step(verb: Name, args: Vec<u8>, place: Place) -> LocalStepPlan {
    LocalStepPlan {
        call: Some(CarriedCall {
            verb,
            args,
            place: None,
        }),
        narrowing_place: Some(place),
        end: SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        },
    }
}

/// Nothing, until an hour has passed.
pub fn wait() -> LocalStepPlan {
    LocalStepPlan {
        call: None,
        narrowing_place: None,
        end: SeatEnd::Parked {
            after_ms: HOUR,
            left: b"later".to_vec(),
        },
    }
}

pub fn note(title: &str, place: Place) -> LocalStepPlan {
    let args = note_create_args(title, "written by the run itself");
    step(CREATE, bytes(&args), place)
}

pub fn archive(note: &RowKey, place: Place) -> LocalStepPlan {
    let note = Id::from_stored(&note.key).expect("a note's own key");
    step(ARCHIVE, bytes(&NoteNamed { note }), place)
}

pub fn trace(child: Id, place: Place) -> LocalStepPlan {
    step(RESOLVE, bytes(&Asked::Run { child }), place)
}

/// The definition of the run that forks: what a spawn reads and is under, and `more`.
pub fn lead(more: &[Name]) -> Definition {
    let spawns = [SPAWN, saved::GET, saved::SEAT_OF, powers::READ];
    let verbs = spawns.iter().chain(more).cloned().collect();
    definition_fields("lead", verbs, Some(pack_agent_loop::PACK))
}

pub fn map(names: &[(&str, &str)]) -> Value {
    let text = |(kind, name): &(&str, &str)| (kind.to_string(), Value::Text(name.to_string()));
    Value::Map(names.iter().map(text).collect())
}

// ---- the project ----

pub struct Bench {
    pub vault: Vault,
    pub script: ScriptedSeat,
    pub desk: Desk,
    pub place: Place,
    pub prompt: RowKey,
    /// The version the run was admitted as, and its resident.
    pub lead: VersionRef,
    pub agent: Id,
    /// The run itself.
    pub run: Id,
}

impl Bench {
    /// The packs of `runs` and nothing beside them, all of them real.
    pub fn today(fields: Definition) -> Bench {
        let script = ScriptedSeat::new();
        let vault = open_vault(script.clone());
        Bench::start(vault, script, Desk::default(), fields, None)
    }

    /// The same with the desk of `definitions` and the pack that has the Setting.
    pub fn with_the_read(fields: Definition) -> Bench {
        Bench::under(fields, None)
    }

    /// The same, the run itself started with no more than the verbs `only`.
    pub fn under(fields: Definition, only: Option<Vec<Name>>) -> Bench {
        Bench::with_dispatch(
            pack_agent_dispatch::body(),
            Build::default(),
            &[],
            fields,
            only,
        )
    }

    /// The same with `dispatch` for the pack's body, and the packs `more` of `build` installed too.
    pub fn with_dispatch(
        dispatch: impl CompiledBody + Send + Sync + 'static,
        build: Build,
        more: &[Declaration],
        fields: Definition,
        only: Option<Vec<Name>>,
    ) -> Bench {
        let (script, desk) = (ScriptedSeat::new(), Desk::default());
        let seat = pack_agent_loop::body::body_with_local_steps(script.clone());
        let build = build
            .with_pack(
                pack_agent_definitions::declaration(),
                Definitions::new(desk.clone()),
            )
            .with_pack(pack_agent_dispatch::declaration(), dispatch)
            .with_pack(pack_agent_loop::declaration(), seat)
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        let mut vault = Vault::open(build);
        let packs = [
            pack_agent_definitions::declaration(),
            pack_agent_dispatch::declaration(),
            pack_agent_loop::declaration(),
            pack_notes::declaration(),
            pack_tasks::declaration(),
        ];
        for pack in packs.iter().chain(more) {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        Bench::start(vault, script, desk, fields, only)
    }

    /// The Owner admits `fields` in a project and starts them there by name, as ever. The run waits for [`Self::go`].
    fn start(
        mut vault: Vault,
        script: ScriptedSeat,
        desk: Desk,
        fields: Definition,
        only: Option<Vec<Name>>,
    ) -> Bench {
        let place = vault.start_project("Alpha", home().world);
        let prompt = create_note(&mut vault, "Brief", "weigh the two designs", place);
        let (saved, admitted) = save_and_admit(&mut vault, fields, place);
        let run = child_id(&vault.owner_person().0, &id("lead"));
        script.script_child(run, vec![wait()]);
        let named = SpawnArgs {
            definition: saved.made.definition,
            version: Some(saved.made.version),
            need: NEED,
            prompt: prompt.clone(),
            narrowing: only.map(|verbs| Narrowing {
                verbs,
                places: vec![place],
            }),
            id: Some(id("lead")),
        };
        let started = start_child(&mut vault, None, &named, place);
        assert_eq!(started.child, run);
        vault.tick_reports(4);
        let bench = Bench {
            vault,
            script,
            desk,
            place,
            prompt,
            lead: saved.made,
            agent: admitted.agent,
            run,
        };
        assert_eq!(bench.tries(run).len(), 1, "the named start is under way");
        bench
    }

    /// The run that this run starts under the repeat key `key`.
    pub fn child(&self, key: &str) -> Id {
        child_id(&self.agent, &id(key))
    }

    /// The run forwards one launch by `choice`.
    pub fn fork(&self, choice: Choice<'_>, key: &str) -> LocalStepPlan {
        self.spawn(bytes(&unnamed(choice, &self.prompt, key)))
    }

    pub fn spawn(&self, args: Vec<u8>) -> LocalStepPlan {
        step(SPAWN, args, self.place)
    }

    /// The run takes `steps` one after the other and waits again; every run it started goes to its end.
    pub fn go(&mut self, steps: Vec<LocalStepPlan>) {
        let steps = steps.into_iter().chain([wait()]).collect();
        self.script.script_child(self.run, steps);
        self.vault.machine.later(HOUR);
        self.vault.tick_reports(60);
    }

    /// The tries of one run, in order.
    pub fn tries(&self, run: Id) -> Vec<SeatRun> {
        let mut seen = self.script.seen_runs();
        seen.retain(|seen| seen.id == run);
        seen
    }

    /// Every row as it is stored; the vault is opened again.
    pub fn rows(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    /// The rows of `table`.
    pub fn table(&mut self, table: &str) -> Vec<(RowKey, Row)> {
        let mut rows = self.rows();
        rows.retain(|(key, _)| key.table.as_str() == table);
        rows
    }

    /// The tables a row of which holds the words of the change, a table once for each row.
    pub fn holding_the_words(&mut self) -> Vec<String> {
        let held = self.vault.tables_holding(WORDS.as_bytes());
        self.vault.reopen();
        held
    }

    /// The receipts of the resident's own acts with `verb`: how each ended, and by which word.
    pub fn ends(&mut self, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
        let receipts = receipts_for(&mut self.vault, verb);
        self.vault.reopen();
        let agent = Holder::person(PersonId(self.agent));
        let own = receipts.into_iter().filter(|r| r.actor == agent);
        let end = |r: Receipt| (r.end, r.word.map(|word| word.to_string()));
        own.map(end).collect()
    }

    /// How many of those acts ended refused with `word`.
    pub fn refused(&mut self, verb: &Name, word: &str) -> usize {
        let end = (ReceiptEnd::Refused, Some(word.to_owned()));
        let ends = self.ends(verb);
        ends.iter().filter(|ended| **ended == end).count()
    }

    pub fn titles(&mut self) -> Vec<String> {
        let titles = stored_note_titles(&mut self.vault);
        self.vault.reopen();
        titles
    }

    pub fn is_archived(&mut self, note: &RowKey) -> bool {
        let named = |key: &RowKey| key.key.windows(note.key.len()).any(|part| part == note.key);
        let marks = self.table("memory.archived");
        marks.iter().any(|(key, _)| named(key))
    }

    /// Saves a definition nobody admits, for a template to name.
    pub fn save(&mut self, name: &str, verbs: &[Name]) -> VersionRef {
        let fields = definition_fields(name, verbs.to_vec(), None);
        self.save_after(None, fields)
    }

    pub fn save_after(&mut self, before: Option<VersionRef>, fields: Definition) -> VersionRef {
        let args = SaveArgs {
            definition: before.map(|made| made.definition),
            after: before.map(|made| made.version),
            fields,
        };
        let saved: Saved = self.vault.owner(saved::SAVE, &args, self.place);
        saved.made
    }

    /// The Owner switches the run's own definition off or on.
    pub fn switch(&mut self, verb: Name) {
        let definition = self.lead.definition;
        let args = SwitchArgs { definition };
        let switched = self.vault.owner_answer(verb.clone(), &args, self.place);
        self.vault.done_or_confirmed(switched, &verb);
    }

    /// The Owner's own call of the spawn with `args` as they are.
    pub fn owner_spawns(&mut self, args: Vec<u8>) -> CallAnswer {
        let frame = core_pack_api::ActInput {
            args,
            ..core_pack_api::ActInput::default()
        };
        self.vault.owner_frame(SPAWN, frame, self.place)
    }

    /// The Setting of the whole vault: which template each kind takes.
    pub fn set(&mut self, names: &[(&str, &str)]) {
        let set = self.vault.set(None, FORK_TEMPLATE, map(names));
        done(set, &core_gate::core_body::part_a::setting::SET);
    }
}
