use crate::catalogue::scoped_read;
use crate::forms::{Build, Hub, INPUT, LIST, List, Put, PutResult, QUERY, Read, SAVED};
use crate::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, Value, ValueType};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Row, RowKey, Shape, View};
use core_pack_api::{ActContext, BodyForm, CompiledBody, FormNames, SettingsInForce};
use proofs_host::{Vault, refused};
use proptest::prelude::*;
use std::collections::BTreeMap;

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
    assert_eq!(names.against(&d), Ok(4));
    assert_eq!(d.pin(), body().pin());
    assert_eq!(d.body, BodyForm::Compiled);
    assert!(d.jobs.is_empty());
    assert!(d.work.is_empty());
    assert_eq!(d.kinds.len(), 2);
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

    assert_eq!(d.keys.len(), 1);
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
        vec![INVALID_PLAN, OWNER_REQUIRED, STALE_REVISION, UNREADABLE]
    );
}

#[test]
fn owner_cap_applies_to_proposals_not_the_descriptions_or_history() {
    let mut v = installed();
    let mut p = plan();
    p.entries[0].smaller = Some(Build {
        size_bytes: Some(10),
        repo: "example/small".into(),
        ..p.entries[0].original.clone()
    });
    for cap in [10, 0] {
        let answer = v.set(None, BUDGET, Value::Int(cap));
        v.done_or_confirmed(answer, &Name::new("setting.set"));
        let list: List = v.owner(READ, &Read::default(), place());
        assert_eq!(list.budget_bytes, Some(cap as u64));
        assert_eq!(list.budget, format!("{cap} bytes"));
        if cap == 10 {
            let saved: PutResult = v.owner(PUT, &p, place());
            p.expected = Some(saved.digest);
        }
    }
    assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
    v.reopen();
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(Some(list.plan.unwrap().digest), p.expected);
    assert_eq!(list.proposed_bytes, 10);
    assert_eq!(list.wanted_bytes, 10);
    assert_eq!(list.held_bytes, 0);
}

#[test]
fn wanted_held_and_proposed_totals_follow_hub_and_smaller_rules() {
    let mut v = installed();

    let mut pub_small = entry("pub-small");
    pub_small.original.size_bytes = Some(100);
    pub_small.smaller = Some(Build {
        repo: "example/pub-small-q4".into(),
        size_bytes: Some(40),
        ..pub_small.original.clone()
    });
    pub_small.proposal_rank = Some(10);

    let mut pub_unknown_small = entry("pub-unknown-small");
    pub_unknown_small.original.size_bytes = Some(90);
    pub_unknown_small.smaller = Some(Build {
        repo: "example/pub-unknown-small".into(),
        size_bytes: None,
        ..pub_unknown_small.original.clone()
    });
    pub_unknown_small.proposed = false;
    pub_unknown_small.proposal_rank = Some(5);

    let mut gated_orig = entry("gated-orig");
    gated_orig.hub = Hub::Gated;
    gated_orig.original.size_bytes = Some(30);
    gated_orig.proposal_rank = Some(0);

    let mut gone_unheld_proposed = entry("gone-proposed");
    gone_unheld_proposed.hub = Hub::Gone;
    gone_unheld_proposed.original.size_bytes = Some(70);
    gone_unheld_proposed.smaller = Some(Build {
        repo: "example/gone-small".into(),
        size_bytes: Some(25),
        ..gone_unheld_proposed.original.clone()
    });
    gone_unheld_proposed.alternative = Some("https://mirror.example.invalid/archive/".into());
    gone_unheld_proposed.proposal_rank = Some(3);

    let mut gone_unheld = entry("gone-unheld");
    gone_unheld.hub = Hub::Gone;
    gone_unheld.original.size_bytes = Some(80);
    gone_unheld.proposed = false;
    gone_unheld.proposal_rank = None;

    let mut held_pub_with_smaller = entry("held-pub");
    held_pub_with_smaller.original.size_bytes = Some(55);
    held_pub_with_smaller.smaller = Some(Build {
        repo: "example/held-pub-small".into(),
        size_bytes: Some(15),
        ..held_pub_with_smaller.original.clone()
    });
    held_pub_with_smaller.held_description = Some("seen on nvme".into());
    held_pub_with_smaller.proposed = false;
    held_pub_with_smaller.proposal_rank = None;

    let mut held_gone = entry("held-gone");
    held_gone.hub = Hub::Gone;
    held_gone.original.size_bytes = Some(65);
    held_gone.held_description = Some("cached copy".into());
    held_gone.proposed = false;
    held_gone.proposal_rank = None;

    let mut paper = entry("paper");
    paper.hub = Hub::NoWeights;
    paper.original.size_bytes = Some(500);
    paper.held_description = Some("paper only".into());
    paper.proposed = false;
    paper.proposal_rank = None;

    let p = Put {
        expected: None,
        source: "curated-list".into(),
        floor_bytes: 0,
        entries: vec![
            pub_small,
            pub_unknown_small,
            gated_orig,
            gone_unheld_proposed,
            gone_unheld,
            held_pub_with_smaller,
            held_gone,
            paper,
        ],
    };
    let saved: PutResult = v.owner(PUT, &p, place());
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(list.budget_bytes, None);
    assert_eq!(list.budget, "not set");
    // Wanted: pub_small (40) + pub_unknown_small (0) + gated_orig (30) = 70.
    // Gone (unheld) and NoWeights do not add to wanted_bytes.
    assert_eq!(list.wanted_bytes, 70);
    // Held: held_pub_with_smaller original (55) + held_gone original (65) = 120.
    assert_eq!(list.held_bytes, 120);
    // Proposed: gated_orig (30, rank 0) + gone_unheld_proposed (25, rank 3) + pub_small (40, rank 10) = 95.
    assert_eq!(list.proposed_bytes, 95);
    assert_eq!(
        list.proposal_order,
        vec!["gated-orig", "gone-proposed", "pub-small"]
    );
    let rev = list.plan.unwrap();
    assert_eq!(rev.digest, saved.digest);
    assert_eq!(rev.entries, p.entries);
    assert_eq!(rev.author, Holder::person(v.owner_person()).id);
    assert!(rev.at > 0);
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
fn no_weights_never_counts_even_with_an_asserted_size() {
    use proptest::test_runner::TestRunner;
    let state = std::cell::RefCell::new((installed(), 0u64));
    let mut runner = TestRunner::new(ProptestConfig::with_cases(32));
    runner
        .run(&(any::<u64>(), any::<bool>()), |(size, held)| {
            let (ref mut v, ref mut seq) = *state.borrow_mut();
            *seq += 1;
            let at = Place::whole_world(Id::of(Purpose::new("test.nw"), &[&seq.to_le_bytes()]));
            let mut p = plan();
            let mut absent = entry("paper");
            absent.hub = Hub::NoWeights;
            absent.original.size_bytes = Some(size);
            absent.proposed = false;
            absent.proposal_rank = None;
            absent.held_description = held.then(|| "claimed present".into());
            p.entries.push(absent);
            let _: PutResult = v.owner(PUT, &p, at);
            let read: List = v.owner(READ, &Read::default(), at);
            prop_assert_eq!(read.plan.unwrap().entries, p.entries);
            prop_assert_eq!(
                (read.proposed_bytes, read.wanted_bytes, read.held_bytes),
                (20, 20, 0)
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn byte_totals_and_proposal_order_match_contract() {
    use proptest::test_runner::TestRunner;
    let state = std::cell::RefCell::new((installed(), 0u64));
    let strategy = (
        prop::collection::vec(0usize..4, 1..=5),
        prop::collection::vec(any::<bool>(), 5..=5),
        prop::collection::vec(any::<bool>(), 5..=5),
        prop::collection::vec(10u64..1000, 5..=5),
        prop::collection::vec(0u64..9, 5..=5),
        prop::collection::vec(any::<bool>(), 5..=5),
    );
    let mut runner = TestRunner::new(ProptestConfig::with_cases(32));
    runner
        .run(
            &strategy,
            |(hub_idx, held_flags, use_smaller, orig_sizes, small_deltas, propose_flags)| {
                let (ref mut v, ref mut seq) = *state.borrow_mut();
                *seq += 1;
                let at =
                    Place::whole_world(Id::of(Purpose::new("test.totals"), &[&seq.to_le_bytes()]));
                let hubs = [Hub::Public, Hub::Gated, Hub::Gone, Hub::NoWeights];
                let mut entries = Vec::new();
                let mut exp_wanted = 0u64;
                let mut exp_held = 0u64;
                let mut exp_proposed = 0u64;
                let mut exp_order: Vec<(u32, String)> = Vec::new();

                for (i, &h_i) in hub_idx.iter().enumerate() {
                    let hub = hubs[h_i];
                    let id = format!("m{i}");
                    let orig = orig_sizes[i];
                    let small = orig - small_deltas[i];
                    let held = held_flags[i];
                    let has_smaller = use_smaller[i];
                    let proposed = propose_flags[i] && hub != Hub::NoWeights;
                    let rank = (10 - i) as u32;
                    let mut e = entry(&id);
                    e.hub = hub;
                    e.original.size_bytes = Some(orig);
                    e.smaller = has_smaller.then(|| Build {
                        repo: format!("example/small-{i}"),
                        size_bytes: Some(small),
                        ..e.original.clone()
                    });
                    e.held_description = held.then(|| "reported".into());
                    e.proposed = proposed;
                    e.proposal_rank = proposed.then_some(rank);

                    let active = if has_smaller { small } else { orig };
                    if held && matches!(hub, Hub::Public | Hub::Gated | Hub::Gone) {
                        exp_held += orig;
                    }
                    if !held && matches!(hub, Hub::Public | Hub::Gated) {
                        exp_wanted += active;
                    }
                    if proposed {
                        exp_proposed += active;
                        exp_order.push((rank, id));
                    }
                    entries.push(e);
                }
                exp_order.sort_by_key(|(rank, _)| *rank);
                let exp_ids: Vec<String> = exp_order.into_iter().map(|(_, id)| id).collect();

                let p = Put {
                    expected: None,
                    source: "prop-check".into(),
                    floor_bytes: 0,
                    entries,
                };
                let _: PutResult = v.owner(PUT, &p, at);
                let list: List = v.owner(READ, &Read::default(), at);
                prop_assert_eq!(list.wanted_bytes, exp_wanted);
                prop_assert_eq!(list.held_bytes, exp_held);
                prop_assert_eq!(list.proposed_bytes, exp_proposed);
                prop_assert_eq!(list.proposal_order, exp_ids);
                prop_assert_eq!(list.plan.unwrap().entries, p.entries);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn cap_is_inclusive_across_all_proposals_and_a_tightening_does_not_hide_history() {
    let mut v = installed();
    let cap = i64::MAX;
    let set = v.set(None, BUDGET, Value::Int(cap));
    v.done_or_confirmed(set, &Name::new("setting.set"));
    let mut p = plan();
    p.entries[0].original.size_bytes = Some(cap as u64 - 1);
    p.entries[0].proposal_rank = Some(u32::MAX);
    let mut small = entry("second");
    small.hub = Hub::Gated;
    small.choice_id = Some("family/chat@v2".into());
    small.held_description = Some("reported but not verified".into());
    small.smaller = Some(Build {
        repo: "example/compact".into(),
        size_bytes: Some(1),
        ..small.original.clone()
    });
    p.entries.push(small);
    let first: PutResult = v.owner(PUT, &p, place());
    let exact: List = v.owner(READ, &Read::default(), place());
    assert_eq!(exact.proposal_order, ["family/chat@v2", "first"]);
    assert_eq!(exact.proposed_bytes, cap as u64);
    assert_eq!(exact.held_bytes, 20);
    assert_eq!(exact.wanted_bytes, cap as u64 - 1);
    assert_eq!(exact.plan.as_ref().unwrap().entries, p.entries);
    p.expected = Some(first.digest);
    p.entries[0].original.size_bytes = Some(cap as u64);
    assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
    assert_eq!(v.owner::<_, List>(READ, &Read::default(), place()), exact);

    let zero = v.set(None, BUDGET, Value::Int(0));
    v.done_or_confirmed(zero, &Name::new("setting.set"));
    p.entries.clear();
    let _: PutResult = v.owner(PUT, &p, place());
    let empty: List = v.owner(READ, &Read::default(), place());
    assert!(empty.plan.unwrap().entries.is_empty());
    assert!(empty.proposal_order.is_empty());
    assert_eq!(
        (empty.wanted_bytes, empty.held_bytes, empty.proposed_bytes),
        (0, 0, 0)
    );
    let past: List = v.owner(
        READ,
        &Read {
            revision: p.expected,
        },
        place(),
    );
    assert_eq!(past.plan, exact.plan);
    assert_eq!(past.budget_bytes, Some(0));
}

#[test]
fn unset_allows_the_full_byte_range_but_none_of_the_three_totals_can_wrap() {
    let mut v = installed();
    let mut p = plan();
    p.entries[0].original.size_bytes = Some(u64::MAX);
    let saved: PutResult = v.owner(PUT, &p, place());
    let full: List = v.owner(READ, &Read::default(), place());
    assert_eq!(full.budget_bytes, None);
    assert_eq!(
        (full.wanted_bytes, full.proposed_bytes),
        (u64::MAX, u64::MAX)
    );
    p.expected = Some(saved.digest);
    let mut extra = entry("more");
    extra.proposal_rank = Some(2);
    extra.held_description = Some("unverified".into());
    p.entries.push(extra);
    // Distinct description totals fit; proposals together do not.
    assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
    p.entries[1].proposed = false;
    p.entries[1].proposal_rank = None;
    for held in [true, false] {
        for e in &mut p.entries {
            e.held_description = held.then(|| "reported".into());
        }
        assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
    }
    assert_eq!(v.owner::<_, List>(READ, &Read::default(), place()), full);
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
    assert_eq!(
        v.owner::<_, List>(READ, &Read::default(), place()).plan,
        None
    );
}

#[test]
fn a_revision_is_not_a_range_and_smaller_size_is_counted_authoritatively() {
    let mut v = installed();
    let mut p = plan();
    let first: PutResult = v.owner(PUT, &p, place());
    p.expected = Some(first.digest);
    let original = p.entries[0].original.clone();
    for revision in ["v1..v2", "v1."] {
        p.entries[0].smaller = Some(Build {
            revision: revision.into(),
            repo: "example/compact".into(),
            size_bytes: Some(1),
            ..original.clone()
        });
        assert_eq!(refused(v.owner_answer(PUT, &p, place())).word, INVALID_PLAN);
    }
    let unchanged: List = v.owner(READ, &Read::default(), place());
    assert_eq!(unchanged.plan.unwrap().digest, first.digest);

    p.entries[0].smaller = Some(Build {
        revision: "refs/pr/1".into(),
        repo: "example/compact".into(),
        format: "GGUF / Q4_K_M".into(),
        size_bytes: Some(25),
    });
    let updated: PutResult = v.owner(PUT, &p, place());
    let list: List = v.owner(READ, &Read::default(), place());
    assert_eq!(list.plan.unwrap().digest, updated.digest);
    assert_eq!((list.wanted_bytes, list.proposed_bytes), (25, 25));
}

#[test]
fn malformed_binary_and_extra_fields_do_not_create_a_head() {
    use core_pack_api::ActInput;
    let mut v = installed();
    let p = plan();
    let mut truncated = postcard::to_allocvec(&p).unwrap();
    truncated.pop();
    let extended = postcard::to_allocvec(&(&p, true)).unwrap();
    for args in [truncated, extended] {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        assert_eq!(refused(v.owner_frame(PUT, frame, place())).word, UNREADABLE);
    }
    for source in ["${MODEL}", "$(model)", "token = example", "file:///plan"] {
        let mut bad = p.clone();
        bad.source = source.into();
        assert_eq!(
            refused(v.owner_answer(PUT, &bad, place())).word,
            INVALID_PLAN
        );
    }
    assert!(
        v.owner::<_, List>(READ, &Read::default(), place())
            .plan
            .is_none()
    );
}

#[test]
fn unranked_descriptions_need_no_choice_and_make_no_proposal() {
    let mut v = installed();
    let mut p = plan();
    let e = &mut p.entries[0];
    e.choice_id = None;
    e.destination = None;
    e.proposed = false;
    e.proposal_rank = None;
    e.hub = Hub::Gone;
    e.held_description = Some("reported on another machine".into());
    e.protected = true;
    let saved: PutResult = v.owner(PUT, &p, place());
    let list: List = v.owner(READ, &Read::default(), place());
    let current = list.plan.unwrap();
    assert_eq!(current.author, Holder::person(v.owner_person()).id);
    assert_eq!(current.digest, saved.digest);
    assert_eq!(current.entries, p.entries);
    assert!(list.proposal_order.is_empty());
    assert_eq!(
        (list.held_bytes, list.wanted_bytes, list.proposed_bytes),
        (20, 0, 0)
    );
    let lead = v.let_in("Lead", None);
    v.give(
        Holder::person(lead.person),
        None,
        &[PUT],
        Reach::At(place()),
    );
    v.never_ask_for_reversible_work();
    p.expected = Some(saved.digest);
    p.entries[0].choice_id = Some("retargeted".into());
    let answer = v.call_as(&lead.key, PUT, &p, place());
    assert_eq!(refused(answer).word, OWNER_REQUIRED);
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
fn lead_can_create_initial_plan_and_zero_cap_still_allows_unproposed_entries() {
    let mut v = installed();
    let lead = v.let_in("Lead", None);
    v.give(
        Holder::person(lead.person),
        None,
        &[READ, PUT],
        Reach::At(place()),
    );
    v.never_ask_for_reversible_work();

    let set = v.set(None, BUDGET, Value::Int(0));
    v.done_or_confirmed(set, &Name::new("setting.set"));

    let mut wanted_only = entry("unproposed-wanted");
    wanted_only.proposed = false;
    wanted_only.proposal_rank = None;
    wanted_only.protected = true;
    wanted_only.original.size_bytes = Some(100);

    let mut held_only = entry("held-only");
    held_only.proposed = false;
    held_only.proposal_rank = None;
    held_only.held_description = Some("seen locally".into());
    held_only.original.size_bytes = Some(250);

    let p = Put {
        expected: None,
        source: "lead-initial".into(),
        floor_bytes: 50,
        entries: vec![wanted_only, held_only],
    };
    let saved: PutResult = v.done_by(Some(lead.key), PUT, &p, place());
    let list: List = v.done_by(Some(lead.key), READ, &Read::default(), place());
    let rev = list.plan.unwrap();
    assert_eq!(rev.digest, saved.digest);
    assert_eq!(rev.author, Holder::person(lead.person).id);
    assert_eq!(rev.floor_bytes, 50);
    assert_eq!(list.budget_bytes, Some(0));
    assert_eq!(list.budget, "0 bytes");
    assert_eq!(
        (list.proposed_bytes, list.wanted_bytes, list.held_bytes),
        (0, 100, 250)
    );
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 b6f7008c07b6a3fb84d19bdaf3429951d394cfb478b58dc250a02a654847b934",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
