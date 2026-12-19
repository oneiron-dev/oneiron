//! Host-node's sandbox supervisor re-execs its own binary as sandbox-guest.
//! Keep that entry here rather than giving a builder a host CLI or a door.
use host_node::sandbox_run::{self, Admitted, Carriage};
use pack_program::forms::ProcessRequest;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [guest, run, shell] if guest == "sandbox-guest" && shell == "--sh" => {
            sandbox_run::guest(run, true)
        }
        [scratch] => run(Path::new(scratch)),
        _ => ExitCode::from(2),
    }
}

// A carried directory is visible to the guest. A shared directory or a link
// to an existing folder must never substitute for fresh private scratch.
fn private_scratch(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    meta.is_dir()
        && meta.permissions().mode() & 0o777 == 0o700
        && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

fn run(scratch: &Path) -> ExitCode {
    let Ok(request) = serde_json::from_reader::<_, ProcessRequest>(std::io::stdin()) else {
        return ExitCode::from(2);
    };
    if !request.tree || !request.fenced || request.owners || !request.admit.is_empty() {
        return ExitCode::from(2);
    }
    if !private_scratch(scratch) {
        return ExitCode::from(2);
    }
    let carry = Carriage {
        git: true,
        scratch: Some(scratch.into()),
        ..Default::default()
    };
    // Every run starts from this environment, the request's own pairs after it. Nothing
    // is inherited, so no socket or key folder of this process reaches the program.
    let home = scratch.display().to_string();
    let base = [
        ("PATH", "/usr/local/bin:/usr/bin:/bin"),
        ("HOME", home.as_str()),
        ("TMPDIR", home.as_str()),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("LC_ALL", "C"),
    ];
    let pairs: Vec<_> = base
        .into_iter()
        .chain(request.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let pairs: Vec<_> = pairs.iter().map(String::as_str).collect();
    let receipt = sandbox_run::fenced_shell_carrying(
        Path::new(&request.worktree),
        &request.command,
        &pairs,
        request.keep as usize,
        &Admitted::default(),
        &carry,
    );
    match receipt {
        Ok(r) => {
            println!(
                "{}",
                serde_json::json!({"exit":r.exit, "out":r.out, "err":r.err,
                "fence":r.fence, "admitted":r.admitted, "carried":r.carried})
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
