//! Row `an-owner-answers-a-waiting-ask-before-it-has-climbed-to-him`: an Owner sees every waiting
//! ladder ask he may answer and may answer early inside an earlier rung's wait, with no earlier
//! notice or wake, and with the receipt naming both where the ask stood and which rung answered.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::ask::{
    SettledBy, Settlement, settlement_would_settle_ordinary_go,
    settlement_would_settle_reached_ordinary_go,
};
use core_checkin::port::{Delivery, Notice, Notifier};
use core_checkin::{
    AskPlan, AskTo, Ladder, Mode, ProofKind, ProofWanted, Reply, Rung, RungKind, Silence, read_ask,
    receipt_of, words as checkin_words,
};
use core_decls::grant::powers;
use core_gate::call::read_held;
use core_gate::core_body::part_b::checkin::{ANSWER, OpenAskSeen};
use core_gate::core_body::part_b::people::{BIND_COMPANION, BindCompanionArgs};
use core_gate::{HeldId, Ports};
use core_grant::judge::is_owner_grant;
use core_pack_api::Answer;
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey, View};
use laboratory::*;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const DESK: Name = Name::new("desk");
const FILE: Name = Name::new("desk.file");
const NOTE: Name = Name::new("desk.note");

fn note_key(tag: &str) -> RowKey {
    RowKey::new(NOTE, tag.as_bytes().to_vec())
}

fn desk_pack() -> Pack {
    let mut d = declared(DESK, &[]);
    d.kinds = vec![table(&NOTE)];
    d.verbs = vec![writes(&DESK, &FILE)];
    pack_of(d, |run| {
        let tag: String = run.args();
        let row = Draft::of(note_key(&tag), NOTE, run.cx.place, &tag);
        Ok(Answer {
            batch: Batch::new().put(row),
            ..Answer::default()
        })
    })
}

fn desk_on(ports: Arc<dyn Fn() -> Ports>) -> (Lab, [Device; 3]) {
    let mut lab = Lab::open_on(Rooting::Rooted, vec![desk_pack()], ports);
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

fn ask_rungs(lab: &Lab, waits: &HeldId) -> Vec<(RungKind, Vec<PersonId>)> {
    let rows = lab.rows();
    let (act, _) = read_held(&rows, waits).unwrap();
    let (ask, _) = read_ask(&rows, act.ask).unwrap();
    ask.rungs
        .into_iter()
        .map(|rung| (rung.kind, rung.people))
        .collect()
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
    let (waits, _) = held(lab.call(&pip, FILE, &"first-draft".to_string()));
    assert_eq!(
        ask_rungs(&lab, &waits),
        [
            (RungKind::Grantor, vec![mika.person]),
            (RungKind::Holders, vec![nori.person]),
            (RungKind::Owners, vec![lab.owner]),
        ]
    );
    let ask_id = read_held(&lab.rows(), &waits).unwrap().0.ask;

    // Inside Grantor's wait: Grantor sees it as reached, non-Owner Holder sees nothing,
    // and Owner sees it marked not yet reached (with rung 0 and a running rung_ends).
    let mika_asks = lab.asks(&mika);
    assert_eq!(mika_asks.len(), 1);
    assert_eq!(
        (mika_asks[0].ask, mika_asks[0].rung, mika_asks[0].reached),
        (ask_id, 0, true)
    );
    assert!(lab.asks(&nori).is_empty());

    let owner_asks = lab.asks(OWNER);
    assert_eq!(owner_asks.len(), 1);
    assert_eq!(
        (owner_asks[0].ask, owner_asks[0].rung, owner_asks[0].reached),
        (ask_id, 0, false)
    );
    assert!(owner_asks[0].rung_ends.is_some());

    // Wire round-trip (postcard & JSON) preserves `reached: false`, and legacy JSON without
    // `reached` defaults to `reached: true`.
    let bin = encode(&owner_asks[0]);
    assert_eq!(decode::<OpenAskSeen>(&bin), owner_asks[0]);
    let mut json_val = serde_json::to_value(&owner_asks[0]).unwrap();
    assert_eq!(json_val["reached"], serde_json::Value::Bool(false));
    assert_eq!(
        serde_json::from_value::<OpenAskSeen>(json_val.clone()).unwrap(),
        owner_asks[0]
    );
    json_val.as_object_mut().unwrap().remove("reached");
    assert!(
        serde_json::from_value::<OpenAskSeen>(json_val)
            .unwrap()
            .reached
    );

    // Owner answers early inside Grantor's wait: his yes lands and the held act runs on tick.
    done(lab.answer(OWNER, waits, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.receipts.iter().any(|r| r.verb == FILE));
    assert_eq!(
        lab.rows()
            .get(&note_key("first-draft"))
            .and_then(|r| r.read::<String>())
            .as_deref(),
        Some("first-draft")
    );

    // Receipt names both rungs: reached = 0 (Grantor's rung), answered_on = [Owners].
    let (settled_ask, _) = read_ask(&lab.rows(), ask_id).unwrap();
    let rec = receipt_of(&settled_ask);
    assert_eq!(rec.reached, 0);
    assert_eq!(rec.answered_on, vec![RungKind::Owners]);

    // Neither Grantor's list nor Owner's list still holds the ask.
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
    let (waits, _) = held(lab.call(&pip, FILE, &"quiet-draft".to_string()));
    let ask_id = read_held(&lab.rows(), &waits).unwrap().0.ask;

    // Drain the opening notice while the ask waits on Grantor's rung.
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    {
        let notices = sent.lock().unwrap();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].ask, ask_id);
        assert_eq!(notices[0].rung, 0);
        assert_eq!(notices[0].to, vec![mika.person]);
        assert!(
            !notices[0].to.contains(&lab.owner),
            "no notice goes to the Owner before the ask reaches him"
        );
    }

    // Owner looks for himself, answers early, and the act runs with still no notice ever sent to him.
    let seen = lab.asks(OWNER);
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].reached);
    done(lab.answer(OWNER, waits, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.receipts.iter().any(|r| r.verb == FILE));
    let notices = sent.lock().unwrap();
    assert!(
        notices.iter().all(|n| !n.to.contains(&lab.owner)),
        "Owner was never notified or woken before or by his early answer: {notices:?}"
    );
}

#[test]
fn an_owner_on_lead_or_board_behind_a_grantor_answers_early_and_the_receipt_says_who_and_where() {
    let (mut lab, [pip, mika, nori]) = desk_on(Arc::new(Ports::default));

    // Case 1: Owner stands on Board behind Grantor and non-Owner Lead (Owners rung skipped by `seen`).
    let (_, board_place) = lab.start_project("owner-on-board", Some(nori.person));
    let (waits_board, _) = held(lab.call_at(&pip, FILE, &"on-board".to_string(), board_place));
    let board_ask_id = read_held(&lab.rows(), &waits_board).unwrap().0.ask;
    let (board_row, _) = read_ask(&lab.rows(), board_ask_id).unwrap();
    assert_eq!(
        ask_rungs(&lab, &waits_board),
        [
            (RungKind::Grantor, vec![mika.person]),
            (RungKind::Lead, vec![nori.person]),
            (RungKind::Board, vec![lab.owner]),
        ]
    );
    assert!(board_row.skipped.contains(&RungKind::Owners));

    // Non-Owner Nori on Lead sees nothing and is refused NOT_ON_RUNG; Owner on Board sees it
    // marked not reached and answers early.
    assert!(lab.asks(&nori).is_empty());
    assert_eq!(
        refused(lab.answer(&nori, waits_board, Reply::ApproveOnce)).word,
        checkin_words::NOT_ON_RUNG
    );
    let owner_board = lab.asks(OWNER);
    assert_eq!(
        owner_board
            .iter()
            .map(|a| (a.ask, a.rung, a.reached))
            .collect::<Vec<_>>(),
        vec![(board_ask_id, 0, false)]
    );
    done(lab.answer(OWNER, waits_board, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.receipts.iter().any(|r| r.verb == FILE));
    let (settled_board, _) = read_ask(&lab.rows(), board_ask_id).unwrap();
    let rec_board = receipt_of(&settled_board);
    assert_eq!(
        (rec_board.reached, rec_board.answered_on),
        (0, vec![RungKind::Board])
    );

    // Case 2: Owner stands on Lead behind Grantor (Board and Owners rungs skipped by `seen`).
    let (_, lead_place) = lab.start_project("owner-on-lead", Some(lab.owner));
    let (waits_lead, _) = held(lab.call_at(&pip, FILE, &"on-lead".to_string(), lead_place));
    let lead_ask_id = read_held(&lab.rows(), &waits_lead).unwrap().0.ask;
    assert_eq!(
        ask_rungs(&lab, &waits_lead),
        [
            (RungKind::Grantor, vec![mika.person]),
            (RungKind::Lead, vec![lab.owner]),
            (RungKind::Holders, vec![nori.person]),
        ]
    );
    let owner_lead = lab.asks(OWNER);
    assert_eq!(
        owner_lead
            .iter()
            .map(|a| (a.ask, a.rung, a.reached))
            .collect::<Vec<_>>(),
        vec![(lead_ask_id, 0, false)]
    );
    done(lab.answer(OWNER, waits_lead, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(
        lab.rows()
            .get(&note_key("on-lead"))
            .and_then(|r| r.read::<String>())
            .as_deref(),
        Some("on-lead")
    );
    let (settled_lead, _) = read_ask(&lab.rows(), lead_ask_id).unwrap();
    let rec_lead = receipt_of(&settled_lead);
    assert_eq!(
        (rec_lead.reached, rec_lead.answered_on),
        (0, vec![RungKind::Lead])
    );

    // Case 3: Live Owner check — demoting a second Owner revokes early listing/answering even
    // while they stay on the frozen Owners rung, and promoting a non-Owner on Holders enables it.
    let bea = lab.second_owner("Bea");
    lab.give(bea.holder(), &[FILE, ANSWER, powers::READ]);
    let (waits_live, _) = held(lab.call(&pip, FILE, &"live-owner".to_string()));
    let live_ask_id = read_held(&lab.rows(), &waits_live).unwrap().0.ask;
    assert_eq!(
        lab.asks(&bea)
            .iter()
            .map(|a| (a.ask, a.reached))
            .collect::<Vec<_>>(),
        vec![(live_ask_id, false)]
    );
    let bea_owner_grant = lab
        .gate
        .folded
        .grant
        .standing_of(&bea.holder())
        .into_iter()
        .find(|g| is_owner_grant(g))
        .unwrap()
        .id;
    lab.take_back(bea_owner_grant);
    assert!(
        lab.asks(&bea).is_empty(),
        "demoted ex-Owner must not see unreached ask"
    );
    assert_eq!(
        refused(lab.answer(&bea, waits_live, Reply::ApproveOnce)).word,
        checkin_words::NOT_ON_RUNG,
        "demoted ex-Owner must not answer early"
    );

    // Promote Nori (standing on Holders behind Grantor) to Owner -> now sees and answers early.
    lab.make_owner(&nori);
    assert_eq!(
        lab.asks(&nori)
            .iter()
            .map(|a| (a.ask, a.reached))
            .collect::<Vec<_>>(),
        vec![(live_ask_id, false)]
    );
    done(lab.answer(&nori, waits_live, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let (settled_live, _) = read_ask(&lab.rows(), live_ask_id).unwrap();
    let rec_live = receipt_of(&settled_live);
    assert_eq!(
        (rec_live.reached, rec_live.answered_on),
        (0, vec![RungKind::Holders])
    );
}

#[test]
fn an_owners_early_yes_on_a_power_ask_does_not_settle_an_independent_wait_on_resume() {
    let mut lab = Lab::open_on(Rooting::Rooted, vec![desk_pack()], Arc::new(Ports::default));
    let pip = lab.let_in_agent("Pip", &[]);
    let mika = lab.let_in("Mika", &[FILE, ANSWER, powers::READ]);
    // Independent ordinary Check-in wait on Pip's FILE calls, with Mika on rung 0 ahead of Owner.
    lab.asks_first(pip.person, true);
    lab.asks_first(mika.person, false);

    // 1. Missing-power ask has [Holders([mika]), Owners([owner])] at rung 0. The Owner's
    //    ApproveOnce settles the power ask itself (receipt names reached=0, answered_on=[Owners]),
    //    but resume refuses OTHER_ACT because the independent ordinary wait's rung 0 is Mika,
    //    not the Owner.
    let (_, waits) = lab.hold_direct_power(&pip, FILE, &"blocked-on-resume".to_string());
    assert_eq!(
        ask_rungs(&lab, &waits),
        [
            (RungKind::Holders, vec![mika.person]),
            (RungKind::Owners, vec![lab.owner]),
        ]
    );
    let power_ask_id = read_held(&lab.rows(), &waits).unwrap().0.ask;
    let asked = lab.asked_for_verb(OWNER, &FILE);
    assert_eq!(asked.ask, power_ask_id);
    done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
    let (settled_power, _) = read_ask(&lab.rows(), power_ask_id).unwrap();
    let power_rec = receipt_of(&settled_power);
    assert_eq!(
        (power_rec.reached, power_rec.answered_on),
        (0, vec![RungKind::Owners])
    );

    assert_eq!(
        refused(lab.resume(waits)).word,
        checkin_words::OTHER_ACT,
        "independent Check-in wait ahead of Owner must not be settled implicitly on resume"
    );
    assert!(lab.rows().get(&note_key("blocked-on-resume")).is_none());

    // 2. Contrast: when the independent ordinary wait's rung 0 DOES reach the Owner (Mika now
    //    asks first too, leaving [Owners([owner])] on rung 0), an Owner's ApproveOnce on a
    //    missing-power ask whose rung 0 is still Mika DOES settle the independent wait on resume.
    lab.asks_first(mika.person, true);
    let pip2 = lab.let_in_agent("Pip2", &[]);
    lab.asks_first(pip2.person, true);
    let (_, waits2) = lab.hold_direct_power(&pip2, FILE, &"reached-on-resume".to_string());
    assert_eq!(
        ask_rungs(&lab, &waits2),
        [
            (RungKind::Holders, vec![mika.person]),
            (RungKind::Owners, vec![lab.owner]),
        ]
    );
    let asked2 = lab.asked_for_verb(OWNER, &FILE);
    done(lab.choose(OWNER, &asked2, Reply::ApproveOnce));
    done(lab.resume(waits2));
    assert_eq!(
        lab.rows()
            .get(&note_key("reached-on-resume"))
            .and_then(|r| r.read::<String>())
            .as_deref(),
        Some("reached-on-resume")
    );

    // 3. Directly answering the independent ordinary wait early still succeeds under rule A.
    lab.asks_first(mika.person, false);
    lab.give(pip.holder(), &[FILE]);
    let (ordinary_waits, _) = held(lab.call(&pip, FILE, &"answered-directly".to_string()));
    let ordinary_ask_id = read_held(&lab.rows(), &ordinary_waits).unwrap().0.ask;
    assert_eq!(
        ask_rungs(&lab, &ordinary_waits),
        [
            (RungKind::Holders, vec![mika.person]),
            (RungKind::Owners, vec![lab.owner]),
        ]
    );
    let owner_seen = lab.asks(OWNER);
    assert_eq!(
        owner_seen
            .iter()
            .map(|a| (a.ask, a.rung, a.reached))
            .collect::<Vec<_>>(),
        vec![(ordinary_ask_id, 0, false)]
    );
    done(lab.answer(OWNER, ordinary_waits, Reply::ApproveOnce));
    done(lab.resume(ordinary_waits));
    assert_eq!(
        lab.rows()
            .get(&note_key("answered-directly"))
            .and_then(|r| r.read::<String>())
            .as_deref(),
        Some("answered-directly")
    );
    let (settled_ordinary, _) = read_ask(&lab.rows(), ordinary_ask_id).unwrap();
    let ordinary_rec = receipt_of(&settled_ordinary);
    assert_eq!(
        (ordinary_rec.reached, ordinary_rec.answered_on),
        (0, vec![RungKind::Owners])
    );

    // 4. Direct predicate contract: direct early-answer predicate allows [Holders, Owners] while
    //    resume's reached-rung-0 predicate refuses it, and both accept [Owners].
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
    let holders_first = Ladder {
        rungs: vec![
            Rung {
                kind: RungKind::Holders,
                people: vec![mika.person],
                waits_ms: Some(1_000),
            },
            Rung {
                kind: RungKind::Owners,
                people: vec![lab.owner],
                waits_ms: Some(1_000),
            },
        ],
        skipped: Vec::new(),
    };
    let owners_first = Ladder {
        rungs: vec![Rung {
            kind: RungKind::Owners,
            people: vec![lab.owner],
            waits_ms: Some(1_000),
        }],
        skipped: Vec::new(),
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
    assert!(settlement_would_settle_ordinary_go(
        &plan,
        &holders_first,
        pip.person,
        &never,
        &settlement,
        &live,
    ));
    assert!(!settlement_would_settle_reached_ordinary_go(
        &plan,
        &holders_first,
        pip.person,
        &never,
        &settlement,
        &live,
    ));
    assert!(settlement_would_settle_ordinary_go(
        &plan,
        &owners_first,
        pip.person,
        &never,
        &settlement,
        &live,
    ));
    assert!(settlement_would_settle_reached_ordinary_go(
        &plan,
        &owners_first,
        pip.person,
        &never,
        &settlement,
        &live,
    ));
}
