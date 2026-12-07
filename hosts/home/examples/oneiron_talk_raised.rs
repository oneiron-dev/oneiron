//! `oneiron` with talk's declaration changed and its version raised by one patch (examples/talk_changed): a standing
//! vault's Owner takes it. The upgrade that passes in tools/m2/hole_upgrade_whole_or_not.sh; the door over MCP as the
//! program serves it, for tools/m2/hole_verbs_listed_when_passed_on.sh.

#[path = "../src/linked.rs"]
mod linked;
mod talk_changed;

fn main() -> std::process::ExitCode {
    // `--as <folder> mcp` as the program serves it (tools/m2/hole_verbs_listed_when_passed_on.sh lists its tools)
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = host_mcp::command(&args, || talk_changed::changed(linked::linked(), true).forms) {
        return code;
    }
    host_node::program::main("oneiron", || talk_changed::changed(linked::linked(), true))
}
