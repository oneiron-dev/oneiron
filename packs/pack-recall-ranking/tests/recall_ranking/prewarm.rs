use crate::set_up::{Changed, capture_runs, home, light, opened, record, record_at, served};
use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Moment, Place, Sight, Window};
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{AskArgs, PrewarmArgs, PrewarmReply, Reply};
use pack_recall_ranking::prewarm::*;
use pack_recall_ranking::{keys, run_of, verbs};
use proofs_host::{
    Reach, Vault, decode, done,
    models::{call_of_a_person, id},
    openings::at,
};
use std::collections::BTreeSet;
use std::sync::Mutex;

// Inserts prune the process-wide cache. Do not advance an independent vault clock
// past expiry in the middle of another test's warm/ask pair.
static CACHE_CLOCK: Mutex<()> = Mutex::new(());

fn warm_at(v: &mut Vault, who: KeyHandle, place: Place, call: &str, draft: &str) -> PrewarmReply {
    let args = PrewarmArgs {
        draft: draft.into(),
        effort: Some("light".into()),
        ..PrewarmArgs::default()
    };
    let answer = v.call_named(call, &who, verbs::PREWARM, at(place, &args), place);
    let (bytes, receipt) = done(answer, &verbs::PREWARM);
    assert!(receipt.changed.is_empty(), "{:?}", receipt.changed);
    decode(&bytes)
}

fn warm(v: &mut Vault, who: KeyHandle, call: &str, draft: &str) -> PrewarmReply {
    warm_at(v, who, home(), call, draft)
}

fn search_at(v: &mut Vault, who: KeyHandle, place: Place, call: &str, args: &AskArgs) -> Reply {
    let answer = v.call_named(call, &who, verbs::ASK, at(place, args), place);
    let (bytes, receipt) = done(answer, &verbs::ASK);
    let reply: Reply = decode(&bytes);
    if let Some(run) = reply.run {
        assert_eq!(run, run_of(receipt.call.0));
    }
    reply
}

fn search(v: &mut Vault, who: KeyHandle, call: &str, args: &AskArgs) -> Reply {
    search_at(v, who, home(), call, args)
}

#[test]
fn b17_prewarm_warms_ram_cache_and_serves_exact_and_overlap_hits() {
    let mut v = opened();
    let draft = "find heron notes along the river";
    let key = record(&mut v, "river", draft);
    let who = v.let_in("reader", Some(home())).key;
    capture_runs(&mut v);
    let _clock = CACHE_CLOCK.lock().unwrap();
    assert_eq!(
        warm(&mut v, who, "short", "  heron  ?!!! "),
        PrewarmReply {
            skipped_short: true,
            normalized_len: 5,
            ..PrewarmReply::default()
        }
    );
    let first = warm(&mut v, who, "draft", draft);
    assert!(first.warmed && !first.cache_hit);
    assert_eq!(first.candidate_rows, 1);
    let exact = "Find HERON notes along the river?!.";
    assert!(warm(&mut v, who, "repeat", exact).cache_hit);
    let edited = "find heron notes along the river today";
    // A fresh run belongs to the ask's receipt, not the act that warmed the draft.
    for (call, question) in [("exact", exact), ("overlap", edited)] {
        let reply = search(&mut v, who, call, &light(question));
        assert_eq!(reply.rows.len(), 1);
        assert_eq!(reply.rows[0].key, key);
        assert!(reply.run.is_some());
        // A live light ask has no explicit plan. The local word plan proves reuse.
        let plan = reply.plan.expect("the local word plan on a warm hit");
        assert_eq!(plan.name, verbs::PREWARM.as_str());
    }
    let mut custom = light(draft);
    custom.spread_stretches = Some(2);
    assert!(search(&mut v, who, "custom", &custom).plan.is_none());
}

#[test]
fn b17_prewarm_isolates_readers_and_invalidates_on_ttl_or_row_change() {
    let mut v = opened();
    let draft = "winter nesting grounds of the kingfisher";
    let key = record(&mut v, "winter", draft);
    let second = record(
        &mut v,
        "lake",
        "winter kingfisher nesting grounds by the lake",
    );
    let reader = v.let_in("winter reader", Some(home()));
    let other = v.let_in("other reader", Some(home()));
    let args = light(draft);
    let _clock = CACHE_CLOCK.lock().unwrap();
    assert_eq!(warm(&mut v, reader.key, "warm", draft).candidate_rows, 2);
    let separate = search(&mut v, other.key, "other", &args);
    assert_eq!(separate.rows.len(), 2);
    assert!(
        separate.plan.is_none(),
        "even a reader of the same row must miss"
    );
    let hit = search(&mut v, reader.key, "hit", &args);
    assert!(hit.plan.is_some());
    v.machine.later(DEFAULT_TTL_MS + 1);
    assert!(search(&mut v, reader.key, "expired", &args).plan.is_none());
    let refreshed = warm(&mut v, reader.key, "refresh", draft);
    assert!(!refreshed.cache_hit);
    assert_eq!(refreshed.candidate_rows, 2);

    // Adding a readers list changes the version. Even a named reader no longer finds the
    // row in the word index. The overlap hit must fall back for the entire reply.
    let old = hit.rows.iter().find(|row| row.key == key).unwrap();
    v.hold_rows(
        std::slice::from_ref(&key),
        Readers::named([reader.person.0]),
    );
    let edited = light("winter nesting grounds of the kingfisher today");
    let updated = search(&mut v, reader.key, "updated", &edited);
    assert!(updated.plan.is_none());
    assert!(updated.rows.iter().any(|row| row.key == second));
    // A live light plan may add the changed row by recency, but never its old version.
    assert!(
        !updated
            .rows
            .iter()
            .any(|row| row.key == key && row.version == old.version)
    );
    assert_eq!(warm(&mut v, reader.key, "rewarm", draft).candidate_rows, 1);
    v.hold_rows(&[key, second], Readers::named([other.person.0]));
    assert!(search(&mut v, reader.key, "hidden", &args).rows.is_empty());
}

#[test]
fn b17_fix_hold_prewarm_hits_across_clock_ticks_until_ttl_and_expires_after() {
    let mut v = opened();
    let [alpha, beta] = [facet("alpha"), facet("beta")];
    let draft = "find curlew notes along the marsh";
    let exact = "  Find CURLEW notes along the marsh?!. ";
    let edited = "find curlew notes along the marsh today";
    let alpha_only_draft = "spotted osprey tracks near quiet creek";

    let alpha_key = record_at(&mut v, "curlew-alpha", draft, alpha);
    let beta_key = record_at(
        &mut v,
        "curlew-beta",
        "curlew marsh notes along the hidden bay",
        beta,
    );
    let alpha_only_key = record_at(&mut v, "osprey-alpha", alpha_only_draft, alpha);

    let reader = v.let_in("ttl-reader", None);
    let reader_holder = Holder::person(reader.person);
    v.give(reader_holder, Some(roles::MEMBER), &[], Reach::At(alpha));
    let wide_grant = v.grant(reader_holder, Some(roles::MEMBER), &[], Reach::At(home()));
    let other_narrow = v.let_in("ttl-other-narrow", Some(alpha));
    let other_wide = v.let_in("ttl-other-wide", Some(home()));

    let _clock = CACHE_CLOCK.lock().unwrap();

    let t0 = v.now();
    let prime =
        |v: &mut Vault, call: &str, question: &str| warm_at(v, reader.key, alpha, call, question);
    let check = |v: &mut Vault, who, call: &str, question: &str, hits: Option<usize>| {
        let reply = search_at(v, who, alpha, call, &light(question));
        let name = reply.plan.as_ref().map(|p| p.name.as_str());
        assert_eq!(name, hits.map(|_| "recall.prewarm"), "{call}");
        if let Some(n) = hits {
            assert_eq!(reply.rows.len(), n, "{call}");
        }
        let rows = served(&reply);
        let expected = if question == alpha_only_draft {
            &alpha_only_key
        } else {
            &alpha_key
        };
        assert!(rows.contains(&expected), "{call}");
        rows.contains(&&beta_key)
    };
    let first = prime(&mut v, "ttl-warm", draft);
    assert!(first.warmed && !first.cache_hit);
    assert_eq!(first.candidate_rows, 2);
    v.machine.later(1000);
    assert_eq!(v.now(), t0 + 1000);
    let repeat = prime(&mut v, "ttl-1s-repeat", exact);
    assert!(repeat.warmed && repeat.cache_hit);
    assert_eq!(repeat.candidate_rows, 2);
    assert!(check(&mut v, reader.key, "ttl-1s-exact", exact, Some(2)));
    for (reader, call, sees_beta) in [
        (other_narrow, "ttl-1s-other-narrow", false),
        (other_wide, "ttl-1s-other-wide", true),
    ] {
        assert_eq!(
            check(&mut v, reader.key, call, draft, None),
            sees_beta,
            "{call}"
        );
    }
    for (elapsed, call, question, hits) in [
        (10000, "ttl-10s-overlap", edited, Some(2)),
        (DEFAULT_TTL_MS, "ttl-boundary", draft, Some(2)),
        (DEFAULT_TTL_MS + 1, "ttl-expired", draft, None),
    ] {
        v.machine.later(t0 + elapsed - v.now());
        assert_eq!(v.now(), t0 + elapsed);
        assert!(check(&mut v, reader.key, call, question, hits));
    }

    let t2 = v.now();
    assert_eq!(prime(&mut v, "narrow-warm-both", draft).candidate_rows, 2);
    assert_eq!(
        prime(&mut v, "narrow-warm-alpha", alpha_only_draft).candidate_rows,
        1
    );
    v.machine.later(500);
    assert!(!check(
        &mut v,
        reader.key,
        "narrow-hit-alpha",
        alpha_only_draft,
        Some(1),
    ));
    v.take_back(wide_grant);
    v.machine.later(500);
    assert!(v.now() - t2 < DEFAULT_TTL_MS);
    for (call, question) in [
        ("narrow-miss-both", draft),
        ("narrow-miss-alpha", alpha_only_draft),
    ] {
        assert!(!check(&mut v, reader.key, call, question, None));
    }
}

fn facet(label: &str) -> Place {
    Place {
        facet: Axis::One(id(label)),
        ..home()
    }
}

#[test]
fn b17_fix_hold_scope_key_ignores_scope_at_but_binds_sights_and_reader() {
    use core_pack_api::decls::setting::Value;
    let mut cx = call_of_a_person(home(), 1000, Default::default());
    cx.scope.sights.push(Sight {
        place: facet("alpha"),
        window: Window {
            from: Some(Moment(100)),
            until: Some(Moment(900)),
        },
        floor: 1,
    });
    let args = light("find curlew notes along the marsh");
    let room = Some(id("room"));
    let thread = Some(id("thread"));
    let key = |cx: &ActContext| scope_key(cx, &args, room, thread);
    let base = key(&cx);
    let mut later = cx.clone();
    later.scope.at = Moment(1001);
    assert_eq!(key(&later), base);
    later.at = Moment(11000);
    later.scope.at = later.at;
    later.act = id("later");
    assert_eq!(key(&later), base);
    let mut recording = cx.clone();
    recording
        .settings
        .insert(keys::CAPTURE_RUNS, Value::Bool(true));
    assert_eq!(key(&recording), base);

    let changes: &[fn(&mut ActContext)] = &[
        |c| c.scope.reader = id("other"),
        |c| c.scope.sights[0].place = facet("beta"),
        |c| c.scope.sights[0].window.from = Some(Moment(101)),
        |c| c.scope.sights[0].window.until = None,
        |c| c.scope.sights[0].floor = 2,
        |c| {
            c.scope.sights.push(Sight {
                place: home(),
                window: Window::ALWAYS,
                floor: 0,
            })
        },
        |c| c.scope.sights.clear(),
        |c| c.actor = Holder::person(id("actor-b")),
        |c| c.for_whom = Holder::person(id("audience-b")),
        |c| c.place = facet("alpha"),
        |c| {
            c.settings.insert(keys::ROWS_DEFAULT, Value::Int(5));
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut other = cx.clone();
        change(&mut other);
        assert_ne!(key(&other), base, "context case {i}");
    }
    for other in [Some(id("other")), None] {
        assert_ne!(scope_key(&cx, &args, other, thread), base);
        assert_ne!(scope_key(&cx, &args, room, other), base);
    }
    let five = args.with(|q| q.rows = Some(5));
    assert_ne!(scope_key(&cx, &five, room, thread), base);
}

#[test]
fn b17_prewarm_normalizes_draft_and_computes_token_overlap() {
    let plain = normalize_draft("find heron notes");
    assert_eq!(normalize_draft("  Find Heron Notes?!. "), plain);
    assert_eq!(normalize_draft("FIND\tHeron\u{2003} notes ? ! "), plain);
    assert_eq!(plain.text, "find heron notes");
    assert_eq!(plain.hash, file_hash(plain.text.as_bytes()));
    let tokens = |s| normalize_draft(s).tokens;
    assert_eq!(
        tokens("Été-42,été"),
        BTreeSet::from([String::from("été"), String::from("42")])
    );
    assert_eq!(token_overlap(&tokens(""), &tokens("!")), 0.0);
    let base = tokens("find heron notes along the river");
    let close = tokens("find heron notes along the river today");
    assert_eq!(token_overlap(&base, &close), 6.0 / 7.0);
    assert!(token_overlap(&base, &close) >= OVERLAP_REUSE_THRESHOLD);
    assert!(token_overlap(&plain.tokens, &base) < OVERLAP_REUSE_THRESHOLD);
}

#[test]
fn b17_prewarm_lru_ttl_eviction_and_concurrency_cap() {
    let cx = call_of_a_person(home(), 10, Default::default());
    let args = light("find heron notes along the river today");
    let scope = scope_key(&cx, &args, None, None);
    let mut cache = PrewarmCache::new(2, DEFAULT_TTL_MS);
    let a = normalize_draft("find heron notes along the river today");
    let b = normalize_draft("find heron notes along the river");
    let c = normalize_draft("summer in the mountains");
    let at = Moment(10);
    for draft in [&a, &b] {
        cache.insert(scope.clone(), draft.clone(), Reply::default(), at);
    }
    let reordered = normalize_draft("today find heron notes along the river");
    assert!(matches!(
        cache.lookup(&scope, &reordered, at),
        Some(WarmHit::Overlap { overlap: 1.0, .. })
    ));
    cache.insert(scope.clone(), c, Reply::default(), at);
    // The best overlap promoted a. The evicted b can now hit only by overlap.
    assert!(matches!(
        cache.lookup(&scope, &b, at),
        Some(WarmHit::Overlap { .. })
    ));
    let other = scope_key(&cx, &args, Some(id("other")), None);
    assert!(cache.lookup(&other, &a, at).is_none());
    assert!(cache.lookup(&other, &a, Moment(25_011)).is_none());
    assert!(cache.lookup(&scope, &a, Moment(9)).is_none());
    assert!(matches!(
        cache.lookup(&scope, &a, Moment(25_010)),
        Some(WarmHit::Exact(_))
    ));
    assert!(cache.lookup(&scope, &a, Moment(25_011)).is_none());

    assert_eq!(max_prewarm_concurrency(3), 1);
    assert_eq!(bounded_prewarm_concurrency(1), 0);
    assert_eq!(bounded_prewarm_concurrency(2), 1);
    assert_eq!(bounded_prewarm_concurrency(4), 1);
    assert_eq!(bounded_prewarm_concurrency(8), 2);
    assert_eq!(bounded_prewarm_concurrency(16), 4);
    let gate = PrewarmGate::new(max_prewarm_concurrency(DEFAULT_MAX_READERS));
    let mut held: Vec<_> = (0..4).map(|_| gate.try_acquire().unwrap()).collect();
    assert!(gate.try_acquire().is_none());
    drop(held.pop());
    assert!(gate.try_acquire().is_some());
    gate.set_cap(1);
    assert_eq!(gate.cap(), 1);
    gate.set_cap(0);
    assert_eq!(gate.cap(), 0);
    assert!(gate.try_acquire().is_none());

    // P2-4: older snapshot seq must never overwrite a live newer snapshot seq.
    let mut seq_cache = PrewarmCache::new(4, DEFAULT_TTL_MS);
    let draft_seq = normalize_draft("monotonic seq freshness test draft");
    let expected_run = run_of(id("seq10"));
    let mut newer = Reply::default();
    newer.run = Some(expected_run);
    seq_cache.insert_at_seq(scope.clone(), draft_seq.clone(), newer, at, 10);
    seq_cache.insert_at_seq(scope.clone(), draft_seq.clone(), Reply::default(), at, 5);
    match seq_cache.lookup(&scope, &draft_seq, at) {
        Some(WarmHit::Exact(reply)) => {
            assert_eq!(reply.run, Some(expected_run), "older seq=5 must not overwrite newer seq=10");
        }
        other => panic!("expected exact hit with newer seq=10 reply, got {other:?}"),
    }
}

#[test]
fn prewarm_enforces_bounded_deadline_and_never_caches_partial_reply() {
    use core_gate::types::SteadyClock;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    // Strictly non-decreasing SteadyClock (P2-6): advances on demand and never moves backwards.
    struct MonotonicStepClock {
        now: AtomicU64,
        jump_after_calls: AtomicU64,
        calls: AtomicU64,
        jump_delta: AtomicU64,
    }
    impl MonotonicStepClock {
        fn arm_jump(&self, after_calls: u64, delta_us: u64) {
            self.calls.store(0, Ordering::Release);
            self.jump_delta.store(delta_us, Ordering::Release);
            self.jump_after_calls.store(after_calls, Ordering::Release);
        }
        fn disarm(&self) {
            self.jump_after_calls.store(u64::MAX, Ordering::Release);
        }
    }
    impl SteadyClock for MonotonicStepClock {
        fn micros(&self) -> u64 {
            let n = self.calls.fetch_add(1, Ordering::AcqRel);
            let threshold = self.jump_after_calls.load(Ordering::Acquire);
            if n == threshold {
                let delta = self.jump_delta.load(Ordering::Acquire);
                return self.now.fetch_add(delta, Ordering::AcqRel) + delta;
            }
            self.now.load(Ordering::Acquire)
        }
    }

    let clock = Arc::new(MonotonicStepClock {
        now: AtomicU64::new(1_000_000),
        jump_after_calls: AtomicU64::new(u64::MAX),
        calls: AtomicU64::new(0),
        jump_delta: AtomicU64::new(0),
    });
    let open_clock = clock.clone();
    let build = crate::set_up::recall_build().opening_with(move |o| {
        o.ports.steady = Some(open_clock.clone());
    });
    let mut v = crate::set_up::installed(build);
    let draft = "bounded timeout prewarm must not cache partial hits";
    let key = record(&mut v, "timeout-rec", draft);
    let who = v.let_in("timeout-reader", Some(home())).key;
    let _clock_lock = CACHE_CLOCK.lock().unwrap();

    // Case 1: Preflight jump past DEFAULT_PREWARM_DEADLINE_MS immediately after act start.
    clock.arm_jump(1, (DEFAULT_PREWARM_DEADLINE_MS + 50) * 1_000);
    let args = PrewarmArgs {
        draft: draft.into(),
        effort: Some("light".into()),
        ..PrewarmArgs::default()
    };
    let answer = v.call_named("prewarm-cut", &who, verbs::PREWARM, at(home(), &args), home());
    let (bytes, receipt) = done(answer, &verbs::PREWARM);
    let reply: PrewarmReply = decode(&bytes);
    assert!(!reply.warmed, "timed-out prewarm must not claim warmed: {reply:?}");
    assert_eq!(reply.candidate_rows, 0);
    assert!(receipt.partial, "bounded prewarm deadline must mark receipt partial");

    // Clock stays >= jumped timestamp (never moves backwards!); live ask must NOT hit cache.
    clock.disarm();
    let asked = search(&mut v, who, "ask-after-cut", &light(draft));
    assert!(asked.plan.is_none(), "timed-out prewarm must not poison cache");
    assert_eq!(asked.rows.len(), 1);
    assert_eq!(asked.rows[0].key, key);

    // Case 2: Mid-search cut past the 246 ms ask reserve (after preflight passes and ask::ask
    // enters), proving partial ask replies are never cached even if rows were found.
    let draft2 = "mid search deadline cut must never cache partial rows";
    let key2 = record(&mut v, "timeout-rec-2", draft2);
    // Allow start + preflight checks to pass, then jump 247 ms inside ask::ask!
    clock.arm_jump(5, (DEFAULT_PREWARM_DEADLINE_MS - 3) * 1_000);
    let args2 = PrewarmArgs {
        draft: draft2.into(),
        effort: Some("light".into()),
        ..PrewarmArgs::default()
    };
    let answer2 = v.call_named(
        "prewarm-mid-cut",
        &who,
        verbs::PREWARM,
        at(home(), &args2),
        home(),
    );
    let (bytes2, _) = done(answer2, &verbs::PREWARM);
    let reply2: PrewarmReply = decode(&bytes2);
    assert!(!reply2.warmed, "mid-search partial prewarm must not claim warmed: {reply2:?}");
    assert_eq!(reply2.candidate_rows, 0);
    clock.disarm();
    let asked2 = search(&mut v, who, "ask-after-mid-cut", &light(draft2));
    assert!(asked2.plan.is_none(), "mid-search partial prewarm must not poison cache");
    assert!(
        asked2.rows.iter().any(|r| r.key == key2),
        "live ask must return seeded key2: {:?}",
        asked2.rows
    );
}

#[test]
fn prewarm_without_steady_clock_skips_speculative_work_instead_of_running_unbounded() {
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, ViewRead};
    use proofs_host::{Build, Steered, Steps};

    struct NoClockCore<'a> {
        core: &'a dyn CoreCalls,
    }
    impl CoreCalls for NoClockCore<'_> {
        fn reads_end_by(&self, _: Option<u64>) -> Option<u64> {
            None
        }
        fn act_spent_micros(&self) -> Result<u64, Refusal> {
            Err(Refusal::new(
                core_pack_api::words::NO_ACT_TIME,
                "unclocked embedder has no steady clock",
            ))
        }
        fn read_as_viewer(&self, verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
            self.core.read_as_viewer(verb, input)
        }
        fn memory(&self) -> &dyn MemoryCalls {
            self.core.memory()
        }
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            self.core.call_verb(verb, input)
        }
        fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
            self.core.call_port(call, ask, bound)
        }
        fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
            self.core.fill_outcome(call)
        }
        fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
            self.core.stage_blob(bytes)
        }
        fn read_blob(
            &self,
            view: &dyn View,
            row: &RowKey,
            hash: &BlobHash,
            range: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            self.core.read_blob(view, row, hash, range)
        }
    }

    let steps = Steps::default();
    steps.next(verbs::PREWARM, |call| {
        let no_clock = NoClockCore { core: call.core };
        let mut call = call;
        call.core = &no_clock;
        call.answer()
    });
    let build = Build::default().with_pack(
        pack_recall_ranking::declaration(),
        Steered::new(pack_recall_ranking::body(), steps),
    );
    let mut v = crate::set_up::installed(build);
    let draft = "unclocked embedder must never run unbounded prewarm";
    let key = record(&mut v, "unclocked-rec", draft);
    let who = v.let_in("unclocked-reader", Some(home())).key;
    let _clock_lock = CACHE_CLOCK.lock().unwrap();

    let reply = warm(&mut v, who, "prewarm-no-clock", draft);
    assert!(
        reply.busy && !reply.warmed && reply.candidate_rows == 0,
        "prewarm without steady clock must skip speculative work: {reply:?}"
    );
    let asked = search(&mut v, who, "ask-no-clock", &light(draft));
    assert!(asked.plan.is_none(), "skipped unclocked prewarm must not populate cache");
    assert_eq!(asked.rows.len(), 1);
    assert_eq!(asked.rows[0].key, key);
}
