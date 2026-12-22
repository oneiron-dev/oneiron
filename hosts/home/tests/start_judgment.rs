//! A counted seat at the same callback used in the program; no model service.
#[path = "../src/start_judgment.rs"]
mod start_judgment;
use host_home as _;
use host_node::hook::stream::{self, Hit, RankedLine, Request, Settings};
use pack_typed_judgments::{
    start::{self, Tier::*, *},
    values::*,
    walk::*,
};
use serde_json::{Value, json};
use start_judgment::*;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

struct StandIn {
    mode: Mutex<&'static str>,
    reads: Mutex<Vec<Rung>>,
    fit: Accepted,
}
impl ScoreSeat for StandIn {
    fn inspect(&self, source: &Value, deadline: Instant) -> Option<Admission> {
        let mode = *self.mode.lock().unwrap();
        if mode == "missing" {
            return None;
        }
        let actual = Destination {
            provider: "fixture".into(),
            model: "tiny".into(),
            revision: "r1".into(),
            endpoint: "local".into(),
        };
        let mut permitted = actual.clone();
        if mode == "endpoint" {
            permitted.endpoint = "another".into();
        }
        Some(Admission {
            actual,
            permitted,
            source: source.clone(),
            intent: start::NAME.into(),
            route: "score".into(),
            policy_revision: if mode == "drift" { 2 } else { 1 },
            expires: if mode == "expired" {
                Instant::now()
            } else {
                deadline
            },
            lease: (mode != "no lease").then(|| "one read".into()),
            trial_granted: false,
            no_cash_score: mode != "denied",
            m4_green: mode != "red",
            sensitivity_allowed: mode != "sensitive",
            paused: mode == "paused",
            nonblocking: mode != "blocking",
        })
    }
    fn try_read(
        &self,
        _: &Admission,
        rung: Rung,
        q: &DecisionQuestion,
        state: &str,
        _: Instant,
    ) -> (Read, u64) {
        self.reads.lock().unwrap().push(rung);
        assert_eq!(q.name, start::NAME);
        let data: Value = serde_json::from_str(state).unwrap();
        assert_eq!(data["quoted_data"]["task"], "task");
        assert_eq!(data["quoted_data"]["candidate"], "- note 01: \"a line\"");
        let rule = rung == Rung::Rule;
        let pin = ProviderPin {
            rung,
            model: "tiny".into(),
            version: "r1".into(),
        };
        let mode = *self.mode.lock().unwrap();
        if mode == "unknown" && !rule {
            return (Read::Errored { pin: Some(pin) }, 0);
        }
        (
            Read::Answer(RungAnswer {
                pin,
                answer: if rule {
                    DecisionAnswer::Abstain
                } else {
                    DecisionAnswer::Noul(true)
                },
                chance_permille: (!rule).then_some(if mode == "bad" { 1001 } else { 900 }),
                ask_up_permille: None,
                think_more_permille: None,
            }),
            0,
        )
    }
    fn accepted(&self, _: &Value) -> Option<&Accepted> {
        Some(&self.fit)
    }
}
fn checked() -> Accepted {
    let rows: Vec<_> = (0..12)
        .map(|i| {
            let (raw, sufficient, bears) = [
                (100, Title, false),
                (500, Snippet, true),
                (500, Snippet, false),
                (900, Whole, true),
            ][i % 4];
            Case {
                group: Group {
                    question: NAME.into(),
                    revision: REVISION,
                    policy: 1,
                    route: json!(["score", "local"]).to_string(),
                    provider: "fixture".into(),
                    model: "tiny".into(),
                    version: "r1".into(),
                },
                at: i as u64,
                session: format!("s{i}"),
                turn: format!("t{i}"),
                fact: format!("f{i}"),
                answer_id: format!("a{i}"),
                label: Some(start::Label {
                    bears,
                    sufficient,
                    essential: bears,
                    weight_permille: 1000,
                }),
                raw: Some(raw),
                answer: Some(raw >= 500),
                in_band: raw == 500,
                base: Title,
                admitted: true,
                sizes: [Some(10), Some(20), Some(40)],
                budget: 100,
                baseline: Service::default(),
                trial: Service::default(),
            }
        })
        .collect();
    evaluate(
        &rows,
        Windows {
            calibration_from: 4,
            blind_from: 8,
        },
        4,
    )
    .1
    .unwrap()
}

#[test]
fn production_post_blend_gate_and_counted_walk() {
    let seat = Box::leak(Box::new(StandIn {
        mode: Mutex::new("missing"),
        reads: Mutex::new(vec![]),
        fit: checked(),
    }));
    assert!(SCORE_SEAT.set(seat).is_ok());
    stream::install_judge(start_judgment::judge);
    let scope = json!({"session":"morning","person":"writer","place":"project","room":"drafts"});
    let hit = Hit {
        reference: RankedLine {
            kind: "note".into(),
            id: "01".into(),
            at: 1,
            raw: 1.,
            blend: 1.,
            score_milli: 500,
        },
        version: json!(["v1"]),
        text: "- note 01: \"a line\"".into(),
        read: "read 01".into(),
    };
    let fit = json!({"value":{"Map":{"revision":{"Text":pin(&scope,&seat.fit).unwrap()}}}});
    let run = |mode: &str, offer: &'static str, visible: bool| {
        *seat.mode.lock().unwrap() = offer;
        seat.reads.lock().unwrap().clear();
        let settings = Settings::read(
            &json!({"value":{"Text":mode},"mark":"Risky"}),
            &fit,
            &json!({"value":{"Int":4}}),
        );
        let request = settings.as_ref().map(|settings| Request {
            settings,
            scope: &scope,
            task: "task",
            deadline: Instant::now() + Duration::from_secs(1),
            bytes: 500,
        });
        stream::present(request.as_ref(), &hit, true, || {
            visible.then(|| ("the body".into(), true))
        })
    };
    let base = run("off", "ready", true);
    assert!(base.judgment.is_none());
    for denied in [
        "missing",
        "denied",
        "expired",
        "red",
        "paused",
        "blocking",
        "no lease",
        "endpoint",
        "sensitive",
    ] {
        let shown = run("trial", denied, true);
        assert_eq!(shown.line.as_bytes(), base.line.as_bytes());
        assert!(shown.judgment.is_none());
        assert!(seat.reads.lock().unwrap().is_empty());
    }
    let shadow = run("shadow", "ready", true);
    assert_eq!(shadow.line, base.line);
    let j = shadow.judgment.unwrap();
    assert_eq!(j.calls, 1);
    assert_eq!(j.trace["raw"], 900);
    assert_eq!(j.trace["fitted"], 1000);
    assert_eq!(
        *seat.reads.lock().unwrap(),
        [Rung::Rule, Rung::DecisionWire]
    );
    let row = json!({"at":5,"session":"morning","turn":"a1","trace":j.trace,"strong":null});
    let replay = replay_case(
        &row,
        Replay {
            budget: 500,
            sizes: [Some(20), Some(40), Some(50)],
            baseline: Service::default(),
            trial: Service::default(),
        },
    )
    .unwrap();
    assert_eq!(replay.raw, Some(900));
    assert!(replay.label.is_none());
    let mut trial = run("trial", "ready", true);
    assert_eq!(trial.tier, 2);
    assert!(trial.line.contains("the body"));
    assert!(trial.reduce() && trial.reduce());
    assert_eq!(trial.line, base.line);
    assert_eq!(run("trial", "ready", false).line, base.line);
    for offer in ["drift", "bad", "unknown"] {
        let shown = run("trial", offer, true);
        assert_eq!(shown.line, base.line);
        assert_eq!(shown.judgment.unwrap().calls, 1);
    }
}
