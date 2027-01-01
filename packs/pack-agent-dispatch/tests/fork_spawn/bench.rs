//! A project with a run under way in it, and what a test has that run do.

use crate::definitions::{Asked, Desk, Patch, RESOLVE, bytes};
use crate::seat::*;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, SwitchArgs, VersionRef};
use pack_agent_definitions::rules::tree::{Edit, Entry};
use pack_agent_definitions::verbs as saved;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_loop::body::carry::LocalStepPlan;
use pack_agent_loop::forms::{SeatEnd, SeatRun};
use pack_notes::forms::NoteNamed;
use pack_notes::verbs::{ARCHIVE, CREATE};
use pack_tasks::keys::FORK_TEMPLATE;
pub use proofs_host::models::id;
use proofs_host::{Build, Vault, done};

pub const NEED: Name = Name::new("dispatch.test_need");
const HOUR: u64 = 3_600_000;

pub const WORDS: &str = "Count the herons twice before you answer.";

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

pub type Choice<'a> = (&'a str, Option<&'a str>, Option<Patch>);

pub fn unnamed((kind, template, change): Choice<'_>, prompt: &RowKey, key: &str) -> Unnamed {
    let template = template.map(str::to_owned);
    let (kind, key) = (kind.to_owned(), Some(id(key)));
    let prompt = prompt.clone();
    (2, kind, template, change, NEED, prompt, None, key)
}

pub fn anchored(anchor: (Id, Option<u32>), launch: &Unnamed) -> Vec<u8> {
    [bytes(&(3u8, anchor)), bytes(launch)[1..].to_vec()].concat()
}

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

pub fn lead(more: &[Name]) -> Definition {
    let spawns = [SPAWN, saved::GET, saved::SEAT_OF, powers::READ];
    let verbs = spawns.iter().chain(more).cloned().collect();
    definition_fields("lead", verbs, Some(pack_agent_loop::PACK))
}

pub fn map(names: &[(&str, &str)]) -> Value {
    let text = |(kind, name): &(&str, &str)| (kind.to_string(), Value::Text(name.to_string()));
    Value::Map(names.iter().map(text).collect())
}

pub struct Bench {
    pub vault: Vault,
    pub script: ScriptedSeat,
    pub desk: Desk,
    pub place: Place,
    pub prompt: RowKey,

    pub lead: VersionRef,
    pub agent: Id,

    pub run: Id,
}

impl Bench {
    pub fn today(fields: Definition) -> Bench {
        let script = ScriptedSeat::default();
        let vault = open_vault(script.clone());
        Bench::start(vault, script, Desk::default(), fields, None)
    }

    pub fn under(fields: Definition, only: Option<Vec<Name>>) -> Bench {
        Bench::with_dispatch(pack_agent_dispatch::body(), Build::default(), fields, only)
    }

    pub fn with_dispatch(
        dispatch: impl CompiledBody + Send + Sync + 'static,
        build: Build,
        fields: Definition,
        only: Option<Vec<Name>>,
    ) -> Bench {
        let (script, desk) = (ScriptedSeat::default(), Desk::default());
        let seat = pack_agent_loop::body::body_with_local_steps(script.clone());
        let build = desk
            .observe(build)
            .with_pack(pack_agent_dispatch::declaration(), dispatch)
            .with_pack(pack_agent_loop::declaration(), seat)
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        Bench::start(installed(build), script, desk, fields, only)
    }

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
            narrowing: only.map(|verbs| Narrowing {
                verbs,
                places: vec![place],
            }),
            id: Some(id("lead")),
            ..named(&saved.made, &prompt)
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
            agent: admitted,
            run,
        };
        assert_eq!(bench.tries(run).len(), 1, "the named start is under way");
        bench
    }

    pub fn child(&self, key: &str) -> Id {
        child_id(&self.agent, &id(key))
    }

    pub fn fork(&self, choice: Choice<'_>, key: &str) -> LocalStepPlan {
        self.spawn(bytes(&unnamed(choice, &self.prompt, key)))
    }

    pub fn spawn(&self, args: Vec<u8>) -> LocalStepPlan {
        step(SPAWN, args, self.place)
    }

    pub fn go(&mut self, steps: Vec<LocalStepPlan>) {
        let steps = steps.into_iter().chain([wait()]).collect();
        self.script.script_child(self.run, steps);
        self.vault.machine.later(HOUR);
        self.vault.tick_reports(60);
    }

    pub fn tries(&self, run: Id) -> Vec<SeatRun> {
        let mut seen = self.script.seen_runs();
        seen.retain(|seen| seen.id == run);
        seen
    }

    pub fn table(&mut self, table: &str) -> Vec<(RowKey, Row)> {
        let mut rows = self.vault.rows_and_reopen();
        rows.retain(|(key, _)| key.table.as_str() == table);
        rows
    }

    pub fn holding_the_words(&mut self) -> Vec<String> {
        let held = self.vault.tables_holding(WORDS.as_bytes());
        self.vault.reopen();
        held
    }

    pub fn ends(&mut self, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
        let effects = Receipts::read(&self.vault.rows_and_reopen());
        let agent = Holder::person(PersonId(self.agent));
        let own = effects.get(verb).iter().filter(|r| r.actor == agent);
        let end = |r: &Receipt| (r.end, r.word.as_ref().map(ToString::to_string));
        own.map(end).collect()
    }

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

    pub fn switch(&mut self, verb: Name) {
        let definition = self.lead.definition;
        let args = SwitchArgs { definition };
        let switched = self.vault.owner_answer(verb.clone(), &args, self.place);
        self.vault.done_or_confirmed(switched, &verb);
    }

    pub fn owner_spawns(&mut self, args: Vec<u8>) -> CallAnswer {
        let frame = core_pack_api::ActInput {
            args,
            ..core_pack_api::ActInput::default()
        };
        self.vault.owner_frame(SPAWN, frame, self.place)
    }

    pub fn set(&mut self, names: &[(&str, &str)]) {
        let set = self.vault.set(None, FORK_TEMPLATE, map(names));
        done(set, &core_gate::core_body::part_a::setting::SET);
    }
}
