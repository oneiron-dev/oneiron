//! Only a setting supplied by the Gate can relax a guard.
use super::*;
use crate::custody::{lend_under, reveal_under};
use crate::settings::{KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS, LeavingGuards};

const DEFAULTS: LeavingGuards = LeavingGuards::DEFAULTS;
const RELAX_REVEAL: LeavingGuards = LeavingGuards {
    reveal_needs_basis: false,
    ..DEFAULTS
};
const RELAX_LEND: LeavingGuards = LeavingGuards {
    lend_needs_basis: false,
    ..DEFAULTS
};
const ALL_RELAXED: LeavingGuards = LeavingGuards {
    reveal_needs_basis: false,
    lend_needs_basis: false,
    archive_carries_values: false,
};

#[test]
fn a_reveal_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_the_receipt()
 {
    let record = keep(&mut Keystore::in_memory(), &fake_openai_key('r'), false);
    let ask = |basis| RevealAsk {
        to: id("model"),
        why: "read it".into(),
        basis,
    };
    let sent = postcard::to_allocvec(&RevealBasis::GuardRelaxed).unwrap();
    let claim = Some(postcard::from_bytes(&sent).unwrap());
    let under = |basis, guards| reveal_under(&record, ask(basis), &guards);
    let rejected = words::REVEAL_WITHOUT_BASIS;
    assert_eq!(reveal(&record, ask(claim)).unwrap_err().word, rejected);
    for guards in [DEFAULTS, RELAX_LEND, RELAX_REVEAL, ALL_RELAXED] {
        let refused = under(claim, guards).unwrap_err();
        assert_eq!(refused.word, rejected);
        assert!(
            refused.why.contains(KEY_REVEAL_NEEDS_BASIS.as_str()),
            "{refused}"
        );
        if guards.reveal_needs_basis {
            assert_eq!(under(None, guards).unwrap_err().word, rejected);
            continue;
        }
        let receipt = |basis| match under(basis, guards).unwrap().receipt {
            CustodyReceipt::Revealed { basis, .. } => basis,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            receipt(None).relaxed_setting(),
            Some(KEY_REVEAL_NEEDS_BASIS)
        );
        let yes = RevealBasis::OwnerYes(id("yes"));
        assert_eq!(receipt(Some(yes)), yes);
    }
}

#[test]
fn a_lend_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_its_row()
{
    let record = keep(&mut Keystore::in_memory(), &fake_openai_key('l'), false);
    let ask = |basis| LendAsk {
        basis,
        ..lend_ask(100)
    };
    let sent = postcard::to_allocvec(&LendBasis::GuardRelaxed).unwrap();
    let claim = Some(postcard::from_bytes(&sent).unwrap());
    let under = |basis, guards| lend_under(&record, ask(basis), &guards);
    let rejected = words::LEND_WITHOUT_BASIS;
    assert_eq!(lend(&record, ask(claim)).unwrap_err().word, rejected);
    for guards in [DEFAULTS, RELAX_LEND, RELAX_REVEAL, ALL_RELAXED] {
        let refused = under(claim, guards).unwrap_err();
        assert_eq!(refused.word, rejected);
        assert!(
            refused.why.contains(KEY_LEND_NEEDS_BASIS.as_str()),
            "{refused}"
        );
        if guards.lend_needs_basis {
            assert_eq!(under(None, guards).unwrap_err().word, rejected);
            continue;
        }
        let opened = under(None, guards).unwrap();
        assert_eq!(
            opened.lend.basis.relaxed_setting(),
            Some(KEY_LEND_NEEDS_BASIS)
        );
        let CustodyReceipt::Lent { basis, .. } = opened.receipt else {
            panic!("expected a lend receipt")
        };
        assert_eq!(basis, LendBasis::GuardRelaxed);
        let yes = LendBasis::OwnerYes(id("yes"));
        assert_eq!(under(Some(yes), guards).unwrap().lend.basis, yes);
    }
}
