//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch), judges
//! no permission (the Gate did) and starts nothing (a cadence is a declared job).

mod cases;
mod diagnostics;
mod issues;
mod repairs;

pub(crate) use cases::case_id as case_of_try;

/// The id of the record of a finding (see `crate::diagnostic_record_of`).
pub(crate) fn diagnostic_record_of(diagnostic: Id, case: Option<Id>, actor: Option<Id>, place: &Place) -> Id {
    Act::record_id(&crate::kinds::DIAGNOSTIC, &diagnostics::diagnostic_origin(diagnostic, case, actor, place))
}
#[cfg(test)]
pub(crate) use cases::task_and_result_of;
#[cfg(test)]
pub(crate) use diagnostics::{finding_state, observed_tier};
#[cfg(test)]
pub(crate) use repairs::repair_id;

use crate::{PACK, declaration, jobs, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, read_entity, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Ceilings in code on what a caller or a scan hands in: they keep the process alive and are no policy.
pub mod ceilings {
    /// Rows of one table a read or a job walks.
    pub const ROWS_WALKED: usize = 1_048_576;
    /// Ids a caller names in one list (refs of a note).
    pub const IDS: usize = 65_536;
    /// Closed issues one report walks past to its open follow-up.
    pub const FOLLOW_UPS: usize = 65_536;
}

pub struct HealBody {
    declaration: Declaration,
}

/// One act of the body: the context, the view the Gate narrowed and what may be asked of the core.
pub(crate) struct Act<'a> {
    pub body: &'a HealBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    /// True for the pack's own act alone (a job, the entry that hears): it runs at the vault's level, so a row is
    /// read wherever the pack's own Grant shows it. Every other act is cut to its own place.
    pub everywhere: bool,
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// A write answers ids, counts and states, never text; a read answers the text and keeps no row.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("an output form encodes: plain data"), batch, ..Answer::default() })
}

/// A stored form's bytes in an entity's field, as hexadecimal.
pub(crate) fn field_of<T: Serialize>(value: &T) -> String {
    hex::encode(&postcard::to_allocvec(value).expect("a stored form encodes: plain data"))
}

pub(crate) fn read_field<T: DeserializeOwned>(body: &EntityBody, name: &str) -> Option<T> {
    read_fields(&body.fields, name)
}

/// A stored form from the fields of an entity or a record.
pub(crate) fn read_fields<T: DeserializeOwned>(fields: &std::collections::BTreeMap<String, String>, name: &str) -> Option<T> {
    postcard::from_bytes(&hex::decode_vec(fields.get(name)?)?).ok()
}

impl HealBody {
    pub fn new() -> HealBody {
        HealBody { declaration: declaration() }
    }

    pub(crate) fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|decl| &decl.name == verb).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the heal pack has no verb {verb}")))?;
        postcard::from_bytes(&read_input(decl, &cx.place, input)?.args).map_err(|_| refuse(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

impl Default for HealBody {
    fn default() -> Self {
        HealBody::new()
    }
}

impl Act<'_> {
    /// A row is within reach: inside the call's place, or anywhere the pack's own act is shown it.
    pub fn reaches(&self, row: &Row) -> bool {
        self.everywhere || row.place.is_inside(&self.cx.place)
    }

    /// One entity of a kind of this pack, shown to this act and within reach; else none (never "gone").
    pub fn entity(&self, kind: &Name, id: Id) -> Option<(Row, EntityBody)> {
        read_entity(self.view, &EntityId(id)).filter(|(row, body)| &body.kind == kind && self.reaches(row))
    }

    /// Every entity of a kind of this pack this act is shown, within reach.
    pub fn entities(&self, kind: &Name) -> Vec<(Id, Row, EntityBody)> {
        let rows = self.view.scan(&TABLE_ENTITY, b"");
        rows.into_iter()
            .take(ceilings::ROWS_WALKED)
            .filter(|(_, row)| self.reaches(row))
            .filter_map(|(key, row)| {
                let body = row.read::<EntityBody>()?;
                (&body.kind == kind).then_some((Id::from_stored(&key)?, row, body))
            })
            .collect()
    }

    /// The id Memory gives the entity of `kind` made from `origin`.
    // NEED[HEAL-ENTITY-ID]: no door of the contract gives it; this is Memory's rule (`core_memory::entity_id`) spelt again.
    pub fn entity_id(kind: &Name, origin: &[u8]) -> Id {
        EntityId::of(&[kind.as_str().as_bytes(), origin]).0
    }

    /// The id Memory gives the record of `kind` made from `origin`.
    // NEED[HEAL-ENTITY-ID]: Memory's rule (`core_memory::record_id`) spelt again; a test compares it with Memory's.
    pub fn record_id(kind: &Name, origin: &[u8]) -> Id {
        RecordId::of(&[kind.as_str().as_bytes(), origin]).0
    }

    /// The proved writer and the source its words are labelled with, by its class.
    fn writer_and_source(&self) -> (Writer, Source) {
        let writer = self.writer();
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        (writer, source)
    }

    /// Puts an entity of this pack, or writes it again in place (the same origin). The writer is the act's PROVED
    /// writer; its words' label follows that writer's class.
    pub fn put_entity(&self, kind: &Name, origin: Vec<u8>, place: Place, label: &str, fields: Vec<(&str, String)>, document: Option<String>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        let (writer, source) = self.writer_and_source();
        let new = NewEntity { origin, place, label: label.into(), fields: fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect(), level: level::PRIVATE, document, source, written_from };
        let (EntityId(id), batch) = self.core.memory().put_entity(self.view, self.body.kind(kind), &WriteContext { writer, at: self.cx.at }, new)?;
        Ok((id, batch))
    }

    /// Puts a record of this pack: written once, never again (a later row stands beside it). It is shown only to a
    /// reader of every row it is written from, and goes with the erase of any of them.
    pub fn put_record(&self, kind: &Name, origin: Vec<u8>, place: Place, fields: Vec<(&str, String)>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        let (writer, source) = self.writer_and_source();
        let new = NewRecord { place, text: String::new(), fields: fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect(), source, level: level::PRIVATE, written_from, origin };
        let (RecordId(id), batch) = self.core.memory().put_record(self.view, self.body.kind(kind), &WriteContext { writer, at: self.cx.at }, new)?;
        Ok((id, batch))
    }

    /// One record of a kind of this pack, shown to this act and within reach; else none (never "gone").
    pub fn record(&self, kind: &Name, id: Id) -> Option<(Row, RecordBody)> {
        let row = self.view.get(&record_key(RecordId(id))).filter(|row| &row.kind == kind && self.reaches(row))?;
        let body = row.read::<RecordBody>()?;
        Some((row, body))
    }

    /// Every record of a kind of this pack this act is shown, within reach.
    pub fn records(&self, kind: &Name) -> Vec<(Id, Row, RecordBody)> {
        self.view
            .scan(&TABLE_RECORD, b"")
            .into_iter()
            .take(ceilings::ROWS_WALKED)
            .filter(|(_, row)| &row.kind == kind && self.reaches(row))
            .filter_map(|(key, row)| {
                let body = row.read::<RecordBody>()?;
                Some((Id::from_stored(&key)?, row, body))
            })
            .collect()
    }

    pub fn writer(&self) -> Writer {
        self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human })
    }

    /// A nested call of another pack's verb. The pack's own act (at the vault's level) names the place of the row
    /// it is about and is judged there (C-9); an act a person started names none and is judged at its own place,
    /// inside which the row stands (`reaches`).
    pub fn call_at<T: Serialize>(&self, verb: &Name, place: Place, args: &T) -> InnerCall {
        let frame = ActInput { place: self.everywhere.then_some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }.encode();
        self.core.call_verb(verb, &frame)
    }
}

impl CompiledBody for HealBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act { body: self, cx, view, core, everywhere: cx.is_own_act_of(&PACK) };
        macro_rules! args {
            () => {
                self.args(name, cx, input)?
            };
        }
        match name {
            n if n == &verbs::OBSERVE => act.observe(args!()),
            n if n == &verbs::DIAGNOSTIC_CLOSE => act.close_diagnostic(args!()),
            n if n == &verbs::LABEL => act.label(args!()),
            n if n == &verbs::DIAGNOSTICS_LIST => act.list_diagnostics(args!()),
            n if n == &verbs::REPORT => act.report(args!()),
            n if n == &verbs::REPORT_BLOCKED => act.report_blocked(args!()),
            n if n == &verbs::ISSUE_CLOSE => act.close_issue(args!(), false),
            n if n == &verbs::ISSUE_DISMISS => act.close_issue(args!(), true),
            n if n == &verbs::ISSUES_LIST => act.list_issues(args!()),
            n if n == &jobs::CASE_OPEN => act.open_cases(input),
            n if n == &verbs::CASE_GET => act.case_get(args!()),
            n if n == &verbs::CASE_NOTE => act.case_note(args!()),
            n if n == &verbs::CASE_HAND => act.case_hand(args!()),
            n if n == &verbs::CASE_CLOSE => act.case_close(args!()),
            n if n == &verbs::CASE_REOPEN => act.case_reopen(args!()),
            n if n == &verbs::FAILURES_REVIEW => act.failures_review(args!()),
            n if n == &verbs::RESIDUE => act.residue(args!()),
            n if n == &verbs::REPAIR_LINK => act.repair_link(args!()),
            n if n == &verbs::REPAIR_SETTLE => act.repair_settle(args!()),
            n if n == &verbs::REVERT_RUN => act.revert_run(args!()),
            n if n == &jobs::DETECT => act.detect(),
            n if n == &jobs::PROVE => act.prove(),
            _ => Err(refuse(words::NO_SUCH_ENTRY, format!("the heal pack has no entry {name}"))),
        }
    }

    /// The pack declares no hook: `heal.auto_test` waits for G77 (an act that names its ground) and G91.
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
