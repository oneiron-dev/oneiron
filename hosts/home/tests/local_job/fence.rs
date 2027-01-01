use host_node::forms::WalkForms;
use proofs_host::Build;
use tempfile::TempDir;

// macOS ships /usr/bin/python3 as a developer-tools launcher. Its sealed
// copy traps before the first import. QuickJS uses the same Gate and grants.
#[cfg(target_os = "macos")]
pub fn runner(build: Build, _: &TempDir, walk: WalkForms) -> Build {
    build.opening_with(move |opening| {
        opening.forms.push(walk);
        proofs_host::seats::runs_programs(opening);
    })
}

#[cfg(not(target_os = "macos"))]
pub fn runner(build: Build, runs: &TempDir, _: WalkForms) -> Build {
    use core_pack_api::runner::FENCE_IN_PROGRAM;
    use host_node::fenced_code::FencedPython;
    use std::sync::Arc;

    let mut roots = Vec::new();
    for folder in host_node::sandbox_run::READABLE {
        if let Ok(path) = std::fs::canonicalize(folder)
            && !roots.iter().any(|root| path.starts_with(root))
        {
            roots.push(path);
        }
    }
    let python = FencedPython::admitted(runs.path().to_owned(), roots).unwrap();
    build.with_in_program_runner(FENCE_IN_PROGRAM, Arc::new(python))
}
