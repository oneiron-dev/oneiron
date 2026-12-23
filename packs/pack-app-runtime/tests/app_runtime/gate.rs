//! The sentences of the gate (pack brief app-runtime, section 6) that need no guest, and the four every pack owes:
//! installed and used with no step by hand (every test's first line), close, reopen and tick (sentence 3), the
//! second reader (sentence 5), the erase with the body switched off (sentence 6). The sentences that need a guest
//! are in `guest.rs`.

use super::*;
use pack_app_runtime::{words};

/// The Gate's word for a caller whose Grants name no power of the verb.
const NO_POWER: Name = Name::new("grant.missing_power");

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
