//! The sentences of the gate (pack brief app-runtime, section 6) that need no guest, and the four every pack owes:
//! installed and used with no step by hand (every test's first line), close, reopen and tick (sentence 3), the
//! second reader (sentence 5), the erase with the body switched off (sentence 6). The sentences that need a guest
//! are in `guest.rs`.

use super::*;
use pack_app_runtime::{PACK, words};
use pack_artifacts::forms::Serve;

/// The word the runner port is refused with on a host that hands the vault no runner of guests (the build of
/// [`vault`]): the call names no filler and no place (J1). With a runner handed in, the same call reaches a guest
/// (`guest.rs`).
const NO_RUNNER_HERE: Name = Name::new("gate.not_available_here");

fn rows_of_the_app(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

/// `app.enable` and its undo: an enable while the server side is on is refused, so `app.disable` turns off only
/// what an enable turned on; off keeps the row and its pinned version, and an enable turns it on again.
#[test]
fn app_enable_while_the_server_side_is_on_is_refused_and_app_disable_keeps_the_row_an_enable_turns_on_again() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    let on = enable(&mut vault, &artifact);
    assert_eq!((on.on, on.version), (true, 1));
    assert_eq!(word(vault.owner_answer(verbs::ENABLE, &Enable { artifact: artifact.clone() }, home())), words::BACKEND_ON);

    let off: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!((off.on, off.version), (false, 1), "off keeps the pinned version");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    assert_eq!(stored_backend(&mut vault, &artifact), Some(BackendRow { on: false, version: 1 }));
    assert_eq!(enable(&mut vault, &artifact), on, "enable is the undo of disable: the same server side, on");
}

/// Sentence 3, its last clause, with no guest: the STORED rows are read after the close, the reopen and the tick,
/// before any call: one app on, one off, each as it was left; a request then reaches the runner port.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_stored_app_backend_row_is_still_on() {
    let mut vault = vault();
    let on = artifact(&mut vault, "write count 1");
    let off = artifact(&mut vault, "write count 2");
    enable(&mut vault, &on);
    enable(&mut vault, &off);
    let _: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: off.clone() }, home());

    vault.close();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(stored_backend(&mut vault, &on), Some(BackendRow { on: true, version: 1 }), "the backend is still on");
    assert_eq!(stored_backend(&mut vault, &off).map(|row| row.on), Some(false), "the one turned off is still off: the bit is read, not set");
    let rows = rows_of_the_app(&mut vault);
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&on), home())), NO_RUNNER_HERE, "after the reopen a request reaches the runner port");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the refused request wrote nothing");
}

/// Sentence 4, its last clause.
#[test]
fn a_request_to_an_artifact_with_no_server_side_ends_in_no_backend() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    assert!(rows_of_the_app(&mut vault).is_empty(), "a refused request writes nothing");
}

/// Sentence 4, as far as `artifacts` decides it today (the link tier waits on G16 and G8): turning the server side
/// on widened no audience. A member the private app's pointer does not admit, holding `app.handle` by the role
/// preset, gets the word of a caller not shown the artifact before and after `app.enable`, as he is not served
/// the page; the owner reaches the runner port.
#[test]
fn turning_the_server_side_on_widened_no_audience() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    let ben = vault.let_in("Ben", Some(home()));
    let serve = Serve { artifact: artifact.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    let served_before = word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home()));
    assert_eq!(served_before, pack_artifacts::words::NOT_PUBLISHED, "a private page is not served to a member");
    let handled_before = word(vault.call_as(&ben.key, verbs::HANDLE, &request(&artifact), home()));
    assert_eq!(handled_before, words::NO_SUCH_ARTIFACT);

    enable(&mut vault, &artifact);
    let rows = rows_of_the_app(&mut vault);
    assert_eq!(word(vault.call_as(&ben.key, verbs::HANDLE, &request(&artifact), home())), handled_before, "the same word with the server side on");
    assert_eq!(rows_of_the_app(&mut vault), rows, "his refused request wrote nothing");
    assert_eq!(word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home())), served_before);
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), NO_RUNNER_HERE, "the owner reaches the runner port");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the owner's refused request wrote nothing");
}

/// Sentence 5, its first half, and the second reader every pack owes: a member with the role preset gets nothing
/// of the app from `app.state.read`, and the core's own read by kind gives him none of its rows.
#[test]
fn a_reader_with_no_app_admin_gets_nothing_from_app_state_read() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write marker-wren 1");
    enable(&mut vault, &artifact);
    let ben = vault.let_in("Ben", Some(home()));
    let answer = vault.call_as(&ben.key, verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("a member with no app.admin is refused: {answer:?}") };
    assert!(!format!("{refusal:?}").contains("marker-wren"), "the refusal carries nothing of the app");
    // The core's own read of a declared kind (`memory.read_by_kind`, its form `KindSelection { kind, limit }`): a
    // member holds its power and is answered, with no row of the app. (The Owner is answered no row of a pack's own
    // table by it either: NOTES.md, sentence 5; APP-N1 stands as filed.)
    let read_by_kind = Name::new("memory.read_by_kind");
    for kind in [kinds::STATE, kinds::BACKEND] {
        let (output, _) = done(vault.call_as(&ben.key, read_by_kind.clone(), &(kind.clone(), 0u32), home()), &read_by_kind);
        assert_eq!(output, vec![0], "{kind}: a member is given no row at all");
    }
    let elsewhere_read = vault.owner_answer(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, elsewhere());
    assert_eq!(word(elsewhere_read), words::NO_SUCH_ARTIFACT);
    assert!(state(&mut vault, &artifact).is_empty(), "the Owner reads the app's state at home");
}

/// Sentence 6, its `app.backend` half, and the erase every pack owes: with this pack's body switched off.
#[test]
fn erase_the_artifact_its_app_backend_row_is_gone_in_the_erases_commit() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    enable(&mut vault, &artifact);
    let before = rows_of_the_app(&mut vault);
    assert_eq!(before.iter().filter(|row| row.ends_with("(app.backend)")).count(), 1, "{before:?}");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&artifact, home());
    assert_eq!(rows_of_the_app(&mut vault), Vec::<String>::new(), "no row of the app's is left of the erased artifact");
}
