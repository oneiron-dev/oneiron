//! Need HEALTH-PUT-AGAIN: a plain row written AGAIN by an act that is not shown every source of its old lineage. Such
//! a source stays on the row, so its erase still takes the row, and the batch the body is answered with holds no byte
//! of it that the act did not read itself. A body shown every source replaces them, as `put_again_sources` proves.

use super::body_moves::{Vault, card_kind, human, whole};
use core_memory::*;
use core_rows::store::{Batch, Draft, RowKey, Want};

fn card(at: u64) -> Draft {
    Draft::of(RowKey::new(card_kind().table, b"a summary".to_vec()), card_kind().name, whole(), &format!("numbers at {at}"))
}
fn put(v: &Vault, at: u64, shown: &dyn Fn(&RowKey) -> bool, from: &[RowKey]) -> Result<Batch, core_base::register::Refusal> {
    let view = v.view();
    put_table_row(&view, SideRows(&view), shown, &card_kind(), &human(at), card(at), from)
}
/// Whether any step of the batch names `key`: at it, or with its bytes inside a row's body.
fn names(batch: &Batch, key: &RowKey) -> bool {
    batch.wants.iter().any(|want| match want {
        Want::Put(d) => d.key == *key || d.body.windows(key.key.len()).any(|bytes| bytes == key.key.as_slice()),
        Want::Delete(k) => k == key,
        Want::Owe { .. } => false,
    })
}
