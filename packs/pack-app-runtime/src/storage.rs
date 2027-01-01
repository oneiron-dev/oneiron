//! Framed key parts keep artifact, collection and value boundaries unambiguous.
//! The only data kept between calls is in the Gate's Store.

use crate::body::{Act, Work, hidden, invalid};
use crate::kinds;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::WriteContext;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

pub(crate) const KEY: Name = Name::new("app.key");

pub(crate) fn prefix(artifact: &RowKey, collection: &str, field: &str) -> Vec<u8> {
    let scope = Id::of_named(
        &KEY,
        &[
            artifact.table.as_str().as_bytes(),
            &artifact.key,
            collection.as_bytes(),
            field.as_bytes(),
        ],
    );
    [artifact.key.as_slice(), b"/", scope.as_bytes(), b"/"].concat()
}

pub(crate) fn append_part(key: &mut Vec<u8>, value: &str) {
    key.extend_from_slice(Id::of_named(&KEY, &[value.as_bytes()]).as_bytes());
}

pub fn row_key(artifact: &RowKey, collection: &str, row_id: &str) -> RowKey {
    let mut key = prefix(artifact, collection, "");
    append_part(&mut key, row_id);
    RowKey::new(kinds::ROW, key)
}

pub(crate) fn read<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| invalid())
}

impl Act<'_> {
    pub fn key(&self, table: Name, tail: &[u8]) -> RowKey {
        let mut key = prefix(&self.artifact, "", "");
        key.extend(tail);
        RowKey::new(table, key)
    }

    /// Later operations in a batch see earlier puts, releases and idempotency keys.
    pub fn lookup<T: Serialize + DeserializeOwned>(
        &self,
        key: &RowKey,
    ) -> Result<Option<T>, Refusal> {
        if let Some((draft, _)) = self.pending.get(key) {
            return form::decode(&draft.body).map(Some).map_err(|_| invalid());
        }
        self.view
            .get(key)
            .filter(|r| r.place == self.place)
            .as_ref()
            .map(read)
            .transpose()
    }

    pub fn stage<T: Serialize>(&mut self, key: RowKey, value: &T, sources: &[RowKey]) -> Work<()> {
        let draft = Draft::in_form(key.clone(), key.table.clone(), self.place, value)
            .map_err(|_| invalid())?;
        // A small input can fan out across many slots and source lists.
        let lineage_bytes: usize = sources
            .iter()
            .map(|s| s.key.len() + s.table.as_str().len())
            .sum();
        self.charge((draft.body.len() + key.key.len() + lineage_bytes) as u64)?;
        let mut from = Vec::with_capacity(sources.len() + 1);
        from.push(self.artifact.clone());
        from.extend_from_slice(sources);
        self.pending.insert(key, (draft, from));
        Ok(())
    }

    /// Memory pins the versions of each destination and its lineage. Pin the
    /// source readings too: a concurrent source change invalidates the whole plan.
    pub fn finish(&mut self) -> Result<Batch, Refusal> {
        let memory = self.core.memory();
        let writer = WriteContext {
            writer: memory.writer().ok_or_else(hidden)?,
            at: self.cx.at,
        };
        let mut seen = BTreeSet::new();
        let mut batch = std::mem::take(&mut self.batch);
        for (draft, sources) in std::mem::take(&mut self.pending).into_values() {
            let kind = self
                .body
                .0
                .kinds
                .iter()
                .find(|k| k.name == draft.kind)
                .ok_or_else(invalid)?;
            for key in &sources {
                if seen.insert(key.clone()) {
                    let source = self.view.get(key).ok_or_else(hidden)?;
                    batch = batch.expect(key.clone(), Expected::Version(source.version()));
                }
            }
            // Reads name standing rows, never an uncommitted draft. This Memory
            // move also accepts our own plain table as a source.
            batch = batch.and(memory.put_table_row_in_batch(
                self.view,
                kind,
                &writer,
                draft,
                &sources,
                &Batch::new(),
            )?);
        }
        Ok(batch)
    }
}
