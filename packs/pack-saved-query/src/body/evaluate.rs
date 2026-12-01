//! The evaluation of a query over the entities of its place, the sweep that reports the changes, and the reads of
//! verdicts and changes. PORT of old `S/evaluator.rs` (the stages, see `evidence.rs`) and old `S/membership.rs` (475):
//! "entered" and "left" once for each epoch, with the cause (SQ-I6); a re-entry is a NEW epoch, never the old one
//! again; the epoch is read from the change rows, which travel, so a machine that takes the sweep over goes on from
//! the sequence the others hold. The half that wrote the campaign's membership claim is not carried: `crm` hears the
//! change and writes its own (CHOICE[SQ-1]). REWRITE of old `S/sweep.rs` and the host's worker: one armed job per
//! query instead of a loop and a cursor in a worker's memory.

use super::query::{refused, verdict_key};
use super::{Act, Query, done, page_limit, pair_key, query_key, seen};
use crate::evidence::{Decision, Definition, cut_why, decide, fingerprint, hidden_undecides};
use crate::filter::{Evidence, Hidden, TEXT_BYTES_CEILING};
use crate::forms::{Cause, Change, ChangesArgs, EvaluateAnswer, EvaluateArgs, PAGE_ROWS_CEILING, QueryState, SweepArgs, Transition, Verdict, VerdictsArgs};
use crate::{PACK, declaration, keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, EdgeBody, EntityBody, EntityId, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, read_entity};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, armed_about};

/// What working out one entity came to.
enum Outcome {
    /// Decided, now or from the kept verdict; with the settled version of the verdict that stood before, if one did.
    Decided { matched: bool, settled: Option<u64> },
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
    /// own facts, the claims about it that are believed and hold now, and the edges from it; with the keys of the
    /// claim and edge rows (a verdict's sources beside the query and the entity). A row that is withheld looks
    /// absent to a body (CORE-CHANGE-REQUESTS SQ-N5); one that is shown and does not read counts as hidden, so a
    /// term on it fails closed.
    fn evidence(&self, query: &Query, definition: &Definition, entity: Id, body: &EntityBody) -> (Evidence, Hidden, Vec<RowKey>) {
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
                    sources.push(key);
                }
                Some(_) => {}
                None => hidden.claims = true,
            }
        }
        for (key, row) in rows_about(&TABLE_EDGE, !deps.edge_kinds.is_empty()) {
            match row.read::<EdgeBody>() {
                Some(edge) if deps.edge_kinds.contains(edge.relation.as_str()) => {
                    edges.push((edge.relation.as_str().to_string(), edge.to.0));
                    sources.push(key);
                }
                Some(_) => {}
                None => hidden.edge_kinds = deps.edge_kinds.clone(),
            }
        }
        claims.sort();
        edges.sort();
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
        // The verdict in force is the one at the key of the evidence as it stands now: found, it is kept and
        // nothing is written or judged (SQ-I3).
        let evidence_id = fingerprint(definition, &query.row.place, entity, &row.place, &evidence);
        let key = verdict_key(query.id, entity, evidence_id);
        if let Some(kept) = self.view.get(&key).and_then(|row| row.read_in_form::<Verdict>().ok()) {
            answer.kept += 1;
            return Ok(Outcome::Decided { matched: kept.matched, settled: Some(kept.settled_version) });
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
        let sources = [vec![query_key(query.id), RowKey::by_id(TABLE_ENTITY, entity)], evidence_rows].concat();
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::VERDICT), &self.writer(), draft, &sources)?;
        *batch = std::mem::take(batch).and(put);
        answer.written += 1;
        Ok(Outcome::Decided { matched, settled })
    }

    /// Writes a change when membership turns: once for each epoch, the next epoch after the last one shown.
    /// `settled`: `None` for an entity outside the query's reach (the cause is "scope"); else the settled version of
    /// the verdict that stood. The cause is "definition" when the membership was last settled (by the last change,
    /// or by a sweep that found no turn) at another version than the query's; else "data".
    fn report(&self, query: &Query, entity: Id, member: bool, settled: Option<Option<u64>>, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<(), Refusal> {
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
        let sources = [query_key(query.id), RowKey::by_id(TABLE_ENTITY, entity)];
        let put = self.core.memory().put_table_row(self.view, self.body.kind(&kinds::CHANGE), &self.writer(), draft, &sources)?;
        *batch = std::mem::take(batch).and(put);
        if member { answer.entered += 1 } else { answer.left += 1 }
        Ok(())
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
            None => self.page(after, &mut answer),
        };
        let mut batch = Batch::new();
        for entity in entities {
            let outcome = self.work_out(&query, &definition, entity, reporting, &mut answer, &mut batch)?;
            match outcome {
                Outcome::Decided { matched, settled } if reporting => self.report(&query, entity, matched, Some(settled), &mut answer, &mut batch)?,
                // An entity that entered and is no longer inside the query's kind or place, still shown: "left",
                // with the cause "scope".
                Outcome::OutsideScope if reporting => self.report(&query, entity, false, None, &mut answer, &mut batch)?,
                _ => {}
            }
        }
        done(&answer, batch)
    }

    /// One page of Memory's entity table as the reader's view gives it, in key order, from the key after the cursor:
    /// `savedquery.sweep.page_rows` rows, under the ceiling in code. Every entity shown is on it, also one outside
    /// the query's kind or place: it may have entered when it was inside. A full page leaves the last key read as
    /// the cursor.
    fn page(&self, after: Option<Id>, answer: &mut EvaluateAnswer) -> Vec<Id> {
        let page_rows = self.setting(&keys::SWEEP_PAGE_ROWS, declaration::SWEEP_PAGE_ROWS).clamp(1, PAGE_ROWS_CEILING as i64) as usize;
        let from = after.map_or_else(Vec::new, |id| [id.to_stored().as_slice(), &[0]].concat());
        let read = self.view.scan_range(&TABLE_ENTITY, &from, None, page_rows);
        answer.next = if read.len() == page_rows { read.last().and_then(|(key, _)| Id::from_stored(key)) } else { None };
        read.into_iter().filter_map(|(key, _)| Id::from_stored(&key)).collect()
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

    /// The kept verdicts the reader's view gives, from the entity after the cursor: a verdict whose evidence the
    /// reader may not read is not shown.
    pub(crate) fn verdicts(&self, args: VerdictsArgs) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let prefix = query.id.to_stored();
        // Every key of one entity ends `/<evidence>`: the byte after `/` starts the keys after that entity's.
        let from = args.after.map_or(prefix.to_vec(), |id| [prefix.as_slice(), id.to_stored().as_slice(), &[b'/' + 1]].concat());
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
