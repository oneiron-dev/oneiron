use pack_typed_judgments::{
    start::{Tier::*, *},
    values::*,
    walk::*,
};
use proptest::prelude::*;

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

#[test]
fn observed_boundaries_and_abstentions() {
    let mut rows = [
        (90, Some(Title)),
        (110, None),
        (300, Some(Snippet)),
        (650, Some(Whole)),
        (900, Some(Whole)),
    ];
    assert_eq!(learn(&rows, 4), Some((300, 650)));
    assert_eq!(learn(&rows, 5), None);
    rows[3].1 = Some(Snippet);
    assert_eq!(learn(&rows, 4), Some((300, 900)));
    rows[4].1 = None;
    assert_eq!(learn(&rows, 1), None);
    let cuts = Some((300, 650));
    assert_eq!(tier(Snippet, Some(299), cuts, false), Title);
    assert_eq!(tier(Title, Some(300), cuts, false), Snippet);
    assert_eq!(tier(Title, Some(650), cuts, false), Whole);
    assert_eq!(tier(Title, Some(650), cuts, true), Snippet);
    assert_eq!(tier(Whole, Some(0), cuts, true), Snippet);
    for bad in [None, Some((500, 500)), Some((850, 240))] {
        assert_eq!(tier(Whole, Some(10), bad, false), Whole);
    }
    for bad in [None, Some(1001)] {
        assert_eq!(tier(Title, bad, cuts, false), Title);
    }
}

proptest! {
    #[test]
    fn ties_match_exhaustive_order(data in prop::collection::vec((0u16..8,0usize..4),3..30)){
        let rows:Vec<_>=data.iter().map(|&(p,t)|(p,[Some(Title),Some(Snippet),Some(Whole),None][t])).collect();
        let mut best=None;
        if [Title,Snippet,Whole].iter().all(|&t|rows.iter().any(|r|r.1==Some(t))){
            for low in 1..8 { for high in low+1..8 {
                let mut bucket=[0;3];let mut err=0;let mut over=0;
                for &(p,want) in &rows {
                    if let Some(w)=want{
                        let pred=usize::from(p>=low)+usize::from(p>=high);
                        bucket[pred]+=1;err+=pred.abs_diff(w as usize);over+=usize::from(pred>w as usize);
                    }
                }
                if bucket.contains(&0) || ![low,high].iter().all(|&v|rows.iter().any(|r|r.0==v && r.1.is_some())){continue;}
                let key=(err,over,low,high);
                if best.is_none_or(|b|key<b){best=Some(key);}
            }}
        }
        prop_assert_eq!(learn(&rows,3),best.map(|(_,_,a,b)|(a,b)));
    }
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
fn frozen_sessions_and_transitive_facts_do_not_leak() {
    let mut rows = history();
    rows[4].session = rows[0].session.clone();
    rows[5].fact = rows[1].fact.clone();
    rows[8].answer_id = rows[5].answer_id.clone();
    let s = split(&rows, WINDOWS).into_values().next().unwrap();
    assert_eq!(
        (s.train.len(), s.calibration.len(), s.blind.len()),
        (4, 2, 3)
    );
    assert!(evaluate(&rows, WINDOWS, 4).1.is_none());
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
#[test]
fn quality_does_not_buy_a_regression() {
    let mut rows = history();
    rows[9].trial.cost = 1;
    let (reports, accepted) = evaluate(&rows, WINDOWS, 4);
    assert!(accepted.is_none());
    let r = &reports[0];
    assert!(r.trial.accuracy() > r.baseline.accuracy());
    let mut rows = history();
    rows[8].base = Whole;
    rows[8].label.as_mut().unwrap().sufficient = Whole;
    rows[8].label.as_mut().unwrap().essential = true;
    rows[9].label.as_mut().unwrap().sufficient = Title;
    rows[9].base = Whole;
    rows[10].label.as_mut().unwrap().essential = false;
    rows[11].label.as_mut().unwrap().essential = false;
    let (reports, accepted) = evaluate(&rows, WINDOWS, 4);
    let r = &reports[0];
    assert!(
        r.trial.correct > r.baseline.correct
            && r.trial.omitted_essential > r.baseline.omitted_essential
    );
    assert!(accepted.is_none());
    for unauthorized in [false, true] {
        let mut rows = history();
        rows[8].trial.unauthorized = unauthorized;
        rows[8].trial.timeout = !unauthorized;
        assert!(evaluate(&rows, WINDOWS, 3).1.is_none());
    }
}
