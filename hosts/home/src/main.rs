//! The `oneiron` program with the packs linked by `host_home`.

use std::process::ExitCode;

/// Every allocation counted, so the door's status names the heap (row m3-an-act-is-small-in-memory).
#[global_allocator]
static HEAP: host_node::heap::Counting = host_node::heap::Counting;

/// What this program is built from (`build.rs`).
const BUILT_FROM: &str = env!("ONEIRON_BUILT_FROM");

fn main() -> ExitCode {
    host_home::run_with(
        BUILT_FROM,
        host_home::linked::STOCK_PACKS,
        host_home::linked::linked,
    )
}
