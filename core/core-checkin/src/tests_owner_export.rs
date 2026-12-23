//! The Owner's own export (card T10: "Two of the Owner's own acts take no confirm: switching off his
//! own guard and his own export"; step 3, 1.13: his export is never held back, not even by a policy
//! row of his own). The Gate marks the act with `OwnerOwnAct::OwnExport`; Check-in lets it go before
//! the mode is read, for the proved Owner alone and only for his own export.

use super::*;

/// The plain export reaches no guarded effect; the export with secrets reaches "secrets out in bulk".
fn export(secrets: bool, marked: bool) -> Act {
    let copies = Name::new("export.copies");
    let reaches: &[Name] = if secrets { &[copies, effects::SECRETS_OUT_IN_BULK] } else { &[copies] };
    let mut a = act(classes::REVERSIBLE_WORK, reaches, Undo::OneWay);
    a.owner_own = marked.then_some(OwnerOwnAct::OwnExport);
    a
}

/// Every mode a row of his may put in force (the role's default, or narrowed by a row of his), the
/// model unsure or silent, one Owner or two.
fn every_mode_that_asks() -> Vec<(ModeInForce, Option<port::Sureness>, usize)> {
    let mut all = Vec::new();
    for mode in [Mode::AlwaysAsk, Mode::AskWhenUnsure] {
        let by_his_row = ModeInForce { start: Start::VaultRow(vec![ModeRowId(id("his-start"))]), narrowed_by: vec![ModeRowId(id("his-row"))], ..mode_in(mode) };
        for in_force in [mode_in(mode), by_his_row] {
            for model in [None, Some(port::Sureness::Unsure)] {
                for owners in [1, 2] {
                    all.push((in_force.clone(), model, owners));
                }
            }
        }
    }
    all
}

// Guards against another person's data leaving past that person's own answer.
#[test]
fn the_owners_export_of_another_persons_data_is_not_his_own_export() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    let mut theirs = export(false, true);
    theirs.own_data = Some(OwnData { about: person("member1"), standing_yes: false });
    let d = decide_for(&theirs, &owner, &yes(), &mode_in(Mode::AlwaysAsk), None, 1);
    assert!(matches!(d, Decision::Ask(ref p) if p.to == AskTo::OwnData(person("member1"))), "{d:?}");
}
