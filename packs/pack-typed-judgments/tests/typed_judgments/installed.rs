//! Installed and used with no step by hand (guide, part 6, the first of the four every pack owes).

use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Place;
use pack_typed_judgments::forms::RungsSeated;
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{PACK, body, declaration, verbs, words};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("judge.real_vault_test");

/// The firings of the fit job in `receipts`: the pack's own act under its own Grant.
fn firings(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect()
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    let fired = firings(&report.receipts);
    assert_eq!(fired.len(), 1, "the fit job fires at the first tick after the install, with no ask and no Grant by hand");
    assert_eq!(fired[0].end, ReceiptEnd::Applied);
    // `standing-questions` is not installed here: the nested `standq.labels` is refused, the run is done and its
    // receipt says that the read was not served (it fits and deletes nothing).
    assert_eq!(fired[0].word, Some(words::LABELS_NOT_SERVED));
    let seated: RungsSeated = vault.owner(verbs::RUNGS, &(), Place::whole_world(Id::of(TEST, &[b"home"])));
    let rungs: Vec<(Rung, bool)> = seated.rungs.iter().map(|r| (r.rung, r.seated)).collect();
    assert_eq!(
        rungs,
        [(Rung::Rule, true), (Rung::Head, false), (Rung::DecisionWire, false), (Rung::LabelRead, false), (Rung::Large, false)],
        "the default list in order; no model rung is seated without an offer of model-routing"
    );
}
