//! Notes in a rooted vault: written, listed, found and opened at a place by the Owner or a member.
#![allow(dead_code)]

use core_gate::{
    core_body::part_a::memory::{
        DocumentEditForm, DocumentEdited, EDIT_DOCUMENT, PUT_RECORD, PutRecordInput,
    },
    core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW},
    types::{CallAnswer, CallId, CallReq, Times},
};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{OpId, Version};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_notes::forms::*;
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, openings::plain, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

pub fn id(of: &str) -> Id {
    Id::of(Purpose::new("notes.test"), &[of.as_bytes()])
}

pub fn times(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

pub fn ids(notes: &[NoteSeen]) -> Vec<Id> {
    notes
        .iter()
        .map(|item| {
            assert_eq!(item.key, key(item.note));
            assert_eq!(item.pin, item.version.as_ref().and_then(Version::pin));
            item.note
        })
        .collect()
}

pub fn named(note: Id) -> NoteNamed {
    NoteNamed { note }
}

pub fn diary_read(note: Id, reason: &str) -> DiaryReadArgs {
    DiaryReadArgs {
        note,
        reason: reason.into(),
    }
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
        source: Some(Source::UserStated),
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

    pub fn peer(&mut self) -> Self {
        let mut v = self.v.pair_a_second_machine();
        self.v.give_a_full_copy(&mut v);
        Self { v, at: self.at }
    }

    pub fn member(&mut self, label: &str) -> LetIn {
        self.v.let_in(label, Some(self.at))
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        let key = who.map(|who| who.key);
        self.v.done_by(key, verb, args, self.at)
    }

    pub fn read_request(&mut self, who: Who, verb: &Name, input: &ActInput) -> CallReq {
        let now = self.v.now();
        let call = CallId::of(&[&now.to_be_bytes(), verb.as_str().as_bytes(), &input.args]);
        let presented = match who {
            Some(reader) => self.v.proof_of(call, &reader.key),
            None => self
                .v
                .host()
                .gate()
                .present_signing_key(call, times(now))
                .unwrap(),
        };
        CallReq {
            call,
            verb: verb.clone(),
            input: input.encode(),
            presented,
            for_whom: None,
            place: self.at,
        }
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
    pub fn refusal(&mut self, who: Who, verb: Name, args: &impl Serialize) -> Refusal {
        refused(self.answer(who, verb, args))
    }

    #[track_caller]
    pub fn refuses(&mut self, who: Who, verb: Name, args: &impl Serialize, word: Name) {
        let refusal = self.refusal(who, verb.clone(), args);
        assert_eq!(refusal.word, word, "{who:?} {verb}: {}", refusal.why);
    }

    #[track_caller]
    pub fn no_such_note(&mut self, who: Who, verb: Name, args: &impl Serialize) {
        self.refuses(who, verb, args, pack_notes::words::NO_SUCH_NOTE);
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

    pub fn replace_from(&mut self, note: Id, pin: OpId, source: RowKey, text: &str) {
        let change = DocumentEditForm::replace(
            EntityId(note),
            text.into(),
            Some(Version::of([pin])),
            Source::UserStated,
            vec![source],
        );
        let _: DocumentEdited = self.v.owner_at(EDIT_DOCUMENT, &change, self.at);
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
        assert_eq!(state.note, note);
        state.status
    }

    pub fn diary(&mut self, who: Who, note: Id, reason: &str) -> DiaryRead {
        self.call(who, verbs::DIARY_READ, &diary_read(note, reason))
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
        ids(&self.list(who, &ListArgs::default()))
    }

    pub fn matches(&mut self, who: Who, words: &str) -> Vec<NoteSeen> {
        let hits: Vec<NoteFound> = self.call(who, verbs::FIND, &find(words));
        hits.into_iter().map(|hit| hit.note).collect()
    }

    pub fn found(&mut self, who: Who, words: &str) -> Vec<Id> {
        ids(&self.matches(who, words))
    }

    pub fn view(&mut self, who: Who, note: Id) -> BriefView {
        self.call(who, verbs::BRIEF_VIEW, &named(note))
    }

    pub fn archived(&mut self, who: Who, note: Id) -> BriefView {
        let view: BriefView = self.call(who, verbs::ARCHIVED_VIEW, &named(note));
        assert_eq!((view.note.note, view.note.status), (note, Status::Archived));
        view
    }

    pub fn snapshot(&mut self) -> BTreeMap<RowKey, Row> {
        self.v.rows_and_reopen().into_iter().collect()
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
