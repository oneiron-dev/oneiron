//! The evaluation of a query over the entities of its place, the sweep that reports the changes, and the reads of
//! verdicts and changes. PORT of old `S/evaluator.rs` (the stages, see `evidence.rs`) and old `S/membership.rs` (475):
//! "entered" and "left" once for each epoch, with the cause (SQ-I6); a re-entry is a NEW epoch, never the old one
//! again. An epoch is one entry of a pair: an opaque id made from the id of the act that wrote its "entered", which
//! the "left" that ends it carries too. It is no count: it says "another entry than that one" and nothing of how
//! many entries a pair had. A pair is a member while one of its epochs holds an "entered" and no "left": read from
//! the change rows themselves, which travel, never from a count, a clock or the order of arrival, and the pack keeps
//! no other row for a pair. The half that wrote the campaign's membership claim is not carried: `crm` hears the
//! change and writes its own (CHOICE[SQ-1]). REWRITE of old `S/sweep.rs` and the host's worker: one armed job per
//! query instead of a loop and a cursor in a worker's memory.
//!
//! A verdict and a change name as their sources the query, the entity and the claim and edge rows that decided them:
//! the reader rule shows them only to a reader of every one, and an erase of one takes them. An "entered" keeps the
//! rows it was decided by, and the "left" that ends it names them too: it is never read by more than its "entered".

use super::query::{refused, verdict_key};
use super::{Act, Query, done, end_of, page_limit, pair_key, query_key, seen};
use crate::evidence::{Decision, Definition, cut_why, decide, fingerprint, hidden_undecides};
use crate::filter::{Evidence, Hidden, TEXT_BYTES_CEILING};
use crate::forms::{Cause, Change, ChangesArgs, DecidedBy, EvaluateAnswer, EvaluateArgs, PAGE_ROWS_CEILING, QueryState, SweepArgs, Transition, Verdict, VerdictsArgs};
use crate::{PACK, declaration, keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, EdgeBody, EntityBody, EntityId, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, read_entity};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use core_pack_api::{Answer, armed_about};
use std::collections::{BTreeMap, BTreeSet};

/// One entity, decided: now (`fresh`: a new verdict was written) or from the kept verdict; with the settled version
/// of the verdict that stood before, if one did, and the rows it was decided by (the entity, its claims and edges).
struct Decided {
    matched: bool,
    fresh: bool,
    settled: Option<u64>,
    decided_by: Vec<DecidedBy>,
}

fn form_refusal(_: impl std::fmt::Debug) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "a row does not write in its form")
}

/// The sources of a verdict and of a change: the query, the entity and the rows that decided it, each once.
fn sources(query: Id, entity: Id, rows: &[DecidedBy]) -> Vec<RowKey> {
    let named: BTreeSet<RowKey> = [query_key(query), RowKey::by_id(TABLE_ENTITY, entity)].into_iter().chain(rows.iter().map(|(key, ..)| key.clone())).collect();
    named.into_iter().collect()
}

/// The key of a change: `<query><entity>/<epoch><id>`. An "entered" and the "left" that ends it sit under one epoch.
fn change_key(change: &Change) -> RowKey {
    pair_key(kinds::CHANGE, change.query, change.entity, &[change.epoch.to_stored(), change.id.to_stored()].concat())
}

/// The open entry among the changes of ONE pair: an "entered" whose epoch no "left" among them names.
pub(super) fn open_entry(changes: &[Change]) -> Option<&Change> {
    let left = |epoch: Id| changes.iter().any(|change| change.transition == Transition::Left && change.epoch == epoch);
    changes.iter().find(|change| change.transition == Transition::Entered && !left(change.epoch))
}

/// The entity a key `<query><entity>/..` of a verdict or a change names.
fn entity_of(key: &[u8]) -> Option<Id> {
    key.get(33..66).and_then(Id::from_stored)
}

impl Act<'_> {
    /// The changes of a query (or of one entity under it) that the reader's view gives, in key order: by entity,
    /// then by epoch (an order of ids, not of time).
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
    /// the claim and edge rows, their levels and places (sources of the verdict and of a change, and part of the fingerprint). A row that is withheld looks
    /// absent to a body (CORE-CHANGE-REQUESTS SQ-N5); one that is shown and does not read counts as hidden, so a
    /// term on it fails closed.
    fn evidence(&self, query: &Query, definition: &Definition, entity: Id, body: &EntityBody) -> (Evidence, Hidden, Vec<DecidedBy>) {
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
                    sources.push((key, claim.level, row.place));
                }
                Some(_) => {}
                None => hidden.claims = true,
            }
        }
        for (key, row) in rows_about(&TABLE_EDGE, !deps.edge_kinds.is_empty()) {
            match row.read::<EdgeBody>() {
                Some(edge) if deps.edge_kinds.contains(edge.relation.as_str()) => {
                    edges.push((edge.relation.as_str().to_string(), edge.to.0));
                    sources.push((key, edge.level, row.place));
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
    /// pair's membership at the query's version. `None`: not decided (the entity is not shown, a dependency is
    /// hidden, the judge cannot be called), or shown but outside the query's reach: no verdict used, none written.
    fn work_out(&self, query: &Query, definition: &Definition, entity: Id, reporting: bool, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<Option<Decided>, Refusal> {
        // Stage 0: the reader's view gives the entity, and it is inside the query's reach. Never kept: authority is
        // read fresh every time.
        let Some((row, body)) = read_entity(self.view, &EntityId(entity)) else {
            answer.evaluated += 1;
            answer.undecided += 1;
            return Ok(None);
        };
        if body.kind != query.stored.entity_kind || !row.place.is_inside(&query.row.place) {
            // Not the query's to evaluate (and not counted): a verdict kept from when it was inside goes.
            self.drop_verdicts(query.id, entity, batch);
            return Ok(None);
        }
        answer.evaluated += 1;
        let (evidence, hidden, evidence_rows) = self.evidence(query, definition, entity, &body);
        // A hidden dependency fails closed BEFORE a kept verdict is used (SQ-I4).
        if hidden_undecides(definition, &evidence, &hidden) {
            answer.undecided += 1;
            return Ok(None);
        }
        // The verdict in force is the one at the key of the evidence as it stands now, its rows' keys and levels
        // among it: found, it is kept and nothing is written or judged (SQ-I3). A claim replaced by one of the same
        // value, and a row whose level moved, are another key: the kept verdict is read as its sources were when it
        // was written, so it goes and a new one names the rows as they stand.
        let evidence_id = fingerprint(definition, &query.row.place, entity, &row.place, body.level, &evidence, &evidence_rows);
        let key = verdict_key(query.id, entity, evidence_id);
        let decided_by: Vec<DecidedBy> = [(RowKey::by_id(TABLE_ENTITY, entity), body.level, row.place)].into_iter().chain(evidence_rows.iter().cloned()).collect();
        if let Some(kept) = self.view.get(&key).and_then(|row| row.read_in_form::<Verdict>().ok()) {
            answer.kept += 1;
            return Ok(Some(Decided { matched: kept.matched, fresh: false, settled: Some(kept.settled_version), decided_by }));
        }
        let (matched, why) = match decide(definition, &evidence, &hidden) {
            Decision::Decided { matched, why } => (matched, why),
            // `Judge`: NAMES[typed-judgments], one call of its verb, paid on the owner's line (G9). Not callable
            // yet: the entity stays undecided and no verdict is written.
            Decision::Undecided(_) | Decision::Judge => {
                answer.undecided += 1;
                return Ok(None);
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
        Ok(Some(Decided { matched, fresh: true, settled, decided_by }))
    }

    /// A row of the pack's own table joins `batch`, named by its sources. False, and nothing joins, when Memory
    /// refuses it: a row it must name is no longer shown to the act (deleted, or out of its reach), or a row stands
    /// at the key that the act is not shown. The caller ends the pair fail-closed; the refusal is not handed up, so
    /// one pair does not stop the page.
    fn put_named(&self, kind: &Name, draft: Draft, named: &[RowKey], batch: &mut Batch) -> bool {
        let put = self.core.memory().put_table_row(self.view, self.body.kind(kind), &self.writer(), draft, named);
        put.map(|put| *batch = std::mem::take(batch).and(put)).is_ok()
    }

    /// Writes a change when membership turns: once for each epoch. `settled`: `None` for an entity outside the
    /// query's reach (the cause is "scope"); else the settled version of the verdict that stood. The cause is
    /// "definition" when the membership was last settled (by the pair's newest change, the one at its highest
    /// version, or by a sweep that found no turn) at another version than the query's; else "data". `rows`: the rows
    /// that decide the pair now (none for "scope").
    ///
    /// An "entered" names them and keeps them in its row. A "left" names them AND every row the "entered" it ends
    /// was decided by, so it is read by exactly the readers of that "entered" or by fewer, never by more. False, and
    /// nothing written, when Memory refuses the change (one of those rows is no longer shown to the act): there is
    /// no "left" with fewer sources than its "entered" (NEEDS[SQ-N8]).
    ///
    /// The epoch of an "entered" is made from the id of the act that writes it: never one the pair held before, also
    /// after an erase took the pair's earlier changes, and the same for a first entry and for a later one (no count,
    /// no field that says "again"). A "left" carries the epoch of the "entered" it ends and an id of its own act.
    /// Each change is ONE new row: nothing is kept for the pair beside its changes, and none of them is counted.
    fn report(&self, query: &Query, entity: Id, member: bool, settled: Option<Option<u64>>, rows: &[DecidedBy], answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<bool, Refusal> {
        let changes = self.changes_of(query.id, Some(entity));
        let open = open_entry(&changes);
        if open.is_some() == member {
            return Ok(true);
        }
        let version = query.stored.version;
        let cause = match settled {
            None => Cause::Scope,
            Some(settled) if changes.iter().map(|change| change.version).max().max(settled).is_some_and(|at| at != version) => Cause::Definition,
            Some(_) => Cause::Data,
        };
        let act = self.cx.act.to_stored();
        let (transition, epoch, id, ended) = match open {
            None => {
                let epoch = Id::of(purposes::CHANGE, &[&query.id.to_stored(), &entity.to_stored(), &act]);
                (Transition::Entered, epoch, epoch, Vec::new())
            }
            Some(entered) => (Transition::Left, entered.epoch, Id::of(purposes::CHANGE, &[&entered.epoch.to_stored(), &act]), entered.decided_by.clone()),
        };
        let named = sources(query.id, entity, &[rows, ended.as_slice()].concat());
        let decided_by = if member { rows.to_vec() } else { Vec::new() };
        let change = Change { id, query: query.id, entity, epoch, transition, cause, version, detected_at: self.cx.at.0, decided_by };
        let draft = Draft::in_form(change_key(&change), kinds::CHANGE, query.row.place, &change).map_err(form_refusal)?;
        if !self.put_named(&kinds::CHANGE, draft, &named, batch) {
            return Ok(false);
        }
        if member { answer.entered += 1 } else { answer.left += 1 }
        Ok(true)
    }

    /// A standing "entered" follows the evidence that decides it now. When a new verdict keeps a pair a member and
    /// one of the rows that decide it, at its level, is not among those the pair's "entered" keeps, that change is
    /// written again, naming and keeping the earlier rows and the present ones: a lineage only grows, so it is then
    /// read only by a reader of both. The same rows at the same levels: nothing is written (no change is sent again
    /// for a new version, a moved fact or a moved place).
    ///
    /// Memory marks a source that two writes of ONE row read at two places as unknown, and such a row is read by no
    /// one, the Owner included. So when a kept row stands at another place than the one the "entered" keeps for it
    /// (the move may lie any time before), the "entered" is not written in place: it is written ANEW, the same
    /// epoch under an id of this act, with the places as they stand, and the earlier row is deleted in the same
    /// batch. False when Memory refuses the write (an earlier row of the change is no longer shown to the act): the
    /// caller ends the pair fail-closed.
    fn follow_evidence(&self, query: &Query, entity: Id, decided: &Decided, batch: &mut Batch) -> Result<bool, Refusal> {
        let changes = self.changes_of(query.id, Some(entity));
        let Some(mut last) = open_entry(&changes).filter(|_| decided.fresh && decided.matched).cloned() else { return Ok(true) };
        let kept = |row: &&DecidedBy| !last.decided_by.iter().any(|(key, level, _)| (key, level) == (&row.0, &row.1));
        let new: Vec<DecidedBy> = decided.decided_by.iter().filter(kept).cloned().collect();
        if new.is_empty() {
            return Ok(true);
        }
        let mut own = Batch::new();
        let stands_at = |key: &RowKey| self.view.get(key).map(|row| row.place);
        if last.decided_by.iter().any(|(key, _, place)| stands_at(key).is_some_and(|now| now != *place)) {
            own = own.delete(change_key(&last));
            last.id = Id::of(purposes::CHANGE, &[&last.epoch.to_stored(), &self.cx.act.to_stored(), b"anew"]);
            last.decided_by.iter_mut().for_each(|(key, _, place)| *place = stands_at(key).unwrap_or(*place));
        }
        last.decided_by.extend(new);
        last.decided_by.sort();
        last.decided_by.dedup();
        let draft = Draft::in_form(change_key(&last), kinds::CHANGE, query.row.place, &last).map_err(form_refusal)?;
        let put = self.put_named(&kinds::CHANGE, draft, &sources(query.id, entity, &last.decided_by), &mut own);
        if put {
            *batch = std::mem::take(batch).and(own);
        }
        Ok(put)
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
            // One pair's rows join the page's batch whole or not at all.
            let (mut own, before) = (Batch::new(), answer.clone());
            let decided = self.work_out(&query, &definition, *entity, reporting, &mut answer, &mut own)?;
            let told = match &decided {
                None => true,
                Some(decided) => self.follow_evidence(&query, *entity, decided, &mut own)? && (!reporting || self.report(&query, *entity, decided.matched, Some(decided.settled), &decided.decided_by, &mut answer, &mut own)?),
            };
            if told {
                batch = batch.and(own);
                continue;
            }
            // Fail-closed (NEEDS[SQ-N8]): the change could not follow or end with the readers of its "entered". No
            // verdict is left standing beside a change with other readers: the pair's verdicts go, the pair is
            // counted undecided, the "entered" stands.
            answer = EvaluateAnswer { evaluated: before.evaluated + 1, undecided: before.undecided + 1, ..before };
            self.drop_verdicts(query.id, *entity, &mut batch);
        }
        if entity.is_none() {
            self.outside_scope(&query, after, &entities.into_iter().collect(), reporting, &mut answer, &mut batch)?;
        }
        let word = if answer.left > 0 { words::LEFT } else if answer.entered > 0 { words::ENTERED } else { words::EVALUATED };
        Ok(done(&answer, batch)?.ending_in(word))
    }

    /// Every row of `table` from the key `from` up to `to`, read a page of the ceiling at a time.
    pub(super) fn walk(&self, table: &Name, mut from: Vec<u8>, to: Option<&[u8]>, mut each: impl FnMut(&[u8], &Row)) {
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
    /// query's kind or place, or its entity is deleted or no longer shown. Its kept verdicts go. If one of its
    /// entries stands open and the sweep reports: "left" with the cause "scope", which names the query, the entity and the
    /// rows its "entered" was decided by.
    fn outside_scope(&self, query: &Query, after: Option<Id>, inside: &BTreeSet<Id>, reporting: bool, answer: &mut EvaluateAnswer, batch: &mut Batch) -> Result<(), Refusal> {
        let prefix = query.id.to_stored();
        let after_pair = |entity: Id| end_of(&[prefix.as_slice(), entity.to_stored().as_slice()].concat());
        let Some(from) = after.map_or(Some(prefix.to_vec()), after_pair) else { return Ok(()) };
        let to = answer.next.map_or(end_of(&prefix), after_pair);
        // The entity of each pair, with its changes: an open entry among them says that it is a member.
        let mut pairs: BTreeMap<Id, Vec<Change>> = BTreeMap::new();
        self.walk(&kinds::VERDICT, from.clone(), to.as_deref(), |key, _| pairs.extend(entity_of(key).map(|entity| (entity, Vec::new()))));
        self.walk(&kinds::CHANGE, from, to.as_deref(), |key, row| {
            if let (Some(entity), Ok(change)) = (entity_of(key), row.read_in_form::<Change>()) {
                pairs.entry(entity).or_default().push(change);
            }
        });
        for (entity, changes) in pairs.into_iter().filter(|(entity, _)| !inside.contains(entity)) {
            self.drop_verdicts(query.id, entity, batch);
            if !(reporting && open_entry(&changes).is_some()) {
                continue;
            }
            // NEEDS[SQ-N8]: the entity's row is deleted or no longer shown, or a row its "entered" was decided by
            // is: no row can name it as a source (Memory takes only a source the act is shown), and a "left" that
            // names less than its "entered" would be shown to readers the "entered" was hidden from. Counted
            // undecided; the "entered" stands.
            if read_entity(self.view, &EntityId(entity)).is_none() || !self.report(query, entity, false, None, &[], answer, batch)? {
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
        let from = args.after.map_or(prefix.clone(), |(entity, epoch, id)| [pair_key(kinds::CHANGE, query.id, entity, &[epoch.to_stored(), id.to_stored()].concat()).key.as_slice(), &[0]].concat());
        let rows = self.rows_from(&kinds::CHANGE, &prefix, &from, page_limit(args.limit)?);
        done(&rows.iter().filter_map(|row| row.read_in_form::<Change>().ok()).collect::<Vec<_>>(), Batch::new())
    }
}
