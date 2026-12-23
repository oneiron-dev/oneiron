//! Auto-landing non-widening compiled pack upgrades: law of `can_auto_land` and catalogue move
//! invariants of `auto_land_upgrade`.

use super::{
    AutoLanded, PackState, PinChoice, Verdict, WORK_TEST_RUN, auto_land_upgrade, can_auto_land,
    grant_came_with, grant_counts, install_given, read_auto_landed, read_row, record_verdict,
    remove, row_key, switch_off,
};
use crate::declaration::{BodyForm, Declaration, FileDecl, Version};
use crate::tests::{apply, mail, place, refused_with, store_with_core};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::shipped_texts;
use core_rows::store::{Batch, Draft, Expected, KindDecl, ReaderRule, Shape, Want};
use proptest::prelude::*;

fn decl_with(major: u32, minor: u32, patch: u32, powers: u8, rule: ReaderRule) -> Declaration {
    let mut d = mail(Version::new(major, minor, patch));
    d.grant_asked.powers.clear();
    let pool = [
        Name::new("memory.read"),
        Name::new("memory.work"),
        Name::new("mail.message.send"),
    ];
    for (idx, power) in pool.iter().enumerate() {
        if (powers & (1 << idx)) != 0 {
            d.grant_asked.powers.insert(power.clone());
        }
    }
    let mut kind = KindDecl::new(Name::new("mail.note"), Name::new("mail.note"), Shape::Table);
    kind.readers = rule;
    d.kinds.push(kind);
    d
}

fn reader_rule_strategy() -> impl Strategy<Value = ReaderRule> {
    prop_oneof![
        Just(ReaderRule::Undeclared),
        Just(ReaderRule::AnyoneInThePlace),
        Just(ReaderRule::SubjectAndOwner),
        Just(ReaderRule::ReadersOfSources),
        Just(ReaderRule::Holders),
    ]
}

proptest! {
    /// Law of `can_auto_land`: irreflexive, asymmetric (no oscillation or downgrade), and never
    /// admits a non-empty `Widening` or loosened kind reader rule.
    #[test]
    fn can_auto_land_is_asymmetric_monotonic_and_never_widens(
        v1 in (0u32..4, 0u32..4, 0u32..4),
        v2 in (0u32..4, 0u32..4, 0u32..4),
        p1 in 0u8..8,
        p2 in 0u8..8,
        r1 in reader_rule_strategy(),
        r2 in reader_rule_strategy(),
    ) {
        let a = decl_with(v1.0, v1.1, v1.2, p1, r1);
        let b = decl_with(v2.0, v2.1, v2.2, p2, r2);
        prop_assert!(!can_auto_land(&a, &a), "same declaration never auto-lands");
        let ab = can_auto_land(&a, &b);
        let ba = can_auto_land(&b, &a);
        prop_assert!(!(ab && ba), "auto-land relation must be strictly asymmetric");
        if ab {
            prop_assert!(b.version > a.version);
            prop_assert!(super::widening(&a, &b).is_empty());
            prop_assert!(!super::kind_readers_widened(&a, &b));
        }
        if (p2 & !p1) != 0 {
            prop_assert!(!ab, "any newly asked power prevents auto-land");
        }
    }
}

#[test]
fn auto_land_moves_pin_keeps_grant_owes_test_run_and_records_transition() {
    let grant = Id::of(Purpose::new("test.pack.auto_land"), &[b"g1"]);
    let (store, mut w) = store_with_core();
    let v1 = mail(Version::new(1, 0, 0));
    let (_, b) = install_given(&store.snapshot(), &v1, false, place()).expect("installs active");
    apply(
        &mut w,
        grant_came_with(b, &v1.name, v1.content_hash(), grant),
    );
    apply(
        &mut w,
        record_verdict(
            &store.snapshot(),
            &v1.name,
            Verdict {
                hash: v1.content_hash(),
                passed: true,
            },
            place(),
        )
        .expect("verdict lands"),
    );

    let mut v2 = mail(Version::new(1, 1, 0));
    // Narrowing: drop a power from grant_asked.
    v2.grant_asked.powers.clear();
    let (record, batch) =
        auto_land_upgrade(&store.snapshot(), &v2, place()).expect("non-widening auto-lands");
    assert_eq!(
        record,
        AutoLanded {
            pack: v1.name.clone(),
            from: Version::new(1, 0, 0),
            to: Version::new(1, 1, 0),
        }
    );
    assert!(
        batch
            .wants
            .iter()
            .any(|want| matches!(want, Want::Owe { work, .. } if *work == WORK_TEST_RUN)),
        "new code still owes WORK_TEST_RUN"
    );
    apply(&mut w, batch);

    let view = store.snapshot();
    let (_, row) = read_row(&view, &v1.name).unwrap().unwrap();
    assert_eq!(row.pin_in_force(), Some(v2.pin()));
    assert_eq!(row.verdict, None, "verdict resets for the new code");
    assert!(
        row.held.contains_key(&v1.content_hash()),
        "old bytes stay (PK-1)"
    );
    assert!(
        grant_counts(&row, grant),
        "old pin Grant counts under new pin (PK-6)"
    );
    assert_eq!(read_auto_landed(&view), vec![record]);

    // Older and same versions are refused; pin never downgrades.
    refused_with(
        auto_land_upgrade(&view, &v1, place()),
        words::VERSION_NOT_NEWER,
    );
    refused_with(
        auto_land_upgrade(&view, &v2, place()),
        words::VERSION_NOT_NEWER,
    );
}

#[test]
fn auto_land_refuses_widening_owner_only_text_and_non_active_states() {
    let (store, mut w) = store_with_core();
    let mut v1 = mail(Version::new(1, 0, 0));
    let (text_kind, text_def) = shipped_texts(Name::new("mail.text"), &[]);
    v1.kinds.push(text_kind);
    v1.definitions
        .push(text_def.for_owners(Name::new("mail.policy.rules"), "rules.txt"));
    v1.files.push(FileDecl::of("rules.txt", b"original\n"));

    // Candidate cannot auto-land.
    let (_, b) = install_given(&store.snapshot(), &v1, true, place()).expect("installs candidate");
    apply(&mut w, b);
    let mut v2 = v1.clone();
    v2.version = Version::new(1, 1, 0);
    refused_with(
        auto_land_upgrade(&store.snapshot(), &v2, place()),
        words::UPGRADE_WAITS,
    );

    // Become Active.
    apply(
        &mut w,
        record_verdict(
            &store.snapshot(),
            &v1.name,
            Verdict {
                hash: v1.content_hash(),
                passed: true,
            },
            place(),
        )
        .unwrap(),
    );

    // Widening asks are refused.
    let mut wider = v2.clone();
    wider
        .grant_asked
        .powers
        .insert(Name::new("mail.message.send"));
    refused_with(
        auto_land_upgrade(&store.snapshot(), &wider, place()),
        words::UPGRADE_WAITS,
    );

    // Changing an Owner-only shipped text is refused.
    let mut text_changed = v2.clone();
    text_changed.files = vec![FileDecl::of("rules.txt", b"altered\n")];
    refused_with(
        auto_land_upgrade(&store.snapshot(), &text_changed, place()),
        words::UPGRADE_WAITS,
    );

    // Changing BodyForm is refused.
    let mut no_body = v2.clone();
    no_body.body = BodyForm::None;
    no_body.verbs.clear();
    no_body.hooks.clear();
    no_body.jobs.clear();
    no_body.words.role_presets.clear();
    refused_with(
        auto_land_upgrade(&store.snapshot(), &no_body, place()),
        words::UPGRADE_WAITS,
    );

    // Split pins (C76) are refused.
    let (found, mut row) = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();
    let mut alt = v1.clone();
    alt.version = Version::new(1, 0, 1);
    row.apart = Some(PinChoice::first(alt.pin()));
    let key = row_key(&v1.name);
    apply(
        &mut w,
        Batch::new()
            .expect(key.clone(), Expected::Version(found.version()))
            .put(Draft::of(key, super::KIND_CATALOGUE, place(), &row)),
    );
    refused_with(
        auto_land_upgrade(&store.snapshot(), &v2, place()),
        words::UPGRADE_WAITS,
    );

    // Restore clean row, then switch off and remove: neither Off nor Removed auto-lands.
    let (found, mut row) = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();
    row.apart = None;
    let key = row_key(&v1.name);
    apply(
        &mut w,
        Batch::new()
            .expect(key.clone(), Expected::Version(found.version()))
            .put(Draft::of(key, super::KIND_CATALOGUE, place(), &row)),
    );
    apply(
        &mut w,
        switch_off(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    assert_eq!(
        read_row(&store.snapshot(), &v1.name)
            .unwrap()
            .unwrap()
            .1
            .state,
        PackState::Off
    );
    refused_with(
        auto_land_upgrade(&store.snapshot(), &v2, place()),
        words::UPGRADE_WAITS,
    );
    apply(
        &mut w,
        remove(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    refused_with(
        auto_land_upgrade(&store.snapshot(), &v2, place()),
        words::UPGRADE_WAITS,
    );
}
