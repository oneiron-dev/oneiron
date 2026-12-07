//! `oneiron` with talk's declaration changed and its version raised by one patch (examples/talk_changed): a standing
//! vault's Owner takes it. The upgrade that passes in tools/m2/hole_upgrade_whole_or_not.sh.

#[path = "../src/linked.rs"]
mod linked;
mod talk_changed;

fn main() -> std::process::ExitCode {
    host_node::program::main("oneiron", || talk_changed::changed(linked::linked(), true))
}
