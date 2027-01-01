use super::{
    AutoLanded, BodyHere, CatalogueMerge, CatalogueRow, Here, KIND_CATALOGUE, PackState, PinChoice,
    Verdict, WORK_TEST_RUN, accept_declared, accept_non_widening, accept_upgrade_given,
    apply_proved_to_auto_landed, auto_land_upgrade, can_auto_land, carry_give, drop_upgrade,
    grant_came_with, grant_counts, here, install_given, is_non_widening_over_proved,
    merge_catalogue_rows, pick, project_auto_landed_commit, project_auto_landed_to_proved,
    proved_by_installs, read_auto_landed, read_body, read_row, record_verdict, remove, row_key,
    row_written, switch_off, switch_on, upgrade, upgrade_asks,
};
use crate::declaration::{BodyForm, Declaration, FileDecl, Version};
use crate::tests::{apply, installer, mail, place, refused_with, store_with_core};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::shipped_texts;
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, Draft, Expected, KindDecl, ReaderRule, Row, Shape, Stamp, View, Want,
};
use core_store::{Snapshot, Store, WriteHandle};
use proptest::prelude::*;
use std::collections::BTreeSet;

const MAIL: Name = Name::new("mail");
type Change = fn(&dyn View, &Name, Place) -> Result<Batch, Refusal>;

fn release(minor: u32) -> Declaration {
    mail(Version::new(1, minor, 0))
}

fn wider(mut decl: Declaration) -> Declaration {
    decl.grant_asked
        .powers
        .insert(Name::new("mail.message.send"));
    decl
}

fn policy(decl: &mut Declaration, bytes: &[u8]) {
    let (kind, definition) = shipped_texts(Name::new("mail.policy"), &[]);
    decl.kinds.push(kind);
    decl.definitions
        .push(definition.for_owners(Name::new("mail.policy.rules"), "rules.txt"));
    decl.files.push(FileDecl::of("rules.txt", bytes));
}

fn passed(d: &Declaration) -> Verdict {
    Verdict {
        hash: d.content_hash(),
        passed: true,
    }
}

fn body(row: &Row) -> CatalogueRow {
    read_body(&row.body).unwrap()
}

struct Catalogue {
    store: Store,
    writer: WriteHandle,
}

impl Catalogue {
    fn new() -> Self {
        let (store, writer) = store_with_core();
        Self { store, writer }
    }

    fn installed(d: &Declaration, amend: impl FnOnce(Batch) -> Batch) -> Self {
        let mut vault = Self::new();
        let (_, batch) = install_given(&vault.view(), d, false, place()).unwrap();
        vault.commit(amend(batch));
        vault
    }

    fn with_grant(d: &Declaration, grant: Id) -> Self {
        Self::installed(d, |batch| {
            grant_came_with(batch, &d.name, d.content_hash(), grant)
        })
    }

    fn with_give(d: &Declaration) -> Self {
        Self::installed(d, |batch| carry_give(batch, d, installer(), true))
    }

    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn commit(&mut self, batch: Batch) {
        apply(&mut self.writer, batch);
    }
    fn row(&self) -> Row {
        self.view().get(&row_key(&MAIL)).unwrap()
    }

    fn receive(&mut self, row: &CatalogueRow) {
        let key = row_key(&MAIL);
        let expected = self
            .view()
            .get(&key)
            .map_or(Expected::Absent, |old| Expected::Version(old.version()));
        self.commit(Batch::new().expect(key.clone(), expected).put(Draft::of(
            key,
            KIND_CATALOGUE,
            place(),
            row,
        )));
    }

    fn pass(&mut self, d: &Declaration) {
        self.commit(record_verdict(&self.view(), &MAIL, passed(d), place()).unwrap());
    }

    fn land(&mut self, d: &Declaration) {
        self.commit(auto_land_upgrade(&self.view(), d, place()).unwrap().1);
    }

    fn stage_with_give(&mut self, d: &Declaration) {
        let (_, b) = upgrade(&self.view(), d, place()).unwrap();
        self.commit(carry_give(b, d, installer(), true));
    }
}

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
        prop_assert!(
            !(ab && ba),
            "auto-land relation must be strictly asymmetric"
        );
        if ab {
            prop_assert!(b.version > a.version);
            prop_assert!(super::widening(&a, &b).is_empty());
            prop_assert!(!super::kind_readers_widened(&a, &b));
        }
        if r1 == r2 {
            prop_assert_eq!(ab, v2 > v1 && p2 & !p1 == 0);
            prop_assert_eq!(ba, v1 > v2 && p1 & !p2 == 0);
        }
        if (p2 & !p1) != 0 {
            prop_assert!(!ab, "any newly asked power prevents auto-land");
        }
    }
}

#[test]
fn auto_land_moves_pin_keeps_grant_owes_test_run_and_records_transition() {
    let grant = Id::of(Purpose::new("test.pack.auto_land"), &[b"g1"]);
    let [old, mut new] = [0, 1].map(release);
    let mut vault = Catalogue::with_grant(&old, grant);
    vault.pass(&old);
    new.grant_asked.powers.clear();
    let (record, batch) = auto_land_upgrade(&vault.view(), &new, place()).unwrap();
    assert_eq!(
        record,
        AutoLanded {
            pack: MAIL,
            from: old.version,
            to: new.version
        }
    );
    assert!(
        batch
            .wants
            .iter()
            .any(|want| matches!(want,Want::Owe{work,..} if *work==WORK_TEST_RUN))
    );
    vault.commit(batch);
    let row = body(&vault.row());
    assert_eq!(row.pin_in_force(), Some(new.pin()));
    assert_eq!(row.verdict, None);
    assert_eq!(row.held[&old.content_hash()], old.encode());
    assert_eq!(row.came_with[&grant], new.content_hash());
    assert!(grant_counts(&row, grant));
    assert_eq!(read_auto_landed(&vault.view()), vec![record]);
    for d in [old, new] {
        refused_with(
            auto_land_upgrade(&vault.view(), &d, place()),
            words::VERSION_NOT_NEWER,
        );
    }
}

#[test]
fn auto_land_refuses_widening_owner_only_text_and_non_active_states() {
    let mut vault = Catalogue::new();
    let mut old = release(0);
    policy(&mut old, b"original\n");
    vault.commit(install_given(&vault.view(), &old, true, place()).unwrap().1);
    let mut new = old.clone();
    new.version = Version::new(1, 1, 0);
    let waits = |vault: &Catalogue, decl: &Declaration| {
        refused_with(
            auto_land_upgrade(&vault.view(), decl, place()),
            words::UPGRADE_WAITS,
        );
    };
    waits(&vault, &new);
    vault.pass(&old);

    let mut changed = new.clone();
    changed.files = vec![FileDecl::of("rules.txt", b"altered\n")];
    let mut no_body = new.clone();
    no_body.body = BodyForm::None;
    no_body.verbs.clear();
    no_body.hooks.clear();
    no_body.jobs.clear();
    no_body.words.role_presets.clear();
    for decl in [wider(new.clone()), changed, no_body] {
        waits(&vault, &decl);
    }

    let clean = body(&vault.row());
    let mut split = clean.clone();
    let mut alt = old.clone();
    alt.version = Version::new(1, 0, 1);
    split.apart = Some(PinChoice::first(alt.pin()));
    vault.receive(&split);
    waits(&vault, &new);
    vault.receive(&clean);
    for (change, state) in [
        (switch_off as Change, PackState::Off),
        (remove, PackState::Removed),
    ] {
        vault.commit(change(&vault.view(), &MAIL, place()).unwrap());
        assert_eq!(body(&vault.row()).state, state);
        waits(&vault, &new);
    }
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
        let mut vault = Catalogue::installed(&v1, |batch| batch);
        let key = row_key(&MAIL);
        let saved_proved = vault.row();
        let pins = BTreeSet::from([v1.content_hash().0]);

        if can_auto_land(&v1, &v2) {
            vault.land(&v2);
            let peer_v2 = read_row(&vault.view(), &MAIL).unwrap().unwrap();
            prop_assert!(is_non_widening_over_proved(
                &key,
                &peer_v2.0,
                &saved_proved,
                &pins
            ));
            prop_assert_eq!(
                project_auto_landed_to_proved(&key, &peer_v2.0, &saved_proved, &pins),
                None
            );

            vault.commit(switch_off(&vault.view(), &MAIL, place()).unwrap());
            let off_row = vault.row();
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
            prop_assert!(!is_non_widening_over_proved(
                &key,
                &tampered_row,
                &saved_proved,
                &pins
            ));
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
    let key = row_key(&MAIL);
    let [base, local] = [0, 1].map(release);
    let next = wider(release(2));
    let mut vault = Catalogue::with_grant(&base, grant);
    vault.pass(&base);
    let saved = vault.row();
    let mut pins = BTreeSet::from([base.content_hash().0]);

    vault.land(&local);
    let peer = vault.row();
    vault.pass(&local);
    assert_eq!(
        project_auto_landed_to_proved(&key, &vault.row(), &saved, &pins),
        None
    );
    vault.commit(upgrade(&vault.view(), &next, place()).unwrap().1);
    let pending = vault.row();
    assert_eq!(
        project_auto_landed_to_proved(&key, &pending, &saved, &pins),
        None
    );

    pins.insert(next.content_hash().0);
    let project = |row: &Row, previous: &Row| {
        let projected = project_auto_landed_to_proved(&key, row, previous, &pins).unwrap();
        assert!(proved_by_installs(&key, &projected, &pins));
        projected
    };
    let staged = project(&pending, &saved);
    let before = body(&staged);
    assert_eq!(before.choice.pin, base.pin());
    assert_eq!(before.upgrade.as_ref().unwrap().pin, next.pin());
    assert_eq!(before.held[&next.content_hash()], next.encode());
    assert!(!before.held.contains_key(&local.content_hash()));

    vault.pass(&next);
    let judged = project(&vault.row(), &staged);
    let after = body(&judged);
    let adopted = apply_proved_to_auto_landed(&body(&peer), peer.stamp, &after, &before).unwrap();
    assert_eq!(adopted.choice.pin, local.pin());
    assert_eq!(adopted.came_with[&grant], local.content_hash());
    assert!(grant_counts(&adopted, grant));
    for row in [after, adopted] {
        let up = row.upgrade.unwrap();
        assert_eq!(up.pin, next.pin());
        assert_eq!(up.verdict, Some(passed(&next)));
    }

    vault.commit(drop_upgrade(&vault.view(), &MAIL, place()).unwrap());
    let mut proved = project(&vault.row(), &judged);
    assert!(body(&proved).upgrade.is_none());
    for (change, state) in [
        (switch_off as Change, PackState::Off),
        (switch_on, PackState::Active),
        (remove, PackState::Removed),
    ] {
        vault.commit(change(&vault.view(), &MAIL, place()).unwrap());
        proved = project(&vault.row(), &proved);
        assert_eq!(body(&proved).state, state);
    }
}

#[test]
fn project_auto_landed_preserves_base_give_and_staged_upgrade_across_local_verdict() {
    let key = row_key(&MAIL);
    let [base, local] = [0, 1].map(release);
    for staged in [wider(release(2)), wider(mail(Version::new(1, 0, 5)))] {
        let mut vault = Catalogue::with_give(&base);
        vault.stage_with_give(&staged);
        let saved = vault.row();
        let expected = body(&saved);
        assert!(expected.gives.contains_key(&base.content_hash()));
        assert!(expected.gives.contains_key(&staged.content_hash()));
        assert_eq!(expected.upgrade.as_ref().unwrap().pin, staged.pin());
        let pins = BTreeSet::from([base.content_hash().0, staged.content_hash().0]);

        vault.land(&local);
        let row = body(&vault.row());
        assert_eq!(row.upgrade.is_some(), staged.version > local.version);
        vault.pass(&local);
        assert_eq!(
            project_auto_landed_to_proved(&key, &vault.row(), &saved, &pins),
            None
        );

        vault.commit(switch_off(&vault.view(), &MAIL, place()).unwrap());
        let off = body(&project_auto_landed_to_proved(&key, &vault.row(), &saved, &pins).unwrap());
        assert_eq!(off.state, PackState::Off);
        assert_eq!(off.upgrade, expected.upgrade);
        assert_eq!(off.gives, expected.gives);
        assert_eq!(off.held, expected.held);

        if staged.version > local.version {
            vault.commit(switch_on(&vault.view(), &MAIL, place()).unwrap());
            let before = vault.row();
            vault.commit(drop_upgrade(&vault.view(), &MAIL, place()).unwrap());
            let dropped = vault.row();
            let project =
                |prev| project_auto_landed_commit(&key, Some(prev), &dropped, &saved, &pins);
            let result = body(&project(&before).unwrap());
            assert!(result.upgrade.is_none());
            assert_eq!(
                result.gives[&base.content_hash()],
                expected.gives[&base.content_hash()]
            );
            assert_eq!(project(&dropped), None, "only an explicit drop projects");

            vault.commit(remove(&vault.view(), &MAIL, place()).unwrap());
            let removed =
                body(&project_auto_landed_to_proved(&key, &vault.row(), &saved, &pins).unwrap());
            assert_eq!(removed.state, PackState::Removed);
            assert!(removed.gives.is_empty());
            assert!(removed.upgrade.is_none());
        }
    }
}

#[test]
fn only_an_explicit_drop_clears_a_staged_upgrade_received_from_a_peer() {
    let [base, local] = [0, 2].map(release);
    let key = row_key(&MAIL);
    for (pending, chain) in [(1, None), (1, Some(3)), (5, Some(6))] {
        let staged = wider(release(pending));
        let mut vault = Catalogue::with_give(&base);
        let mut peer = Catalogue::with_give(&base);
        let initial = body(&vault.row());
        vault.land(&local);
        peer.stage_with_give(&staged);
        let saved = peer.row();
        let proved = body(&saved);
        assert_eq!(proved.upgrade.as_ref().unwrap().pin, staged.pin());
        let row = vault.row();
        let merged =
            apply_proved_to_auto_landed(&body(&row), row.stamp, &proved, &initial).unwrap();
        assert_eq!(merged.upgrade.as_ref().unwrap().pin, staged.pin());
        vault.receive(&merged);

        let before = vault.row();
        match chain {
            Some(version) => vault.land(&release(version)),
            None => vault.commit(drop_upgrade(&vault.view(), &MAIL, place()).unwrap()),
        }
        let after = vault.row();
        assert!(body(&after).upgrade.is_none());
        let pins = BTreeSet::from([base.content_hash().0, staged.content_hash().0]);
        let projected = project_auto_landed_commit(&key, Some(&before), &after, &saved, &pins);
        if chain.is_some() {
            assert_eq!(projected, None);
        } else {
            let dropped = body(&projected.unwrap());
            assert!(dropped.upgrade.is_none());
            assert_eq!(
                dropped.gives[&base.content_hash()],
                proved.gives[&base.content_hash()]
            );
            assert!(!dropped.gives.contains_key(&staged.content_hash()));
            assert!(!dropped.held.contains_key(&staged.content_hash()));
        }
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
    let body = CatalogueRow {
        choice,
        apart,
        held: decls
            .iter()
            .map(|d| (d.content_hash(), d.encode()))
            .collect(),
        state,
        verdict: None,
        upgrade: None,
        gives: Default::default(),
        came_with: Default::default(),
        in_force: decls.iter().map(|d| d.content_hash()).collect(),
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
        let split = body(&abc);
        prop_assert_eq!(&split.choice, &cc);
        prop_assert_eq!(split.apart.as_ref(), Some(&cb));
        prop_assert_eq!(&split.extra_apart, &[ca]);
        prop_assert_eq!(split.pin_in_force(), None);
        for (x, y, z) in [(&ra, &rb, &rc), (&ra, &rc, &rb), (&rb, &rc, &ra)] {
            let xy = apply_merge_result(x, y);
            prop_assert_eq!(&apply_merge_result(y, x), &xy);
            prop_assert_eq!(&apply_merge_result(&xy, z), &abc);
            prop_assert_eq!(&apply_merge_result(z, &xy), &abc);
            prop_assert_eq!(&apply_merge_result(&abc, z), &abc);
        }

        let choice = PinChoice {
            pin: d.pin(),
            saw: BTreeSet::from([a.pin(), b.pin(), c.pin()]),
        };
        let resolved = synth_catalogue_row(
            choice.clone(),
            None,
            &[&a, &b, &c, &d],
            PackState::Active,
            100,
            4,
        );
        let joined = apply_merge_result(&abc, &resolved);
        let final_row = body(&joined);
        prop_assert_eq!(&final_row.choice, &choice);
        assert_resolved(&final_row, &d, &[]);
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
fn merging_partial_histories_retains_indirect_predecessors() {
    let [a, b, c, d] = [1, 2, 3, 4].map(release);
    let [first, second, third] = [&a, &b, &c].map(|decl| PinChoice::first(decl.pin()));
    let peer = |choice, other, machine| {
        let held = [&a, &b, &c, &d];
        synth_catalogue_row(choice, Some(other), &held, PackState::Active, 1, machine)
    };
    let left = peer(third.then(d.pin()), first.then(b.pin()), 1);
    let right = peer(second.then(c.pin()), first, 2);
    let merged = apply_merge_result(&left, &right);
    assert_eq!(merged, apply_merge_result(&right, &left));
    let row = body(&merged);
    assert_resolved(&row, &d, &[]);
    assert_eq!(row.choice.saw, BTreeSet::from([a.pin(), b.pin(), c.pin()]));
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
    assert_eq!(body.choice, picked);
    assert_eq!(body.apart, Some(ca));
    assert!(body.extra_apart.is_empty());
    assert_eq!(body.pin_in_force(), Some(base.pin()));
}

#[derive(Debug, Clone, Copy)]
enum History {
    Base,
    Left,
    Right,
    AlongLeft,
    Split,
    PickedRight,
}

fn history() -> impl Strategy<Value = History> {
    use History::*;
    prop::sample::select(vec![Base, Left, Right, AlongLeft, Split, PickedRight])
}

fn state() -> impl Strategy<Value = PackState> {
    prop::sample::select(vec![PackState::Active, PackState::Off, PackState::Removed])
}

proptest! {
    #[test]
    fn merge_catalogue_rows_is_commutative_idempotent_absorptive_and_preserves_split_pin(
        shape_a in history(),
        shape_b in history(),
        state_a in state(),
        state_b in state(),
        when_a in 10u64..100,
        when_b in 10u64..100,
        m_a in 0u8..3,
        m_b in 0u8..3,
    ) {
        use History::*;
        let [base, left, right, next] = [0, 1, 2, 3].map(release);
        let root = PinChoice::first(base.pin());
        let l = root.then(left.pin());
        let r = root.then(right.pin());
        let make = |shape, state, when, machine| {
            let row = |choice, apart, held: &[&Declaration]| {
                synth_catalogue_row(choice, apart, held, state, when, machine)
            };
            match shape {
                Base => row(root.clone(), None, &[&base]),
                Left => row(l.clone(), None, &[&base, &left]),
                Right => row(r.clone(), None, &[&base, &right]),
                AlongLeft => row(l.then(next.pin()), None, &[&base, &left, &next]),
                Split => row(l.clone(), Some(r.clone()), &[&base, &left, &right]),
                PickedRight => row(pick(&right.pin(), &l, &r).unwrap(), None, &[&base, &left, &right]),
            }
        };
        let a = make(shape_a, state_a, when_a, m_a);
        let b = make(shape_b, state_b, when_b, m_b);
        let ab = apply_merge_result(&a, &b);
        prop_assert_eq!(&apply_merge_result(&b, &a), &ab);
        for input in [&a, &b] {
            prop_assert_eq!(&apply_merge_result(input, input), input);
            prop_assert_eq!(&apply_merge_result(&ab, input), &ab);
        }

        // Picking right also sees left, so its common ancestor with a later left child is left.
        let (split, active) = match (shape_a, shape_b) {
            (PickedRight, AlongLeft) | (AlongLeft, PickedRight) => (true, &left),
            (PickedRight, _) | (_, PickedRight) => (false, &right),
            (Split, _) | (_, Split) => (true, &base),
            (Left | AlongLeft, Right) | (Right, Left | AlongLeft) => (true, &base),
            (AlongLeft, _) | (_, AlongLeft) => (false, &next),
            (Left, _) | (_, Left) => (false, &left),
            (Right, _) | (_, Right) => (false, &right),
            (Base, Base) => (false, &base),
        };
        let merged = body(&ab);
        prop_assert_eq!(merged.apart.is_some(), split);
        prop_assert_eq!(merged.pin_in_force(), Some(active.pin()));
    }
}

proptest! {
    #[test]
    fn accept_non_widening_matches_auto_land_upgrade_and_upgrade_asks_for_every_pair(
        p1 in 0u8..8,
        p2 in 0u8..8,
        r1 in table_reader_rule_strategy(),
        r2 in table_reader_rule_strategy(),
        owner_text_changed in any::<bool>(),
        add_hears in any::<bool>(),
    ) {
        let mut a = decl_with(1, 0, 0, p1, r1);
        let mut b = decl_with(1, 1, 0, p2, r2);
        policy(&mut a, b"v1\n");
        policy(&mut b, if owner_text_changed { b"v2\n" } else { b"v1\n" });
        if add_hears {
            b.hears.push(Name::new("mail.note"));
        }

        let allowed = can_auto_land(&a, &b);
        let asks = upgrade_asks(&a, &b);
        prop_assert_eq!(allowed, asks.is_empty());
        prop_assert_eq!(asks.summary().is_empty(), allowed);
        if owner_text_changed || add_hears || p2 & !p1 != 0 {
            prop_assert!(!allowed);
        }

        let grant = Id::of(Purpose::new("test.pack.parity"), &[b"g"]);
        let mut automatic = Catalogue::with_grant(&a, grant);
        let mut explicit = Catalogue::with_grant(&a, grant);
        let auto = auto_land_upgrade(&automatic.view(), &b, place());
        let batch = accept_non_widening(&explicit.view(), &b, place());
        prop_assert_eq!(auto.is_ok(), allowed);
        prop_assert_eq!(batch.is_ok(), allowed);
        if let (Ok((left, x)), Ok((right, y))) = (auto, batch) {
            prop_assert_eq!(&left, &right);
            automatic.commit(x);
            explicit.commit(y);
            for vault in [&automatic, &explicit] {
                let row = body(&vault.row());
                prop_assert_eq!(row.pin_in_force(), Some(b.pin()));
                prop_assert_eq!(row.came_with[&grant], b.content_hash());
                prop_assert!(grant_counts(&row, grant));
                prop_assert_eq!(vault.store.markers(&WORK_TEST_RUN).len(), 1);
            }
            prop_assert_eq!(read_auto_landed(&automatic.view()), vec![left]);
            prop_assert!(read_auto_landed(&explicit.view()).is_empty());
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
fn three_way_split_with_or_without_a_common_ancestor_resolves_in_two_steps() {
    let [a, b, c, d] = [1, 2, 3, 4].map(|v| mail(Version::new(v, 0, 0)));
    let ancestor = mail(Version::new(0, 1, 0));
    let grants =
        [b"a", b"b", b"c"].map(|tag| Id::of(Purpose::new("test.pack.split_grant"), &[tag]));
    for shared in [true, false] {
        let branch = |i: usize, decl: &Declaration| {
            if shared {
                let choice = PinChoice::first(ancestor.pin()).then(decl.pin());
                synth_catalogue_row(
                    choice,
                    None,
                    &[&ancestor, decl],
                    PackState::Active,
                    10 + i as u64,
                    1 + i as u8,
                )
            } else {
                let mut row = synth_catalogue_row(
                    PinChoice::first(decl.pin()),
                    None,
                    &[decl],
                    PackState::Active,
                    10 + i as u64,
                    1 + i as u8,
                );
                let mut data = body(&row);
                data.came_with.insert(grants[i], decl.content_hash());
                row.body = postcard::to_allocvec(&data).unwrap();
                row
            }
        };
        let ra = branch(0, &a);
        let rb = branch(1, &b);
        let rc = branch(2, &c);
        let merged = apply_merge_result(&apply_merge_result(&ra, &rb), &rc);
        let split = body(&merged);
        let base = shared.then(|| ancestor.pin());
        assert_eq!(split.choice, body(&rc).choice);
        assert_eq!(split.apart, Some(body(&rb).choice));
        assert_eq!(split.extra_apart, vec![body(&ra).choice]);
        assert_eq!(split.pin_in_force(), base);
        if shared {
            assert_eq!(here(&split, &[body_of(&ancestor)]), Here::Active);
            assert_eq!(here(&split, &[body_of(&c)]), Here::PassedOn);
        } else {
            assert_eq!(here(&split, &[&a, &b, &c].map(body_of)), Here::NoPinInForce);
            assert!(grants.iter().all(|g| !grant_counts(&split, *g)));
        }

        let mut vault = Catalogue::new();
        vault.receive(&split);
        vault.commit(accept_declared(&vault.view(), &b, place()).unwrap().1);
        let mid = body(&vault.row());
        assert_eq!(mid.choice.pin, b.pin());
        let mut seen: BTreeSet<_> = base.iter().cloned().collect();
        seen.insert(c.pin());
        assert_eq!(mid.choice.saw, seen);
        assert_eq!(mid.apart, Some(body(&ra).choice));
        assert!(mid.extra_apart.is_empty());
        assert_eq!(mid.pin_in_force(), base);
        if shared {
            assert_eq!(mid.in_force.last(), Some(&ancestor.content_hash()));
        }
        let expected = if shared {
            Here::PassedOn
        } else {
            Here::NoPinInForce
        };
        assert_eq!(here(&mid, &[body_of(&b)]), expected);

        vault.commit(accept_declared(&vault.view(), &a, place()).unwrap().1);
        let resolved = vault.row();
        let final_row = body(&resolved);
        seen.insert(b.pin());
        assert_eq!(final_row.choice.pin, a.pin());
        assert_eq!(final_row.choice.saw, seen);
        assert_resolved(&final_row, &a, if shared { &[] } else { &grants });
        if shared {
            assert_eq!(
                merge_catalogue_rows(&resolved, &merged),
                Some(CatalogueMerge::KeepLocal)
            );
            assert_eq!(
                merge_catalogue_rows(&merged, &resolved),
                Some(CatalogueMerge::TakeArriving)
            );
        } else {
            let rd = synth_catalogue_row(
                PinChoice::first(d.pin()),
                None,
                &[&d],
                PackState::Active,
                13,
                4,
            );
            let four = body(&apply_merge_result(&merged, &rd));
            assert_eq!(four.pin_in_force(), None);
            let mut other = Catalogue::new();
            other.receive(&four);
            other.commit(accept_declared(&other.view(), &a, place()).unwrap().1);
            let first = body(&other.row());
            assert_eq!(first.apart, Some(PinChoice::first(c.pin())));
            assert_eq!(first.extra_apart, vec![PinChoice::first(b.pin())]);
            assert_eq!(first.pin_in_force(), None);
            for next in [&b, &c] {
                other.commit(upgrade(&other.view(), next, place()).unwrap().1);
                other.commit(
                    accept_upgrade_given(&other.view(), &MAIL, true, false, place()).unwrap(),
                );
                let step = body(&other.row());
                if next.version == b.version {
                    assert_eq!(step.apart, Some(PinChoice::first(c.pin())));
                    assert!(step.extra_apart.is_empty());
                    assert_eq!(step.pin_in_force(), None);
                } else {
                    assert_resolved(&step, &c, &grants);
                }
            }
        }
    }
}

fn assert_resolved(row: &CatalogueRow, decl: &Declaration, grants: &[Id]) {
    assert!(row.apart.is_none());
    assert!(row.extra_apart.is_empty());
    assert_eq!(row.pin_in_force(), Some(decl.pin()));
    assert_eq!(row.in_force.last(), Some(&decl.content_hash()));
    assert_eq!(here(row, &[body_of(decl)]), Here::Active);
    for grant in grants {
        assert_eq!(row.came_with[grant], decl.content_hash());
        assert!(grant_counts(row, *grant));
    }
}

#[test]
fn the_dominant_pin_is_in_force_even_before_branches_are_pruned() {
    let [base, a, b, c, d] = [1, 2, 3, 4, 5].map(|v| mail(Version::new(v, 0, 0)));
    let [root, ca, cb, cc] = [&base, &a, &b, &c].map(|decl| PinChoice::first(decl.pin()));
    let winner = |decl: &Declaration, seen: [&Declaration; 3]| PinChoice {
        pin: decl.pin(),
        saw: seen.map(Declaration::pin).into(),
    };
    let cases = [
        (
            winner(&a, [&base, &b, &c]),
            root.then(b.pin()),
            vec![root.then(a.pin())],
            &a,
        ),
        (
            winner(&d, [&a, &b, &c]),
            cc,
            vec![cb.clone(), ca.clone()],
            &d,
        ),
        (
            ca,
            cb,
            vec![PinChoice {
                pin: c.pin(),
                saw: [a.pin(), b.pin()].into(),
            }],
            &c,
        ),
    ];
    for (choice, apart, extra, active) in cases {
        let mut row = body(&synth_catalogue_row(
            choice,
            Some(apart),
            &[&base, &a, &b, &c, &d],
            PackState::Active,
            1,
            1,
        ));
        row.extra_apart = extra;
        row.in_force = if active == &a {
            vec![base.content_hash()]
        } else {
            vec![]
        };
        let mut vault = Catalogue::new();
        vault.receive(&row);
        let stored = body(&vault.row());
        assert!(!stored.extra_apart.is_empty());
        assert_eq!(stored.pin_in_force(), Some(active.pin()));
        assert_eq!(here(&stored, &[body_of(active)]), Here::Active);
        let verdict = Verdict {
            hash: stored.choice.pin.hash,
            passed: true,
        };
        let batch = record_verdict(&vault.view(), &MAIL, verdict, place()).unwrap();
        let written = row_written(&batch, &MAIL).unwrap();
        assert_eq!(written.in_force.last(), Some(&active.content_hash()));
        vault.commit(batch);
        assert_eq!(body(&vault.row()), written);
    }
}

proptest! {
    #[test]
    fn pin_in_force_dominance_and_pruning_preserve_c76_law(
        has_base in any::<bool>(),
        edges in prop::array::uniform6(any::<bool>()),
        perm_idx in 0usize..24,
        count in 2usize..=4,
    ) {
        let releases = [1, 2, 3, 4, 5].map(|v| mail(Version::new(v, 0, 0)));
        let decls: Vec<_> = releases[..=count].iter().collect();
        // Version i reaches itself. The expected reader is the latest release
        // reachable from every tip of the generated history.
        let mut tips = BTreeSet::from_iter(1..=count);
        let mut history: Vec<_> = (0..=count).map(|i| BTreeSet::from([i])).collect();
        if has_base {
            for branch in &mut history[1..] {
                branch.insert(0);
            }
        }
        let pairs = [(2, 1), (3, 1), (3, 2), (4, 1), (4, 2), (4, 3)];
        for ((new, old), linked) in pairs.into_iter().zip(edges) {
            if linked && new <= count {
                tips.remove(&old);
                let inherited = history[old].clone();
                history[new].extend(inherited);
            }
        }
        let expected = (0..=count)
            .rev()
            .find(|i| tips.iter().all(|&tip| history[tip].contains(i)))
            .map(|i| decls[i].pin());
        let mut branches: Vec<_> = history.into_iter().enumerate().skip(1).map(|(i, mut prior)| {
            prior.remove(&i);
            let saw = prior.into_iter().map(|n| decls[n].pin()).collect();
            PinChoice { pin: decls[i].pin(), saw }
        }).collect();

        let mut k = perm_idx;
        for i in (1..count).rev() {
            branches.swap(i, k % (i + 1));
            k /= i + 1;
        }
        let choice = branches.remove(0);
        let apart = branches.remove(0);
        let mut row = body(&synth_catalogue_row(
            choice,
            Some(apart),
            &decls,
            PackState::Removed,
            1,
            1,
        ));
        row.in_force.clear();
        row.extra_apart = branches;
        prop_assert_eq!(row.pin_in_force(), expected.clone());

        // Reinstalling the same pin reconciles the split without inventing a new choice.
        let mut vault = Catalogue::new();
        vault.receive(&row);
        let stored = body(&vault.row());
        prop_assert_eq!(stored.pin_in_force(), expected.clone());
        let same = stored.declaration(&stored.choice.pin.hash).unwrap();
        let (reinstalled, batch) = install_given(&vault.view(), &same, false, place()).unwrap();
        vault.commit(batch);
        let final_row = body(&vault.row());
        prop_assert_eq!(&final_row, &reinstalled);
        prop_assert_eq!(final_row.pin_in_force(), expected);
        prop_assert!(final_row.apart.is_some() || final_row.extra_apart.is_empty());
        let tail: Vec<_> = final_row
            .apart
            .iter()
            .chain(&final_row.extra_apart)
            .collect();
        for other in &tail {
            prop_assert_ne!(&other.pin, &final_row.choice.pin);
            prop_assert!(!final_row.choice.saw.contains(&other.pin));
        }
        for pair in tail.windows(2) {
            prop_assert!(
                (pair[0].pin.version, pair[0].pin.hash) >= (pair[1].pin.version, pair[1].pin.hash)
            );
        }
    }
}
