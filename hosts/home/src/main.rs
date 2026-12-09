//! The program `oneiron`: the base host's command line ([`host_node::program`]) with the packs of [`linked`] linked.
//! `oneiron install <pack>` is the Owner's `pack.install` of one of them at the door. `oneiron --as <folder> mcp` is
//! the door over MCP for a harness ([`host_mcp`]), each call proved by the key in that folder.

mod linked;

/// Every allocation counted, so the door's status names the heap (row m3-an-act-is-small-in-memory).
#[global_allocator]
static HEAP: host_node::heap::Counting = host_node::heap::Counting;

fn main() -> std::process::ExitCode {
    host_node::heap::hold_large_apart();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = host_mcp::command(&args, || linked::linked().forms) {
        return code;
    }
    host_node::program::main("oneiron", linked::linked)
}
