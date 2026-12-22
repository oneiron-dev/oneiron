//! Source trust is a Setting at a real tool or server row, never authority to call one.

#[path = "tools/harness.rs"]
mod harness;

use core_gate::core_body::part_a::setting::{
    READ_AT_ROW, RowSlot, RowSlotValue, SET_AT_ROW, ValueInForce,
};
use core_memory::lineage::{SourceMark, lineage_of};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{RowKey, View};
use harness::{DELETE, READ, decode, done, home, refused, register};
use pack_tool_connectors::forms::AdmitArgs;
use pack_tool_connectors::{body, declaration, keys, kinds, server_key, tool_key, verbs, words};
use proofs_host::{Build, Vault};

const STANDARD: Value = Value::Name(Name::new("standard"));
const TRUSTED: Value = Value::Name(Name::new("trusted"));

// The description is local. Build's default network reaches nothing.
fn fresh() -> Vault {
    let build = Build::default()
        .with_pack(pack_grant_slate::declaration(), pack_grant_slate::body())
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_grant_slate::declaration());
    vault.install(&declaration());
    vault
}

fn slot(kind: Name, row: RowKey) -> RowSlot {
    RowSlot {
        key: keys::SOURCE_LEVEL,
        kind,
        row,
        person: None,
    }
}

fn read(vault: &mut Vault, at: &RowSlot) -> ValueInForce {
    decode(&done(vault.owner_answer(READ_AT_ROW, at, home()), &READ_AT_ROW).0)
}

fn set(vault: &mut Vault, at: &RowSlot, value: Value) {
    let args = RowSlotValue {
        at: at.clone(),
        value,
    };
    done(vault.owner_answer(SET_AT_ROW, &args, home()), &SET_AT_ROW);
}

// Start with just the tool key. Neither display text nor an attestation identifies its server.
fn parent(vault: &mut Vault, tool: &RowKey) -> RowKey {
    let view = vault.host().gate().store_snapshot();
    let row = view.get(tool).expect("registered tool");
    let evidence = lineage_of(&view, tool).expect("checked tool lineage");
    assert_eq!(evidence.sealed, None);
    assert_eq!(evidence.written_from.len(), 1);
    let source = evidence.written_from.into_iter().next().unwrap();
    assert_eq!(view.get(&source).unwrap().kind, kinds::SERVER);
    assert!(matches!(
        evidence.sources.get(&source),
        Some(SourceMark::Seen { place, written, .. })
            if *place == row.place && *written == row.stamp.when
    ));
    source
}

#[test]
fn same_name_and_a_foreign_slate_cannot_substitute_a_trusted_parent() {
    let mut vault = fresh();
    let other = register(&mut vault, "other", &[READ, DELETE]);
    let host = slot(kinds::SERVER, server_key(other.server));
    set(&mut vault, &host, TRUSTED);
    let trusted = slot(kinds::TOOL, tool_key(other.server, READ.0));
    set(&mut vault, &trusted, TRUSTED);
    let listing = register(&mut vault, "notes", &[READ, DELETE]);
    let server = listing.server;
    let local = slot(kinds::TOOL, tool_key(server, READ.0));
    assert_ne!(trusted.row, local.row);
    let forged = AdmitArgs {
        server,
        slate: other.slate_waiting.unwrap(),
    };
    let failure = refused(vault.owner_answer(verbs::ADMIT, &forged, home()));
    assert_eq!(failure.word, words::SLATE_NOT_ACCEPTED);
    assert_eq!(read(&mut vault, &local).value, STANDARD);
    assert_eq!(parent(&mut vault, &trusted.row), host.row);
    assert_eq!(parent(&mut vault, &local.row), server_key(server));
    let wrong_kind = slot(kinds::SERVER, local.row);
    let failure = refused(vault.owner_answer(READ_AT_ROW, &wrong_kind, home()));
    assert_eq!(failure.word, core_setting::words::NO_ROW_THERE);
}
