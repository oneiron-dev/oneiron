use super::{by_hash, cheapness, comparable, linked, measured, occupied_ms, one_of};
use crate::body::{Meta, Version, hex, skill_key};
use crate::experiment_forms as ours;
use crate::experiment_forms::MakeRequest;
use crate::fork_identity::fork_instruction_text;
use crate::forms::{FilePart, Needs, Origin, Role, SkillState, StateRow};
use crate::needs::CapabilitySurface;
use crate::training_forms::{self, RunSeen, Runs, occurrence};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::{SeatSlotPrevious, SettingPlace, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, Row, RowKey, Stamp};
use pack_experiment_loop::{forms as loops, target};
use pack_model_training::forms::{self as train, gpu};
use pack_model_training::{assessment, timeline, verbs};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn id(of: &str) -> Id {
    Id::of(Purpose::new("test.skill_target"), &[of.as_bytes()])
}

fn row(of: &str) -> RowKey {
    RowKey::new(Name::new("memory.record"), of.as_bytes().to_vec())
}

fn place() -> Place {
    Place::whole_world(id("a workshop"))
}

/// Another pack's value read as this crate spells its form, and written back: the same bytes.
fn same_bytes<A: Serialize, B: Serialize + DeserializeOwned>(theirs: &A) -> B {
    let bytes = postcard::to_allocvec(theirs).expect("plain data");
    let read: B = postcard::from_bytes(&bytes).expect("this crate reads the other pack's bytes");
    let written = postcard::to_allocvec(&read).expect("plain data");
    assert_eq!(written, bytes, "and writes them back byte for byte");
    read
}

/// Its forms are that pack's own types, from the crate `forms-experiment-loop`, which keeps their bytes.
#[test]
fn the_port_it_fills_is_named_as_the_experiment_loop_names_it() {
    let operations = [ours::PORT, ours::MAKE, ours::RUN, ours::COMPARE];
    let theirs = [target::PORT, target::MAKE, target::RUN, target::COMPARE];
    assert_eq!(operations, theirs);
    use loops::names as published;
    let pairs = [
        (ours::names::MAKE_REQUEST, published::MAKE_REQUEST),
        (ours::names::MADE, published::MADE),
        (ours::names::RUN_REQUEST, published::RUN_REQUEST),
        (ours::names::RAN, published::RAN),
        (ours::names::COMPARE_REQUEST, published::COMPARE_REQUEST),
        (ours::names::COMPARE_BYTES, published::COMPARE_BYTES),
    ];
    assert!(pairs.iter().all(|(ours, theirs)| ours == theirs));
}

fn hash(of: &str) -> BlobHash {
    BlobHash::of(of.as_bytes())
}

fn file(name: &str) -> train::FilePin {
    train::FilePin {
        name: name.into(),
        bytes: 300,
        hash: hash(name),
    }
}

fn part(of: &str) -> train::PartPin {
    train::PartPin {
        hash: hash(of),
        rows: 400,
        sources: 5,
    }
}

fn base() -> train::CheckpointPin {
    train::CheckpointPin {
        model: "decision/first@1".into(),
        files: vec![file("model.safetensors")],
    }
}

fn evaluation() -> train::ProbePlan {
    train::ProbePlan {
        harness: "decision/paired@1".into(),
        settings: vec![1, 2],
        cases: vec![train::ProbeCase {
            id: "probe-1".into(),
            input: hash("probe"),
        }],
    }
}

/// A scored test of a run in this campaign, by this plan. The answers it kept are named by `of`: its result's and the
/// incumbent's, each to the cases `a` and `b`.
fn tested(campaign: &str, plan: &str, at: u64, of: &str) -> train::TestSeen {
    let score = |version: &str| train::VersionScore {
        version: id(version),
        right: 1,
        accuracy: 0.5,
        mean_margin: 0.25,
        temperature: 1.5,
        brier: 0.125,
        calibration_error: 0.0625,
    };
    let answered = |version: &str, case: &str| train::OutputLink {
        version: id(version),
        at: 9,
        occurrence: id(case),
        right: true,
        margin: 0.75,
        output: id(&format!("{of}, {version}, {case}")),
    };
    let delta = train::ProbeDelta {
        probe: "probe-1".into(),
        same_prompt: true,
        reference: vec![4, 2],
        export: vec![4],
        positions: vec![train::PositionDelta {
            reference_argmax: 4,
            export_argmax: 3,
            logits: 0.01,
            lse: 0.02,
        }],
        same_answer: false,
        matched: true,
    };
    let found = train::TestScored {
        standing: train::Standing::Measurement { seen_before: 300 },
        probes: vec![delta],
        candidate: score("result"),
        incumbent: score("incumbent"),
        paired: train::Paired {
            cases: 2,
            sources: 2,
            gained: 1,
            lost: 0,
            gain: 1.0,
            noise: 0.5,
        },
        winner: train::Winner::Neither,
        outputs: vec![
            answered("result", "a"),
            answered("incumbent", "a"),
            answered("result", "b"),
            answered("incumbent", "b"),
        ],
        evidence: vec![train::EvidenceLink {
            version: train::Served::Export,
            bytes: 200,
            hash: hash("frame"),
            record: id("frame"),
        }],
    };
    let answer = |token, text| train::AnswerPin {
        token,
        text: hash(text),
    };
    let plan = train::TestPlan {
        evaluation: evaluation(),
        criterion: train::TestCriterion {
            metric: train::Metric::Error,
            margin: train::Margin::Thousandths(100),
            tolerance: 50,
        },
        no: answer(3, "no"),
        yes: answer(4, "yes"),
        reading: assessment::READING,
        training: hash("training"),
        held_out: hash(plan),
        cases: vec![train::CasePin {
            at: 9,
            occurrence: id("a"),
            family: id("a family"),
        }],
    };
    let pinned = train::TestPinned {
        campaign: id(campaign),
        candidate: id("result"),
        export: file("model.gguf"),
        reference: file("model.safetensors"),
        incumbent: id("incumbent"),
        incumbent_file: file("base.safetensors"),
        plan,
    };
    train::TestSeen {
        key: id(of),
        test: train::TestRow {
            pinned,
            at: Moment(at),
            outcome: train::TestOutcome::Scored(Box::new(found)),
            log: vec![id("a log")],
        },
    }
}

/// An attempt at a run's order that ended after this time.
fn attempt(n: u16, occupied_ms: Option<u64>) -> train::Attempt {
    train::Attempt {
        n,
        machine: id("a machine"),
        devices: vec!["gpu0".into()],
        box_id: Some(id("a box")),
        hold: None,
        started_at: Moment(2),
        end: occupied_ms.map(|occupied_ms| train::AttemptEnd {
            cause: Name::new("gpu.exited"),
            exit: Some(-1),
            occupied_ms,
            checkpoint: Some(hash("a checkpoint")),
        }),
    }
}

fn evidence(attempts: Vec<train::Attempt>) -> train::Evidence {
    let boundary = |step| timeline::TrainingBoundary { step, tokens: 700 };
    let mixture = || timeline::MixturePin {
        definition: [7; 32],
        weights: [("own".to_string(), 1.0)].into(),
    };
    let ran = timeline::ExecutedPhase {
        from: boundary(1),
        to: boundary(2),
        mixture: mixture(),
        parent: Some(timeline::ParentCheckpoint {
            step: 1,
            hash: [8; 32],
            reason: "a restart".into(),
        }),
        outcome: timeline::PhaseOutcome::Aborted,
    };
    let planned = timeline::PlannedPhase {
        from: boundary(0),
        mixture: mixture(),
    };
    train::Evidence {
        controls: Some(train::Controls {
            threads: 1,
            memory_mib: 512,
            disk_mib: 64,
            whole_machine: true,
            devices: vec![(Name::new("gpu"), 1, 24_000)],
            cutoff_ms: Some(9_000),
            network: Name::new("gpu.network.none"),
            retry_on: vec![Name::new("gpu.lost")],
            stop: Some((Name::new("gpu.stopped"), Moment(3))),
        }),
        attempts,
        succeeded: Some(2),
        measures: vec![train::Measure {
            name: "loss".into(),
            value: 0.5,
        }],
        probes: vec![train::ProbeOutcome {
            probe: "probe-1".into(),
            training_argmax: 4,
            export_argmax: 3,
            max_logit_difference: 0.25,
        }],
        phases: Some(timeline::DataTimeline {
            planned: vec![planned],
            executed: vec![ran],
        }),
        left_out: 6,
    }
}

/// A run that followed the version of this content hash, with something in every field that can hold it.
fn followed(recipe: &str, tests: Vec<train::TestSeen>) -> train::RunSeen {
    let version = |of: &str| train::PinnedVersion {
        version: id(of),
        hash: recipe.into(),
    };
    let resources = gpu::Request {
        threads: 2,
        memory_mib: 1_024,
        disk_mib: 128,
        devices: vec![gpu::DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib: 8_000,
            features: vec!["f16".into()],
            sharing: gpu::Sharing::Shared,
        }],
        tools: vec![gpu::Tool {
            name: "python3".into(),
            version: "3.13".into(),
        }],
        whole_machine: false,
    };
    let writes = vec![(train::FileKind::AdapterConfig, "adapter.json".to_string())];
    let plan = train::StartPlan {
        argv: vec!["python3".into()],
        settings: vec![3],
        base: train::Base::Content(base()),
        layout: train::Layout {
            nodes: 1,
            processes: 2,
            rows: "rows.jsonl".into(),
            settings: "settings.json".into(),
            base: Some("base".into()),
        },
        resources,
        placement: vec!["a machine".into()],
        destination: train::Destination::Ticket {
            ticket: id("a ticket"),
            request: id("a request"),
        },
        evaluation: evaluation(),
        writes: writes.clone(),
    };
    let step = |plan, evidence| train::RunDetails {
        settings: Some([(Name::new("train.not_worse.margin"), Value::Int(-1))].into()),
        base: Some(base()),
        recipe: Some(recipe.into()),
        program: Some(id("a program")),
        order: Some(id("an order")),
        result: Some(id("result")),
        plan,
        evidence,
        ran_on: None,
    };
    let pinned = train::PinnedPlan {
        skill: version("a skill"),
        program: version("a program"),
        entry: file("scripts/train.py"),
        plan,
    };
    let holder = |kind, of| Holder { kind, id: id(of) };
    let attempts = vec![attempt(1, Some(250)), attempt(2, Some(1_000))];
    let receipt = train::RunReceipt {
        prepared_by: holder(HolderKind::Person, "an agent"),
        prepared_for: holder(HolderKind::Pack, "a pack"),
        act: id("an act"),
        place: place(),
        held_out_permille: 200,
        training: part("training"),
        held_out: part("held out"),
        exact_overlaps: 0,
        left_out: vec![(Name::new("train.sealed"), 1)],
        launch: step(Some(pinned), None),
        take: step(None, Some(evidence(attempts))),
    };
    let measure = |value| train::Measure {
        name: "accuracy".into(),
        value,
    };
    train::RunSeen {
        run: id(recipe),
        row: train::RunRow {
            seat: train::Seat::Question {
                question: "is it so".into(),
            },
            started_by: id("an agent"),
            made_at: Moment(1),
            training: part("training"),
            held_out: part("held out"),
            others_joined: vec!["another source".into()],
            runs_on: train::RunsOn::Outside {
                filler: Name::new("a-service"),
            },
            base: Some(base()),
            recipe: recipe.into(),
            spec: Some(id("a spec")),
            state: train::RunState::Scored { better: true },
            checkpoint: Some(id("result")),
            replaced: Some(vec!["another model".into()]),
            sets: vec![id("training"), id("held out")],
            probes: Some(evaluation()),
            writes,
            receipt: Some(receipt),
        },
        score: Some(train::Score {
            checkpoint: id("result"),
            held_out: hash("held out"),
            cases: 2,
            result: vec![measure(1.0)],
            replaced: vec![measure(0.5)],
            probes: 1,
            probes_matched: 1,
            passed: true,
            harness: "decision/paired@1".into(),
        }),
        files: vec![file("model.gguf")],
        tests,
        binding: Some(train::Binding {
            slot: SettingPlace::Project(id("a project")),
            role: "chat".into(),
            offer: "own/result".into(),
            previous: SeatSlotPrevious::Offers(vec![Value::Text("another model".into())]),
            revision: vec![id("a head")],
            swapped: Some(vec![id("the next head")]),
            undone: Some(vec![id("the last head")]),
        }),
    }
}

/// The tests of a run by their outcome, each as it is told when there is nothing in it but what it must hold.
fn outcomes() -> [train::TestOutcome; 4] {
    let version = train::Served::Incumbent;
    let loaded = train::LoadedHandle {
        handle: "reference".into(),
        gpu_bytes: 3 << 30,
        cache_pages: 1,
    };
    let no_room = train::TestFailure::InsufficientMemory {
        version,
        asked: 1,
        free: 2,
        budget: 3,
        used: 4,
        loaded: vec![loaded],
    };
    let word = Name::new("train.not_finite");
    [
        train::TestOutcome::Pending,
        train::TestOutcome::Failed(train::TestFailure::PinMismatch { version }),
        train::TestOutcome::Failed(no_room),
        train::TestOutcome::Failed(train::TestFailure::Other { word }),
    ]
}

#[test]
fn a_run_and_its_tests_are_spelt_as_the_training_pack_publishes_them() {
    let (order, key, workload) = (id("an order"), id("a key"), id("a workload"));
    let word = || Name::new("train.word");
    use train::RunState as S;
    let states = [
        S::Prepared,
        S::Ordered { order },
        S::SentOut { key },
        S::Returned,
        S::CustodyFailed { word: word() },
        S::Taken,
        S::Testing { order },
        S::Scored { better: true },
        S::Overlap,
        S::Binding,
        S::Bound,
        S::Unbound,
        S::Cancelled,
        S::Discarded,
        S::SentUnconfirmed { key },
        S::GivenUp { why: word() },
        S::Dispatching {
            key,
            workload: Some(workload),
        },
        S::KeptUnproved,
        S::Discarding,
        S::Ticketed {
            workload,
            lead: id("a lead"),
            request: id("a request"),
        },
        S::TestFailed { word: word() },
    ];
    let listed = states.iter().map(|state| train::RunOutcome {
        run: id(&format!("{state:?}")),
        state: state.clone(),
    });
    let theirs = train::Runs {
        runs: listed.collect(),
    };
    let runs: Runs = same_bytes(&theirs);
    let told = |run: &train::RunOutcome| run.run;
    assert!(
        runs.runs
            .iter()
            .map(|(run, _)| *run)
            .eq(theirs.runs.iter().map(told))
    );

    let whole = followed("a recipe", vec![tested("campaign", "plan", 5, "whole")]);
    let read: RunSeen = same_bytes(&whole);
    assert_eq!((read.run, read.recipe.as_str()), (whole.run, "a recipe"));
    assert_eq!(occupied_ms(&read), Some(1_250));
    let test = &read.tests[0];
    assert_eq!(
        (test.campaign, test.candidate, test.at),
        (id("campaign"), id("result"), Moment(5))
    );

    // The other word of each list that has one, and nothing where a field may hold nothing.
    let mut bare = whole;
    bare.binding = None;
    bare.row.seat = train::Seat::Role {
        role: "chat".into(),
    };
    bare.row.runs_on = train::RunsOn::Here;
    let receipt = bare.row.receipt.as_mut().expect("a receipt");
    receipt.take.evidence = None;
    let plan = &mut receipt.launch.plan.as_mut().expect("a plan").plan;
    plan.base = train::Base::Scratch;
    plan.destination = train::Destination::Here;
    bare.tests[0].test.pinned.plan.criterion.margin = train::Margin::Noise;
    if let train::TestOutcome::Scored(found) = &mut bare.tests[0].test.outcome {
        found.standing = train::Standing::FreshConfirmation;
    }
    for outcome in outcomes() {
        let mut other = bare.tests[0].clone();
        other.test.outcome = outcome;
        bare.tests.push(other);
    }
    let read: RunSeen = same_bytes(&bare);
    assert_eq!((read.tests.len(), occupied_ms(&read)), (5, None));
    let receipt = bare.row.receipt.as_mut().expect("a receipt");
    let plan = &mut receipt.launch.plan.as_mut().expect("a plan").plan;
    let filler = Name::new("a-service");
    plan.destination = train::Destination::Outside { filler };
    bare.row.runs_on = train::RunsOn::NotYet;
    let _: RunSeen = same_bytes(&bare);
    bare.row.receipt = None;
    let _: RunSeen = same_bytes(&bare);

    assert_eq!(
        [training_forms::LIST, training_forms::READ],
        [verbs::LIST, verbs::READ]
    );
    let (source, version) = (row("a case"), id("a version"));
    let theirs = assessment::occurrence(&source, version);
    assert_eq!(occurrence(&source, version), theirs);
}

/// What a run's take heard it ran on stands after the binding, as the training pack writes it: on a card with every
/// text read, and on no card with nothing read.
#[test]
fn what_a_run_ran_on_is_spelt_after_its_binding_as_the_training_pack_publishes_it() {
    let told = |text: &str| gpu::MachineText::Read(text.into());
    let on_a_card = gpu::RanOn {
        card: Some(gpu::GivenCard {
            id: "gpu0".into(),
            name: told("a card"),
            driver: told("580.95"),
        }),
        kernel: told("6.8.0"),
        tools: vec![("python3".into(), told("3.13.1"))],
    };
    let not_read = gpu::RanOn {
        card: None,
        kernel: gpu::MachineText::NotRead,
        tools: vec![("python3".into(), gpu::MachineText::NotRead)],
    };
    for ran_on in [on_a_card, not_read] {
        let mut run = followed("a recipe", Vec::new());
        let receipt = run.row.receipt.as_mut().expect("a receipt");
        receipt.take.ran_on = Some(ran_on);
        let _: RunSeen = same_bytes(&run);
    }
}

/// The record a campaign's tests hold for a version and a case, by the name [`tested`] gave it, with what it cost.
fn answer_in(
    runs: &[train::RunSeen],
    campaign: &str,
    recipe: &str,
    case: &str,
) -> Result<(Id, Option<u64>), Name> {
    let runs: Vec<RunSeen> = runs.iter().map(same_bytes).collect();
    measured(&runs, id(campaign), recipe, id(case)).map_err(|refusal| refusal.word)
}

#[test]
fn a_run_is_found_by_its_campaign_version_plan_and_case_and_the_first_test_of_it_stands() {
    let mut runs = vec![
        followed("fork", vec![tested("campaign", "plan", 9, "again")]),
        followed("parent", vec![tested("campaign", "plan", 5, "parent")]),
        followed(
            "fork",
            vec![
                tested("another", "plan", 1, "elsewhere"),
                tested("campaign", "plan", 7, "first"),
            ],
        ),
    ];
    let of = |record: &str| Ok((id(record), Some(1_250)));
    let not_measured = Err(words::NOT_MEASURED);
    let asked = [
        ("campaign", "fork", "a", of("first, result, a")),
        ("campaign", "parent", "b", of("parent, result, b")),
        ("another", "fork", "b", of("elsewhere, result, b")),
        ("another", "parent", "a", not_measured.clone()),
        ("campaign", "stranger", "a", not_measured.clone()),
        ("campaign", "fork", "z", not_measured.clone()),
    ];
    for (campaign, version, case, known) in asked {
        let told = answer_in(&runs, campaign, version, case);
        assert_eq!(told, known, "{campaign}, {version}, {case}");
    }
    // A run whose training part holds a held-out row measures nothing: the next test of the version stands.
    let cut = |run: &mut train::RunSeen| run.row.receipt.as_mut().unwrap().exact_overlaps = 1;
    cut(&mut runs[2]);
    let told = answer_in(&runs, "campaign", "fork", "a");
    assert_eq!(told, of("again, result, a"));
    assert_eq!(answer_in(&runs, "another", "fork", "a"), not_measured);
    // Two plans in one campaign asked the case in two ways: neither version has the one answer to it.
    let other = tested("campaign", "another plan", 11, "other");
    runs.push(followed("fork", vec![other]));
    for version in ["fork", "parent"] {
        let told = answer_in(&runs, "campaign", version, "a");
        assert_eq!(told, Err(words::SEVERAL_PLANS));
    }
}

#[test]
fn a_cost_is_that_of_every_attempt_and_none_while_one_of_them_is_not_told() {
    let cost = |attempts| {
        let mut run = followed("fork", Vec::new());
        let receipt = run.row.receipt.as_mut().expect("a receipt");
        receipt.take.evidence = Some(evidence(attempts));
        occupied_ms(&same_bytes(&run))
    };
    assert_eq!(
        cost(vec![attempt(1, Some(3)), attempt(2, Some(4))]),
        Some(7)
    );
    assert_eq!(cost(vec![attempt(1, Some(3)), attempt(2, None)]), None);
    assert_eq!(cost(Vec::new()), None);
    assert_eq!([0, 3_600_000].map(cheapness), [1_000_000, 500_000]);
}

proptest! {
    #[test]
    fn a_dearer_run_never_stands_higher_on_the_scale(one: u64, other: u64) {
        let (cheap, dear) = (one.min(other), one.max(other));
        prop_assert!(cheapness(cheap) >= cheapness(dear));
        prop_assert!(cheapness(cheap) <= 1_000_000);
    }
}

/// The version `n`, forked from `parent`, whose content hash is 32 times its number.
fn version(n: u8, parent: Option<u8>, tier: Option<bool>) -> Version {
    let of = |n: u8| id(&format!("version {n}"));
    let who = id("a writer");
    let stamp = Stamp {
        who,
        when: Moment(1),
        basis: who,
        machine: who,
    };
    let row = Row::new(kinds::SKILL, place(), stamp, Vec::new());
    let state = StateRow {
        state: SkillState::Candidate,
        since: Moment(1),
        by: who,
        earlier: None,
        before: None,
        hits: 0,
        gone_seen: 0,
        replaced_by: None,
    };
    let meta = Meta {
        version: n.to_string(),
        description: String::new(),
        hash: hex(&[n; 32]),
        intent: None,
        goal_key: None,
        goal_revision: None,
        continues: None,
        parent: parent.map(|parent| hex(&of(parent).to_stored())),
        role: Role::Knowledge,
        needs: Needs::default(),
        origin: Origin::Written,
        protected: tier,
        call: None,
        fit: String::new(),
        also: None,
    };
    Version {
        id: of(n),
        row: row.clone(),
        name: n.to_string(),
        meta,
        state_row: row,
        state,
        stored: SkillState::Candidate,
        tier,
    }
}

#[test]
fn a_candidate_is_a_fork_in_the_line_of_the_campaigns_skill_made_from_the_parent_it_names() {
    let key = |n: u8| skill_key(version(n, None, None).id);
    let versions = [
        version(1, None, None),
        version(2, Some(1), None),
        version(3, Some(2), None),
        version(4, None, None),
        version(5, Some(1), Some(true)),
        version(6, Some(5), None),
    ];
    let makes = |thing: u8, parents: &[u8], change: Option<u8>| {
        let make = MakeRequest {
            campaign: id("campaign"),
            thing: key(thing),
            parents: parents.iter().map(|n| [*n; 32]).collect(),
            change: change.map(key),
        };
        linked(&versions, &make).map_err(|refusal| refusal.word)
    };
    assert_eq!(makes(1, &[1], Some(2)), Ok(([2; 32], key(2))));
    assert_eq!(makes(1, &[2], Some(3)), Ok(([3; 32], key(3))));
    // A weave of two parents: the fork was made from one of them.
    assert_eq!(makes(1, &[1, 2], Some(3)), Ok(([3; 32], key(3))));
    // No change, the thing itself, and a fork of another parent than the one named.
    assert_eq!(makes(1, &[1], None), Err(words::NOT_A_FORK));
    assert_eq!(makes(1, &[1], Some(1)), Err(words::NOT_A_FORK));
    assert_eq!(makes(1, &[1], Some(3)), Err(words::NOT_A_FORK));
    // Another skill's version, a version that is not there, and one that stands above the thing.
    assert_eq!(makes(1, &[4], Some(4)), Err(words::NO_SUCH_SKILL));
    assert_eq!(makes(1, &[1], Some(9)), Err(words::NO_SUCH_SKILL));
    assert_eq!(makes(2, &[1], Some(1)), Err(words::NO_SUCH_SKILL));
    // The mark of a person keeps a skill out, as the thing and as the change.
    assert_eq!(makes(1, &[1], Some(5)), Err(words::PROTECTED));
    assert_eq!(makes(5, &[5], Some(6)), Err(words::PROTECTED));
    let known = |thing, n| one_of(&versions, &key(thing), by_hash([n; 32])).is_ok();
    assert_eq!([known(1, 1), known(1, 3), known(1, 4)], [true, true, false]);
}

#[test]
fn two_versions_compare_equal_when_only_their_name_and_version_label_differ() {
    let needs = CapabilitySurface::default();
    let parent = "---\nname: decide\ndescription: Decides.\nversion: 1.0.0\n---\nTrain it.\n";
    let fork = fork_instruction_text(parent, "decide-again", "2.0.0", &needs).expect("it reads");
    let program = |bytes: &str| FilePart {
        path: "scripts/train.py".into(),
        bytes: bytes.into(),
    };
    let bytes = |text: &str, file| comparable(text, vec![file], &needs).expect("it reads");
    let of_the_parent = bytes(parent, program("rate = 1"));
    assert_eq!(bytes(&fork, program("rate = 1")), of_the_parent);
    assert_ne!(bytes(&fork, program("rate = 2")), of_the_parent);
    let changed = fork.replace("Train it.", "Train it twice.");
    assert_ne!(bytes(&changed, program("rate = 1")), of_the_parent);
}

#[test]
fn up7_fix_hold_one_of_tolerates_erased_pre_root_and_skips_unrelated_missing_candidate() {
    let of = |n: u8| id(&format!("version {n}"));
    let key = |n: u8| skill_key(of(n));
    let make_v2 = || {
        let mut v = version(2, None, None);
        v.meta.continues = Some(of(1));
        v
    };
    let make_v3 = || {
        let mut v = version(3, None, None);
        v.meta.continues = Some(of(2));
        v
    };

    // (a) v1 is missing, v2 continues v1 (root), v3 continues v2 -> linked and one_of succeed.
    let chain_only = [make_v2(), make_v3()];
    let root_found = one_of(&chain_only, &key(2), by_hash([2; 32]))
        .expect("root succeeds even when pre-root v1 is erased");
    assert_eq!(root_found.id, of(2));
    let v3_found = one_of(&chain_only, &key(2), by_hash([3; 32]))
        .expect("descendant succeeds even when pre-root v1 is erased");
    assert_eq!(v3_found.id, of(3));
    let make_v3_req = MakeRequest {
        campaign: id("campaign"),
        thing: key(2),
        parents: vec![[2; 32]],
        change: Some(key(3)),
    };
    assert_eq!(
        linked(&chain_only, &make_v3_req).map_err(|r| r.word),
        Ok(([3; 32], key(3)))
    );

    // (b) An unrelated candidate with the same hash and a missing parent placed BEFORE v3 is skipped.
    let mut unrelated = version(10, Some(99), None);
    unrelated.meta.hash = hex(&[3; 32]);
    let prot = version(20, None, Some(true));
    let mut merged = version(21, Some(2), None);
    merged.meta.also = Some(hex(&of(20).to_stored()));
    let grandchild = version(22, Some(21), None);

    let versions = [unrelated, make_v2(), make_v3(), prot, merged, grandchild];
    let picked = one_of(&versions, &key(2), by_hash([3; 32]))
        .expect("unrelated candidate with missing parent must be skipped");
    assert_eq!(picked.id, of(3));
    assert_eq!(
        linked(&versions, &make_v3_req).map_err(|r| r.word),
        Ok(([3; 32], key(3)))
    );

    // (c) A visible ancestor via `also` marked protected is still refused with PROTECTED.
    let err_merge = one_of(&versions, &key(2), by_hash([21; 32]))
        .err()
        .expect("merge with protected also ancestor must be refused");
    assert_eq!(err_merge.word, words::PROTECTED);
    let make_merge_req = MakeRequest {
        campaign: id("campaign"),
        thing: key(2),
        parents: vec![[2; 32]],
        change: Some(key(21)),
    };
    assert_eq!(
        linked(&versions, &make_merge_req).map_err(|r| r.word),
        Err(words::PROTECTED)
    );
    let err_grandchild = one_of(&versions, &key(2), by_hash([22; 32]))
        .err()
        .expect("descendant of merge with protected also ancestor must be refused");
    assert_eq!(err_grandchild.word, words::PROTECTED);
}
