//! Bounded range walks. Neither an index entry nor a stream position is
//! permission to read the value it names.

use crate::body::{Act, Work, invalid};
use crate::collections::Slot;
use crate::forms::*;
use crate::kinds;
use crate::storage::{append_part, prefix, read, row_key};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Row, RowKey};

impl Act<'_> {
    fn visible(&self, row: AppRow) -> Option<AppRow> {
        (row.state != RowState::Deleted && self.admits(&row.audience)).then_some(row)
    }

    pub fn get(&mut self, args: RowGet) -> Work<Option<AppRow>> {
        let key = row_key(&self.artifact, &args.collection, &args.row_id);
        Ok(self.lookup(&key)?.and_then(|r| self.visible(r)))
    }

    fn hit(&self, entry: Row) -> Result<Option<AppRow>, Refusal> {
        if entry.kind == kinds::ROW {
            return Ok(self.visible(read(&entry)?));
        }
        let slot: Slot = read(&entry)?;
        if !slot.active {
            return Ok(None);
        }
        let Some(row) = self.lookup::<AppRow>(&slot.key)? else {
            return Ok(None);
        };
        if !slot.points_to(&row) {
            return Ok(None);
        }
        Ok(self.visible(row))
    }

    pub fn query(&mut self, args: RowQuery) -> Work<Vec<AppRow>> {
        let schema = self.schema()?.ok_or_else(invalid)?;
        let decl = schema.get(&args.collection).ok_or_else(invalid)?;
        let field = args.index.as_deref().unwrap_or("");
        let mut scope = prefix(&self.artifact, &args.collection, field);
        let table = match &args.index {
            None if args.eq_value.is_none() => kinds::ROW,
            Some(name) if decl.indexed.contains(name) => kinds::IDX,
            Some(name) if decl.unique.contains(name) => kinds::UNIQUE,
            _ => return Err(invalid().into()),
        };
        if let Some(value) = args.eq_value {
            append_part(&mut scope, &decl.fields[field].equality(&value)?);
        }
        self.walk(
            table,
            scope,
            args.resume_cursor.unwrap_or_default(),
            args.limit,
            Self::hit,
        )
    }

    /// Bound materialization even when no limit was supplied. One more candidate
    /// distinguishes exact exhaustion of a range from a pause with work left.
    fn walk<T>(
        &mut self,
        table: Name,
        scope: Vec<u8>,
        cursor: Vec<u8>,
        limit: Option<u32>,
        select: impl Fn(&Self, Row) -> Result<Option<T>, Refusal>,
    ) -> Work<Vec<T>> {
        let mut end = scope.clone();
        while end.last() == Some(&u8::MAX) {
            end.pop();
        }
        *end.last_mut().ok_or_else(invalid)? += 1;
        let prefix_len = scope.len();
        let mut from = scope;
        if !cursor.is_empty() {
            from.extend(cursor);
            from.push(0);
        }
        let mut out = Vec::new();
        let limit = limit.map_or(usize::MAX, |l| l as usize);
        while out.len() < limit {
            let count = (self.remaining.min(63) as usize + 1).min(limit - out.len());
            let page = self.view.scan_range(&table, &from, Some(&end), count);
            let last = page.len() < count;
            for (key, row) in page {
                if self.remaining == 0 {
                    // The range starts at the bare prefix or just after the last
                    // scanned key. Only the latter carries an extra zero byte.
                    let mut cursor = from.split_off(prefix_len);
                    cursor.pop();
                    self.pause(cursor);
                    return Ok(out);
                }
                self.charge(1)?;
                from = key;
                from.push(0);
                if row.place == self.place
                    && let Some(value) = select(self, row)?
                {
                    out.push(value);
                }
            }
            if last {
                break;
            }
        }
        Ok(out)
    }

    pub fn push(&mut self, args: StreamPush) -> Work<u64> {
        if args.stream.is_empty() || args.items_json.is_empty() {
            return Err(invalid().into());
        }
        let scope = prefix(&self.artifact, &args.stream, "");
        let head = RowKey::new(kinds::STREAM, scope.clone());
        let mut seq = self.lookup::<u64>(&head)?.unwrap_or(0);
        let schema = self.schema()?.unwrap_or_default();
        let audience = schema
            .get(&args.stream)
            .map_or(RowAudience::ArtifactViewers, |decl| {
                self.bind(&decl.default_audience)
            });
        for item_json in args.items_json {
            serde_json::from_str::<serde_json::Value>(&item_json).map_err(|_| invalid())?;
            seq = seq.checked_add(1).ok_or_else(invalid)?;
            let mut key = scope.clone();
            key.extend(seq.to_be_bytes());
            let item = StreamItem {
                seq,
                item_json,
                audience: audience.clone(),
            };
            self.stage(RowKey::new(kinds::STREAM, key), &item, &[])?;
        }
        self.stage(head, &seq, &[])?;
        Ok(seq)
    }

    pub fn read_stream(&mut self, args: StreamRead) -> Work<Vec<StreamItem>> {
        if args.stream.is_empty() {
            return Err(invalid().into());
        }
        let scope = prefix(&self.artifact, &args.stream, "");
        let after = args.after_seq.unwrap_or(0).to_be_bytes().to_vec();
        self.walk(kinds::STREAM, scope, after, args.limit, |act, stored| {
            let item: StreamItem = read(&stored)?;
            Ok(act.admits(&item.audience).then_some(item))
        })
    }
}
