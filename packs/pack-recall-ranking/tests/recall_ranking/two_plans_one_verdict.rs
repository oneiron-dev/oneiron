use crate::set_up::*;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::types::CallAnswer;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, Value as Set};
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::{self as xp, AxisKind, VerdictWord};
use pack_experiment_loop::{keys as loop_keys, verbs as loop_verbs};
use pack_recall_ranking::forms::{
    ArmRows, AskArgs, Clock, QuestionKept, QuestionPutArgs, TimeWindow, VersionNamed, axes,
};
use pack_recall_ranking::plan::Plan;
use pack_recall_ranking::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::linking_pack::{WALK, link, linking, node};
use proofs_host::openings::overlaid;
use proofs_host::{Build, LetIn, Reach, Vault, decode, done, refused};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const TOPICS: [&str; 12] = [
    "heron", "otter", "badger", "marten", "plover", "curlew", "lapwing", "weasel", "siskin",
    "linnet", "dipper", "wagtail",
];

fn opened_for_campaigns() -> Vault {
    let (links, their_body) = linking();
    let finds_nothing = overlaid(&links, their_body, |_, verb, _, _, _, _| {
        (*verb == WALK).then(|| {
            let none = ArmRows {
                rows: Vec::new(),
                stopped_at_limit: false,
            };
            Ok(Answer {
                output: postcard::to_allocvec(&none).expect("plain data"),
                ..Answer::default()
            })
        })
    });
    let packs = [
        declaration(),
        pack_experiment_loop::declaration(),
        pack_tasks::declaration(),
        proofs_test_client::declaration(),
        pack_code_mode::declaration(),
        links.clone(),
    ];
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(links, finds_nothing);
    let mut vault = program_vault(build, &packs);
    vault.never_ask_for_reversible_work();
    vault
}

fn by_words() -> Value {
    json!({ "read": "recall.arm.words" })
}

fn cut(rows: Value) -> Value {
    json!({ "Fixed": { "operations": [{ "Cut": { "rows": rows } }], "next": "Return" } })
}

fn plan(name: &str, legs: Value, process: Value) -> Plan {
    let rounds = json!([{ "gather": legs, "process": process }]);
    let plan = json!({ "name": name, "rounds": rounds });
    serde_json::from_value(plan).expect("a plan reads")
}

#[track_caller]
fn save(vault: &mut Vault, of: Option<Id>, plan: Plan) -> VersionNamed {
    save_plan(vault, None, of, plan, home())
}

#[track_caller]
fn keep(vault: &mut Vault, question: &str, rows: &[RowKey], at: Place) -> RowKey {
    let args = QuestionPutArgs {
        question: question.into(),
        rows: rows.to_vec(),
    };
    let kept: QuestionKept = vault.owner_at(verbs::QUESTION_PUT, &args, at);
    kept.question
}

fn linked(vault: &mut Vault, topic: &str) -> [RowKey; 2] {
    let holds_it = node(vault, topic, &format!("{topic} seen"), home());
    let by_it = node(vault, &format!("by the {topic}"), "mill pond", home());
    link(vault, &holds_it, &by_it, home());
    [holds_it, by_it]
}

fn cases(vault: &mut Vault, thing: &RowKey, purpose: xp::CasePurpose, questions: &[RowKey]) -> Id {
    let case = |question: &RowKey| xp::CaseDraft {
        source: question.clone(),
        family: Id::of(Purpose::new("recall.two_plans_test"), &[&question.key]),
        label: None,
    };
    let args = xp::AuthorArgs {
        thing: thing.clone(),
        purpose,
        cases: questions.iter().map(case).collect(),
    };
    let xp::CohortState { cohort, .. } = vault.owner(loop_verbs::CASES_AUTHOR, &args, home());
    if purpose == xp::CasePurpose::HeldOut {
        let sealed = xp::CohortRef { cohort };
        let answer = vault.owner_answer(loop_verbs::CASES_SEAL, &sealed, home());
        vault.done_or_confirmed(answer, &loop_verbs::CASES_SEAL);
    }
    cohort
}

struct Bed {
    vault: Vault,
    first: VersionNamed,
    second: VersionNamed,
    goal: RowKey,
    wren: LetIn,
    sealed: Id,
    open: Id,
    of_open: [RowKey; 3],
}

impl Bed {
    fn new() -> Bed {
        let mut vault = opened_for_campaigns();
        vault.machine.at(TODAY - 30 * DAY);
        let mut twelve = Vec::new();
        for (n, topic) in TOPICS.iter().enumerate() {
            let answer = linked(&mut vault, topic)[n % 2].clone();
            let question = format!("where was the {topic}");
            twelve.push(keep(&mut vault, &question, &[answer], home()));
        }
        let [holds_it, by_it] = linked(&mut vault, "kestrel");
        let alone = node(&mut vault, "alone", "ledger", home());
        let of_open = [holds_it, by_it, alone];
        let one = keep(&mut vault, "where was the kestrel", &of_open, home());

        vault.machine.at(TODAY);
        let words = plan("words alone", json!([by_words()]), cut(json!(3)));
        let first = save(&mut vault, None, words);
        let walk = json!({ "read": "recall.arm.walk" });
        let links = plan("links too", json!([by_words(), walk]), cut(json!(3)));
        let second = save(&mut vault, Some(first.plan), links);

        vault.put_setting(loop_keys::CONFIRM_MIN_FAMILIES, Set::Int(2));
        // The twelve are served to one candidate, and then to the other.
        vault.put_setting(loop_keys::COHORT_RETIRE_AFTER, Set::Int(2));
        let sealed = cases(&mut vault, &first.row, xp::CasePurpose::HeldOut, &twelve);
        let open = cases(&mut vault, &first.row, xp::CasePurpose::Development, &[one]);
        let text = "a question finds its rows".to_owned();
        let note = proofs_test_client::forms::PutArgs { text };
        let note: proofs_test_client::forms::PutOutput =
            vault.owner(proofs_test_client::verbs::PUT, &note, home());
        let wren = vault.let_in("Wren", Some(home()));
        let holder = Holder::person(wren.person);
        let may = [loop_verbs::FORK, powers::READ];
        vault.give(holder, None, &may, Reach::Vault);
        Bed {
            vault,
            first,
            second,
            goal: record_key(RecordId(note.note)),
            wren,
            sealed,
            open,
            of_open,
        }
    }

    fn campaign(&mut self, incumbent: &VersionNamed, axes: &[(&str, AxisKind)]) -> Id {
        let of_the_runs = |(name, kind): &(&str, AxisKind)| xp::GoalAxis {
            name: (*name).into(),
            kind: *kind,
            from: xp::AxisFrom::Run,
        };
        let open = xp::OpenArgs {
            target: xp::Target {
                filler: PACK,
                thing: self.first.row.clone(),
            },
            goal: self.goal.clone(),
            goal_revision: 1,
            axes: axes.iter().map(of_the_runs).collect(),
            incumbent: incumbent.hash,
            scorer: xp::Scorer::Digest,
            axis_filler: None,
            replaces: None,
        };
        let open: xp::CampaignState = self.vault.owner(loop_verbs::OPEN, &open, home());
        open.campaign
    }

    fn against(&mut self, incumbent: &VersionNamed, other: &VersionNamed) -> xp::CandidateRef {
        let campaign = self.campaign(incumbent, &[(axes::FOUND, AxisKind::Primary)]);
        self.fork(campaign, incumbent, other)
    }

    fn fork(
        &mut self,
        campaign: Id,
        incumbent: &VersionNamed,
        other: &VersionNamed,
    ) -> xp::CandidateRef {
        let fork = xp::ForkArgs {
            campaign,
            parent: incumbent.hash,
            change: Some(other.row.clone()),
        };
        let wren = Some(self.wren.key);
        let made: xp::CandidateState = self.vault.done_by(wren, loop_verbs::FORK, &fork, home());
        made.candidate
    }

    fn tried(&mut self, candidate: xp::CandidateRef, cohort: Id) -> CallAnswer {
        let args = xp::ScoreArgs { candidate, cohort };
        self.vault.owner_answer(loop_verbs::MEASURE, &args, home())
    }

    #[track_caller]
    fn measured(&mut self, candidate: xp::CandidateRef, cohort: Id) -> Vec<xp::AxisMeasured> {
        let answer = self.tried(candidate, cohort);
        decode::<xp::Measured>(&done(answer, &loop_verbs::MEASURE).0).axes
    }

    fn judged(&mut self, candidate: xp::CandidateRef) -> CallAnswer {
        let _: xp::CandidateState = self.vault.owner(loop_verbs::READY, &candidate, home());
        let cohort = self.sealed;
        let args = xp::ScoreArgs { candidate, cohort };
        let _: xp::Exposed = self.vault.owner(loop_verbs::EXPOSE, &args, home());
        self.vault.owner_answer(loop_verbs::CONFIRM, &args, home())
    }

    fn verdicts(&mut self, candidate: xp::CandidateRef) -> Vec<xp::VerdictShown> {
        let of = xp::VerdictAsk::OfCandidate(candidate);
        let shown: xp::Verdicts = self.vault.owner(loop_verbs::VERDICT_GET, &of, home());
        shown.verdicts
    }
}

fn found([before, after]: [u32; 2]) -> xp::AxisMeasured {
    xp::AxisMeasured {
        name: axes::FOUND.into(),
        kind: AxisKind::Primary,
        before,
        after,
    }
}

#[test]
fn both_versions_answer_the_same_sealed_questions_and_one_verdict_says_which_is_better() {
    let mut bed = Bed::new();
    let (first, second) = (bed.first.clone(), bed.second.clone());
    let better = (
        VerdictWord::Better,
        [333_333, 666_666],
        [500_000, 1_000_000],
    );
    let not = (
        VerdictWord::NotBetter,
        [666_666, 333_333],
        [1_000_000, 500_000],
    );
    for (incumbent, other, (word, of_one, of_twelve)) in
        [(&first, &second, better), (&second, &first, not)]
    {
        let candidate = bed.against(incumbent, other);
        assert_eq!(bed.measured(candidate, bed.open), [found(of_one)]);
        done(bed.judged(candidate), &loop_verbs::CONFIRM);
        let verdicts = bed.verdicts(candidate);
        let [verdict] = verdicts.as_slice() else {
            panic!("one verdict: {verdicts:?}")
        };
        let said = (verdict.word, verdict.incumbent, verdict.candidate);
        assert_eq!(said, (word, incumbent.hash, other.hash));
        assert_eq!(verdict.axes, [found(of_twelve)]);
        assert_eq!((verdict.scored, verdict.families), (12, 12));
    }
}

#[test]
fn a_verdict_puts_nothing_in_use_and_the_act_that_names_the_better_version_does() {
    let mut bed = Bed::new();
    let (first, second) = (bed.first.clone(), bed.second.clone());
    let named = |version: &VersionNamed| {
        let exactly = format!("{}/{}", version.plan.to_hex(), version.version.to_hex());
        Set::Map([("medium".to_owned(), Set::Text(exactly))].into())
    };
    // Its answer hangs on a link.
    let otter = AskArgs {
        effort: Some("medium".into()),
        ..light("where was the otter")
    };
    let answered = |bed: &mut Bed| {
        let reply = ask(&mut bed.vault, &otter);
        (reply.plan_version, reply.rows.len())
    };
    bed.vault.put_setting(keys::EFFORT_PLANS, named(&first));
    assert_eq!(answered(&mut bed), (Some(first.version), 1));

    let candidate = bed.against(&first, &second);
    bed.measured(candidate, bed.open);
    let (verdict, _) = done(bed.judged(candidate), &loop_verbs::CONFIRM);
    let verdict: xp::Confirmed = decode(&verdict);
    assert_eq!(verdict.word, VerdictWord::Better);
    assert_eq!(answered(&mut bed), (Some(first.version), 1));

    bed.vault.put_setting(keys::EFFORT_PLANS, named(&second));
    assert_eq!(answered(&mut bed), (Some(second.version), 2));
}

#[test]
fn a_version_whose_program_fails_on_one_question_has_no_verdict() {
    let mut bed = Bed::new();
    let first = bed.first.clone();
    let code = "const { question } = JSON.parse(input);
        if (question.includes('wagtail') || input.includes('ledger')) throw new Error('no');
        finish(JSON.stringify({ operations: [{ Cut: { rows: 3 } }], next: 'Return' }));";
    let program = json!({ "Program": { "code": code } });
    let program = plan("by a program", json!([by_words()]), program);
    let third = save(&mut bed.vault, Some(first.plan), program);
    let goal = [
        (axes::FOUND, AxisKind::Primary),
        (axes::SPEED, AxisKind::Cost),
    ];
    let campaign = bed.campaign(&first, &goal);
    let candidate = bed.fork(campaign, &first, &third);
    let measured = bed.measured(candidate, bed.open);
    let [of_rows, of_time] = measured.as_slice() else {
        panic!("both axes: {measured:?}")
    };
    assert_eq!(of_rows, &found([333_333, 333_333]));
    assert_eq!(of_time.name, axes::SPEED);
    for speed in [of_time.before, of_time.after] {
        assert!((1..=1_000_000).contains(&speed), "{of_time:?}");
    }

    let refusal = refused(bed.judged(candidate));
    assert_eq!(refusal.word, words::STEP_NOT_RUN);
    for said in ["\"process\"", "host.code_guest_trapped"] {
        assert!(refusal.why.contains(said), "{refusal:?}");
    }
    assert_eq!(bed.verdicts(candidate), []);
}

#[test]
fn a_leg_of_another_packs_read_is_measured_once_the_owner_gave_that_read() {
    let mut bed = Bed::new();
    let first = bed.first.clone();
    let their_read = json!({ "read": WALK, "named": "theirs" });
    let legs = json!([by_words(), their_read]);
    let third = save(
        &mut bed.vault,
        Some(first.plan),
        plan("theirs too", legs, cut(json!(3))),
    );
    let candidate = bed.against(&first, &third);
    let refusal = refused(bed.tried(candidate, bed.open));
    assert_eq!(refusal.word, words::STEP_NOT_RUN);
    for said in ["\"theirs\"", WALK.as_str(), "grant.missing_power"] {
        assert!(refusal.why.contains(said), "{refusal:?}");
    }

    for pack in [pack_experiment_loop::PACK, PACK] {
        bed.vault
            .give(pack_holder(&pack), None, &[WALK], Reach::Vault);
    }
    assert_eq!(
        bed.measured(candidate, bed.open),
        [found([333_333, 333_333])]
    );
}

#[test]
fn only_a_saved_version_of_the_plan_becomes_a_candidate() {
    let mut bed = Bed::new();
    let first = bed.first.clone();
    let another = plan("another", json!([by_words()]), cut(json!(1)));
    let another = save(&mut bed.vault, None, another);
    let campaign = bed.campaign(&first, &[(axes::FOUND, AxisKind::Primary)]);
    for change in [None, Some(another.row), Some(bed.goal.clone())] {
        let parent = first.hash;
        let fork = xp::ForkArgs {
            campaign,
            parent,
            change,
        };
        let answer = bed.vault.owner_answer(loop_verbs::FORK, &fork, home());
        assert_eq!(refused(answer).word, words::NO_SUCH_PLAN);
    }
}

#[test]
fn a_question_kept_in_a_project_is_asked_under_the_settings_in_force_there() {
    let mut bed = Bed::new();
    let here = bed.vault.start_project("orchard", home().world);
    let answers = [("r1", "a nuthatch by the gate"), ("r2", "a nuthatch seen")]
        .map(|(origin, text)| record_at(&mut bed.vault, origin, text, here));
    let question = keep(&mut bed.vault, "nuthatch", &answers, here);
    let Axis::One(project) = here.project else {
        panic!("a project's place names it")
    };
    let one_row = SlotValue {
        key: keys::ROWS_DEFAULT,
        place: SettingPlace::Project(project),
        value: Set::Int(1),
    };
    let set = bed.vault.owner_answer(SET, &one_row, here);
    bed.vault.done_or_confirmed(set, &SET);

    let first = bed.first.clone();
    let as_many = plan("as many as set", json!([by_words()]), cut(Value::Null));
    let third = save(&mut bed.vault, Some(first.plan), as_many);
    let development = xp::CasePurpose::Development;
    let cohort = cases(&mut bed.vault, &first.row, development, &[question]);
    let candidate = bed.against(&first, &third);
    let measured = bed.measured(candidate, cohort);
    assert_eq!(measured, [found([1_000_000, 500_000])]);
}

#[test]
fn a_kept_question_and_what_was_served_for_it_are_served_by_no_ask_and_go_with_a_row_of_it() {
    let mut bed = Bed::new();
    let (first, second) = (bed.first.clone(), bed.second.clone());
    let candidate = bed.against(&first, &second);
    let ours = [kinds::QUESTION, kinds::QUESTION_ANSWER];
    let window = Some(TimeWindow {
        from_ms: Some(TODAY - 31 * DAY),
        until_ms: Some(TODAY + DAY),
        clock: Clock::Learned,
    });
    let kestrel = || AskArgs {
        rows: Some(100),
        ..light("where was the kestrel")
    };
    let asks = [
        kestrel(),
        AskArgs {
            window,
            ..kestrel()
        },
        AskArgs {
            kinds: ours.to_vec(),
            ..kestrel()
        },
    ];
    let served = |bed: &mut Bed| {
        let replies = asks.each_ref().map(|args| ask(&mut bed.vault, args));
        replies.map(|reply| {
            let rows = reply.rows.into_iter();
            rows.map(|row| (row.key, row.kind)).collect::<Vec<_>>()
        })
    };
    let before = served(&mut bed);
    bed.measured(candidate, bed.open);
    assert_eq!(served(&mut bed), before);
    let [_, in_the_window, of_our_kinds] = &before;
    assert!(in_the_window.len() > 13, "every row there is: {before:?}");
    assert!(of_our_kinds.is_empty(), "{of_our_kinds:?}");
    let served_ours = |(_, kind): &(RowKey, _)| ours.contains(kind);
    assert!(!before.iter().flatten().any(served_ours), "{before:?}");

    let kept = |bed: &mut Bed| {
        let rows = bed.vault.rows_and_reopen();
        ours.each_ref().map(|kind| {
            let of_kind = rows.iter().filter(|(_, row)| row.kind == *kind);
            let texts = of_kind.map(|(_, row)| row.read::<RecordBody>().expect("a record").text);
            texts.collect::<BTreeSet<_>>()
        })
    };
    // An answer is the keys of the rows its version served, best first, one a line.
    let of_open = bed.of_open.clone();
    let [holds_it, by_it, _] = of_open.each_ref().map(|key| {
        let hex = hex::encode(&key.key);
        format!("{}/{hex}", key.table)
    });
    let both = format!("{holds_it}\n{by_it}");
    let [questions, answers] = kept(&mut bed);
    assert_eq!(answers, BTreeSet::from([holds_it, both]));
    assert_eq!(questions.len(), 13);
    bed.vault.erase(&of_open[2], home());
    let [left, answers] = kept(&mut bed);
    let gone: Vec<_> = questions.difference(&left).collect();
    assert_eq!(gone, ["where was the kestrel"]);
    assert_eq!(answers, BTreeSet::new());
}

#[test]
fn a_question_is_kept_with_rows_its_writer_is_given_and_with_no_other() {
    let mut vault = opened();
    let member = vault.let_in("reader", Some(home()));
    let [here, away] = [("r1", home()), ("r2", elsewhere())]
        .map(|(origin, at)| record_at(&mut vault, origin, "a heron by the weir", at));
    let mut put = |question: &str, rows: &[&RowKey]| {
        let args = QuestionPutArgs {
            question: question.into(),
            rows: rows.iter().copied().cloned().collect(),
        };
        vault.call_at(Some(member), verbs::QUESTION_PUT, &args, home())
    };
    done(put("heron", &[&here]), &verbs::QUESTION_PUT);
    for answer in [
        put("heron", &[&here, &away]),
        put("heron", &[]),
        put(" ", &[&here]),
    ] {
        assert_eq!(refused(answer).word, words::INPUT_REFUSED);
    }
}
