//! Follow the host's JSON through the outcome verb to both the row and the build cache.
use super::*;
use crate::forms::{InputRow, JobRow, OutputSeen, StepRow, Stretch};
use crate::job::cache;
use core_pack_api::PortAnswer;
use core_pack_api::rows::store::Want;
use forms_code_verification::Fence;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id, stamp};
use crate::tests::fixture::completed;
use proofs_host::{Steered, Steps, decode, log_place};
use serde_json::{Value, json};

const LANDLOCK: &str = "host.fence.linux_landlock_run";

fn kept_job(body: &dyn CompiledBody, state: State, reply: PortAnswer) -> BodyAlone<'_> {
    let act = id("run");
    let asked = RunArgs {
        work: "build".into(),
        worktree: "/wt".into(),
        command: "make".into(),
        expect: String::new(),
        env: vec![],
    };
    let run = RunRow {
        asked,
        who: id("starter"),
        machine: None,
        state,
        exit: (state == State::Ended).then_some(0),
        millis: 0,
        last_lines: vec![],
        last_error_lines: vec![],
        not_started: None,
    };
    let step = StepRow {
        platform: vec![],
        inputs: vec![InputRow { path: "Makefile".into(), sha256: [7; 32], bytes: 42 }],
    };
    let receipt = ReceiptRow {
        receipt: act.to_hex(),
        number: 1,
        run,
        tree: None,
        fence: None,
        admitted: None,
        job: Some(JobRow {
            step: Some(step),
            ..JobRow::default()
        }),
        fence_proved: false,
    };
    let key = receipt_key(&receipt.run.asked.work, receipt.number, &act.to_stored());
    let cx = call_of_a_person(log_place(), 1, Default::default());
    let mut rows = Rows::default();
    let row = Row::new(RECEIPT_ROW, cx.place, stamp("run"), out(&receipt));
    rows.0.insert(key, row);

    BodyAlone::new(body, cx, rows, [reply])
}

fn finish_step(fields: Value) -> (ReceiptRow, Fence) {
    let steps = Steps::default();
    steps.next(cache::STORE, |_| {
        let key = cache::ReapiDigest {
            hash: [1; 32],
            size_bytes: 1,
        };
        Ok(Answer {
            output: out(&(key, id("result"), 0u32, true)),
            ..Answer::default()
        })
    });
    let body = Steered::new(ProgramBody, steps);
    let digest = PortAnswer::Answered(out(&(Vec::<(String, String)>::new(), vec![([7u8; 32], 42u64)])));
    let core = kept_job(&body, State::Running, digest);
    let told = completed(id("run"), &[], fields);
    let answer = core.call(&verbs::OUTCOME, out(&told)).unwrap();
    let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
        panic!("expected a receipt")
    };
    assert_eq!(draft.kind, RECEIPT_ROW);
    let calls = core.verbs.take();
    let [(verb, args)] = calls.as_slice() else {
        panic!("expected a cache store")
    };
    assert_eq!(verb, &cache::STORE);
    type Files = Vec<(String, Vec<u8>)>;
    type Store = (cache::Step, Files, i32, Vec<u8>, Id, Id, Fence);
    let (.., fence): Store = decode(args);
    (decode(&draft.body), fence)
}

#[test]
fn process_answer_and_job_store_record_fence_proved_when_host_proves_fence() {
    let (receipt, stored) = finish_step(json!({"fence": LANDLOCK, "fence_proved": true}));
    assert_eq!(receipt.fence.as_deref(), Some(LANDLOCK));
    assert!(receipt.fence_proved);
    assert_eq!(stored.name, LANDLOCK);
    assert!(stored.proved);
}

#[test]
fn process_answer_without_fence_proved_or_without_fence_fails_closed_false() {
    let (receipt, stored) = finish_step(json!({"fence": LANDLOCK}));
    assert!(!receipt.fence_proved);
    assert_eq!(stored.name, LANDLOCK);
    assert!(!stored.proved);

    // The previous postcard layout ended with the job, even for a named fence.
    let old = out(&(
        receipt.receipt,
        receipt.number,
        receipt.run,
        receipt.tree,
        receipt.fence,
        receipt.admitted,
        &receipt.job,
    ));
    let legacy: ReceiptRow = decode(&old);
    assert_eq!(legacy.job, receipt.job);
    assert_eq!(legacy.fence.as_deref(), Some(LANDLOCK));
    assert!(!legacy.fence_proved);

    for (fields, name) in [
        (json!({"fence": LANDLOCK, "fence_proved": false}), LANDLOCK),
        (json!({"fence": null, "fence_proved": true}), "none"),
    ] {
        let (receipt, stored) = finish_step(fields);
        assert!(!receipt.fence_proved);
        assert_eq!(stored.name, name);
        assert!(!stored.proved);
    }
}

fn read(state: State, from: u64, len: u64, bytes: &[u8], total: u64) -> OutputSeen {
    let reply = PortAnswer::Answered(out(&Some((bytes, total))));
    let core = kept_job(&ProgramBody, state, reply);
    let args = RunRead { work: "build".into(), output: Some(Stretch { from, len }) };
    let answer = core.call(&verbs::READ, out(&args)).unwrap();
    assert!(answer.batch.wants.is_empty());
    let request = PortCall::new(PORT, crate::PORT_OUTPUT);
    assert_eq!(core.ports.take(), [(request, out(&(id("run"), from, len)), None)]);
    let seen: RunSeen = decode(&answer.output);
    assert_eq!(seen.state, state);
    let part = seen.job.unwrap().output.unwrap();
    assert_eq!((part.from, part.total), (from, total));
    part
}

#[test]
fn a_running_log_withholds_split_utf8_only_while_more_bytes_may_arrive() {
    const CAP: u64 = 64 << 20;
    for (from, bytes, total, next, text) in [
        (5, b"\xc3".as_slice(), 6, 5, ""),
        (5, "é".as_bytes(), 7, 7, "é"),
        (7, b"\xff", 8, 8, "�"),
        (CAP - 2, b"\xe2\x82", CAP, CAP, "�"),
        (0, b"\xe2\x82", CAP, 0, ""),
        (CAP - 3, b"\xe2\x82", CAP - 1, CAP - 3, ""),
        (CAP - 3, "€".as_bytes(), CAP, CAP, "€"),
    ] {
        let part = read(State::Running, from, bytes.len() as u64, bytes, total);
        assert_eq!((part.next, part.text.as_str()), (next, text));
    }
}

#[test]
fn terminal_runs_flush_lossy_tails_and_reassemble_interior_splits() {
    for state in [State::Ended, State::Stopped, State::Cut] {
        let split = read(state, 0, 1, b"\xc3", 2);
        assert!(split.text.is_empty() && split.next == 0);
        for log in [b"a\xc3".as_slice(), b"\xc3", b"a\xe2\x82", b"a\xc3\xa9\xc3", "aé".as_bytes(), "é".as_bytes()] {
            for start in 0..log.len() {
                for width in 2..=4 {
                    let mut from = start;
                    let mut text = String::new();
                    while from < log.len() {
                        let bytes = &log[from..(from + width).min(log.len())];
                        let part = read(state, from as u64, width as u64, bytes, log.len() as u64);
                        assert!(part.next > from as u64 && part.next <= (from + bytes.len()) as u64);
                        text.push_str(&part.text);
                        from = part.next as usize;
                    }
                    assert_eq!(text, String::from_utf8_lossy(&log[start..]));
                }
            }
        }
    }
}
