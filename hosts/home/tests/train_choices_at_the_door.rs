//! The choices of `train.prepare` in a JSON call at the program's door: fields of the one object that holds the rows.
//! A call that names none of them is in `linked_training_tools.rs`.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use pack_model_training::forms::Prepared;
use proofs_host::program::{Home, read};
use serde_json::json;

#[test]
fn train_choices_at_the_door() {
    let home = Home::with(&["train"]);
    let [one, two, three] = ["one", "two", "three"].map(|text| {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        home.owner(PUT_RECORD.as_str(), json!(record))
    });
    let cut = json!({
        "seat": {"Role": {"role": "chat"}},
        "rows": [one, two, one, three],
        "held_out_permille": 0,
        "content": "Fields",
        "order": "Input",
        "repeats": "Kept",
        "holdout": {"Indices": [3]},
    });
    let cut: Prepared = read(&home.owner("train.prepare", cut));
    let part = |words: &[&str]| {
        let line = |text: &&str| format!("{{\"text\":\"{text}\",\"fields\":{{}}}}\n");
        BlobHash::of(words.iter().map(line).collect::<String>().as_bytes())
    };
    assert_eq!(cut.training.hash, part(&["one", "two", "one"]));
    assert_eq!(cut.held_out.hash, part(&["three"]));
}
