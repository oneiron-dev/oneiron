use super::*;
use core_checkin::{GuardedEffect, keys::LAST_OWNER_LOCKOUT};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueBound};

use core_setting::{
    ACT_SET, Electorate, GOVERNANCE_RECOVERY_DELAY_MS, GovernanceProof, GovernanceReviewPayload,
    Governors, RecoveryPolicy, SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite,
};

use By::{Member, Owner};
use core_decls::setting::Value::{Bool, Int};
enum By {
    Owner,
    Member,
}

fn delegate(review: GovernanceReviewPayload) -> Option<GovernanceProof> {
    Some(GovernanceProof::Delegate {
        previous: None,
        review,
    })
}
const MODE: Name = Name::new("probe.choice");

fn governed() -> Second {
    let mut vault = second();
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys.extend(core_checkin::setting_keys());
    core.keys
        .push(core_setting::governance_recovery_delay_key());
    let mut probe = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    probe.keys.push(
        KeyDecl::new(MODE, Int(1), Int(1), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
            .risky(),
    );
    vault.m.tables = Arc::new(put_together(&core, &[probe]).unwrap());
    vault
}

fn area(slot: &SlotId) -> Place {
    match slot.place {
        SettingPlace::Project(p) => settings::project(p),
        _ => vault_place(),
    }
}

fn at_vault(key: Name) -> SlotId {
    SlotId {
        key,
        place: SettingPlace::Vault,
    }
}

fn world() -> Name {
    GuardedEffect::WorldWideningByAgent.switch_key().unwrap()
}

impl Second {
    fn signed(&mut self, who: By, kind: Name, payload: Vec<u8>) -> SignedAct {
        let key = match who {
            Owner => &self.a.owner,
            Member => &self.k2,
        };
        self.a.s.next(&self.m, key, self.a.vault, kind, payload)
    }

    fn review(
        &self,
        slot: &SlotId,
        governors: Governors,
        bound: Option<ValueBound>,
        none: bool,
    ) -> Result<GovernanceReviewPayload, Refusal> {
        let next = Moment(11 + self.a.s.seq[&self.a.owner_pub]);
        self.m.folded.with_governance(
            &self.m.view(),
            &self.m.tables.keys,
            &slot.key,
            area(slot),
            first_person(),
            true,
            next,
            None,
            |at| {
                self.m
                    .folded
                    .setting
                    .review_delegation(at, slot.clone(), governors, bound, none)
            },
        )
    }

    fn value(&self, slot: &SlotId) -> SlotRead {
        let keys = &self.m.tables.keys;
        let empty = SlotRead::Value(keys.require(&slot.key).unwrap().default.clone());
        self.m.folded.setting.read(slot, keys, &empty).unwrap().0
    }

    fn edit(
        &mut self,
        who: By,
        slot: &SlotId,
        value: Value,
        proof: Option<GovernanceProof>,
        refused: Option<Name>,
    ) -> Id {
        let write = SlotWrite::set(
            slot.key.clone(),
            slot.place,
            &value,
            self.m.folded.setting.heads(slot),
        );
        let payload = SettingActPayload {
            writes: vec![write],
        };
        let bytes = match proof {
            Some(p) => payload.encode_governed(area(slot), &p),
            None => payload.encode(),
        };
        let act = self.signed(who, ACT_SET, bytes);
        if let Some(word) = refused {
            self.m.refuses(&act, word);
        } else {
            assert_eq!(
                self.m.take(&act),
                FoldOutcome::Counted,
                "{:?}",
                log::verdict(&self.m.view(), &act.id())
            );
        }
        act.id().0
    }
}

#[test]
fn p09_electorate_quorum_dedup_recovery_and_no_recovery_honesty() {
    use GovernanceProof::*;
    use core_setting::words::{
        BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET as QUORUM, GOVERNANCE_RECOVERY_PENDING as WAIT,
    };
    let mut v = governed();
    let board = Governors::AtLeast {
        k: 2,
        electorate: Electorate::Named([first_person().0, v.p2.0].into()),
    };
    let slot = |label| SlotId {
        key: MODE,
        place: SettingPlace::Project(id(label)),
    };
    let (slot, other) = (slot("a"), slot("b"));
    let modes = ValueBound::OneOf(vec![Int(1), Int(2)]);
    let review = v.review(&slot, board.clone(), Some(modes), false).unwrap();
    let version = v.edit(Owner, &slot, Int(1), delegate(review), None);
    let vote = Some(Vote { version });
    let one = v.edit(Member, &slot, Int(2), vote.clone(), None);
    let same = v.edit(Member, &slot, Int(2), vote.clone(), None);
    let different = v.edit(Owner, &slot, Int(1), vote.clone(), None);
    let decide = |votes| Some(Decide { version, votes });
    for votes in [
        vec![one],
        vec![one, one],
        vec![one, same],
        vec![one, different],
    ] {
        v.edit(Member, &slot, Int(2), decide(votes), Some(QUORUM));
    }
    v.edit(Member, &slot, Int(3), vote.clone(), Some(BOUND_REFUSED));
    v.edit(Member, &other, Int(2), vote.clone(), Some(QUORUM));
    assert_eq!(v.value(&slot), SlotRead::Value(Int(1)));
    let two = v.edit(Owner, &slot, Int(2), vote, None);
    v.edit(Member, &other, Int(2), decide(vec![one, two]), Some(QUORUM));
    v.edit(Member, &slot, Int(2), decide(vec![one, two]), None);
    assert_eq!(v.value(&slot), SlotRead::Value(Int(2)));
    v.edit(Member, &slot, Int(2), decide(vec![one, two]), Some(QUORUM));
    v.edit(Owner, &slot, Int(1), Some(Recover { version }), Some(WAIT));

    v.edit(
        Owner,
        &at_vault(GOVERNANCE_RECOVERY_DELAY_MS),
        Int(2),
        None,
        None,
    );
    let review = v
        .review(&other, board.clone(), Some(ValueBound::Any), false)
        .unwrap();
    let version = v.edit(Owner, &other, Int(1), delegate(review), None);
    v.edit(Owner, &other, Int(4), Some(Recover { version }), Some(WAIT));
    let recovered = v.edit(Owner, &other, Int(4), Some(Recover { version }), None);
    assert!(v.m.folded.setting.delegation(&other, None).is_none());
    let review = v
        .review(&other, board, Some(ValueBound::Any), true)
        .unwrap();
    assert_eq!(review.recovery, RecoveryPolicy::AcknowledgedNone);
    assert_eq!(review.recovery_deadline, None);
    let grant = Delegate {
        previous: Some(recovered),
        review,
    };
    let version = v.edit(Owner, &other, Int(4), Some(grant), None);
    let one = v.edit(Member, &other, Int(7), Some(Vote { version }), None);
    let two = v.edit(Owner, &other, Int(7), Some(Vote { version }), None);
    v.edit(
        Member,
        &other,
        Int(7),
        Some(Decide {
            version,
            votes: vec![one, two],
        }),
        None,
    );
    v.edit(Owner, &other, Int(1), Some(Recover { version }), Some(WAIT));
    v.edit(Owner, &other, Int(1), None, Some(WAIT));
    assert_eq!(v.value(&other), SlotRead::Value(Int(7)));
    assert_eq!(*opened(&v.m).setting, *v.m.folded.setting);
}

#[test]
fn p09_last_owner_lockout_all_three_paths_and_replay_convergence() {
    use core_checkin::act::LockoutReview;
    use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
    use core_setting::words::{BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET};
    let lock = at_vault(LAST_OWNER_LOCKOUT);
    for kind in [
        grant_kinds::TAKE_BACK,
        KIND_PERSON_PUT_OUT,
        grant_kinds::LIMIT,
    ] {
        for (off, acknowledge) in [(false, false), (false, true), (true, false)] {
            let mut v = governed();
            if off {
                v.edit(Owner, &lock, Bool(false), None, None);
            }
            let Second { mut a, mut m, .. } = v;
            let grant = first_owner_grant(&a);
            let mut payload = if kind == grant_kinds::TAKE_BACK {
                bytes(&TakeBack { grant })
            } else if kind == KIND_PERSON_PUT_OUT {
                // Root standing is independent of the lockout switch.
                let (_, to) = a.s.key();

                a.submit(
                    &mut m,
                    core_vault::part::KIND_ROOT_HANDED_ON,
                    bytes(&core_vault::part::RootHandedOn { to }),
                );
                leave(first_person())
            } else {
                bytes(&ChangeSet {
                    change_set_id: id("limit"),
                    authored_under: Some(grant),
                    change: Edit::Block(Limit {
                        subject: Holder::person(first_person()),
                        reach: Reach::Vault,
                        kind: LimitKind::Deny,
                        expires: Some(Moment(500)),
                    }),
                })
            };
            if acknowledge {
                payload.extend(bytes(&LockoutReview::for_action(kind.clone())));
            }
            let act = a.by_owner(&m, kind.clone(), payload);
            let before = m.folded.clone();
            let result = m.take(&act);
            let allowed = off || acknowledge;
            assert_eq!(
                result == FoldOutcome::Counted,
                allowed,
                "{kind} {off} {acknowledge}: {:?}",
                log::verdict(&m.view(), &act.id())
            );
            let after = opened(&m);
            assert_eq!(
                after.allows_zero_owners(),
                allowed && kind != grant_kinds::LIMIT
            );
            assert_eq!(
                core_grant::judge::available_owners(&after.grant, &after.people, Moment(100))
                    .is_empty(),
                allowed
            );
            if kind == grant_kinds::LIMIT {
                assert_eq!(
                    core_grant::judge::available_owners(&after.grant, &after.people, Moment(500)),
                    [first_person()]
                );
            } else if allowed {
                check_ways_remain(&before, &after).unwrap();
                assert_eq!(
                    core_people::start::check_commit(
                        &after.people,
                        &after.rooting(),
                        after.owners()
                    )
                    .unwrap_err()
                    .word,
                    core_people::words::NO_OWNER_IN
                );
            }
        }
    }

    // The same two withdrawals arrive in both orders. The second branch has
    // not seen the first withdrawal; only the switch at their shared parents counts.
    for off in [false, true] {
        let mut v = governed();
        if off {
            let id = v.edit(Owner, &lock, Bool(false), None, None);
            v.acts.push(log::act(&v.m.view(), &ActId(id)).unwrap());
        }
        let root = first_owner_grant(&v.a);
        let give = v.a.give(&mut v.m, &owner_role(v.p2));
        let (key, more) = an_owner_key_from_their_kit(&mut v.a, &mut v.m, v.p2, &v.k2);
        let first =
            v.a.by_owner(&v.m, grant_kinds::TAKE_BACK, revoke_grant(give.id()));
        let second = v.a.s.next(
            &v.m,
            &key,
            v.a.vault,
            grant_kinds::TAKE_BACK,
            bytes(&TakeBack { grant: root }),
        );
        v.acts.push(give);
        v.acts.extend(more);
        let merged = every_arrival_order_on(&v.m.tables, &v.acts, &[first, second]);
        assert_eq!(merged.folded.owners().is_empty(), off);
        assert_eq!(merged.folded.allows_zero_owners(), off);
    }

    // A concurrent switch-off does not authorize an end whose parents held the guard on.
    let mut v = governed();
    let naming = core_grant::setting_key_power(&lock.key).unwrap();
    v.acts
        .push(v.a.give(&mut v.m, &give_of(Holder::person(v.p2), naming)));
    let grant = first_owner_grant(&v.a);
    let remove = v.signed(Owner, grant_kinds::TAKE_BACK, bytes(&TakeBack { grant }));
    let write = SlotWrite::set(lock.key.clone(), lock.place, &Bool(false), vec![]);
    let payload = SettingActPayload {
        writes: vec![write],
    }
    .encode();
    let switch = v.signed(Member, ACT_SET, payload);
    let merged = every_arrival_order_on(&v.m.tables, &v.acts, &[switch, remove]);
    assert!(!merged.folded.lockout_guard(&merged.tables.keys, false));
    assert_eq!(merged.folded.owners(), &[first_person()]);

    let mut v = governed();
    for slot in [&lock, &at_vault(world())] {
        v.edit(Member, slot, Bool(false), None, None);
        assert_eq!(v.value(slot), SlotRead::Value(Bool(true)));
    }
    let review = v
        .review(
            &lock,
            Governors::Steward(v.p2.0),
            Some(ValueBound::OneOf(vec![Bool(false)])),
            false,
        )
        .unwrap();

    let version = v.edit(Owner, &lock, Bool(true), delegate(review), None);
    let proof = Some(GovernanceProof::Decide {
        version,
        votes: vec![],
    });
    v.edit(Member, &lock, Bool(false), None, Some(BOUND_REFUSED));
    v.edit(
        Member,
        &at_vault(world()),
        Bool(false),
        proof.clone(),
        Some(GOVERNANCE_QUORUM_UNMET),
    );
    v.edit(
        Member,
        &lock,
        Bool(true),
        proof.clone(),
        Some(BOUND_REFUSED),
    );
    v.edit(Member, &lock, Bool(false), proof, None);
    assert!(!v.m.folded.lockout_guard(&v.m.tables.keys, false));
    let mark = core_setting::MarkMove {
        key: LAST_OWNER_LOCKOUT,
        to: SetBy::Normal,
    };
    let act = v.signed(Member, core_setting::ACT_MOVE_MARK, mark.encode());
    v.m.refuses(&act, core_setting::words::MARK_MOVE_NEEDS_OWNER);
}

#[test]
fn p09_policy_seed_authorized_override_and_unauthorized_attempt_evidence() {
    use core_setting::words::{BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET, RISKY_NEEDS_OWNER};
    let mut v = governed();
    let slot = SlotId {
        key: MODE,
        place: SettingPlace::Project(id("policy")),
    };
    assert!(v.m.folded.setting.delegation(&slot, None).is_none());
    let steward = Governors::Steward(v.p2.0);
    let review = v
        .review(&slot, steward.clone(), Some(ValueBound::Any), false)
        .unwrap();
    assert_eq!(review.scope, slot);
    assert_eq!(
        review.recovery,
        RecoveryPolicy::OwnerAfterDelay(604_800_000)
    );
    assert_eq!(review.bound, ValueBound::Any);
    assert!(review.loss_of_access.contains("suspended"));
    for bound in [
        None,
        Some(ValueBound::Meet),
        Some(ValueBound::NoWiderThan(Int(1))),
        Some(ValueBound::OneOf(vec![Int(2), Int(1)])),
    ] {
        assert_eq!(
            v.review(&slot, steward.clone(), bound, false)
                .unwrap_err()
                .word,
            BOUND_REFUSED
        );
    }
    v.edit(
        Member,
        &slot,
        Int(1),
        delegate(review.clone()),
        Some(RISKY_NEEDS_OWNER),
    );
    let mut tampered = v
        .review(&slot, steward.clone(), Some(ValueBound::Any), true)
        .unwrap();
    tampered.loss_of_access.clear();
    v.edit(
        Owner,
        &slot,
        Int(1),
        delegate(tampered),
        Some(GOVERNANCE_QUORUM_UNMET),
    );
    assert!(v.m.folded.setting.delegation(&slot, None).is_none());
    for (key, default, changed) in [
        (GOVERNANCE_RECOVERY_DELAY_MS, Int(604_800_000), Int(300)),
        (LAST_OWNER_LOCKOUT, Bool(true), Bool(false)),
        (world(), Bool(true), Bool(false)),
        (
            core_checkin::keys::MULTI_OWNER_ERASE_VETO_MS,
            Int(604_800_000),
            Int(400),
        ),
    ] {
        let key = at_vault(key);
        assert_eq!(v.value(&key), SlotRead::Value(default.clone()));
        v.edit(Member, &key, changed.clone(), None, None);
        assert_eq!(v.value(&key), SlotRead::Value(default));
        v.edit(Owner, &key, changed.clone(), None, None);
        assert_eq!(v.value(&key), SlotRead::Value(changed));
    }
    let review = v
        .review(&slot, steward, Some(ValueBound::OneOf(vec![Int(2)])), false)
        .unwrap();
    let version = v.edit(Owner, &slot, Int(1), delegate(review.clone()), None);
    assert_eq!(
        review.recovery_deadline,
        Some(310 + v.a.s.seq[&v.a.owner_pub])
    );
    assert_eq!(
        v.m.folded.setting.delegation(&slot, None),
        Some((version, &review))
    );
    let proof = Some(GovernanceProof::Decide {
        version,
        votes: vec![],
    });
    v.edit(Member, &slot, Int(3), proof.clone(), Some(BOUND_REFUSED));
    v.edit(Member, &slot, Int(2), proof, None);
    assert_eq!(v.value(&slot), SlotRead::Value(Int(2)));
    let circle = core_grant::ChangeSet {
        authored_under: None,
        change_set_id: id("circular"),
        change: core_grant::Change::Bind(core_grant::Membership {
            subject: Holder::person(v.p2),
            circle: core_grant::circles::starter(core_grant::circles::OWNERS),
            pin: None,
            expires: None,
            timed_release: false,
        }),
    };
    let act = v.signed(Owner, circle.kind(), bytes(&circle));
    v.m.refuses(&act, core_grant::words::CIRCULAR_OWNERS_ELECTORATE);
}
