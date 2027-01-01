//! Notes in a rooted vault: written, listed, found and opened at a place by the Owner or a member.
#![allow(dead_code)]

use core_gate::{
    core_body::part_a::memory::{PUT_RECORD, PutRecordInput},
    core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW},
    types::CallAnswer,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::*;
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, openings::plain, refused};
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

pub fn find(words: &str) -> FindArgs {
    FindArgs {
        words: words.into(),
        kind: None,
        count: None,
    }
}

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

pub fn at_level(level: Level, mut note: CreateArgs) -> CreateArgs {
    note.overrides.level = Some(level);
    note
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
    pub at: Place,
}

pub type Who = Option<LetIn>;

impl Notes {
    pub fn open() -> Notes {
        Notes::beside(Build::default())
    }

    pub fn beside(others: Build) -> Notes {
        Self::with_body(others, body())
    }

    pub(crate) fn with_body(
        others: Build,
        notes: impl core_pack_api::CompiledBody + Send + Sync + 'static,
    ) -> Notes {
        let more = others.compiled.clone();
        let mut v = Vault::open(others.with_pack(declaration(), notes));
        for pack in [declaration()].iter().chain(&more) {
            v.install(pack);
        }
        Notes { v, at: home() }
    }

    pub fn with_runs(
        others: Build,
    ) -> (
        Notes,
        proofs_host::Steps,
        proofs_host::running_pack::Runs,
        LetIn,
    ) {
        use proofs_host::running_pack::{Runs, START};
        use proofs_host::{Steered, Steps};

        let runs = Runs::of(pack_notes::PACK);
        let others = others.with_pack(runs.declaration(), runs.clone());
        let steps = Steps::default();
        let mut notes = Self::with_body(others, Steered::new(body(), steps.clone()));
        notes.v.never_ask_for_reversible_work();
        let agent = notes.v.let_in_agent("Robin", Some(notes.at));
        notes.v.name_agent(agent.person);
        notes.grant(agent, &[START]);
        (notes, steps, runs, agent)
    }

    pub fn member(&mut self, label: &str) -> LetIn {
        self.v.let_in(label, Some(self.at))
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        let key = who.map(|who| who.key);
        self.v.done_by(key, verb, args, self.at)
    }

    pub fn set_kind(&mut self, row: &RowKey, key: Name, value: Value) -> CallAnswer {
        let at = RowSlot {
            key,
            kind: pack_notes::kinds::KIND,
            row: row.clone(),
            person: None,
        };
        self.v
            .owner_answer(SET_AT_ROW, &RowSlotValue { at, value }, self.at)
    }

    pub fn grant(&mut self, person: LetIn, powers: &[Name]) {
        self.v.give(
            Holder::person(person.person),
            None,
            powers,
            Reach::At(self.at),
        );
    }

    pub fn answer(&mut self, who: Who, verb: Name, args: &impl Serialize) -> CallAnswer {
        self.v
            .call(who.map(|who| who.key), verb, plain(args), self.at)
    }

    #[track_caller]
    pub fn no(&mut self, who: Who, verb: Name, args: &impl Serialize) -> Name {
        refused(self.answer(who, verb, args)).word
    }

    pub fn source(&mut self, text: &str, level: u8, origin: &[u8]) -> RowKey {
        let put = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level,
            written_from: vec![],
            origin: origin.to_vec(),
            occurred: None,
        };
        self.v.owner_at(PUT_RECORD, &put, self.at)
    }

    pub fn create(&mut self, who: Who, note: &CreateArgs) -> Created {
        self.call(who, verbs::CREATE, note)
    }

    pub fn write(&mut self, who: Who, note: &CreateArgs) -> Id {
        self.create(who, note).note
    }

    pub fn edit(&mut self, who: Who, note: Id, text: &str) -> Edited {
        let args = EditArgs {
            note,
            text: text.into(),
        };
        self.call(who, verbs::EDIT, &args)
    }

    pub fn status(&mut self, who: Who, verb: Name, note: Id) -> Status {
        let state: NoteState = self.call(who, verb, &named(note));
        state.status
    }

    pub fn diary(&mut self, who: Who, note: Id, reason: &str) -> DiaryRead {
        let args = DiaryReadArgs {
            note,
            reason: reason.into(),
        };
        self.call(who, verbs::DIARY_READ, &args)
    }

    pub fn records(&mut self, who: Who, note: Id) -> Vec<ReadRecord> {
        self.call(who, verbs::DIARY_READS, &named(note))
    }

    pub fn clear_reads(&mut self, who: Who, note: Id, cleared: u64) {
        let answer: DiaryReadsCleared = self.call(who, verbs::DIARY_CLEAR_READS, &named(note));
        assert_eq!(answer, DiaryReadsCleared { note, cleared });
        assert!(self.records(who, note).is_empty());
    }

    pub fn for_review(&mut self) -> Vec<NoteForReview> {
        self.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default())
    }

    pub fn list(&mut self, who: Who, args: &ListArgs) -> Vec<NoteSeen> {
        self.call(who, verbs::LIST, args)
    }

    pub fn listed(&mut self, who: Who) -> Vec<Id> {
        self.list(who, &ListArgs::default())
            .into_iter()
            .map(|note| note.note)
            .collect()
    }

    pub fn found(&mut self, who: Who, words: &str) -> Vec<Id> {
        let hits: Vec<NoteFound> = self.call(who, verbs::FIND, &find(words));
        hits.into_iter().map(|hit| hit.note.note).collect()
    }

    pub fn view(&mut self, who: Who, note: Id) -> BriefView {
        self.call(who, verbs::BRIEF_VIEW, &named(note))
    }

    pub fn rows(&mut self, table: Name) -> usize {
        let rows = self.v.rows_and_reopen().into_iter();
        rows.filter(|(key, _)| key.table == table).count()
    }

    pub fn holding(&mut self, words: &str) -> Vec<String> {
        let tables = self.v.tables_holding(words.as_bytes());
        self.v.reopen();
        tables
    }

    pub fn days(&mut self, days: u64) {
        self.v
            .tick_after(days * core_pack_api::decls::schedule::DAY_MS);
        self.v.ticks(2);
    }
}
