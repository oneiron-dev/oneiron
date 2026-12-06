//! The program `oneiron`: the base host's command line ([`host_node::program`]) with the packs of [`linked`] linked.
//! `oneiron install <pack>` is the Owner's `pack.install` of one of them at the door.

mod linked;

fn main() -> std::process::ExitCode {
    host_node::program::main("oneiron", linked::linked)
}
