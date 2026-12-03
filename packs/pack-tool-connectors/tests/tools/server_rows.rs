//! The rows of a server as its life moves them: a server switched off sends nothing that was already journalled,
//! and a row is changed at the place it was registered at, whoever changes it from a containing place.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{Row, RowKey};
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{kinds, verbs, words};

fn rows_of(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, Row)> {
    vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).collect()
}

/// A server that is disabled or removed sends nothing: the switch puts every tool row of the server again in the
/// same batch, so the version a journalled write was bound to (`BoundEnvelope::of_row`, the tool row as the call
/// read it) is not the version at the send, and the Gate's fence refuses it (`gate.envelope_changed`) before
/// anything leaves. The dispatch itself is not reached here: the pack journals no write yet (every write is refused
/// naming the brief's G19, its outcome cannot be taken); what this door proves is the change of every bound version.
#[test]
fn a_server_that_is_disabled_or_removed_changes_the_version_of_every_tool_row_a_journalled_write_was_bound_to() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ, DELETE]);
    for verb in [verbs::DISABLE, verbs::REMOVE] {
        let before = rows_of(&mut vault, &kinds::TOOL);
        assert_eq!(before.len(), 2);
        vault.reopen();
        let _: ServerAnswer = vault.owner(verb.clone(), &ServerRef { server }, home());
        let after = rows_of(&mut vault, &kinds::TOOL);
        assert_eq!(after.len(), 2, "{verb}: the rows stay for the record");
        for ((key, was), (key_after, now)) in before.iter().zip(&after) {
            assert_eq!(key, key_after);
            assert_ne!(was.version(), now.version(), "{verb}: a write bound to the tool row as it stood is fenced");
            assert_eq!(was.body, now.body, "{verb}: the tool row's content is unchanged");
        }
        vault.reopen();
        let delete = tool(&mut vault, server, "delete_note");
        let refusal = refused(vault.owner_answer(verbs::CALL_DESTRUCTIVE, &call_args(server, &delete, true), home()));
        assert_eq!(refusal.word, pack_tool_connectors::words::NOT_ADMITTED, "{verb}: {refusal:?}");
    }
    assert!(service.seen().is_empty(), "nothing reached the server");
}

/// A row is changed at the place it was registered at: the Owner admits, attests and disables, from the world
/// that contains the project, a server registered in the project; every row of it stays at the project, and a
/// caller at the project still reads the server and its tools.
#[test]
fn a_change_from_a_containing_place_keeps_every_row_of_the_server_at_the_place_it_was_registered_at() {
    let service = server();
    let mut vault = open(&service);
    let project = vault.start_project("a project", home().world);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &register_args("notes", &[READ, DELETE]), project);
    let server = registered.server;
    accept_and_admit(&mut vault, server, registered.slate_waiting.expect("a slate waits"));
    let _: ServerAnswer = vault.owner(verbs::ATTEST, &AttestArgs { server, declaration_hash: registered.declaration_hash }, home());
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    for kind in [kinds::SERVER, kinds::TOOL, kinds::QUALIFICATION] {
        let rows = rows_of(&mut vault, &kind);
        assert!(!rows.is_empty(), "{kind}");
        assert!(rows.iter().all(|(_, row)| row.place == project), "{kind}: every row stays at the project");
    }
    vault.reopen();
    let seen: Catalog = vault.owner(verbs::CATALOG, &CatalogArgs { server: Some(server) }, project);
    assert_eq!((seen.servers.len(), seen.tools.len()), (1, 2), "the project's caller still reads its server");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

/// An explicit destructive call is refused by the pack before it is journalled (`tools.outcome_not_taken`, naming
/// the brief's G19: no outcome entry can take what became of it); ticks after the refusal send nothing and the
/// server saw nothing. What this door proves is the refusal: the declaration's test
/// (`a_write_or_destructive_call_that_may_have_left_is_never_sent_again_and_a_read_may_be`) only pins that the
/// declaration names the exit's effect as never sent again; no write is journalled, so the rule itself is proved
/// nowhere yet. Sentence 1 is NOT PASSED with G19.
#[test]
fn an_explicit_destructive_call_is_refused_naming_g19_before_it_is_journalled_and_nothing_leaves() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ, DELETE]);
    assert!(pack_tool_connectors::declaration().never_sent_again.contains(&(pack_tool_connectors::ports::EXIT, pack_tool_connectors::ports::EXIT_EFFECT)), "the declaration in force names the exit's effect");
    let delete = tool(&mut vault, server, "delete_note");
    let explicit = vault.owner_answer(verbs::CALL_DESTRUCTIVE, &call_args(server, &delete, true), home());
    let stopped = match explicit {
        core_gate::types::CallAnswer::Refused { refusal, .. } => vec![refusal],
        core_gate::types::CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
        other => panic!("the delete does not go through: {other:?}"),
    };
    assert_eq!(stopped.first().map(|r| r.word.clone()), Some(pack_tool_connectors::words::OUTCOME_NOT_TAKEN), "{stopped:?}");
    assert!(stopped[0].why.contains("G19"), "the refusal says what it waits for: {stopped:?}");
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "no ask is left open after the stop");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

const STEER: Op = Op("list_notes", "get", HIDDEN);

/// A server switched off is listed and lifted no more (as it is admitted no more): the refresh and the Owner's lift
/// of a flagged tool are refused, and no text of the tool is published by either.
#[test]
fn a_switched_off_server_is_neither_listed_again_nor_lifted() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ, STEER]);
    let flagged = tool(&mut vault, server, "list_notes");
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    let refresh = refused(vault.owner_answer(verbs::REFRESH, &RefreshArgs { server, document: document(&[READ, STEER]) }, home()));
    assert_eq!(refresh.word, words::NOT_ADMITTED, "{refresh:?}");
    let lift = refused(vault.owner_answer(verbs::ADMIT_FLAGGED, &AdmitFlaggedArgs { server, tool: "list_notes".into(), hash: flagged.hash }, home()));
    assert_eq!(lift.word, words::NOT_ADMITTED, "{lift:?}");
    assert_eq!(tool(&mut vault, server, "list_notes").state, ToolState::Flagged);
}

/// Old pull request 8893 at a refresh as at a registration: a listing whose every tool trips is refused whole and
/// the tools in force stay as they were.
#[test]
fn a_refresh_whose_every_tool_trips_is_refused_whole() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ]);
    let before = tool(&mut vault, server, "read_note");
    let refusal = refused(vault.owner_answer(verbs::REFRESH, &RefreshArgs { server, document: document(&[STEER]) }, home()));
    assert_eq!(refusal.word, words::LISTING_REFUSED, "{refusal:?}");
    assert_eq!(tool(&mut vault, server, "read_note"), before, "the tool in force is unchanged");
}

/// Sentence 6 at two sibling places of ONE world: a member of the second project reads nothing of a server
/// registered in the first, at her own place, and holds no power at the first.
#[test]
fn a_member_of_a_sibling_project_reads_nothing_of_a_server_registered_in_the_other() {
    let service = server();
    let mut vault = open(&service);
    let first = vault.start_project("first", home().world);
    let second = vault.start_project("second", home().world);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &register_args("notes", &[READ]), first);
    let member = vault.let_in("member", Some(second));
    let every = CatalogArgs { server: None };
    let own: Catalog = decode(&done(vault.call_as(&member.key, verbs::CATALOG, &every, second), &verbs::CATALOG).0);
    assert_eq!(own, Catalog { servers: Vec::new(), tools: Vec::new() }, "at the sibling place the catalog shows nothing of the server");
    let by_id = refused(vault.call_as(&member.key, verbs::DESCRIBE, &ToolRef { server: registered.server, tool: "read_note".into() }, second));
    assert_eq!(by_id.word, words::NO_SUCH_SERVER, "{by_id:?}");
    let there = refused(vault.call_as(&member.key, verbs::CATALOG, &every, first));
    assert_eq!(there.word, core_grant::words::MISSING_POWER, "{there:?}");
}
