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

#[test]
fn cleared_import_and_close_can_retry() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    let mut effects = Effects::default();

    begin(&mut store, "a", 0, 0);
    let edit_a = step("a", 1, "import", None);
    let held_import = NativeState::Held {
        hold: "park-import".into(),
        next: "cp-import".into(),
    };
    effects
        .dispatch(&mut store, &edit_a, held_import.clone())
        .unwrap();
    effects.observe(&mut store, &edit_a).unwrap();
    let saved = bytes(&store);
    let mut while_held = step("a", 2, "import", Some("cp-import"));
    while_held.policy = [9; 32];
    assert_eq!(
        store.native_step(&while_held, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);
    store.close("a", "held", None, None, None).unwrap();
    drop(store);

    let mut store = clock.open().unwrap();
    assert!(store.recover(None).unwrap());
    let cleared_import = NativeState::Cleared {
        hold: "park-import".into(),
        clearance: "approved".into(),
        next: "cp-import".into(),
    };
    effects.0.push((edit_a.clone(), cleared_import.clone()));
    effects.observe(&mut store, &edit_a).unwrap();

    begin(&mut store, "b", 1, 3_600_000);
    let mut edit_b = step("b", 2, "import", Some("cp-import"));
    edit_b.policy = [9; 32];
    let applied = NativeState::Applied {
        effect: "patch".into(),
        next: "cp-applied".into(),
    };
    effects
        .dispatch(&mut store, &edit_b, applied.clone())
        .unwrap();
    effects.observe(&mut store, &edit_b).unwrap();

    let saved = bytes(&store);
    let mut edit_dup = step("b", 3, "import", Some("cp-applied"));
    edit_dup.policy = [10; 32];
    assert_eq!(
        store.native_step(&edit_dup, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);

    let mut close_b = step("b", 3, "close", Some("cp-applied"));
    close_b.input = [3; 32];
    close_b.policy = [4; 32];
    let held_close = NativeState::Held {
        hold: "park-close".into(),
        next: "cp-close".into(),
    };
    effects
        .dispatch(&mut store, &close_b, held_close.clone())
        .unwrap();
    effects.observe(&mut store, &close_b).unwrap();
    store.close("b", "held", None, None, None).unwrap();
    drop(store);

    let mut store = clock.open().unwrap();
    assert!(store.recover(None).unwrap());
    let cleared_close = NativeState::Cleared {
        hold: "park-close".into(),
        clearance: "approved".into(),
        next: "cp-close".into(),
    };
    effects.0.push((close_b.clone(), cleared_close.clone()));
    effects.observe(&mut store, &close_b).unwrap();

    begin(&mut store, "c", 2, 7_200_000);
    let mut close_c = step("c", 4, "close", Some("cp-close"));
    close_c.input = [3; 32];
    close_c.policy = [8; 32];
    let done = NativeState::Complete {
        receipt: "posted".into(),
    };
    effects
        .dispatch(&mut store, &close_c, done.clone())
        .unwrap();
    effects.observe(&mut store, &close_c).unwrap();
    store
        .finish("c", "complete", Some(0), None, Some(5), Some("u"))
        .unwrap();
    assert_eq!(
        store.native_fold("p", "a").unwrap(),
        [(edit_a, Some(cleared_import))]
    );
    assert_eq!(
        store.native_fold("p", "b").unwrap(),
        [(edit_b, Some(applied)), (close_b, Some(cleared_close))]
    );
    assert_eq!(
        store.native_fold("p", "c").unwrap(),
        [(close_c, Some(done))]
    );

    begin(&mut store, "d", 3, 10_800_000);
    let saved = bytes(&store);
    let mut close_dup = step("d", 5, "close", Some("cp-close"));
    close_dup.input = [3; 32];
    assert_eq!(
        store.native_step(&close_dup, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    let mut close_restart = step("d", 1, "close", None);
    close_restart.input = [3; 32];
    assert_eq!(
        store.native_step(&close_restart, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);
}

#[test]
fn direct_host_import_without_tool() {
    let clock = Clock::new();
    let mut store = clock.open().unwrap();
    let mut effects = Effects::default();
    begin(&mut store, "a", 0, 0);

    let saved = bytes(&store);
    let mut empty_tool = step("a", 1, "import", None);
    empty_tool.tool = Some(String::new());
    assert_eq!(
        store.native_step(&empty_tool, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    let mut no_turn_close = step("a", 1, "close", None);
    no_turn_close.turn = None;
    assert_eq!(
        store.native_step(&no_turn_close, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);

    let mut direct = step("a", 1, "import", None);
    direct.tool = None;
    direct.input = [7; 32];
    let applied_direct = NativeState::Applied {
        effect: "host-import".into(),
        next: "cp-direct".into(),
    };
    effects
        .dispatch(&mut store, &direct, applied_direct.clone())
        .unwrap();
    effects.observe(&mut store, &direct).unwrap();

    let saved = bytes(&store);
    let mut direct_dup = step("a", 2, "import", Some("cp-direct"));
    direct_dup.tool = None;
    direct_dup.input = [7; 32];
    assert_eq!(
        store.native_step(&direct_dup, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);

    let mut nested = step("a", 2, "import", Some("cp-direct"));
    nested.tool = Some("tool-a".into());
    nested.input = [7; 32];
    let applied_nested = NativeState::Applied {
        effect: "nested-import".into(),
        next: "cp-nested".into(),
    };
    effects
        .dispatch(&mut store, &nested, applied_nested.clone())
        .unwrap();
    effects.observe(&mut store, &nested).unwrap();

    let saved = bytes(&store);
    let mut nested_dup = step("a", 3, "import", Some("cp-nested"));
    nested_dup.tool = Some("tool-a".into());
    nested_dup.input = [7; 32];
    assert_eq!(
        store.native_step(&nested_dup, None).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(bytes(&store), saved);

    drop(store);
    let mut store = clock.open().unwrap();
    assert_eq!(
        store.native_fold("p", "a").unwrap(),
        [
            (direct.clone(), Some(applied_direct.clone())),
            (nested.clone(), Some(applied_nested.clone())),
        ]
    );
    recover_twice(&mut store, "a");
    assert_eq!(
        store.native_fold("p", "a").unwrap(),
        [
            (direct, Some(applied_direct)),
            (nested, Some(applied_nested))
        ]
    );
}

#[test]
fn transitive_work_chain_enforces_prior_steps() {
    // Case A: session "a" step 1 has turn=None; step 2 opens turn=Some("u");
    // session "b" step 3 with turn=Some("u") cannot replay step 1.
    {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        let mut effects = Effects::default();
        begin(&mut store, "a", 0, 0);

        let mut s1 = step("a", 1, "import", None);
        s1.turn = None;
        s1.order = None;
        s1.attempt = None;
        s1.tool = Some("tool-a".into());
        s1.input = [11; 32];
        effects
            .dispatch(
                &mut store,
                &s1,
                NativeState::Applied {
                    effect: "e1".into(),
                    next: "cp1".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s1).unwrap();

        let mut s2 = step("a", 2, "cap", Some("cp1"));
        s2.turn = Some("u".into());
        s2.order = None;
        s2.attempt = None;
        s2.input = [12; 32];
        effects
            .dispatch(
                &mut store,
                &s2,
                NativeState::Held {
                    hold: "h1".into(),
                    next: "cp2".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s2).unwrap();
        store.close("a", "held", None, None, None).unwrap();
        drop(store);

        let mut store = clock.open().unwrap();
        assert!(store.recover(None).unwrap());
        effects.0.push((
            s2.clone(),
            NativeState::Cleared {
                hold: "h1".into(),
                clearance: "approved".into(),
                next: "cp2".into(),
            },
        ));
        effects.observe(&mut store, &s2).unwrap();

        begin(&mut store, "b", 1, 3_600_000);
        let saved = bytes(&store);
        let mut replay = step("b", 3, "import", Some("cp2"));
        replay.turn = Some("u".into());
        replay.order = None;
        replay.attempt = None;
        replay.tool = Some("tool-a".into());
        replay.input = [11; 32];
        assert_eq!(
            store.native_step(&replay, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(bytes(&store), saved);

        let mut retry_cap = step("b", 3, "cap", Some("cp2"));
        retry_cap.turn = Some("u".into());
        retry_cap.order = None;
        retry_cap.attempt = None;
        retry_cap.input = [12; 32];
        effects
            .dispatch(
                &mut store,
                &retry_cap,
                NativeState::Applied {
                    effect: "cap-ok".into(),
                    next: "cp3".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &retry_cap).unwrap();
    }

    // Case B: session "a" step 1 has order=Some("o1"), attempt=None; step 2 assigns
    // attempt=Some(1); session "b" step 3 with (o1, Some(1)) cannot replay step 1.
    {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        let mut effects = Effects::default();
        begin(&mut store, "a", 0, 0);

        let mut s1 = step("a", 1, "import", None);
        s1.turn = None;
        s1.order = Some("o1".into());
        s1.attempt = None;
        s1.tool = None;
        s1.input = [21; 32];
        effects
            .dispatch(
                &mut store,
                &s1,
                NativeState::Applied {
                    effect: "e1".into(),
                    next: "cp1".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s1).unwrap();

        let mut s2 = step("a", 2, "cap", Some("cp1"));
        s2.turn = None;
        s2.order = Some("o1".into());
        s2.attempt = Some(1);
        s2.input = [22; 32];
        effects
            .dispatch(
                &mut store,
                &s2,
                NativeState::Held {
                    hold: "h2".into(),
                    next: "cp2".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s2).unwrap();
        store.close("a", "held", None, None, None).unwrap();
        drop(store);

        let mut store = clock.open().unwrap();
        assert!(store.recover(None).unwrap());
        effects.0.push((
            s2.clone(),
            NativeState::Cleared {
                hold: "h2".into(),
                clearance: "approved".into(),
                next: "cp2".into(),
            },
        ));
        effects.observe(&mut store, &s2).unwrap();

        begin(&mut store, "b", 1, 3_600_000);
        let saved = bytes(&store);
        let mut replay = step("b", 3, "import", Some("cp2"));
        replay.turn = None;
        replay.order = Some("o1".into());
        replay.attempt = Some(1);
        replay.tool = None;
        replay.input = [21; 32];
        assert_eq!(
            store.native_step(&replay, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );

        let mut drop_attempt = step("b", 2, "cap", Some("cp1"));
        drop_attempt.turn = None;
        drop_attempt.order = Some("o1".into());
        drop_attempt.attempt = None;
        drop_attempt.input = [23; 32];
        assert_eq!(
            store.native_step(&drop_attempt, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(bytes(&store), saved);

        let mut retry_cap = step("b", 3, "cap", Some("cp2"));
        retry_cap.turn = None;
        retry_cap.order = Some("o1".into());
        retry_cap.attempt = Some(1);
        retry_cap.input = [22; 32];
        effects
            .dispatch(
                &mut store,
                &retry_cap,
                NativeState::Applied {
                    effect: "cap-ok".into(),
                    next: "cp3".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &retry_cap).unwrap();
    }

    // Joining two independent transitive chains must be refused without disk mutation.
    {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        let mut effects = Effects::default();

        begin(&mut store, "a", 0, 0);
        let mut a1 = step("a", 1, "import", None);
        a1.turn = None;
        a1.order = None;
        a1.attempt = None;
        a1.input = [31; 32];
        effects
            .dispatch(
                &mut store,
                &a1,
                NativeState::Applied {
                    effect: "a1".into(),
                    next: "cp-a1".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &a1).unwrap();
        let mut a2 = step("a", 2, "cap", Some("cp-a1"));
        a2.turn = Some("u".into());
        a2.order = None;
        a2.attempt = None;
        a2.input = [32; 32];
        effects
            .dispatch(
                &mut store,
                &a2,
                NativeState::Held {
                    hold: "ha".into(),
                    next: "cp-a2".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &a2).unwrap();
        store.close("a", "held", None, None, None).unwrap();
        drop(store);

        let mut store = clock.open().unwrap();
        assert!(store.recover(None).unwrap());
        effects.0.push((
            a2.clone(),
            NativeState::Cleared {
                hold: "ha".into(),
                clearance: "ok".into(),
                next: "cp-a2".into(),
            },
        ));
        effects.observe(&mut store, &a2).unwrap();

        begin(&mut store, "b", 1, 3_600_000);
        let mut b1 = step("b", 1, "import", None);
        b1.turn = None;
        b1.order = Some("o1".into());
        b1.attempt = None;
        b1.tool = None;
        b1.input = [33; 32];
        effects
            .dispatch(
                &mut store,
                &b1,
                NativeState::Applied {
                    effect: "b1".into(),
                    next: "cp-b1".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &b1).unwrap();
        let mut b2 = step("b", 2, "cap", Some("cp-b1"));
        b2.turn = None;
        b2.order = Some("o1".into());
        b2.attempt = Some(1);
        b2.input = [34; 32];
        effects
            .dispatch(
                &mut store,
                &b2,
                NativeState::Held {
                    hold: "hb".into(),
                    next: "cp-b2".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &b2).unwrap();
        store.close("b", "held", None, None, None).unwrap();
        drop(store);

        let mut store = clock.open().unwrap();
        assert!(store.recover(None).unwrap());
        effects.0.push((
            b2.clone(),
            NativeState::Cleared {
                hold: "hb".into(),
                clearance: "ok".into(),
                next: "cp-b2".into(),
            },
        ));
        effects.observe(&mut store, &b2).unwrap();

        begin(&mut store, "c", 2, 7_200_000);
        let saved = bytes(&store);
        let mut join = step("c", 3, "cap", Some("cp-b2"));
        join.turn = Some("u".into());
        join.order = Some("o1".into());
        join.attempt = Some(1);
        join.input = [35; 32];
        assert_eq!(
            store.native_step(&join, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(bytes(&store), saved);
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]

    #[test]
    fn transitive_chain_blocks_applied_and_allows_cleared_retry(
        import_input: [u8; 32],
        cap_input: [u8; 32],
        policy_a: [u8; 32],
        policy_b: [u8; 32],
        direct_import: bool,
        link_by_turn: bool,
    ) {
        let clock = Clock::new();
        let mut store = clock.open().unwrap();
        let mut effects = Effects::default();
        begin(&mut store, "a", 0, 0);

        let tool = (!direct_import).then(|| "tool-a".to_owned());
        let mut s1 = step("a", 1, "import", None);
        s1.turn = None;
        s1.order = (!link_by_turn).then(|| "o1".to_owned());
        s1.attempt = None;
        s1.tool = tool.clone();
        s1.input = import_input;
        s1.policy = policy_a;
        effects
            .dispatch(
                &mut store,
                &s1,
                NativeState::Applied {
                    effect: "e1".into(),
                    next: "cp1".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s1).unwrap();

        let mut s2 = step("a", 2, "cap", Some("cp1"));
        s2.turn = link_by_turn.then(|| "u".to_owned());
        s2.order = (!link_by_turn).then(|| "o1".to_owned());
        s2.attempt = (!link_by_turn).then_some(1);
        s2.input = cap_input;
        s2.policy = policy_a;
        effects
            .dispatch(
                &mut store,
                &s2,
                NativeState::Held {
                    hold: "h".into(),
                    next: "cp2".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &s2).unwrap();
        store.close("a", "held", None, None, None).unwrap();
        drop(store);

        let mut store = clock.open().unwrap();
        assert!(store.recover(None).unwrap());
        effects.0.push((
            s2.clone(),
            NativeState::Cleared {
                hold: "h".into(),
                clearance: "ok".into(),
                next: "cp2".into(),
            },
        ));
        effects.observe(&mut store, &s2).unwrap();

        begin(&mut store, "b", 1, 3_600_000);
        let saved = bytes(&store);
        let mut replay = step("b", 3, "import", Some("cp2"));
        replay.turn = s2.turn.clone();
        replay.order = s2.order.clone();
        replay.attempt = s2.attempt;
        replay.tool = tool;
        replay.input = import_input;
        replay.policy = policy_b;
        assert_eq!(
            store.native_step(&replay, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(bytes(&store), saved);

        let mut retry = step("b", 3, "cap", Some("cp2"));
        retry.turn = s2.turn;
        retry.order = s2.order;
        retry.attempt = s2.attempt;
        retry.input = cap_input;
        retry.policy = policy_b;
        effects
            .dispatch(
                &mut store,
                &retry,
                NativeState::Applied {
                    effect: "cap-applied".into(),
                    next: "cp3".into(),
                },
            )
            .unwrap();
        effects.observe(&mut store, &retry).unwrap();
    }
}
