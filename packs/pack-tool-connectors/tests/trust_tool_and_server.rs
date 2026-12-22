//! Source trust is a Setting at a real tool or server row, never authority to call one.

#[path = "tools/harness.rs"]
mod harness;

use core_gate::core_body::part_a::setting::{
    CLEAR_AT_ROW, READ_AT_ROW, RowSlot, RowSlotValue, SET_AT_ROW, ValueInForce,
};
use core_memory::lineage::{SourceMark, lineage_of};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{
    CompareRule, PlaceKind, SetBy, SettingPlace, Source, Sync, Value, ValueType,
};
use core_pack_api::rows::store::{RowKey, View};
use harness::{
    DELETE, HIDDEN, Op, READ, accept_and_admit, call_args, decode, document, done, home,
    in_force_from, refused, register, tool,
};
use pack_tool_connectors::forms::{AdmitArgs, RefreshArgs, ServerAnswer, ServerRef, ToolState};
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
fn source_level_is_normal_and_local_to_tool_and_server_rows() {
    let decl = declaration();
    core_pack::validate(&decl).expect("valid tools declaration");
    let key = decl
        .keys
        .iter()
        .find(|k| k.name == Name::new("tools.source.level"))
        .unwrap();
    assert_eq!(key.name, keys::SOURCE_LEVEL);
    assert_eq!(key.value_type, ValueType::Name);
    assert_eq!(key.default, STANDARD);
    assert_eq!(key.rule, CompareRule::NotComparable);
    assert_eq!(key.sync, Sync::Install);
    assert_eq!(key.set_by, SetBy::Normal);
    assert!(key.admits(PlaceKind::Row));
    assert_eq!(key.places, [PlaceKind::Row]);
    assert_eq!(key.row_kinds, [kinds::TOOL, kinds::SERVER]);
}

#[test]
fn two_tools_and_their_server_have_independent_slots() {
    let mut vault = fresh();
    let listing = register(&mut vault, "notes", &[READ, DELETE]);
    assert_eq!(listing.staged, 2);
    let server = listing.server;
    let first = slot(kinds::TOOL, tool_key(server, READ.0));
    let sibling = slot(kinds::TOOL, tool_key(server, DELETE.0));
    let host = slot(kinds::SERVER, server_key(server));
    assert_eq!(parent(&mut vault, &first.row), host.row);
    assert_eq!(parent(&mut vault, &sibling.row), host.row);
    assert_eq!(read(&mut vault, &first).value, STANDARD);
    set(&mut vault, &first, TRUSTED);
    assert_eq!(read(&mut vault, &first).value, TRUSTED);
    assert_eq!(read(&mut vault, &sibling).value, STANDARD);
    assert_eq!(read(&mut vault, &host).value, STANDARD);

    set(&mut vault, &host, TRUSTED);
    assert_eq!(read(&mut vault, &host).value, TRUSTED);
    assert_eq!(read(&mut vault, &sibling).value, STANDARD);
    set(&mut vault, &first, STANDARD);
    let explicit = read(&mut vault, &first);
    assert_eq!(explicit.value, STANDARD);
    assert!(matches!(explicit.source, Source::Row(SettingPlace::Row(_))));
    assert_eq!(read(&mut vault, &host).value, TRUSTED);
    done(
        vault.owner_answer(CLEAR_AT_ROW, &first, home()),
        &CLEAR_AT_ROW,
    );
    let raw = read(&mut vault, &first);
    assert_eq!(raw.value, STANDARD);
    assert_eq!(raw.source, Source::Default);
    let inherited_from = slot(kinds::SERVER, parent(&mut vault, &first.row));
    assert_eq!(read(&mut vault, &inherited_from).value, TRUSTED);
}

#[test]
fn the_edge_survives_admission_refresh_and_switch_off() {
    let mut vault = fresh();
    let listing = register(&mut vault, "notes", &[READ, DELETE]);
    let server = listing.server;
    let first = slot(kinds::TOOL, tool_key(server, READ.0));
    set(&mut vault, &first, TRUSTED);
    accept_and_admit(&mut vault, server, listing.slate_waiting.unwrap());
    assert_eq!(parent(&mut vault, &first.row), server_key(server));

    let new = Op("list_notes", "get", "Lists notes.");
    let added = tool_key(server, new.0);
    let args = RefreshArgs {
        server,
        document: document(&[READ, new]),
    };
    let refreshed: ServerAnswer = vault.owner(verbs::REFRESH, &args, home());
    assert_eq!(refreshed.dropped, 1);
    for key in [&first.row, &added, &tool_key(server, DELETE.0)] {
        assert_eq!(parent(&mut vault, key), server_key(server));
    }
    assert_eq!(read(&mut vault, &first).value, TRUSTED);
    assert_eq!(read(&mut vault, &slot(kinds::TOOL, added)).value, STANDARD);
    for verb in [verbs::DISABLE, verbs::REMOVE] {
        let _: ServerAnswer = vault.owner(verb, &ServerRef { server }, home());
        assert_eq!(parent(&mut vault, &first.row), server_key(server));
    }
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

#[test]
fn trusting_the_source_does_not_lift_the_screen_or_authorize_a_send() {
    let mut vault = fresh();
    // A POST defaults to Destructive. A non-destructive outward write is called as Send.
    let description = |text| {
        let bytes = document(&[READ, Op("share_note", "post", text)]);
        let mut api: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        api["paths"]["/share_note/{id}"]["post"]["x-oneiron-destructive"] = false.into();
        serde_json::to_vec(&api).unwrap()
    };
    let server = in_force_from(&mut vault, "notes", description("Shares one note."));
    let share = tool(&mut vault, server, "share_note");
    assert!(share.sends_outward);
    set(
        &mut vault,
        &slot(kinds::SERVER, server_key(server)),
        TRUSTED,
    );
    set(
        &mut vault,
        &slot(kinds::TOOL, tool_key(server, &share.name)),
        TRUSTED,
    );
    let call = call_args(server, &share, true);
    let wrong = refused(vault.owner_answer(verbs::CALL_READ, &call, home()));
    assert_eq!(wrong.word, words::WRONG_CLASS);
    assert!(wrong.why.contains(verbs::CALL_SEND.as_str()));
    let send = refused(vault.owner_answer(verbs::CALL_SEND, &call, home()));
    assert_eq!(send.word, words::OUTCOME_NOT_TAKEN);

    let args = RefreshArgs {
        server,
        document: description(HIDDEN),
    };
    let refreshed: ServerAnswer = vault.owner(verbs::REFRESH, &args, home());
    assert_eq!(refreshed.flagged, 1);
    let flagged = tool(&mut vault, server, &share.name);
    assert_eq!(flagged.state, ToolState::Flagged);
    assert!(flagged.description.is_empty());
    let blocked = refused(vault.owner_answer(verbs::CALL_SEND, &call, home()));
    assert_eq!(blocked.word, words::NOT_ADMITTED);
}
