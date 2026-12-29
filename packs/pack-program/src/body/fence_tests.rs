//! Follow the host's JSON through the outcome verb to both the row and the build cache.
use super::*;
use crate::forms::{InputRow, JobRow, StepRow};
use crate::job::cache;
use core_pack_api::PortAnswer;
use core_pack_api::rows::store::Want;
use forms_code_verification::Fence;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id, stamp};
use proofs_host::program::with;
use proofs_host::{Steered, Steps, decode, log_place};
use serde_json::{Value, json};

const LANDLOCK: &str = "host.fence.linux_landlock_run";

fn running_step(act: Id, input: InputRow) -> ReceiptRow {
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
        state: State::Running,
        exit: None,
        millis: 0,
        last_lines: vec![],
        last_error_lines: vec![],
        not_started: None,
    };
    let step = StepRow {
        platform: vec![],
        inputs: vec![input],
    };
    ReceiptRow {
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
    }
}

fn finish_step(fields: Value) -> (ReceiptRow, Fence) {
    let act = id("run");
    let input = InputRow {
        path: "Makefile".into(),
        sha256: [7; 32],
        bytes: 42,
    };
    let digests = vec![(input.sha256, input.bytes)];
    let digest = PortAnswer::Answered(out(&(Vec::<(String, String)>::new(), digests)));
    let receipt = running_step(act, input);
    let key = receipt_key(&receipt.run.asked.work, receipt.number, &act.to_stored());
    let cx = call_of_a_person(log_place(), 1, Default::default());
    let mut rows = Rows::default();
    let row = Row::new(RECEIPT_ROW, cx.place, stamp("run"), out(&receipt));
    rows.0.insert(key, row);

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
    let core = BodyAlone::new(&body, cx, rows, [digest]);
    let ended = json!({"exit": 0, "millis": 1, "out": [], "err": []});
    let far = FarAnswer {
        status: 200,
        body: serde_json::to_vec(&with(&ended, fields)).unwrap(),
        ..FarAnswer::default()
    };
    let told = OutcomeTold {
        act,
        request: 0,
        port: PORT,
        outcome: OutsideOutcome::Sent {
            answer: far.encode(),
        },
    };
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
