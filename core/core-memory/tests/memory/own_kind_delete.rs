//! A person's act of a pack takes away a row of that pack's own kind that another writer put (needs
//! SHARE-PIECE-PURGE, CAL-N3, CE1-N2): `delete_of_own_kind` answers Memory's delete as one batch the body joins to
//! its own, whoever wrote the row, and one word for a row of another kind or one its reader is not shown.

use super::body_moves::{Vault, whole};
use core_memory::*;
use core_rows::store::{KindDecl, RowKey};
use std::collections::BTreeMap;

fn put(v: &mut Vault, kind: &KindDecl, cx: &WriteContext, origin: &str) -> RowKey {
    let new = NewRecord {
        place: whole(),
        text: "a piece of the batch".into(),
        fields: BTreeMap::new(),
        source: Source::Observed,
        level: 0,
        written_from: vec![],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&v.view(), kind, cx, new).expect("the record is put");
    v.apply(cx, batch);
    record_key(rid)
}
