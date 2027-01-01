use super::*;
use crate::fold::{
    act_at,
    tests::{
        id,
        settings::{Participant, Settings, project, removing, text_key},
    },
};
use core_decls::setting::PlaceKind;
use core_grant::LimitKind;
use core_setting::{ACT_BATCH, ACT_MOVE_MARK, ACT_SET};

#[test]
fn slot_suppression_reach_and_positive_write_reach_separate_risky_and_normal() {
    use SettingPlace::*;
    let p = id("p");
    let c = id("c");
    let context = Place {
        facet: Axis::One(id("facet")),
        ..project(c)
    };
    for (slot, area, expected) in [
        (Project(p), None, Reach::At(project(p))),
        (Project(p), Some(project(p)), Reach::At(project(p))),
        (Project(p), Some(context), Reach::At(project(p))),
        (Circle(c), Some(context), Reach::At(context)),
        (Circle(c), None, Reach::Vault),
        (Vault, Some(context), Reach::Vault),
        (Person(id("person")), Some(context), Reach::Vault),
        (Machine(id("machine")), Some(context), Reach::Vault),
        (Item(id("item")), Some(context), Reach::Vault),
        (Row(id("row")), Some(context), Reach::Vault),
        (
            PersonAtRow {
                row: id("r"),
                person: id("p"),
            },
            Some(context),
            Reach::Vault,
        ),
    ] {
        assert_eq!(slot_suppression_reach(&slot, area), expected);
        for mark in [None, Some(SetBy::Normal)] {
            assert_eq!(positive_write_reach(mark, &slot, area), expected);
        }
        assert_eq!(
            positive_write_reach(Some(SetBy::Risky), &slot, area),
            Reach::Vault
        );
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Decisions {
    act_suppressed: bool,
    slot_suppressed: bool,
    owner_for_act: bool,
    owner_for_slot: bool,
    owner_grants: Vec<OwnerGrant>,
    set_grant: SetGrantVerdict,
    writes_live: bool,
}

fn both(
    s: &mut Settings,
    who: Participant,
    act: &Name,
    key: &Name,
    mark: SetBy,
    target: (SettingPlace, Option<Place>),
    narrow: bool,
) -> Decisions {
    let probe = s.sign(who, act.clone(), vec![]);
    let snapshot = s.m.view();
    let folded = &s.m.folded;
    let at = act_at(folded, probe.id(), &probe);
    let (holder, (place, area)) = (Holder::person(who.person), target);
    let reach = positive_write_reach(Some(mark), &place, area);
    let run = |auth: SettingAuthority<'_>| Decisions {
        act_suppressed: auth.act_suppressed(holder, act),
        slot_suppressed: auth.slot_write_suppressed(holder, act, key, &place, area, narrow),
        owner_for_act: auth.holder_is_owner_for_act(holder, act),
        owner_for_slot: auth.holder_is_owner_for_slot(holder, act, key, &place, area, narrow),
        owner_grants: auth.owner_grants_for_slot(
            holder,
            act,
            key,
            &place,
            area,
            narrow,
            &Reach::Vault,
        ),
        set_grant: auth.set_grant_at(holder, &reach),
        writes_live: auth.writes_grant_live(
            holder,
            act,
            [(key, &place)],
            |_| Some(mark),
            area,
            narrow,
        ),
    };
    let live = run(SettingAuthority::live(
        folded,
        &s.m.tables.keys,
        &snapshot,
        probe.body.at,
    ));
    let signed = run(SettingAuthority::for_act(folded, &snapshot, &probe, &at));
    assert_eq!(
        live, signed,
        "{holder:?} {act} {key} {target:?} narrow={narrow}"
    );
    live
}

#[test]
fn shared_evaluator_live_and_for_act_agree_under_vault_project_circle_and_key_limits() {
    use SetBy::{Normal, Risky};
    use SettingPlace::*;
    let normal = Name::new("probe.normal");
    let risky = Name::new("probe.risky");
    let other = Name::new("probe.other");
    let key = |name| {
        text_key(
            name,
            &[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle],
        )
    };
    let mut s = Settings::new([
        key(normal.clone()),
        key(risky.clone()).risky(),
        key(other.clone()),
    ]);
    let power = core_grant::judge::setting_key_power(&risky).unwrap();
    let owner = s.second_owner();
    let bob = s.member("bob");
    let carol = s.member("carol");
    s.grant(bob, Reach::Vault, [ACT_SET]);
    s.grant(carol, Reach::Vault, [ACT_SET, power.clone()]);

    let a = id("project-a");
    let b = id("project-b");
    let area = Place {
        facet: Axis::One(id("facet")),
        ..project(id("project-c"))
    };
    let circle = s.circle(area, 50);
    let control = (Project(b), Some(project(b)));
    let scopes = [
        (Reach::Vault, (Vault, None)),
        (Reach::At(project(a)), (Project(a), Some(project(a)))),
        (Reach::At(area), (circle, Some(area))),
    ];
    for (who, is_owner, explicit) in [
        (owner, true, false),
        (bob, false, false),
        (carol, false, true),
    ] {
        let unrestricted = |answer: Decisions| {
            assert!(!answer.act_suppressed && !answer.slot_suppressed);
            assert_eq!(answer.owner_for_act, is_owner);
            assert_eq!(answer.owner_for_slot, is_owner);
            assert_eq!(!answer.owner_grants.is_empty(), explicit);
            assert!(answer.writes_live);
        };
        for (reach, target) in scopes {
            let verbs = [ACT_SET, ACT_BATCH, ACT_MOVE_MARK];
            for verb in &verbs {
                unrestricted(both(&mut s, who, verb, &risky, Risky, target, false));
            }
            for limit in [
                LimitKind::Deny,
                removing(ACT_SET),
                removing(ACT_BATCH),
                removing(power.clone()),
            ] {
                let block = s.block(who, reach, limit.clone());
                let denies = |name: &Name| match &limit {
                    LimitKind::Deny => true,
                    LimitKind::Restrict { removes } => removes.contains(name),
                };
                for verb in &verbs {
                    let act = reach == Reach::Vault && denies(verb);
                    for (key, mark) in [(&risky, Risky), (&normal, Normal)] {
                        let slot =
                            denies(verb) || denies(&ACT_SET) || (mark == Risky && denies(&power));
                        let d = both(&mut s, who, verb, key, mark, target, false);
                        assert_eq!(d.act_suppressed, act);
                        assert_eq!(d.slot_suppressed, slot, "{limit:?} {verb} {key} {reach:?}");
                        if mark == Risky {
                            assert_eq!(d.owner_for_act, is_owner && !act);
                            assert_eq!(d.owner_for_slot, is_owner && !act && !slot);
                            assert_eq!(!d.owner_grants.is_empty(), explicit && !slot);
                        }
                        if *verb == ACT_SET || *verb == ACT_BATCH {
                            assert_eq!(d.writes_live, !act && !slot);
                        }
                    }
                    if reach != Reach::Vault {
                        unrestricted(both(&mut s, who, verb, &risky, Risky, control, true));
                    }
                }
                s.release(block);
                for verb in &verbs {
                    unrestricted(both(&mut s, who, verb, &risky, Risky, target, true));
                }
            }
        }
    }

    let limit = removing(core_grant::judge::setting_key_power(&normal).unwrap());
    let block = s.block(bob, Reach::At(project(a)), limit);
    for narrow in [false, true] {
        let d = both(
            &mut s,
            bob,
            &ACT_SET,
            &normal,
            Normal,
            (Vault, Some(project(a))),
            narrow,
        );
        assert_eq!(d.slot_suppressed, narrow);
        assert_eq!(d.writes_live, !narrow);
    }
    let d = both(
        &mut s,
        bob,
        &ACT_SET,
        &other,
        Normal,
        (Project(a), Some(project(a))),
        true,
    );
    assert!(!d.slot_suppressed && d.writes_live);
    s.release(block);

    let block = s.block(owner, Reach::Vault, removing(ACT_MOVE_MARK));
    let check =
        |s: &mut Settings, verb: &Name| both(s, owner, verb, &risky, Risky, (Vault, None), false);
    let denied = check(&mut s, &ACT_MOVE_MARK);
    assert!(denied.act_suppressed && !denied.owner_for_act);
    let allowed = check(&mut s, &ACT_SET);
    assert!(!allowed.act_suppressed && allowed.owner_for_act && allowed.owner_for_slot);
    s.release(block);
    let restored = check(&mut s, &ACT_MOVE_MARK);
    assert!(!restored.act_suppressed && restored.owner_for_act);
}
