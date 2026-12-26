//! Auto-landing non-widening compiled pack upgrades: law of `can_auto_land` and catalogue move
//! invariants of `auto_land_upgrade`.

use super::{
    AutoLanded, BodyHere, CatalogueMerge, CatalogueRow, Here, PackState, PinChoice, Verdict,
    WORK_TEST_RUN, accept_declared, accept_non_widening, accept_upgrade_given,
    apply_proved_to_auto_landed, auto_land_upgrade, can_auto_land, carry_give, drop_upgrade,
    grant_came_with, grant_counts, here, install_given, is_non_widening_over_proved,
    merge_catalogue_rows, pick, project_auto_landed_commit, project_auto_landed_to_proved,
    proved_by_installs, read_auto_landed, read_body, read_row, record_verdict, remove, row_key,
    row_written, switch_off, switch_on, upgrade, upgrade_asks, write,
};
use crate::declaration::{BodyForm, Declaration, FileDecl, Version};
use crate::tests::{apply, installer, mail, place, refused_with, store_with_core};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::shipped_texts;
use core_rows::scope::Moment;
use core_rows::store::{
    Batch, Draft, Expected, KindDecl, ReaderRule, Row, Shape, Stamp, View, Want,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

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

fn table_reader_rule_strategy() -> impl Strategy<Value = ReaderRule> {
    prop_oneof![
        Just(ReaderRule::Undeclared),
        Just(ReaderRule::AnyoneInThePlace),
        Just(ReaderRule::ReadersOfSources),
    ]
}

proptest! {
    /// PK-7 projection law: an unproved widening pin is never projected or accepted as non-widening
    /// over a proved base, while a genuine non-widening auto-landed row's state mutations always
    /// project to a `proved_by_installs` row that applies cleanly to another auto-landed peer.
    #[test]
    fn project_auto_landed_preserves_pk7_and_blocks_widening(
        p1 in 0u8..8,
        p2 in 0u8..8,
        r1 in table_reader_rule_strategy(),
        r2 in table_reader_rule_strategy(),
    ) {
        let v1 = decl_with(1, 0, 0, p1, r1);
        let v2 = decl_with(1, 1, 0, p2, r2);
        let (store, mut w) = store_with_core();
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, b);
        let key = row_key(&v1.name);
        let saved_proved = store.snapshot().get(&key).unwrap();
        let pins = BTreeSet::from([v1.content_hash().0]);

        if can_auto_land(&v1, &v2) {
            let (_, auto_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
            apply(&mut w, auto_b);
            let peer_v2 = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();
            // Right after auto-land, no replicated field changed relative to `saved_proved`.
            prop_assert!(is_non_widening_over_proved(&key, &peer_v2.0, &saved_proved, &pins));
            prop_assert_eq!(
                project_auto_landed_to_proved(&key, &peer_v2.0, &saved_proved, &pins),
                None
            );

            apply(&mut w, switch_off(&store.snapshot(), &v1.name, place()).unwrap());
            let off_row = store.snapshot().get(&key).unwrap();
            let projected = project_auto_landed_to_proved(&key, &off_row, &saved_proved, &pins)
                .expect("switch_off after non-widening auto-land must project");
            prop_assert!(proved_by_installs(&key, &projected, &pins));
            let proj_body = read_body(&projected.body).unwrap();
            prop_assert_eq!(&proj_body.choice.pin, &v1.pin());
            prop_assert_eq!(proj_body.state, PackState::Off);

            let saved_body = read_body(&saved_proved.body).unwrap();
            let applied =
                apply_proved_to_auto_landed(&peer_v2.1, peer_v2.0.stamp, &proj_body, &saved_body)
                    .expect("projected Off applies to auto-landed peer");
            prop_assert_eq!(applied.choice.pin, v2.pin());
            prop_assert_eq!(applied.state, PackState::Off);
        } else {
            // Craft an unproved widening row at `v2`: projection must refuse it (PK-7).
            let mut tampered = read_body(&saved_proved.body).unwrap();
            tampered.held.insert(v2.content_hash(), v2.encode());
            tampered.choice = tampered.choice.then(v2.pin());
            tampered.state = PackState::Off;
            let tampered_row = Row::new(
                saved_proved.kind.clone(),
                saved_proved.place,
                saved_proved.stamp,
                postcard::to_allocvec(&tampered).unwrap(),
            );
            prop_assert!(!is_non_widening_over_proved(&key, &tampered_row, &saved_proved, &pins));
            prop_assert_eq!(
                project_auto_landed_to_proved(&key, &tampered_row, &saved_proved, &pins),
                None
            );
        }
    }
}

#[test]
fn project_and_apply_replicate_state_upgrade_and_verdict_without_leaking_unproved_pin() {
    let grant = Id::of(Purpose::new("test.pack.auto_land"), &[b"g-proj"]);
    let (store, mut w) = store_with_core();
    let v1 = mail(Version::new(1, 0, 0));
    let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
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
        .unwrap(),
    );
    let key = row_key(&v1.name);
    let mut saved_proved = store.snapshot().get(&key).unwrap();
    let mut pins = BTreeSet::from([v1.content_hash().0]);

    let v2 = mail(Version::new(1, 1, 0));
    let (_, b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
    apply(&mut w, b);
    let peer_initial = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();

    // Local verdict for auto-landed `v2` does not bump or alter `saved_proved`.
    apply(
        &mut w,
        record_verdict(
            &store.snapshot(),
            &v1.name,
            Verdict {
                hash: v2.content_hash(),
                passed: true,
            },
            place(),
        )
        .unwrap(),
    );
    let after_v2_verdict = store.snapshot().get(&key).unwrap();
    assert_eq!(
        project_auto_landed_to_proved(&key, &after_v2_verdict, &saved_proved, &pins),
        None
    );

    // Two-step `upgrade(v3)` + `record_verdict(v3)` replicate once `ACT_INSTALL(v3)` is in `pins`.
    let mut v3 = mail(Version::new(1, 2, 0));
    v3.grant_asked.powers.insert(Name::new("mail.message.send"));
    let (_, b) = upgrade(&store.snapshot(), &v3, place()).unwrap();
    apply(&mut w, b);
    let after_upgrade = store.snapshot().get(&key).unwrap();
    // Without `v3` in `pins`, projection refuses (PK-7).
    assert_eq!(
        project_auto_landed_to_proved(&key, &after_upgrade, &saved_proved, &pins),
        None
    );
    pins.insert(v3.content_hash().0);
    saved_proved = project_auto_landed_to_proved(&key, &after_upgrade, &saved_proved, &pins)
        .expect("proved v3 upgrade projects");
    assert!(proved_by_installs(&key, &saved_proved, &pins));
    let up_body = read_body(&saved_proved.body).unwrap();
    assert_eq!(up_body.choice.pin, v1.pin());
    assert_eq!(up_body.upgrade.as_ref().map(|u| &u.pin), Some(&v3.pin()));
    assert!(up_body.held.contains_key(&v3.content_hash()));
    assert!(!up_body.held.contains_key(&v2.content_hash()));

    apply(
        &mut w,
        record_verdict(
            &store.snapshot(),
            &v1.name,
            Verdict {
                hash: v3.content_hash(),
                passed: true,
            },
            place(),
        )
        .unwrap(),
    );
    let after_v3_verdict = store.snapshot().get(&key).unwrap();
    let prev_saved_body = read_body(&saved_proved.body).unwrap();
    saved_proved = project_auto_landed_to_proved(&key, &after_v3_verdict, &saved_proved, &pins)
        .expect("v3 verdict projects");
    let v3_verd_body = read_body(&saved_proved.body).unwrap();
    assert_eq!(
        v3_verd_body.upgrade.as_ref().and_then(|u| u.verdict),
        Some(Verdict {
            hash: v3.content_hash(),
            passed: true,
        })
    );
    let applied_peer = apply_proved_to_auto_landed(
        &peer_initial.1,
        peer_initial.0.stamp,
        &v3_verd_body,
        &prev_saved_body,
    )
    .expect("peer auto-land row adopts v3 upgrade + verdict");
    assert_eq!(applied_peer.choice.pin, v2.pin());
    assert!(grant_counts(&applied_peer, grant));
    assert_eq!(
        applied_peer.upgrade.as_ref().and_then(|u| u.verdict),
        Some(Verdict {
            hash: v3.content_hash(),
            passed: true,
        })
    );

    // `drop_upgrade`, `switch_off`, `switch_on`, and `remove` all project cleanly.
    apply(
        &mut w,
        drop_upgrade(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    saved_proved = project_auto_landed_to_proved(
        &key,
        &store.snapshot().get(&key).unwrap(),
        &saved_proved,
        &pins,
    )
    .expect("drop_upgrade projects");
    assert!(read_body(&saved_proved.body).unwrap().upgrade.is_none());

    apply(
        &mut w,
        switch_off(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    saved_proved = project_auto_landed_to_proved(
        &key,
        &store.snapshot().get(&key).unwrap(),
        &saved_proved,
        &pins,
    )
    .expect("switch_off projects");
    assert_eq!(read_body(&saved_proved.body).unwrap().state, PackState::Off);

    apply(
        &mut w,
        switch_on(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    saved_proved = project_auto_landed_to_proved(
        &key,
        &store.snapshot().get(&key).unwrap(),
        &saved_proved,
        &pins,
    )
    .expect("switch_on projects");
    assert_eq!(
        read_body(&saved_proved.body).unwrap().state,
        PackState::Active
    );

    apply(
        &mut w,
        remove(&store.snapshot(), &v1.name, place()).unwrap(),
    );
    saved_proved = project_auto_landed_to_proved(
        &key,
        &store.snapshot().get(&key).unwrap(),
        &saved_proved,
        &pins,
    )
    .expect("remove projects");
    assert_eq!(
        read_body(&saved_proved.body).unwrap().state,
        PackState::Removed
    );
}

/// Finding 1: installing `v1` with `carry_give` (populated `saved_body.gives[base_hash]`) and/or a
/// pre-existing staged `upgrade` on `saved_body`, then auto-landing `v2` and recording `v2`'s local
/// test verdict, must NOT spuriously project a rewrite of `proved_catalogue`.
#[test]
fn project_auto_landed_preserves_base_give_and_staged_upgrade_across_local_verdict() {
    let key = row_key(&Name::new("mail"));

    // Case A: `v1` with `carry_give` + strictly newer staged `upgrade(v3)` (`1.2.0 > 1.1.0`).
    {
        let (store, mut w) = store_with_core();
        let v1 = mail(Version::new(1, 0, 0));
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, carry_give(b, &v1, installer(), true));

        let mut v3 = mail(Version::new(1, 2, 0));
        v3.grant_asked.powers.insert(Name::new("mail.message.send"));
        let (_, up_b) = upgrade(&store.snapshot(), &v3, place()).unwrap();
        apply(&mut w, carry_give(up_b, &v3, installer(), true));

        let saved_proved = store.snapshot().get(&key).unwrap();
        let saved_body = read_body(&saved_proved.body).unwrap();
        assert!(saved_body.gives.contains_key(&v1.content_hash()));
        assert!(saved_body.gives.contains_key(&v3.content_hash()));
        assert_eq!(saved_body.upgrade.as_ref().map(|u| &u.pin), Some(&v3.pin()));

        let pins = BTreeSet::from([v1.content_hash().0, v3.content_hash().0]);
        let v2 = mail(Version::new(1, 1, 0));
        let (_, al_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
        apply(&mut w, al_b);

        // Local verdict on `v2` must produce no projected rewrite.
        apply(
            &mut w,
            record_verdict(
                &store.snapshot(),
                &v1.name,
                Verdict {
                    hash: v2.content_hash(),
                    passed: true,
                },
                place(),
            )
            .unwrap(),
        );
        let after_verdict = store.snapshot().get(&key).unwrap();
        assert_eq!(
            project_auto_landed_to_proved(&key, &after_verdict, &saved_proved, &pins),
            None,
            "local verdict on v2 must not rewrite proved_catalogue"
        );

        // `switch_off` projects `Off` while keeping `gives[v1]` and staged `upgrade(v3)` intact.
        apply(
            &mut w,
            switch_off(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let off_row = store.snapshot().get(&key).unwrap();
        let projected_off = project_auto_landed_to_proved(&key, &off_row, &saved_proved, &pins)
            .expect("switch_off projects");
        let off_body = read_body(&projected_off.body).unwrap();
        assert_eq!(off_body.state, PackState::Off);
        assert_eq!(
            off_body.gives.get(&v1.content_hash()),
            saved_body.gives.get(&v1.content_hash())
        );
        assert_eq!(
            off_body.gives.get(&v3.content_hash()),
            saved_body.gives.get(&v3.content_hash())
        );
        assert_eq!(off_body.upgrade, saved_body.upgrade);

        // Back to Active, then explicit `drop_upgrade` DOES project `upgrade: None` while keeping `gives[v1]`.
        apply(
            &mut w,
            switch_on(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let before_drop = store.snapshot().get(&key).unwrap();
        apply(
            &mut w,
            drop_upgrade(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let after_drop = store.snapshot().get(&key).unwrap();
        let dropped =
            project_auto_landed_commit(&key, Some(&before_drop), &after_drop, &saved_proved, &pins)
                .expect("explicit drop_upgrade projects");
        let dropped_body = read_body(&dropped.body).unwrap();
        assert!(dropped_body.upgrade.is_none());
        assert_eq!(
            dropped_body.gives.get(&v1.content_hash()),
            saved_body.gives.get(&v1.content_hash())
        );

        // Even if `previous` already had `upgrade: None` (legacy cleared auto-land), a local verdict
        // via `project_auto_landed_commit` still preserves `saved_proved`'s staged upgrade and
        // returns `None`.
        assert_eq!(
            project_auto_landed_commit(&key, Some(&after_drop), &after_drop, &saved_proved, &pins),
            None,
            "commit where previous already had no upgrade must not drop saved_body.upgrade"
        );

        // `remove` clears both `gives` and `upgrade`.
        apply(
            &mut w,
            remove(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let removed_row = store.snapshot().get(&key).unwrap();
        let proj_removed = project_auto_landed_to_proved(&key, &removed_row, &saved_proved, &pins)
            .expect("remove projects");
        let rem_body = read_body(&proj_removed.body).unwrap();
        assert_eq!(rem_body.state, PackState::Removed);
        assert!(rem_body.gives.is_empty());
        assert!(rem_body.upgrade.is_none());
    }

    // Case B: `v1` with `carry_give` + staged `upgrade(v1_5)` (`1.0.5 <= 1.1.0`), which
    // `auto_land_upgrade(v2)` drops locally. `project_auto_landed_to_proved` must still preserve
    // `saved_body.upgrade` (and its bytes & give) and return `None` on `record_verdict(v2)`.
    {
        let (store, mut w) = store_with_core();
        let v1 = mail(Version::new(1, 0, 0));
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, carry_give(b, &v1, installer(), true));

        let mut v1_5 = mail(Version::new(1, 0, 5));
        v1_5.grant_asked
            .powers
            .insert(Name::new("mail.message.send"));
        let (_, up_b) = upgrade(&store.snapshot(), &v1_5, place()).unwrap();
        apply(&mut w, carry_give(up_b, &v1_5, installer(), true));

        let saved_proved = store.snapshot().get(&key).unwrap();
        let saved_body = read_body(&saved_proved.body).unwrap();
        let pins = BTreeSet::from([v1.content_hash().0, v1_5.content_hash().0]);

        let v2 = mail(Version::new(1, 1, 0));
        let (_, al_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
        apply(&mut w, al_b);
        assert!(
            read_row(&store.snapshot(), &v1.name)
                .unwrap()
                .unwrap()
                .1
                .upgrade
                .is_none()
        );

        apply(
            &mut w,
            record_verdict(
                &store.snapshot(),
                &v1.name,
                Verdict {
                    hash: v2.content_hash(),
                    passed: true,
                },
                place(),
            )
            .unwrap(),
        );
        let after_verdict = store.snapshot().get(&key).unwrap();
        assert_eq!(
            project_auto_landed_to_proved(&key, &after_verdict, &saved_proved, &pins),
            None,
            "verdict after auto_land cleared <=v2 staged upgrade must not rewrite proved_catalogue"
        );

        apply(
            &mut w,
            switch_off(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let off_row = store.snapshot().get(&key).unwrap();
        let projected_off = project_auto_landed_to_proved(&key, &off_row, &saved_proved, &pins)
            .expect("switch_off projects");
        let off_body = read_body(&projected_off.body).unwrap();
        assert_eq!(off_body.state, PackState::Off);
        assert_eq!(off_body.upgrade, saved_body.upgrade);
        assert_eq!(off_body.gives, saved_body.gives);
        assert_eq!(off_body.held, saved_body.held);
    }

    // Case C (fix-hold-3 Finding 1): Peer B auto-lands `v2` (`1.2.0`) over `v1` (`1.0.0`),
    // receives Peer A's legal widening `v1_1` (`1.1.0 <= 1.2.0`) staged via `pack.upgrade`
    // (copied onto Peer B's `v2` row by `apply_proved_to_auto_landed`), and the Owner runs
    // `drop_upgrade` (`previous.upgrade == Some(v1_1)` -> `current.upgrade == None`).
    // `project_auto_landed_commit` must trust `previous` and project `upgrade: None` rather than
    // swallowing the drop because `1.1.0 <= 1.2.0`.
    {
        let (store, mut w) = store_with_core();
        let v1 = mail(Version::new(1, 0, 0));
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, carry_give(b, &v1, installer(), true));

        let v1_row = store.snapshot().get(&key).unwrap();
        let v1_body = read_body(&v1_row.body).unwrap();

        let v2 = mail(Version::new(1, 2, 0));
        let (_, al_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
        apply(&mut w, al_b);

        // Simulate Peer A staging widening `v1_1` (`1.1.0 > 1.0.0`) on `v1`.
        let (peer_store, mut peer_w) = store_with_core();
        let (_, pb) = install_given(&peer_store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut peer_w, carry_give(pb, &v1, installer(), true));
        let mut v1_1 = mail(Version::new(1, 1, 0));
        v1_1.grant_asked
            .powers
            .insert(Name::new("mail.message.send"));
        let (_, up_b) = upgrade(&peer_store.snapshot(), &v1_1, place()).unwrap();
        apply(&mut peer_w, carry_give(up_b, &v1_1, installer(), true));
        let saved_proved = peer_store.snapshot().get(&key).unwrap();
        let saved_body = read_body(&saved_proved.body).unwrap();
        assert_eq!(
            saved_body.upgrade.as_ref().map(|u| &u.pin),
            Some(&v1_1.pin())
        );

        let local_row = store.snapshot().get(&key).unwrap();
        let local_body = read_body(&local_row.body).unwrap();
        let merged_local =
            apply_proved_to_auto_landed(&local_body, local_row.stamp, &saved_body, &v1_body)
                .expect("apply_proved_to_auto_landed copies v1_1 onto v2");
        assert_eq!(
            merged_local.upgrade.as_ref().map(|u| &u.pin),
            Some(&v1_1.pin())
        );
        apply(
            &mut w,
            Batch::new()
                .expect(key.clone(), Expected::Version(local_row.version()))
                .put(Draft::of(
                    key.clone(),
                    super::KIND_CATALOGUE,
                    place(),
                    &merged_local,
                )),
        );

        let pins = BTreeSet::from([v1.content_hash().0, v1_1.content_hash().0]);
        let before_drop = store.snapshot().get(&key).unwrap();
        apply(
            &mut w,
            drop_upgrade(&store.snapshot(), &v1.name, place()).unwrap(),
        );
        let after_drop = store.snapshot().get(&key).unwrap();
        let dropped =
            project_auto_landed_commit(&key, Some(&before_drop), &after_drop, &saved_proved, &pins)
                .expect("explicit drop_upgrade of <=v2 staged upgrade must project");
        let dropped_body = read_body(&dropped.body).unwrap();
        assert!(
            dropped_body.upgrade.is_none(),
            "projected proved_catalogue must clear upgrade"
        );
        assert_eq!(
            dropped_body.gives.get(&v1.content_hash()),
            saved_body.gives.get(&v1.content_hash())
        );
        assert!(!dropped_body.gives.contains_key(&v1_1.content_hash()));
        assert!(!dropped_body.held.contains_key(&v1_1.content_hash()));
    }
}

/// Fix-hold-4 Finding 3: a chained `auto_land_upgrade` clears a staged widening upgrade not newer
/// than its own version AND advances `choice.pin`, whereas `drop_upgrade` never changes
/// `choice.pin`. `project_auto_landed_commit` must not misread either chained auto-land as an
/// Owner drop (`upgrade: None`).
#[test]
fn chained_auto_land_does_not_project_owner_drop_of_staged_upgrade() {
    let key = row_key(&Name::new("mail"));

    // Case 1: v2 (1.2.0) auto-landed with staged widening 1.1.0, then 1.3.0 auto-lands.
    {
        let (store, mut w) = store_with_core();
        let v1 = mail(Version::new(1, 0, 0));
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, carry_give(b, &v1, installer(), true));

        let v1_row = store.snapshot().get(&key).unwrap();
        let v1_body = read_body(&v1_row.body).unwrap();

        let v2 = mail(Version::new(1, 2, 0));
        let (_, al_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
        apply(&mut w, al_b);

        let (peer_store, mut peer_w) = store_with_core();
        let (_, pb) = install_given(&peer_store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut peer_w, carry_give(pb, &v1, installer(), true));
        let mut v1_1 = mail(Version::new(1, 1, 0));
        v1_1.grant_asked
            .powers
            .insert(Name::new("mail.message.send"));
        let (_, up_b) = upgrade(&peer_store.snapshot(), &v1_1, place()).unwrap();
        apply(&mut peer_w, carry_give(up_b, &v1_1, installer(), true));
        let saved_proved = peer_store.snapshot().get(&key).unwrap();
        let saved_body = read_body(&saved_proved.body).unwrap();

        let local_row = store.snapshot().get(&key).unwrap();
        let local_body = read_body(&local_row.body).unwrap();
        let merged_local =
            apply_proved_to_auto_landed(&local_body, local_row.stamp, &saved_body, &v1_body)
                .expect("apply_proved_to_auto_landed copies v1_1 onto v2");
        apply(
            &mut w,
            Batch::new()
                .expect(key.clone(), Expected::Version(local_row.version()))
                .put(Draft::of(
                    key.clone(),
                    super::KIND_CATALOGUE,
                    place(),
                    &merged_local,
                )),
        );

        let before_chain = store.snapshot().get(&key).unwrap();
        let v1_3 = mail(Version::new(1, 3, 0));
        let (_, chain_b) = auto_land_upgrade(&store.snapshot(), &v1_3, place()).unwrap();
        apply(&mut w, chain_b);
        let after_chain = store.snapshot().get(&key).unwrap();
        assert!(read_body(&after_chain.body).unwrap().upgrade.is_none());

        let pins = BTreeSet::from([v1.content_hash().0, v1_1.content_hash().0]);
        let projected = project_auto_landed_commit(
            &key,
            Some(&before_chain),
            &after_chain,
            &saved_proved,
            &pins,
        );
        assert!(
            projected
                .as_ref()
                .is_none_or(|row| read_body(&row.body).unwrap().upgrade == saved_body.upgrade),
            "chained 1.3.0 auto-land over v2 with staged 1.1.0 must never project upgrade: None"
        );
        assert_eq!(projected, None);
    }

    // Case 2: v2 (1.2.0) auto-landed with staged widening 1.5.0, then 1.6.0 auto-lands.
    {
        let (store, mut w) = store_with_core();
        let v1 = mail(Version::new(1, 0, 0));
        let (_, b) = install_given(&store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut w, carry_give(b, &v1, installer(), true));

        let v1_row = store.snapshot().get(&key).unwrap();
        let v1_body = read_body(&v1_row.body).unwrap();

        let v2 = mail(Version::new(1, 2, 0));
        let (_, al_b) = auto_land_upgrade(&store.snapshot(), &v2, place()).unwrap();
        apply(&mut w, al_b);

        let (peer_store, mut peer_w) = store_with_core();
        let (_, pb) = install_given(&peer_store.snapshot(), &v1, false, place()).unwrap();
        apply(&mut peer_w, carry_give(pb, &v1, installer(), true));
        let mut v1_5 = mail(Version::new(1, 5, 0));
        v1_5.grant_asked
            .powers
            .insert(Name::new("mail.message.send"));
        let (_, up_b) = upgrade(&peer_store.snapshot(), &v1_5, place()).unwrap();
        apply(&mut peer_w, carry_give(up_b, &v1_5, installer(), true));
        let saved_proved = peer_store.snapshot().get(&key).unwrap();
        let saved_body = read_body(&saved_proved.body).unwrap();

        let local_row = store.snapshot().get(&key).unwrap();
        let local_body = read_body(&local_row.body).unwrap();
        let merged_local =
            apply_proved_to_auto_landed(&local_body, local_row.stamp, &saved_body, &v1_body)
                .expect("apply_proved_to_auto_landed copies v1_5 onto v2");
        apply(
            &mut w,
            Batch::new()
                .expect(key.clone(), Expected::Version(local_row.version()))
                .put(Draft::of(
                    key.clone(),
                    super::KIND_CATALOGUE,
                    place(),
                    &merged_local,
                )),
        );

        let before_chain = store.snapshot().get(&key).unwrap();
        let v1_6 = mail(Version::new(1, 6, 0));
        let (_, chain_b) = auto_land_upgrade(&store.snapshot(), &v1_6, place()).unwrap();
        apply(&mut w, chain_b);
        let after_chain = store.snapshot().get(&key).unwrap();
        assert!(read_body(&after_chain.body).unwrap().upgrade.is_none());

        let pins = BTreeSet::from([v1.content_hash().0, v1_5.content_hash().0]);
        let projected = project_auto_landed_commit(
            &key,
            Some(&before_chain),
            &after_chain,
            &saved_proved,
            &pins,
        );
        assert!(
            projected
                .as_ref()
                .is_none_or(|row| read_body(&row.body).unwrap().upgrade == saved_body.upgrade),
            "chained 1.6.0 auto-land over v2 with staged 1.5.0 must never project upgrade: None"
        );
        assert_eq!(projected, None);
    }
}

fn apply_merge_result(local: &Row, arriving: &Row) -> Row {
    match merge_catalogue_rows(local, arriving).expect("same pack merges") {
        CatalogueMerge::KeepLocal => local.clone(),
        CatalogueMerge::TakeArriving => arriving.clone(),
        CatalogueMerge::Merged(row) => row,
    }
}

fn synth_catalogue_row(
    choice: PinChoice,
    apart: Option<PinChoice>,
    decls: &[&Declaration],
    state: PackState,
    when: u64,
    machine_byte: u8,
) -> Row {
    let mut held = std::collections::BTreeMap::new();
    let mut in_force = Vec::new();
    for d in decls {
        held.insert(d.content_hash(), d.encode());
        in_force.push(d.content_hash());
    }
    let body = CatalogueRow {
        choice,
        apart,
        held,
        state,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force,
        fills_since: Default::default(),
        extra_apart: Vec::new(),
    };
    let who = Id::of(Purpose::new("test.pack.merge"), &[&[machine_byte]]);
    let stamp = Stamp {
        who,
        when: Moment(when),
        basis: who,
        machine: who,
    };
    Row::new(
        super::KIND_CATALOGUE,
        place(),
        stamp,
        postcard::to_allocvec(&body).unwrap(),
    )
}

proptest! {
    #[test]
    fn three_way_concurrent_catalogue_merge_preserves_all_maximal_branches(
        times in prop::array::uniform3(1u64..100),
    ) {
        let [a, b, c, d] = [1, 2, 3, 4].map(|v| mail(Version::new(v, 0, 0)));
        let [ca, cb, cc] = [&a, &b, &c].map(|decl| PinChoice::first(decl.pin()));
        let ra = synth_catalogue_row(ca.clone(), None, &[&a], PackState::Active, times[0], 1);
        let rb = synth_catalogue_row(cb.clone(), None, &[&b], PackState::Active, times[1], 2);
        let rc = synth_catalogue_row(cc.clone(), None, &[&c], PackState::Active, times[2], 3);

        let abc = apply_merge_result(&apply_merge_result(&ra, &rb), &rc);
        let split = read_body(&abc.body).unwrap();
        prop_assert_eq!(super::catalogue_choices(&split), vec![cc, cb, ca]);
        prop_assert_eq!(split.pin_in_force(), None);
        for (x, y, z) in [(&ra, &rb, &rc), (&ra, &rc, &rb), (&rb, &rc, &ra)] {
            let xy = apply_merge_result(x, y);
            prop_assert_eq!(&apply_merge_result(y, x), &xy);
            prop_assert_eq!(&apply_merge_result(&xy, z), &abc);
            prop_assert_eq!(&apply_merge_result(z, &xy), &abc);
            prop_assert_eq!(&apply_merge_result(&abc, z), &abc);
        }

        let choice = PinChoice { pin: d.pin(), saw: BTreeSet::from([a.pin(), b.pin(), c.pin()]) };
        let resolved = synth_catalogue_row(
            choice.clone(), None, &[&a, &b, &c, &d], PackState::Active, 100, 4,
        );
        let joined = apply_merge_result(&abc, &resolved);
        let body = read_body(&joined.body).unwrap();
        prop_assert_eq!(super::catalogue_choices(&body), vec![choice]);
        prop_assert!(body.apart.is_none());
        prop_assert_eq!(body.pin_in_force(), Some(d.pin()));
    }
}

#[test]
fn original_catalogue_layouts_round_trip_and_an_extended_row_must_be_complete() {
    let [a, b, c] = [1, 2, 3].map(|v| mail(Version::new(v, 0, 0)));
    let [ca, cb, cc] = [&a, &b, &c].map(|decl| PinChoice::first(decl.pin()));
    let single = synth_catalogue_row(ca, None, &[&a], PackState::Active, 1, 1);
    let pair = synth_catalogue_row(cc, Some(cb), &[&b, &c], PackState::Active, 2, 2);
    for row in [&single, &pair] {
        let body = read_body(&row.body).unwrap();
        let original = postcard::to_allocvec(&(
            &body.choice,
            &body.apart,
            &body.held,
            body.state,
            body.verdict,
            &body.upgrade,
            &body.gives,
            &body.came_with,
            &body.in_force,
            &body.fills_since,
        ))
        .unwrap();
        assert!(body.extra_apart.is_empty());
        assert_eq!(row.body, original);
        assert_eq!(read_body(&original), Some(body));
    }
    let extended = apply_merge_result(&pair, &single);
    let body = read_body(&extended.body).unwrap();
    let tail = postcard::to_allocvec(&body.extra_apart).unwrap();
    let cut = extended.body.len() - tail.len();
    assert_eq!(read_body(&extended.body[..cut]), None);
}

#[test]
fn a_pick_of_two_branches_keeps_the_third_and_only_their_common_pin_in_force() {
    let [base, fork, a, b, c] = [1, 2, 3, 4, 5].map(|v| mail(Version::new(v, 0, 0)));
    let root = PinChoice::first(base.pin());
    let shared = root.then(fork.pin());
    let ca = root.then(a.pin());
    let cb = shared.then(b.pin());
    let cc = shared.then(c.pin());
    let single = synth_catalogue_row(ca.clone(), None, &[&base, &a], PackState::Active, 1, 1);
    let pair = synth_catalogue_row(
        cc.clone(),
        Some(cb.clone()),
        &[&base, &fork, &b, &c],
        PackState::Active,
        2,
        2,
    );
    let split = apply_merge_result(&pair, &single);
    let body = read_body(&split.body).unwrap();
    assert_eq!(body.pin_in_force(), Some(base.pin()));
    let picked = pick(&c.pin(), &cb, &cc).unwrap();
    let partial = synth_catalogue_row(
        picked.clone(),
        None,
        &[&base, &fork, &b, &c],
        PackState::Active,
        3,
        3,
    );
    let joined = apply_merge_result(&partial, &split);
    let body = read_body(&joined.body).unwrap();
    assert_eq!(super::catalogue_choices(&body), vec![picked, ca]);
    assert_eq!(body.pin_in_force(), Some(base.pin()));
}

proptest! {
    /// Law of C76 `merge_catalogue_rows`: idempotent, commutative, absorptive, never drops `apart`
    /// when a descendant saw only one branch, and resolves split-pin only when a pick saw both.
    #[test]
    fn merge_catalogue_rows_is_commutative_idempotent_absorptive_and_preserves_split_pin(
        shape_a in 0u8..6,
        shape_b in 0u8..6,
        state_a in 0u8..3,
        state_b in 0u8..3,
        when_a in 10u64..100,
        when_b in 10u64..100,
        m_a in 0u8..3,
        m_b in 0u8..3,
    ) {
        let v1 = mail(Version::new(1, 0, 0));
        let v2 = mail(Version::new(1, 1, 0));
        let v3 = mail(Version::new(1, 2, 0));
        let v4 = mail(Version::new(1, 3, 0));
        let c1 = PinChoice::first(v1.pin());
        let c2 = c1.then(v2.pin());
        let c3 = c1.then(v3.pin());
        let c4 = c2.then(v4.pin());
        let c_pick = pick(&v3.pin(), &c2, &c3).unwrap();

        let state_of = |s: u8| match s {
            0 => PackState::Active,
            1 => PackState::Off,
            _ => PackState::Removed,
        };
        let make = |shape: u8, state: u8, when: u64, m: u8| match shape {
            0 => synth_catalogue_row(c1.clone(), None, &[&v1], state_of(state), when, m),
            1 => synth_catalogue_row(c2.clone(), None, &[&v1, &v2], state_of(state), when, m),
            2 => synth_catalogue_row(c3.clone(), None, &[&v1, &v3], state_of(state), when, m),
            3 => synth_catalogue_row(c4.clone(), None, &[&v1, &v2, &v4], state_of(state), when, m),
            4 => synth_catalogue_row(
                c2.clone(),
                Some(c3.clone()),
                &[&v1, &v2, &v3],
                state_of(state),
                when,
                m,
            ),
            _ => synth_catalogue_row(
                c_pick.clone(),
                None,
                &[&v1, &v2, &v3],
                state_of(state),
                when,
                m,
            ),
        };
        let a = make(shape_a, state_a, when_a, m_a);
        let b = make(shape_b, state_b, when_b, m_b);

        // Idempotence
        prop_assert_eq!(apply_merge_result(&a, &a), a.clone());
        // Commutativity (exact Row equality, body and stamp)
        let ab = apply_merge_result(&a, &b);
        let ba = apply_merge_result(&b, &a);
        prop_assert_eq!(&ab, &ba, "C76 catalogue merge must be commutative");
        // Absorption
        prop_assert_eq!(apply_merge_result(&ab, &a), ab.clone());
        prop_assert_eq!(apply_merge_result(&ab, &b), ab.clone());

        // Specific C76 invariants
        let body = read_body(&ab.body).unwrap();
        if (shape_a == 4 && shape_b == 3) || (shape_a == 3 && shape_b == 4) {
            prop_assert!(body.apart.is_some(), "v4 that never saw v3 must not drop apart");
            prop_assert_eq!(body.pin_in_force(), Some(v1.pin()));
        }
        if (shape_a == 1 && shape_b == 2) || (shape_a == 2 && shape_b == 1) {
            prop_assert!(body.apart.is_some(), "concurrent v2 and v3 must enter split-pin");
            prop_assert_eq!(body.pin_in_force(), Some(v1.pin()));
        }
        if (shape_a == 4 && shape_b == 5) || (shape_a == 5 && shape_b == 4) {
            prop_assert!(body.apart.is_none(), "pick seeing both v2 and v3 resolves split-pin");
            prop_assert_eq!(body.pin_in_force(), Some(v3.pin()));
        }
    }
}

proptest! {
    /// Law of ONE judge: for every pair of same-pack strictly-newer declarations,
    /// `can_auto_land`, `upgrade_asks().is_empty()`, `auto_land_upgrade`, and
    /// `accept_non_widening` agree identically on admissibility, and every non-admissible pair
    /// produces a non-empty `UpgradeAsks::summary()`.
    #[test]
    fn accept_non_widening_matches_auto_land_upgrade_and_upgrade_asks_for_every_pair(
        p1 in 0u8..8,
        p2 in 0u8..8,
        r1 in prop_oneof![
            Just(ReaderRule::Undeclared),
            Just(ReaderRule::AnyoneInThePlace),
            Just(ReaderRule::ReadersOfSources),
        ],
        r2 in prop_oneof![
            Just(ReaderRule::Undeclared),
            Just(ReaderRule::AnyoneInThePlace),
            Just(ReaderRule::ReadersOfSources),
        ],
        owner_text_changed in any::<bool>(),
        add_hears in any::<bool>(),
    ) {
        let mut a = decl_with(1, 0, 0, p1, r1);
        let mut b = decl_with(1, 1, 0, p2, r2);
        let (text_kind, text_def) = shipped_texts(Name::new("mail.policy"), &[]);
        let owner_def = text_def.for_owners(Name::new("mail.policy.rules"), "rules.txt");
        a.kinds.push(text_kind.clone());
        b.kinds.push(text_kind);
        a.definitions.push(owner_def.clone());
        b.definitions.push(owner_def);
        a.files.push(FileDecl::of("rules.txt", b"v1\n"));
        b.files.push(FileDecl::of(
            "rules.txt",
            if owner_text_changed { b"v2\n" } else { b"v1\n" },
        ));
        if add_hears {
            b.hears.push(Name::new("mail.note"));
        }

        let allowed = can_auto_land(&a, &b);
        let asks = upgrade_asks(&a, &b);
        prop_assert_eq!(allowed, asks.is_empty());
        if !allowed {
            prop_assert!(!asks.summary().is_empty(), "widening must explain what it asks");
        }

        let grant = Id::of(Purpose::new("test.pack.parity"), &[b"g"]);
        let (store_auto, mut w_auto) = store_with_core();
        let (_, b_auto) = install_given(&store_auto.snapshot(), &a, false, place()).unwrap();
        apply(&mut w_auto, grant_came_with(b_auto, &a.name, a.content_hash(), grant));
        let (store_batch, mut w_batch) = store_with_core();
        let (_, b_batch) = install_given(&store_batch.snapshot(), &a, false, place()).unwrap();
        apply(&mut w_batch, grant_came_with(b_batch, &a.name, a.content_hash(), grant));

        let res_auto = auto_land_upgrade(&store_auto.snapshot(), &b, place());
        let res_batch = accept_non_widening(&store_batch.snapshot(), &b, place());
        prop_assert_eq!(res_auto.is_ok(), allowed);
        prop_assert_eq!(res_batch.is_ok(), allowed);
        if let (Ok((rec_a, batch_a)), Ok((rec_b, batch_b))) = (res_auto, res_batch) {
            prop_assert_eq!(rec_a, rec_b);
            apply(&mut w_auto, batch_a);
            apply(&mut w_batch, batch_b);
            let (_, row_a) = read_row(&store_auto.snapshot(), &a.name).unwrap().unwrap();
            let (_, row_b) = read_row(&store_batch.snapshot(), &a.name).unwrap().unwrap();
            prop_assert_eq!(row_a.pin_in_force(), Some(b.pin()));
            prop_assert_eq!(row_b.pin_in_force(), Some(b.pin()));
            prop_assert!(grant_counts(&row_a, grant));
            prop_assert!(grant_counts(&row_b, grant));
            prop_assert_eq!(store_auto.markers(&WORK_TEST_RUN).len(), 1);
            prop_assert_eq!(store_batch.markers(&WORK_TEST_RUN).len(), 1);
            prop_assert_eq!(read_auto_landed(&store_auto.snapshot()).len(), 1);
            prop_assert!(read_auto_landed(&store_batch.snapshot()).is_empty());
        }
    }
}

fn body_of(d: &Declaration) -> BodyHere {
    BodyHere {
        name: d.name.clone(),
        version: d.version,
        hash: d.content_hash(),
    }
}

#[test]
fn three_way_split_with_common_ancestor_resolves_locally_in_place() {
    let [v1, a, b, c] = [1, 2, 3, 4].map(|v| mail(Version::new(v, 0, 0)));
    let root = PinChoice::first(v1.pin());
    let ca = root.then(a.pin());
    let cb = root.then(b.pin());
    let cc = root.then(c.pin());
    let ra = synth_catalogue_row(ca.clone(), None, &[&v1, &a], PackState::Active, 10, 1);
    let rb = synth_catalogue_row(cb.clone(), None, &[&v1, &b], PackState::Active, 11, 2);
    let rc = synth_catalogue_row(cc.clone(), None, &[&v1, &c], PackState::Active, 12, 3);
    let merged = apply_merge_result(&apply_merge_result(&ra, &rb), &rc);
    let split = read_body(&merged.body).unwrap();
    assert_eq!(split.choice, cc);
    assert_eq!(split.apart, Some(cb));
    assert_eq!(split.extra_apart, vec![ca.clone()]);
    assert_eq!(split.pin_in_force(), Some(v1.pin()));
    assert_eq!(here(&split, &[body_of(&v1)]), Here::Active);
    assert_eq!(here(&split, &[body_of(&c)]), Here::PassedOn);

    let (store, mut w) = store_with_core();
    let key = row_key(&v1.name);
    apply(
        &mut w,
        Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, super::KIND_CATALOGUE, place(), &split)),
    );

    // First local acceptance sees C and v1, but has still not seen A: v1 stays in force.
    let (_, batch_b) = accept_declared(&store.snapshot(), &b, place()).unwrap();
    apply(&mut w, batch_b);
    let (_, after_b) = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();
    assert_eq!(after_b.choice.pin, b.pin());
    assert_eq!(after_b.choice.saw, BTreeSet::from([v1.pin(), c.pin()]));
    assert_eq!(after_b.apart, Some(ca));
    assert!(after_b.extra_apart.is_empty());
    assert_eq!(after_b.pin_in_force(), Some(v1.pin()));
    assert_eq!(after_b.in_force.last(), Some(&v1.content_hash()));
    assert_eq!(here(&after_b, &[body_of(&b)]), Here::PassedOn);

    // Second local acceptance sees v1, B and C: A enters force and dominated branches clear.
    let (_, batch_a) = accept_declared(&store.snapshot(), &a, place()).unwrap();
    apply(&mut w, batch_a);
    let (resolved_row, after_a) = read_row(&store.snapshot(), &v1.name).unwrap().unwrap();
    assert_eq!(after_a.choice.pin, a.pin());
    assert_eq!(
        after_a.choice.saw,
        BTreeSet::from([v1.pin(), b.pin(), c.pin()])
    );
    assert!(after_a.apart.is_none());
    assert!(after_a.extra_apart.is_empty());
    assert_eq!(after_a.pin_in_force(), Some(a.pin()));
    assert_eq!(after_a.in_force.last(), Some(&a.content_hash()));
    assert_eq!(here(&after_a, &[body_of(&a)]), Here::Active);
    assert_eq!(
        merge_catalogue_rows(&resolved_row, &merged),
        Some(CatalogueMerge::KeepLocal)
    );
    assert_eq!(
        merge_catalogue_rows(&merged, &resolved_row),
        Some(CatalogueMerge::TakeArriving)
    );
}

#[test]
fn three_way_split_without_common_ancestor_resolves_locally_and_restores_grants() {
    let [a, b, c, d] = [1, 2, 3, 4].map(|v| mail(Version::new(v, 0, 0)));
    let ga = Id::of(Purpose::new("test.pack.split_grant"), &[b"a"]);
    let gb = Id::of(Purpose::new("test.pack.split_grant"), &[b"b"]);
    let gc = Id::of(Purpose::new("test.pack.split_grant"), &[b"c"]);
    let with_grant = |row: Row, grant: Id, decl: &Declaration| {
        let mut body = read_body(&row.body).unwrap();
        body.came_with.insert(grant, decl.content_hash());
        Row::new(
            row.kind,
            row.place,
            row.stamp,
            postcard::to_allocvec(&body).unwrap(),
        )
    };
    let ra = with_grant(
        synth_catalogue_row(
            PinChoice::first(a.pin()),
            None,
            &[&a],
            PackState::Active,
            10,
            1,
        ),
        ga,
        &a,
    );
    let rb = with_grant(
        synth_catalogue_row(
            PinChoice::first(b.pin()),
            None,
            &[&b],
            PackState::Active,
            11,
            2,
        ),
        gb,
        &b,
    );
    let rc = with_grant(
        synth_catalogue_row(
            PinChoice::first(c.pin()),
            None,
            &[&c],
            PackState::Active,
            12,
            3,
        ),
        gc,
        &c,
    );
    let merged = apply_merge_result(&apply_merge_result(&ra, &rb), &rc);
    let split = read_body(&merged.body).unwrap();
    assert_eq!(split.pin_in_force(), None);
    assert_eq!(
        here(&split, &[body_of(&a), body_of(&b), body_of(&c)]),
        Here::NoPinInForce
    );
    for grant in [ga, gb, gc] {
        assert!(!grant_counts(&split, grant));
    }

    // Path 1: resolve in place via `accept_declared`.
    let (store, mut w) = store_with_core();
    let key = row_key(&a.name);
    apply(
        &mut w,
        Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(
                key.clone(),
                super::KIND_CATALOGUE,
                place(),
                &split,
            )),
    );
    let (_, batch_b) = accept_declared(&store.snapshot(), &b, place()).unwrap();
    apply(&mut w, batch_b);
    let (_, mid) = read_row(&store.snapshot(), &a.name).unwrap().unwrap();
    assert_eq!(mid.pin_in_force(), None);
    assert_eq!(here(&mid, &[body_of(&b)]), Here::NoPinInForce);
    assert_eq!(mid.apart, Some(PinChoice::first(a.pin())));
    assert!(mid.extra_apart.is_empty());

    let (_, batch_a) = accept_declared(&store.snapshot(), &a, place()).unwrap();
    apply(&mut w, batch_a);
    let (_, resolved) = read_row(&store.snapshot(), &a.name).unwrap().unwrap();
    assert!(resolved.apart.is_none());
    assert!(resolved.extra_apart.is_empty());
    assert_eq!(resolved.pin_in_force(), Some(a.pin()));
    assert_eq!(here(&resolved, &[body_of(&a)]), Here::Active);
    assert_eq!(resolved.in_force.last(), Some(&a.content_hash()));
    for grant in [ga, gb, gc] {
        assert!(grant_counts(&resolved, grant));
    }

    // Path 2: resolve via `accept_upgrade_given` (including pruning from `extra_apart`).
    let rd = synth_catalogue_row(
        PinChoice::first(d.pin()),
        None,
        &[&d],
        PackState::Active,
        13,
        4,
    );
    let split4 = read_body(&apply_merge_result(&merged, &rd).body).unwrap();
    assert_eq!(split4.pin_in_force(), None);
    let (store2, mut w2) = store_with_core();
    apply(
        &mut w2,
        Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, super::KIND_CATALOGUE, place(), &split4)),
    );
    apply(
        &mut w2,
        accept_declared(&store2.snapshot(), &a, place()).unwrap().1,
    );
    let (_, step1) = read_row(&store2.snapshot(), &a.name).unwrap().unwrap();
    assert_eq!(step1.apart, Some(PinChoice::first(c.pin())));
    assert_eq!(step1.extra_apart, vec![PinChoice::first(b.pin())]);
    assert_eq!(step1.pin_in_force(), None);

    apply(&mut w2, upgrade(&store2.snapshot(), &b, place()).unwrap().1);
    apply(
        &mut w2,
        accept_upgrade_given(&store2.snapshot(), &a.name, true, false, place()).unwrap(),
    );
    let (_, step2) = read_row(&store2.snapshot(), &a.name).unwrap().unwrap();
    assert_eq!(step2.apart, Some(PinChoice::first(c.pin())));
    assert!(step2.extra_apart.is_empty());
    assert_eq!(step2.pin_in_force(), None);

    apply(&mut w2, upgrade(&store2.snapshot(), &c, place()).unwrap().1);
    apply(
        &mut w2,
        accept_upgrade_given(&store2.snapshot(), &a.name, true, false, place()).unwrap(),
    );
    let (_, step3) = read_row(&store2.snapshot(), &a.name).unwrap().unwrap();
    assert!(step3.apart.is_none());
    assert!(step3.extra_apart.is_empty());
    assert_eq!(step3.pin_in_force(), Some(c.pin()));
    assert_eq!(here(&step3, &[body_of(&c)]), Here::Active);
    assert_eq!(step3.in_force.last(), Some(&c.content_hash()));
    for grant in [ga, gb, gc] {
        assert!(grant_counts(&step3, grant));
    }
}

#[test]
fn pin_in_force_and_write_honor_dominance_on_unpruned_row_with_extra_apart() {
    let [v1, a, b, c, d] = [1, 2, 3, 4, 5].map(|v| mail(Version::new(v, 0, 0)));
    let held: std::collections::BTreeMap<_, _> = [&v1, &a, &b, &c, &d]
        .into_iter()
        .map(|decl| (decl.content_hash(), decl.encode()))
        .collect();

    // Stored unpruned row with common ancestor v1: choice A saw {v1, B, C}.
    let raw_common = CatalogueRow {
        choice: PinChoice {
            pin: a.pin(),
            saw: BTreeSet::from([v1.pin(), b.pin(), c.pin()]),
        },
        apart: Some(PinChoice {
            pin: b.pin(),
            saw: BTreeSet::from([v1.pin()]),
        }),
        held: held.clone(),
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: vec![v1.content_hash()],
        fills_since: Default::default(),
        extra_apart: vec![PinChoice {
            pin: a.pin(),
            saw: BTreeSet::from([v1.pin()]),
        }],
    };
    let encoded = postcard::to_allocvec(&raw_common).unwrap();
    let mut stored = read_body(&encoded).unwrap();
    assert!(!stored.extra_apart.is_empty());
    assert_eq!(stored.pin_in_force(), Some(a.pin()));
    assert_eq!(here(&stored, &[body_of(&a)]), Here::Active);
    let batch = write(None, &mut stored, place(), false);
    assert_eq!(stored.in_force.last(), Some(&a.content_hash()));
    assert_eq!(
        row_written(&batch, &a.name).unwrap().in_force.last(),
        Some(&a.content_hash())
    );

    // Stored unpruned row with NO common ancestor: choice D saw {A, B, C}.
    let raw_disjoint = CatalogueRow {
        choice: PinChoice {
            pin: d.pin(),
            saw: BTreeSet::from([a.pin(), b.pin(), c.pin()]),
        },
        apart: Some(PinChoice::first(c.pin())),
        held: held.clone(),
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: Vec::new(),
        fills_since: Default::default(),
        extra_apart: vec![PinChoice::first(b.pin()), PinChoice::first(a.pin())],
    };
    let stored_disjoint = read_body(&postcard::to_allocvec(&raw_disjoint).unwrap()).unwrap();
    assert_eq!(stored_disjoint.pin_in_force(), Some(d.pin()));
    assert_eq!(here(&stored_disjoint, &[body_of(&d)]), Here::Active);

    // Dominating branch inside `extra_apart` also wins regardless of slot order.
    let raw_in_extra = CatalogueRow {
        choice: PinChoice::first(a.pin()),
        apart: Some(PinChoice::first(b.pin())),
        held,
        state: PackState::Active,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: Vec::new(),
        fills_since: Default::default(),
        extra_apart: vec![PinChoice {
            pin: c.pin(),
            saw: BTreeSet::from([a.pin(), b.pin()]),
        }],
    };
    assert_eq!(raw_in_extra.pin_in_force(), Some(c.pin()));
}

proptest! {
    /// Law of C76 dominance on multi-branch catalogue rows:
    /// `pin_in_force` is permutation-invariant on any acyclic causal DAG and matches the C76 join
    /// of maximal branches; `prune_dominated_apart` preserves `pin_in_force` and the `CatalogueTail`
    /// invariant while dropping branches dominated by `choice` and keeping the rest in canonical order.
    #[test]
    fn pin_in_force_dominance_and_pruning_preserve_c76_law(
        has_base in any::<bool>(),
        edges in prop::array::uniform6(any::<bool>()),
        perm_idx in 0usize..24,
        count in 2usize..=4,
    ) {
        let base = mail(Version::new(1, 0, 0));
        let decls = [
            mail(Version::new(2, 0, 0)),
            mail(Version::new(3, 0, 0)),
            mail(Version::new(4, 0, 0)),
            mail(Version::new(5, 0, 0)),
        ];
        let mut saw_sets: Vec<BTreeSet<_>> = (0..count)
            .map(|_| {
                let mut set = BTreeSet::new();
                if has_base {
                    set.insert(base.pin());
                }
                set
            })
            .collect();
        let pairs = [(1, 0), (2, 0), (2, 1), (3, 0), (3, 1), (3, 2)];
        for ((hi, lo), &edge) in pairs.iter().zip(edges.iter()) {
            if edge && *hi < count {
                saw_sets[*hi].insert(decls[*lo].pin());
                let inherited = saw_sets[*lo].clone();
                saw_sets[*hi].extend(inherited);
            }
        }
        let branches: Vec<PinChoice> = (0..count)
            .map(|i| PinChoice {
                pin: decls[i].pin(),
                saw: saw_sets[i].clone(),
            })
            .collect();

        let maximal: Vec<&PinChoice> = branches
            .iter()
            .filter(|cand| {
                !branches
                    .iter()
                    .any(|other| other.pin != cand.pin && other.saw.contains(&cand.pin))
            })
            .collect();
        let expected = if maximal.len() == 1 {
            Some(maximal[0].pin.clone())
        } else {
            maximal[0]
                .saw
                .iter()
                .filter(|pin| maximal[1..].iter().all(|c| c.saw.contains(*pin)))
                .max_by_key(|pin| (pin.version, pin.hash))
                .cloned()
        };

        let mut order: Vec<usize> = (0..count).collect();
        let mut k = perm_idx;
        for i in (1..count).rev() {
            let j = k % (i + 1);
            k /= i + 1;
            order.swap(i, j);
        }
        let mut permuted: Vec<PinChoice> = order.into_iter().map(|i| branches[i].clone()).collect();
        let choice = permuted.remove(0);
        let apart = permuted.first().cloned();
        let extra_apart = if permuted.len() > 1 {
            permuted[1..].to_vec()
        } else {
            Vec::new()
        };
        let mut held = std::collections::BTreeMap::new();
        held.insert(base.content_hash(), base.encode());
        for d in &decls[..count] {
            held.insert(d.content_hash(), d.encode());
        }
        let mut row = CatalogueRow {
            choice,
            apart,
            held,
            state: PackState::Active,
            verdict: None,
            upgrade: None,
            gives: Default::default(),
            came_with: Default::default(),
            in_force: Vec::new(),
            fills_since: Default::default(),
            extra_apart,
        };

        prop_assert_eq!(row.pin_in_force(), expected.clone());
        let decoded = read_body(&postcard::to_allocvec(&row).unwrap()).unwrap();
        prop_assert_eq!(decoded.pin_in_force(), expected.clone());

        row.prune_dominated_apart();
        prop_assert!(row.apart.is_some() || row.extra_apart.is_empty());
        let tail: Vec<&PinChoice> = row.apart.iter().chain(&row.extra_apart).collect();
        for other in &tail {
            prop_assert!(other.pin != row.choice.pin && !row.choice.saw.contains(&other.pin));
        }
        for pair in tail.windows(2) {
            prop_assert!(
                (pair[0].pin.version, pair[0].pin.hash) >= (pair[1].pin.version, pair[1].pin.hash)
            );
        }
        prop_assert_eq!(row.pin_in_force(), expected);
        let pruned_bytes = postcard::to_allocvec(&row).unwrap();
        prop_assert_eq!(read_body(&pruned_bytes), Some(row));
    }
}
