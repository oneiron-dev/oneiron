//! The four every pack owes (guide, part 6): installed and used with no step by hand; close, reopen and tick with the
//! same result once; a second reader who must not see does not see; nothing of the pack's stays that an erase must
//! reach.

use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Place;
use pack_typed_judgments::forms::{FitAsked, FitsRun, FitsShown, RungsSeated};
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done, refused};

const TEST: Purpose = Purpose::new("judge.real_vault_test");
const DAY: u64 = 86_400_000;

fn world(label: &[u8]) -> Place {
    Place::whole_world(Id::of(TEST, &[label]))
}

fn asked() -> FitAsked {
    FitAsked { question: "example.question.is_spam".into(), version: None }
}

/// A rooted vault with the pack installed by the Owner's verb and one tick: no Grant given by hand.
fn installed() -> (Vault, Vec<Receipt>) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    (vault, report.receipts)
}

/// The firings of the fit job in `receipts`: the pack's own act under its own Grant.
fn firings(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect()
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let (mut vault, receipts) = installed();
    let fired = firings(&receipts);
    assert_eq!(fired.len(), 1, "the fit job fires at the first tick after the install, with no ask");
    assert_eq!(fired[0].end, ReceiptEnd::Applied);
    let out: FitsRun = vault.owner(verbs::FIT_RUN, &(), world(b"home"));
    assert_eq!(out, FitsRun { written: 0, removed: 0 }, "no labelled answers: nothing to fit");
    let seated: RungsSeated = vault.owner(verbs::RUNGS, &(), world(b"home"));
    let rungs: Vec<(Rung, bool)> = seated.rungs.iter().map(|r| (r.rung, r.seated)).collect();
    assert_eq!(
        rungs,
        [(Rung::Rule, true), (Rung::Head, false), (Rung::DecisionWire, false), (Rung::LabelRead, false), (Rung::Large, false)],
        "the default list in order; no model rung is seated without an offer of model-routing"
    );
    let shown: FitsShown = vault.owner(verbs::FIT_READ, &asked(), world(b"home"));
    assert!(shown.fits.is_empty());
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let (mut vault, _) = installed();
    vault.reopen();
    let report = vault.tick_after(DAY);
    assert_eq!(firings(&report.receipts).len(), 1, "after the reopen the job fires once at its cadence");
    let again = vault.tick_after(1_000);
    assert!(firings(&again.receipts).is_empty(), "and not again before the next period");
    let shown: FitsShown = vault.owner(verbs::FIT_READ, &asked(), world(b"home"));
    assert!(shown.fits.is_empty());
}

#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let (mut vault, _) = installed();
    let ben = vault.let_in("Ben", None);
    let no_power = vault.call_as(&ben.key, verbs::FIT_READ, &asked(), world(b"home"));
    assert!(matches!(no_power, CallAnswer::Refused { .. }), "without the power: {no_power:?}");
    let cy = vault.let_in("Cy", Some(world(b"home")));
    let elsewhere = vault.call_as(&cy.key, verbs::FIT_READ, &asked(), world(b"elsewhere"));
    let _ = refused(elsewhere);
    let here: FitsShown = decode(&done(vault.call_as(&cy.key, verbs::FIT_READ, &asked(), world(b"home")), &verbs::FIT_READ).0);
    assert!(here.fits.is_empty());
    let run = vault.call_as(&cy.key, verbs::FIT_RUN, &(), world(b"home"));
    assert!(matches!(run, CallAnswer::Refused { .. }), "a member holds no power to run the fit: {run:?}");
}

#[test]
fn the_pack_writes_no_row_but_its_fit_and_no_word_of_content() {
    let (mut vault, _) = installed();
    let _: FitsRun = vault.owner(verbs::FIT_RUN, &(), world(b"home"));
    let _ = vault.tick_after(DAY);
    let own: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("judge.")).collect();
    assert!(own.iter().all(|(_, row)| row.kind == kinds::FIT), "{own:?}");
}
