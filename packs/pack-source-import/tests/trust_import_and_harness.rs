//! The Setting `import.source.level` at the row of an attached source: each attachment has a level of its own, the
//! feed of a harness is one attachment whatever its logs say, and a landed document leads by its stored lineage to
//! the attachment whose level is read for it. Every session here is made by the test: no installed harness is read.

#[allow(dead_code)]
#[path = "real_vault/fixtures.rs"]
mod fixtures;

use core_gate::core_body::part_a::setting::{READ_AT_ROW, RowSlot, ValueInForce};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Row, RowKey};
use fixtures::{documents_of, home};
use pack_source_import::forms::{SourceNamed, SourceState, SourceStated};
use pack_source_import::{kinds, verbs};
use proofs_host::Vault;
use std::collections::BTreeMap;

const LEVEL: Name = Name::new("import.source.level");

fn standard() -> Value {
    Value::Name(Name::new("standard"))
}

fn trusted() -> Value {
    Value::Name(Name::new("trusted"))
}

/// One harness's session log as its hook hands it in (the Cursor form): one line for each `(role, words)`.
fn session(lines: &[(&str, &str)]) -> Vec<u8> {
    let line = |(role, words): &(&str, &str)| {
        let content = serde_json::json!([{"type": "text", "text": words}]);
        serde_json::json!({"role": role, "message": {"content": content}}).to_string()
    };
    let lines: Vec<String> = lines.iter().map(line).collect();
    lines.join("\n").into_bytes()
}

/// The slot of the level at the row of `source`, of no person.
fn slot(source: Id) -> RowSlot {
    RowSlot {
        key: LEVEL,
        kind: kinds::SOURCE,
        row: RowKey::by_id(kinds::SOURCE, source),
        person: None,
    }
}

fn level(vault: &mut Vault, source: Id) -> Value {
    let read: ValueInForce = vault.owner(READ_AT_ROW, &slot(source), home());
    read.value
}

fn detach(vault: &mut Vault, source: Id) {
    let stated: SourceStated = vault.owner(verbs::SOURCE_DETACH, &SourceNamed { source }, home());
    assert_eq!(stated.state, SourceState::Detached);
}

/// Every row as it is stored; the vault is closed for the read and opened again.
fn stored(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = vault.stored_rows().into_iter().collect();
    vault.reopen();
    rows
}

/// The one document that the batch of a run landed.
fn landed(vault: &mut Vault, batch: Id) -> Id {
    let documents = documents_of(vault, batch);
    assert_eq!(documents.len(), 1, "{documents:?}");
    documents[0]
}
