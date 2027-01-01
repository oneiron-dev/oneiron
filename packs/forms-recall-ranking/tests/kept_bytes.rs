//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-recall-ranking` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use forms_recall_ranking as forms;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ArmAsked, pack_recall_ranking::forms::ArmAsked>("ArmAsked");
    // An arm that says no part of a row answers the shorter form, and either form is read of the other's bytes.
    kept.holds::<forms::ArmFinds, pack_recall_ranking::forms::ArmFinds>("ArmFinds");
    kept.still_reads::<forms::ArmFinds>("ArmRows");
    kept.begins_with::<forms::ArmRows>("ArmFinds", "ArmRows");
    kept.holds::<forms::ArmRow, pack_recall_ranking::forms::ArmRow>("ArmRow");
    kept.holds::<forms::ArmRows, pack_recall_ranking::forms::ArmRows>("ArmRows");
    // A line "before" a field is the form as it was sent before that field: it is still read, and written, so.
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>("AskArgs");
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>("AskArgs, before `plan`");
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>(
        "AskArgs, before `spread_stretches`",
    );
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>("AskArgs, with `inside`");
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>(
        "AskArgs, with `writer_classes` and `include_vectors`",
    );
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>(
        "AskArgs, with required_places",
    );
    kept.holds::<Vec<forms::Clock>, Vec<pack_recall_ranking::forms::Clock>>("Clock, every case");
    kept.holds::<forms::Cut, pack_recall_ranking::forms::Cut>("Cut");
    kept.holds::<Vec<forms::CutWhy>, Vec<pack_recall_ranking::forms::CutWhy>>("CutWhy, every case");
    kept.holds::<forms::Decision, pack_recall_ranking::plan::Decision>("Decision");
    kept.holds::<forms::Empty, pack_recall_ranking::forms::Empty>("Empty");
    kept.holds::<forms::Leg, pack_recall_ranking::plan::Leg>("Leg");
    kept.holds::<forms::Leg, pack_recall_ranking::plan::Leg>("Leg, with fields");
    kept.holds::<forms::LegMade, pack_recall_ranking::plan::LegMade>("LegMade");
    kept.holds::<Vec<forms::Mark>, Vec<pack_recall_ranking::forms::Mark>>("Mark, every case");
    kept.holds::<Vec<forms::ModelStage>, Vec<pack_recall_ranking::forms::ModelStage>>(
        "ModelStage, every case",
    );
    // A case that came after the first lines stands in a line of its own.
    kept.holds::<Vec<forms::Next>, Vec<pack_recall_ranking::plan::Next>>("Next, every case");
    kept.holds::<Vec<forms::Next>, Vec<pack_recall_ranking::plan::Next>>("Next, no exact hit");
    kept.holds::<forms::NotRun, pack_recall_ranking::plan::NotRun>("NotRun");
    kept.holds::<Vec<forms::Operation>, Vec<pack_recall_ranking::plan::Operation>>(
        "Operation, every case",
    );
    kept.holds::<forms::Part, pack_recall_ranking::forms::Part>("Part");
    kept.holds::<forms::Plan, pack_recall_ranking::plan::Plan>("Plan");
    kept.holds::<Vec<forms::PlanAsked>, Vec<pack_recall_ranking::plan::PlanAsked>>(
        "PlanAsked, every case",
    );
    kept.holds::<Vec<forms::PlanAsked>, Vec<pack_recall_ranking::plan::PlanAsked>>(
        "PlanAsked, shipped",
    );
    kept.holds::<forms::PlanRan, pack_recall_ranking::plan::PlanRan>("PlanRan");
    kept.holds::<forms::PlanVersion, pack_recall_ranking::plan::PlanVersion>("PlanVersion");
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>(
        "Process, every case",
    );
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>(
        "Process, a program shown in part",
    );
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>("Process, a block");
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>(
        "Process, a program shown more",
    );
    kept.holds::<forms::ProgramStep, pack_recall_ranking::plan::ProgramStep>("ProgramStep");
    kept.holds::<forms::Ranked, pack_recall_ranking::plan::Ranked>("Ranked");
    kept.holds::<forms::Ranked, pack_recall_ranking::plan::Ranked>("Ranked, with a span");
    kept.holds::<Vec<forms::Read>, Vec<pack_recall_ranking::forms::Read>>("Read, every case");
    kept.holds::<forms::ReadMade, pack_recall_ranking::forms::ReadMade>("ReadMade");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, before `plan`");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, before `served_as`");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, with `plan_version`");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>(
        "Reply, with `replaced_by` and `vectors`",
    );
    kept.holds::<forms::Round, pack_recall_ranking::plan::Round>("Round");
    kept.holds::<forms::Served, pack_recall_ranking::forms::Served>("Served");
    kept.holds::<forms::ServedAs, pack_recall_ranking::forms::ServedAs>("ServedAs");
    kept.holds::<Vec<forms::ServedText>, Vec<pack_recall_ranking::forms::ServedText>>(
        "ServedText, every case",
    );
    kept.holds::<Vec<forms::Signal>, Vec<pack_recall_ranking::forms::Signal>>("Signal, every case");
    kept.holds::<forms::StoredVector, pack_recall_ranking::forms::StoredVector>("StoredVector");
    kept.holds::<forms::Span, pack_recall_ranking::plan::Span>("Span");
    kept.holds::<forms::TimeWindow, pack_recall_ranking::forms::TimeWindow>("TimeWindow");
    kept.holds::<Vec<forms::Why>, Vec<pack_recall_ranking::forms::Why>>("Why, every case");
    kept.all_were_read();
}

/// A build refuses what it does not know and never drops it: a word of a plan in JSON; in bytes, a leg by fields and a
/// row with a span where a build from before either reads them.
#[test]
fn a_word_a_build_does_not_know_is_refused() {
    fn refuses<Form: DeserializeOwned>(mut form: Value) {
        let read = |form: &Value| Form::deserialize(form).map(drop);
        read(&form).unwrap_or_else(|e| panic!("{form}: {e}"));
        form["label"] = json!("user");
        let why = read(&form).expect_err("a word it does not know");
        assert!(why.to_string().contains("unknown field `label`"), "{why}");
    }
    let nothing = json!({"Fixed": {"operations": [], "next": "Nothing"}});
    refuses::<forms::Plan>(json!({"name": "name", "rounds": []}));
    refuses::<forms::Round>(json!({"process": nothing}));
    refuses::<forms::Leg>(json!({"read": "kept.read"}));
    refuses::<forms::ProgramStep>(json!({"code": "code"}));
    refuses::<forms::BlockStep>(json!({"name": "kept.block", "characters": 1}));
    refuses::<forms::ShownMore>(json!({"name": "links"}));
    refuses::<forms::Ranked>(json!({"row": 1, "score": 0.5}));
    refuses::<forms::Span>(json!({"from": 2, "to": 5}));

    type LegBefore = (
        Name,
        String,
        Option<String>,
        Vec<Name>,
        Vec<Place>,
        Vec<RowKey>,
        Option<forms::TimeWindow>,
        Option<u32>,
        Option<u32>,
        BTreeMap<String, String>,
    );
    type RankedBefore = (u32, f32, Option<u64>);
    let leg = forms::Leg {
        fields: BTreeMap::from([("speaker".into(), "user".into())]),
        ..forms::Leg::from(Name::new("kept.read"))
    };
    let leg = postcard::to_allocvec(&leg).expect("plain data");
    assert!(postcard::from_bytes::<LegBefore>(&leg).is_err());
    let ranked = forms::Ranked {
        row: 1,
        score: 0.5,
        at: None,
        span: Some(forms::Span { from: 2, to: 5 }),
    };
    let ranked = postcard::to_allocvec(&ranked).expect("plain data");
    assert!(postcard::from_bytes::<RankedBefore>(&ranked).is_err());
}
#[test]
fn the_last_cut_of_the_first_fixed_exit_sets_the_limit() {
    use forms::{Decision, Next, Operation, Plan, Process, ProgramStep, Round};
    let fixed = |next, rows| Round {
        gather: vec![],
        process: Process::Fixed(Decision {
            operations: vec![
                Operation::Cut { rows: Some(9) },
                Operation::Cut { rows },
                Operation::Floors,
            ],
            next,
        }),
    };
    for rows in [Some(0), Some(12), Some(u32::MAX), None] {
        let mut plan = Plan {
            name: "limits".into(),
            rounds: vec![
                fixed(Next::Again { gather: None }, Some(3)),
                fixed(Next::Return, rows),
                fixed(Next::Nothing, Some(7)),
            ],
        };
        plan.check().unwrap();
        assert_eq!(plan.rows(), rows);
        plan.rounds[0].process = Process::Program(ProgramStep {
            code: "run".into(),
            calls: vec![],
            values: BTreeMap::new(),
        });
        assert!(plan.end().is_none());
        assert_eq!(plan.rows(), None);
        plan.rounds[1] = fixed(Next::NoExactHit, rows);
        assert_eq!(
            plan.check().unwrap_err(),
            "round 2: a fixed process cannot know that no row holds what was asked for"
        );
    }
}
