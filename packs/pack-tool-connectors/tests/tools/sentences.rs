//! The sentences of the gate (pack brief tool-connectors, section 6) that can be proved on the core as it is, each
//! named as its sentence or as the half of it that is proved. The pack FAILS CLOSED: no call that could leave is
//! made while its data ceiling cannot be enforced (G8) or its outcome cannot be taken (G19), so every sentence that
//! needs the server's reply is NOT PASSED in `NOTES.md`; what the pack itself decides before a request is proved here.

use crate::harness::*;
use core_gate::types::CallAnswer;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{verbs, words};

const STEER: Op = Op("list_notes", "get", HIDDEN);

/// Sentence 6: a member with no Grant for a server's place reads neither the server nor its tools in
/// `tools.catalog`: at the server's place she holds no power, and at her own place the catalog is empty. A member
/// of the server's place reads both.
#[test]
fn a_member_with_no_grant_for_a_servers_place_reads_neither_the_server_nor_its_tools_in_the_catalog() {
    let service = server();
    let mut vault = open(&service);
    let server = in_force(&mut vault, "notes", &[READ, DELETE]);
    let outsider = vault.let_in("outsider", Some(elsewhere()));
    let insider = vault.let_in("insider", Some(home()));
    let every = CatalogArgs { server: None };
    let seen: Catalog = decode(&done(vault.call_as(&insider.key, verbs::CATALOG, &every, home()), &verbs::CATALOG).0);
    assert_eq!((seen.servers.len(), seen.tools.len()), (1, 2), "a member of the place reads the server and its tools");
    let at_home = refused(vault.call_as(&outsider.key, verbs::CATALOG, &every, home()));
    assert_eq!(at_home.word, core_grant::words::MISSING_POWER, "{at_home:?}");
    for asked in [every, CatalogArgs { server: Some(server) }] {
        let own: Catalog = decode(&done(vault.call_as(&outsider.key, verbs::CATALOG, &asked, elsewhere()), &verbs::CATALOG).0);
        assert_eq!(own, Catalog { servers: Vec::new(), tools: Vec::new() }, "at her own place the catalog shows nothing of the server");
    }
    let by_id = refused(vault.call_as(&outsider.key, verbs::DESCRIBE, &ToolRef { server, tool: "read_note".into() }, elsewhere()));
    assert_eq!(by_id.word, words::NO_SUCH_SERVER, "a row out of reach answers as a row that is not there: {by_id:?}");
}

/// The compare of two declarations (design invariant TOOLS-I3): only a widening asks again. A listing in which a
/// tool in force asks for provably less (the old rule: a smaller `enum` of a property) changes that tool in place,
/// with a new hash and no slate; one in which it asks for more keeps the shape in force as it was and stages the
/// wider one beside it for a yes; a tool listed no more is dropped.
#[test]
fn a_refresh_changes_a_narrowed_tool_in_place_stages_a_widened_one_beside_the_one_in_force_and_drops_a_tool_listed_no_more() {
    let service = server();
    let mut vault = open(&service);
    let ids = |ids: &[&str]| serde_json::json!({"type": "string", "enum": ids});
    let server = in_force_from(&mut vault, "notes", document_with(&[READ, DELETE], ids(&["n1", "n2"])));
    let before = tool(&mut vault, server, "read_note");
    // Less: one of the two ids is gone.
    let narrowed: ServerAnswer = vault.owner(verbs::REFRESH, &RefreshArgs { server, document: document_with(&[READ, DELETE], ids(&["n1"])) }, home());
    let after = tool(&mut vault, server, "read_note");
    assert_eq!((narrowed.admitted, narrowed.staged, after.state), (2, 0, ToolState::Admitted), "the same or less asks nothing");
    assert_eq!(narrowed.slate_waiting, None, "a narrowing drafts no slate: no new yes is asked");
    assert_ne!(after.hash, before.hash, "the narrowed shape has its own hash");
    assert_eq!(refused(vault.owner_answer(verbs::CALL_READ, &call_args(server, &before, false), home())).word, words::STALE_HASH, "a call planned against the older shape is told the current hash");
    // More: a third id the Owner never said yes to, and the deleting tool is gone.
    let widened: ServerAnswer = vault.owner(verbs::REFRESH, &RefreshArgs { server, document: document_with(&[READ], ids(&["n1", "n2", "n3"])) }, home());
    assert_eq!((widened.admitted, widened.staged, widened.dropped), (1, 1, 1), "the wider shape waits beside the one in force; the tool listed no more is dropped");
    assert_eq!(tool(&mut vault, server, "read_note").hash, after.hash, "the shape in force is the narrowed one until the yes");
    assert_eq!(tool(&mut vault, server, "delete_note").state, ToolState::Dropped);
    let waiting = catalog(&mut vault, server).servers[0].slate_waiting.expect("the widening asks again");
    let admitted = accept_and_admit(&mut vault, server, waiting);
    assert_eq!((admitted.admitted, admitted.staged), (1, 0));
    let wider = tool(&mut vault, server, "read_note");
    assert!(wider.hash != before.hash && wider.hash != after.hash && wider.state == ToolState::Admitted, "after the yes the wider shape is in force");
}

/// "Owner only" is the Owner's own call, not a power: a person the Owner gave the powers of `tools.attest` and
/// `tools.admit_flagged` is refused by the pack with `tools.owner_only`, for a server and a flagged tool she is
/// shown.
#[test]
fn a_person_who_holds_the_powers_of_attest_and_admit_flagged_is_still_refused_owner_only() {
    use core_pack_api::decls::grant::Holder;
    let service = server();
    let mut vault = open(&service);
    let registered = register(&mut vault, "notes", &[READ, STEER]);
    let server = registered.server;
    let flagged = tool(&mut vault, server, "list_notes");
    let member = vault.let_in("member", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::ATTEST, verbs::ADMIT_FLAGGED], core_grant::Reach::At(home()));
    // A member's act may be held for the Owner's yes first: his yes to HER act does not make it his own call.
    let word_of = |vault: &mut Vault, answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.first().expect("her act ends refused after the yes").word.clone(),
        other => panic!("her act is not done: {other:?}"),
    };
    let attest = vault.call_as(&member.key, verbs::ATTEST, &AttestArgs { server, declaration_hash: registered.declaration_hash }, home());
    let attest = word_of(&mut vault, attest);
    let lift = vault.call_as(&member.key, verbs::ADMIT_FLAGGED, &AdmitFlaggedArgs { server, tool: "list_notes".into(), hash: flagged.hash }, home());
    let lift = word_of(&mut vault, lift);
    assert_eq!(
        (attest, lift),
        (
            core_gate::words::OPENING_REQUIRED,
            core_gate::words::OPENING_REQUIRED
        )
    );
    assert_eq!(tool(&mut vault, server, "list_notes").state, ToolState::Flagged, "the tool is still kept out");
    assert!(!catalog(&mut vault, server).servers[0].qualified, "and nobody vouched for the server");
}
