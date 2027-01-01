//! Run cuts follow real work through retries, reopening, and nested calls.

use super::runs::{Forward, Run, Verbs, carries, read, refusal};
use core_gate::core_body::part_b::grant;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::{GrantId, GrantState, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::{AgentRun, NextMove, WorkTry};
use core_pack_api::carry::RunCut;
use core_pack_api::decls::grant::{Holder, powers, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CoreCalls, Declaration, EffectDecl, InnerCall,
    PortAnswer, PortCall, PortDecl, PortOperation, VerbDecl, VerbPattern, Version,
};
use core_people::PersonId;
use proofs_host::openings::at;
use proofs_host::{LetIn, Vault, decode, done};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

const BRIDGE_PACK: Name = Name::new("cutbridge");
const BRIDGE_START: Name = Name::new("cutbridge.start");
const BRIDGE_HELD_START: Name = Name::new("cutbridge.held_start");
const BRIDGE_LOOKALIKE: Name = Name::new("cutbridge.lookalike");
const BRIDGE_STEP: Name = Name::new("cutbridge.step");
const BRIDGE_EFF: Name = Name::new("cutbridge.work");
const BRIDGE_NOTE_KIND: Name = Name::new("cutbridge.note");

const TARGET_PACK: Name = Name::new("cuttarget");
const TARGET_ITEM_KIND: Name = Name::new("cuttarget.item");
const TARGET_WRITE_OK: Name = Name::new("cuttarget.write_ok");
const TARGET_WRITE_BLOCKED: Name = Name::new("cuttarget.write_blocked");
const TARGET_WRITE_NO_GRANT: Name = Name::new("cuttarget.write_no_grant");
const TARGET_READ_ITEMS: Name = Name::new("cuttarget.read_items");
const TARGET_NESTED_OK: Name = Name::new("cuttarget.nested_ok");
const TARGET_NESTED_BLOCKED: Name = Name::new("cuttarget.nested_blocked");
const TARGET_CHILD_WORK: Name = Name::new("cuttarget.child_work");
const TARGET_ARM_JOB: Name = Name::new("cuttarget.arm_job");
const TARGET_PORT: Name = Name::new("cuttarget.port");
const TARGET_PORT_OP: Name = Name::new("cuttarget.port.op");
const TARGET_EFF: Name = Name::new("cuttarget.write");

const FILLER_PACK: Name = Name::new("cutfiller");
const FILLER_FILL: Name = Name::new("cutfiller.do_fill");
const FILLER_EFF: Name = Name::new("cutfiller.fill");

const GATE_RUN_NARROWED: Name = Name::new("gate.run_narrowed");
const GATE_CARRY_TARGET_REFUSED: Name = Name::new("gate.carry_target_refused");
const GATE_CARRY_ANSWER_NOT_KEPT: Name = Name::new("gate.carry_answer_not_kept");
const GATE_TARGET_REFUSED_WHY: &str =
    "the target refused the forward; its word stands on the caller's receipt";
const GATE_RUN_NARROWED_WHY: &str = "this act is outside the narrowed run";
const GRANT_MISSING_POWER: Name = Name::new("grant.missing_power");

fn item_key(tag: &str) -> RowKey {
    RowKey::new(TARGET_ITEM_KIND, tag.as_bytes().to_vec())
}

fn bridge_note_key(tag: &str) -> RowKey {
    RowKey::new(BRIDGE_NOTE_KIND, tag.as_bytes().to_vec())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StepPlan {
    tag: String,
    try_again_first: bool,
    verb: String,
    args: Vec<u8>,
    place: Option<Place>,
    narrow_place: Option<Place>,
    enqueue_key: String,
    #[serde(default)]
    second_forward: bool,
    #[serde(default)]
    write_note_after_forward: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WriteArgs {
    key: String,
    value: String,
    /// Optional explicit place stamped on the written Draft (to test overwrite-old-row checks).
    draft_place: Option<Place>,
    call_nested_ok: bool,
    call_nested_blocked: bool,
    call_fill: bool,
    enqueue_child: Option<String>,
    try_arm_job: bool,
    #[serde(default)]
    refuse_run_narrowed: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ItemRow {
    tag: String,
    value: String,
}

impl WriteArgs {
    fn new(key: &str, value: &str) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            ..Self::default()
        }
    }
}

impl StepPlan {
    fn new(tag: &str, verb: Name, args: &impl Serialize, place: Place) -> Self {
        Self {
            tag: tag.into(),
            enqueue_key: format!("{tag}-w"),
            verb: verb.as_str().into(),
            args: postcard::to_allocvec(args).expect("step arguments"),
            place: Some(place),
            ..Self::default()
        }
    }

    fn retry(mut self) -> Self {
        self.try_again_first = true;
        self
    }
}

#[derive(Default)]
struct Log {
    steps: BTreeMap<String, BTreeMap<u32, Option<AgentRun>>>,
    targets: BTreeMap<String, Option<AgentRun>>,
    forwards: BTreeMap<String, Forward>,
    nested: BTreeMap<String, BTreeMap<Name, InnerCall>>,
    fills: BTreeMap<String, PortAnswer>,
    filler_runs: Vec<Option<AgentRun>>,
    children: BTreeMap<String, Child>,
}

struct Child {
    run: Option<AgentRun>,
    items: Vec<String>,
    nested: InnerCall,
}

fn bridge_decl() -> Declaration {
    let v = Verbs {
        form: Name::new("cutbridge.form"),
        effect: BRIDGE_EFF,
    };
    let mut d = v.pack(
        BRIDGE_PACK,
        BRIDGE_NOTE_KIND,
        BRIDGE_STEP,
        vec![
            v.entry(BRIDGE_START),
            v.send(BRIDGE_HELD_START),
            v.entry(BRIDGE_LOOKALIKE),
            v.worker(BRIDGE_STEP),
        ],
    );
    d.carries = carries(
        [BRIDGE_START, BRIDGE_HELD_START],
        vec![VerbPattern::Under(TARGET_PACK)],
    );
    d
}

fn bridge(
    log: &Mutex<Log>,
    name: &Name,
    cx: &ActContext,
    _: &dyn View,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let frame: ActInput = read(input, "bad bridge frame")?;
    if *name == BRIDGE_START || *name == BRIDGE_HELD_START || *name == BRIDGE_LOOKALIKE {
        let plan: StepPlan = read(&frame.args, "bad plan")?;
        if plan.enqueue_key.is_empty() {
            return Ok(Answer::default());
        }
        return Ok(Answer::default().enqueuing(
            BRIDGE_STEP,
            plan.enqueue_key.as_bytes(),
            frame.args,
        ));
    }
    if *name != BRIDGE_STEP {
        return Err(Refusal::new(
            core_pack_api::words::INPUT_FRAME,
            "unknown bridge verb",
        ));
    }

    let attempt = WorkTry::read(input)?;
    let plan: StepPlan = read(&attempt.bytes, "bad step plan")?;
    log.lock()
        .expect("log")
        .steps
        .entry(plan.tag.clone())
        .or_default()
        .insert(attempt.number, core.agent_run());
    if plan.try_again_first && attempt.left.is_none() {
        return Ok(Answer::default().then(NextMove::TryAgainAfter {
            after_ms: 50,
            left: b"second-try".to_vec(),
        }));
    }
    let frame = ActInput {
        place: plan.place,
        args: plan.args,
        ..ActInput::default()
    };
    let result = Forward::run(
        core,
        &plan.verb,
        frame,
        plan.narrow_place,
        plan.second_forward,
    );
    log.lock().expect("log").forwards.insert(plan.tag, result);

    let mut answer = Answer::default();
    if let Some(tag) = plan.write_note_after_forward {
        let key = bridge_note_key(&tag);
        let note = ItemRow {
            tag,
            value: "leaked".into(),
        };
        answer.batch = Batch::new().put(Draft::of(key, BRIDGE_NOTE_KIND, cx.place, &note));
    }
    Ok(answer)
}

fn target_decl() -> Declaration {
    let v = Verbs {
        form: Name::new("cuttarget.form"),
        effect: TARGET_EFF,
    };
    let mut d = v.pack(
        TARGET_PACK,
        TARGET_ITEM_KIND,
        TARGET_CHILD_WORK,
        vec![
            v.write(TARGET_WRITE_OK)
                .calling(TARGET_PORT, TARGET_PORT_OP),
            v.write(TARGET_WRITE_BLOCKED),
            v.write(TARGET_WRITE_NO_GRANT),
            v.read(TARGET_READ_ITEMS),
            v.write(TARGET_NESTED_OK),
            v.write(TARGET_NESTED_BLOCKED),
            v.worker(TARGET_CHILD_WORK),
            v.entry(TARGET_ARM_JOB),
        ],
    );
    let operation = PortOperation::new(
        TARGET_PORT_OP,
        core_pack_api::Reach::Inside,
        v.form.clone(),
        v.form.clone(),
    );
    d.ports_offered
        .push(PortDecl::new(TARGET_PORT, v.form.clone(), v.form).with(operation));
    d.jobs
        .push(JobDecl::new(TARGET_ARM_JOB, When::PerArming).at_its_subject());
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    d
}

fn target(
    log: &Mutex<Log>,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let frame: ActInput = read(input, "bad target frame")?;
    let visible = || {
        view.scan(&TARGET_ITEM_KIND, b"")
            .into_iter()
            .filter_map(|(_, row)| row.read::<ItemRow>().map(|item| item.tag))
            .collect::<Vec<_>>()
    };
    if *name == TARGET_READ_ITEMS {
        let mut tags = visible();
        tags.sort();
        return Ok(Answer {
            output: postcard::to_allocvec(&tags).expect("tags"),
            ..Answer::default()
        });
    }
    if *name == TARGET_NESTED_OK || *name == TARGET_NESTED_BLOCKED {
        let tag: String = read(&frame.args, "bad nested tag")?;
        log.lock()
            .expect("log")
            .targets
            .insert(format!("{name}:{tag}"), core.agent_run());
        let row = ItemRow {
            tag: format!("nested-{tag}"),
            value: "ok".into(),
        };
        let batch = Batch::new().put(Draft::of(
            item_key(&row.tag),
            TARGET_ITEM_KIND,
            cx.place,
            &row,
        ));
        return Ok(Answer {
            batch,
            ..Answer::default()
        });
    }
    if *name == TARGET_CHILD_WORK {
        let tag = String::from_utf8(WorkTry::read(input)?.bytes).expect("child tag");
        let items = visible();
        let nested = core.call_verb(&TARGET_NESTED_BLOCKED, &at(cx.place, &tag).encode());
        let child = Child {
            run: core.agent_run(),
            items,
            nested,
        };
        log.lock().expect("log").children.insert(tag, child);
        return Ok(Answer::default());
    }

    let args: WriteArgs = read(&frame.args, "bad write args")?;
    log.lock()
        .expect("log")
        .targets
        .insert(args.key.clone(), core.agent_run());
    for (call, verb) in [
        (args.call_nested_ok, TARGET_NESTED_OK),
        (args.call_nested_blocked, TARGET_NESTED_BLOCKED),
    ] {
        if call {
            let result = core.call_verb(&verb, &at(cx.place, &args.key).encode());
            log.lock()
                .expect("log")
                .nested
                .entry(args.key.clone())
                .or_default()
                .insert(verb, result);
        }
    }
    if let Some(why) = args.refuse_run_narrowed {
        return Err(Refusal::new(GATE_RUN_NARROWED, why));
    }
    if args.call_fill {
        let call = PortCall::new(TARGET_PORT, TARGET_PORT_OP).filled_by(FILLER_PACK);
        let result = core.call_port(&call, args.key.as_bytes(), None);
        log.lock()
            .expect("log")
            .fills
            .insert(args.key.clone(), result);
    }

    let place = args.draft_place.unwrap_or(cx.place);
    let key = item_key(&args.key);
    let row = ItemRow {
        tag: args.key,
        value: args.value,
    };
    let mut answer = Answer {
        batch: Batch::new().put(Draft::of(key.clone(), TARGET_ITEM_KIND, place, &row)),
        output: row.tag.into_bytes(),
        ..Answer::default()
    };
    if let Some(tag) = args.enqueue_child {
        answer = answer.enqueuing(TARGET_CHILD_WORK, tag.as_bytes(), tag.as_bytes().to_vec());
    }
    if args.try_arm_job {
        answer = answer.arming(TARGET_ARM_JOB, key, Moment(cx.at.0 + 100));
    }
    Ok(answer)
}

fn filler_decl() -> Declaration {
    let mut d = Declaration::new(FILLER_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: FILLER_EFF,
        guarded: false,
    });
    d.ports_filled.push(TARGET_PORT);
    let v = Verbs {
        form: Name::new("cutfiller.form"),
        effect: FILLER_EFF,
    };
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..v.entry(FILLER_FILL).filling(TARGET_PORT, TARGET_PORT_OP)
    });
    d.grant_asked.powers = [FILLER_FILL, powers::READ].into();
    d
}

fn filler(
    log: &Mutex<Log>,
    _: &Name,
    _: &ActContext,
    _: &dyn View,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let frame: ActInput = read(input, "bad filler frame")?;
    log.lock().expect("log").filler_runs.push(core.agent_run());
    Ok(Answer {
        output: frame.args,
        ..Answer::default()
    })
}

type Fixture = Run<Log>;

impl Run<Log> {
    fn configured(setup: impl FnOnce(&mut Vault)) -> Self {
        let world = Id::of(Purpose::new("test.proofs_host.run_cut.world"), &[b"home"]);
        Self::open(
            world,
            b"run_cut_test_call",
            (bridge_decl(), bridge),
            &[(target_decl(), target), (filler_decl(), filler)],
            setup,
        )
    }

    fn new() -> Self {
        let mut fx = Self::configured(Vault::never_ask_for_reversible_work);
        fx.enrol_owner();
        fx
    }

    fn seed_item(&mut self, key: &str, value: &str, place: Place) {
        let args = WriteArgs::new(key, value);
        done(
            self.vault.call_at(None, TARGET_WRITE_OK, &args, place),
            &TARGET_WRITE_OK,
        );
    }

    fn grant_standard(&mut self, person: PersonId) {
        let powers = [
            powers::READ,
            powers::WORK,
            BRIDGE_START,
            BRIDGE_HELD_START,
            BRIDGE_LOOKALIKE,
            TARGET_WRITE_OK,
            TARGET_WRITE_BLOCKED,
            TARGET_READ_ITEMS,
            TARGET_NESTED_OK,
            TARGET_NESTED_BLOCKED,
            FILLER_FILL,
        ];
        self.vault.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &powers,
            Reach::At(self.home),
        );
    }

    fn writer(&mut self, label: &str, role: Option<Name>) -> LetIn {
        let member = self.vault.let_in(label, None);
        self.vault.give(
            Holder::person(member.person),
            role,
            &[BRIDGE_START, TARGET_WRITE_OK],
            Reach::At(self.home),
        );
        member
    }

    fn launch_grant(&mut self, member: LetIn) -> GrantId {
        let shown: grant::Shown = self.vault.owner(grant::SHOW, &(), self.home);
        let ids: Vec<_> = shown
            .grants
            .into_iter()
            .filter(|(g, state)| {
                *state == GrantState::Standing
                    && g.holder == Holder::person(member.person)
                    && g.powers.contains(&TARGET_WRITE_OK)
            })
            .map(|(grant, _)| grant.id)
            .collect();
        let [id] = ids.as_slice() else {
            panic!("expected one launch grant: {ids:?}")
        };
        *id
    }

    fn launch(&mut self, actor: LetIn, cut: Option<&RunCut>, plan: StepPlan, place: Place) {
        done(
            self.start_step(&actor.key, BRIDGE_START, cut, &plan, place),
            &BRIDGE_START,
        );
    }

    fn tick_several(&mut self) {
        for _ in 0..4 {
            self.vault.tick_after(100);
        }
    }
}

fn at_project(project: Place) -> RunCut {
    RunCut {
        places: Some([project].into()),
        ..RunCut::default()
    }
}

#[test]
fn gate_cut_follows_agent_work() {
    let mut fx = Fixture::new();
    let agent = fx.vault.agent("scout-agent");
    fx.grant_standard(agent.person);
    let (alpha, beta) = (fx.proj_a, fx.proj_b);
    fx.seed_item("in-alpha", "alpha-secret", alpha);
    fx.seed_item("in-beta", "beta-secret", beta);

    let direct = WriteArgs::new("direct-write", "direct");
    done(
        fx.vault
            .call_at(Some(agent), TARGET_WRITE_OK, &direct, alpha),
        &TARGET_WRITE_OK,
    );
    let lookalike = StepPlan::new(
        "lookalike",
        TARGET_WRITE_OK,
        &WriteArgs::new("lookalike-write", "v"),
        alpha,
    );
    done(
        fx.start_step(&agent.key, BRIDGE_LOOKALIKE, None, &lookalike, fx.home),
        &BRIDGE_LOOKALIKE,
    );
    fx.tick_several();
    {
        let log = fx.log();
        assert_eq!(log.targets["direct-write"], None);
        assert_eq!(log.steps["lookalike"][&1], None);
    }

    let unrestricted = |fx: &mut Fixture, label: &str, value| {
        let write = format!("{label}-write");
        let read = format!("{label}-read");
        let args = WriteArgs::new(&format!("{label}-blocked-ok"), value);
        fx.launch(
            agent,
            None,
            StepPlan::new(&write, TARGET_WRITE_BLOCKED, &args, beta),
            fx.home,
        );
        fx.launch(
            agent,
            None,
            StepPlan::new(&read, TARGET_READ_ITEMS, &(), alpha),
            fx.home,
        );
        fx.tick_several();
        let log = fx.log();
        assert_eq!(log.forwards[&write].output(), args.key.as_bytes());
        let tags: Vec<String> = decode(log.forwards[&read].output());
        for key in ["in-alpha", "in-beta"] {
            assert!(
                tags.iter().any(|s| s == key),
                "{label} can see {key}: {tags:?}"
            );
        }
        log.steps[&write][&1].as_ref().expect("unrestricted run").id
    };
    let first_run = unrestricted(&mut fx, "plain1", "ok");

    let cut = RunCut {
        verbs: Some(
            [
                TARGET_WRITE_OK,
                TARGET_WRITE_NO_GRANT,
                TARGET_READ_ITEMS,
                TARGET_NESTED_OK,
                TARGET_CHILD_WORK,
                FILLER_FILL,
            ]
            .into(),
        ),
        ..at_project(alpha)
    };
    let allowed = WriteArgs {
        call_nested_ok: true,
        call_nested_blocked: true,
        call_fill: true,
        enqueue_child: Some("child-1".into()),
        ..WriteArgs::new("cut-ok", "allowed-in-alpha")
    };
    let plan = StepPlan::new("cut-allowed", TARGET_WRITE_OK, &allowed, alpha).retry();
    fx.launch(agent, Some(&cut), plan, fx.home);

    // Both the retry and its child must recover the original cut from disk.
    fx.vault.tick_after(20);
    fx.vault.reopen();
    fx.vault.tick_after(200);
    fx.vault.reopen();
    fx.tick_several();
    let cut_run = {
        let log = fx.log();
        assert_eq!(log.forwards["cut-allowed"].output(), b"cut-ok");
        let attempts = &log.steps["cut-allowed"];
        let run = attempts[&1].as_ref().expect("first try saw agent_run");
        assert_ne!(run.id, first_run);
        assert_eq!(attempts[&2].as_ref(), Some(run));
        assert_eq!(run.agent, agent.person.0);
        assert_eq!(run.parent, None);
        assert_eq!(log.targets["cut-ok"].as_ref(), Some(run));
        let nested = &log.nested["cut-ok"];
        assert!(matches!(nested[&TARGET_NESTED_OK], InnerCall::Done(_)));
        assert_eq!(
            refusal(&nested[&TARGET_NESTED_BLOCKED]).word,
            GATE_RUN_NARROWED
        );
        assert!(matches!(log.fills["cut-ok"], PortAnswer::Answered(_)));
        assert_eq!(log.filler_runs.last().and_then(Option::as_ref), Some(run));

        let child = &log.children["child-1"];
        let child_run = child.run.as_ref().expect("child saw agent_run");
        assert_eq!(child_run.agent, agent.person.0);
        assert_eq!(child_run.parent, Some(run.id));
        assert_ne!(child_run.id, run.id);
        assert!(child.items.iter().any(|s| s == "in-alpha"));
        assert!(!child.items.iter().any(|s| s == "in-beta"));
        assert_eq!(refusal(&child.nested).word, GATE_RUN_NARROWED);
        run.id
    };

    let denied = [
        (
            "cut-excl-verb",
            TARGET_WRITE_BLOCKED,
            alpha,
            "should-not-write-v",
            GATE_RUN_NARROWED,
        ),
        (
            "cut-excl-place",
            TARGET_WRITE_OK,
            beta,
            "should-not-write-p",
            GATE_RUN_NARROWED,
        ),
        (
            "cut-no-grant",
            TARGET_WRITE_NO_GRANT,
            alpha,
            "should-not-write-g",
            GRANT_MISSING_POWER,
        ),
    ];
    for (tag, verb, place, key, _) in &denied {
        let plan = StepPlan::new(tag, verb.clone(), &WriteArgs::new(key, "no"), *place);
        fx.launch(agent, Some(&cut), plan, fx.home);
    }
    let read = StepPlan::new("cut-read", TARGET_READ_ITEMS, &(), alpha).retry();
    fx.launch(agent, Some(&cut), read, fx.home);
    fx.vault.tick_after(20);
    fx.vault.reopen();
    fx.tick_several();
    let tags: Vec<String> = decode(fx.log().forwards["cut-read"].output());
    assert!(tags.iter().any(|s| s == "in-alpha"));
    assert!(tags.iter().any(|s| s == "cut-ok"));
    assert!(!tags.iter().any(|s| s == "in-beta"));
    for (tag, verb, _, key, expected) in denied {
        assert_eq!(fx.log().forwards[tag].refusal().word, expected, "{tag}");
        let receipts = fx.receipts_for(&verb);
        assert!(
            receipts
                .iter()
                .any(|r| r.end == ReceiptEnd::Refused && r.word.as_ref() == Some(&expected)),
            "{tag}: {receipts:?}"
        );
        assert!(
            !fx.vault
                .rows_and_reopen()
                .iter()
                .any(|(k, _)| *k == item_key(key)),
            "{tag} still wrote {key}"
        );
    }
    let last_run = unrestricted(&mut fx, "plain2", "ok-again");
    assert_ne!(last_run, cut_run);
}

#[test]
fn post_launch_extra_grants_session_place_cut_and_checkin_widening() {
    let mut fx = Fixture::new();
    let (alpha, beta) = (fx.proj_a, fx.proj_b);
    let member = fx.writer("multi-grant-member", Some(roles::MEMBER));
    fx.seed_item("beta-guard", "keep", beta);
    let wide = RunCut::default();
    for (tag, verb, key, value) in [
        (
            "keep-ok-after-extra-grants",
            TARGET_WRITE_OK,
            "keep-ok-k",
            "ok",
        ),
        (
            "extra-blocked",
            TARGET_WRITE_NO_GRANT,
            "extra-blocked-k",
            "no",
        ),
    ] {
        let plan = StepPlan::new(tag, verb, &WriteArgs::new(key, value), alpha).retry();
        fx.launch(member, Some(&wide), plan, fx.home);
    }
    fx.vault.tick_after(20);
    let initial = fx.launch_grant(member);
    for _ in 0..8 {
        let later = fx.vault.grant(
            Holder::person(member.person),
            None,
            &[TARGET_WRITE_OK, TARGET_WRITE_NO_GRANT],
            Reach::At(fx.home),
        );
        assert_ne!(later, initial);
    }
    fx.tick_several();
    {
        let log = fx.log();
        assert_eq!(
            log.forwards["keep-ok-after-extra-grants"].output(),
            b"keep-ok-k"
        );
        assert_eq!(
            log.forwards["extra-blocked"].refusal().word,
            GATE_RUN_NARROWED
        );
    }

    let other = fx.writer("revoke-replace-member", Some(roles::MEMBER));
    let original = fx.launch_grant(other);
    let replacement = StepPlan::new(
        "revoked-and-replaced",
        TARGET_WRITE_OK,
        &WriteArgs::new("rep-k", "no"),
        alpha,
    )
    .retry();
    fx.launch(other, Some(&wide), replacement, fx.home);
    fx.vault.tick_after(20);
    fx.vault.give(
        Holder::person(other.person),
        None,
        &[TARGET_WRITE_OK],
        Reach::At(fx.home),
    );
    let take = fx.vault.owner_answer(
        grant::TAKE_BACK,
        &core_grant::fold::TakeBack { grant: original },
        fx.home,
    );
    match take {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            fx.vault.answer_the_ask_of(held);
            fx.vault.tick_after(1);
        }
        other => panic!("take_back failed: {other:?}"),
    }
    fx.tick_several();
    assert_eq!(
        fx.log().forwards["revoked-and-replaced"].refusal().word,
        GATE_RUN_NARROWED
    );

    let cut = at_project(alpha);
    let outside = StepPlan::new(
        "session-a-forward-b",
        TARGET_WRITE_OK,
        &WriteArgs::new("sess-a-b", "no"),
        beta,
    );
    fx.launch(member, Some(&cut), outside, alpha);
    let overwrite = StepPlan::new(
        "body-stage-overwrite",
        TARGET_WRITE_OK,
        &WriteArgs::new("beta-guard", "clobber"),
        alpha,
    );
    fx.launch(member, Some(&cut), overwrite, fx.home);
    fx.tick_several();
    for tag in ["session-a-forward-b", "body-stage-overwrite"] {
        assert_eq!(
            fx.log().forwards[tag].refusal().word,
            GATE_RUN_NARROWED,
            "{tag}"
        );
    }

    // Start a new vault under its original Check-in policy. Change both the mode and
    // the role after launch, before the retry has a chance to forward.
    let mut fx = Fixture::configured(|_| {});
    let member = fx.writer("no-role-human", None);
    let asks_at_launch = fx.vault.always_ask_for_reversible_work_of(member.person);
    let cut = RunCut {
        verbs: Some([TARGET_WRITE_OK].into()),
        ..at_project(fx.proj_a)
    };
    let plan = StepPlan::new(
        "after-checkin-widen",
        TARGET_WRITE_OK,
        &WriteArgs::new("checkin-widened", "no"),
        fx.proj_a,
    )
    .retry();
    let launch = fx.start_step(&member.key, BRIDGE_START, Some(&cut), &plan, fx.home);
    let CallAnswer::Held { held, .. } = launch else {
        panic!("a human whose reversible work asks must be held at launch: {launch:?}");
    };
    fx.vault.answer_the_ask_of(held);
    fx.vault.tick_after(1);
    fx.vault.tick_after(1);
    assert!(!fx.log().forwards.contains_key(&plan.tag));
    fx.vault.take_back_mode_row(asks_at_launch);
    fx.vault.never_ask_for_reversible_work();
    fx.vault.give(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(fx.home),
    );
    fx.tick_several();
    assert_eq!(
        fx.log().forwards[&plan.tag].refusal().word,
        GATE_RUN_NARROWED
    );
}

#[test]
fn forwarded_target_run_narrowed_is_masked() {
    let mut fx = Fixture::new();
    let member = fx.vault.let_in("mask-member", None);
    fx.grant_standard(member.person);
    fx.seed_item("beta-mask-guard", "protected", fx.proj_b);

    let alpha = fx.proj_a;
    let cut = at_project(alpha);
    let limited = RunCut {
        verbs: Some([TARGET_WRITE_OK].into()),
        ..at_project(alpha)
    };
    // A real nested refusal must not lend its provenance to a matching word
    // returned by the target itself.
    let cases = [
        (
            "plain-forged",
            None,
            "private-canary-plain",
            "plain-leak",
            false,
        ),
        (
            "narrowed-forged",
            Some(&cut),
            "private-canary-narrowed",
            "narrowed-leak",
            false,
        ),
        (
            "nested-spoof",
            Some(&limited),
            GATE_RUN_NARROWED_WHY,
            "nested-spoof-leak",
            true,
        ),
    ];
    for (tag, scope, why, leak, nested) in cases {
        let args = WriteArgs {
            call_nested_blocked: nested,
            refuse_run_narrowed: Some(why.into()),
            ..WriteArgs::new(&format!("{tag}-key"), "ignored")
        };
        let plan = StepPlan {
            second_forward: true,
            write_note_after_forward: Some(leak.into()),
            ..StepPlan::new(tag, TARGET_WRITE_OK, &args, alpha)
        };
        fx.launch(member, scope, plan, alpha);
    }
    let overwrite = WriteArgs::new("beta-mask-guard", "clobber");
    let genuine = StepPlan::new("genuine-gate-cut", TARGET_WRITE_OK, &overwrite, alpha);
    fx.launch(member, Some(&cut), genuine, alpha);

    let (_, tick_refusals) = fx.vault.ticks_and_refusals(8);
    assert_eq!(
        tick_refusals
            .iter()
            .filter(|r| r.word == GATE_CARRY_ANSWER_NOT_KEPT)
            .count(),
        cases.len(),
        "{tick_refusals:?}"
    );

    {
        let log = fx.log();
        for (tag, _, canary, _, _) in cases {
            let attempt = &log.forwards[tag];
            let masked = attempt.refusal();
            assert_eq!(masked.word, GATE_CARRY_TARGET_REFUSED, "{tag}");
            assert_eq!(masked.why, GATE_TARGET_REFUSED_WHY, "{tag}");
            assert!(
                !masked.why.contains(canary),
                "{tag} leaked target refusal text"
            );
            assert_eq!(
                attempt.second_refusal().word,
                GATE_CARRY_ANSWER_NOT_KEPT,
                "{tag}"
            );
        }
        let nested = &log.nested["nested-spoof-key"][&TARGET_NESTED_BLOCKED];
        assert_eq!(refusal(nested).word, GATE_RUN_NARROWED);
        let gate = log.forwards["genuine-gate-cut"].refusal();
        assert_eq!(gate.word, GATE_RUN_NARROWED);
        assert_eq!(gate.why, GATE_RUN_NARROWED_WHY);
    }
    let steps = fx
        .receipts_for(&BRIDGE_STEP)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_CARRY_ANSWER_NOT_KEPT))
        .count();
    assert!(steps >= cases.len(), "refused bridge steps: {steps}");
    let rows = fx.vault.stored_rows();
    for (_, _, _, leak, _) in cases {
        assert!(
            !rows.iter().any(|(key, _)| *key == bridge_note_key(leak)),
            "stored {leak}"
        );
    }
    let (_, guard) = rows
        .iter()
        .find(|(key, _)| *key == item_key("beta-mask-guard"))
        .expect("guard row");
    assert_eq!(guard.place, fx.proj_b);
    assert_eq!(
        guard.read::<ItemRow>().expect("guard item").value,
        "protected"
    );
}
