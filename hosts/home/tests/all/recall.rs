//! Performance measurements run serially and share the multilingual corpus when required.
use core_pack_api::base::hex;
use proofs_host::models::id;
use proofs_host::program::read;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Deserialize)]
pub struct Talk {
    pub english: Vec<String>,
    pub japanese: Vec<String>,
    pub questions: Vec<String>,
}

pub static TALK: LazyLock<Talk> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../fixtures/unicode_v3_talk.json")).unwrap()
});

pub(crate) fn contact(label: &str) -> Value {
    json!({
        "kind": "memory.contact", "label": label, "fields": {}, "level": 0, "written_from": [],
        "origin": id(label).to_hex().into_bytes(),
    })
}

/// The id at the end of a key, in hex: an entity's own, a claim's behind its subject's.
pub(crate) fn id_of(key: &Value) -> String {
    let key: Vec<u8> = read(&key["key"]);
    hex::encode(&key[key.len() - 33..])
}

/// A person's claim about the entity at `subject`.
pub(crate) fn claim(subject: &Value, predicate: &str, says: &str) -> Value {
    json!({
        "kind": "memory.claim", "subject": id_of(subject), "predicate": predicate, "value": says,
        "holds": {"from": null, "until": null}, "source": "UserStated", "stake": "Ordinary",
        "level": 0, "written_from": [], "origin": id(says).to_hex().into_bytes(),
    })
}

// Debug builds still exercise the whole corpus but are too slow to judge release deadlines.
pub(crate) const BUILD: &str = if cfg!(debug_assertions) {
    "debug"
} else {
    "release"
};

pub(crate) fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

#[track_caller]
pub(crate) fn under_100_ms(label: &str, took: f64) {
    assert!(
        cfg!(debug_assertions) || took < 100.0,
        "{label} took {took:.2} ms"
    );
}

pub(crate) fn percentiles(mut samples: Vec<f64>) -> (f64, f64, f64) {
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    (
        samples[n / 2],
        samples[(95 * n).div_ceil(100) - 1],
        samples[n - 1],
    )
}

pub(crate) fn report(label: &str, samples: Vec<f64>) -> f64 {
    let n = samples.len();
    let (p50, p95, max) = percentiles(samples);
    println!("{label} ({BUILD}, {n} queries) p50={p50:.2} ms, p95={p95:.2} ms, max={max:.2} ms");
    p95
}

pub(crate) fn guest_runs(log: &str) -> impl Iterator<Item = &str> {
    log.lines()
        .filter_map(|line| line.strip_prefix("host.guest: recall.ask runs=1 "))
}

/// Profile lines give times in microseconds. The optional reads field is a count.
pub(crate) fn phases(record: &str) -> impl Iterator<Item = (&str, f64)> {
    record
        .split_whitespace()
        .map(|word| word.split_once('=').expect("named phase"))
        .take_while(|(name, _)| *name != "reads")
        .map(|(name, us)| (name, us.parse::<f64>().expect("microseconds") / 1000.0))
}
