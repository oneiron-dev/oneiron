//! `heal.observe`, `heal.diagnostic.close`, `heal.label`, `heal.diagnostics.list`: the typed findings.

use super::{Act, ceilings, done, refuse};
use crate::diagnostic::{AgentHealthSignal, DiagnosticClass, DiagnosticDraft, canonical_draft, diagnostic_id};
use crate::forms::{DiagnosticClosed, DiagnosticRef, DiagnosticRow, DiagnosticSeen, DiagnosticState, Diagnostics, DiagnosticsArgs, LabelArgs, LabelRow, Labelled, ObserveArgs, Observed, Tier};
use crate::{kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};

/// The part of a diagnostic's key before its place: under the case it is about (`<case>/diagnostic/<id>`: it goes
/// with the case's erase), else under the person or agent it names as its actor (`<actor>/diagnostic/<id>`: it goes
/// with that one's erase, `goes_with`), else its id alone.
fn diagnostic_stem(diagnostic: Id, under: Option<Id>) -> Vec<u8> {
    match under {
        Some(under) => [under.to_stored().as_slice(), b"/diagnostic/", &diagnostic.to_stored()].concat(),
        None => diagnostic.to_stored().to_vec(),
    }
}

/// The key of a diagnostic, made from what it holds and where it was filed (`<stem>/at/<place digest>`): the same
/// finding at the same place is the same row, and the same finding at another place never lands on that one.
pub fn diagnostic_key(diagnostic: Id, case: Option<Id>, actor: Option<Id>, place: &Place) -> RowKey {
    let at = Id::of(crate::diagnostic::DIAGNOSTIC_ID_PURPOSE, &[b"place", &postcard::to_allocvec(place).expect("a place encodes: plain data")]);
    RowKey::new(kinds::DIAGNOSTIC, [diagnostic_stem(diagnostic, case.or(actor)).as_slice(), b"/at/", &at.to_stored()].concat())
}

/// The tier `heal.observe` writes: 2 or 3, whatever the caller said. Tier 1 is the pack's own job's alone.
pub fn observed_tier(wish: Tier) -> Tier {
    wish.clamp(2, 3)
}

impl Act<'_> {
    /// A diagnostic shown to this act and within reach, with its stored row.
    pub fn diagnostic(&self, key: &RowKey) -> Option<(Row, DiagnosticRow)> {
        let row = self.view.get(key).filter(|row| row.kind == kinds::DIAGNOSTIC && self.reaches(row))?;
        let stored = row.read_in_form::<DiagnosticRow>().ok()?;
        Some((row, stored))
    }

    /// A diagnostic by its id (and its case, when it is kept under one), within reach: the rows under its case, or
    /// its id alone, or under its actor (a bounded scan for `/diagnostic/<id>/at/`). Of several places within reach,
    /// the row at the call's own place first, then the first by key.
    pub fn find_diagnostic(&self, diagnostic: Id, case: Option<Id>) -> Option<(RowKey, Row, DiagnosticRow)> {
        let found = |prefix: Vec<u8>, inside: bool| -> Vec<(RowKey, Row, DiagnosticRow)> {
            let rows = if inside { self.view.scan(&kinds::DIAGNOSTIC, b"") } else { self.view.scan(&kinds::DIAGNOSTIC, &prefix) };
            rows.into_iter()
                .take(ceilings::ROWS_WALKED)
                .filter(|(key, _)| if inside { key.windows(prefix.len()).any(|part| part == prefix.as_slice()) } else { key.starts_with(&prefix) })
                .filter_map(|(key, _)| {
                    let key = RowKey::new(kinds::DIAGNOSTIC, key);
                    let (row, stored) = self.diagnostic(&key)?;
                    Some((key, row, stored))
                })
                .collect()
        };
        let at = |stem: Vec<u8>| [stem.as_slice(), b"/at/"].concat();
        let mut rows = match case {
            Some(case) => found(at(diagnostic_stem(diagnostic, Some(case))), false),
            None => {
                let alone = found(at(diagnostic_stem(diagnostic, None)), false);
                if alone.is_empty() { found([b"/diagnostic/".as_slice(), &diagnostic.to_stored(), b"/at/"].concat(), true) } else { alone }
            }
        };
        rows.sort_by_key(|(key, row, _)| (row.place != self.cx.place, key.key.clone()));
        rows.into_iter().next()
    }

    pub fn put_diagnostic(&self, key: RowKey, place: Place, row: &DiagnosticRow) -> Result<Draft, Refusal> {
        Draft::in_form(key, kinds::DIAGNOSTIC, place, row).map_err(|_| refuse(words::DRAFT_REFUSED, "a diagnostic does not write as its stored form"))
    }

    /// `heal.observe`: the old encoder's checks, the canonical body, its id; the same finding is the same row.
    pub fn observe(&self, args: ObserveArgs) -> Result<Answer, Refusal> {
        let class = DiagnosticClass::from_word(&args.class).ok_or_else(|| refuse(words::CLASS_UNKNOWN, format!("{:?} is no class of the heal pack's closed list (another pack's class waits for G215)", args.class)))?;
        let signal = match &args.signal {
            Some(word) => Some(AgentHealthSignal::from_word(word).ok_or_else(|| refuse(words::DRAFT_REFUSED, format!("{word:?} is no agent-health signal")))?),
            None => None,
        };
        // `None`: the moment is not said, and the id is made without one (the same content is the same row).
        let valid_from = args.valid_from.map_or(0, |at| at.0);
        let draft = DiagnosticDraft { detector: args.detector, class, signal, actor_class: args.actor_class, actor: args.actor, source: args.source, criticality: args.criticality, expected: args.expected, actual: args.actual, delta: args.delta, replay: args.replay, evidence: args.evidence, valid_from, valid_to: None };
        let canonical = canonical_draft(draft).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        let id = diagnostic_id(&canonical).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        if let Some(case) = args.case {
            self.entity(&kinds::CASE, case).ok_or_else(|| refuse(words::NO_SUCH_CASE, "no case with that id at this place"))?;
        }
        let key = diagnostic_key(id, args.case, canonical.actor, &self.cx.place);
        if let Some((_, stood)) = self.diagnostic(&key) {
            return Ok(done(&Observed { diagnostic: id, tier: stood.tier, state: stood.state, already_stood: true }, Batch::new())?.ending_in(receipts::OBSERVED));
        }
        let writer = self.writer();
        // A model's finding lands as proposed.
        let state = if writer.class == WriterClass::Agent { DiagnosticState::Proposed } else { DiagnosticState::Open };
        let tier = observed_tier(args.tier);
        let row = DiagnosticRow { draft: postcard::to_allocvec(&canonical).expect("a draft encodes: plain data"), tier, state, case: args.case, valid_to: None, writer: writer.id };
        let batch = Batch::new().put(self.put_diagnostic(key, self.cx.place, &row)?);
        Ok(done(&Observed { diagnostic: id, tier, state, already_stood: false }, batch)?.ending_in(receipts::OBSERVED))
    }

    /// `heal.diagnostic.close`: sets "valid to"; not by the model that wrote the finding (a proposed one; its
    /// lineage: G76). A person closes a finding of their own.
    pub fn close_diagnostic(&self, args: DiagnosticRef) -> Result<Answer, Refusal> {
        let (key, row, mut stored) = self.find_diagnostic(args.diagnostic, args.case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
        if stored.state == DiagnosticState::Closed {
            return Err(refuse(words::ALREADY_CLOSED, "the diagnostic is closed: a later diagnostic stands beside it"));
        }
        if stored.state == DiagnosticState::Proposed && stored.writer == self.cx.actor.id {
            return Err(refuse(words::NOT_BY_THE_WRITER, "the model that wrote a finding does not close it"));
        }
        stored.state = DiagnosticState::Closed;
        stored.valid_to = Some(self.cx.at);
        let batch = Batch::new().put(self.put_diagnostic(key, row.place, &stored)?);
        done(&DiagnosticClosed { diagnostic: args.diagnostic, valid_to: self.cx.at }, batch)
    }

    /// `heal.label`: one person's word on one finding, kept under it; a later word stands over it.
    pub fn label(&self, args: LabelArgs) -> Result<Answer, Refusal> {
        let (key, row, _) = self.find_diagnostic(args.finding.diagnostic, args.finding.case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
        let by = self.cx.actor.id;
        let label_key = RowKey::new(kinds::LABEL, [key.key.as_slice(), b"/label/", &by.to_stored()].concat());
        let _shown = self.view.get(&label_key);
        let draft = Draft::in_form(label_key, kinds::LABEL, row.place, &LabelRow { diagnostic: args.finding.diagnostic, real: args.real, by }).map_err(|_| refuse(words::DRAFT_REFUSED, "a label does not write as its stored form"))?;
        done(&Labelled { diagnostic: args.finding.diagnostic, real: args.real }, Batch::new().put(draft))
    }

    /// Every diagnostic this machine holds within reach, oldest first, as a read gives it.
    pub fn diagnostics_seen(&self) -> Vec<DiagnosticSeen> {
        let mut seen: Vec<DiagnosticSeen> = self
            .view
            .scan(&kinds::DIAGNOSTIC, b"")
            .into_iter()
            .take(ceilings::ROWS_WALKED)
            .filter(|(_, row)| row.kind == kinds::DIAGNOSTIC && self.reaches(row))
            .filter_map(|(_, row)| {
                let stored = row.read_in_form::<DiagnosticRow>().ok()?;
                let draft: DiagnosticDraft = postcard::from_bytes(&stored.draft).ok()?;
                let id = diagnostic_id(&draft).ok()?;
                Some(DiagnosticSeen {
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
                    valid_to: stored.valid_to,
                    state: stored.state,
                    case: stored.case,
                    writer: stored.writer,
                })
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
