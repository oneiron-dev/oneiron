use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use host_node::child::{ChildBudget, ChildPolicy, ChildSpec, PROCESS_FENCE, PinnedBuild};
use std::time::Duration;

pub const BUDGET_SETTING: Name = Name::new("test.child_step_budget");

pub fn pinned(program: &str, args: &[&str]) -> PinnedBuild {
    let bytes = std::fs::read(program).unwrap();
    let args = args.iter().map(|arg| arg.to_string()).collect();
    PinnedBuild {
        hash: ContentHash::of(&bytes),
        program: program.into(),
        args,
    }
}

pub fn organ(build: &PinnedBuild, step_ms: u64, answer_bytes: u64) -> ChildSpec {
    let budget = ChildBudget {
        step: Duration::from_millis(step_ms),
        answer_bytes,
        frame_bytes: 4096,
        memory_bytes: 1 << 30,
        processes: 64,
        descriptors: 64,
        setting: BUDGET_SETTING,
    };
    let grant = Id::of(Purpose::new("test.child"), &[]);
    ChildSpec {
        policy: ChildPolicy::Organ,
        build: build.hash,
        fence: PROCESS_FENCE,
        grant,
        budget,
    }
}
