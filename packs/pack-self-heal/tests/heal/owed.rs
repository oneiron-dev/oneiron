//! What every pack owes: a second reader who must not see does not see. (Installed and used with no step by hand is
//! every test's `Heal::open`; the close, reopen and tick is sentence 4's test; the erase with the body switched off is
//! sentence 8's.)

use super::harness::{Heal, a_finding, elsewhere, project};
use core_pack_api::decls::grant::roles;
use pack_self_heal::forms::{CaseRef, Diagnostics, DiagnosticsArgs, Observed};
use pack_self_heal::{verbs, words};

#[test]
fn a_reader_in_another_place_or_without_the_power_does_not_see_a_diagnostic_or_a_case() {
    let mut heal = Heal::open();
    let filed: Observed = heal.done(None, verbs::OBSERVE, &a_finding(2, None));
    let bea = heal.person("Bea", None, project());
    let (_, attempt) = heal.failed_try(&bea, "lift the leeks");
    let case = heal.the_case_of(attempt);
    // Eve holds the reads at another place: there she sees nothing of the project.
    let eve = heal.person("Eve", Some(roles::GUEST), elsewhere());
    let there: Diagnostics = heal.vault.done_by(Some(eve.key), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default(), elsewhere());
    assert!(there.diagnostics.is_empty(), "another place shows no diagnostic of the project");
    assert_eq!(proofs_host::refused(heal.vault.call_as(&eve.key, verbs::CASE_GET, &CaseRef { case }, elsewhere())).word, words::NO_SUCH_CASE, "a case of another place reads as none");
    // At the project she holds no power: refused by the Grant.
    let refusal = heal.refused(Some(&eve), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_ne!(refusal.word, words::NO_SUCH_DIAGNOSTIC, "refused before the body: {refusal:?}");
    // A guest of the project sees the diagnostic.
    let gil = heal.person("Gil", Some(roles::GUEST), project());
    let here: Diagnostics = heal.done(Some(&gil), verbs::DIAGNOSTICS_LIST, &DiagnosticsArgs::default());
    assert_eq!(here.diagnostics.iter().map(|seen| seen.diagnostic).collect::<Vec<_>>(), vec![filed.diagnostic]);
}
