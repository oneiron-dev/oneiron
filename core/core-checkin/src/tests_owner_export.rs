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

#[test]
fn the_owners_own_export_goes_as_his_own_act_whatever_his_mode_rows_say() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    for secrets in [false, true] {
        for (mode, model, owners) in every_mode_that_asks() {
            // Unmarked, the plain export is held by the row like any reversible work: the row bites.
            if !secrets {
                assert!(matches!(decide_for(&export(false, false), &owner, &yes(), &mode, model, owners), Decision::Ask(_)));
            }
            // Marked as his own export, it goes, and the go names the basis the receipt carries.
            assert_eq!(
                decide_for(&export(secrets, true), &owner, &yes(), &mode, model, owners),
                Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport)),
                "secrets {secrets}, {mode:?}, model {model:?}, owners {owners}"
            );
        }
    }
    // The built reading of the point checkin-29 (decide.rs): an AI Owner is an Owner, and his own export goes the same way.
    let ai_owner = actor("ai", PersonKind::Agent, roles::OWNER);
    assert_eq!(
        decide_for(&export(false, true), &ai_owner, &yes(), &mode_in(Mode::AlwaysAsk), None, 1),
        Decision::Go(GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport))
    );
    // A missing power is still a refusal: the mark skips the ask, never the power (CK-7).
    let no = Verdict::No(Refusal::new(core_grant::words::MISSING_POWER, "no power"));
    assert!(matches!(decide_for(&export(false, true), &owner, &no, &mode_in(Mode::AlwaysAsk), None, 1), Decision::Refuse(_)));
    // An act marked as an export that reaches another guard is no plain export: his one confirm.
    let mut more = export(true, true);
    more.reaches.insert(effects::ERASE);
    assert!(matches!(decide_for(&more, &owner, &yes(), &mode_in(Mode::NeverAsk), None, 1), Decision::Ask(p) if p.to == AskTo::OwnProof(person("owner1"))));
}

#[test]
fn a_members_export_goes_by_the_mode_even_when_marked() {
    let member = actor("member1", PersonKind::Human, roles::MEMBER);
    for secrets in [false, true] {
        for (mode, model, owners) in every_mode_that_asks() {
            let marked = decide_for(&export(secrets, true), &member, &yes(), &mode, model, owners);
            assert_eq!(marked, decide_for(&export(secrets, false), &member, &yes(), &mode, model, owners));
            assert!(matches!(marked, Decision::Ask(ref p) if p.to == AskTo::Ladder), "{marked:?}");
        }
    }
    // Under NeverAsk the plain export goes by the mode, not as the Owner's own act.
    assert_eq!(
        decide_for(&export(false, true), &member, &yes(), &mode_in(Mode::NeverAsk), None, 1),
        Decision::Go(GoBasis::NeverAsk { bypassed_by: Vec::new() })
    );
}

#[test]
fn the_owners_export_of_another_persons_data_is_not_his_own_export() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    for (mode, model, owners) in every_mode_that_asks() {
        let mut theirs = export(false, true);
        theirs.own_data = Some(OwnData { about: person("member1"), standing_yes: false });
        let mut unmarked = theirs.clone();
        unmarked.owner_own = None;
        let d = decide_for(&theirs, &owner, &yes(), &mode, model, owners);
        // The mark changes nothing: the act is decided as it would be without it, which for another
        // person's data is that person's own ask (CK-9), never a go on the Owner's word.
        assert_eq!(d, decide_for(&unmarked, &owner, &yes(), &mode, model, owners));
        assert_eq!(d, Decision::Ask(crate::decide::always_ask(AskTo::OwnData(person("member1")), act_classes().iter().find(|c| c.class == classes::REVERSIBLE_WORK))));
    }
}
