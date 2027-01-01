//! Row `an-owner-answers-a-waiting-ask-before-it-has-climbed-to-him`: an Owner sees every waiting
//! ladder ask he may answer and may answer early inside an earlier rung's wait, with no earlier
//! notice or wake, and with the receipt naming both where the ask stood and which rung answered.

use crate::laboratory::SHELF_WRITE as FILE;
use crate::laboratory::*;
use core_base::fingerprint::{Id, Purpose};
use core_checkin::ask::{
    SettledBy, Settlement, settlement_would_settle_ordinary_go,
    settlement_would_settle_reached_ordinary_go,
};
use core_checkin::port::{Delivery, Notice, Notifier};
use core_checkin::{AskId, RungKind::*};
use core_checkin::{
    AskPlan, AskTo, Ladder, Mode, ProofKind, ProofWanted, Reply, Rung, RungKind, Silence,
    receipt_of, words as checkin_words,
};
use core_decls::grant::powers;
use core_gate::core_body::part_b::checkin::{ANSWER, OpenAskSeen};
use core_gate::core_body::part_b::people::{BIND_COMPANION, BindCompanionArgs};
use core_gate::{HeldId, Ports};
use core_people::PersonId;
use core_rows::scope::Moment;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

fn desk_on(ports: Arc<dyn Fn() -> Ports>) -> (Lab, [Device; 3]) {
    let mut lab = Lab::open_on(Rooting::Rooted, vec![shelf()], ports);
    let pip = lab.let_in_agent("Pip", &[FILE]);
    let [mika, nori] = ["Mika", "Nori"].map(|name| lab.let_in(name, &[FILE, ANSWER, powers::READ]));
    lab.asks_first(pip.person, true);
    done(lab.call(
        OWNER,
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: pip.person,
            behind: mika.person,
        },
    ));
    (lab, [pip, mika, nori])
}

fn shown<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    id: AskId,
    reached: bool,
) -> OpenAskSeen {
    let [seen]: [_; 1] = lab.asks(who).try_into().expect("one waiting ask");
    assert_eq!((seen.ask, seen.rung, seen.reached), (id, 0, reached));
    seen
}

fn answered(lab: &Lab, ask: AskId, by: RungKind) {
    let receipt = receipt_of(&lab.ask_row(ask));
    assert_eq!((receipt.reached, receipt.answered_on), (0, vec![by]));
}

fn approve<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    waits: HeldId,
    tag: &str,
    by: RungKind,
) {
    let ask = lab.pending(waits).ask;
    assert!(lab.shelf_note(tag).is_none());
    done(lab.answer(who, waits, Reply::ApproveOnce));
    assert!(lab.tick_ok().receipts.iter().any(|r| r.verb == FILE));
    assert_eq!(lab.shelf_note(tag).as_deref(), Some(tag));
    answered(lab, ask, by);
}

struct RecordingNotifier(Arc<Mutex<Vec<Notice>>>);

impl Notifier for RecordingNotifier {
    fn send(&self, notice: &Notice) -> Delivery {
        self.0.lock().unwrap().push(notice.clone());
        Delivery::Sent
    }
}

#[test]
fn an_owner_answers_a_grantors_waiting_ask_inside_its_wait_and_the_receipt_names_both_rungs() {
    let (mut lab, [pip, mika, nori]) = desk_on(Arc::new(Ports::default));
    let tag = "first-draft";
    let (waits, _) = held(lab.call(&pip, FILE, &(tag, tag)));
    let ask = lab
        .assert_ladder(
            waits,
            &[
                (Grantor, vec![mika.person]),
                (Holders, vec![nori.person]),
                (Owners, vec![lab.owner]),
            ],
        )
        .id;
    shown(&mut lab, &mika, ask, true);
    assert!(lab.asks(&nori).is_empty());
    let seen = shown(&mut lab, OWNER, ask, false);
    assert!(seen.rung_ends.is_some());
    assert_eq!(decode::<OpenAskSeen>(&encode(&seen)), seen);
    let mut json = serde_json::to_value(&seen).unwrap();
    assert_eq!(json["reached"], false);
    assert_eq!(
        serde_json::from_value::<OpenAskSeen>(json.clone()).unwrap(),
        seen
    );
    json.as_object_mut().unwrap().remove("reached");
    assert!(serde_json::from_value::<OpenAskSeen>(json).unwrap().reached);
    approve(&mut lab, OWNER, waits, tag, Owners);
    assert!(lab.asks(&mika).is_empty());
    assert!(lab.asks(OWNER).is_empty());
}

#[test]
fn an_owner_who_answers_early_was_told_and_woken_by_nothing_before() {
    let sent: Arc<Mutex<Vec<Notice>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = sent.clone();
    let ports: Arc<dyn Fn() -> Ports> = Arc::new(move || Ports {
        notifier: Some(Arc::new(RecordingNotifier(sink.clone()))),
        ..Ports::default()
    });
    let (mut lab, [pip, mika, _nori]) = desk_on(ports);
    let tag = "quiet-draft";
    let (waits, _) = held(lab.call(&pip, FILE, &(tag, tag)));
    let ask = lab.pending(waits).ask;
    lab.tick_ok();
    {
        let notices = sent.lock().unwrap();
        assert_eq!(notices.len(), 1);
        let notice = &notices[0];
        assert_eq!((notice.ask, notice.rung), (ask, 0));
        assert_eq!(notice.to, [mika.person]);
    }
    shown(&mut lab, OWNER, ask, false);
    approve(&mut lab, OWNER, waits, tag, Owners);
    let notices = sent.lock().unwrap();
    assert!(
        notices.iter().all(|n| !n.to.contains(&lab.owner)),
        "{notices:?}"
    );
}

#[test]
fn an_owner_on_lead_or_board_behind_a_grantor_answers_early_and_the_receipt_says_who_and_where() {
    let (mut lab, [pip, mika, nori]) = desk_on(Arc::new(Ports::default));

    // Case 1: Owner stands on Board behind Grantor and non-Owner Lead (Owners rung skipped by `seen`).
    let owner = lab.owner;
    for (tag, lead, last, who, by) in [
        ("on-board", nori.person, Board, owner, Board),
        ("on-lead", owner, Holders, nori.person, Lead),
    ] {
        let (_, place) = lab.start_project(tag, Some(lead));
        let (waits, _) = held(lab.call_at(&pip, FILE, &(tag, tag), place));
        let ask = lab.assert_ladder(
            waits,
            &[
                (Grantor, vec![mika.person]),
                (Lead, vec![lead]),
                (last, vec![who]),
            ],
        );
        if by == Board {
            assert!(ask.skipped.contains(&Owners));
        }
        assert!(lab.asks(&nori).is_empty());
        assert_eq!(
            refused(lab.answer(&nori, waits, Reply::ApproveOnce)).word,
            checkin_words::NOT_ON_RUNG
        );
        shown(&mut lab, OWNER, ask.id, false);
        approve(&mut lab, OWNER, waits, tag, by);
    }

    let bea = lab.second_owner("Bea");
    lab.give(bea.holder(), &[FILE, ANSWER, powers::READ]);
    let tag = "live-owner";
    let (waits, _) = held(lab.call(&pip, FILE, &(tag, tag)));
    let ask = lab.pending(waits).ask;
    shown(&mut lab, &bea, ask, false);
    lab.take_back(lab.owner_grant_of(bea.holder()));
    assert!(lab.asks(&bea).is_empty());
    assert_eq!(
        refused(lab.answer(&bea, waits, Reply::ApproveOnce)).word,
        checkin_words::NOT_ON_RUNG
    );
    lab.make_owner(&nori);
    shown(&mut lab, &nori, ask, false);
    approve(&mut lab, &nori, waits, tag, Holders);
}

#[test]
fn an_owners_early_yes_on_a_power_ask_does_not_settle_an_independent_wait_on_resume() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let pip = lab.let_in_agent("Pip", &[]);
    let mika = lab.let_in("Mika", &[FILE, ANSWER, powers::READ]);
    let rungs = [(Holders, vec![mika.person]), (Owners, vec![lab.owner])];
    lab.asks_first(pip.person, true);
    let power = |lab: &mut Lab, agent: &Device, tag: &str| {
        let (_, waits) =
            lab.hold_direct_power_at(agent, FILE, &(tag, tag), core_gate::open::vault_place());
        let ask = lab.assert_ladder(waits, &rungs);
        let asked = lab.asked_for_verb(OWNER, &FILE);
        assert_eq!(asked.ask, ask.id);
        done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
        answered(lab, ask.id, Owners);
        lab.resume(waits)
    };
    lab.asks_first(mika.person, false);
    let blocked = power(&mut lab, &pip, "blocked");
    assert_eq!(refused(blocked).word, checkin_words::OTHER_ACT);
    assert!(lab.shelf_note("blocked").is_none());

    // Mika asks too, so the independent wait now reaches the Owner on rung zero.
    lab.asks_first(mika.person, true);
    let second = lab.let_in_agent("Pip2", &[]);
    lab.asks_first(second.person, true);
    done(power(&mut lab, &second, "reached"));
    assert_eq!(lab.shelf_note("reached").as_deref(), Some("reached"));

    lab.asks_first(mika.person, false);
    lab.give(pip.holder(), &[FILE]);
    let (waits, _) = held(lab.call(&pip, FILE, &("direct", "direct")));
    let ask = lab.assert_ladder(waits, &rungs);
    shown(&mut lab, OWNER, ask.id, false);
    done(lab.answer(OWNER, waits, Reply::ApproveOnce));
    done(lab.resume(waits));
    assert_eq!(lab.shelf_note("direct").as_deref(), Some("direct"));
    answered(&lab, ask.id, Owners);

    let plan = AskPlan {
        to: AskTo::Ladder,
        proof: ProofWanted {
            answer: Some(
                [ProofKind::ConfirmByHand, ProofKind::HolderKey]
                    .into_iter()
                    .collect(),
            ),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let settlement = Settlement {
        reply: Reply::ApproveOnce,
        by: vec![lab.owner],
        proof: Some(ProofKind::HolderKey),
        how: SettledBy::Answer,
        effect: Id::of(Purpose::new("test.owner.resume"), &[b"effect"]),
        at: Moment(100),
    };
    let never: BTreeSet<Id> = [pip.person.0].into_iter().collect();
    let live: BTreeSet<PersonId> = [lab.owner].into_iter().collect();
    for start in [0, 1] {
        let ladder = Ladder {
            rungs: rungs[start..]
                .iter()
                .map(|(kind, people)| Rung {
                    kind: *kind,
                    people: people.clone(),
                    waits_ms: Some(1_000),
                })
                .collect(),
            skipped: Vec::new(),
        };
        assert!(settlement_would_settle_ordinary_go(
            &plan,
            &ladder,
            pip.person,
            &never,
            &settlement,
            &live
        ));
        let resumed = settlement_would_settle_reached_ordinary_go(
            &plan,
            &ladder,
            pip.person,
            &never,
            &settlement,
            &live,
        );
        assert_eq!(resumed, ladder.rungs[0].kind == Owners);
    }
}
