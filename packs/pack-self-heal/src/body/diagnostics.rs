//! `heal.observe`, `heal.diagnostic.close`, `heal.label`, `heal.diagnostics.list`: the typed findings.

use super::{Act, done, field_of, read_fields, refuse};
use crate::diagnostic::{AgentHealthSignal, DiagnosticClass, DiagnosticDraft, canonical_draft, diagnostic_id};
use crate::forms::{DiagnosticClose, DiagnosticClosed, DiagnosticRef, DiagnosticRow, DiagnosticSeen, DiagnosticState, Diagnostics, DiagnosticsArgs, LabelArgs, LabelRow, Labelled, ObserveArgs, Observed, Tier};
use crate::{kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey};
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

/// The origin of a diagnostic's record, made from what it holds and where it was filed (`<stem>/at/<place digest>`):
/// the same finding at the same place is the same record, and the same finding at another place never lands on it.
pub fn diagnostic_origin(diagnostic: Id, case: Option<Id>, actor: Option<Id>, place: &Place) -> Vec<u8> {
    let at = Id::of(crate::diagnostic::DIAGNOSTIC_ID_PURPOSE, &[b"place", &postcard::to_allocvec(place).expect("a place encodes: plain data")]);
    [diagnostic_stem(diagnostic, case.or(actor)).as_slice(), b"/at/", &at.to_stored()].concat()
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

/// One finding this act is shown: its record, its stored form, its id and its close, when a later row closed it.
pub struct Finding {
    pub record: Id,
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
    /// Every finding this act is shown, within reach, each with the close that names it.
    pub fn findings(&self) -> Vec<Finding> {
        let records = self.records(&kinds::DIAGNOSTIC);
        let mut closes: BTreeMap<Id, DiagnosticClose> = BTreeMap::new();
        for (_, _, body) in &records {
            if let Some(close) = read_fields::<DiagnosticClose>(&body.fields, CLOSED) {
                closes.insert(close.finding, close);
            }
        }
        records
            .into_iter()
            .filter_map(|(record, row, body)| {
                let stored: DiagnosticRow = read_fields(&body.fields, FINDING)?;
                let draft: DiagnosticDraft = postcard::from_bytes(&stored.draft).ok()?;
                let id = diagnostic_id(&draft).ok()?;
                Some(Finding { record, row, stored, draft, id, closed: closes.remove(&record) })
            })
            .collect()
    }

    /// The finding of one record, shown to this act and within reach, with its close.
    fn finding_at(&self, record: Id) -> Option<Finding> {
        self.record(&kinds::DIAGNOSTIC, record)?;
        self.findings().into_iter().find(|finding| finding.record == record)
    }

    /// A diagnostic by its id (and its case, when it is kept under one), within reach. Of several places within
    /// reach, the one at the call's own place first, then the first by record.
    pub fn find_diagnostic(&self, diagnostic: Id, case: Option<Id>) -> Option<Finding> {
        let mut found: Vec<Finding> = self.findings().into_iter().filter(|finding| finding.id == diagnostic && case.is_none_or(|case| finding.stored.case == Some(case))).collect();
        found.sort_by_key(|finding| (finding.row.place != self.cx.place, finding.record));
        found.into_iter().next()
    }

    /// Writes a finding's record: once; the same origin answers the record that stands.
    pub fn put_finding(&self, origin: Vec<u8>, place: Place, row: &DiagnosticRow, sources: Vec<RowKey>) -> Result<Batch, Refusal> {
        Ok(self.put_record(&kinds::DIAGNOSTIC, origin, place, vec![(FINDING, field_of(row))], sources)?.1)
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
        let origin = diagnostic_origin(id, args.case, canonical.actor, &self.cx.place);
        if let Some(stood) = self.finding_at(Act::record_id(&kinds::DIAGNOSTIC, &origin)) {
            return Ok(done(&Observed { diagnostic: id, tier: stood.stored.tier, state: stood.state(), already_stood: true }, Batch::new())?.ending_in(receipts::OBSERVED));
        }
        let writer = self.writer();
        let state = finding_state(writer.class);
        let tier = observed_tier(args.tier);
        let row = DiagnosticRow { draft: postcard::to_allocvec(&canonical).expect("a draft encodes: plain data"), tier, state, case: args.case, valid_to: None, writer: writer.id };
        let batch = self.put_finding(origin, self.cx.place, &row, finding_sources(args.case))?;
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
        let close = DiagnosticClose { finding: finding.record, valid_to: self.cx.at, by: self.cx.actor.id };
        let origin = [finding.record.to_stored().as_slice(), b"/closed"].concat();
        let (_, batch) = self.put_record(&kinds::DIAGNOSTIC, origin, finding.row.place, vec![(CLOSED, field_of(&close))], vec![record_key(RecordId(finding.record))])?;
        done(&DiagnosticClosed { diagnostic: args.diagnostic, valid_to: self.cx.at }, batch)
    }

    /// `heal.label`: one person's word on one finding, a record written from it; a later word is a later record
    /// beside it that stands over it (the latest by its moment). No label is written again.
    pub fn label(&self, args: LabelArgs) -> Result<Answer, Refusal> {
        let finding = self.find_diagnostic(args.finding.diagnostic, args.finding.case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
        let by = self.cx.actor.id;
        let origin = [finding.record.to_stored().as_slice(), b"/label/", &by.to_stored(), b"/", &self.cx.act.to_stored()].concat();
        let row = LabelRow { diagnostic: args.finding.diagnostic, real: args.real, by, at: self.cx.at };
        let (_, batch) = self.put_record(&kinds::LABEL, origin, finding.row.place, vec![(LABEL, field_of(&row))], vec![record_key(RecordId(finding.record))])?;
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
