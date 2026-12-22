//! The sentences of the gate (the brief's section 6) that can pass on the core as it is, one test each, named as
//! the sentence. The others are NOT PASSED in `NOTES.md`, each with the need or the pack it waits for.

use core_pack_api::decls::setting::Value;

/// `train.sources.others` with one source family switched on: the family whose root is `root`.
fn others_on(root: &core_pack_api::rows::store::RowKey) -> Value {
    Value::List(vec![Value::Text(pack_model_training::pure::source_id(root))])
}
