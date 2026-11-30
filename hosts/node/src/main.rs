//! `host-node <data folder> <keys folder> <turns>`: opens the vault in the data folder (on an empty folder: makes one
//! whose Owner holds the key on this machine), runs that many turns of the loop, and closes. One line is printed at
//! the close. A refusal at the open is printed to the standard error with its word, and the exit code is 1.
//!
//! No server, no MCP and no other command line: those are generated from the verbs' declarations.

use core_gate::tick::TickBudget;
use host_node::{Host, Opening};
use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match args.as_slice() {
        [data, keys, turns] => turns.parse::<u32>().ok().map(|turns| (data, keys, turns)),
        _ => None,
    };
    let Some((data, keys, turns)) = parsed else {
        eprintln!("usage: host-node <data folder> <keys folder> <turns>");
        return ExitCode::from(2);
    };
    let mut host = match Host::open(Opening::on_this_machine(data.into(), keys.into())) {
        Ok(host) => host,
        Err(refusal) => {
            eprintln!("{refusal}");
            return ExitCode::from(1);
        }
    };
    let mut left = turns;
    if turns > 0 {
        host.run(TickBudget::default(), Duration::from_millis(50), |_| {
            left -= 1;
            left > 0
        });
    }
    println!("closed at commit {} after {turns} turns", host.gate().seq());
    host.close();
    ExitCode::SUCCESS
}
