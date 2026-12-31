//! Notes in a rooted vault: written, listed, found and opened at a place by the Owner or a member.
#![allow(dead_code)]

use core_pack_api::Declaration;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::*;
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn id(of: &str) -> Id {
    Id::of(Purpose::new("notes.test"), &[of.as_bytes()])
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

pub fn named(note: Id) -> NoteNamed {
    NoteNamed { note }
}

/// A plain note of `kind`.
pub fn note(kind: &str, title: &str, text: &str) -> CreateArgs {
    CreateArgs {
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    }
}

/// The same with a level of its own; `WriterOnly` locks it for whoever writes it.
pub fn at_level(level: Level, note: CreateArgs) -> CreateArgs {
    let level = Some(level);
    let overrides = Overrides {
        level,
        ..note.overrides
    };
    CreateArgs { overrides, ..note }
}

pub fn locked(kind: &str, title: &str, text: &str) -> CreateArgs {
    at_level(Level::WriterOnly, note(kind, title, text))
}

pub fn kind(kind: &str, level: Level) -> KindArgs {
    KindArgs {
        kind: kind.into(),
        name: kind.into(),
        extraction: Extraction::AfterSeal,
        level,
        retention: Retention::Durable,
        archive_after_days: None,
    }
}

pub struct Notes {
    pub v: Vault,
    /// Where the calls are made.
    pub at: Place,
}

/// Who calls: the Owner (`None`) or a member.
pub type Who = Option<LetIn>;

impl Notes {
    pub fn open() -> Notes {
        Notes::beside(Build::default())
    }

    /// The same with the packs of `others`, installed after it.
    pub fn beside(others: Build) -> Notes {
        Self::with_body(others, body())
    }

    pub(crate) fn with_body(
        others: Build,
        notes: impl core_pack_api::CompiledBody + Send + Sync + 'static,
    ) -> Notes {
        let more: Vec<Declaration> = others.compiled.clone();
        let mut v = Vault::open(others.with_pack(declaration(), notes));
        for pack in [declaration()].iter().chain(&more) {
            v.install(pack);
        }
        Notes { v, at: home() }
    }

    /// Calls forwarded to notes in a Gate-proved run, with a step inside the called body.
    pub fn with_runs(
        others: Build,
    ) -> (
        Notes,
        proofs_host::Steps,
        proofs_host::running_pack::Runs,
        LetIn,
    ) {
        use core_pack_api::decls::grant::{Holder, Reach};
        use proofs_host::running_pack::{Runs, START};
        use proofs_host::{Steered, Steps};

        let runs = Runs::of(pack_notes::PACK);
        let others = others.with_pack(runs.declaration(), runs.clone());
        let steps = Steps::default();
        let mut notes = Self::with_body(others, Steered::new(body(), steps.clone()));
        notes.v.never_ask_for_reversible_work();
        let agent = notes.v.let_in_agent("Robin", Some(notes.at));
        notes.v.name_agent(agent.person);
        notes.v.give(
            Holder::person(agent.person),
            None,
            &[START],
            Reach::At(notes.at),
        );
        (notes, steps, runs, agent)
    }

    pub fn member(&mut self, label: &str) -> LetIn {
        self.v.let_in(label, Some(self.at))
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        let key = who.map(|who| who.key);
        self.v.done_by(key, verb, args, self.at)
    }

    /// The word a call is refused with.
    #[track_caller]
    pub fn no<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Name {
        let answer = match who {
            Some(who) => self.v.call_as(&who.key, verb, args, self.at),
            None => self.v.owner_answer(verb, args, self.at),
        };
        refused(answer).word
    }

    pub fn write(&mut self, who: Who, note: &CreateArgs) -> Id {
        let made: Created = self.call(who, verbs::CREATE, note);
        made.note
    }

    /// A move of a note's life: its state after it.
    pub fn status(&mut self, who: Who, verb: Name, note: Id) -> Status {
        let state: NoteState = self.call(who, verb, &named(note));
        state.status
    }

    /// The notes of the plain list, the newest first.
    pub fn listed(&mut self, who: Who) -> Vec<Id> {
        let seen: Vec<NoteSeen> = self.call(who, verbs::LIST, &ListArgs::default());
        seen.into_iter().map(|note| note.note).collect()
    }

    pub fn found(&mut self, who: Who, words: &str) -> Vec<Id> {
        let (words, kind, count) = (words.into(), None, None);
        let args = FindArgs { words, kind, count };
        let hits: Vec<NoteFound> = self.call(who, verbs::FIND, &args);
        hits.into_iter().map(|hit| hit.note.note).collect()
    }

    pub fn view(&mut self, who: Who, note: Id) -> BriefView {
        self.call(who, verbs::BRIEF_VIEW, &named(note))
    }

    /// How many rows a table holds.
    pub fn rows(&mut self, table: Name) -> usize {
        let rows = self.v.rows_and_reopen().into_iter();
        rows.filter(|(key, _)| key.table == table).count()
    }

    /// The tables whose rows hold these words.
    pub fn holding(&mut self, words: &str) -> Vec<String> {
        let tables = self.v.tables_holding(words.as_bytes());
        self.v.reopen();
        tables
    }

    /// So many days pass, and the jobs that are due run.
    pub fn days(&mut self, days: u64) {
        self.v
            .tick_after(days * core_pack_api::decls::schedule::DAY_MS);
        self.v.ticks(2);
    }
}
