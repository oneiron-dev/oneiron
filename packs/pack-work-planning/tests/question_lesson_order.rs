use std::collections::BTreeMap;

use pack_work_planning::planner::{
    AvailableModel, MeasuredRate, PlanBudget, PlannerEvidence, ranked_quotes,
};
use pack_work_planning::planner_question::{QuestionContext, shape_question};
use pack_work_planning::spawn_need::{PlannerRung, SpawnNeed};
use pack_work_planning::spend::ExpectedSpend;
use serde_json::{json, to_value};

#[test]
fn both_questioning_rungs_serialize_the_seven_lessons_in_order() {
    let need = SpawnNeed::new("review the release notes", "type-review");
    let seat = |model: &str| AvailableModel {
        model: model.into(),
        agent_def: format!("def-{model}"),
        expected: ExpectedSpend::prior(),
    };
    let rate = MeasuredRate {
        mean: 0.5,
        own_runs: 5.0,
        weight_runs: 7.0,
    };
    let evidence = PlannerEvidence {
        models: vec![seat("model-a"), seat("model-b")],
        solo: BTreeMap::from([("model-a".into(), rate), ("model-b".into(), rate)]),
        patterns: vec![],
        budget: PlanBudget::UNMETERED,
    };
    let quotes = ranked_quotes(&need, &evidence, &|bytes| format!("{:032x}", bytes.len())).unwrap();
    assert_ne!(quotes[0].candidate, quotes[1].candidate);

    let expected = json!([
        "solo first: when one agent already succeeds often, adding agents tends to hurt",
        "a team must beat solo at equal budget, not at ten times the spend",
        "committee narrows ideas: strong for researching what exists, late on generative work",
        "vote judges between finished options; debate only on request",
        "market needs a referee signed before the work: a test, a holdout, a pinned judge",
        "width has no count cap; the budget is the cap, and the plan states it before launch",
        "a fresh agent takes over with the best result alone: the working folder and the notes of the run before stay behind",
    ]);
    for rung in [PlannerRung::SmallThinking, PlannerRung::Strong] {
        let question = shape_question(&need, &quotes, &evidence, rung, QuestionContext::default())
            .expect("two distinct candidates should produce a question");
        let serialized = to_value(question).unwrap();
        assert_eq!(serialized["state"]["lessons"], expected, "{rung:?}");
    }
}
