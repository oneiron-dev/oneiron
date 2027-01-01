use super::training_lab::{Lab, Run};
use core_pack_api::base::fingerprint::Id;
use pack_model_training::forms::RunSeen;
use proofs_host::program::read;
use serde_json::{Value, json};

impl Lab {
    pub fn attempts(&self, order: &Value) -> Vec<Id> {
        let seen = self.c.read(order);
        seen["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|attempt| read(&attempt[1]["key"]))
            .collect()
    }

    pub fn over(&self, run: &Run) -> (Value, Vec<Id>, Result<(), String>) {
        let order = self.c.order_of(&self.c.team, &run.ticket);
        let end = self.ended(run);
        let attempts = self.attempts(&order);
        (order, attempts, end)
    }

    pub fn ran(&self, run: &Run) -> (Value, Vec<Id>) {
        let (order, attempts, end) = self.over(run);
        assert_eq!(end, Ok(()));
        (order, attempts)
    }

    pub fn said(&self, attempt: Id) -> String {
        String::from_utf8(self.c.unit.ran(attempt).expect("the entry ran").stdout).unwrap()
    }

    pub fn read_run(&self, run: Id) -> RunSeen {
        let seen: RunSeen = self.call("train.read", json!({"run":run}));
        assert_eq!(seen.run, run);
        seen
    }

    pub fn result(&self, run: &Run, order: &Value) -> Vec<u8> {
        let seen = self.read_run(run.cut.run);
        let proof = seen.row.receipt.unwrap().take.evidence.unwrap();
        let args = json!({
            "order":order, "n":proof.succeeded.unwrap(), "name":run.plan.writes[0].1,
            "from":0, "len":seen.files[0].bytes,
        });
        read(&self.call::<Value>("gpu.output.read", args)["bytes"])
    }
}

pub const CHECKPOINT_BYTES: usize = 64 << 10;
pub const CHECKPOINT: &str = "state.ckpt";

pub fn counted(seed: u64, count: u64) -> u64 {
    (1..=count).fold(seed, |state, at| {
        state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(at)
    })
}

// Both real training entries write a checkpoint by rename. The disk benchmark
// includes the cost of its writes, and times only the counting loop.
pub const COUNTER: &str = r#"import json, os, sys, time

def count_from(seed, settings, checkpoint, said, suffix=""):
    to = settings["to"]
    every, size = settings.get("every", 0), settings.get("size", 64)
    halt, targets = settings.get("halt_after"), settings.get("wait_kept", {})
    count, state = 0, int(seed)
    if os.path.exists(checkpoint):
        with open(checkpoint, "rb") as f:
            _, count, state, *_ = f.read(64).split(b"\n")[0].split()
        count, state = int(count), int(state)
        said.append("shown %d" % count)
    shown, written = count > 0, 0
    start = time.perf_counter_ns()
    while count < to:
        count += 1
        state = (state * 6364136223846793005 + count) % 18446744073709551616
        if every and count % every == 0:
            body = ("count %d %d%s\n" % (count, state, suffix)).encode()
            body += bytes(size - len(body))
            beside = checkpoint + ".tmp"
            if halt is not None and not shown and written == halt:
                with open(beside, "wb") as f:
                    f.write(body[:size // 2])
                said.append("halted at %d" % count)
                print("\n".join(said))
                sys.exit(3)
            with open(beside, "wb") as f:
                f.write(body)
            os.replace(beside, checkpoint)
            written += 1
            if targets:
                target = targets[str(count)]
                for _ in range(3000):
                    if os.path.exists(target):
                        break
                    time.sleep(0.01)
                kept = os.path.exists(target) and os.stat(checkpoint).st_nlink == 1
                said.append(("kept %d" if kept else "not kept %d") % count)
    return count, state, time.perf_counter_ns() - start

"#;
