//! The life of a query: put (a new one, or a new version), pause, resume, archive, read, health. PORT of old
//! `crates/oneiron/src/saved_query/lifecycle.rs` (269): active, paused, disabled, archived; only an active query is
//! evaluated; a new version, a pause, a resume and an archive name the version the owner saw (another one is refused
//! as stale); an archive is a new version.

use super::evaluate::open_entry;
use super::{Act, Query, done, end_of, pair_key, query_key, seen};
use crate::filter::{self, Refused};
use crate::forms::{Change, Health, Matcher, PutAnswer, PutArgs, QueryRef, QueryState, StateAnswer, StateArgs, StoredDefinition};
use crate::{declaration, keys, kinds, purposes, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewEntity, Source};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, RowKey};

pub(crate) fn refused(refused: Refused) -> Refusal {
    match refused {
        Refused::Ranked(why) => Refusal::new(words::RANKED_OPERATOR, why),
        Refused::Unreadable(why) => Refusal::new(words::INPUT_UNREADABLE, why),
    }
}

impl Act<'_> {
    /// Writes the query's entity with its definition at `place`: the call's place for the first put; the row's own
    /// place for a new version or a new state, so a rewrite sent from a wider place does not widen the query's reach.
    fn write_query(&self, label: String, stored: &StoredDefinition, place: Place) -> Result<(Id, Batch), Refusal> {
        let definition = core_pack_api::base::hex::encode(&postcard::to_allocvec(stored).expect("plain data"));
        let new = NewEntity {
            origin: stored.origin.clone(),
            place,
            label,
            fields: [("definition".to_string(), definition)].into_iter().collect(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (id, batch) = self.core.memory().put_entity(self.view, self.body.kind(&kinds::QUERY), &self.writer(), new)?;
        Ok((id.0, batch))
    }

    /// A new state of a query, written at the row's own place.
    fn write_state(&self, mut query: Query, state: QueryState) -> Result<(StateAnswer, Batch), Refusal> {
        query.stored.state = state;
        let (id, batch) = self.write_query(query.label, &query.stored, query.row.place)?;
        Ok((StateAnswer { query: id, state, version: query.stored.version }, batch))
    }

    /// The next firing of the query's sweep, `savedquery.sweep.every_secs` from now.
    pub(crate) fn arm_sweep(&self, answer: Answer, query: Id) -> Answer {
        let every_ms = self.setting(&keys::SWEEP_EVERY_SECS, declaration::SWEEP_EVERY_SECS).max(1) as u64 * 1000;
        answer.arming(verbs::SWEEP, query_key(query), Moment(self.cx.at.0.saturating_add(every_ms)))
    }

    pub(crate) fn put(&self, args: PutArgs) -> Result<Answer, Refusal> {
        // A ranked operator is refused before anything is read or written (SQ-I2).
        filter::parse(&args.filter, self.text_max()).map_err(refused)?;
        if let Matcher::Hard { expression } = &args.matcher {
            filter::parse(expression, self.text_max()).map_err(refused)?;
        }
        let (origin, version, seen_version, place) = match args.query {
            None => (Id::of(purposes::QUERY, &[&self.cx.act.to_stored()]).to_stored().to_vec(), 1, 0, self.cx.place),
            Some(id) => {
                let old = self.own_query(id)?;
                if old.stored.state == QueryState::Archived {
                    return Err(Refusal::new(words::NOT_ACTIVE, "an archived query takes no new version"));
                }
                seen(&old, args.seen_version)?;
                (old.stored.origin, old.stored.version + 1, old.stored.version, old.row.place)
            }
        };
        let stored = StoredDefinition {
            owner: self.cx.for_whom.id,
            origin,
            entity_kind: args.entity_kind,
            filter: args.filter,
            matcher: args.matcher,
            version,
            seen_version,
            state: QueryState::Active,
        };
        let (id, batch) = self.write_query(args.label, &stored, place)?;
        let answer = Answer { output: postcard::to_allocvec(&PutAnswer { query: id, version }).expect("plain data"), batch, ..Answer::default() };
        Ok(self.arm_sweep(answer, id))
    }

    /// Pause or resume: a resume arms the sweep again, a pause takes it off. The version stands.
    pub(crate) fn set_state(&self, args: StateArgs, state: QueryState) -> Result<Answer, Refusal> {
        let query = self.own_query(args.query)?;
        if query.stored.state == QueryState::Archived {
            return Err(Refusal::new(words::NOT_ACTIVE, "an archived query is not paused or resumed"));
        }
        seen(&query, args.seen_version)?;
        let (out, batch) = self.write_state(query, state)?;
        let answer = Answer { output: postcard::to_allocvec(&out).expect("plain data"), batch, ..Answer::default() };
        Ok(match state {
            QueryState::Active => self.arm_sweep(answer, out.query),
            _ => answer.disarming(verbs::SWEEP, query_key(out.query)).ending_in(words::PAUSED),
        })
    }

    /// Archive: one way, and a new version (old `archive_saved_query`). The verdicts and changes this act's
    /// view gives are deleted in the same commit and its sweep is taken off.
    pub(crate) fn archive(&self, args: StateArgs) -> Result<Answer, Refusal> {
        let mut query = self.own_query(args.query)?;
        seen(&query, args.seen_version)?;
        query.stored.seen_version = query.stored.version;
        query.stored.version += 1;
        let (out, mut batch) = self.write_state(query, QueryState::Archived)?;
        let prefix = out.query.to_stored();
        for table in [kinds::VERDICT, kinds::CHANGE] {
            for (key, _) in self.view.scan(&table, &prefix) {
                batch = batch.delete(RowKey::new(table.clone(), key));
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&out).expect("plain data"), batch, ..Answer::default() }.disarming(verbs::SWEEP, query_key(out.query)))
    }

    pub(crate) fn read(&self, args: QueryRef) -> Result<Answer, Refusal> {
        done(&self.query(args.query)?.view(), Batch::new())
    }

    /// Counts as the reader's view gives them (old `S/health.rs`), read a page of the ceiling at a time: the changes
    /// come by entity, so a pair's changes are read together: it is a member while one of its entries stands open.
    pub(crate) fn health(&self, args: QueryRef) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let (prefix, to) = (query.id.to_stored().to_vec(), end_of(&query.id.to_stored()));
        let (mut verdicts, mut changes, mut members, mut pair) = (0, 0, 0, Vec::<Change>::new());
        self.walk(&kinds::VERDICT, prefix.clone(), to.as_deref(), |_, _| verdicts += 1);
        self.walk(&kinds::CHANGE, prefix, to.as_deref(), |_, row| {
            let Ok(change) = row.read_in_form::<Change>() else { return };
            changes += 1;
            if pair.first().is_some_and(|first| first.entity != change.entity) {
                members += open_entry(&std::mem::take(&mut pair)).is_some() as u32;
            }
            pair.push(change);
        });
        members += open_entry(&pair).is_some() as u32;
        done(&Health { state: query.stored.state, version: query.stored.version, verdicts, members, changes }, Batch::new())
    }
}

/// The key of a verdict: `<query><entity>/<evidence>`, the three the brief names. No clock, count or order of arrival
/// is in it: the verdict in force for a pair is the one at the key of the evidence as it stands now.
pub(crate) fn verdict_key(query: Id, entity: Id, evidence: Id) -> RowKey {
    pair_key(kinds::VERDICT, query, entity, &evidence.to_stored())
}
