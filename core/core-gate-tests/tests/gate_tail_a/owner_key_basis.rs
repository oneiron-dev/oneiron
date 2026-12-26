//! What a verb that asks "is the Owner's branch open to this caller" is told, and what stands on the answer: the
//! Grant or the Setting on the receipt, the kept answer of a call told again, the act that waited, the commit.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, Reach, pack_holder, powers};
use core_decls::schedule::{DAY_MS, JobDecl, When};
use core_decls::setting::{SlotValue, Value};
use core_gate::call::words::OWNER_ACCESS_CHANGED;
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::open::vault_place;
use core_gate::words::OPENING_REQUIRED;
use core_gate::{Origin, call};
use core_grant::fold::TakeBack;
use core_pack_api::InnerCall;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_setting::SettingPlace;
use core_setting::words::RISKY_NEEDS_OWNER;
use laboratory::*;

/// Whether the read that is the Owner's is open to `who` at `place`, and by which basis beside their own Grant.
#[track_caller]
fn open_by(lab: &mut Lab, who: &Device, place: Place) -> Option<core_base::fingerprint::Id> {
    let (said, receipt) = done(lab.call_at(who, COUNT, &(), place));
    let open = decode::<Option<usize>>(&said).is_some();
    assert!(!receipt.under.is_empty());
    open.then(|| receipt.under[0])
}

fn at(place: Place, holder: Holder, power: &Name) -> core_grant::fold::Give {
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
    // Legacy `setting.key.<K>` compatibility: the key's own name is no power over it, and a
    // legacy `setting.key.<K>` Grant from one who was no Owner then opens nothing later either.
    let legacy_sk = core_grant::judge::setting_key_power(&key).unwrap();
    let carol = lab.let_in("Carol", &[powers::GIVE, legacy_sk.clone()]);
    lab.give(mina.holder(), &[key]);
    done(lab.call(&carol, GIVE, &grant_of(mina.holder(), &[legacy_sk])));
    lab.make_owner(&carol);
    assert_eq!(open_by(&mut lab, &mina, here), None);

    // an Owner's Grant, where it reaches; of two the one with the least id
    let hers = granted(&done(lab.call(&carol, GIVE, &at(here, mina.holder(), &opening))).1);
    assert_eq!(open_by(&mut lab, &mina, here), Some(hers.0));
    assert_eq!(open_by(&mut lab, &mina, there), None);
    let his = granted(&lab.owner(GIVE, &at(here, mina.holder(), &opening)));
    assert_eq!(open_by(&mut lab, &mina, here), Some(hers.min(his).0));
    lab.take_back(his);

    // Ordinary Grant closes on take_back; a Delegate Grant also closes when its giver loses Owner.
    lab.take_back(hers);
    assert_eq!(open_by(&mut lab, &mina, here), None);
    let mut del_give = at(here, mina.holder(), &opening);
    del_give.kind = GrantKind::Delegate {
        ends: Moment(lab.clock + 60_000),
    };
    let del = granted(&done(lab.call(&carol, GIVE, &del_give)).1);
    assert_eq!(open_by(&mut lab, &mina, here), Some(del.0));
    let standing = lab.gate.folded.grant.standing_of(&carol.holder());
    let as_owner = standing
        .iter()
        .find(|g| core_grant::judge::is_owner_grant(g))
        .unwrap()
        .id;
    lab.take_back(as_owner);
    assert_eq!(open_by(&mut lab, &mina, here), None);
    let mut ending = grant_of(mina.holder(), &[opening.clone()]);
    ending.kind = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(lab.clock + 5_000)),
    };
    let ending = granted(&lab.owner(GIVE, &ending));
    assert_eq!(open_by(&mut lab, &mina, here), Some(ending.0));
    let owner = Holder::person(lab.owner);
    let for_him = lab.call_for(&mina, owner, COUNT, &());
    assert_eq!(decode::<Option<usize>>(&done(for_him).0), None);
    lab.later(10_000);
    assert_eq!(open_by(&mut lab, &mina, here), None);

    // an agent's opening pauses when it is not used, while the Grant they work by is
    lab.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int(3 * DAY_MS as i64),
    );
    let scout = lab.let_in_agent("Scout", &[]);
    let both = lab.give(scout.holder(), &[COUNT, opening]);
    assert_eq!(
        open_by(&mut lab, &scout, here),
        Some(both.0),
        "one Grant, named twice"
    );
    lab.take_back(both);
    lab.open_to(&scout, &COUNT);
    lab.later(3 * DAY_MS + 5_000);
    lab.give(scout.holder(), &[COUNT]);
    assert_eq!(open_by(&mut lab, &scout, here), None);
}

/// The key is a risky Setting like any other: whom the Owner's Grant names it for may set it, and nobody else.
#[test]
fn who_holds_the_opening_may_set_its_key() {
    // Live owner_open Setting keys are retired (refused even for Owner); role toggles go through grant.set_power.
    let mut lab = Lab::with_door(Rooting::Rooted);
    let set = Name::new("setting.set");
    let [mina, sora] = ["Mina", "Sora"].map(|who| lab.let_in(who, &[COUNT, set.clone()]));
    lab.give_role(sora.holder(), core_decls::grant::roles::MEMBER);
    lab.open_to(&mina, &COUNT);
    let to = |open| SlotValue {
        key: opening_of(&COUNT).0,
        place: SettingPlace::Vault,
        value: Value::Bool(open),
    };
    refused(lab.call(&sora, set.clone(), &to(true)));
    refused(lab.call(OWNER, set.clone(), &to(true)));
    for open in [true, false] {
        lab.open_to_all(&COUNT, open);
        assert_eq!(open_by(&mut lab, &sora, vault_place()).is_some(), open);
    }
}

/// A call told again is answered from what was kept only while the caller's opening stands.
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
        let frame = lab.frame(&WRITE, encode(&tag), vault_place());
        let req = lab.request(WRITE, frame, vault_place());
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

/// The opening is judged again for the caller who asked when a held act resumes.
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
/// Takes back the Grant it is handed, in the middle of a write that the Owner's branch opened.
const REVOKES: Name = Name::new("seam.revokes");
/// Whether the version it is handed of the item was made through the Owner's branch.
const MADE: Name = Name::new("seam.made");
/// Writes the item: by the Owner's branch where it is open, and says whether it was.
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
                let frame = core_pack_api::ActInput {
                    args: encode(&TakeBack { grant }),
                    ..Default::default()
                };
                let taken = run.core.call_verb(&TAKE_BACK, &frame.encode());
                assert!(open && matches!(taken, InnerCall::Done(_)));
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

/// A row's version is known to be the Owner's branch's work; a pack's own job never has the branch open.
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
    let frame = lab.frame(&ITEM, vec![], vault_place());
    let (req, t) = (lab.request(ITEM, frame, vault_place()), lab.next());
    let origin = Origin::Job {
        pack: SEAM,
        job: ITEM,
        work: id("work"),
    };
    let (open, _) = done(call::run(&mut lab.gate, req, origin, t));
    assert!(!decode::<bool>(&open));
}

/// An opening that ends while the body runs is found gone at the commit: nothing is written.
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
