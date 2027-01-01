//! A grantor can tighten a child’s settings only while the grant stands.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::{Author, Mode, Subject, Whom, classes, effects, words};
use core_decls::grant::{Reach, pack_holder, powers, roles};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue, Sync, Value, ValueInForce};
use core_gate::commit::every_receipt;
use core_gate::core_body::part_a::setting::{self, Change};
use core_gate::core_body::part_a::words::{OUTSIDE_THE_PLACE, PACK_ACTOR_UNNAMED};
use core_gate::core_body::part_b::checkin::ModeChange::{Clear, Put};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::open::vault_place;
use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::{Answer, HeardChanges, HeardHow, InnerCall};
use core_setting::{Direction, RowRelation, SettingPlace, Source};

const SETPACK: Name = Name::new("setpack");
const SETPACK_TRIGGER: Name = Name::new("setpack.trigger");
const SETPACK_FIRE: Name = Name::new("setpack.fire");
const SETPACK_KEY: Name = Name::new("setpack.limit");

const PARPACK: Name = Name::new("parpack");
const PARPACK_PING: Name = Name::new("parpack.ping");
const CHILD_CAP: Name = Name::new("parpack.cap");

fn limit(name: Name, default: i64, scope: PlaceKind) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Int(default),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .at(&[PlaceKind::Vault, scope])
}

fn setpack() -> Pack {
    let mut d = hears(SETPACK, &[SETPACK_TRIGGER]);
    d.kinds = vec![table(&SETPACK_TRIGGER)];
    d.verbs.push(writes(&SETPACK, &SETPACK_FIRE));
    d.keys
        .push(limit(SETPACK_KEY, 10, PlaceKind::Machine).sync(Sync::Install));
    d.grant_asked.powers.insert(setting::SET);
    pack_of(d, |run| {
        if *run.verb == SETPACK_FIRE {
            return Ok(run.put(&SETPACK_TRIGGER, &run.args::<i64>()));
        }
        assert_eq!(*run.verb, Name::new("setpack.heard"));
        for change in HeardChanges::read(run.input)?.changes {
            if change.kind != SETPACK_TRIGGER || change.how != HeardHow::Written {
                continue;
            }
            let row = run.view.get(&change.key).expect("written trigger");
            let slot = SlotValue {
                key: SETPACK_KEY,
                place: SettingPlace::Vault,
                value: Value::Int(row.read().expect("trigger payload")),
            };
            let input = plain_input(&slot);
            match run.core.call_verb(&setting::SET, &input.encode()) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(h) => return Ok(Answer::waiting_on(h)),
                InnerCall::Refused(r) => return Err(r),
            }
        }
        Ok(Answer::default())
    })
}

#[test]
fn pack_actor_setting_write_resolves_and_lands() {
    let mut lab = Lab::with_packs(vec![setpack()]);
    lab.rest();
    let before: ValueInForce = lab.read(OWNER, setting::READ, &SETPACK_KEY);
    assert_eq!(
        (before.value, before.source),
        (Value::Int(10), Source::Default)
    );

    lab.owner(SETPACK_FIRE, &4_i64);
    lab.rest();
    let writes = every_receipt(&lab.rows())
        .into_iter()
        .filter(|r| r.verb == setting::SET && r.actor == pack_holder(&SETPACK));
    let [receipt]: [Receipt; 1] = writes
        .collect::<Vec<_>>()
        .try_into()
        .expect("exactly one setting.set by setpack");
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_ne!(receipt.word, Some(PACK_ACTOR_UNNAMED));
    let after: ValueInForce = lab.read(OWNER, setting::READ, &SETPACK_KEY);
    assert_eq!(
        (after.value, after.source),
        (Value::Int(4), Source::Row(SettingPlace::Vault))
    );
}

#[test]
fn grantor_parent_narrows_child_setting_and_mode_row() {
    let mut d = declared(PARPACK, &[PARPACK_PING]);
    d.keys.push(limit(CHILD_CAP, 20, PlaceKind::Person));
    let mut lab = Lab::with_packs(vec![pack_of(d, |_| Ok(says(&())))]);
    let powers = [
        powers::READ,
        powers::GIVE,
        powers::WRITE_MODE_ROW,
        setting::SET,
    ];
    let [parent, stranger] = ["Parent", "Stranger"].map(|name| lab.let_in(name, &powers));
    let child = lab.let_in_agent("Child", &[]);
    let give = lab.call(&parent, GIVE, &grant_of(child.holder(), &[powers::READ]));
    let grant = granted(&lab.settled(give));
    let place = SettingPlace::Person(child.person.0);
    let slot = |n| SlotValue {
        key: CHILD_CAP,
        place,
        value: Value::Int(n),
    };
    let row = |who: &Device, class| {
        mode_row(
            Subject::Class(class),
            Reach::Vault,
            Whom::Person(child.person),
            Mode::AlwaysAsk,
            Author::Parent(who.person),
        )
    };
    let change: Change = lab.read(&parent, setting::SET, &slot(5));
    assert_eq!(change.relation, RowRelation::Child);
    assert_eq!(change.direction, Direction::Tightens);
    let cap: ValueInForce = lab.read(&child, setting::READ, &CHILD_CAP);
    assert_eq!((cap.value, cap.source), (Value::Int(5), Source::Row(place)));
    let parent_row = row(&parent, classes::REVERSIBLE_WORK);
    lab.write_policy(&parent, vault_place(), Put(parent_row))
        .unwrap();

    let denied = |lab: &mut Lab, who: &Device, class| {
        assert_eq!(
            refused(lab.call(who, setting::SET, &slot(3))).word,
            OUTSIDE_THE_PLACE
        );
        assert_eq!(
            lab.write_policy(who, vault_place(), Put(row(who, class))),
            Err(words::NOT_YOUR_ROW)
        );
    };
    denied(&mut lab, &stranger, classes::REVERSIBLE_WORK);
    lab.take_back(grant);
    denied(&mut lab, &parent, classes::OUTBOUND_SEND);
}

#[test]
fn delegated_policy_holder_writes_mode_row_and_member_cannot() {
    let mut lab = Lab::rooted();
    let [a, b] = ["Project A", "Project B"].map(|name| lab.start_project(name, None).1);
    let [admin, deputy, member, steward] = [
        ("Admin", roles::ADMIN),
        ("Deputy", roles::DEPUTY),
        ("Member", roles::MEMBER),
        ("Steward", roles::STEWARD),
    ]
    .map(|(name, role)| {
        let who = lab.let_in(name, &[]);
        lab.give_role(who.holder(), role);
        who
    });
    let local = lab.let_in("ProjAdmin", &[]);
    lab.give_role_at(local.holder(), roles::ADMIN, a);

    let vault = vault_place();
    let policy = |who: &Device, at, class| {
        mode_row(
            Subject::Class(class),
            at,
            Whom::Everyone,
            Mode::AlwaysAsk,
            Author::PolicyHolder(who.person),
        )
    };
    let first = policy(&admin, Reach::Vault, classes::OUTBOUND_SEND);
    lab.write_policy(&admin, vault, Put(first.clone())).unwrap();
    lab.write_policy(&deputy, vault, Clear(first.id)).unwrap();
    let second = policy(&deputy, Reach::Vault, classes::OUTBOUND_SEND);
    lab.write_policy(&deputy, vault, Put(second.clone()))
        .unwrap();

    let loosening = |author| {
        mode_row(
            Subject::Effect(effects::ERASE),
            Reach::At(a),
            Whom::Everyone,
            Mode::AskWhenUnsure,
            author,
        )
    };
    let owner_only = loosening(Author::OwnerLoosening(admin.person));
    assert_eq!(
        lab.write_policy(&admin, vault, Put(owner_only)),
        Err(words::OWNER_ONLY)
    );
    let below_floor = loosening(Author::PolicyHolder(deputy.person));
    assert_eq!(
        lab.write_policy(&deputy, vault, Put(below_floor)),
        Err(words::FLOOR_NOT_LOOSENED)
    );
    let owner_row = loosening(Author::OwnerLoosening(lab.owner));
    lab.write_policy(OWNER, vault, Put(owner_row.clone()))
        .unwrap();
    assert_eq!(
        lab.write_policy(&admin, vault, Clear(owner_row.id)),
        Err(words::OWNER_ONLY)
    );

    // Keep the call at A. Put must use the requested reach, Clear the stored one.
    let here = policy(&local, Reach::At(a), classes::OUTBOUND_SEND);
    lab.write_policy(&local, a, Put(here.clone())).unwrap();
    for reach in [Reach::Vault, Reach::At(b)] {
        let outside = policy(&local, reach, classes::REVERSIBLE_WORK);
        assert_eq!(
            lab.write_policy(&local, a, Put(outside)),
            Err(words::NOT_A_POLICY_HOLDER)
        );
    }
    assert_eq!(
        lab.write_policy(&local, a, Clear(second.id)),
        Err(words::LOOSENING_OWN_ROW)
    );
    lab.write_policy(&local, a, Clear(here.id)).unwrap();

    for who in [&member, &steward] {
        let row = policy(who, Reach::Vault, classes::REVERSIBLE_WORK);
        assert_eq!(
            lab.write_policy(who, vault, Put(row)),
            Err(words::NOT_A_POLICY_HOLDER)
        );
        assert_eq!(
            lab.write_policy(who, vault, Clear(second.id)),
            Err(words::LOOSENING_OWN_ROW)
        );
    }
    let own = mode_row(
        Subject::Class(classes::REVERSIBLE_WORK),
        Reach::Vault,
        Whom::Person(member.person),
        Mode::AlwaysAsk,
        Author::Itself(member.person),
    );
    lab.write_policy(&member, vault, Put(own)).unwrap();
}
