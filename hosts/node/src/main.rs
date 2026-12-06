//! The program of the base host: the command line of [`host_node::program`], with no pack linked.

fn main() -> std::process::ExitCode {
    host_node::program::main("host-node", host_node::program::Linked::default)
}
