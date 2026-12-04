//! The sentences of the gate (pack brief app-runtime, section 6) the core passes today, and the four every pack
//! owes: installed and used with no step by hand (every test's first line), close, reopen and tick (sentence 3),
//! the second reader (sentence 5), the erase with the body switched off (sentence 6).

use super::*;
use core_pack_api::ActInput;
use pack_app_runtime::forms::{AppRequest, Header, StateCleared};
use pack_app_runtime::{PACK, kinds, words};
use pack_artifacts::forms::{BytesRead, Pointer, Publish, Serve, Tier};
use proofs_host::done;

const CODE: &[u8] = b"export default (request) => 'marker-heron handler code'";
const VALUE: &[u8] = b"marker-plover state value";

fn request(artifact: &RowKey) -> AppRequest {
    AppRequest {
        artifact: artifact.clone(),
        method: "GET".into(),
        path: "/count".into(),
        query: "channel=preview&n=1".into(),
        headers: vec![Header { name: "Cookie".into(), value: b"session=stand-in-cookie-0001".to_vec() }],
        body: Vec::new(),
    }
}

fn rows_of_the_app(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK));
    let named = rows.map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    named
}

/// `app.enable` and its off: on with a handler, off, a request then ends in `app.no_backend`, back on as it was.
#[test]
fn app_enable_turns_the_server_side_on_and_app_disable_turns_it_off_until_it_is_enabled_again() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>page</p>");
    let on = enable(&mut vault, &artifact, "server/handler.js", CODE);
    assert!(on.on);
    let off: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!((off.on, off.code), (false, on.code), "off keeps the handler");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    let again: BackendState = vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone(), handler: None }, home());
    assert_eq!(again, on, "enable with no handler is the undo of disable: the same server side, on");
}

/// Sentence 3.
#[test]
fn a_compare_and_set_twice_with_the_same_expected_value_the_second_ends_in_state_changed_and_after_a_close_a_reopen_and_a_tick_the_state_reads_as_written_and_the_backend_is_still_on() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>counter</p>");
    enable(&mut vault, &artifact, "server/handler.js", CODE);
    assert_eq!(written(swap(&mut vault, &artifact, "count", 0, b"1")).revision, 1);
    assert_eq!(word(swap(&mut vault, &artifact, "count", 0, b"2")), words::STATE_CHANGED, "the second swap from revision 0 lost");
    assert_eq!(written(swap(&mut vault, &artifact, "count", 1, b"2")).revision, 2, "a swap from the revision read wins");

    vault.close();
    vault.reopen();
    vault.ticks(1);
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen, vec![StateSeen { key: "count".into(), revision: 2, value: b"2".to_vec() }], "the state reads as written");
    // The backend is still on: disable answers that it was on by turning it off, and a second enable finds it.
    let still: BackendState = vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone(), handler: None }, home());
    assert!(still.on);
    let backend_rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::BACKEND).count();
    assert_eq!(backend_rows, 1, "one server side, kept across the reopen");
    vault.reopen();
    assert_eq!(word(swap(&mut vault, &artifact, "count", 1, b"3")), words::STATE_CHANGED, "after the reopen a stale swap still loses");
}

/// Sentence 4, its last clause.
#[test]
fn a_request_to_an_artifact_with_no_server_side_ends_in_no_backend() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>static page</p>");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    assert!(rows_of_the_app(&mut vault).is_empty(), "a refused request writes nothing");
}

/// Sentence 4, as far as the pointer's tier of `artifacts` decides it today (the link tier and a caller from
/// outside wait on G16 and G8).
#[test]
fn turning_the_server_side_on_widened_no_audience() {
    let mut vault = vault();
    let (artifact, file) = artifact(&mut vault, "<p>private page</p>");
    let publish = Publish { artifact: artifact.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    let frame = ActInput { binds: vec![pack_artifacts::version_key(file, 1)], args: postcard::to_allocvec(&publish).unwrap(), ..ActInput::default() };
    let published = vault.owner_frame(pack_artifacts::verbs::PUBLISH, frame, home());
    vault.done_or_confirmed(published, &pack_artifacts::verbs::PUBLISH);
    let ben = vault.let_in("Ben", Some(home()));
    let serve = Serve { artifact: artifact.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };

    let before = word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home()));
    assert_eq!(before, pack_artifacts::words::NOT_PUBLISHED, "a private page is not served to a member");
    let owner_before: BytesRead = vault.owner(pack_artifacts::verbs::SERVE, &serve, home());
    enable(&mut vault, &artifact, "server/handler.js", CODE);
    let after = word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home()));
    assert_eq!(after, before, "with the server side on, the member is refused as before");
    let owner_after: BytesRead = vault.owner(pack_artifacts::verbs::SERVE, &serve, home());
    assert_eq!(owner_after, owner_before, "the Owner is served the same page");
    // The member holds `app.handle` by the preset but no `app.admin`: the server side gives him no read of it.
    assert!(matches!(vault.call_as(&ben.key, verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home()), CallAnswer::Refused { .. }));
}

/// Sentence 5, its first half, and the second reader every pack owes.
#[test]
fn a_reader_with_no_app_admin_gets_nothing_from_app_state_read() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>scores</p>");
    enable(&mut vault, &artifact, "server/handler.js", CODE);
    written(swap(&mut vault, &artifact, "best", 0, VALUE));
    assert_eq!(state(&mut vault, &artifact)[0].value, VALUE, "the Owner reads the value: it is there to be withheld");

    // The same place without the power.
    let ben = vault.let_in("Ben", Some(home()));
    let answer = vault.call_as(&ben.key, verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("a member with no app.admin is refused: {answer:?}") };
    assert!(!format!("{refusal:?}").contains("marker-plover"), "the refusal carries no value");
    // Another place, with the power: the Owner calling elsewhere is not shown the artifact of home.
    let elsewhere_read = vault.owner_answer(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, elsewhere());
    assert_eq!(word(elsewhere_read), words::NO_SUCH_ARTIFACT);
}

/// Sentence 6, and the erase every pack owes: with this pack's body switched off.
#[test]
fn erase_the_artifact_its_app_backend_row_and_every_app_state_row_are_gone_in_the_erases_commit() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>app</p>");
    enable(&mut vault, &artifact, "marker-wren/handler.js", CODE);
    written(swap(&mut vault, &artifact, "first", 0, VALUE));
    written(swap(&mut vault, &artifact, "second", 0, VALUE));
    let cleared_nothing_yet = rows_of_the_app(&mut vault);
    assert_eq!(cleared_nothing_yet.iter().filter(|row| row.ends_with("(app.state)")).count(), 2, "{cleared_nothing_yet:?}");
    assert_eq!(cleared_nothing_yet.iter().filter(|row| row.ends_with("(app.backend)")).count(), 1, "{cleared_nothing_yet:?}");
    // Where the distinctive bytes sit before the erase.
    assert!(vault.tables_holding(VALUE).iter().any(|table| table.starts_with("app.state")));
    assert!(vault.tables_holding(b"marker-wren").iter().any(|table| table.starts_with("app.backend")));
    assert!(vault.large_bytes_holding(b"marker-heron").iter().any(|used| used.contains("app.backend")));
    vault.reopen();

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&artifact, home());
    assert_eq!(rows_of_the_app(&mut vault), Vec::<String>::new(), "no row of the app's is left of the erased artifact");
    for marker in [VALUE, b"marker-wren".as_slice(), b"marker-heron".as_slice()] {
        assert!(vault.tables_holding(marker).is_empty(), "rows that still hold {:?}", String::from_utf8_lossy(marker));
        assert!(vault.large_bytes_holding(marker).is_empty(), "large bytes that still hold {:?}", String::from_utf8_lossy(marker));
    }
}

/// `app.state.clear` deletes every key of the app and no other app's.
#[test]
fn app_state_clear_deletes_every_key_of_one_app_and_none_of_another() {
    let mut vault = vault();
    let (one, _) = artifact(&mut vault, "<p>one</p>");
    let (two, _) = artifact(&mut vault, "<p>two</p>");
    for key in ["a", "b"] {
        written(swap(&mut vault, &one, key, 0, b"x"));
    }
    written(swap(&mut vault, &two, "a", 0, b"y"));
    let cleared: StateCleared = vault.owner(verbs::STATE_CLEAR, &AppNamed { artifact: one.clone() }, home());
    assert_eq!(cleared.keys, 2);
    assert!(state(&mut vault, &one).is_empty());
    assert_eq!(state(&mut vault, &two).len(), 1);
}

/// Sentence 1 (NOT PASSED: G23-JOIN). The door as it stands: a request to an app that is on gets past the
/// backend's check and makes the real call of the core's runner port with the real forms; today it is refused
/// (`pack.route_halted`: no runner pack is installed, and the Gate's join of the port has not landed), the act
/// ends, and nothing is written.
#[test]
fn app_handle_makes_the_real_call_of_the_runner_port_and_while_the_gate_refuses_it_nothing_is_written() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>app</p>");
    enable(&mut vault, &artifact, "server/handler.js", CODE);
    // Off and on again with no handler: the row is put again, and it still reads its code.
    let _: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    let _: BackendState = vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone(), handler: None }, home());
    let before = rows_of_the_app(&mut vault);
    let answer = vault.owner_answer(verbs::HANDLE, &request(&artifact), home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("today's Gate refuses the runner port: {answer:?}") };
    assert_ne!(refusal.word, words::NO_BACKEND, "the request got past the backend's check to the runner: {refusal:?}");
    assert_eq!(refusal.word, Name::new("pack.route_halted"), "the handler's code was read and staged; the runner port refused: {refusal:?}");
    eprintln!("G23-JOIN: app.handle's call of the runner port is refused: {refusal:?}");
    assert_eq!(rows_of_the_app(&mut vault), before, "a refused request writes nothing");
}
