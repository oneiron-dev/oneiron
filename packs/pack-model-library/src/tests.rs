use crate::catalogue::scoped_read;
use crate::copy::{
    COPY, DUE, INVALID_COPY, NOT_IN_PLAN, OLD_RUN, VERIFY, VERIFY_EVERY, WRONG_CALLER,
};
use crate::forms::{Build, Hub, INPUT, LIST, List, Put, PutResult, QUERY, Read, SAVED};
use crate::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, Value, ValueType};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Row, RowKey, Shape, View};
use core_pack_api::{ActContext, BodyForm, CompiledBody, FormNames, SettingsInForce};
use proofs_host::{Vault, refused};
use std::collections::BTreeMap;

mod jobs;

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.world"), &[b"models"]))
}

fn other_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.world"), &[b"other-models"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(proofs_host::Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn entry(id: &str) -> Entry {
    Entry {
        choice_id: Some(id.into()),
        hub: Hub::Public,
        original: Build {
            repo: format!("example/{id}"),
            revision: "v1".into(),
            format: "gguf".into(),
            size_bytes: Some(20),
        },
        smaller: None,
        alternative: None,
        classification: "chat".into(),
        evidence: "public model card".into(),
        rationale: "compare size".into(),
        held_description: None,
        owner_take: None,
        protected: false,
        proposed: true,
        proposal_rank: Some(1),
        destination: Some(format!("models/{id}")),
    }
}

fn plan() -> Put {
    Put {
        expected: None,
        source: "catalogue".into(),
        floor_bytes: 3,
        entries: vec![entry("first")],
    }
}

struct RawView(BTreeMap<RowKey, Row>);

impl View for RawView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0
            .iter()
            .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }
}

#[test]
fn declaration_and_body_agree() {
    let mut names = FormNames::default();
    forms(&mut names);
    let d = declaration();
    assert_eq!(names.against(&d), Ok(15));
    assert_eq!(d.pin(), body().pin());
    assert_eq!(d.body, BodyForm::Compiled);
    let jobs: Vec<_> = d.jobs.iter().map(|job| &job.name).collect();
    assert_eq!(jobs, [&VERIFY]);
    assert!(d.work.is_empty());
    let kinds: Vec<_> = d.kinds.iter().map(|kind| &kind.name).collect();
    assert_eq!(kinds, [&HEAD, &REVISION, &JOB, &COPY, &DUE]);
    assert!(d.kinds.iter().all(|k| k.shape == Shape::Table));
    assert_eq!(d.effects.len(), 1);
    assert!(!d.effects[0].guarded);

    let put_verb = d.verbs.iter().find(|v| v.name == PUT).unwrap();
    let read_verb = d.verbs.iter().find(|v| v.name == READ).unwrap();
    assert!(put_verb.is_write());
    assert!(put_verb.ports.is_empty());
    assert!(!put_verb.can_make_money_leave());
    assert_ne!(put_verb.power, read_verb.power);
    assert_eq!((&put_verb.input, &put_verb.output), (&INPUT, &SAVED));
    assert!(!read_verb.is_write());
    assert!(read_verb.effects.is_empty());
    assert!(read_verb.ports.is_empty());
    assert_eq!((&read_verb.input, &read_verb.output), (&QUERY, &LIST));

    let keys: Vec<_> = d.keys.iter().map(|key| &key.name).collect();
    assert_eq!(
        keys,
        [
            &BUDGET,
            &GPU_MS_PER_DAY,
            &ACTIVE_JOBS,
            &RUN_MS_PER_JOB,
            &FACTS_PER_DAY,
            &GPU_MACHINES,
            &VERIFY_EVERY,
        ]
    );
    let key = &d.keys[0];
    assert_eq!(key.name, BUDGET);
    assert_eq!(key.default, Value::Absent);
    assert_eq!(key.strictest, Value::Int(0));
    assert_eq!(key.rule, CompareRule::SmallerIsStricter);
    assert_eq!(key.absent, Some(AbsentEnd::Loosest));
    assert_eq!(key.value_type, ValueType::Int);
    assert!(!key.set_by.is_normal());
    assert_eq!(
        d.words.error_words,
        vec![
            INVALID_PLAN,
            OWNER_REQUIRED,
            STALE_REVISION,
            UNREADABLE,
            JOB_INVALID,
            JOB_OVER_LIMIT,
            JOB_CONFLICT,
            JOB_HELD,
            JOB_UNKNOWN,
            WRONG_CALLER,
            NOT_IN_PLAN,
            OLD_RUN,
            INVALID_COPY,
        ]
    );
}

#[test]
fn scoped_read_hides_revisions_from_another_place_directly() {
    let mut v = installed();
    let here = place();
    let there = other_place();
    let p = plan();
    let saved: PutResult = v.owner(PUT, &p, here);
    let owner = Holder::person(v.owner_person());
    let now = Moment(v.now());
    let rows: BTreeMap<RowKey, Row> = v.stored_rows().into_iter().collect();
    let raw = RawView(rows);
    let cx_for = |at_place: Place| ActContext {
        actor: owner,
        for_whom: owner,
        place: at_place,
        settings: SettingsInForce::default(),
        at: now,
        act: Id::of(Purpose::new("test.act"), &[b"read"]),
        scope: ScopeValue::nothing(owner.id, now),
    };

    let foreign = scoped_read(
        Read {
            revision: Some(saved.digest),
        },
        &cx_for(there),
        &raw,
    )
    .unwrap();
    assert_eq!(foreign.plan, None);
    assert!(foreign.proposal_order.is_empty());
    assert_eq!(
        (
            foreign.proposed_bytes,
            foreign.wanted_bytes,
            foreign.held_bytes
        ),
        (0, 0, 0)
    );
    assert_eq!(foreign.budget_bytes, None);
    assert_eq!(foreign.budget, "not set");

    let local = scoped_read(
        Read {
            revision: Some(saved.digest),
        },
        &cx_for(here),
        &raw,
    )
    .unwrap();
    assert_eq!(local.plan.unwrap().digest, saved.digest);
}

#[test]
fn lead_can_tighten_but_not_retarget_or_remove_protections_or_owner_references() {
    let mut v = installed();
    let lead = v.let_in("Lead", None);
    refused(v.call_as(&lead.key, READ, &Read::default(), place()));
    v.give(
        Holder::person(lead.person),
        None,
        &[READ, PUT],
        Reach::At(place()),
    );
    v.give(
        Holder::person(lead.person),
        None,
        &[Name::new("setting.set")],
        Reach::Vault,
    );
    v.never_ask_for_reversible_work();
    let widen = v.set_signed(Some(lead.key), BUDGET, Value::Int(100));
    assert_eq!(refused(widen).word.as_str(), "setting.risky_needs_owner");

    let mut p = plan();
    let mut second = entry("second");
    second.proposal_rank = Some(2);
    second.owner_take = Some("note:decision-1 (owner approved)".into());
    p.entries.push(second);
    let put = |v: &mut Vault, p: &Put| v.call_as(&lead.key, PUT, p, place());
    // Lead cannot mint owner_take on an initial plan.
    assert_eq!(refused(put(&mut v, &p)).word, OWNER_REQUIRED);

    let first: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(first.digest);
    p.entries[0].protected = true;
    p.entries[1].protected = true;
    p.entries[1].rationale = "updated lead rationale while keeping owner_take".into();
    p.floor_bytes += 1;
    let next: PutResult = v.done_by(Some(lead.key), PUT, &p, place());
    p.expected = Some(next.digest);

    // Lead may also update non-owner fields on a protected entry as long as protected stays true.
    p.entries[0].rationale = "still protected, new note".into();
    let next2: PutResult = v.done_by(Some(lead.key), PUT, &p, place());
    p.expected = Some(next2.digest);

    let edits: &[fn(&mut Put)] = &[
        |p| p.floor_bytes -= 1,
        |p| p.entries[0].protected = false,
        |p| p.entries[1].protected = false,
        |p| p.entries.remove(0).let_drop(),
        |p| p.entries.truncate(1),
        |p| p.entries[1].owner_take = Some("note:other".into()),
        |p| p.entries[1].owner_take = None,
        |p| p.entries[0].owner_take = Some("note:forged".into()),
        |p| {
            let mut added = entry("third");
            added.proposal_rank = Some(3);
            added.owner_take = Some("note:forged-new".into());
            p.entries.push(added);
        },
    ];
    for edit in edits {
        let mut changed = p.clone();
        edit(&mut changed);
        assert_eq!(refused(put(&mut v, &changed)).word, OWNER_REQUIRED);
    }
    let list: List = v.done_by(Some(lead.key), READ, &Read::default(), place());
    let saved = list.plan.unwrap();
    assert_eq!(saved.author, Holder::person(lead.person).id);
    assert_eq!(saved.entries, p.entries);
    assert_eq!(saved.digest, next2.digest);
}

// Guards against a nested body writing an owner take inside the owner's act.
#[test]
fn an_inner_call_cannot_write_an_owner_take_even_when_the_owner_started_the_call() {
    use proofs_host::calling_pack::{CALL, Called, calling};
    let (caller, caller_body) = calling(PUT);
    let build = proofs_host::Build::default()
        .with_pack(declaration(), body())
        .with_pack(caller.clone(), caller_body);
    let mut v = Vault::open(build);
    v.install(&declaration());
    v.install(&caller);
    v.never_ask_for_reversible_work();
    let mut p = plan();
    p.entries[0].owner_take = Some("note:owner".into());
    let result: Called = v.owner(CALL, &p, place());
    assert_eq!(
        result.refused.as_deref(),
        Some(OWNER_REQUIRED.as_str()),
        "a nested call is not the owner's decision: {result:?}"
    );
    assert_eq!(
        v.owner::<_, List>(READ, &Read::default(), place()).plan,
        None,
        "no revision was written"
    );
}

// Guards against a plan proposing bytes past the owner's library budget cap.
#[test]
fn a_put_past_the_owners_byte_cap_is_refused() {
    let mut v = installed();
    let mut p = plan();
    let saved: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(saved.digest);
    let answer = v.set(None, BUDGET, Value::Int(10));
    v.done_or_confirmed(answer, &Name::new("setting.set"));
    assert_eq!(
        refused(v.owner_answer(PUT, &p, place())).word,
        INVALID_PLAN,
        "the proposed bytes exceed the cap"
    );
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(
        list.plan.unwrap().digest,
        saved.digest,
        "the refused put wrote no revision"
    );
}

trait LetDrop {
    fn let_drop(self);
}

impl<T> LetDrop for T {
    fn let_drop(self) {}
}

#[test]
fn invalid_input_never_moves_the_head() {
    let mut v = installed();
    let mut p = plan();
    let first: PutResult = v.owner(PUT, &p, place());
    assert_eq!(
        refused(v.owner_answer(PUT, &p, place())).word,
        STALE_REVISION
    );
    p.expected = Some(first.digest);
    let edits: &[fn(&mut Entry)] = &[
        |e| e.choice_id = None,
        |e| e.original.size_bytes = None,
        |e| e.original.size_bytes = Some(0),
        |e| e.proposal_rank = None,
        |e| e.hub = Hub::NoWeights,
        |e| e.original.revision = "**".into(),
        |e| e.alternative = Some("example/**".into()),
        |e| e.owner_take = Some("file:///owner".into()),
        |e| e.owner_take = Some("/etc/passwd".into()),
        |e| e.owner_take = Some("../owner-note".into()),
        |e| e.destination = Some("../elsewhere".into()),
        |e| e.destination = Some("/absolute".into()),
        |e| e.destination = Some("a//b".into()),
        |e| e.destination = Some("models/a..b".into()),
        |e| e.destination = Some("models/".into()),
        |e| e.alternative = Some("https://login@example.invalid/model".into()),
        |e| e.held_description = Some("line\nbreak".into()),
        |e| e.rationale = "bad\rline".into(),
        |e| e.rationale = "bad\0nul".into(),
        |e| e.rationale = "bad\x1besc".into(),
        |e| e.evidence = "x".repeat(5000),
    ];
    for edit in edits {
        let mut changed = p.clone();
        edit(&mut changed.entries[0]);
        assert_eq!(
            refused(v.owner_answer(PUT, &changed, place())).word,
            INVALID_PLAN
        );
    }
    let mut duplicate = entry("first");
    duplicate.proposal_rank = Some(2);
    let mut overflow = entry("large");
    overflow.proposal_rank = Some(2);
    overflow.original.size_bytes = Some(u64::MAX);
    for extra in [duplicate, overflow] {
        let mut changed = p.clone();
        changed.entries.push(extra);
        assert_eq!(
            refused(v.owner_answer(PUT, &changed, place())).word,
            INVALID_PLAN
        );
    }
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(list.plan.unwrap().digest, first.digest);
}

#[test]
fn references_and_names_are_bounded_and_untrusted_in_every_build() {
    use core_pack_api::body::MODEL_NAME_BYTES;
    let mut v = installed();
    let mut p = plan();
    let e = &mut p.entries[0];
    e.choice_id = Some("x".repeat(MODEL_NAME_BYTES));
    e.alternative = Some("official mirror (apache-2.0)".into());
    e.owner_take = Some("#1: decision, owner's take".into());
    e.original.format = "gguf, q4_k_m".into();
    e.evidence = "é".repeat(2048);
    e.smaller = Some(Build {
        size_bytes: Some(10),
        repo: "example/smaller".into(),
        ..e.original.clone()
    });
    let first: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(first.digest);
    let changes: &[fn(&mut Entry)] = &[
        |e| e.choice_id.as_mut().unwrap().push('x'),
        |e| e.choice_id = Some("a..b".into()),
        |e| e.evidence.push('x'),
        |e| e.smaller.as_mut().unwrap().size_bytes = None,
        |e| e.smaller.as_mut().unwrap().size_bytes = Some(0),
        |e| e.smaller.as_mut().unwrap().repo = "a/b/c".into(),
        |e| e.smaller.as_mut().unwrap().revision = "/abs/rev".into(),
        |e| e.smaller.as_mut().unwrap().revision = "a//b".into(),
        |e| e.alternative = Some("models/?".into()),
        |e| e.alternative = Some("models/[a-z]".into()),
        |e| e.alternative = Some("models/{a,b}".into()),
        |e| e.rationale = "hf_12345678".into(),
        |e| e.rationale = "hf_AbCdEfGh".into(),
        |e| e.rationale = "hf_secret".into(),
        |e| e.rationale = "Authorization: Bearer abc".into(),
        |e| e.rationale = "Authorization: Basic dXNlcjpwYXNz".into(),
        |e| e.rationale = "sk-ant-api03-secret".into(),
        |e| e.smaller.as_mut().unwrap().format = "*".into(),
        |e| e.original.repo = "{}".into(),
        |e| e.destination = Some("models/./file".into()),
        |e| e.destination = Some("models./file".into()),
        |e| e.destination = Some("models/%2e%2e".into()),
        |e| e.destination = Some("C:\\models".into()),
        |e| e.destination = Some("models/?".into()),
        |e| e.alternative = Some("https://example.invalid/model?token=x".into()),
        |e| e.alternative = Some("./local/model".into()),
        |e| e.alternative = Some("~/models/x".into()),
        |e| e.alternative = Some("C:/models/x".into()),
        |e| e.owner_take = Some(" ".into()),
        |e| e.held_description = Some("Password : test".into()),
        |e| e.evidence = "a\u{2060}b".into(),
        |e| e.rationale = "API-Key: value".into(),
        |e| e.classification = "x\u{202e}y".into(),
    ];
    for change in changes {
        let mut bad = p.clone();
        change(&mut bad.entries[0]);
        assert_eq!(
            refused(v.owner_answer(PUT, &bad, place())).word,
            INVALID_PLAN
        );
    }
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(list.plan.unwrap().digest, first.digest);
}

#[test]
fn benign_references_formats_revisions_and_no_weights_metadata_are_accepted() {
    let mut v = installed();
    let mut first = entry("family/chat@v2");
    first.destination = Some("models/family/chat@v2".into());
    first.original.repo = "org/hf_model".into();
    first.original.revision = "refs/heads/main".into();
    first.original.format = "GGUF / Q4_K_M".into();
    first.alternative = Some("https://huggingface.co/org/hf_model?download=true".into());
    first.owner_take = Some("authorization: owner-1".into());
    first.evidence = "hf_hub card (https://example.invalid/model@v1)".into();
    first.rationale = "fast token: throughput".into();

    let mut tied = entry("second");
    tied.proposal_rank = Some(1);
    tied.original.size_bytes = Some(15);

    let mut paper = entry("paper");
    paper.hub = Hub::NoWeights;
    paper.original.revision = String::new();
    paper.original.format = String::new();
    paper.original.size_bytes = Some(999);
    paper.proposed = false;
    paper.proposal_rank = None;

    let mut unlabelled_a = entry("ua");
    unlabelled_a.choice_id = None;
    unlabelled_a.destination = None;
    unlabelled_a.proposed = false;
    unlabelled_a.proposal_rank = None;
    unlabelled_a.original.repo = "org/shared".into();
    unlabelled_a.original.revision = "v1".into();
    unlabelled_a.original.format = "gguf".into();
    unlabelled_a.original.size_bytes = Some(7);

    let mut unlabelled_b = unlabelled_a.clone();
    unlabelled_b.original.format = "safetensors".into();
    unlabelled_b.original.size_bytes = Some(9);

    let p = Put {
        expected: None,
        source: "hf_catalogue".into(),
        floor_bytes: 0,
        entries: vec![first, tied, paper, unlabelled_a, unlabelled_b],
    };
    let saved: PutResult = v.owner(PUT, &p, place());
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(list.plan.as_ref().unwrap().digest, saved.digest);
    assert_eq!(list.proposal_order, vec!["family/chat@v2", "second"]);
    assert_eq!(
        (list.proposed_bytes, list.wanted_bytes, list.held_bytes),
        (35, 51, 0)
    );
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 980b90c4796127cfe9458ef1b88cb54b48d9934d2344599e560989a315f021c7",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
