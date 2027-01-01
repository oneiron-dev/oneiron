use pack_typed_judgments::{
    start::{Tier::*, *},
    values::*,
    walk::*,
};

#[derive(Default)]
struct Count(Vec<Rung>);
impl Reader for Count {
    fn takes(&self, _: Rung, q: &DecisionQuestion) -> bool {
        assert_eq!(q.name, "start.bears");
        assert_eq!(q.text, "Does this line bear on this turn?");
        assert_eq!(q.contract, AnswerContract::Noul);
        assert_eq!(q.class, DecisionClass::Retrieval);
        assert_ne!(q.version, 0);
        true
    }
    fn may_start(&self) -> bool {
        true
    }
    fn read(&mut self, rung: Rung, _: &DecisionQuestion) -> Read {
        self.0.push(rung);
        let rule = rung == Rung::Rule;
        Read::Answer(RungAnswer {
            answer: if rule { DecisionAnswer::Abstain } else { DecisionAnswer::Noul(false) },
            chance_permille: (!rule).then_some(23),
            pin: ProviderPin { rung, model: rung.name().into(), version: "1".into() },
            ask_up_permille: None,
            think_more_permille: None,
        })
    }
}
#[test]
fn disabled_or_escalated_once() {
    let mut reader = Count::default();
    let policy = Policy { one_way: false, ..pack_typed_judgments::sureness::default_policy() };
    let list = [Rung::Rule, Rung::DecisionWire];
    assert!(decide(false, &list, &policy, &mut reader).is_none());
    assert!(reader.0.is_empty());
    let w = decide(true, &list, &policy, &mut reader).unwrap();
    assert_eq!(reader.0, list);
    assert_eq!(w.answered, Some(Rung::DecisionWire));
    assert_eq!(w.answer, DecisionAnswer::Noul(false));
    assert_eq!(w.chance_permille, Some(23));
}

const WINDOWS: Windows = Windows { calibration_from: 4, blind_from: 8 };
fn history() -> Vec<Case> {
    (0..12)
        .map(|i| {
            let (raw, bears, sufficient) =
                [(100, false, Title), (500, false, Snippet), (500, true, Snippet), (900, true, Whole)][i % 4];
            Case {
                group: Group {
                    question: NAME.into(),
                    revision: REVISION,
                    policy: 1,
                    route: "local".into(),
                    provider: "fixture".into(),
                    model: "small".into(),
                    version: "1".into(),
                },
                at: i as u64,
                session: format!("s{i}"),
                turn: format!("t{i}"),
                fact: format!("f{i}"),
                answer_id: format!("a{i}"),
                label: Some(Label { bears, sufficient, essential: bears, weight_permille: 1000 }),
                raw: Some(raw),
                answer: Some(raw >= 500),
                in_band: raw == 500,
                base: Title,
                admitted: true,
                sizes: [Some(40), Some(90), Some(120)],
                budget: 200,
                baseline: Service::default(),
                trial: Service::default(),
            }
        })
        .collect()
}

#[test]
fn an_incomplete_bridge_links_real_keys_across_windows_but_never_empty_keys() {
    for bridge in [false, true] {
        let mut rows = history();
        rows[1].session.clear();
        rows[1].turn.clear();
        rows[1].fact = rows[0].answer_id.clone();
        rows[8].fact = rows[1].answer_id.clone();
        if !bridge {
            rows[1].answer_id.clear();
            rows[8].fact.clear();
            rows[8].answer_id = rows[9].fact.clone();
            rows[8].session.clear();
            rows[8].turn.clear();
        }
        let groups = split(&rows, WINDOWS);
        let cases = &groups[&rows[0].group];
        assert!(cases.train.iter().any(|c| c.at == 0));
        assert!(cases.calibration.iter().any(|c| c.at == 4));
        assert!(cases.blind.iter().any(|c| c.at == 9));
        if bridge {
            assert!(!cases.blind.iter().any(|c| c.at == 8));
        }
    }
}

#[test]
fn blind_labels_cannot_train_the_cuts() {
    let mut rows = history();
    let (reports, accepted) = evaluate(&rows, WINDOWS, 4);
    assert!(accepted.is_some());
    assert_eq!(reports[0].cuts, Some((500, 1000)));
    let before = rows[8].label.take();
    rows[8].label = rows[11].label.take();
    rows[11].label = before;
    let (permuted, _) = evaluate(&rows, WINDOWS, 4);
    assert_eq!(reports[0].cuts, permuted[0].cuts);
}
