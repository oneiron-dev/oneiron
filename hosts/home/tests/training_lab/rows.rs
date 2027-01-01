use core_gate::core_body::part_a::memory::PutRecordInput;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::rows::{memory::Source, scope::level};
use serde_json::{Value, json};

pub(super) fn private(text: impl Into<String>, source: Source) -> Value {
    json!(PutRecordInput {
        kind: KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source,
        level: level::PRIVATE,
        written_from: vec![],
        origin: vec![],
        occurred: None,
    })
}
