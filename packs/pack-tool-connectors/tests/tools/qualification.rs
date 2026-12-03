//! A qualification is of the exact candidate: the Owner's attestation is bound to the shapes of the declaration it
//! was made for. A tool admitted later, or a changed shape, waits for its own; while it waits, the shape that was
//! qualified goes on running.

use crate::harness::*;
use core_pack_api::base::fingerprint::Id;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{verbs, words};

/// The pack's own last word for a read of these tools: a call that reaches it passed every check of the admission
/// and of the qualification, and is refused because the tool's data ceiling cannot be enforced (G8).
const PAST_THE_PACK: &str = "tools.ceiling_not_enforced";

fn call_word(vault: &mut Vault, server: Id, tool: &ToolSeen) -> String {
    refused(vault.owner_answer(verbs::CALL_READ, &call_args(server, tool, false), home())).word.as_str().to_owned()
}

#[test]
fn a_tool_admitted_or_changed_after_the_attestation_waits_for_its_own_while_the_qualified_shape_runs() {
    let service = server();
    let mut vault = open(&service);
    let id = in_force(&mut vault, "notes", &[READ, DELETE]);
    let qualified_read = tool(&mut vault, id, "read_note");
    // The server lists a new tool and a wider shape of the read (its id may now be any JSON value).
    let wider = document_with(&[READ, DELETE, LIST], serde_json::json!({}));
    let refreshed: ServerAnswer = vault.owner(verbs::REFRESH, &RefreshArgs { server: id, document: wider }, home());
    let waiting = refreshed.slate_waiting.expect("the new tool and the wider shape wait for a slate");
    // While they wait, the read in force is the shape that was qualified: it runs.
    assert_eq!(call_word(&mut vault, id, &qualified_read), PAST_THE_PACK);
    accept_and_admit(&mut vault, id, waiting);
    let read = tool(&mut vault, id, "read_note");
    let list = tool(&mut vault, id, "list_notes");
    assert_ne!(read.hash, qualified_read.hash, "the wider shape is in force now");
    for (name, seen) in [("the new tool", &list), ("the changed tool", &read)] {
        let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call_args(id, seen, false), home()));
        assert_eq!(refusal.word, words::NOT_ADMITTED, "{name} waits for its own qualification: {refusal:?}");
        assert!(refusal.why.contains(verbs::ATTEST.as_str()), "{name}: {refusal:?}");
    }
    let current = catalog(&mut vault, id).servers[0].declaration_hash;
    assert!(!catalog(&mut vault, id).servers[0].qualified, "the declaration in force is not the one attested");
    let _: ServerAnswer = vault.owner(verbs::ATTEST, &AttestArgs { server: id, declaration_hash: current }, home());
    for seen in [&list, &read] {
        assert_eq!(call_word(&mut vault, id, seen), PAST_THE_PACK, "attested, the shape runs");
    }
    assert!(service.seen().is_empty(), "nothing reached the server");
}

const LIST: Op = Op("list_notes", "get", "Lists notes.");
