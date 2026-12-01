//! The evaluation of a query over the entities of its place, the sweep that reports the changes, and the reads of
//! verdicts and changes. PORT of old `S/evaluator.rs` (the stages, see `evidence.rs`) and old `S/membership.rs` (475):
//! "entered" and "left" once for each epoch, with the cause (SQ-I6); a re-entry is a NEW epoch, never the old one
//! again; the epoch is read from the change rows, which travel, so a machine that takes the sweep over goes on from
//! the sequence the others hold. The half that wrote the campaign's membership claim is not carried: `crm` hears the
//! change and writes its own (CHOICE[SQ-1]). REWRITE of old `S/sweep.rs` and the host's worker: one armed job per
//! query instead of a loop and a cursor in a worker's memory.
//!
//! A verdict and a change name as their sources the query, the entity and the claim and edge rows that decided them:
//! the reader rule shows them only to a reader of every one, and an erase of one takes them.

use super::query::{refused, verdict_key};
use super::{Act, Query, done, end_of, page_limit, pair_key, query_key, seen};
use crate::evidence::{Decision, Definition, cut_why, decide, fingerprint, hidden_undecides};
use crate::filter::{Evidence, Hidden, TEXT_BYTES_CEILING};
use crate::forms::{Cause, Change, ChangesArgs, EvaluateAnswer, EvaluateArgs, PAGE_ROWS_CEILING, QueryState, SweepArgs, Transition, Verdict, VerdictsArgs};
use crate::{PACK, declaration, keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, EdgeBody, EntityBody, EntityId, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, read_entity};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use core_pack_api::{Answer, armed_about};
use std::collections::{BTreeMap, BTreeSet};

/// What working out one entity came to.
enum Outcome {
    /// Decided, now (`fresh`: a new verdict was written) or from the kept verdict; with the settled version of the
    /// verdict that stood before, if one did, and the claim and edge rows the evidence was read from.
    Decided { matched: bool, fresh: bool, settled: Option<u64>, evidence_rows: EvidenceRows },
    /// The entity is shown but outside the query's reach (its place or its kind): no, never kept.
    OutsideScope,
    /// Not shown, or a dependency is hidden, or the judge cannot be called: no verdict used, none written.
    Undecided,
}

fn form_refusal(_: impl std::fmt::Debug) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "a row does not write in its form")
}

/// The claim and edge rows an entity's evidence was read from, sorted: each row's key and its sensitivity level.
type EvidenceRows = Vec<(RowKey, u8)>;

/// The sources of a verdict and of a change: the query, the entity and the evidence rows that decided it.
fn sources(query: Id, entity: Id, evidence_rows: &[(RowKey, u8)]) -> Vec<RowKey> {
    [query_key(query), RowKey::by_id(TABLE_ENTITY, entity)].into_iter().chain(evidence_rows.iter().map(|(key, _)| key.clone())).collect()
}

/// The entity a key `<query><entity>/..` of a verdict or a change names.
fn entity_of(key: &[u8]) -> Option<Id> {
    key.get(33..66).and_then(Id::from_stored)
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

    /// Deletes the pair's verdicts that this act's view gives (a verdict is remade from evidence); answers the
    /// settled version of one that stood.
    fn drop_verdicts(&self, query: Id, entity: Id, batch: &mut Batch) -> Option<u64> {
        let prefix = pair_key(kinds::VERDICT, query, entity, b"").key;
        let mut settled = None;
        for (key, row) in self.view.scan(&kinds::VERDICT, &prefix) {
            settled = row.read_in_form::<Verdict>().ok().map(|verdict| verdict.settled_version).max(settled);
            *batch = std::mem::take(batch).delete(RowKey::new(kinds::VERDICT, key));
        }
        settled
    }

    /// The evidence the definition reads, as this act's view gives it inside the query's place, sorted: the entity's
    /// own facts, the claims about it that are believed and hold now, and the edges from it; with the sorted keys of
    /// the claim and edge rows (sources of the verdict and of a change, and part of the fingerprint). A row that is withheld looks
    /// absent to a body (CORE-CHANGE-REQUESTS SQ-N5); one that is shown and does not read counts as hidden, so a
    /// term on it fails closed.
    fn evidence(&self, query: &Query, definition: &Definition, entity: Id, body: &EntityBody) -> (Evidence, Hidden, EvidenceRows) {
        let deps = &definition.deps;
        let fields = body.fields.iter().filter(|(name, _)| deps.fields.contains(*name)).map(|(n, v)| (n.clone(), v.clone())).collect();
        let rows_about = |table: &Name, wanted: bool| -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
            let rows = if wanted { self.view.scan(table, &entity.to_stored()) } else { Vec::new() };
            rows.into_iter().filter(|(_, row)| row.place.is_inside(&query.row.place)).map(|(key, row)| (RowKey::new(table.clone(), key), row)).collect()
        };
        let (mut claims, mut edges, mut hidden, mut sources) = (Vec::new(), Vec::new(), Hidden::default(), Vec::new());
        for (key, row) in rows_about(&TABLE_CLAIM, !deps.claims.is_empty()) {
            match row.read::<ClaimBody>() {
                Some(claim) if !deps.claims.contains(claim.predicate.as_str()) => {}
                Some(claim) if claim.belief == BeliefState::Believed && claim.believed_at(self.cx.at) && claim.holds_at(self.cx.at) => {
                    claims.push((claim.predicate.as_str().to_string(), claim.value));
                    sources.push((key, claim.level));
                }
                Some(_) => {}
                None => hidden.claims = true,
            }
        }
        for (key, row) in rows_about(&TABLE_EDGE, !deps.edge_kinds.is_empty()) {
            match row.read::<EdgeBody>() {
                Some(edge) if deps.edge_kinds.contains(edge.relation.as_str()) => {
                    edges.push((edge.relation.as_str().to_string(), edge.to.0));
                    sources.push((key, edge.level));
                }
                Some(_) => {}
                None => hidden.edge_kinds = deps.edge_kinds.clone(),
            }
        }
        claims.sort();
        edges.sort();
        sources.sort();
        (Evidence { claims, fields, edges }, hidden, sources)
    }

    /// Stage 0 to stage 2 for one entity; a new verdict joins `batch`. `reporting`: a sweep, which settles the
    /// pair's membership at the query's version.
    fn work_out(&self, query: &Query, definition: &Definition, entity: Id, reporting: bool, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<Outcome, Refusal> {
        // Stage 0: the reader's view gives the entity, and it is inside the query's reach. Never kept: authority is
        // read fresh every time.
        let Some((row, body)) = read_entity(self.view, &EntityId(entity)) else {
            answer.evaluated += 1;
            answer.undecided += 1;
            return Ok(Outcome::Undecided);
        };
        if body.kind != query.stored.entity_kind || !row.place.is_inside(&query.row.place) {
            // Not the query's to evaluate (and not counted): a verdict kept from when it was inside goes.
            self.drop_verdicts(query.id, entity, batch);
            return Ok(Outcome::OutsideScope);
        }
        answer.evaluated += 1;
        let (evidence, hidden, evidence_rows) = self.evidence(query, definition, entity, &body);
        // A hidden dependency fails closed BEFORE a kept verdict is used (SQ-I4).
        if hidden_undecides(definition, &evidence, &hidden) {
            answer.undecided += 1;
            return Ok(Outcome::Undecided);
        }
        // The verdict in force is the one at the key of the evidence as it stands now, its rows' keys and levels
        // among it: found, it is kept and nothing is written or judged (SQ-I3). A claim replaced by one of the same
        // value, and a row whose level moved, are another key: the kept verdict is read as its sources were when it
        // was written, so it goes and a new one names the rows as they stand.
        let evidence_id = fingerprint(definition, &query.row.place, entity, &row.place, body.level, &evidence, &evidence_rows);
        let key = verdict_key(query.id, entity, evidence_id);
        if let Some(kept) = self.view.get(&key).and_then(|row| row.read_in_form::<Verdict>().ok()) {
            answer.kept += 1;
            return Ok(Outcome::Decided { matched: kept.matched, fresh: false, settled: Some(kept.settled_version), evidence_rows });
        }
        let (matched, why) = match decide(definition, &evidence, &hidden) {
            Decision::Decided { matched, why } => (matched, why),
            // `Judge`: NAMES[typed-judgments], one call of its verb, paid on the owner's line (G9). Not callable
            // yet: the entity stays undecided and no verdict is written.
            Decision::Undecided(_) | Decision::Judge => {
                answer.undecided += 1;
                return Ok(Outcome::Undecided);
            }
        };
        // Not found: a NEW row, and the pair's older verdicts go in the same batch.
        let settled = self.drop_verdicts(query.id, entity, batch);
        let version = query.stored.version;
        let settled_version = if reporting { version } else { settled.unwrap_or(version) };
        let max = self.setting(&keys::WHY_MAX_BYTES, declaration::WHY_MAX_BYTES).max(0) as usize;
        let verdict = Verdict { query: query.id, entity, version, settled_version, evidence: evidence_id, matched, why: cut_why(why, max), judge: None };
        let draft = Draft::in_form(key, kinds::VERDICT, query.row.place, &verdict).map_err(form_refusal)?;
        // Every row the verdict was worked out from is its source: the reader rule and an erase of one reach it.
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::VERDICT), &self.writer(), draft, &sources(query.id, entity, &evidence_rows))?;
        *batch = std::mem::take(batch).and(put);
        answer.written += 1;
        Ok(Outcome::Decided { matched, fresh: true, settled, evidence_rows })
    }

    /// Writes a change when membership turns: once for each epoch, the next epoch after the last one shown.
    /// `settled`: `None` for an entity outside the query's reach (the cause is "scope"); else the settled version of
    /// the verdict that stood. The cause is "definition" when the membership was last settled (by the last change,
    /// or by a sweep that found no turn) at another version than the query's; else "data". `evidence_rows`: the rows
    /// that decided the turn, sources of the change as of its verdict (a change says that its evidence matched, so a
    /// reader who is not shown one is shown no change); none for "scope", which no evidence decides.
    fn report(&self, query: &Query, entity: Id, member: bool, settled: Option<Option<u64>>, evidence_rows: &[(RowKey, u8)], answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<(), Refusal> {
        let last = self.changes_of(query.id, Some(entity)).into_iter().max_by_key(|change| change.epoch);
        if last.as_ref().is_some_and(|last| last.transition == Transition::Entered) == member {
            return Ok(());
        }
        let version = query.stored.version;
        let cause = match settled {
            None => Cause::Scope,
            Some(settled) if last.as_ref().map(|last| last.version).max(settled).is_some_and(|at| at != version) => Cause::Definition,
            Some(_) => Cause::Data,
        };
        let epoch = last.map_or(1, |last| last.epoch + 1);
        let transition = if member { Transition::Entered } else { Transition::Left };
        let id = Id::of(purposes::CHANGE, &[&query.id.to_stored(), &entity.to_stored(), &epoch.to_be_bytes()]);
        let change = Change { id, query: query.id, entity, epoch, transition, cause, version, detected_at: self.cx.at.0 };
        let key = pair_key(kinds::CHANGE, query.id, entity, &epoch.to_be_bytes());
        let draft = Draft::in_form(key, kinds::CHANGE, query.row.place, &change).map_err(form_refusal)?;
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::CHANGE), &self.writer(), draft, &sources(query.id, entity, evidence_rows))?;
        *batch = std::mem::take(batch).and(put);
        if member { answer.entered += 1 } else { answer.left += 1 }
        Ok(())
    }

    /// A standing "entered" follows the evidence that decides it now. When a new verdict keeps a pair a member, the
    /// pair's last change, if it is "entered", is written again in place naming the rows as they stand: a lineage
    /// only grows, so the change is then read only by a reader of the earlier AND the present evidence. (A change
    /// one of whose earlier sources the act is no longer shown is not written over: Memory refuses it, it stays.)
    fn follow_evidence(&self, query: &Query, entity: Id, evidence_rows: &[(RowKey, u8)], batch: &mut Batch) {
        let last = self.changes_of(query.id, Some(entity)).into_iter().max_by_key(|change| change.epoch);
        let Some(last) = last.filter(|last| last.transition == Transition::Entered) else { return };
        let key = pair_key(kinds::CHANGE, query.id, entity, &last.epoch.to_be_bytes());
        let Ok(draft) = Draft::in_form(key, kinds::CHANGE, query.row.place, &last) else { return };
        if let Ok(put) = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::CHANGE), &self.writer(), draft, &sources(query.id, entity, evidence_rows)) {
            *batch = std::mem::take(batch).and(put);
        }
    }

    /// One entity, or a page of the entity table after a cursor. `reporting`: the sweep also reports the turns.
    fn run(&self, query: Id, version: u64, entity: Option<Id>, after: Option<Id>, reporting: bool) -> Result<Answer, Refusal> {
        // Every evaluation runs for the query's owner: another reader's call reads the query as none.
        let query = self.own_query(query)?;
        if query.stored.state != QueryState::Active {
            return Err(Refusal::new(words::NOT_ACTIVE, "only an active query is evaluated"));
        }
        if version != 0 {
            seen(&query, version)?;
        }
        // A stored definition was bounded by the Setting when it was put: it is read under the ceiling alone.
        let definition = Definition::read(query.view(), TEXT_BYTES_CEILING).map_err(refused)?;
        let mut answer = EvaluateAnswer::default();
        let entities = match entity {
            Some(entity) => vec![entity],
            None => self.page(&query, after, &mut answer),
        };
        let mut batch = Batch::new();
        for entity in &entities {
            let outcome = self.work_out(&query, &definition, *entity, reporting, &mut answer, &mut batch)?;
            let Outcome::Decided { matched, fresh, settled, evidence_rows } = outcome else { continue };
            if fresh && matched {
                self.follow_evidence(&query, *entity, &evidence_rows, &mut batch);
            }
            if reporting {
                self.report(&query, *entity, matched, Some(settled), &evidence_rows, &mut answer, &mut batch)?;
            }
        }
        if entity.is_none() {
            self.outside_scope(&query, after, &entities.into_iter().collect(), reporting, &mut answer, &mut batch)?;
        }
        done(&answer, batch)
    }

    /// Every row of `table` from the key `from` up to `to`, read a page of the ceiling at a time.
    fn walk(&self, table: &Name, mut from: Vec<u8>, to: Option<&[u8]>, mut each: impl FnMut(&[u8], &Row)) {
        loop {
            let rows = self.view.scan_range(table, &from, to, PAGE_ROWS_CEILING);
            rows.iter().for_each(|(key, row)| each(key, row));
            match rows.last() {
                Some((last, _)) if rows.len() == PAGE_ROWS_CEILING => from = [last.as_slice(), &[0]].concat(),
                _ => return,
            }
        }
    }

    /// The outside-scope check of one page, made from the query's OWN verdict and change rows between the page's
    /// cursors (no walk of the vault's other entities): a pair the page did not give (`inside`) is outside the
    /// query's kind or place, or its entity is deleted or no longer shown. Its kept verdicts go. If its last change
    /// is "entered" and the sweep reports: "left" with the cause "scope", sources the query and the entity.
    fn outside_scope(&self, query: &Query, after: Option<Id>, inside: &BTreeSet<Id>, reporting: bool, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<(), Refusal> {
        let prefix = query.id.to_stored();
        let after_pair = |entity: Id| end_of(&[prefix.as_slice(), entity.to_stored().as_slice()].concat());
        let Some(from) = after.map_or(Some(prefix.to_vec()), after_pair) else { return Ok(()) };
        let to = answer.next.map_or(end_of(&prefix), after_pair);
        // The entity of each pair, and whether its last change (the highest epoch: the last key) is "entered".
        let mut pairs: BTreeMap<Id, bool> = BTreeMap::new();
        self.walk(&kinds::VERDICT, from.clone(), to.as_deref(), |key, _| pairs.extend(entity_of(key).map(|entity| (entity, false))));
        self.walk(&kinds::CHANGE, from, to.as_deref(), |key, row| {
            if let (Some(entity), Ok(change)) = (entity_of(key), row.read_in_form::<Change>()) {
                pairs.insert(entity, change.transition == Transition::Entered);
            }
        });
        for (entity, entered) in pairs.into_iter().filter(|(entity, _)| !inside.contains(entity)) {
            self.drop_verdicts(query.id, entity, batch);
            if !(reporting && entered) {
                continue;
            }
            if read_entity(self.view, &EntityId(entity)).is_some() {
                self.report(query, entity, false, None, &[], answer, batch)?;
            } else {
                // NEEDS[SQ-N8]: the entity's row is deleted or no longer shown, so no row can name it as a source
                // (Memory takes only a source the act is shown), and a "left" that names the query alone would be
                // shown to readers the "entered" was hidden from. Counted undecided; the "entered" stands.
                answer.undecided += 1;
            }
        }
        Ok(())
    }

    /// One page of Memory's entity table as the reader's view gives it, in key order, from the key after the cursor:
    /// `savedquery.sweep.page_rows` rows read, under the ceiling in code; of them, the entities of the query's kind
    /// inside its place. A full page leaves the last key read as the cursor.
    fn page(&self, query: &Query, after: Option<Id>, answer: &mut EvaluateAnswer) -> Vec<Id> {
        let page_rows = self.setting(&keys::SWEEP_PAGE_ROWS, declaration::SWEEP_PAGE_ROWS).clamp(1, PAGE_ROWS_CEILING as i64) as usize;
        let from = after.map_or_else(Vec::new, |id| [id.to_stored().as_slice(), &[0]].concat());
        let read = self.view.scan_range(&TABLE_ENTITY, &from, None, page_rows);
        answer.next = if read.len() == page_rows { read.last().and_then(|(key, _)| Id::from_stored(key)) } else { None };
        let inside = |row: &Row| row.kind == query.stored.entity_kind && row.place.is_inside(&query.row.place);
        read.into_iter().filter(|(_, row)| inside(row)).filter_map(|(key, _)| Id::from_stored(&key)).collect()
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

    /// The kept verdicts the reader's view gives, from the verdict after the cursor (its entity and evidence, as the
    /// key holds them): a verdict whose evidence the reader may not read is not shown.
    pub(crate) fn verdicts(&self, args: VerdictsArgs) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let prefix = query.id.to_stored();
        let from = args.after.map_or(prefix.to_vec(), |(entity, evidence)| [verdict_key(query.id, entity, evidence).key.as_slice(), &[0]].concat());
        let rows = self.rows_from(&kinds::VERDICT, &prefix, &from, page_limit(args.limit)?);
        done(&rows.iter().filter_map(|row| row.read_in_form::<Verdict>().ok()).collect::<Vec<_>>(), Batch::new())
    }

    /// The changes the reader's view gives, of the query or of one entity under it, from the change after the cursor.
    pub(crate) fn changes(&self, args: ChangesArgs) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let mut prefix = query.id.to_stored().to_vec();
        if let Some(entity) = args.entity {
            prefix.extend_from_slice(&entity.to_stored());
        }
        let from = args.after.map_or(prefix.clone(), |(entity, epoch)| [pair_key(kinds::CHANGE, query.id, entity, &epoch.to_be_bytes()).key.as_slice(), &[0]].concat());
        let rows = self.rows_from(&kinds::CHANGE, &prefix, &from, page_limit(args.limit)?);
        done(&rows.iter().filter_map(|row| row.read_in_form::<Change>().ok()).collect::<Vec<_>>(), Batch::new())
    }
}
