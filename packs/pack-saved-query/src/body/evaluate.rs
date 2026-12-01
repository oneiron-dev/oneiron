//! The evaluation of a query over the entities of its place, the sweep that reports the changes, and the reads of
//! verdicts and changes. PORT of old `S/evaluator.rs` (the stages, see `evidence.rs`) and old `S/membership.rs` (475):
//! "entered" and "left" once for each epoch, with the cause (SQ-I6); a re-entry is a NEW epoch, never the old one
//! again; the epoch is read from the change rows, which travel, so a machine that takes the sweep over goes on from
//! the sequence the others hold. The half that wrote the campaign's membership claim is not carried: `crm` hears the
//! change and writes its own (CHOICE[SQ-1]). REWRITE of old `S/sweep.rs` and the host's worker: one armed job per
//! query instead of a loop and a cursor in a worker's memory.

use super::query::{refused, verdict_key};
use super::{Act, Query, done, pair_key, query_key};
use crate::evidence::{Decision, Definition, cut_why, decide, fingerprint, hidden_undecides};
use crate::filter::{Evidence, Hidden};
use crate::forms::{Cause, Change, ChangesArgs, EvaluateAnswer, EvaluateArgs, QueryState, SweepArgs, Transition, Verdict, VerdictsArgs};
use crate::{PACK, declaration, keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, Filter, TABLE_ENTITY, read_entity};
use core_pack_api::rows::scope::Window;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, armed_about};

/// What working out one entity came to.
enum Outcome {
    /// Decided, now or from the kept verdict; with the version of the verdict it replaced, if one was kept.
    Decided { matched: bool, replaced_version: Option<u64> },
    /// The entity is shown but outside the query's reach (its place or its kind): no, never kept.
    OutsideScope,
    /// Not shown, or a dependency is hidden, or the judge cannot be called: no verdict used, none written.
    Undecided,
}

fn form_refusal(_: impl std::fmt::Debug) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "a row does not write in its form")
}

impl Act<'_> {
    /// The changes of a query (or of one entity under it) that the reader's view gives, in key order: by entity,
    /// then by epoch.
    pub(crate) fn changes_of(&self, query: Id, entity: Option<Id>) -> Vec<Change> {
        let mut prefix = query.to_stored().to_vec();
        if let Some(entity) = entity {
            prefix.extend_from_slice(&entity.to_stored());
        }
        self.view.scan(&kinds::CHANGE, &prefix).into_iter().filter_map(|(_, row)| row.read_in_form::<Change>().ok()).collect()
    }

    /// Stage 0 to stage 2 for one entity; a new verdict joins `batch`.
    fn work_out(&self, query: &Query, definition: &Definition, entity: Id, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<Outcome, Refusal> {
        answer.evaluated += 1;
        // Stage 0: the reader's view gives the entity, and it is inside the query's reach. Never kept: authority is
        // read fresh every time.
        let Some((row, body)) = read_entity(self.view, &EntityId(entity)) else {
            answer.undecided += 1;
            return Ok(Outcome::Undecided);
        };
        if body.kind != query.stored.entity_kind || !row.place.is_inside(&query.row.place) {
            return Ok(Outcome::OutsideScope);
        }
        // The evidence the definition reads. The entity's own facts come whole with it. Claims and edges cannot be
        // read by a pack yet (CORE-CHANGE-REQUESTS SQ-N1, SQ-N2): they count as hidden, so a term on them is
        // undecided and the verdict fails closed.
        let fields = body.fields.iter().filter(|(name, _)| definition.deps.fields.contains(*name)).map(|(n, v)| (n.clone(), v.clone())).collect();
        let evidence = Evidence { claims: Vec::new(), fields, edges: Vec::new() };
        let hidden = Hidden { claims: !definition.deps.claims.is_empty(), edge_kinds: definition.deps.edge_kinds.clone() };
        // A hidden dependency fails closed BEFORE a kept verdict is used (SQ-I4).
        if hidden_undecides(definition, &evidence, &hidden) {
            answer.undecided += 1;
            return Ok(Outcome::Undecided);
        }
        let evidence_id = fingerprint(definition, &query.row.place, entity, &row.place, &evidence);
        let key = verdict_key(query.id, entity);
        let kept = self.view.get(&key).and_then(|row| row.read_in_form::<Verdict>().ok());
        if let Some(kept) = kept.as_ref().filter(|kept| kept.evidence == evidence_id) {
            answer.kept += 1;
            return Ok(Outcome::Decided { matched: kept.matched, replaced_version: Some(kept.version) });
        }
        let (matched, why) = match decide(definition, &evidence, &hidden) {
            Decision::Decided { matched, why } => (matched, why),
            Decision::Undecided(_) => {
                answer.undecided += 1;
                return Ok(Outcome::Undecided);
            }
            // NAMES[typed-judgments]: one call of its verb, paid on the owner's line (G9). Not callable yet: the
            // entity stays undecided and no verdict is written.
            Decision::Judge => {
                answer.undecided += 1;
                return Ok(Outcome::Undecided);
            }
        };
        let max = self.setting(&keys::WHY_MAX_BYTES, declaration::WHY_MAX_BYTES).max(0) as usize;
        let verdict = Verdict { query: query.id, entity, version: query.stored.version, evidence: evidence_id, matched, why: cut_why(why, max), judge: None };
        let draft = Draft::in_form(key, kinds::VERDICT, query.row.place, &verdict).map_err(form_refusal)?;
        let sources = [query_key(query.id), RowKey::by_id(TABLE_ENTITY, entity)];
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::VERDICT), &self.writer(), draft, &sources)?;
        *batch = std::mem::take(batch).and(put);
        answer.written += 1;
        Ok(Outcome::Decided { matched, replaced_version: kept.map(|kept| kept.version) })
    }

    /// Writes a change when membership turns: once for each epoch, the next epoch after the last one shown.
    fn report(&self, query: &Query, entity: Id, member: bool, cause: Cause, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<(), Refusal> {
        let last = self.changes_of(query.id, Some(entity)).into_iter().max_by_key(|change| change.epoch);
        if last.as_ref().is_some_and(|last| last.transition == Transition::Entered) == member {
            return Ok(());
        }
        let epoch = last.map_or(1, |last| last.epoch + 1);
        let transition = if member { Transition::Entered } else { Transition::Left };
        let id = Id::of(purposes::CHANGE, &[&query.id.to_stored(), &entity.to_stored(), &epoch.to_be_bytes()]);
        let change = Change { id, query: query.id, entity, epoch, transition, cause, version: query.stored.version, detected_at: self.cx.at.0 };
        let key = pair_key(kinds::CHANGE, query.id, entity, &epoch.to_be_bytes());
        let draft = Draft::in_form(key, kinds::CHANGE, query.row.place, &change).map_err(form_refusal)?;
        let sources = [query_key(query.id), RowKey::by_id(TABLE_ENTITY, entity)];
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::CHANGE), &self.writer(), draft, &sources)?;
        *batch = std::mem::take(batch).and(put);
        if member { answer.entered += 1 } else { answer.left += 1 }
        Ok(())
    }

    /// One entity, or a page of the query's place after a cursor. `changes`: the sweep also reports the turns.
    fn run(&self, query: Id, version: u64, entity: Option<Id>, after: Option<Id>, changes: bool) -> Result<Answer, Refusal> {
        // Every evaluation runs for the query's owner: another reader's call reads the query as none.
        let query = self.own_query(query)?;
        if query.stored.state != QueryState::Active {
            return Err(Refusal::new(words::NOT_ACTIVE, "only an active query is evaluated"));
        }
        if version != 0 && version != query.stored.version {
            return Err(Refusal::new(words::STALE_VERSION, format!("the query is at version {}, not {version}", query.stored.version)));
        }
        let definition = Definition::read(query.view()).map_err(refused)?;
        let mut answer = EvaluateAnswer::default();
        let entities = match entity {
            Some(entity) => vec![entity],
            None => self.page(&query, after, &mut answer),
        };
        let mut batch = Batch::new();
        for entity in entities {
            let mut verdict = Batch::new();
            let outcome = self.work_out(&query, &definition, entity, &mut answer, &mut verdict)?;
            if !changes {
                batch = batch.and(verdict);
                continue;
            }
            match outcome {
                Outcome::Decided { matched, replaced_version } => {
                    let cause = if replaced_version.is_some_and(|v| v != query.stored.version) { Cause::Definition } else { Cause::Data };
                    self.report(&query, entity, matched, cause, &mut answer, &mut batch)?;
                }
                Outcome::OutsideScope => self.report(&query, entity, false, Cause::Scope, &mut answer, &mut batch)?,
                Outcome::Undecided => {}
            }
            batch = batch.and(verdict);
        }
        done(&answer, batch)
    }

    /// The entities of the query's kind inside its place, in key order, after the cursor, one page of
    /// `savedquery.sweep.page_rows`. A full page leaves its last entity as the cursor.
    // NEEDS[SQ-N4]: Memory's read by kind has no "after this key"; the page is cut from the whole read.
    fn page(&self, query: &Query, after: Option<Id>, answer: &mut EvaluateAnswer) -> Vec<Id> {
        let page_rows = self.setting(&keys::SWEEP_PAGE_ROWS, declaration::SWEEP_PAGE_ROWS).max(1) as usize;
        let filter = Filter { kinds: vec![query.stored.entity_kind.clone()], inside: Some(query.row.place), written: Window::ALWAYS };
        let after = after.map(|id| id.to_stored().to_vec());
        let ids: Vec<Id> = self
            .core
            .memory()
            .read_rows(self.view, &TABLE_ENTITY, &filter, 0)
            .into_iter()
            .filter(|seen| after.as_ref().is_none_or(|after| seen.key.key > *after))
            .filter_map(|seen| Id::from_stored(&seen.key.key))
            .take(page_rows)
            .collect();
        answer.next = (ids.len() == page_rows).then(|| *ids.last().expect("a full page"));
        ids
    }

    pub(crate) fn evaluate(&self, args: EvaluateArgs) -> Result<Answer, Refusal> {
        self.run(args.query, args.version, args.entity, args.after, false)
    }

    /// The sweep: by hand, for the query's owner; or its armed firing.
    pub(crate) fn sweep(&self, name: &Name, input: &[u8]) -> Result<Answer, Refusal> {
        if self.cx.is_own_act_of(&PACK) {
            // NEEDS[G12]: a firing is the pack's own act at the query's place, not the owner's, and the pack's Grant
            // reads nothing of the owner's (it asks for no `memory.read`). It evaluates nothing and writes nothing:
            // an evaluation with the wrong reach would report every member "left". It cannot arm the next firing
            // either (the Gate refuses an arming for a row the act may not read): the sweep fires once after a put
            // or a resume, until G12.
            armed_about(input)?;
            return done(&EvaluateAnswer::default(), Batch::new());
        }
        let args: SweepArgs = self.body.args(name, self.cx, input)?;
        self.run(args.query, args.version, None, args.after, true)
    }

    /// The kept verdicts the reader's view gives: a verdict whose evidence the reader may not read is not shown.
    pub(crate) fn verdicts(&self, args: VerdictsArgs) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let after = args.after.map(|id| [query.id.to_stored().as_slice(), id.to_stored().as_slice()].concat());
        let limit = if args.limit == 0 { usize::MAX } else { args.limit as usize };
        let verdicts: Vec<Verdict> = self
            .view
            .scan(&kinds::VERDICT, &query.id.to_stored())
            .into_iter()
            .filter(|(key, _)| after.as_ref().is_none_or(|after| key.as_slice() > after.as_slice()))
            .filter_map(|(_, row)| row.read_in_form::<Verdict>().ok())
            .take(limit)
            .collect();
        done(&verdicts, Batch::new())
    }

    pub(crate) fn changes(&self, args: ChangesArgs) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let limit = if args.limit == 0 { usize::MAX } else { args.limit as usize };
        let changes: Vec<Change> = self.changes_of(query.id, args.entity).into_iter().take(limit).collect();
        done(&changes, Batch::new())
    }
}
