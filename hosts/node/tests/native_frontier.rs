#[path = "../src/clock/record.rs"]
mod record;

use record::{Decision, NativeState, NativeStep, Request, Store, Time, create_dir, read_events};
use std::fs;
use std::io::Result;
use tempfile::TempDir;

struct Clock(TempDir);

impl Clock {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        create_dir(&root.path().join("v")).unwrap();
        Self(root)
    }

    fn open(&self) -> Result<Store> {
        Store::open_clock(self.0.path(), "v", "w", "r")
    }
}

fn at(ms: u64) -> Time {
    Time {
        elapsed_ms: ms,
        wall_ms: ms,
        boot_id: "boot".into(),
    }
}

fn request(session: &str, prior_takes: u64) -> Request {
    Request {
        session: session.into(),
        call: format!("take-{session}"),
        lead: "p".into(),
        carrier: "c".into(),
        due_token: session.into(),
        reason: "due".into(),
        prior_takes,
        gap_s: 60,
        per_hour: 1,
        busy: false,
    }
}

fn begin(store: &mut Store, session: &str, prior: u64, ms: u64) {
    let req = request(session, prior);
    assert_eq!(store.admit(&req, at(ms)).unwrap(), Decision::Admit);
    store
        .won(session, prior + 1, &format!("win-{session}"), "due")
        .unwrap();
    store.start(session, at(ms)).unwrap();
}

fn step(session: &str, ordinal: u64, operation: &str, after: Option<&str>) -> NativeStep {
    NativeStep {
        vault: "v".into(),
        resident: "p".into(),
        session: session.into(),
        turn: Some("u".into()),
        order: Some("order".into()),
        attempt: Some(2),
        ordinal,
        operation: operation.into(),
        tool: (operation == "import").then(|| "tool-a".into()),
        input: [1; 32],
        policy: [2; 32],
        call: format!("effect-{session}-{ordinal}"),
        after: after.map(String::from),
    }
}

// The effect owner survives controller restarts. Reading a receipt cannot post.
#[derive(Default)]
struct Effects(Vec<(NativeStep, NativeState)>);

impl Effects {
    fn dispatch(
        &mut self,
        store: &mut Store,
        step: &NativeStep,
        result: NativeState,
    ) -> Result<()> {
        store.native_step(step, None)?;
        assert_eq!(read_events(&store.dir, "v", "w")?, store.events());
        self.0.push((step.clone(), result));
        Ok(())
    }

    fn observe(&self, store: &mut Store, step: &NativeStep) -> Result<()> {
        store.native_step(
            step,
            Some(&|original| {
                assert_eq!(original, step);
                self.0
                    .iter()
                    .rev()
                    .find(|(s, _)| s.call == original.call)
                    .cloned()
            }),
        )
    }
}

fn bytes(store: &Store) -> Vec<u8> {
    fs::read(store.dir.join("events.jsonl")).unwrap()
}

fn recover_twice(store: &mut Store, session: &str) {
    assert!(store.recover(None).unwrap());
    let saved = bytes(store);
    assert!(store.recover(None).unwrap());
    assert_eq!(bytes(store), saved);
    let ends: Vec<_> = store
        .events()
        .iter()
        .filter(|e| e["kind"] == "end" && e["session"] == session)
        .collect();
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0]["call"], format!("take-{session}"));
    assert_eq!(ends[0]["outcome"], "unknown");
}

fn unmatched() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    let edit = step("a", 1, "import", None);
    assert!(store.native_step(&edit, None).is_err());
    begin(&mut store, "a", 0, 0);
    assert!(clock.open().is_err());
    store.native_step(&edit, None).unwrap();
    assert!(store.native_step(&edit, None).is_err());
    assert!(store.close("a", "success", Some(0), None, Some(1)).is_err());
    drop(store);

    let mut store = clock.open().unwrap();
    let saved = bytes(&store);
    assert!(Effects::default().observe(&mut store, &edit).is_err());
    assert!(store.native_step(&edit, None).is_err());
    assert_eq!(bytes(&store), saved);
    recover_twice(&mut store, "a");
    assert_eq!(store.native_fold("p", "a").unwrap(), [(edit, None)]);
    assert!(store.native_fold("other", "a").unwrap().is_empty());
    assert!(store.native_fold("p", "other").unwrap().is_empty());
    begin(&mut store, "b", 1, 3_600_000);
    assert!(
        store
            .native_step(&step("b", 1, "import", None), None)
            .is_err()
    );
    assert!(
        store
            .native_step(&step("b", 2, "close", Some("guess")), None)
            .is_err()
    );
}

fn interleaved() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    begin(&mut store, "old", 0, 0);
    store
        .close("old", "success", Some(0), None, Some(5))
        .unwrap();
    let old = bytes(&store);
    let start = 4_000_000;
    begin(&mut store, "a", 1, start);
    let edit = step("a", 1, "import", None);
    let applied = NativeState::Applied {
        effect: "patch".into(),
        next: "checked".into(),
    };
    let mut effects = Effects::default();
    effects
        .dispatch(&mut store, &edit, applied.clone())
        .unwrap();
    let mut poll = request("b", 2);
    poll.busy = true;
    assert_eq!(store.admit(&poll, at(start + 5)).unwrap(), Decision::Busy);
    let busy = store.events().last().unwrap().clone();
    assert_eq!(busy["rule"], "busy");
    effects.observe(&mut store, &edit).unwrap();
    let saved = bytes(&store);
    assert!(saved.starts_with(&old));
    drop(store);

    let mut store = clock.open().unwrap();
    assert_eq!(
        store.native_fold("p", "a").unwrap(),
        [(edit.clone(), Some(applied))]
    );
    effects.observe(&mut store, &edit).unwrap();
    assert_eq!(bytes(&store), saved);
    recover_twice(&mut store, "a");
    assert!(store.events().contains(&busy));
    assert_eq!(
        store
            .events()
            .iter()
            .filter(|e| e["kind"] == "start" && e["session"] == "a")
            .count(),
        1
    );
    poll.busy = false;
    assert_eq!(store.admit(&poll, at(start + 999)).unwrap(), Decision::Gap);
    let gap = store.events().last().unwrap();
    assert_eq!(gap["rule"], "gap");
    assert_eq!(gap["observed"], 999);
    assert_eq!(gap["eligible_ms"], start + 60_000);
    assert_eq!(
        store.admit(&poll, at(start + 60_000)).unwrap(),
        Decision::Cap
    );
    let cap = store.events().last().unwrap();
    assert_eq!(cap["rule"], "cap");
    assert_eq!(cap["observed"], 2);
    assert_eq!(cap["eligible_ms"], start + 3_600_000);
    assert_eq!(
        store.admit(&poll, at(start + 3_600_000)).unwrap(),
        Decision::Admit
    );
    assert!(bytes(&store).starts_with(&saved));
    assert_eq!(read_events(&store.dir, "v", "w").unwrap(), store.events());
}

fn parked() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    begin(&mut store, "a", 0, 0);
    let mut effects = Effects::default();
    let edit = step("a", 1, "import", None);
    let applied = NativeState::Applied {
        effect: "patch".into(),
        next: "inspect".into(),
    };
    effects
        .dispatch(&mut store, &edit, applied.clone())
        .unwrap();
    effects.observe(&mut store, &edit).unwrap();
    let mut inspect = step("a", 2, "import", Some("inspect"));
    inspect.tool = Some("tool-b".into());
    let checked = NativeState::Applied {
        effect: "checked".into(),
        next: "limit".into(),
    };
    effects
        .dispatch(&mut store, &inspect, checked.clone())
        .unwrap();
    effects.observe(&mut store, &inspect).unwrap();
    let cap = step("a", 3, "cap", Some("limit"));
    let held = NativeState::Held {
        hold: "park".into(),
        next: "checkpoint".into(),
    };
    effects.dispatch(&mut store, &cap, held.clone()).unwrap();
    effects.observe(&mut store, &cap).unwrap();
    let saved = bytes(&store);
    effects.observe(&mut store, &cap).unwrap();
    let forged = NativeState::Cleared {
        hold: "elsewhere".into(),
        clearance: "denied".into(),
        next: "checkpoint".into(),
    };
    assert!(
        store
            .native_step(&cap, Some(&|s| Some((s.clone(), forged.clone()))))
            .is_err()
    );
    let mut changed = cap.clone();
    changed.policy[1] ^= 1;
    assert!(effects.observe(&mut store, &changed).is_err());
    assert!(
        store
            .native_step(&step("a", 4, "close", Some("checkpoint")), None)
            .is_err()
    );
    assert!(store.close("a", "success", Some(0), None, Some(5)).is_err());
    assert!(
        store
            .finish("a", "complete", Some(0), None, Some(5), Some("u"))
            .is_err()
    );
    assert_eq!(saved, bytes(&store));
    store.close("a", "held", None, None, None).unwrap();
    drop(store);

    let mut store = clock.open().unwrap();
    assert!(store.recover(None).unwrap());
    assert_eq!(
        store
            .events()
            .iter()
            .filter(|e| e["outcome"] == "held")
            .count(),
        1
    );
    assert_eq!(
        store.native_fold("p", "a").unwrap(),
        [
            (edit.clone(), Some(applied)),
            (inspect, Some(checked)),
            (cap.clone(), Some(held))
        ]
    );
    let cleared = NativeState::Cleared {
        hold: "park".into(),
        clearance: "approved".into(),
        next: "checkpoint".into(),
    };
    effects.0.push((cap.clone(), cleared.clone()));
    effects.observe(&mut store, &cap).unwrap();
    assert_eq!(
        store.native_fold("p", "a").unwrap()[2],
        (cap, Some(cleared))
    );
    assert!(
        store
            .native_step(&step("a", 4, "close", Some("checkpoint")), None)
            .is_err()
    );
    begin(&mut store, "b", 1, 3_600_000);
    assert!(
        store
            .native_step(&step("b", 4, "import", Some("checkpoint")), None)
            .is_err()
    );
    assert!(
        store
            .native_step(&step("b", 4, "close", Some("forged")), None)
            .is_err()
    );
    let close = step("b", 4, "close", Some("checkpoint"));
    let done = NativeState::Complete {
        receipt: "posted".into(),
    };
    effects.dispatch(&mut store, &close, done.clone()).unwrap();
    drop(store); // Posted, but the reply never reached the clock.

    let mut store = clock.open().unwrap();
    recover_twice(&mut store, "b");
    assert_eq!(
        store.native_fold("p", "b").unwrap(),
        [(close.clone(), None)]
    );
    effects.observe(&mut store, &close).unwrap();
    drop(store);
    let mut store = clock.open().unwrap();
    let saved = bytes(&store);
    effects.observe(&mut store, &close).unwrap();
    recover_twice(&mut store, "b");
    assert_eq!(saved, bytes(&store));
    assert_eq!(
        store.native_fold("p", "b").unwrap(),
        [(close.clone(), Some(done.clone()))]
    );
    assert!(effects.dispatch(&mut store, &close, done.clone()).is_err());
    begin(&mut store, "c", 2, 7_200_000);
    assert!(
        effects
            .dispatch(&mut store, &step("c", 1, "close", None), done)
            .is_err()
    );
    let posts: Vec<_> = effects
        .0
        .iter()
        .filter(|(s, _)| s.operation == "close")
        .collect();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0.turn.as_deref(), Some("u"));
}

fn late_receipt() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    let mut effects = Effects::default();
    begin(&mut store, "a", 0, 0);
    let edit = step("a", 1, "import", None);
    effects
        .dispatch(
            &mut store,
            &edit,
            NativeState::Applied {
                effect: "edit".into(),
                next: "post".into(),
            },
        )
        .unwrap();
    drop(store);
    let mut store = clock.open().unwrap();
    recover_twice(&mut store, "a");
    let now = 3_600_000;
    assert_eq!(
        store.admit(&request("b", 1), at(now)).unwrap(),
        Decision::Admit
    );
    store.won("b", 2, "win-b", "due").unwrap();
    effects.observe(&mut store, &edit).unwrap();
    store.start("b", at(now)).unwrap();
    let close = step("b", 2, "close", Some("post"));
    effects
        .dispatch(
            &mut store,
            &close,
            NativeState::Complete {
                receipt: "posted".into(),
            },
        )
        .unwrap();
    effects.observe(&mut store, &close).unwrap();
    assert!(
        store
            .finish("b", "complete", Some(0), None, Some(7), Some("other"))
            .is_err()
    );
    store
        .finish("b", "complete", Some(0), None, Some(7), Some("u"))
        .unwrap();
    let end = store.events().last().unwrap();
    assert_eq!(end["turn"], "u");
    assert_eq!(end["call"], "take-b");
}

fn damaged() {
    for torn in [true, false] {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        begin(&mut store, "a", 0, 0);
        let edit = step("a", 1, "import", None);
        store.native_step(&edit, None).unwrap();
        let mut broken = String::from_utf8(bytes(&store)).unwrap();
        if torn {
            assert_eq!(broken.pop(), Some('\n'));
        } else {
            broken = broken.replace("tool-a", "tool-b");
        }
        let path = store.dir.join("events.jsonl");
        let lookup = |s: &NativeStep| {
            fs::write(&path, &broken).unwrap();
            Some((
                s.clone(),
                NativeState::Applied {
                    effect: "patch".into(),
                    next: "check".into(),
                },
            ))
        };
        assert!(store.native_step(&edit, Some(&lookup)).is_err());
        assert!(store.native_fold("p", "a").is_err());
        assert!(store.recover(None).is_err());
        drop(store);
        assert!(clock.open().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), broken);
    }
}

#[test]
fn native_frontier() {
    unmatched();
    interleaved();
    parked();
    late_receipt();
    damaged();
}

proptest::proptest! {
    // The lookup itself is not enough: even a single bit of difference in the
    // receipt's identity must leave the original intent unmatched.
    #[test]
    fn receipt_binds_both_digests(input: [u8; 32], policy: [u8; 32], bit in 0..512usize) {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        begin(&mut store, "a", 0, 0);
        let mut edit = step("a", 1, "import", None);
        edit.input = input;
        edit.policy = policy;
        store.native_step(&edit, None).unwrap();
        let saved = bytes(&store);
        let mut proof = edit.clone();
        let digest = if bit < 256 { &mut proof.input } else { &mut proof.policy };
        digest[(bit / 8) % 32] ^= 1 << (bit % 8);
        let effects = Effects(vec![(proof, NativeState::Applied {effect: "patch".into(), next: "check".into()})]);
        assert!(effects.observe(&mut store, &edit).is_err());
        assert_eq!(saved, bytes(&store));
        assert_eq!(store.native_fold("p", "a").unwrap(), [(edit, None)]);
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]
}
