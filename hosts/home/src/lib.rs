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
//! `oneiron host pages` serves the vault's pages and files to reviewers over Tailscale Serve, with a page's content on an
//! origin of its own ([`pages_host`]).
//! `oneiron built-from` prints the stamp of the sources this program is built from, and needs no vault for it; the
//! door's `status` tells the same (`build.rs`).
//!
//! The packs the program `oneiron` links ([`linked`]), compiled once. A pack's `forms` is generic: each program that names it
//! compiles a copy of that pack's form readers, unless a crate below it already did. The program, its examples and its tests
//! share this crate's copy. A test that names a pack's `forms` and nothing else of this crate says `use host_home as _;`.

mod companion;
pub mod decision_model;
mod inference;
pub mod linked;
mod mcp_books;
mod mcp_http_door;
mod mcp_oauth;
#[cfg(target_os = "linux")]
mod native;
pub mod pages_host;
pub mod read_pool;
mod resident_command;
mod seat_choice;
mod session_out;
pub mod start_judgment;
mod start_rank;
mod training;
pub mod training_serve;

use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::process::ExitCode;

/// Runs `oneiron` with the calling program's source stamp, stock list and linked packs.
/// Call once at process startup: the door and host hooks are installed for the process.
pub fn run_with(
    built_from: &'static str,
    stock_packs: &'static [&'static str],
    linked: fn() -> host_node::program::Linked,
) -> std::process::ExitCode {
    host_node::heap::hold_large_apart();
    host_node::hook::stream::install(start_rank::blend);
    host_node::hook::stream::install_judge(start_judgment::judge);
    host_node::door::install_mcp_http(mcp_http_door::start);
    host_node::door::install_built_from(built_from);
    host_node::door::install_stock_packs(stock_packs);
    // Recall's table of tokens is made beside the door once it serves, and not by the first ask after a start.
    host_node::door::install_warm_up(pack_recall_ranking::passage::make_the_token_table);
    host_node::program::install_local_models_ports(training_serve::configure_ports_with_config);
    read_pool::install();
    #[cfg(target_os = "linux")]
    host_node::native_serving::install(native::ports::quote);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() == ["built-from"] {
        println!("{built_from}");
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
    if let [host, pages, rest @ ..] = args.as_slice()
        && host == "host"
        && pages == "pages"
    {
        return pages_host::command(rest);
    }
    if let Some(code) = resident_command::command(&args) {
        return code;
    }
    if let Some(code) = mcp_books::command(&args) {
        return code;
    }
    if let Some(code) = mcp_oauth::command(&args) {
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
    if let Some(code) = host_mcp::command(&args, || linked().forms) {
        return code;
    }
    let base =
        |words: &[&str]| host_node::program::main_on("oneiron", linked, configure_ports, words);
    if let Some(code) = companion::at_the_making(&args, base) {
        return code;
    }
    host_node::program::main_with_ports("oneiron", linked, configure_ports)
}

fn configure_ports(ports: &mut core_gate::Ports) {
    decision_model::configure_ports(ports);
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

#[test]
fn run_with_serves_the_callers_stamp_stock_and_linked_packs() {
    use host_node::{door, program::Linked};
    use proofs_host::program::{Staying, said, wait_for};
    use serde_json::json;
    use std::process::Command;

    fn notes_only() -> Linked {
        Linked::default().pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
    }

    // `run` selects this test in the child and gives the entry point its real command line.
    const CHILD: &str = "HOST_HOME_RUN_WITH_TEST";
    if std::env::var_os(CHILD).is_some() {
        let code = run_with("test-build", &["notes"], notes_only);
        assert_eq!(code, ExitCode::SUCCESS);
        return;
    }
    let machine = proofs_host::Machine::new();
    let host = Staying::started(
        Command::new(std::env::current_exe().unwrap())
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .env_clear()
            .env("HOME", machine.folder())
            .env("PATH", "/usr/bin:/bin")
            .env(CHILD, "1"),
    );
    let at = door::door_in(&machine.keys());
    let ask = |method| door::ask(&at, method, &json!({}));
    let status = wait_for("the custom host", || ask("status").ok())["result"].take();
    let linked = ask("linked").unwrap();
    ask("stop").unwrap();
    said(host.ended());

    assert_eq!(status["built_from"], "test-build");
    assert_eq!(status["stock_packs_not_in_force"], json!(["notes"]));
    let packs = linked["result"]["packs"].as_array().unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0]["name"], "notes");
}
