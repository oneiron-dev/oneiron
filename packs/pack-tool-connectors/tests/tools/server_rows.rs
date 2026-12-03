//! The rows of a server as its life moves them: a server switched off sends nothing that was already journalled,
//! and a row is changed at the place it was registered at, whoever changes it from a containing place.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{Row, RowKey};
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{kinds, verbs};

fn rows_of(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, Row)> {
    vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).collect()
}

/// A server that is disabled or removed sends nothing: the switch puts every tool row of the server again in the
/// same batch, so the version a journalled write was bound to (`BoundEnvelope::of_row`, the tool row as the call
/// read it) is not the version at the send, and the Gate's fence refuses it (`gate.envelope_changed`) before
/// anything leaves. The dispatch itself is not reached here: no write leaves today without a kept login, and the
/// test host keeps none (the brief's G19); what this door proves is the change of every bound version.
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
