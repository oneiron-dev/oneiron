//! The second reader's HIGH on the reveal and the lend: a caller's basis never says that a guard is
//! relaxed. Whether a guard is relaxed is the value of the Setting in force, which the Gate reads and
//! hands in as `LeavingGuards`; Secret takes the two apart. One test per door.

use super::*;
use crate::custody::{lend_under, reveal_under};
use crate::settings::{KEY_LEND_NEEDS_BASIS, KEY_REVEAL_NEEDS_BASIS, LeavingGuards};

const ALL_RELAXED: LeavingGuards = LeavingGuards {
    reveal_needs_basis: false,
    lend_needs_basis: false,
    archive_carries_values: false,
};

#[test]
fn a_reveal_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_the_receipt()
 {
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, &fake_openai_key('r'), false);
    let ask = |basis| RevealAsk {
        to: id("model"),
        why: "read it".into(),
        basis,
    };
    // The relaxed guard as the caller's own basis, as it arrives decoded from a caller's arguments.
    let sent: RevealBasis =
        postcard::from_bytes(&postcard::to_allocvec(&RevealBasis::GuardRelaxed).unwrap()).unwrap();
    for guards in [LeavingGuards::DEFAULTS, ALL_RELAXED] {
        let refused = reveal_under(&record, ask(Some(sent)), &guards).unwrap_err();
        assert!(
            refused.word == words::REVEAL_WITHOUT_BASIS
                && refused.why.contains(KEY_REVEAL_NEEDS_BASIS.as_str()),
            "{refused}"
        );
    }
    assert_eq!(
        reveal(&record, ask(Some(RevealBasis::GuardRelaxed)))
            .unwrap_err()
            .word,
        words::REVEAL_WITHOUT_BASIS,
        "the old signature: every guard on"
    );
    // With the guard on, no basis is refused by the same word.
    assert_eq!(
        reveal_under(&record, ask(None), &LeavingGuards::DEFAULTS)
            .unwrap_err()
            .word,
        words::REVEAL_WITHOUT_BASIS
    );
    // The guard handed in as relaxed: the reveal goes, and its receipt says under which Setting.
    let relaxed = LeavingGuards {
        reveal_needs_basis: false,
        ..LeavingGuards::DEFAULTS
    };
    let opened = reveal_under(&record, ask(None), &relaxed).unwrap();
    let CustodyReceipt::Revealed { basis, .. } = opened.receipt else {
        panic!("a reveal's receipt")
    };
    assert_eq!(basis.relaxed_setting(), Some(KEY_REVEAL_NEEDS_BASIS));
    // A basis the caller names is recorded as the caller's, also when the guard is relaxed.
    let opened = reveal_under(
        &record,
        ask(Some(RevealBasis::OwnerYes(id("yes")))),
        &relaxed,
    )
    .unwrap();
    assert!(matches!(
        opened.receipt,
        CustodyReceipt::Revealed {
            basis: RevealBasis::OwnerYes(_),
            ..
        }
    ));
}

#[test]
fn a_lend_whose_caller_names_a_relaxed_guard_is_refused_and_a_relaxed_setting_is_named_on_its_row()
{
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, &fake_openai_key('l'), false);
    let sent: LendBasis =
        postcard::from_bytes(&postcard::to_allocvec(&LendBasis::GuardRelaxed).unwrap()).unwrap();
    for guards in [LeavingGuards::DEFAULTS, ALL_RELAXED] {
        let refused = lend_under(
            &record,
            LendAsk {
                basis: Some(sent),
                ..lend_ask(100)
            },
            &guards,
        )
        .unwrap_err();
        assert!(
            refused.word == words::LEND_WITHOUT_BASIS
                && refused.why.contains(KEY_LEND_NEEDS_BASIS.as_str()),
            "{refused}"
        );
    }
    assert_eq!(
        lend(
            &record,
            LendAsk {
                basis: Some(LendBasis::GuardRelaxed),
                ..lend_ask(100)
            }
        )
        .unwrap_err()
        .word,
        words::LEND_WITHOUT_BASIS,
        "the old signature: every guard on"
    );
    // The reveal's guard relaxed relaxes nothing of the lend.
    let only_reveal = LeavingGuards {
        reveal_needs_basis: false,
        ..LeavingGuards::DEFAULTS
    };
    assert_eq!(
        lend_under(
            &record,
            LendAsk {
                basis: None,
                ..lend_ask(100)
            },
            &only_reveal
        )
        .unwrap_err()
        .word,
        words::LEND_WITHOUT_BASIS
    );
    // The lend's guard handed in as relaxed: the lend goes, and its row and receipt say under which Setting.
    let relaxed = LeavingGuards {
        lend_needs_basis: false,
        ..LeavingGuards::DEFAULTS
    };
    let opened = lend_under(
        &record,
        LendAsk {
            basis: None,
            ..lend_ask(100)
        },
        &relaxed,
    )
    .unwrap();
    assert_eq!(
        opened.lend.basis.relaxed_setting(),
        Some(KEY_LEND_NEEDS_BASIS),
        "the row says under which Setting"
    );
    assert!(
        matches!(
            opened.receipt,
            CustodyReceipt::Lent {
                basis: LendBasis::GuardRelaxed,
                ..
            }
        ),
        "and so does the receipt"
    );
}
