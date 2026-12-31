//! Named calls share one clock tick, hence one complete reader snapshot (including scope.at).

use crate::set_up::{capture_runs, home, light, opened, record};
use core_pack_api::ActInput;
use core_pack_api::rows::readers::Readers;
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{AskArgs, PrewarmArgs, PrewarmReply, Reply};
use pack_recall_ranking::prewarm::DEFAULT_TTL_MS;
use pack_recall_ranking::{run_of, verbs};
use proofs_host::{Vault, decode, done};
use std::sync::Mutex;

// Inserts prune the process-wide cache. Do not advance an independent vault clock
// past expiry in the middle of another test's warm/ask pair.
static CACHE_CLOCK: Mutex<()> = Mutex::new(());

fn frame(args: &impl serde::Serialize) -> ActInput {
    ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

fn warm(v: &mut Vault, who: KeyHandle, call: &str, draft: &str) -> PrewarmReply {
    let args = PrewarmArgs {
        draft: draft.into(),
        effort: Some("light".into()),
        ..PrewarmArgs::default()
    };
    let answer = v.call_named(call, &who, verbs::PREWARM, frame(&args), home());
    let (bytes, receipt) = done(answer, &verbs::PREWARM);
    assert!(receipt.changed.is_empty(), "{:?}", receipt.changed);
    decode(&bytes)
}

fn search(v: &mut Vault, who: KeyHandle, call: &str, args: &AskArgs) -> Reply {
    let answer = v.call_named(call, &who, verbs::ASK, frame(args), home());
    let (bytes, receipt) = done(answer, &verbs::ASK);
    let reply: Reply = decode(&bytes);
    if let Some(run) = reply.run {
        assert_eq!(run, run_of(receipt.call.0));
    }
    reply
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
