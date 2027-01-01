//! A real vector hit through the Gate, judged against the pair in force for this ask.

use crate::set_up::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::level;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::floor_probe::{ADMISSION_PROBE_PAIRS, FloorSource, ProbeBindingKey};
use pack_recall_ranking::forms::{AskArgs, FloorCalibrateArgs, FloorProbeRow, ModelDefault, Step};
use pack_recall_ranking::plan::{PlanAsked, of_effort};
use pack_recall_ranking::{arms, floor_pair, keys, verbs, words};
use proofs_host::linking_pack::KIND_NODE;
use proofs_host::{Steps, refused};

#[test]
fn recall_floor_calibrate_persists_probed_and_fallback_and_setting_override_wins() {
    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let kept = embedded([0.6, 0.8]);
    let at = (home(), level::PRIVATE);
    let bird = node_with_vector(&mut vault, &steps, None, ("bird", "heron"), at, &kept);
    let asked = AskArgs {
        vector: Some(vec![1.0, 0.0]),
        vector_space: Some(kept.space),
        kinds: vec![KIND_NODE],
        ..light("telescope")
    };
    // No word hit. The cosine of 0.60 in an unmeasured space is evidence.
    let unmeasured = ask(&mut vault, &asked);
    assert_eq!(unmeasured.withheld_by_floor, 0);
    assert_eq!(unmeasured.rows[0].key, bird);

    let space = kept.space.to_hex();
    let binding = ProbeBindingKey {
        space: space.clone(),
        model_id: "first".into(),
        question_prefix: "q: ".into(),
        document_prefix: "d: ".into(),
        fast_dims: Some(2),
    };
    let probe = |negative: [f32; 2]| {
        let docs = ADMISSION_PROBE_PAIRS.iter().map(|p| {
            let [x, y] = if p.positive { [1.0, 0.0] } else { negative };
            vec![x, y, -10.0]
        });
        FloorCalibrateArgs {
            space: space.clone(),
            binding: binding.clone(),
            query_vectors: Some(vec![vec![1.0, 0.0, 10.0]; ADMISSION_PROBE_PAIRS.len()]),
            doc_vectors: Some(docs.collect()),
            model_default: None,
        }
    };
    let verb = verbs::FLOOR_CALIBRATE;
    let healthy = probe([0.6, 0.8]);
    let row: FloorProbeRow = vault.owner_at(verb.clone(), &healthy, home());
    assert_eq!(row.source, FloorSource::AutoProbed);
    assert_eq!(row.stats.unwrap().neg_max, 0.6);
    assert_eq!((row.floors.floor, row.floors.strong), (0.8, 1.0));
    assert_eq!(ask(&mut vault, &asked).withheld_by_floor, 1);

    let collapsed = probe([1.0, 0.1]);
    let error = refused(vault.call_at(None, verb.clone(), &collapsed, home()));
    assert_eq!(error.word, words::PROBE_COLLAPSED);
    assert_eq!(
        step(&mut vault, None, Step::Search(asked.clone())).withheld_by_floor,
        1
    );

    let next = ProbeBindingKey {
        model_id: "second".into(),
        ..binding.clone()
    };
    let bound = |key: &ProbeBindingKey| {
        let mut plan = of_effort(Effort::Light).clone();
        let leg = plan.rounds[0]
            .gather
            .iter_mut()
            .find(|leg| leg.read == arms::VECTOR)
            .unwrap();
        leg.with
            .insert("binding".into(), key.fingerprint().to_hex());
        AskArgs {
            plan: Some(PlanAsked::Written(plan)),
            ..asked.clone()
        }
    };
    assert_eq!(ask(&mut vault, &bound(&binding)).withheld_by_floor, 1);
    let changes: &[fn(&mut ProbeBindingKey)] = &[
        |key| key.model_id = "second".into(),
        |key| key.space = "60".into(),
        |key| key.question_prefix.clear(),
        |key| key.document_prefix.clear(),
        |key| key.fast_dims = None,
    ];
    for change in changes {
        let mut other = binding.clone();
        change(&mut other);
        let reply = step(&mut vault, None, Step::Search(bound(&other)));
        assert_eq!(reply.rows[0].key, bird, "{other:?}");
    }

    let mut skipped = FloorCalibrateArgs {
        space: space.clone(),
        binding: binding.clone(),
        query_vectors: None,
        doc_vectors: None,
        model_default: Some(ModelDefault {
            weak: 20,
            strong: 40,
        }),
    };
    let retained: FloorProbeRow = vault.owner_at(verb.clone(), &skipped, home());
    assert_eq!(retained.source, FloorSource::AutoProbed);
    skipped.binding = next.clone();
    let fallback: FloorProbeRow = vault.owner_at(verb, &skipped, home());
    assert_eq!(fallback.source, FloorSource::ModelDefFallback);
    assert_eq!(fallback.stats, None);
    assert_eq!((fallback.floors.floor, fallback.floors.strong), (0.2, 0.4));

    let strict = floor_pair(80, 90);
    let default = Value::Map([("default".into(), strict.clone())].into());
    vault.put_setting(keys::FLOOR, default);
    assert_eq!(ask(&mut vault, &asked).rows[0].key, bird);
    assert_eq!(ask(&mut vault, &bound(&next)).rows[0].key, bird);
    assert_eq!(ask(&mut vault, &bound(&binding)).withheld_by_floor, 1);
    let mut overrides = std::collections::BTreeMap::from([(space.clone(), strict)]);
    vault.put_setting(keys::FLOOR, Value::Map(overrides.clone()));
    assert_eq!(ask(&mut vault, &asked).withheld_by_floor, 1);
    overrides.insert(format!("{space}/{KIND_NODE}"), floor_pair(0, 10));
    vault.put_setting(keys::FLOOR, Value::Map(overrides));
    assert_eq!(
        step(&mut vault, None, Step::Search(asked)).rows[0].key,
        bird
    );
}

#[test]
fn calibration_requires_one_complete_mode_and_an_ordered_pair_in_hundredths() {
    let mut vault = opened();
    let space = embedded([1.0, 0.0]).space.to_hex();
    let mut args = FloorCalibrateArgs {
        space: space.clone(),
        binding: ProbeBindingKey {
            space,
            model_id: "small".into(),
            question_prefix: String::new(),
            document_prefix: String::new(),
            fast_dims: None,
        },
        query_vectors: None,
        doc_vectors: None,
        model_default: None,
    };
    let mut reject = |args: &FloorCalibrateArgs| {
        let answer = vault.call_at(None, verbs::FLOOR_CALIBRATE, args, home());
        assert_eq!(refused(answer).word, words::INPUT_REFUSED);
    };
    reject(&args);
    for (weak, strong) in [(-1, 0), (0, 101), (50, 49)] {
        args.model_default = Some(ModelDefault { weak, strong });
        reject(&args);
    }
    args.model_default = Some(ModelDefault {
        weak: 0,
        strong: 100,
    });
    args.query_vectors = Some(vec![]);
    reject(&args);
    args.query_vectors = None;
    args.binding.space = "another".into();
    reject(&args);
}
