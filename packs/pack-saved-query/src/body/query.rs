//! The life of a query: put (a new one, or a new version), pause, resume, archive, read, health. PORT of old
//! `crates/oneiron/src/saved_query/lifecycle.rs` (269): active, paused, disabled, archived; only an active query is
//! evaluated; a new version names the version its owner saw (an older one is refused as stale).

use super::{Act, done, pair_key, query_key};
use crate::filter::{self, Refused};
use crate::forms::{Health, Matcher, PutAnswer, PutArgs, QueryRef, QueryState, StateAnswer, StoredDefinition, Transition};
use crate::{declaration, keys, kinds, purposes, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewEntity, Source};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::Batch;

pub(crate) fn refused(refused: Refused) -> Refusal {
    match refused {
        Refused::Ranked(why) => Refusal::new(words::RANKED_OPERATOR, why),
        Refused::Unreadable(why) => Refusal::new(words::INPUT_UNREADABLE, why),
    }
}

impl Act<'_> {
    /// Writes the query's entity with its definition: the first put, a new version, or a new state.
    fn write_query(&self, label: String, stored: &StoredDefinition) -> Result<(Id, Batch), Refusal> {
        let definition = core_pack_api::base::hex::encode(&postcard::to_allocvec(stored).expect("plain data"));
        let new = NewEntity {
            origin: stored.origin.clone(),
            place: self.cx.place,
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

    /// The next firing of the query's sweep, `savedquery.sweep.every_secs` from now.
    pub(crate) fn arm_sweep(&self, answer: Answer, query: Id) -> Answer {
        let every_ms = self.setting(&keys::SWEEP_EVERY_SECS, declaration::SWEEP_EVERY_SECS).max(1) as u64 * 1000;
        answer.arming(verbs::SWEEP, query_key(query), Moment(self.cx.at.0.saturating_add(every_ms)))
    }

    pub(crate) fn put(&self, args: PutArgs) -> Result<Answer, Refusal> {
        // A ranked operator is refused before anything is read or written (SQ-I2).
        filter::parse(&args.filter).map_err(refused)?;
        if let Matcher::Hard { expression } = &args.matcher {
            filter::parse(expression).map_err(refused)?;
        }
        let (origin, version, seen_version) = match args.query {
            None => (Id::of(purposes::QUERY, &[&self.cx.act.to_stored()]).to_stored().to_vec(), 1, 0),
            Some(id) => {
                let old = self.own_query(id)?;
                if old.stored.state == QueryState::Archived {
                    return Err(Refusal::new(words::NOT_ACTIVE, "an archived query takes no new version"));
                }
                if args.seen_version != old.stored.version {
                    return Err(Refusal::new(words::STALE_VERSION, format!("the query is at version {}, not {}", old.stored.version, args.seen_version)));
                }
                (old.stored.origin, old.stored.version + 1, old.stored.version)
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
        let (id, batch) = self.write_query(args.label, &stored)?;
        let answer = Answer { output: postcard::to_allocvec(&PutAnswer { query: id, version }).expect("plain data"), batch, ..Answer::default() };
        Ok(self.arm_sweep(answer, id))
    }

    /// Pause or resume: a resume arms the sweep again, a pause takes it off.
    pub(crate) fn set_state(&self, args: QueryRef, state: QueryState) -> Result<Answer, Refusal> {
        let mut query = self.own_query(args.query)?;
        if query.stored.state == QueryState::Archived {
            return Err(Refusal::new(words::NOT_ACTIVE, "an archived query is not paused or resumed"));
        }
        query.stored.state = state;
        let (id, batch) = self.write_query(query.label.clone(), &query.stored)?;
        let out = StateAnswer { query: id, state, version: query.stored.version };
        let answer = Answer { output: postcard::to_allocvec(&out).expect("plain data"), batch, ..Answer::default() };
        Ok(match state {
            QueryState::Active => self.arm_sweep(answer, id),
            _ => answer.disarming(verbs::SWEEP, query_key(id)),
        })
    }

    /// Archive: one way. Its verdicts and changes are deleted in the same commit and its sweep is taken off.
    pub(crate) fn archive(&self, args: QueryRef) -> Result<Answer, Refusal> {
        let mut query = self.own_query(args.query)?;
        query.stored.state = QueryState::Archived;
        let (id, mut batch) = self.write_query(query.label.clone(), &query.stored)?;
        let prefix = id.to_stored();
        for table in [kinds::VERDICT, kinds::CHANGE] {
            for (key, _) in self.view.scan(&table, &prefix) {
                batch = batch.delete(core_pack_api::rows::store::RowKey::new(table.clone(), key));
            }
        }
        let out = StateAnswer { query: id, state: QueryState::Archived, version: query.stored.version };
        Ok(Answer { output: postcard::to_allocvec(&out).expect("plain data"), batch, ..Answer::default() }.disarming(verbs::SWEEP, query_key(id)))
    }

    pub(crate) fn read(&self, args: QueryRef) -> Result<Answer, Refusal> {
        done(&self.query(args.query)?.view(), Batch::new())
    }

    /// Counts as the reader's view gives them (old `S/health.rs`).
    pub(crate) fn health(&self, args: QueryRef) -> Result<Answer, Refusal> {
        let query = self.query(args.query)?;
        let prefix = query.id.to_stored();
        let verdicts = self.view.scan(&kinds::VERDICT, &prefix).len() as u32;
        let changes = self.changes_of(query.id, None);
        let mut members = std::collections::BTreeMap::new();
        for change in &changes {
            members.insert(change.entity, change.transition == Transition::Entered);
        }
        let health = Health {
            state: query.stored.state,
            version: query.stored.version,
            verdicts,
            members: members.values().filter(|member| **member).count() as u32,
            changes: changes.len() as u32,
        };
        done(&health, Batch::new())
    }
}

/// The key of a verdict: `<query><entity>/verdict`.
pub(crate) fn verdict_key(query: Id, entity: Id) -> core_pack_api::rows::store::RowKey {
    pair_key(kinds::VERDICT, query, entity, b"verdict")
}
