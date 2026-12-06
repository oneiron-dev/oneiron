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

/// The Gate's word for a caller whose Grants name no power of the verb.
const NO_POWER: Name = Name::new("grant.missing_power");

/// `app.enable` while the server side is on is refused; `app.disable` keeps the row and its pin; a disable of a
/// server side that is off writes nothing and says so (`changed: false`); an enable turns it on again.
#[test]
fn app_enable_while_the_server_side_is_on_is_refused_and_app_disable_keeps_the_row_an_enable_turns_on_again() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    let on = enable(&mut vault, &artifact);
    assert_eq!((on.on, on.version), (true, 1));
    assert_eq!(word(vault.owner_answer(verbs::ENABLE, &Enable { artifact: artifact.clone() }, home())), words::BACKEND_ON);

    let off: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!((off.on, off.version, off.changed), (false, 1, true), "off keeps the pinned version");
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), words::NO_BACKEND);
    assert_eq!(stored_backend(&mut vault, &artifact).map(|row| (row.on, row.version)), Some((false, 1)));
    let rows = rows_of_the_app(&mut vault);
    let again: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!((again.on, again.version, again.changed), (false, 1, false), "a disable of an off server side changes nothing and says so");
    assert_eq!(rows_of_the_app(&mut vault), rows, "and writes nothing");
    assert_eq!(enable(&mut vault, &artifact), on, "an enable turns the same tree on again");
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
    assert_eq!(stored_backend(&mut vault, &on).map(|row| (row.on, row.version)), Some((true, 1)), "the backend is still on");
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
/// preset, gets the word of a caller not shown the artifact before and after `app.enable`, as they are not served
/// the page; the owner reaches the runner port.
#[test]
fn turning_the_server_side_on_widened_no_audience() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count 1");
    let member = vault.let_in("a member", Some(home()));
    let serve = Serve { artifact: artifact.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    let served_before = word(vault.call_as(&member.key, pack_artifacts::verbs::SERVE, &serve, home()));
    assert_eq!(served_before, pack_artifacts::words::NOT_PUBLISHED, "a private page is not served to a member");
    let handled_before = word(vault.call_as(&member.key, verbs::HANDLE, &request(&artifact), home()));
    assert_eq!(handled_before, words::NO_SUCH_ARTIFACT);

    enable(&mut vault, &artifact);
    let rows = rows_of_the_app(&mut vault);
    assert_eq!(word(vault.call_as(&member.key, verbs::HANDLE, &request(&artifact), home())), handled_before, "the same word with the server side on");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the member's refused request wrote nothing");
    assert_eq!(word(vault.call_as(&member.key, pack_artifacts::verbs::SERVE, &serve, home())), served_before);
    assert_eq!(word(vault.owner_answer(verbs::HANDLE, &request(&artifact), home())), NO_RUNNER_HERE, "the owner reaches the runner port");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the owner's refused request wrote nothing");
}

/// Sentence 5, its first half, and the second reader every pack owes: a member with the role preset gets nothing
/// of the app from `app.state.read`, and the core's own read by kind gives the member none of its rows.
#[test]
fn a_reader_with_no_app_admin_gets_nothing_from_app_state_read() {
    let script = std::sync::Arc::new(super::guest::Script::default());
    let mut vault = super::guest::vault_running(&script);
    let artifact = super::guest::artifact_with(&mut vault, "write marker-wren 1");
    let _: pack_app_runtime::forms::AppResponse = vault.owner(verbs::HANDLE, &request(&artifact), home());
    let member = vault.let_in("a member", Some(home()));
    let answer = vault.call_as(&member.key, verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home());
    let CallAnswer::Refused { refusal, .. } = answer else { panic!("a member with no app.admin is refused: {answer:?}") };
    assert_eq!(refusal.word, NO_POWER, "the Gate's own refusal: no Grant of the member's names app.enable");
    assert!(!format!("{refusal:?}").contains("marker-wren"), "the refusal carries nothing of the app's state");
    // The core's own read of a declared kind (`memory.read_by_kind`, its form `KindSelection { kind, limit }`): a
    // member holds its power and is answered, with no row of the app. (The Owner is answered no row of a pack's own
    // table by it either: NOTES.md, sentence 5; APP-N1 stands as filed.)
    let read_by_kind = Name::new("memory.read_by_kind");
    for kind in [kinds::STATE, kinds::BACKEND] {
        let (output, _) = done(vault.call_as(&member.key, read_by_kind.clone(), &(kind.clone(), 0u32), home()), &read_by_kind);
        assert_eq!(output, vec![0], "{kind}: a member is given no row at all");
    }
    let elsewhere_read = vault.owner_answer(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, elsewhere());
    assert_eq!(word(elsewhere_read), words::NO_SUCH_ARTIFACT);
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen.iter().map(|s| (s.key.as_str(), s.value.as_slice())).collect::<Vec<_>>(), [("marker-wren", b"1".as_slice())], "the Owner reads the app's state at home");
}

/// Sentence 6, its `app.backend` half, and the erase every pack owes: with this pack's body switched off, the store
/// is looked at AT THE ERASE'S OWN COMMIT (the tick whose receipts hold it applied, before any later tick and before
/// any reopen): no row of the app's, no row of ANY table holding the tree's marker, no large bytes holding it.
#[test]
fn erase_the_artifact_its_app_backend_row_is_gone_in_the_erases_commit() {
    let mut vault = vault();
    let artifact = artifact(&mut vault, "write count marker-heron");
    enable(&mut vault, &artifact);
    let before = rows_of_the_app(&mut vault);
    assert_eq!(before.iter().filter(|(_, row)| row.kind == kinds::BACKEND).count(), 1, "{before:?}");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let at = erased_at_its_commit(&mut vault, &artifact, b"marker-heron");
    assert_eq!(at.app_rows, Vec::new(), "no row of the app's is left of the erased artifact at the erase's commit");
    assert_eq!(at.rows_holding, Vec::<String>::new(), "no row of any table holds the tree's words at the erase's commit");
    assert_eq!(at.large_bytes, Vec::<String>::new(), "no large bytes hold them, scanned before any reopen");
}

/// The forms of `artifacts` this pack spells as a caller (`forms::artifacts`) are the real pack's, byte for byte: one
/// request and one answer of each verb it calls, at both pointers and both ways of naming a tree.
#[test]
fn the_forms_of_artifacts_the_pack_spells_are_the_real_packs_byte_for_byte() {
    use pack_app_runtime::forms::artifacts as spelled;
    use pack_artifacts::forms as real;
    let artifact = RowKey::new(Name::new("artifacts.entity"), b"page".to_vec());
    let bytes = |value: &dyn erased::Encode| value.encode();
    for (mine, theirs) in [(spelled::Pointer::Published, real::Pointer::Published), (spelled::Pointer::Preview, real::Pointer::Preview)] {
        let named = (spelled::PointerNamed { artifact: artifact.clone(), pointer: mine }, real::PointerNamed { artifact: artifact.clone(), pointer: theirs });
        assert_eq!(bytes(&named.0), bytes(&named.1), "artifacts.admits' request at {mine:?}");
        let at = [(spelled::TreeAt::Pointer(mine), real::TreeAt::Pointer(theirs)), (spelled::TreeAt::Version(7), real::TreeAt::Version(7))];
        for (at_mine, at_theirs) in at {
            let asked = spelled::TreeReadAsked { artifact: artifact.clone(), at: at_mine, path: "server/handler.js".into(), from: 3, len: Some(9) };
            let real_asked = real::TreeReadAsked { artifact: artifact.clone(), at: at_theirs, path: "server/handler.js".into(), from: 3, len: Some(9) };
            assert_eq!(bytes(&asked), bytes(&real_asked), "artifacts.tree.read's request");
        }
    }
    let admitted = (spelled::Admission { admitted: true }, real::Admission { admitted: true });
    assert_eq!(bytes(&admitted.0), bytes(&admitted.1), "artifacts.admits' answer");
    let hash = core_pack_api::rows::store::BlobHash([7; 32]);
    let read = spelled::EntryRead { version: 2, path: "oneiron.backend.json".into(), hash: hash.clone(), total: 4, bytes: b"{}..".to_vec() };
    let real_read = real::EntryRead { version: 2, path: "oneiron.backend.json".into(), hash, total: 4, bytes: b"{}..".to_vec() };
    assert_eq!(bytes(&read), bytes(&real_read), "artifacts.tree.read's answer");
}

/// The bytes of a form as the core frames it (postcard), for a value of either pack.
mod erased {
    pub trait Encode {
        fn encode(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn encode(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}
