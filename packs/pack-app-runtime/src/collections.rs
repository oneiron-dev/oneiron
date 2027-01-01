//! A mutation plans one row revision and one durable pair of intent and change.
//! Plans share a read-your-writes overlay, never a nested Gate call.

use crate::body::{Act, Work, encode, hidden, invalid};
use crate::forms::*;
use crate::storage::{append_part, prefix, read, row_key};
use crate::{PACK, kinds, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const INTENT_ID: Name = Name::new("app.intent_id");
pub(crate) const REQUEST: Name = Name::new("app.request");

fn conflict() -> Refusal {
    Refusal::new(words::ROW_CONFLICT, "row revision or caller key conflict")
}
fn undo_conflict() -> Refusal {
    Refusal::new(words::UNDO_CONFLICT, "intent is not the current revision")
}
fn taint() -> Refusal {
    Refusal::new(
        words::READ_TAINT_WIDENING,
        "a source does not admit this audience",
    )
}

#[derive(Serialize, Deserialize)]
struct Intent {
    actor: Id,
    request: Id,
    applied: Applied,
}

#[derive(Serialize, Deserialize)]
struct Change {
    before: Option<AppRow>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Slot {
    pub key: RowKey,
    rev: u64,
    intent_id: Id,
    pub active: bool,
}

impl Slot {
    pub fn points_to(&self, row: &AppRow) -> bool {
        self.active
            && self.rev == row.rev
            && self.intent_id == row.intent_id
            && row.state != RowState::Deleted
    }
}

impl AppRow {
    fn slots(&self, artifact: &RowKey, decl: &CollectionDecl) -> Result<BTreeSet<RowKey>, Refusal> {
        let mut slots = BTreeSet::new();
        if let RowState::Live { doc_json } = &self.state {
            let doc = decl.document(doc_json)?;
            for (table, fields) in [(kinds::IDX, &decl.indexed), (kinds::UNIQUE, &decl.unique)] {
                for field in fields {
                    let mut key = prefix(artifact, &decl.name, field);
                    append_part(&mut key, &doc[field]);
                    if table == kinds::IDX {
                        append_part(&mut key, &self.row_id);
                    }
                    slots.insert(RowKey::new(table.clone(), key));
                }
            }
        }
        Ok(slots)
    }
}

impl RowAudience {
    /// A Named target always includes Owners, so it can never be a subset
    /// of WriterOnly. The latter admits exactly one proved actor.
    fn covers(&self, target: &Self) -> bool {
        match (self, target) {
            (Self::ArtifactViewers, _) => true,
            (Self::WriterOnly { writer }, Self::WriterOnly { writer: other }) => writer == other,
            (Self::Named { readers }, Self::WriterOnly { writer }) => readers.contains(writer),
            (Self::Named { readers }, Self::Named { readers: other }) => {
                let allowed: BTreeSet<_> = readers.iter().collect();
                other.iter().all(|id| allowed.contains(id))
            }
            _ => false,
        }
    }
}

impl Act<'_> {
    fn check_sources(&mut self, key: &RowKey, row: &AppRow) -> Work<()> {
        for source in &row.read_sources {
            self.charge(1)?;
            let stored = self
                .view
                .get(source)
                .filter(|r| r.place.is_inside(&self.cx.place))
                .ok_or_else(hidden)?;
            if source == key {
                return Err(taint().into());
            }
            if source.table.is_under(&PACK) {
                // Internal history and index rows cannot stand in for a protected row.
                if stored.kind != kinds::ROW {
                    return Err(hidden().into());
                }
                let input: AppRow = read(&stored)?;
                if input.state == RowState::Deleted || !self.admits(&input.audience) {
                    return Err(hidden().into());
                }
                if !input.audience.covers(&row.audience) {
                    return Err(taint().into());
                }
            }
        }
        Ok(())
    }

    pub fn put(&mut self, args: RowPut) -> Work<Vec<Applied>> {
        let op = Mutation::Put {
            collection: args.collection,
            row_id: args.row_id,
            doc_json: args.doc_json,
            expect_rev: args.expect_rev,
            audience: args.audience,
            caller_key: args.caller_key,
        };
        self.mutate([op], &args.read_sources)
    }

    pub fn delete(&mut self, args: RowDelete) -> Work<Vec<Applied>> {
        let op = Mutation::Delete {
            collection: args.collection,
            row_id: args.row_id,
            expect_rev: args.expect_rev,
            caller_key: None,
        };
        self.mutate([op], &[])
    }

    pub fn group(&mut self, args: RowBatch) -> Work<Vec<Applied>> {
        if args.operations.is_empty() || args.window_ms.unwrap_or(0) > self.window() {
            return Err(invalid().into());
        }
        self.mutate(args.operations, &args.read_sources)
    }

    fn intent_id(&self, caller_key: Option<&str>, ordinal: usize) -> Id {
        match caller_key {
            Some(text) => Id::of_named(
                &INTENT_ID,
                &[
                    &encode(&self.artifact),
                    self.cx.actor.id.as_bytes(),
                    text.as_bytes(),
                    b"caller",
                ],
            ),
            None => Id::of_named(
                &INTENT_ID,
                &[
                    self.cx.act.as_bytes(),
                    &(ordinal as u64).to_be_bytes(),
                    b"act",
                ],
            ),
        }
    }

    fn mutate(
        &mut self,
        ops: impl IntoIterator<Item = Mutation>,
        sources: &[RowKey],
    ) -> Work<Vec<Applied>> {
        let schema = self.schema()?.ok_or_else(invalid)?;
        let mut results = Vec::new();
        for (ordinal, op) in ops.into_iter().enumerate() {
            self.charge(sources.len() as u64)?;
            let request = Id::of_named(&REQUEST, &[&encode(&(&op, sources))]);
            let (collection, row_id, state, expect_rev, audience, caller_key) = match op {
                Mutation::Put {
                    collection,
                    row_id,
                    doc_json,
                    expect_rev,
                    audience,
                    caller_key,
                } => (
                    collection,
                    row_id,
                    RowState::Live { doc_json },
                    expect_rev,
                    audience,
                    caller_key,
                ),
                Mutation::Delete {
                    collection,
                    row_id,
                    expect_rev,
                    caller_key,
                } => (
                    collection,
                    row_id,
                    RowState::Deleted,
                    expect_rev,
                    None,
                    caller_key,
                ),
            };
            let decl = schema.get(&collection).ok_or_else(invalid)?;
            if row_id.is_empty() || caller_key.as_deref() == Some("") {
                return Err(invalid().into());
            }
            let intent_id = self.intent_id(caller_key.as_deref(), ordinal);
            let key = row_key(&self.artifact, &collection, &row_id);
            let before: Option<AppRow> = self.lookup(&key)?;
            if before.as_ref().is_some_and(|r| !self.admits(&r.audience)) {
                return Err(hidden().into());
            }
            let audience = audience
                .or_else(|| before.as_ref().map(|r| r.audience.clone()))
                .unwrap_or_else(|| self.bind(&decl.default_audience));
            if let RowAudience::WriterOnly { writer } = audience
                && writer != self.cx.actor.id
            {
                return Err(hidden().into());
            }
            let current = before.as_ref().map_or(0, |r| r.rev);
            let after = AppRow {
                collection,
                row_id,
                rev: current.checked_add(1).ok_or_else(conflict)?,
                intent_id,
                audience,
                state,
                read_sources: sources.to_vec(),
            };
            self.check_sources(&key, &after)?;
            let intent_key = self.key(kinds::INTENT, intent_id.as_bytes());
            if let Some(intent) = self.lookup::<Intent>(&intent_key)? {
                if intent.request != request || intent.actor != self.cx.actor.id {
                    return Err(conflict().into());
                }
                results.push(intent.applied);
                continue;
            }
            if expect_rev.is_some_and(|expected| expected != current)
                || (after.state == RowState::Deleted
                    && before.as_ref().is_none_or(|r| r.state == RowState::Deleted))
            {
                return Err(conflict().into());
            }
            results.push(self.record(decl, key, before, after, request)?);
        }
        Ok(results)
    }

    fn record(
        &mut self,
        decl: &CollectionDecl,
        key: RowKey,
        before: Option<AppRow>,
        after: AppRow,
        request: Id,
    ) -> Work<Applied> {
        let applied = Applied {
            intent_id: after.intent_id,
            rev: after.rev,
            key: key.clone(),
        };
        let mut history_sources = after.read_sources.clone();
        let new = after.slots(&self.artifact, decl)?;
        if let Some(prior) = &before {
            if let RowState::Live { doc_json } = &prior.state {
                self.charge(doc_json.len() as u64)?;
            }
            history_sources.extend_from_slice(&prior.read_sources);
            for old in prior.slots(&self.artifact, decl)?.difference(&new) {
                if self
                    .lookup::<Slot>(old)?
                    .is_some_and(|s| s.key == key && s.points_to(prior))
                {
                    self.slot(old.clone(), &applied, false, &history_sources)?;
                }
            }
        }
        for slot in new {
            if slot.table == kinds::UNIQUE
                && let Some(held) = self.lookup::<Slot>(&slot)?
                && held.active
                && held.key != key
            {
                return Err(
                    Refusal::new(words::UNIQUE_CONFLICT, "unique value already in use").into(),
                );
            }
            self.slot(slot, &applied, true, &after.read_sources)?;
        }
        self.stage(key, &after, &after.read_sources)?;
        let intent = Intent {
            actor: self.cx.actor.id,
            request,
            applied: applied.clone(),
        };
        self.stage(
            self.key(kinds::INTENT, after.intent_id.as_bytes()),
            &intent,
            &history_sources,
        )?;
        self.stage(
            self.key(kinds::CHANGE, after.intent_id.as_bytes()),
            &Change { before },
            &history_sources,
        )?;
        Ok(applied)
    }

    fn slot(
        &mut self,
        key: RowKey,
        change: &Applied,
        active: bool,
        sources: &[RowKey],
    ) -> Work<()> {
        let slot = Slot {
            key: change.key.clone(),
            rev: change.rev,
            intent_id: change.intent_id,
            active,
        };
        self.stage(key, &slot, sources)
    }

    pub fn undo(&mut self, args: IntentUndo) -> Work<Vec<Applied>> {
        let id = args.intent_id.as_bytes();
        let intent: Intent = self
            .lookup(&self.key(kinds::INTENT, id))?
            .ok_or_else(undo_conflict)?;
        if intent.actor != self.cx.actor.id && !self.owner {
            return Err(hidden().into());
        }
        let key = intent.applied.key;
        let current: AppRow = self.lookup(&key)?.ok_or_else(undo_conflict)?;
        if current.rev != intent.applied.rev || current.intent_id != args.intent_id {
            return Err(undo_conflict().into());
        }
        let change: Change = self
            .lookup(&self.key(kinds::CHANGE, id))?
            .ok_or_else(undo_conflict)?;
        let mut restored = change.before.unwrap_or_else(|| AppRow {
            state: RowState::Deleted,
            ..current.clone()
        });
        if !self.admits(&current.audience) || !self.admits(&restored.audience) {
            return Err(hidden().into());
        }
        restored.rev = current.rev.checked_add(1).ok_or_else(undo_conflict)?;
        restored.intent_id = self.intent_id(None, 0);
        self.check_sources(&key, &restored)?;
        let schema = self.schema()?.ok_or_else(invalid)?;
        let decl = schema.get(&restored.collection).ok_or_else(invalid)?;
        let request = Id::of_named(&REQUEST, &[id]);
        Ok(vec![self.record(
            decl,
            key,
            Some(current),
            restored,
            request,
        )?])
    }
}
