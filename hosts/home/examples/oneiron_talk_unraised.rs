//! `oneiron` with talk's declaration changed and its version NOT raised (examples/talk_changed): a standing vault's
//! Owner cannot take it (pack.version_not_newer). The OLD-or-not program of tools/m2/hole_upgrade_whole_or_not.sh.

use host_home::linked;
mod talk_changed;

fn main() -> std::process::ExitCode {
    host_node::program::main("oneiron", || talk_changed::changed(linked::linked(), false))
}
