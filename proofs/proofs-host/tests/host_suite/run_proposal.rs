//! Scoped proposals through the base host. Every approval uses the Check-in door.

use super::runs::{Forward, Owner, Run, Verbs, carries, read, refusal};
use core_checkin::{AskRow, ProofKind, Reply};
use core_gate::core_body::part_a::memory::{self, ARCHIVE};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs, OpenAskSeen};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::{AgentRun, WorkTry};
use core_pack_api::carry::{Narrowing, RunCut};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, Declaration, EffectDecl, InnerCall, PlaceFrom,
    VerbDecl, VerbPattern,
};
use core_people::PersonId;
use proofs_host::openings::at;
use proofs_host::{LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

const BRIDGE_PACK: Name = Name::new("propbridge");
const BRIDGE_START: Name = Name::new("propbridge.start");
const BRIDGE_WAIT_START: Name = Name::new("propbridge.wait_start");
const BRIDGE_STEP: Name = Name::new("propbridge.step");
const BRIDGE_EFF: Name = Name::new("propbridge.work");
const BRIDGE_NOTE_KIND: Name = Name::new("propbridge.note");

const TARGET_PACK: Name = Name::new("proptarget");
const TARGET_NOTE_KIND: Name = Name::new("proptarget.note");
const TARGET_ENTITY_KIND: Name = Name::new("proptarget.doc");
const TARGET_WRITE_OK: Name = Name::new("proptarget.write_ok");
const TARGET_WRITE_SECOND: Name = Name::new("proptarget.write_second");
const TARGET_WRITE_BLOCKED: Name = Name::new("proptarget.write_blocked");
const TARGET_WRITE_ONE_WAY: Name = Name::new("proptarget.write_one_way");
const TARGET_READ_NOTE: Name = Name::new("proptarget.read_note");
const TARGET_CHILD_WORK: Name = Name::new("proptarget.child_work");
const TARGET_EFF: Name = Name::new("proptarget.write");
const TARGET_GUARDED_EFF: Name = Name::new("proptarget.guarded");

const GATE_RUN_NARROWED: Name = Name::new("gate.run_narrowed");
const GATE_CARRY_ANSWER_NOT_KEPT: Name = Name::new("gate.carry_answer_not_kept");
const GATE_CARRY_SESSION_ENDED: Name = Name::new("gate.carry_session_ended");
const GATE_ENVELOPE_CHANGED: Name = Name::new("gate.envelope_changed");

fn note_key(tag: &str) -> RowKey {
    RowKey::new(TARGET_NOTE_KIND, tag.as_bytes().to_vec())
}

fn bridge_note_key(tag: &str) -> RowKey {
    RowKey::new(BRIDGE_NOTE_KIND, tag.as_bytes().to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct NoteRow {
    tag: String,
    value: String,
    run_id: Option<Id>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct WriteArgs {
    key: String,
    value: String,
    #[serde(default)]
    call_nested_second: Option<String>,
    #[serde(default)]
    wait_on_nested_second: Option<String>,
    #[serde(default)]
    call_nested_blocked: bool,
    #[serde(default)]
    try_fresh_forward: bool,
    #[serde(default)]
    enqueue_child_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StepPlan {
    tag: String,
    enqueue_key: String,
    verb: String,
    args: Vec<u8>,
    #[serde(default)]
    binds: Vec<RowKey>,
    #[serde(default)]
    place: Option<Place>,
    #[serde(default)]
    second_forward: bool,
    #[serde(default)]
    write_note_after_forward: Option<String>,
    #[serde(default)]
    wait_inner_key: Option<String>,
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
}

#[derive(Default)]
struct Log {
    forwards: BTreeMap<String, Forward>,
    target_agent_runs: BTreeMap<String, Option<AgentRun>>,
    nested: BTreeMap<String, InnerCall>,
    fresh: BTreeMap<String, InnerCall>,
}

fn bridge_decl() -> Declaration {
    let v = Verbs {
        form: Name::new("propbridge.form"),
        effect: BRIDGE_EFF,
    };
    let mut d = v.pack(
        BRIDGE_PACK,
        BRIDGE_NOTE_KIND,
        BRIDGE_STEP,
        vec![
            v.entry(BRIDGE_START),
            v.entry(BRIDGE_WAIT_START),
            v.worker(BRIDGE_STEP),
        ],
    );
    d.carries = carries(
        [BRIDGE_START, BRIDGE_WAIT_START],
        vec![VerbPattern::Under(TARGET_PACK), VerbPattern::Exact(ARCHIVE)],
    );
    d.grant_asked
        .powers
        .extend([powers::READ, powers::WORK, TARGET_WRITE_ONE_WAY]);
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
    if *name == BRIDGE_START || *name == BRIDGE_WAIT_START {
        let wait = *name == BRIDGE_WAIT_START;
        let plan: StepPlan = read(&frame.args, if wait { "bad wait plan" } else { "bad plan" })?;
        if wait && let Some(key) = plan.wait_inner_key {
            let call = ActInput {
                place: plan.place,
                ..proofs_host::openings::plain(&WriteArgs::new(&key, "pre-launch-wait"))
            };
            match core.call_verb(&TARGET_WRITE_ONE_WAY, &call.encode()) {
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Refused(r) => return Err(r),
            }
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

    let plan: StepPlan = read(&WorkTry::read(input)?.bytes, "bad step plan")?;
    let frame = ActInput {
        place: plan.place,
        args: plan.args,
        binds: plan.binds,
        ..ActInput::default()
    };
    let result = Forward::run(core, &plan.verb, frame, plan.place, plan.second_forward);
    log.lock().expect("log").forwards.insert(plan.tag, result);

    let mut answer = Answer::default();
    if let Some(tag) = plan.write_note_after_forward {
        let key = bridge_note_key(&tag);
        let note = NoteRow {
            tag,
            value: "leaked-held".into(),
            run_id: None,
        };
        answer.batch = Batch::new().put(Draft::of(key, BRIDGE_NOTE_KIND, cx.place, &note));
    }
    Ok(answer)
}

fn target_decl() -> Declaration {
    let v = Verbs {
        form: Name::new("proptarget.form"),
        effect: TARGET_EFF,
    };
    let guarded = Verbs {
        effect: TARGET_GUARDED_EFF,
        ..v.clone()
    };
    let mut d = v.pack(
        TARGET_PACK,
        TARGET_NOTE_KIND,
        TARGET_CHILD_WORK,
        vec![
            v.write(TARGET_WRITE_OK),
            v.write(TARGET_WRITE_SECOND),
            v.write(TARGET_WRITE_BLOCKED),
            VerbDecl {
                place: PlaceFrom::Input,
                ..guarded.send(TARGET_WRITE_ONE_WAY)
            },
            v.read(TARGET_READ_NOTE),
            v.worker(TARGET_CHILD_WORK),
        ],
    );
    d.kinds.push(KindDecl::new(
        TARGET_ENTITY_KIND,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    d.effects.push(EffectDecl {
        name: TARGET_GUARDED_EFF,
        guarded: true,
    });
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
    let write = |note: &NoteRow| {
        Batch::new().put(Draft::of(
            note_key(&note.tag),
            TARGET_NOTE_KIND,
            cx.place,
            note,
        ))
    };
    if *name == TARGET_CHILD_WORK {
        let note = NoteRow {
            tag: String::from_utf8(WorkTry::read(input)?.bytes).expect("child tag"),
            value: "child-work-wrote".into(),
            run_id: core.agent_run().map(|r| r.id),
        };
        return Ok(Answer {
            batch: write(&note),
            ..Answer::default()
        });
    }
    let frame: ActInput = read(input, "bad target frame")?;
    if *name == TARGET_READ_NOTE {
        let tag: String = read(&frame.args, "bad read key")?;
        let found = view
            .get(&note_key(&tag))
            .and_then(|row| row.read::<NoteRow>())
            .map(|r| r.value);
        return Ok(Answer {
            output: postcard::to_allocvec(&found).expect("value"),
            ..Answer::default()
        });
    }

    let args: WriteArgs = read(&frame.args, "bad write args")?;
    let run = core.agent_run();
    log.lock()
        .expect("log")
        .target_agent_runs
        .insert(args.key.clone(), run.clone());

    let nested = |key: &str, value: &str| at(cx.place, &WriteArgs::new(key, value)).encode();
    if args.call_nested_blocked {
        let input = nested(&format!("{}-blocked", args.key), "blocked");
        let result = core.call_verb(&TARGET_WRITE_BLOCKED, &input);
        log.lock()
            .expect("log")
            .nested
            .insert(args.key.clone(), result);
    }
    if let Some(key) = args.call_nested_second {
        let result = core.call_verb(&TARGET_WRITE_SECOND, &nested(&key, "nested-second"));
        log.lock().expect("log").nested.insert(key, result);
    }
    if let Some(key) = args.wait_on_nested_second {
        match core.call_verb(&TARGET_WRITE_SECOND, &nested(&key, "waited-second")) {
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
            InnerCall::Refused(r) => return Err(r),
        }
    }
    if args.try_fresh_forward {
        let input = nested(&format!("{}-fresh-fwd", args.key), "should-not-forward");
        let result = core.forward(&TARGET_WRITE_SECOND, &input, &Narrowing::default());
        log.lock()
            .expect("log")
            .fresh
            .insert(args.key.clone(), result);
    }

    let note = NoteRow {
        tag: args.key,
        value: args.value,
        run_id: run.map(|r| r.id),
    };
    let mut answer = Answer {
        output: postcard::to_allocvec(&note).expect("note"),
        batch: write(&note),
        ..Answer::default()
    };
    if let Some(key) = args.enqueue_child_key {
        answer = answer.enqueuing(TARGET_CHILD_WORK, key.as_bytes(), key.as_bytes().to_vec());
    }
    Ok(answer)
}

type Fixture = Run<Log>;

fn cut_at(place: Place, verbs: impl IntoIterator<Item = Name>) -> RunCut {
    RunCut {
        verbs: Some(verbs.into_iter().collect()),
        places: Some([place].into()),
        ..RunCut::default()
    }
}

fn answer(ask: &OpenAskSeen, reply: Reply) -> AnswerArgs {
    AnswerArgs {
        ask: ask.ask,
        reply,
        proof: ProofKind::ConfirmByHand,
        effect: ask.effect,
    }
}

impl Run<Log> {
    fn new(agent: &str, powers: &[Name]) -> (Self, Owner, LetIn) {
        let world = Id::of(Purpose::new("proofs.run_proposal.world"), &[b"home"]);
        let mut fx = Self::open(
            world,
            b"run_proposal_test_call",
            (bridge_decl(), bridge),
            &[(target_decl(), target)],
            Vault::never_ask_for_reversible_work,
        );
        let owner = fx.enrol_owner();
        let agent = fx.proposer(agent, powers);
        (fx, owner, agent)
    }

    fn proposer(&mut self, label: &str, extra_powers: &[Name]) -> LetIn {
        let agent = self.vault.agent(label);
        let mut all = vec![
            powers::READ,
            powers::WORK,
            BRIDGE_START,
            BRIDGE_WAIT_START,
            TARGET_WRITE_OK,
            TARGET_WRITE_SECOND,
            TARGET_WRITE_ONE_WAY,
            TARGET_READ_NOTE,
            TARGET_CHILD_WORK,
            checkin::ANSWER,
        ];
        all.extend_from_slice(extra_powers);
        self.vault.give(
            Holder::person(agent.person),
            None,
            &all,
            Reach::At(self.home),
        );
        agent
    }

    fn run(&mut self, agent: LetIn, cut: Option<&RunCut>, plan: StepPlan) {
        done(
            self.start_step(&agent.key, BRIDGE_START, cut, &plan, self.home),
            &BRIDGE_START,
        );
        self.tick_several();
    }

    fn tick_several(&mut self) {
        self.vault.ticks_and_refusals(8);
    }

    fn put_doc(&mut self, origin: &str, label: &str) -> RowKey {
        let doc = memory::PutEntityInput {
            kind: TARGET_ENTITY_KIND,
            origin: origin.as_bytes().to_vec(),
            label: label.into(),
            fields: BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        self.vault.owner_at(memory::PUT_ENTITY, &doc, self.proj_a)
    }

    fn doc_visible(&mut self, key: &RowKey) -> Option<Id> {
        let seen: Option<memory::SeenRow> = self.vault.owner(memory::READ_ROW, key, self.proj_a);
        seen.map(|s| s.row.version())
    }

    fn open_asks(&mut self, owner: &Owner) -> Vec<OpenAskSeen> {
        let call = self.owner_call(owner, checkin::OPEN_ASKS, &());
        decode(&done(call, &checkin::OPEN_ASKS).0)
    }

    #[track_caller]
    fn only_ask(&mut self, owner: &Owner, verb: Name) -> OpenAskSeen {
        let asks = self.open_asks(owner);
        assert_eq!(asks.len(), 1, "exactly one open ask for {verb}");
        let ask = asks.into_iter().next().unwrap();
        assert_eq!(ask.verb, Some(verb));
        ask
    }

    fn settle(&mut self, owner: &Owner, ask: &OpenAskSeen, reply: Reply) {
        let call = self.owner_call(owner, checkin::ANSWER, &answer(ask, reply));
        done(call, &checkin::ANSWER);
    }

    fn note(&mut self, key: RowKey) -> Option<String> {
        self.vault
            .rows_and_reopen()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, row)| row.read::<NoteRow>().expect("stored note").value)
    }

    fn held_count(&mut self) -> usize {
        self.vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| k.table == core_gate::kinds::TABLE_HELD)
            .count()
    }

    fn applied_archives(&mut self) -> Vec<Receipt> {
        self.receipts_for(&ARCHIVE)
            .into_iter()
            .filter(|r| r.end == ReceiptEnd::Applied)
            .collect()
    }
}

fn carried_for(receipt: &Receipt, agent: PersonId) -> bool {
    receipt.actor == Holder::person(agent)
        && receipt
            .carried
            .as_ref()
            .is_some_and(|c| c.bridge == BRIDGE_PACK && c.pin == bridge_decl().pin())
}

#[test]
fn one_proposal_under_the_same_run() {
    let (mut fx, owner, agent) = Fixture::new("proposer-agent", &[powers::ARCHIVE]);
    let place = fx.proj_a;
    let control = fx.put_doc("doc-ctrl", "control");
    let doc = fx.put_doc("doc-a", "subject-a");
    let version = fx.doc_visible(&doc).expect("subject exists");
    fx.run(
        agent,
        None,
        StepPlan::new("ctrl-archive", ARCHIVE, &control, place),
    );
    assert!(fx.doc_visible(&control).is_none());
    assert!(fx.open_asks(&owner).is_empty());

    let mixed = cut_at(place, [TARGET_WRITE_OK, TARGET_READ_NOTE, ARCHIVE])
        .propose_only(ARCHIVE, doc.clone());
    let row = "ordinary-beside-row";
    let write = WriteArgs::new(row, "written-now");
    fx.run(
        agent,
        Some(&mixed),
        StepPlan::new("ordinary-beside", TARGET_WRITE_OK, &write, place),
    );
    assert_eq!(fx.note(note_key(row)).as_deref(), Some("written-now"));
    assert!(fx.open_asks(&owner).is_empty());

    fx.run(
        agent,
        Some(&mixed),
        StepPlan::new("read-beside", TARGET_READ_NOTE, &row, place),
    );
    assert_eq!(
        decode::<Option<String>>(fx.log().forwards["read-beside"].output()),
        Some("written-now".into())
    );

    fx.run(
        agent,
        Some(&mixed),
        StepPlan::new("archive-decline", ARCHIVE, &doc, place),
    );
    fx.vault.reopen();
    assert_eq!(fx.doc_visible(&doc), Some(version));
    assert_eq!(fx.held_count(), 1);
    let ask = fx.only_ask(&owner, ARCHIVE);
    assert_eq!(ask.asker, agent.person);
    assert!(
        ask.named
            .iter()
            .any(|n| n.key == doc && n.shown == Some(version)),
        "frozen subject: {:?}",
        ask.named
    );
    assert!(
        fx.receipts_for(&ARCHIVE)
            .iter()
            .any(|r| r.end == ReceiptEnd::Held && carried_for(r, agent.person))
    );

    let mut wrong = answer(&ask, Reply::ApproveOnce);
    wrong.effect = Id::of(Purpose::new("proofs.run_proposal.wrong"), &[b"other"]);
    let bad_effect = fx.owner_call(&owner, checkin::ANSWER, &wrong);
    assert_eq!(refused(bad_effect).word, core_checkin::words::OTHER_EFFECT);
    let own = fx.vault.call_as(
        &agent.key,
        checkin::ANSWER,
        &answer(&ask, Reply::ApproveOnce),
        fx.home,
    );
    assert_eq!(refused(own).word, core_checkin::words::OWN_ASK);

    fx.settle(&owner, &ask, Reply::Deny);
    fx.tick_several();
    fx.vault.reopen();
    assert_eq!(fx.held_count(), 0);
    assert!(fx.open_asks(&owner).is_empty());
    assert_eq!(fx.doc_visible(&doc), Some(version));
    assert!(
        fx.receipts_for(&ARCHIVE)
            .iter()
            .any(|r| r.end == ReceiptEnd::Dropped && r.actor == Holder::person(agent.person))
    );

    fx.run(
        agent,
        Some(&mixed),
        StepPlan::new("archive-approve", ARCHIVE, &doc, place),
    );
    fx.vault.reopen();
    assert_eq!(fx.doc_visible(&doc), Some(version));
    let ask = fx.only_ask(&owner, ARCHIVE);
    let stored = fx
        .vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == core_checkin::TABLE_ASK)
        .map(|(_, row)| row.read::<AskRow>().expect("stored ask"))
        .find(|a| a.id == ask.ask)
        .expect("proposal ask");
    let run = stored.run.expect("run bound to the ask");
    assert!(stored.never_answers.contains(&run));
    assert!(stored.never_answers.contains(&agent.person.0));
    assert!(!stored.never_answers.contains(&fx.vault.owner_person().0));

    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.vault.reopen();
    let before = fx.applied_archives().len();
    fx.tick_several();
    fx.vault.reopen();
    assert!(fx.doc_visible(&doc).is_none());
    assert_eq!(fx.held_count(), 0);
    let applied = fx.applied_archives();
    assert_eq!(applied.len(), before + 1);
    assert!(applied.last().is_some_and(|r| carried_for(r, agent.person)));

    // Restoring the subject makes a mistaken second execution visible.
    let conflict = fx.owner_call(&owner, checkin::ANSWER, &answer(&ask, Reply::Deny));
    assert_eq!(refused(conflict).word, core_checkin::words::ALREADY_SETTLED);
    done(
        fx.vault.call_at(None, memory::RESTORE, &doc, place),
        &memory::RESTORE,
    );
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.vault.reopen();
    fx.tick_several();
    assert!(fx.doc_visible(&doc).is_some());
    assert_eq!(fx.applied_archives().len(), applied.len());

    let all_writes = cut_at(place, [TARGET_WRITE_OK, TARGET_READ_NOTE]).propose_writes();
    fx.run(
        agent,
        Some(&all_writes),
        StepPlan::new("floor-read", TARGET_READ_NOTE, &row, place),
    );
    assert_eq!(
        decode::<Option<String>>(fx.log().forwards["floor-read"].output()),
        Some("written-now".into())
    );
    assert!(fx.open_asks(&owner).is_empty());
    let write = WriteArgs::new("floor-write-row", "proposed-floor");
    fx.run(
        agent,
        Some(&all_writes),
        StepPlan::new("floor-write", TARGET_WRITE_OK, &write, place),
    );
    fx.vault.reopen();
    assert!(fx.note(note_key(&write.key)).is_none());
    let ask = fx.only_ask(&owner, TARGET_WRITE_OK);
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(
        fx.note(note_key(&write.key)).as_deref(),
        Some("proposed-floor")
    );
}

#[test]
fn exclusion_absent_authority_and_unsupported_shapes_give_no_ask() {
    let (mut fx, owner, agent) = Fixture::new("excl-agent", &[powers::ARCHIVE]);
    let place = fx.proj_a;
    let doc_a = fx.put_doc("excl-a", "a");
    let doc_b = fx.put_doc("excl-b", "b");
    let cut = |allowed, proposed| cut_at(place, [allowed]).propose_only(proposed, doc_a.clone());
    let step = |tag, doc: &RowKey| StepPlan::new(tag, ARCHIVE, doc, place);
    let check = |fx: &mut Fixture, agent, cut: &RunCut, plan: StepPlan, expected| {
        let tag = plan.tag.clone();
        fx.run(agent, Some(cut), plan);
        assert_eq!(fx.log().forwards[&tag].refusal().word, expected, "{tag}");
        assert!(fx.open_asks(&owner).is_empty(), "{tag}");
    };

    let only_a = cut(ARCHIVE, ARCHIVE);
    let wrong = StepPlan {
        binds: vec![doc_a.clone()],
        ..step("wrong-target", &doc_b)
    };
    check(&mut fx, agent, &only_a, wrong, GATE_RUN_NARROWED);
    assert!(fx.doc_visible(&doc_b).is_some());
    let excluded = step("verb-excluded", &doc_a);
    let disjoint = only_a.clone().propose_only(ARCHIVE, doc_b.clone());
    for (limit, plan) in [
        (cut(TARGET_WRITE_OK, ARCHIVE), excluded.clone()),
        (disjoint, step("disjoint-target", &doc_a)),
    ] {
        check(&mut fx, agent, &limit, plan, GATE_RUN_NARROWED);
    }

    let unsupported = cut(TARGET_WRITE_OK, TARGET_WRITE_OK);
    let launch = fx.start_step(
        &agent.key,
        BRIDGE_START,
        Some(&unsupported),
        &excluded,
        fx.home,
    );
    assert_eq!(refused(launch).word, core_pack_api::words::INPUT_FRAME);
    assert!(fx.open_asks(&owner).is_empty());

    let unpowered = fx.proposer("no-archive-agent", &[]);
    check(
        &mut fx,
        unpowered,
        &only_a,
        step("no-archive-auth", &doc_a),
        core_grant::words::MISSING_POWER,
    );
    assert!(fx.doc_visible(&doc_a).is_some());
}

#[test]
fn stale_subject_revoked_grant_bridge_isolation_and_resumed_nested_rules() {
    let (mut fx, owner, agent) = Fixture::new("stale-agent", &[powers::ARCHIVE]);
    let place = fx.proj_a;
    let archive = |fx: &mut Fixture, tag, doc: &RowKey| {
        let cut = cut_at(place, [ARCHIVE]).propose_only(ARCHIVE, doc.clone());
        fx.run(agent, Some(&cut), StepPlan::new(tag, ARCHIVE, doc, place));
        fx.only_ask(&owner, ARCHIVE)
    };

    let stale = fx.put_doc("doc-stale", "v1");
    let ask = archive(&mut fx, "stale-subj", &stale);
    assert_eq!(fx.put_doc("doc-stale", "v2-changed"), stale);
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.tick_several();
    assert!(fx.doc_visible(&stale).is_some());
    assert!(
        fx.receipts_for(&ARCHIVE)
            .iter()
            .any(|r| { r.end == ReceiptEnd::Dropped && r.word == Some(GATE_ENVELOPE_CHANGED) })
    );

    let erased = fx.put_doc("doc-erase", "ephemeral");
    archive(&mut fx, "erase-subj", &erased);
    fx.vault.erase_confirmed(&erased, place);
    fx.tick_several();
    assert_eq!(fx.held_count(), 0);
    assert!(fx.open_asks(&owner).is_empty());

    let writes = cut_at(
        place,
        [TARGET_WRITE_OK, TARGET_WRITE_SECOND, TARGET_CHILD_WORK],
    )
    .propose_writes();
    let step = |tag, args: &WriteArgs| StepPlan::new(tag, TARGET_WRITE_OK, args, place);
    let leak = StepPlan {
        second_forward: true,
        write_note_after_forward: Some("leaked-row".into()),
        ..step("bridge-leak", &WriteArgs::new("leak-target", "v"))
    };
    fx.run(agent, Some(&writes), leak);
    {
        let log = fx.log();
        let attempt = &log.forwards["bridge-leak"];
        assert!(matches!(attempt.first, InnerCall::Held(_)));
        assert_eq!(attempt.second_refusal().word, GATE_CARRY_ANSWER_NOT_KEPT);
    }
    assert!(fx.note(bridge_note_key("leaked-row")).is_none());
    assert!(
        fx.receipts_for(&BRIDGE_STEP).iter().any(|r| {
            r.end == ReceiptEnd::Refused && r.word == Some(GATE_CARRY_ANSWER_NOT_KEPT)
        })
    );
    assert_eq!(
        fx.held_count(),
        0,
        "refused step must release its held proposal"
    );

    let nested = WriteArgs {
        call_nested_blocked: true,
        call_nested_second: Some("nested-under-resumed".into()),
        try_fresh_forward: true,
        enqueue_child_key: Some("desc-child-blocked".into()),
        ..WriteArgs::new("resumed-outer", "outer-ok")
    };
    fx.run(agent, Some(&writes), step("resumed-nested", &nested));
    let ask = fx.only_ask(&owner, TARGET_WRITE_OK);
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(fx.note(note_key(&nested.key)).as_deref(), Some("outer-ok"));
    {
        let log = fx.log();
        let run = log.target_agent_runs[&nested.key]
            .as_ref()
            .expect("resumed AgentRun");
        assert_eq!(run.agent, agent.person.0);
        assert_eq!(refusal(&log.nested[&nested.key]).word, GATE_RUN_NARROWED);
        assert!(matches!(
            log.nested["nested-under-resumed"],
            InnerCall::Held(_)
        ));
        let word = &refusal(&log.fresh[&nested.key]).word;
        assert!(
            *word == GATE_CARRY_SESSION_ENDED || *word == core_pack_api::words::NOT_A_CARRY_ENTRY,
            "fresh forward: {word}"
        );
    }
    assert!(fx.note(note_key("desc-child-blocked")).is_none());
    let nested_ask = fx.only_ask(&owner, TARGET_WRITE_SECOND);
    fx.settle(&owner, &nested_ask, Reply::Deny);
    fx.tick_several();

    let revoked = WriteArgs::new("revoked-write-row", "must-not-land");
    fx.run(agent, Some(&writes), step("revoked-before-yes", &revoked));
    let ask = fx.only_ask(&owner, TARGET_WRITE_OK);
    let grants: Vec<_> = fx
        .vault
        .standing_grants()
        .into_iter()
        .filter(|g| g.holder == Holder::person(agent.person))
        .collect();
    assert!(!grants.is_empty());
    for grant in grants {
        fx.vault.take_back(grant.id);
    }
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.tick_several();
    assert!(fx.note(note_key(&revoked.key)).is_none());
    assert_eq!(fx.held_count(), 0);
}

#[test]
fn waiting_link_scoped_launch_wait_and_stronger_checkin_preserved() {
    let (mut fx, owner, agent) = Fixture::new("wait-agent", &[]);
    let place = fx.proj_a;
    let writes = cut_at(place, [TARGET_WRITE_OK, TARGET_WRITE_SECOND]).propose_writes();
    let waiting = WriteArgs {
        wait_on_nested_second: Some("inner-waited-row".into()),
        ..WriteArgs::new("outer-after-wait", "outer-done")
    };
    fx.run(
        agent,
        Some(&writes),
        StepPlan::new("outer-waits-on-inner", TARGET_WRITE_OK, &waiting, place),
    );
    let ask = fx.only_ask(&owner, TARGET_WRITE_OK);
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.tick_several();
    fx.vault.reopen();
    assert!(fx.note(note_key(&waiting.key)).is_none());
    assert!(fx.note(note_key("inner-waited-row")).is_none());
    let inner = fx.only_ask(&owner, TARGET_WRITE_SECOND);
    fx.settle(&owner, &inner, Reply::ApproveOnce);
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(
        fx.note(note_key("inner-waited-row")).as_deref(),
        Some("waited-second")
    );
    assert_eq!(
        fx.note(note_key(&waiting.key)).as_deref(),
        Some("outer-done")
    );

    let scoped = WriteArgs::new("after-scoped-launch-wait", "cut-preserved");
    let plan = StepPlan {
        wait_inner_key: Some("pre-launch-guarded".into()),
        ..StepPlan::new("scoped-launch-wait", TARGET_WRITE_OK, &scoped, place)
    };
    let launch = fx.start_step(&agent.key, BRIDGE_WAIT_START, Some(&writes), &plan, fx.home);
    assert!(
        matches!(launch, CallAnswer::Held { .. }),
        "launch must wait: {launch:?}"
    );
    fx.vault.reopen();
    let launch_ask = fx.only_ask(&owner, TARGET_WRITE_ONE_WAY);
    fx.settle(&owner, &launch_ask, Reply::ApproveOnce);
    fx.vault.reopen();
    fx.tick_several();
    assert!(
        fx.note(note_key(&scoped.key)).is_none(),
        "scope survives the waiting launch"
    );
    let proposal = fx.only_ask(&owner, TARGET_WRITE_OK);
    fx.settle(&owner, &proposal, Reply::ApproveOnce);
    fx.tick_several();
    assert_eq!(
        fx.note(note_key(&scoped.key)).as_deref(),
        Some("cut-preserved")
    );

    let guarded = cut_at(place, [TARGET_WRITE_ONE_WAY]).propose_writes();
    let write = WriteArgs::new("guarded-row", "needs-hand");
    fx.run(
        agent,
        Some(&guarded),
        StepPlan::new("guarded-stronger", TARGET_WRITE_ONE_WAY, &write, place),
    );
    let ask = fx.only_ask(&owner, TARGET_WRITE_ONE_WAY);
    assert_eq!(ask.class, core_checkin::classes::OUTBOUND_SEND);
    assert!(ask.answer_kinds.contains(&ProofKind::ConfirmByHand));
    fx.settle(&owner, &ask, Reply::ApproveOnce);
    fx.tick_several();
    assert_eq!(fx.note(note_key(&write.key)).as_deref(), Some("needs-hand"));
}
