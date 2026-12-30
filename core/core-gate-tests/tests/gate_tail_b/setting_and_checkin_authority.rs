//! Integration tests for pack actor resolution, Setting `Kin`, and Check-in delegated policy-holder
//! and grantor/parent mode-row authority through the real Gate.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_checkin::{Author, Mode, ModeRow, Reply, Subject, Whom, classes, effects, mode_row_id};
use core_decls::grant::{Reach, pack_holder, powers, roles};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotValue, Sync, Value, ValueInForce};
use core_gate::commit::every_receipt;
use core_gate::core_body::part_a::setting::{self, Change};
use core_gate::core_body::part_a::words::{OUTSIDE_THE_PLACE, PACK_ACTOR_UNNAMED};
use core_gate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::open::vault_place;
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::{ActInput, Answer, HeardChanges, HeardHow, InnerCall};
use core_rows::scope::Place;
use core_setting::{Direction, RowRelation, SettingPlace, Source};
use laboratory::*;

const SETPACK: Name = Name::new("setpack");
const SETPACK_TRIGGER: Name = Name::new("setpack.trigger");
const SETPACK_FIRE: Name = Name::new("setpack.fire");
const SETPACK_KEY: Name = Name::new("setpack.limit");

const PARPACK: Name = Name::new("parpack");
const PARPACK_PING: Name = Name::new("parpack.ping");
const CHILD_CAP: Name = Name::new("parpack.cap");

fn setpack() -> Pack {
    let mut d = hears(SETPACK, &[SETPACK_TRIGGER]);
    d.kinds = vec![table(&SETPACK_TRIGGER)];
    d.verbs.push(writes(&SETPACK, &SETPACK_FIRE));
    d.keys.push(
        KeyDecl::new(
            SETPACK_KEY,
            Value::Int(10),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine])
        .sync(Sync::Install),
    );
    d.grant_asked.powers.insert(setting::SET);
    let heard = Name::new("setpack.heard");
    pack_of(d, move |run| {
        if *run.verb == SETPACK_FIRE {
            let value: i64 = run.args();
            return Ok(run.put(&SETPACK_TRIGGER, &value));
        }
        if *run.verb == heard {
            let changes = HeardChanges::read(run.input)?;
            for change in changes.changes {
                if change.kind != SETPACK_TRIGGER || change.how != HeardHow::Written {
                    continue;
                }
                let Some(row) = run.view.get(&change.key) else {
                    continue;
                };
                let value: i64 = row.read().expect("trigger payload");
                let slot = SlotValue {
                    key: SETPACK_KEY,
                    place: SettingPlace::Vault,
                    value: Value::Int(value),
                };
                let frame = ActInput {
                    args: encode(&slot),
                    ..ActInput::default()
                }
                .encode();
                match run.core.call_verb(&setting::SET, &frame) {
                    InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                    InnerCall::Held(h) => return Ok(Answer::waiting_on(h)),
                    InnerCall::Refused(r) => return Err(r),
                }
            }
            return Ok(Answer::default());
        }
        unreachable!("unexpected verb {}", run.verb);
    })
}

fn parpack() -> Pack {
    let mut d = declared(PARPACK, &[PARPACK_PING]);
    d.keys.push(
        KeyDecl::new(
            CHILD_CAP,
            Value::Int(20),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
    );
    pack_of(d, |_| Ok(says(&())))
}

fn mode_row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        at,
        whom,
        mode,
        author,
    }
}

/// Runs `checkin.write_mode_row` through the Gate, settling Check-in's `SECURITY_CONTROL_OFF` ask
/// with the Owner's once-approval when held, and returns `Ok(receipt)` when applied or `Err(word)`
/// when refused by `write_mode_row` or the door.
fn run_mode_change<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    change: &ModeChange,
    place: Place,
) -> Result<Receipt, Name> {
    match lab.call_at(who, WRITE_MODE_ROW, change, place) {
        CallAnswer::Done { receipt, .. } => Ok(receipt),
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        CallAnswer::Held { held, receipt } => {
            done(lab.answer(OWNER, held, Reply::ApproveOnce));
            let report = lab.tick();
            if let Some(found) = report.receipts.into_iter().find(|r| r.call == receipt.call) {
                return match found.end {
                    ReceiptEnd::Applied => Ok(found),
                    ReceiptEnd::Refused => Err(found.word.expect("refused receipt carries word")),
                    other => panic!("unexpected receipt end: {other:?}"),
                };
            }
            if let Some(err) = report.refused.into_iter().next() {
                return Err(err.word);
            }
            panic!("held write_mode_row neither applied nor refused on tick");
        }
    }
}

#[test]
fn pack_actor_setting_write_resolves_and_lands() {
    let mut lab = Lab::with_packs(vec![setpack()]);
    lab.rest();

    let before: ValueInForce = lab.read(OWNER, setting::READ, &SETPACK_KEY);
    assert_eq!(before.value, Value::Int(10));
    assert_eq!(before.source, Source::Default);

    // Trigger setpack's own hearing work: its nested `setting.set` runs as `pack_holder(&SETPACK)`.
    lab.owner(SETPACK_FIRE, &4_i64);
    lab.rest();

    let set_receipts: Vec<Receipt> = every_receipt(&lab.rows())
        .into_iter()
        .filter(|r| r.verb == setting::SET && r.actor == pack_holder(&SETPACK))
        .collect();
    assert_eq!(
        set_receipts.len(),
        1,
        "pack actor's setting.set must run once"
    );
    assert_eq!(
        set_receipts[0].end,
        ReceiptEnd::Applied,
        "pack actor setting write must land instead of refusing gate.pack_actor_unnamed: {:?}",
        set_receipts[0]
    );
    assert_ne!(set_receipts[0].word, Some(PACK_ACTOR_UNNAMED));

    let after: ValueInForce = lab.read(OWNER, setting::READ, &SETPACK_KEY);
    assert_eq!(after.value, Value::Int(4));
    assert_eq!(after.source, Source::Row(SettingPlace::Vault));
}

#[test]
fn grantor_parent_narrows_child_setting_and_mode_row() {
    let mut lab = Lab::with_packs(vec![parpack()]);

    // Both parent and stranger hold identical powers; ONLY parent is child's verified grantor.
    let shared_powers = [
        powers::READ,
        powers::GIVE,
        powers::WRITE_MODE_ROW,
        setting::SET,
    ];
    let parent = lab.let_in("Parent", &shared_powers);
    let stranger = lab.let_in("Stranger", &shared_powers);
    let child = lab.let_in_agent("Child", &[]);

    // Parent gives child a standing Grant so grant.giver == Giver::Person(parent.person).
    let give_answer = lab.call(&parent, GIVE, &grant_of(child.holder(), &[powers::READ]));
    let child_grant_receipt = lab.settled(give_answer);
    let child_grant_id = granted(&child_grant_receipt);

    // 1. Parent writes child's `SettingPlace::Person(child)` setting -> RowRelation::Child.
    let child_slot = SettingPlace::Person(child.person.0);
    let set_child = SlotValue {
        key: CHILD_CAP,
        place: child_slot,
        value: Value::Int(5),
    };
    let change: Change = decode(&done(lab.call(&parent, setting::SET, &set_child)).0);
    assert_eq!(change.relation, RowRelation::Child);
    assert_eq!(change.direction, Direction::Tightens);
    let child_read: ValueInForce = lab.read(&child, setting::READ, &CHILD_CAP);
    assert_eq!(child_read.value, Value::Int(5));
    assert_eq!(child_read.source, Source::Row(child_slot));

    // Unrelated non-grantor is refused OUTSIDE_THE_PLACE on child's setting slot.
    let stranger_set = SlotValue {
        key: CHILD_CAP,
        place: child_slot,
        value: Value::Int(3),
    };
    assert_eq!(
        refused(lab.call(&stranger, setting::SET, &stranger_set)).word,
        OUTSIDE_THE_PLACE
    );

    // 2. Parent narrows child's mode row with `Author::Parent(parent)` -> lands.
    let parent_row = mode_row(
        Subject::Class(classes::REVERSIBLE_WORK),
        Reach::Vault,
        Whom::Person(child.person),
        Mode::AlwaysAsk,
        Author::Parent(parent.person),
    );
    run_mode_change(
        &mut lab,
        &parent,
        &ModeChange::Put(parent_row.clone()),
        vault_place(),
    )
    .expect("verified grantor narrows child's mode row");
    assert!(
        core_checkin::read_mode_rows(&lab.rows())
            .rows
            .iter()
            .any(|r| r.id == parent_row.id)
    );

    // Unrelated non-grantor is refused `checkin.not_your_row` on `Author::Parent`.
    let stranger_row = mode_row(
        Subject::Class(classes::REVERSIBLE_WORK),
        Reach::Vault,
        Whom::Person(child.person),
        Mode::AlwaysAsk,
        Author::Parent(stranger.person),
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &stranger,
            &ModeChange::Put(stranger_row),
            vault_place(),
        ),
        Err(core_checkin::words::NOT_YOUR_ROW)
    );

    // 3. After revoking child's Grant, parent is no longer grantor and is refused on both paths.
    lab.take_back(child_grant_id);
    assert_eq!(
        refused(lab.call(&parent, setting::SET, &stranger_set)).word,
        OUTSIDE_THE_PLACE
    );
    let after_revoke_row = mode_row(
        Subject::Class(classes::OUTBOUND_SEND),
        Reach::Vault,
        Whom::Person(child.person),
        Mode::AlwaysAsk,
        Author::Parent(parent.person),
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &parent,
            &ModeChange::Put(after_revoke_row),
            vault_place(),
        ),
        Err(core_checkin::words::NOT_YOUR_ROW)
    );
}

#[test]
fn delegated_policy_holder_writes_mode_row_and_member_cannot() {
    let mut lab = Lab::rooted();
    let (_proj_a, place_a) = lab.start_project("Project A", None);
    let (_proj_b, place_b) = lab.start_project("Project B", None);

    let admin = lab.let_in("Admin", &[]);
    lab.give_role(admin.holder(), roles::ADMIN);

    let deputy = lab.let_in("Deputy", &[]);
    lab.give_role(deputy.holder(), roles::DEPUTY);

    let proj_admin = lab.let_in("ProjAdmin", &[]);
    lab.give_role_at(proj_admin.holder(), roles::ADMIN, place_a);

    let member = lab.let_in("Member", &[]);
    lab.give_role(member.holder(), roles::MEMBER);

    let steward = lab.let_in("Steward", &[]);
    lab.give_role(steward.holder(), roles::STEWARD);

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
    let admin_row = policy(&admin, Reach::Vault, classes::OUTBOUND_SEND);
    let stored = |lab: &Lab| {
        core_checkin::read_mode_rows(&lab.rows())
            .rows
            .iter()
            .any(|r| r == &admin_row)
    };
    run_mode_change(&mut lab, &admin, &ModeChange::Put(admin_row.clone()), vault).unwrap();
    assert!(stored(&lab));
    run_mode_change(&mut lab, &deputy, &ModeChange::Clear(admin_row.id), vault).unwrap();
    assert!(!stored(&lab));
    let deputy_row = policy(&deputy, Reach::Vault, classes::OUTBOUND_SEND);
    run_mode_change(
        &mut lab,
        &deputy,
        &ModeChange::Put(deputy_row.clone()),
        vault,
    )
    .unwrap();

    let loosening = |author| {
        mode_row(
            Subject::Effect(effects::ERASE),
            Reach::At(place_a),
            Whom::Everyone,
            Mode::AskWhenUnsure,
            author,
        )
    };
    let owner_only = loosening(Author::OwnerLoosening(admin.person));
    assert_eq!(
        run_mode_change(&mut lab, &admin, &ModeChange::Put(owner_only), vault),
        Err(core_checkin::words::OWNER_ONLY)
    );
    let below_floor = loosening(Author::PolicyHolder(deputy.person));
    assert_eq!(
        run_mode_change(&mut lab, &deputy, &ModeChange::Put(below_floor), vault),
        Err(core_checkin::words::FLOOR_NOT_LOOSENED)
    );
    let owner_row = loosening(Author::OwnerLoosening(lab.owner));
    run_mode_change(&mut lab, OWNER, &ModeChange::Put(owner_row.clone()), vault).unwrap();
    assert_eq!(
        run_mode_change(&mut lab, &admin, &ModeChange::Clear(owner_row.id), vault),
        Err(core_checkin::words::OWNER_ONLY)
    );

    // Keep the call at A: Put must use the requested reach, Clear the stored reach.
    let here = policy(&proj_admin, Reach::At(place_a), classes::OUTBOUND_SEND);
    run_mode_change(
        &mut lab,
        &proj_admin,
        &ModeChange::Put(here.clone()),
        place_a,
    )
    .unwrap();
    for reach in [Reach::Vault, Reach::At(place_b)] {
        let outside = policy(&proj_admin, reach, classes::REVERSIBLE_WORK);
        assert_eq!(
            run_mode_change(&mut lab, &proj_admin, &ModeChange::Put(outside), place_a),
            Err(core_checkin::words::NOT_A_POLICY_HOLDER)
        );
    }
    assert_eq!(
        run_mode_change(
            &mut lab,
            &proj_admin,
            &ModeChange::Clear(deputy_row.id),
            place_a
        ),
        Err(core_checkin::words::LOOSENING_OWN_ROW)
    );
    run_mode_change(&mut lab, &proj_admin, &ModeChange::Clear(here.id), place_a).unwrap();

    for who in [&member, &steward] {
        let row = policy(who, Reach::Vault, classes::REVERSIBLE_WORK);
        assert_eq!(
            run_mode_change(&mut lab, who, &ModeChange::Put(row), vault),
            Err(core_checkin::words::NOT_A_POLICY_HOLDER)
        );
        assert_eq!(
            run_mode_change(&mut lab, who, &ModeChange::Clear(deputy_row.id), vault),
            Err(core_checkin::words::LOOSENING_OWN_ROW)
        );
    }

    // Plain Member can still tighten their own row with Author::Itself.
    let member_self = mode_row(
        Subject::Class(classes::REVERSIBLE_WORK),
        Reach::Vault,
        Whom::Person(member.person),
        Mode::AlwaysAsk,
        Author::Itself(member.person),
    );
    run_mode_change(
        &mut lab,
        &member,
        &ModeChange::Put(member_self),
        vault_place(),
    )
    .expect("member still tightens own row");
}
