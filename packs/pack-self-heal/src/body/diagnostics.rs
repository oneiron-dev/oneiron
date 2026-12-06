//! `heal.observe`, `heal.diagnostic.close`, `heal.label`, `heal.diagnostics.list`: the typed findings.

use super::{Act, ceilings, done, field_of, read_fields, refuse};
use crate::diagnostic::{AgentHealthSignal, DiagnosticClass, DiagnosticDraft, canonical_draft, diagnostic_id};
use crate::forms::{DiagnosticClose, DiagnosticClosed, DiagnosticRef, DiagnosticRow, DiagnosticSeen, DiagnosticState, Diagnostics, DiagnosticsArgs, LabelArgs, LabelRow, Labelled, ObserveArgs, Observed, Tier};
use crate::{kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use std::collections::BTreeMap;

/// The field of a `heal.diagnostic` record that holds a finding.
const FINDING: &str = "diagnostic";
/// The field of a `heal.diagnostic` record that closes a finding.
const CLOSED: &str = "closed";
/// The field of a `heal.label` record.
const LABEL: &str = "label";

/// The part of a diagnostic's origin before its place: the case it is kept under, else the actor it names, else
/// its id alone.
fn diagnostic_stem(diagnostic: Id, under: Option<Id>) -> Vec<u8> {
    match under {
        Some(under) => [under.to_stored().as_slice(), b"/diagnostic/", &diagnostic.to_stored()].concat(),
        None => diagnostic.to_stored().to_vec(),
    }
}

/// The digest of a place in a finding's origin or key.
fn place_digest(place: &Place) -> Id {
    Id::of(crate::diagnostic::DIAGNOSTIC_ID_PURPOSE, &[b"place", &postcard::to_allocvec(place).expect("a place encodes: plain data")])
}

/// The key of a finding about a person or an agent: `<actor>/diagnostic/<id>[/case/<case>]/at/<place digest>`, a row
/// under that one's id, so it goes with their erase (`goes_with people.person`, the first build's rule).
pub fn actor_key(diagnostic: Id, case: Option<Id>, actor: Id, place: &Place) -> RowKey {
    let case_part = case.map(|case| [b"/case/".as_slice(), &case.to_stored()].concat()).unwrap_or_default();
    RowKey::new(kinds::DIAGNOSTIC_OF_ACTOR, [actor.to_stored().as_slice(), b"/diagnostic/", &diagnostic.to_stored(), &case_part, b"/at/", &place_digest(place).to_stored()].concat())
}

/// The anchor row of a place: read by anyone in the place, the source of a finding about an actor under no case.
pub fn place_anchor(place: &Place) -> RowKey {
    RowKey::new(kinds::PLACE, place_digest(place).to_stored().to_vec())
}

/// Whether a key of `heal.diagnostic_of_actor` is a finding's own: `<actor>/diagnostic/<id>/at/<digest>` (115 bytes)
/// or with `/case/<case>` (154). Stored ids are 33 bytes, so a close (`/closed`) and a label (`/label/<by>/<act>`)
/// under it are told apart by their length alone, never by a byte an id may hold.
fn is_finding_key(key: &[u8]) -> bool {
    key.len() == 115 || key.len() == 154
}

/// The key of the later row that closes a finding about an actor: under the finding's own key.
fn close_key(finding: &RowKey) -> RowKey {
    RowKey::new(kinds::DIAGNOSTIC_OF_ACTOR, [finding.key.as_slice(), b"/closed"].concat())
}

/// The origin of a diagnostic's record, made from what it holds and where it was filed (`<stem>/at/<place digest>`):
/// the same finding at the same place is the same record, and the same finding at another place never lands on it.
pub fn diagnostic_origin(diagnostic: Id, case: Option<Id>, actor: Option<Id>, place: &Place) -> Vec<u8> {
    [diagnostic_stem(diagnostic, case.or(actor)).as_slice(), b"/at/", &place_digest(place).to_stored()].concat()
}

/// The rows a finding is written from: the case it is kept under. A reader shown the case reads it; the erase of the
/// case takes it (and its close and its labels with it). The actor it names is NOT a source: Memory would then show
/// the finding only to a reader of that one's row, which a reader at the place is not (NEED HEAL-RECORD-OF-ACTOR:
/// a finding about an actor goes with their erase).
pub fn finding_sources(case: Option<Id>) -> Vec<RowKey> {
    case.into_iter().map(|id| RowKey::by_id(TABLE_ENTITY, id)).collect()
}

/// The state a finding is written in, from the PROVED writer's class: a model's finding lands as proposed.
pub fn finding_state(writer: WriterClass) -> DiagnosticState {
    if writer == WriterClass::Agent { DiagnosticState::Proposed } else { DiagnosticState::Open }
}

/// The tier `heal.observe` writes: 2 or 3, whatever the caller said. Tier 1 is the pack's own job's alone.
pub fn observed_tier(wish: Tier) -> Tier {
    wish.clamp(2, 3)
}

/// One finding this act is shown: its row (a record, or a row under its actor), its stored form, its id and its
/// close, when a later row closed it.
pub struct Finding {
    pub key: RowKey,
    pub row: Row,
    pub stored: DiagnosticRow,
    pub draft: DiagnosticDraft,
    pub id: Id,
    pub closed: Option<DiagnosticClose>,
}

impl Finding {
    /// The state a reader is given: closed when a later row closed it, else as it was written.
    pub fn state(&self) -> DiagnosticState {
        if self.closed.is_some() { DiagnosticState::Closed } else { self.stored.state }
    }
}

impl Act<'_> {
    /// Every finding this act is shown, within reach, each with the close that names it: the records, then the rows
    /// under an actor.
    pub fn findings(&self) -> Vec<Finding> {
        let records = self.records(&kinds::DIAGNOSTIC);
        let mut closes: BTreeMap<RowKey, DiagnosticClose> = BTreeMap::new();
        for (_, _, body) in &records {
            if let Some(close) = read_fields::<DiagnosticClose>(&body.fields, CLOSED) {
                closes.insert(record_key(RecordId(close.finding)), close);
            }
        }
        let of_actors: Vec<(RowKey, Row)> = self.view.scan(&kinds::DIAGNOSTIC_OF_ACTOR, b"").into_iter().take(ceilings::ROWS_WALKED).filter(|(_, row)| row.kind == kinds::DIAGNOSTIC_OF_ACTOR && self.reaches(row)).map(|(key, row)| (RowKey::new(kinds::DIAGNOSTIC_OF_ACTOR, key), row)).collect();
        for (key, row) in &of_actors {
            if let (Some(finding), Ok(close)) = (key.key.strip_suffix(b"/closed").filter(|finding| is_finding_key(finding)), row.read_in_form::<DiagnosticClose>()) {
                closes.insert(RowKey::new(kinds::DIAGNOSTIC_OF_ACTOR, finding.to_vec()), close);
            }
        }
        let stored = records.into_iter().filter_map(|(record, row, body)| Some((record_key(RecordId(record)), row, read_fields::<DiagnosticRow>(&body.fields, FINDING)?)));
        let of_actors = of_actors.into_iter().filter(|(key, _)| is_finding_key(&key.key)).filter_map(|(key, row)| Some((key, row.clone(), row.read_in_form::<DiagnosticRow>().ok()?)));
        stored
            .chain(of_actors)
            .filter_map(|(key, row, stored)| {
                let draft: DiagnosticDraft = postcard::from_bytes(&stored.draft).ok()?;
                let id = diagnostic_id(&draft).ok()?;
                let closed = closes.remove(&key);
                Some(Finding { key, row, stored, draft, id, closed })
            })
            .collect()
    }

    /// The finding at one key, shown to this act and within reach, with its close.
    fn finding_at(&self, key: &RowKey) -> Option<Finding> {
        self.view.get(key)?;
        self.findings().into_iter().find(|finding| &finding.key == key)
    }

    /// A diagnostic by its id (and its case, when it is kept under one), within reach. Of several places within
    /// reach, the one at the call's own place first, then the first by record.
    pub fn find_diagnostic(&self, diagnostic: Id, case: Option<Id>) -> Option<Finding> {
        let mut found: Vec<Finding> = self.findings().into_iter().filter(|finding| finding.id == diagnostic && case.is_none_or(|case| finding.stored.case == Some(case))).collect();
        found.sort_by_key(|finding| (finding.row.place != self.cx.place, finding.key.clone()));
        found.into_iter().next()
    }

    /// Where a finding is written: a row under its actor when it names one, else a record of its own.
    pub fn finding_key(&self, diagnostic: Id, case: Option<Id>, actor: Option<Id>) -> RowKey {
        match actor {
            Some(actor) => actor_key(diagnostic, case, actor, &self.cx.place),
            None => record_key(RecordId(Act::record_id(&kinds::DIAGNOSTIC, &diagnostic_origin(diagnostic, case, None, &self.cx.place)))),
        }
    }

    /// Writes a finding once at the call's place: about an actor, a row under that one's id written from its case,
    /// else from its place's anchor (put in this batch when it is not there); else a record written from its case.
    pub fn put_finding(&self, diagnostic: Id, case: Option<Id>, actor: Option<Id>, row: &DiagnosticRow) -> Result<Batch, Refusal> {
        let place = self.cx.place;
        let Some(actor) = actor else {
            return Ok(self.put_record(&kinds::DIAGNOSTIC, diagnostic_origin(diagnostic, case, None, &place), place, vec![(FINDING, field_of(row))], finding_sources(case))?.1);
        };
        let (source, anchor) = match case {
            Some(case) => (RowKey::by_id(TABLE_ENTITY, case), Batch::new()),
            None => {
                let anchor = place_anchor(&place);
                let put = if self.view.get(&anchor).is_some() { Batch::new() } else { Batch::new().put(Draft::of(anchor.clone(), kinds::PLACE, place, &())) };
                (anchor, put)
            }
        };
        let draft = Draft::in_form(actor_key(diagnostic, case, actor, &place), kinds::DIAGNOSTIC_OF_ACTOR, place, row).map_err(|_| refuse(words::DRAFT_REFUSED, "a diagnostic does not write as its stored form"))?;
        let beside = self.core.memory().put_table_row_in_batch(self.view, self.body.kind(&kinds::DIAGNOSTIC_OF_ACTOR), &self.write_context(), draft, &[source], &anchor)?;
        Ok(anchor.and(beside))
    }

    /// `heal.observe`: the old encoder's checks, the canonical body, its id; the same finding is the same row.
    pub fn observe(&self, args: ObserveArgs) -> Result<Answer, Refusal> {
        let class = DiagnosticClass::from_word(&args.class).ok_or_else(|| refuse(words::CLASS_UNKNOWN, format!("{:?} is no class of the heal pack's closed list (another pack's class waits for G215)", args.class)))?;
        let signal = match &args.signal {
            Some(word) => Some(AgentHealthSignal::from_word(word).ok_or_else(|| refuse(words::DRAFT_REFUSED, format!("{word:?} is no agent-health signal")))?),
            None => None,
        };
        // The moment it is valid from is a required part of the canonical body (OLD
        // `oneiron-store/src/diagnostic_record/event.rs`): the same content at another time is another row.
        let valid_from = args.valid_from.ok_or_else(|| refuse(words::DRAFT_REFUSED, "a finding names the moment it is valid from"))?.0;
        let draft = DiagnosticDraft { detector: args.detector, class, signal, actor_class: args.actor_class, actor: args.actor, source: args.source, criticality: args.criticality, expected: args.expected, actual: args.actual, delta: args.delta, replay: args.replay, evidence: args.evidence, valid_from, valid_to: None };
        let canonical = canonical_draft(draft).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        let id = diagnostic_id(&canonical).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        if let Some(case) = args.case {
            self.entity(&kinds::CASE, case).ok_or_else(|| refuse(words::NO_SUCH_CASE, "no case with that id at this place"))?;
        }
        if let Some(stood) = self.finding_at(&self.finding_key(id, args.case, canonical.actor)) {
            return Ok(done(&Observed { diagnostic: id, tier: stood.stored.tier, state: stood.state(), already_stood: true }, Batch::new())?.ending_in(receipts::OBSERVED));
        }
        let writer = self.writer();
        let state = finding_state(writer.class);
        let tier = observed_tier(args.tier);
        let row = DiagnosticRow { draft: postcard::to_allocvec(&canonical).expect("a draft encodes: plain data"), tier, state, case: args.case, valid_to: None, writer: writer.id };
        let batch = self.put_finding(id, args.case, canonical.actor, &row)?;
        Ok(done(&Observed { diagnostic: id, tier, state, already_stood: false }, batch)?.ending_in(receipts::OBSERVED))
    }

    /// `heal.diagnostic.close`: sets "valid to" by a LATER record beside the finding, written from it (the finding's
    /// record is never written again); not by the model that wrote the finding (a proposed one; its lineage: G76). A
    /// person closes a finding of their own.
    pub fn close_diagnostic(&self, args: DiagnosticRef) -> Result<Answer, Refusal> {
        let finding = self.find_diagnostic(args.diagnostic, args.case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
        if finding.closed.is_some() {
            return Err(refuse(words::ALREADY_CLOSED, "the diagnostic is closed: a later diagnostic stands beside it"));
        }
        if finding.stored.state == DiagnosticState::Proposed && finding.stored.writer == self.cx.actor.id {
            return Err(refuse(words::NOT_BY_THE_WRITER, "the model that wrote a finding does not close it"));
        }
        if finding.key.table == kinds::DIAGNOSTIC_OF_ACTOR {
            // A later row under the finding's own key, written from the finding: it goes with the actor's erase too.
            let close = DiagnosticClose { finding: finding.id, valid_to: self.cx.at, by: self.cx.actor.id };
            let draft = Draft::in_form(close_key(&finding.key), kinds::DIAGNOSTIC_OF_ACTOR, finding.row.place, &close).map_err(|_| refuse(words::DRAFT_REFUSED, "a close does not write as its stored form"))?;
            let batch = self.core.memory().put_table_row_in_batch(self.view, self.body.kind(&kinds::DIAGNOSTIC_OF_ACTOR), &self.write_context(), draft, &[finding.key.clone()], &Batch::new())?;
            return done(&DiagnosticClosed { diagnostic: args.diagnostic, valid_to: self.cx.at }, batch);
        }
        let record = Id::from_stored(&finding.key.key).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "a finding's record key is its id"))?;
        let close = DiagnosticClose { finding: record, valid_to: self.cx.at, by: self.cx.actor.id };
        let origin = [record.to_stored().as_slice(), b"/closed"].concat();
        let (_, batch) = self.put_record(&kinds::DIAGNOSTIC, origin, finding.row.place, vec![(CLOSED, field_of(&close))], vec![finding.key.clone()])?;
        done(&DiagnosticClosed { diagnostic: args.diagnostic, valid_to: self.cx.at }, batch)
    }

    /// `heal.label`: one person's word on one finding, a record written from it; a later word is a later record
    /// beside it that stands over it (the latest by its moment). No label is written again.
    pub fn label(&self, args: LabelArgs) -> Result<Answer, Refusal> {
        let finding = self.find_diagnostic(args.finding.diagnostic, args.finding.case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
        let by = self.cx.actor.id;
        let origin = [finding.key.table.as_str().as_bytes(), b"/", finding.key.key.as_slice(), b"/label/", &by.to_stored(), b"/", &self.cx.act.to_stored()].concat();
        let row = LabelRow { diagnostic: args.finding.diagnostic, real: args.real, by, at: self.cx.at };
        if finding.key.table == kinds::DIAGNOSTIC_OF_ACTOR {
            // A record names no plain row as its source: a word on a finding about an actor is a later row under the
            // finding's own key, written from it (it goes with the actor's erase).
            let key = RowKey::new(kinds::DIAGNOSTIC_OF_ACTOR, [finding.key.key.as_slice(), b"/label/", &by.to_stored(), b"/", &self.cx.act.to_stored()].concat());
            let draft = Draft::in_form(key, kinds::DIAGNOSTIC_OF_ACTOR, finding.row.place, &row).map_err(|_| refuse(words::DRAFT_REFUSED, "a label does not write as its stored form"))?;
            let batch = self.core.memory().put_table_row_in_batch(self.view, self.body.kind(&kinds::DIAGNOSTIC_OF_ACTOR), &self.write_context(), draft, &[finding.key.clone()], &Batch::new())?;
            return done(&Labelled { diagnostic: args.finding.diagnostic, real: args.real }, batch);
        }
        let (_, batch) = self.put_record(&kinds::LABEL, origin, finding.row.place, vec![(LABEL, field_of(&row))], vec![finding.key.clone()])?;
        done(&Labelled { diagnostic: args.finding.diagnostic, real: args.real }, batch)
    }

    /// Every diagnostic this machine holds within reach, oldest first, as a read gives it.
    pub fn diagnostics_seen(&self) -> Vec<DiagnosticSeen> {
        let mut seen: Vec<DiagnosticSeen> = self
            .findings()
            .into_iter()
            .map(|finding| {
                let state = finding.state();
                let Finding { stored, draft, id, closed, .. } = finding;
                DiagnosticSeen {
                    diagnostic: id,
                    detector: draft.detector,
                    class: draft.class.word().to_string(),
                    signal: draft.signal.map(|signal| signal.word().to_string()),
                    tier: stored.tier,
                    actor_class: draft.actor_class,
                    actor: draft.actor,
                    source: draft.source,
                    criticality: draft.criticality,
                    expected: draft.expected,
                    actual: draft.actual,
                    delta: draft.delta,
                    replay: draft.replay,
                    evidence: draft.evidence,
                    valid_from: Moment(draft.valid_from),
                    valid_to: closed.map(|close| close.valid_to),
                    state,
                    case: stored.case,
                    writer: stored.writer,
                }
            })
            .collect();
        seen.sort_by_key(|seen| (seen.valid_from, seen.diagnostic));
        seen
    }

    /// `heal.diagnostics.list`.
    pub fn list_diagnostics(&self, args: DiagnosticsArgs) -> Result<Answer, Refusal> {
        let diagnostics = self
            .diagnostics_seen()
            .into_iter()
            .filter(|seen| args.class.as_ref().is_none_or(|class| &seen.class == class))
            .filter(|seen| args.actor.is_none_or(|actor| seen.actor == Some(actor)))
            .filter(|seen| args.case.is_none_or(|case| seen.case == Some(case)))
            .filter(|seen| args.since.is_none_or(|since| seen.valid_from >= since))
            .filter(|seen| !args.open_only || seen.state != DiagnosticState::Closed)
            .collect();
        done(&Diagnostics { diagnostics }, Batch::new())
    }
}
