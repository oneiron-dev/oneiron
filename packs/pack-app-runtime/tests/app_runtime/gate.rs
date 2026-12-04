//! The sentences of the gate (pack brief app-runtime, section 6) the core passes today, and the four every pack
//! owes: installed and used with no step by hand (every test's first line), close, reopen and tick (sentence 3),
//! the second reader (sentence 5), the erase with the body switched off (sentence 6).

use super::*;
use core_pack_api::ActInput;
use pack_app_runtime::forms::{AppRequest, Header};
use pack_app_runtime::{PACK, words};
use pack_artifacts::forms::{BytesRead, Pointer, Publish, Serve, Tier};
use proofs_host::done;

const CODE: &[u8] = b"export default (request) => 'marker-heron handler code'";

/// The word the runner port is refused with while the Gate's join (J1) has not landed: the call names no filler, as
/// which runner serves the port is the core's and the host's, never a Setting of this pack (G23-JOIN). The request
/// got past every check of this pack to the real call.
const RUNNER_NOT_JOINED: Name = Name::new("gate.port_names_no_filler");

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

/// `app.enable` and its undo: an enable while the server side is on is refused, so `app.disable` turns off only
/// what an enable turned on; off keeps the handler row, and an enable with no handler turns the same one on again.
#[test]
fn app_enable_while_the_server_side_is_on_is_refused_and_app_disable_keeps_the_handler_an_enable_turns_on_again() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>page</p>");
    let on = enable(&mut vault, &artifact, "server/first.js", CODE);
    assert!(on.on);
    let replace = Enable { artifact: artifact.clone(), handler: Some(Handler { path: "server/second.js".into(), code: b"other".to_vec() }) };
    assert_eq!(word(vault.owner_answer(verbs::ENABLE, &replace, home())), words::BACKEND_ON, "no handler is lost by a replace");
    let again_while_on = Enable { artifact: artifact.clone(), handler: None };
    assert_eq!(word(vault.owner_answer(verbs::ENABLE, &again_while_on, home())), words::BACKEND_ON);

    let off: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!((off.on, off.code), (false, on.code), "off keeps the handler");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    let stored_off = stored_backend(&mut vault, &artifact).expect("the handler row stays");
    assert_eq!((stored_off.on, stored_off.path.as_str()), (false, "server/first.js"));

    let again: BackendState = vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone(), handler: None }, home());
    assert_eq!(again, on, "enable with no handler is the undo of disable: the same server side, on");
    let stored_on = stored_backend(&mut vault, &artifact).expect("the handler row stays");
    assert_eq!((stored_on.on, stored_on.path.as_str(), stored_on.code), (true, "server/first.js", on.code));
}

/// Sentence 3, its last clause ("`app.backend` is still on"; the state's clauses wait on G23-JOIN). The STORED rows
/// are read after the close, the reopen and the tick, before any call: one app on, one off, each as it was left.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_stored_app_backend_row_is_still_on() {
    let mut vault = vault();
    let (on, _) = artifact(&mut vault, "<p>counter</p>");
    let (off, _) = artifact(&mut vault, "<p>switched off</p>");
    let enabled = enable(&mut vault, &on, "server/handler.js", CODE);
    enable(&mut vault, &off, "server/handler.js", CODE);
    let _: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: off.clone() }, home());

    vault.close();
    vault.reopen();
    vault.ticks(1);
    let still = stored_backend(&mut vault, &on).expect("the app.backend row is kept across the reopen");
    assert!(still.on, "the backend is still on");
    assert_eq!(still.code, enabled.code, "with the same handler");
    assert!(!stored_backend(&mut vault, &off).expect("kept").on, "the one turned off is still off: the bit is read, not set");
    let answered = word(vault.owner_answer(verbs::HANDLE, &request(&on), home()));
    assert_eq!(answered, RUNNER_NOT_JOINED, "after the reopen a request reaches the runner, not app.no_backend");
}

/// Sentence 4, its last clause.
#[test]
fn a_request_to_an_artifact_with_no_server_side_ends_in_no_backend() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>static page</p>");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    assert!(rows_of_the_app(&mut vault).is_empty(), "a refused request writes nothing");
}

/// Sentence 4, as far as the pointer's tier of `artifacts` decides it today (the link tier waits on G16 and G8):
/// a private app answers nobody but its owner, and turning the server side on widened no audience. A member who
/// is not the artifact's owner, holding `app.handle` by the role preset, gets `app.no_backend` before and after
/// `app.enable`: the same word as for an artifact with no server side. The owner is answered as far as the runner
/// lets (G23-JOIN).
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

    let served_before = word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home()));
    assert_eq!(served_before, pack_artifacts::words::NOT_PUBLISHED, "a private page is not served to a member");
    let handled_before = word(vault.call_as(&ben.key, verbs::HANDLE, &request(&artifact), home()));
    assert_eq!(handled_before, words::NO_BACKEND);
    let owner_before: BytesRead = vault.owner(pack_artifacts::verbs::SERVE, &serve, home());

    enable(&mut vault, &artifact, "server/handler.js", CODE);
    let rows = rows_of_the_app(&mut vault);
    let handled_after = word(vault.call_as(&ben.key, verbs::HANDLE, &request(&artifact), home()));
    assert_eq!(handled_after, handled_before, "with the server side on, the member is refused with the same word as before");
    assert_eq!(rows_of_the_app(&mut vault), rows, "his refused request wrote nothing");
    assert_eq!(word(vault.call_as(&ben.key, pack_artifacts::verbs::SERVE, &serve, home())), served_before);
    let owner_after: BytesRead = vault.owner(pack_artifacts::verbs::SERVE, &serve, home());
    assert_eq!(owner_after, owner_before, "the Owner is served the same page");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), RUNNER_NOT_JOINED, "the owner reaches the runner");
}

/// Sentence 5, its first half, and the second reader every pack owes: a member with the role preset gets nothing
/// of the app from `app.state.read`, and the core's own read by kind gives him none of its rows.
#[test]
fn a_reader_with_no_app_admin_gets_nothing_from_app_state_read() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>scores</p>");
    enable(&mut vault, &artifact, "marker-wren/handler.js", CODE);
    let ben = vault.let_in("Ben", Some(home()));
    let answer = vault.call_as(&ben.key, verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("a member with no app.admin is refused: {answer:?}") };
    assert!(!format!("{refusal:?}").contains("marker-wren"), "the refusal carries nothing of the app");
    // The core's own read of a declared kind (`memory.read_by_kind`, its form `KindSelection { kind, limit }`): a
    // member holds its power and is answered, with no row of the app. (Today the Owner is answered no row of a
    // pack's own table by it either: NOTES.md, sentence 5.)
    let read_by_kind = Name::new("memory.read_by_kind");
    let holds_marker = |output: &[u8]| output.windows(b"marker-wren".len()).any(|w| w == b"marker-wren");
    let (owners, _) = done(vault.owner_answer(read_by_kind.clone(), &(kinds::BACKEND, 0u32), home()), &read_by_kind);
    eprintln!("memory.read_by_kind of app.backend as the Owner: {owners:?}");
    for kind in [kinds::STATE, kinds::BACKEND] {
        let (output, _) = done(vault.call_as(&ben.key, read_by_kind.clone(), &(kind.clone(), 0u32), home()), &read_by_kind);
        assert!(!holds_marker(&output), "{kind}: a member is given the app's rows");
        assert_eq!(output, vec![0], "{kind}: a member is given no row at all");
    }
    // Another place, with the power: the Owner calling elsewhere is not shown the artifact of home.
    let elsewhere_read = vault.owner_answer(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, elsewhere());
    assert_eq!(word(elsewhere_read), words::NO_SUCH_ARTIFACT);
    assert!(state(&mut vault, &artifact).is_empty(), "the Owner reads the app's state at home");
}

/// Sentence 6, its `app.backend` half (an `app.state` row is written only by a guest: G23-JOIN), and the erase every
/// pack owes: with this pack's body switched off.
#[test]
fn erase_the_artifact_its_app_backend_row_and_every_app_state_row_are_gone_in_the_erases_commit() {
    let mut vault = vault();
    let (artifact, _) = artifact(&mut vault, "<p>app</p>");
    enable(&mut vault, &artifact, "marker-wren/handler.js", CODE);
    let before = rows_of_the_app(&mut vault);
    assert_eq!(before.iter().filter(|row| row.ends_with("(app.backend)")).count(), 1, "{before:?}");
    // Where the distinctive bytes sit before the erase.
    assert!(vault.tables_holding(b"marker-wren").iter().any(|table| table.starts_with("app.backend")));
    assert!(vault.large_bytes_holding(b"marker-heron").iter().any(|used| used.contains("app.backend")));
    vault.reopen();

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&artifact, home());
    assert_eq!(rows_of_the_app(&mut vault), Vec::<String>::new(), "no row of the app's is left of the erased artifact");
    for marker in [b"marker-wren".as_slice(), b"marker-heron".as_slice()] {
        assert!(vault.tables_holding(marker).is_empty(), "rows that still hold {:?}", String::from_utf8_lossy(marker));
        assert!(vault.large_bytes_holding(marker).is_empty(), "large bytes that still hold {:?}", String::from_utf8_lossy(marker));
    }
}

/// Sentence 1 (NOT PASSED: G23-JOIN). The door as it stands: the owner's request to an app that is on gets past the
/// admission and the backend's check and makes the real call of the core's runner port with the real forms; today
/// it is refused (the Gate's join of the port has not landed), the act ends, and nothing is written.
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
    assert_eq!(refusal.word, RUNNER_NOT_JOINED, "the handler's code was read and staged; the runner port refused: {refusal:?}");
    eprintln!("G23-JOIN: app.handle's call of the runner port is refused: {refusal:?}");
    assert_eq!(rows_of_the_app(&mut vault), before, "a refused request writes nothing");
}
