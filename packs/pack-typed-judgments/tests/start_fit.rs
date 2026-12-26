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
            answer: if rule {
                DecisionAnswer::Abstain
            } else {
                DecisionAnswer::Noul(false)
            },
            chance_permille: (!rule).then_some(23),
            pin: ProviderPin {
                rung,
                model: rung.name().into(),
                version: "1".into(),
            },
            ask_up_permille: None,
            think_more_permille: None,
        })
    }
}
#[test]
fn disabled_or_escalated_once() {
    let mut reader = Count::default();
    let policy = Policy {
        band: DecisionBand::default(),
        band_enforced: false,
        more_thought_permille: 277,
        ask_up_permille: 900,
        one_way: false,
    };
    let list = [Rung::Rule, Rung::DecisionWire];
    assert!(decide(false, &list, &policy, &mut reader).is_none());
    assert!(reader.0.is_empty());
    let w = decide(true, &list, &policy, &mut reader).unwrap();
    assert_eq!(reader.0, list);
    assert_eq!(w.answered, Some(Rung::DecisionWire));
    assert_eq!(w.answer, DecisionAnswer::Noul(false));
    assert_eq!(w.chance_permille, Some(23));
}

const WINDOWS: Windows = Windows {
    calibration_from: 4,
    blind_from: 8,
};
fn history() -> Vec<Case> {
    (0..12)
        .map(|i| {
            let (raw, bears, sufficient) = [
                (100, false, Title),
                (500, false, Snippet),
                (500, true, Snippet),
                (900, true, Whole),
            ][i % 4];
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
                label: Some(Label {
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
                sizes: [Some(40), Some(90), Some(120)],
                budget: 200,
                baseline: Service::default(),
                trial: Service::default(),
            }
        })
        .collect()
}

#[test]
fn empty_ids_on_incomplete_rows_do_not_join_train_and_blind_cases() {
    let mut rows = history();
    rows[1].fact = rows[0].answer_id.clone();
    rows[1].answer_id.clear();
    rows[8].answer_id = rows[9].fact.clone();
    rows[8].fact.clear();
    for i in [1, 8] {
        rows[i].session.clear();
        rows[i].turn.clear();
    }
    let groups = split(&rows, WINDOWS);
    let cases = &groups[&rows[0].group];
    assert!(cases.train.iter().any(|c| c.at == rows[0].at));
    assert!(cases.blind.iter().any(|c| c.at == rows[9].at));
}

#[test]
fn real_ids_link_cases_across_windows_even_through_a_dropped_row() {
    let mut rows = history();
    rows[1].fact = rows[0].answer_id.clone();
    rows[1].session.clear();
    rows[8].fact = rows[1].answer_id.clone();
    let groups = split(&rows, WINDOWS);
    let cases = &groups[&rows[0].group];
    assert!(cases.train.iter().any(|c| c.at == rows[0].at));
    assert!(!cases.blind.iter().any(|c| c.at == rows[8].at));
    assert!(cases.blind.iter().any(|c| c.at == rows[9].at));
}

#[test]
fn blind_labels_cannot_train_the_cuts() {
    let mut rows = history();
    let (reports, accepted) = evaluate(&rows, WINDOWS, 4);
    assert!(accepted.is_some());
    assert_eq!(reports[0].cuts, Some((500, 1000)));
    rows[8].label = rows[11].label.take();
    rows[11].label = history()[8].label;
    let (permuted, _) = evaluate(&rows, WINDOWS, 4);
    assert_eq!(reports[0].cuts, permuted[0].cuts);
}
