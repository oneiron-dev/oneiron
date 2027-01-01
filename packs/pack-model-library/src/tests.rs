use crate::catalogue::scoped_read;
use crate::copy::{COPY, DUE, VERIFY};
use crate::forms::{Build, Hub, List, Put, PutResult, Read};
use crate::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::schedule::{JobPlace, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, PlaceKind, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::{CompiledBody, FormNames};
use proofs_host::models::{Rows, call_of_a_person, id};
use proofs_host::{Vault, refused};

mod bench;
mod copies;
mod jobs;

fn place() -> Place {
    Place::whole_world(id("models"))
}

fn other_place() -> Place {
    Place::whole_world(id("other-models"))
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

#[test]
fn only_the_owner_sets_caps_and_only_the_operator_calls_approval() {
    let mut names = FormNames::default();
    forms(&mut names);
    let d = declaration();
    assert_eq!(names.against(&d), Ok(15));
    assert_eq!(d.pin(), body().pin());
    assert!(d.work.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert!(d.words.role_presets.is_empty());
    assert_eq!(d.direct_only, [JOB_APPROVE]);
    for verb in &d.verbs {
        assert_eq!(verb.power, verb.name);
        assert!(verb.ports.is_empty() && !verb.can_make_money_leave());
        let read = [READ, JOB_READ, copy::WHERE].contains(&verb.name);
        assert_eq!((verb.is_write(), verb.effects.is_empty()), (!read, read));
    }
    let [schedule] = d.jobs.as_slice() else {
        panic!("copy verification only")
    };
    assert_eq!(
        (&schedule.name, &schedule.when),
        (&VERIFY, &When::PerArming)
    );
    assert_eq!(schedule.place, JobPlace::Subject);
    assert_eq!(schedule.power.as_ref(), Some(&VERIFY));
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), [&VERIFY]);
    let kind = |name| d.kinds.iter().find(|k| k.name == name).unwrap();
    assert_eq!(kind(COPY).erased_with, [DUE]);
    assert!(kind(DUE).erased_with.is_empty());
    for key in &d.keys {
        assert!(!key.set_by.is_normal());
        assert_eq!(key.default, Value::Absent);
        assert_eq!(key.absent, Some(AbsentEnd::Loosest));
        assert_eq!(key.places, [PlaceKind::Vault]);
        let expected = if key.name == GPU_MACHINES {
            (Value::List(vec![]), CompareRule::SubsetIsStricter)
        } else {
            (Value::Int(0), CompareRule::SmallerIsStricter)
        };
        assert_eq!((key.strictest.clone(), key.rule), expected);
    }
}

#[test]
fn scoped_read_hides_revisions_from_another_place_directly() {
    let mut v = installed();
    let saved: PutResult = v.owner(PUT, &plan(), place());
    // Same unfiltered store for both reads: Gate filtering cannot mask a scope leak.
    let raw = Rows(v.stored_rows().into_iter().collect());
    let read = |place, revision| {
        let cx = call_of_a_person(place, v.now(), Default::default());
        scoped_read(Read { revision }, &cx, &raw).unwrap()
    };
    let digest = Some(saved.digest);
    assert_eq!(read(place(), digest).plan.unwrap().digest, saved.digest);
    let foreign = read(other_place(), digest);
    assert_eq!(foreign, read(other_place(), None));
    assert!(foreign.plan.is_none() && foreign.proposal_order.is_empty());
    assert_eq!(
        [
            foreign.proposed_bytes,
            foreign.wanted_bytes,
            foreign.held_bytes
        ],
        [0; 3]
    );
    assert_eq!(foreign.budget_bytes, None);
    assert_eq!(foreign.budget, "not set");
}

#[test]
fn lead_can_tighten_but_not_retarget_or_remove_protections_or_owner_references() {
    let mut v = installed();
    let lead = v.let_in("Lead", None);
    refused(v.call_as(&lead.key, READ, &Read::default(), place()));
    let holder = Holder::person(lead.person);
    v.give(holder, None, &[READ, PUT], Reach::At(place()));
    v.give(holder, None, &[Name::new("setting.set")], Reach::Vault);
    v.never_ask_for_reversible_work();
    let widen = v.set_signed(Some(lead.key), BUDGET, Value::Int(100));
    assert_eq!(refused(widen).word.as_str(), "setting.risky_needs_owner");

    let mut p = plan();
    let mut second = entry("second");
    second.proposal_rank = Some(2);
    second.owner_take = Some("note:decision-1 (owner approved)".into());
    p.entries.push(second);
    let put = |v: &mut Vault, p: &Put| v.call_as(&lead.key, PUT, p, place());
    assert_eq!(refused(put(&mut v, &p)).word, OWNER_REQUIRED);

    let first: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(first.digest);
    p.entries[0].protected = true;
    p.entries[1].protected = true;
    p.entries[1].rationale = "compare demand".into();
    p.floor_bytes += 1;
    let next: PutResult = v.done_by(Some(lead.key), PUT, &p, place());
    p.expected = Some(next.digest);

    p.entries[0].rationale = "still protected, new note".into();
    let next2: PutResult = v.done_by(Some(lead.key), PUT, &p, place());
    p.expected = Some(next2.digest);

    let edits: &[fn(&mut Put)] = &[
        |p| p.floor_bytes -= 1,
        |p| p.entries[0].protected = false,
        |p| p.entries[1].protected = false,
        |p| std::mem::drop(p.entries.remove(0)),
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
    assert_eq!(saved.author, holder.id);
    assert_eq!(saved.entries, p.entries);
    assert_eq!(saved.digest, next2.digest);
}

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
    assert_eq!(result.refused.as_deref(), Some(OWNER_REQUIRED.as_str()));
    let shown: List = v.owner(READ, &Read::default(), place());
    assert_eq!(shown.plan, None);
}

#[test]
fn a_put_past_the_owners_byte_cap_is_refused() {
    let mut v = installed();
    let mut p = plan();
    let saved: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(saved.digest);
    for (limit, total) in [(0, 20), (10, 20), (19, 20), (20, 20), (39, 40), (40, 40)] {
        if total == 40 && p.entries.len() == 1 {
            p.entries.push(Entry {
                proposal_rank: Some(2),
                ..entry("second")
            });
        }
        v.put_setting(BUDGET, Value::Int(limit));
        if limit < total {
            assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
        } else {
            let accepted: PutResult = v.owner(PUT, &p, place());
            p.expected = Some(accepted.digest);
        }
        let list: List = v.owner(READ, &Read::default(), place());
        assert_eq!(Some(list.plan.unwrap().digest), p.expected);
        assert_eq!(list.budget_bytes, Some(limit as u64));
    }
}

fn rejects(v: &mut Vault, p: &Put, edits: &[fn(&mut Entry)]) {
    for edit in edits {
        let mut bad = p.clone();
        edit(&mut bad.entries[0]);
        let why = refused(v.owner_answer(PUT, &bad, place()));
        assert_eq!(why.word, INVALID_PLAN, "{bad:?}");
    }
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(Some(list.plan.unwrap().digest), p.expected);
}

#[test]
fn invalid_input_never_moves_the_head() {
    use core_pack_api::body::MODEL_NAME_BYTES;
    let mut v = installed();
    let mut p = plan();
    let first: PutResult = v.owner(PUT, &p, place());
    assert_eq!(
        refused(v.owner_answer(PUT, &p, place())).word,
        STALE_REVISION
    );
    p.expected = Some(first.digest);
    let mut overflow = entry("large");
    overflow.original.size_bytes = Some(u64::MAX);
    for mut extra in [entry("first"), overflow] {
        extra.proposal_rank = Some(2);
        p.entries.push(extra);
        assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
        p.entries.pop();
    }
    rejects(
        &mut v,
        &p,
        &[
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
        ],
    );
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
    rejects(
        &mut v,
        &p,
        &[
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
        ],
    );
}

#[test]
fn benign_references_formats_revisions_and_no_weights_metadata_are_accepted() {
    let mut v = installed();
    let mut first = entry("family/chat@v2");
    first.original.repo = "org/hf_model".into();
    first.original.revision = "refs/heads/main".into();
    first.original.format = "GGUF / Q4_K_M".into();
    first.alternative = Some("https://huggingface.co/org/hf_model?download=true".into());
    first.owner_take = Some("authorization: owner-1".into());
    first.evidence = "hf_hub card (https://example.invalid/model@v1)".into();
    first.rationale = "fast token: throughput".into();

    let mut tied = entry("second");
    tied.original.size_bytes = Some(15);

    let paper = Entry {
        proposed: false,
        proposal_rank: None,
        hub: Hub::NoWeights,
        original: Build {
            repo: "org/paper".into(),
            revision: String::new(),
            format: String::new(),
            size_bytes: Some(999),
        },
        ..entry("paper")
    };
    let unlabelled = |format: &str, size| Entry {
        choice_id: None,
        destination: None,
        proposed: false,
        proposal_rank: None,
        original: Build {
            format: format.into(),
            size_bytes: Some(size),
            ..entry("shared").original
        },
        ..entry("shared")
    };
    let p = Put {
        source: "hf_catalogue".into(),
        floor_bytes: 0,
        entries: vec![
            first,
            tied,
            paper,
            unlabelled("gguf", 7),
            unlabelled("safetensors", 9),
        ],
        ..plan()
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
