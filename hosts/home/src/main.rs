//! The program `oneiron`: the base host's command line ([`host_node::program`]) with the packs of [`linked`] linked.
//! `oneiron install <pack>` is the Owner's `pack.install` of one of them at the door. `oneiron --as <folder> mcp` is
//! the door over MCP for a harness ([`host_mcp`]), each call proved by the key in that folder.
//! `oneiron session-messages <session>` prints a stored session as one Messages history, its secrets taken out
//! ([`session_out`]). `oneiron --as <folder> train-stage <run> --local-scope <file>` lays out the files a training run
//! pinned for the unit that trains it ([`training`]). Told of a local runtime, it also evaluates the results of such
//! runs ([`training_serve`]). `oneiron --as <folder> train-seat <run>` puts a result that won to work in its seat, or
//! takes it back ([`seat_choice`]). `oneiron --as <folder> companion (--name <name> | --agent <person-id>) [--behind
//! <person-id>]` names the vault's companion, the agent that leads its root project, and binds it to the person behind
//! it; `make` and `host init` with `--companion <name>` do so for the vault they make ([`companion`]).
//! `oneiron built-from` prints the stamp of the sources this program is built from, and needs no vault for it; the
//! door's `status` tells the same (`build.rs`).

mod companion;
mod inference;
mod mcp_books;
mod mcp_http_door;
#[cfg(target_os = "linux")]
mod native;
mod resident_command;
mod seat_choice;
mod session_out;
pub mod start_judgment;
mod start_rank;
mod training;

use host_home::{linked, training_serve};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::process::ExitCode;

/// Every allocation counted, so the door's status names the heap (row m3-an-act-is-small-in-memory).
#[global_allocator]
static HEAP: host_node::heap::Counting = host_node::heap::Counting;

/// What this program is built from (`build.rs`).
const BUILT_FROM: &str = env!("ONEIRON_BUILT_FROM");

fn main() -> ExitCode {
    host_node::heap::hold_large_apart();
    host_node::hook::stream::install(start_rank::blend);
    host_node::hook::stream::install_judge(start_judgment::judge);
    host_node::door::install_mcp_http(mcp_http_door::start);
    host_node::door::install_built_from(BUILT_FROM);
    host_node::door::install_stock_packs(linked::STOCK_PACKS);
    // Recall's table of tokens is made beside the door once it serves, and not by the first ask after a start.
    host_node::door::install_warm_up(pack_recall_ranking::passage::make_the_token_table);
    #[cfg(target_os = "linux")]
    host_node::native_serving::install(native::ports::quote);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() == ["built-from"] {
        println!("{BUILT_FROM}");
        return ExitCode::SUCCESS;
    }
    if args.as_slice() == ["unit-base"] {
        let entries: Vec<_> = host_job_unit::MACHINE_BASE
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "path": entry.path,
                    "needed_by": entry.needed_by,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&entries).unwrap());
        return ExitCode::SUCCESS;
    }
    // The home clock is this system's alone, and with it its native builder and lead.
    #[cfg(target_os = "linux")]
    if let Some(ended) = native::command(&args) {
        return ended;
    }
    if let [prefix @ .., vault, flag, wanted] = args.as_slice()
        && prefix == ["host", "init", "--attach"]
        && flag == "--vault-id"
    {
        return attach(vault, wanted);
    }
    if let Some(code) = resident_command::command(&args) {
        return code;
    }
    if let Some(code) = mcp_books::command(&args) {
        return code;
    }
    if let Some(code) = session_out::command(&args) {
        return code;
    }
    if let Some(code) = training::command(&args) {
        return code;
    }
    if let Some(code) = seat_choice::command(&args) {
        return code;
    }
    if let Some(code) = companion::command(&args) {
        return code;
    }
    if let Some(code) = host_mcp::command(&args, || linked::linked().forms) {
        return code;
    }
    let base = |words: &[&str]| {
        host_node::program::main_on("oneiron", linked::linked, configure_ports, words)
    };
    if let Some(code) = companion::at_the_making(&args, base) {
        return code;
    }
    host_node::program::main_with_ports("oneiron", linked::linked, configure_ports)
}

fn configure_ports(ports: &mut core_gate::Ports) {
    inference::configure_ports(ports);
    training_serve::configure_ports(ports);
    #[cfg(target_os = "linux")]
    native::ports::configure_ports(ports);
}

fn attach(vault: &str, wanted: &str) -> ExitCode {
    let endpoint = Path::new(vault).join("seats-door");
    if endpoint.is_absolute()
        && let Ok(metadata) = endpoint.symlink_metadata()
        && metadata.file_type().is_socket()
        && let Ok(status) = host_node::door::ask_raw(&endpoint, "status", "{}")
        && status.get("error").is_none()
        && status.pointer("/result/vault").and_then(|v| v.as_str()) == Some(wanted)
    {
        println!("{}", endpoint.display());
        return ExitCode::SUCCESS;
    }
    eprintln!("no matching serving vault");
    ExitCode::from(1)
}
