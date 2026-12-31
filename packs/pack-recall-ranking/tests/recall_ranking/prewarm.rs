use crate::set_up::{capture_runs, home, light, opened, record, record_at};
use core_gate::core_body::part_b::grant::{GrantKind, TAKE_BACK, TakeBack};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Place};
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{AskArgs, PrewarmArgs, PrewarmReply, Reply};
use pack_recall_ranking::prewarm::{
    DEFAULT_TTL_MS, OVERLAP_REUSE_THRESHOLD, normalize_draft, token_overlap,
};
use pack_recall_ranking::{run_of, verbs};
use proofs_host::{Reach, Vault, decode, done, log_place};
use std::sync::Mutex;

// Inserts prune the process-wide cache. Do not advance an independent vault clock
// past expiry in the middle of another test's warm/ask pair.
static CACHE_CLOCK: Mutex<()> = Mutex::new(());

fn frame_at(place: Place, args: &impl serde::Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

fn warm_at(v: &mut Vault, who: KeyHandle, place: Place, call: &str, draft: &str) -> PrewarmReply {
    let args = PrewarmArgs {
        draft: draft.into(),
        effort: Some("light".into()),
        ..PrewarmArgs::default()
    };
    let answer = v.call_named(call, &who, verbs::PREWARM, frame_at(place, &args), place);
    let (bytes, receipt) = done(answer, &verbs::PREWARM);
    assert!(receipt.changed.is_empty(), "{:?}", receipt.changed);
    decode(&bytes)
}

fn warm(v: &mut Vault, who: KeyHandle, call: &str, draft: &str) -> PrewarmReply {
    warm_at(v, who, home(), call, draft)
}

fn search_at(v: &mut Vault, who: KeyHandle, place: Place, call: &str, args: &AskArgs) -> Reply {
    let answer = v.call_named(call, &who, verbs::ASK, frame_at(place, args), place);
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
    let facet = |name: &[u8]| Place {
        facet: Axis::One(Id::of(Purpose::new("recall.prewarm_ttl_test"), &[name])),
        ..home()
    };
    let alpha = facet(b"alpha");
    let beta = facet(b"beta");

    let draft = "find curlew notes along the marsh";
    let exact = "  Find CURLEW notes along the marsh?!. ";
    let edited = "find curlew notes along the marsh today";
    assert!(
        token_overlap(
            &normalize_draft(draft).tokens,
            &normalize_draft(edited).tokens
        ) >= OVERLAP_REUSE_THRESHOLD
    );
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
    let wide_grant = v.give_of_kind(
        reader_holder,
        Some(roles::MEMBER),
        &[],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let other_narrow = v.let_in("ttl-other-narrow", Some(alpha));
    let other_wide = v.let_in("ttl-other-wide", Some(home()));

    let _clock = CACHE_CLOCK.lock().unwrap();

    // Warm at tick T.
    let t0 = v.now();
    let first = warm_at(&mut v, reader.key, alpha, "ttl-warm", draft);
    assert!(first.warmed && !first.cache_hit);
    assert_eq!(first.candidate_rows, 2);

    // Advance +1_000 ms: repeat prewarm hits cache, exact normalized ask hits cache,
    // and other readers (both wide and narrowed) still miss and never see another reader's rows.
    v.machine.later(1_000);
    assert_eq!(v.now(), t0 + 1_000);
    let repeat = warm_at(&mut v, reader.key, alpha, "ttl-1s-repeat", exact);
    assert!(repeat.warmed && repeat.cache_hit);
    assert_eq!(repeat.candidate_rows, 2);

    let hit_exact = search_at(&mut v, reader.key, alpha, "ttl-1s-exact", &light(exact));
    assert_eq!(
        hit_exact.plan.as_ref().expect("warm hit at +1_000 ms").name,
        verbs::PREWARM.as_str()
    );
    assert_eq!(hit_exact.rows.len(), 2);
    assert!(hit_exact.rows.iter().any(|r| r.key == alpha_key));
    assert!(hit_exact.rows.iter().any(|r| r.key == beta_key));

    let other_narrow_reply = search_at(
        &mut v,
        other_narrow.key,
        alpha,
        "ttl-1s-other-narrow",
        &light(draft),
    );
    assert!(other_narrow_reply.plan.is_none());
    assert!(other_narrow_reply.rows.iter().any(|r| r.key == alpha_key));
    assert!(!other_narrow_reply.rows.iter().any(|r| r.key == beta_key));

    let other_wide_reply = search_at(
        &mut v,
        other_wide.key,
        alpha,
        "ttl-1s-other-wide",
        &light(draft),
    );
    assert!(other_wide_reply.plan.is_none());
    assert!(other_wide_reply.rows.iter().any(|r| r.key == alpha_key));
    assert!(other_wide_reply.rows.iter().any(|r| r.key == beta_key));

    // Advance to +10_000 ms: high-overlap edited draft (>= 0.85) hits warm cache.
    v.machine.later(9_000);
    assert_eq!(v.now(), t0 + 10_000);
    let hit_overlap = search_at(&mut v, reader.key, alpha, "ttl-10s-overlap", &light(edited));
    assert_eq!(
        hit_overlap
            .plan
            .as_ref()
            .expect("warm overlap hit at +10_000 ms")
            .name,
        verbs::PREWARM.as_str()
    );
    assert_eq!(hit_overlap.rows.len(), 2);

    // Advance to exact boundary +DEFAULT_TTL_MS (+25_000 ms): still a warm hit.
    v.machine.later(DEFAULT_TTL_MS - 10_000);
    assert_eq!(v.now(), t0 + DEFAULT_TTL_MS);
    let hit_boundary = search_at(&mut v, reader.key, alpha, "ttl-boundary", &light(draft));
    assert_eq!(
        hit_boundary
            .plan
            .as_ref()
            .expect("warm hit at exact +DEFAULT_TTL_MS boundary")
            .name,
        verbs::PREWARM.as_str()
    );
    assert_eq!(hit_boundary.rows.len(), 2);

    // Advance to +(DEFAULT_TTL_MS + 1) (+25_001 ms): expires and misses by TTL.
    v.machine.later(1);
    assert_eq!(v.now(), t0 + DEFAULT_TTL_MS + 1);
    let expired = search_at(&mut v, reader.key, alpha, "ttl-expired", &light(draft));
    assert!(expired.plan.is_none());
    assert!(expired.rows.iter().any(|r| r.key == alpha_key));
    assert!(expired.rows.iter().any(|r| r.key == beta_key));

    // Narrowing the same reader's sights within TTL must change ScopeKey and miss across ticks,
    // both hiding out-of-sight rows and missing even when every cached row remains visible.
    let t2 = v.now();
    assert_eq!(
        warm_at(&mut v, reader.key, alpha, "narrow-warm-both", draft).candidate_rows,
        2
    );
    assert_eq!(
        warm_at(
            &mut v,
            reader.key,
            alpha,
            "narrow-warm-alpha",
            alpha_only_draft
        )
        .candidate_rows,
        1
    );
    v.machine.later(500);
    assert_eq!(
        search_at(
            &mut v,
            reader.key,
            alpha,
            "narrow-hit-alpha",
            &light(alpha_only_draft)
        )
        .plan
        .as_ref()
        .expect("warm hit before narrowing sights")
        .name,
        verbs::PREWARM.as_str()
    );

    let take_back = v.owner_answer(TAKE_BACK, &TakeBack { grant: wide_grant }, log_place());
    v.done_or_confirmed(take_back, &TAKE_BACK);
    v.machine.later(500);
    assert!(v.now() - t2 < DEFAULT_TTL_MS);

    let narrowed_both = search_at(&mut v, reader.key, alpha, "narrow-miss-both", &light(draft));
    assert!(narrowed_both.plan.is_none());
    assert!(narrowed_both.rows.iter().any(|r| r.key == alpha_key));
    assert!(!narrowed_both.rows.iter().any(|r| r.key == beta_key));

    let narrowed_alpha = search_at(
        &mut v,
        reader.key,
        alpha,
        "narrow-miss-alpha",
        &light(alpha_only_draft),
    );
    assert!(narrowed_alpha.plan.is_none());
    assert!(narrowed_alpha.rows.iter().any(|r| r.key == alpha_only_key));
    assert!(!narrowed_alpha.rows.iter().any(|r| r.key == beta_key));
}
