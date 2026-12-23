//! A browser seat is its run's: another person is told that there is no such seat, by each verb on it, unless the
//! Owner opened that verb to them (`browser.owner_open.*`). A site action is anybody's to list, and only the
//! Owner's listing, or one made under his opening, lowers the class of a control.

#[allow(dead_code)]
#[path = "browser/harness.rs"]
mod harness;
#[allow(dead_code)]
#[path = "browser/seat_caller.rs"]
mod seat_caller;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::memory::{RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use harness::{Guest, SITE, home, routes};
use pack_browser_automation::forms::driver::HOST;
use pack_browser_automation::forms::*;
use pack_browser_automation::{body, declaration, kinds, verbs, words};
use proofs_host::openings::{Openings, at, opening_of, plain};
use proofs_host::{LetIn, Service, Unit, UnitClass, Vault, decode, done, refused};
use serde_json::json;
use std::sync::OnceLock;

/// A seat a member opened.
fn seat(v: &mut Vault) -> Id {
    static OPENER: OnceLock<LetIn> = OnceLock::new();
    let opener = *OPENER.get_or_init(|| v.let_in("Opener", Some(home())));
    let seen: SeatSeen = v.done_by(Some(opener.key), verbs::OPEN, &OpenArgs::default(), home());
    seen.seat
}

fn whole(seat: Id) -> ObserveArgs {
    let (full, cursor) = (true, None);
    ObserveArgs { seat, full, cursor }
}

fn offer(seat: Id) -> OfferArgs {
    let reason = "a check for a person".into();
    OfferArgs { seat, reason }
}

/// What came of the one step of a seat, once it left for the page.
fn state_of_the_step(v: &mut Vault, seat: Id) -> Name {
    v.ticks(6);
    let mut listed: Steps = v.owner(verbs::STEP_LIST, &SeatRef { seat }, home());
    listed.steps.remove(0).state
}

/// A press of a step the Owner prepared on the control `target`.
fn press(v: &mut Vault, target: &str) -> ActInput {
    let (seat, target) = (seat(v), target.into());
    let prepared = PressArgs { seat, target };
    let StepStarted { step, .. } = v.owner(verbs::PRESS_PREPARE, &prepared, home());
    ActInput {
        binds: vec![record_key(RecordId(step))],
        ..plain(&PressStep { seat, step })
    }
}

/// How the page's link "Help" is classed.
fn help(v: &mut Vault, seat: Id) -> Option<Name> {
    let page: Observed = v.owner(verbs::OBSERVE, &whole(seat), home());
    let help = page.rows.into_iter().find(|row| row.name == "Help");
    help.unwrap().press
}

fn listed(class: Option<&'static str>) -> SiteAction {
    SiteAction {
        origin: SITE.into(),
        control: "Help".into(),
        class: class.map(Name::new),
    }
}

#[test]
fn owner_key_browser() {
    let closed = || words::NO_SUCH_SEAT;
    let guest = Guest::at_the_account_page();
    let sign_in = json!({ "ref": "e12", "locator": "loc-e12", "role": "button", "name": "Sign in", "depth": 1 });
    guest.lock().unwrap().rows.push(sign_in);
    let service = Service::start(routes(&guest));
    let mut law = Openings::of(declaration(), body())
        .beside(pack_vault_views::declaration(), pack_vault_views::body())
        .built(|build| build.reaching(HOST, &service))
        .ordinary(&[powers::READ, powers::WORK], home())
        .verb(verbs::OBSERVE, closed(), |v, _| plain(&whole(seat(v))))
        .verb(verbs::PICTURE_READ, closed(), |v, _| {
            let trigger = PictureTrigger::OutlineThin;
            plain(&PictureArgs {
                seat: seat(v),
                trigger,
            })
        })
        .verb(verbs::TAKEOVER_OFFER, closed(), |v, _| {
            plain(&offer(seat(v)))
        })
        .verb(verbs::TAKEOVER_RELEASE, closed(), |v, _| {
            let seat = seat(v);
            let _: SeatSeen = v.owner(verbs::TAKEOVER_OFFER, &offer(seat), home());
            let signed_in = None;
            plain(&ReleaseArgs { seat, signed_in })
        })
        .verb(verbs::PRESS_PREPARE, closed(), |v, _| {
            let target = "e5".into();
            plain(&PressArgs {
                seat: seat(v),
                target,
            })
        })
        .verb(verbs::ACT, closed(), |v, _| {
            let target = "e1".into();
            let act = Act::Click { target };
            plain(&ActArgs { seat: seat(v), act })
        })
        .open(|v, frame, _| {
            let ActArgs { seat, .. } = decode(&frame.args);
            assert_eq!(state_of_the_step(v, seat), words::ACTED);
        });
    for verb in [
        verbs::SEAT_READ,
        verbs::STEP_LIST,
        verbs::RECORDED_READ,
        verbs::CLOSE,
        verbs::TAKEOVER_TAKE,
    ] {
        law = law.verb(verb, closed(), |v, _| plain(&SeatRef { seat: seat(v) }));
    }
    for (verb, target) in [
        (verbs::PRESS_SEND, "e5"),
        (verbs::PRESS_PUBLISH, "e9"),
        (verbs::PRESS_ACCOUNT, "e12"),
        (verbs::PRESS_DESTRUCTIVE, "e6"),
        (verbs::PRESS_PAY, "e8"),
    ] {
        let pays = verb == verbs::PRESS_PAY;
        law = law
            .verb_for(verb, closed(), move |v, _, who| {
                let mut frame = press(v, target);
                if pays {
                    let payer = who.map_or_else(|| v.owner_person(), |who| who.person);
                    let unit = Unit::new(UnitClass::Cash, Name::new("line.unit_of_payer"));
                    let line = v.open_line_with_cap(payer, unit, home(), 1_000_000);
                    (frame.amount, frame.payer) = (Some(1_999), Some(line.0));
                }
                frame
            })
            .never_nested()
            .open(|v, frame, _| {
                let PressStep { seat, .. } = decode(&frame.args);
                assert_eq!(state_of_the_step(v, seat), words::PRESSED);
            });
    }
    law.reads(
        verbs::SITE_ACTION_PUT,
        |v, _| {
            let _: SiteActionPut =
                v.owner(verbs::SITE_ACTION_PUT, &listed(Some("browser.pay")), home());
            plain(&listed(None))
        },
        |v, _, _| {
            let seat = seat(v);
            assert_eq!(help(v, seat), Some(verbs::PRESS_PAY));
        },
    )
    .open(|v, _, _| {
        let seat = seat(v);
        assert_eq!(help(v, seat), None);
    })
    .hold();
}

/// What an opening does not reach: a record that says it is the Owner's listing, a seat another person holds, an
/// agent in a person's place; and a secret is filled by nobody yet.
#[test]
fn an_opening_forges_no_listing_takes_no_held_seat_and_makes_no_person_of_an_agent() {
    let mut v = harness::Vault::installed();
    v.never_ask_for_reversible_work();
    let (person, agent) = (v.let_in("Operator", None), v.let_in_agent("Analyst", None));
    v.name_agent(agent.person);
    let opened = [
        verbs::TAKEOVER_TAKE,
        verbs::TAKEOVER_RELEASE,
        verbs::SITE_ACTION_PUT,
        verbs::FILL_SECRET,
    ];
    let mut own = vec![powers::READ, powers::WORK, PUT_RECORD];
    own.extend(opened.clone());
    v.give(Holder::person(person.person), None, &own, Reach::Vault);
    let seat = v.open_seat(None).seat;
    let fill = |origin: &str| FillArgs {
        seat,
        target: "e3".into(),
        login: Id::of(Purpose::new("browser.owner_key_test"), &[b"login"]),
        origin: origin.into(),
    };
    let word = |v: &mut Vault, args: &FillArgs| {
        let answer = v.call_as(&person.key, verbs::FILL_SECRET, args, home());
        v.settled(answer).unwrap_err().0.word
    };
    // Without `browser.power.fill_secret`, calling `fill_secret` on the Owner's seat holds for that
    // shut act power and never reaches the body when denied.
    let unapproved = v.call_as(&person.key, verbs::FILL_SECRET, &fill(SITE), home());
    v.deny_held_power(unapproved, &verbs::FILL_SECRET);
    own.extend(opened.iter().map(opening_of));
    for who in [person, agent] {
        v.give(Holder::person(who.person), None, &own, Reach::Vault);
    }
    assert_eq!(word(&mut v, &fill(SITE)), words::FILL_NOT_BUILT);
    assert_eq!(
        word(&mut v, &fill("https://other.example")),
        words::ORIGIN_DIFFERS
    );

    let _: SiteActionPut = v.owner(verbs::SITE_ACTION_PUT, &listed(Some("browser.pay")), home());
    let fields = [
        ("origin", SITE),
        ("control", "help"),
        ("class", ""),
        ("by", "owner"),
    ];
    let forged = PutRecordInput {
        kind: kinds::SITE_ACTION,
        text: "help".into(),
        fields: fields
            .map(|(name, value)| (name.into(), value.into()))
            .into(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"forged".to_vec(),
        occurred: None,
    };
    done(
        v.call(Some(person.key), PUT_RECORD, at(home(), &forged), home()),
        &PUT_RECORD,
    );
    assert_eq!(help(&mut v, seat), Some(verbs::PRESS_PAY));

    let of = SeatRef { seat };
    let back = ReleaseArgs {
        seat,
        signed_in: None,
    };
    for answer in [
        v.call_as(&agent.key, verbs::TAKEOVER_TAKE, &of, home()),
        v.call_as(&agent.key, verbs::TAKEOVER_RELEASE, &back, home()),
    ] {
        assert_eq!(refused(answer).word, words::PERSON_ONLY);
    }
    let _: SeatSeen = v.owner(verbs::TAKEOVER_TAKE, &of, home());
    for answer in [
        v.call_as(&person.key, verbs::TAKEOVER_TAKE, &of, home()),
        v.call_as(&person.key, verbs::TAKEOVER_RELEASE, &back, home()),
    ] {
        assert_eq!(refused(answer).word, words::HELD_BY_PERSON);
    }
}

/// A step whose receipt was another act's stays unknown when its holder hands the guest back, and is closed as
/// "not known, seen" by the hand-back of an Owner or of a holder he opened the release to.
#[test]
fn a_flagged_step_is_closed_by_a_release_under_the_owners_access_alone() {
    let mut v = harness::Vault::installed();
    v.never_ask_for_reversible_work();
    // Turn off the shipped `browser.power.takeover.release` default on `member` so
    // `opened == false` proves a release without the act power leaves the flagged step `unknown`.
    v.set_role_power(
        &verbs::TAKEOVER_RELEASE,
        core_pack_api::decls::grant::roles::MEMBER,
        Reach::Vault,
        false,
    );
    let holder = v.let_in("Holder", Some(home()));
    let seat = v.open_seat(Some(holder.key)).seat;
    done(
        v.press(None, verbs::PRESS_SEND, seat, "e5"),
        &verbs::PRESS_SEND,
    );
    v.guest.lock().unwrap().receipt_of_another_act = true;
    v.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    v.ticks_and_refusals(6);
    v.reopen();
    v.ticks_and_refusals(4);
    let back = ReleaseArgs {
        seat,
        signed_in: None,
    };
    for (opened, state) in [(false, words::UNKNOWN), (true, words::UNKNOWN_SEEN)] {
        if opened {
            let release = opening_of(&verbs::TAKEOVER_RELEASE);
            v.give(
                Holder::person(holder.person),
                None,
                &[release],
                Reach::Vault,
            );
        }
        let _: SeatSeen = v.done_by(
            Some(holder.key),
            verbs::TAKEOVER_TAKE,
            &SeatRef { seat },
            home(),
        );
        let _: SeatSeen = v.done_by(Some(holder.key), verbs::TAKEOVER_RELEASE, &back, home());
        let step = &v.steps(None, seat)[0];
        assert_eq!(
            (&step.state, &step.flagged),
            (&state, &Some(words::RECEIPT_OF_ANOTHER_ACT))
        );
    }
}
