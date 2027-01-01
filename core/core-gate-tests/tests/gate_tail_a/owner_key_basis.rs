//! Replayed and held calls use the owner access that still stands at commit time.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, Reach, pack_holder, powers};
use core_decls::schedule::{DAY_MS, JobDecl, When};
use core_decls::setting::{SlotValue, Value};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::open::vault_place;
use core_gate::{Origin, call};
use core_grant::fold::TakeBack;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_setting::SettingPlace;

#[track_caller]
fn opening_grant(lab: &mut Lab, who: &Device, place: Place) -> Option<core_base::fingerprint::Id> {
    let (said, receipt) = done(lab.call_at(who, COUNT, &(), place));
    let open = decode::<Option<usize>>(&said).is_some();
    assert!(!receipt.under.is_empty());
    open.then(|| receipt.under[0])
}

fn opening_at(place: Place, holder: Holder, power: &Name) -> core_grant::fold::Give {
    let mut give = grant_of(holder, std::slice::from_ref(power));
    give.reach = Reach::At(place);
    give
}

#[test]
fn owner_key_basis() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let (here, there) = (world("here"), world("there"));
    let (key, opening) = opening_of(&COUNT);
    let mina = lab.let_in("Mina", &[COUNT]);
    // Making Carol an Owner later cannot upgrade the legacy grant she gave earlier.
    let legacy_sk = core_grant::judge::setting_key_power(&key).unwrap();
    let carol = lab.let_in("Carol", &[powers::GIVE, legacy_sk.clone()]);
    lab.give(mina.holder(), &[key]);
    done(lab.call(&carol, GIVE, &grant_of(mina.holder(), &[legacy_sk])));
    lab.make_owner(&carol);
    assert_eq!(opening_grant(&mut lab, &mina, here), None);

    // When two grants reach the same place the lesser ID wins.
    let hers = granted(&done(lab.call(&carol, GIVE, &opening_at(here, mina.holder(), &opening))).1);
    assert_eq!(opening_grant(&mut lab, &mina, here), Some(hers.0));
    assert_eq!(opening_grant(&mut lab, &mina, there), None);
    let his = granted(&lab.owner(GIVE, &opening_at(here, mina.holder(), &opening)));
    assert_eq!(opening_grant(&mut lab, &mina, here), Some(hers.min(his).0));
    lab.take_back(his);

    // A Delegate grant also ends when its giver loses ownership.
    lab.take_back(hers);
    assert_eq!(opening_grant(&mut lab, &mina, here), None);
    let mut del_give = opening_at(here, mina.holder(), &opening);
    del_give.kind = GrantKind::Delegate {
        ends: Moment(lab.clock + 60_000),
    };
    let del = granted(&done(lab.call(&carol, GIVE, &del_give)).1);
    assert_eq!(opening_grant(&mut lab, &mina, here), Some(del.0));
    lab.take_back(lab.owner_grant_of(carol.holder()));
    assert_eq!(opening_grant(&mut lab, &mina, here), None);
    let mut ending = grant_of(mina.holder(), &[opening.clone()]);
    ending.kind = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(lab.clock + 5_000)),
    };
    let ending = granted(&lab.owner(GIVE, &ending));
    assert_eq!(opening_grant(&mut lab, &mina, here), Some(ending.0));
    let owner = Holder::person(lab.owner);
    let for_him = lab.call_for(&mina, owner, COUNT, &());
    assert_eq!(done_as::<Option<usize>>(for_him), None);
    lab.later(10_000);
    assert_eq!(opening_grant(&mut lab, &mina, here), None);

    // Renewing the work grant leaves an unused opening paused.
    lab.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int(3 * DAY_MS as i64),
    );
    let scout = lab.let_in_agent("Scout", &[]);
    let both = lab.give(scout.holder(), &[COUNT, opening]);
    assert_eq!(
        opening_grant(&mut lab, &scout, here),
        Some(both.0),
        "one Grant, named twice"
    );
    lab.take_back(both);
    lab.open_to(&scout, &COUNT);
    lab.later(3 * DAY_MS + 5_000);
    lab.give(scout.holder(), &[COUNT]);
    assert_eq!(opening_grant(&mut lab, &scout, here), None);
}

#[test]
fn who_holds_the_opening_may_set_its_key() {
    // The retired owner_open key refuses even the Owner. Role toggles use grant.set_power.
    let mut lab = Lab::with_door(Rooting::Rooted);
    let set = Name::new("setting.set");
    let [mina, sora] = ["Mina", "Sora"].map(|who| lab.let_in(who, &[COUNT, set.clone()]));
    lab.give_role(sora.holder(), core_decls::grant::roles::MEMBER);
    lab.open_to(&mina, &COUNT);
    let legacy = SlotValue {
        key: opening_of(&COUNT).0,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    for who in [Some(&sora), OWNER] {
        refused(lab.call(who, set.clone(), &legacy));
    }
    for open in [true, false] {
        lab.open_to_all(&COUNT, open);
        assert_eq!(
            opening_grant(&mut lab, &sora, vault_place()).is_some(),
            open
        );
    }
}

#[test]
fn a_kept_answer_is_given_while_the_opening_stands() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let mina = lab.let_in("Mina", &[WRITE]);
    lab.give_role(mina.holder(), core_decls::grant::roles::MEMBER);
    for by_the_setting in [false, true] {
        let grant = match by_the_setting {
            true => None,
            false => Some(lab.open_to(&mina, &WRITE)),
        };
        lab.open_to_all(&WRITE, by_the_setting);
        let tag = format!("kept {by_the_setting}");
        let req = lab.request_at(WRITE, &tag, vault_place());
        for _telling in 0..2 {
            assert_eq!(done(lab.tell(&mina, &req)).0, encode(&tag));
        }
        match grant {
            Some(grant) => lab.take_back(grant),
            None => lab.open_to_all(&WRITE, false),
        }
        assert_eq!(done(lab.tell(&mina, &req)).0, [0u8; 0]);
    }
}

#[test]
fn an_act_that_waited_is_refused_once_its_opening_ended() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let mina = lab.let_in("Mina", &[WRITE]);
    lab.asks_first(mina.person, true);
    for stands in [true, false] {
        let grant = lab.open_to(&mina, &WRITE);
        let tag = format!("waited {stands}");
        let (waits, _) = held(lab.call(&mina, WRITE, &tag));
        if !stands {
            lab.take_back(grant);
        }
        done(lab.answer(OWNER, waits, Reply::ApproveOnce));
        let refused = lab.tick().refused;
        assert_eq!(
            refused
                .iter()
                .any(|r| r.word == core_grant::words::MISSING_POWER),
            !stands,
            "{refused:?}"
        );
        assert_eq!(lab.marked(&tag), stands.then_some(mina.holder()));
        if stands {
            lab.take_back(grant);
        }
    }
}

const SEAM: Name = Name::new("seam");
const REVOKES: Name = Name::new("seam.revokes");
const MADE: Name = Name::new("seam.made");
const ITEM: Name = Name::new("seam.item");

fn seam() -> Pack {
    let mut d = declared(SEAM, &[MADE]);
    d.kinds = vec![table(&ITEM)];
    d.verbs
        .extend([writes(&SEAM, &REVOKES), writes(&SEAM, &ITEM)]);
    d.act_powers = [REVOKES, ITEM]
        .into_iter()
        .map(|v| core_pack_api::ActPowerDecl::shut(v, core_decls::setting::Loss::SecretLeaving))
        .collect();
    d.jobs = vec![JobDecl::new(ITEM, When::Deadline)];
    pack_with_select_power(
        d,
        |run| {
            if *run.verb == MADE {
                let made =
                    run.core
                        .version_made_by_owner_access(run.view, &item(&ITEM), run.args());
                return Ok(says(&made));
            }
            let open = run.core.grant_basis().is_granted();
            if *run.verb == REVOKES {
                let grant: GrantId = run.args();
                let frame = plain_input(&TakeBack { grant });
                assert!(open);
                run.nested(&TAKE_BACK, &frame.encode()).unwrap();
            }
            let mut answer = run.put(&ITEM, &run.cx.at);
            answer.output = encode(&open);
            Ok(answer)
        },
        |verb, _, _, _, _| {
            if *verb == ITEM {
                Ok(core_pack_api::PowerRequirement::optional_act_power())
            } else if *verb == REVOKES {
                Ok(core_pack_api::PowerRequirement::act_power())
            } else {
                Ok(core_pack_api::PowerRequirement::ordinary())
            }
        },
    )
}

#[test]
fn a_version_tells_whether_the_owners_branch_made_it() {
    let mut lab = Lab::with_packs(vec![seam()]);
    let mina = lab.let_in("Mina", &[ITEM]);
    lab.give_role(mina.holder(), core_decls::grant::roles::MEMBER);
    let made = |lab: &mut Lab| {
        let version = lab.rows().get(&item(&ITEM)).unwrap().version();
        lab.read::<_, bool>(OWNER, MADE, &version)
    };
    for (who, open) in [(OWNER, true), (Some(&mina), false)] {
        assert_eq!(lab.read::<_, bool>(who, ITEM, &()), open);
        assert_eq!(made(&mut lab), open);
    }
    assert!(!lab.read::<_, bool>(OWNER, MADE, &id("another version")));
    lab.open_to_all(&ITEM, true);
    assert!(lab.read::<_, bool>(&mina, ITEM, &()));
    assert!(made(&mut lab));

    lab.give(pack_holder(&SEAM), &[ITEM]);
    let req = lab.request_at(ITEM, &(), vault_place());
    let t = lab.next();
    let origin = Origin::Job {
        pack: SEAM,
        job: ITEM,
        work: id("work"),
    };
    assert!(!done_as::<bool>(call::run(&mut lab.gate, req, origin, t)));
}

#[test]
fn an_opening_taken_back_inside_the_act_stops_its_commit() {
    let mut lab = Lab::open(Rooting::Unrooted, vec![seam()]);
    lab.give(pack_holder(&SEAM), &[powers::TAKE_BACK]);
    let mina = lab.let_in("Mina", &[REVOKES, powers::TAKE_BACK]);
    let grant = lab.open_to(&mina, &REVOKES);
    let refusal = refused(lab.call(&mina, REVOKES, &grant));
    assert_eq!(refusal.word, core_gate::words::POWER_ENDED);
    assert!(lab.rows().get(&item(&ITEM)).is_none());
}
