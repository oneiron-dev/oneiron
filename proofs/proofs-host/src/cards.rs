//! A stand-in for a machine's cards, for a test of what samples them (`host_node::outside::peaks`): their driver's
//! tool as a real program that takes its time, and the cgroup tree of one attempt.

use core_pack_api::base::fingerprint::Id;
use std::process::Command;
use std::time::Duration;

/// The cards' tool: it sleeps for `nap` before it says which card there is, and says at once that the process `pid`
/// holds `mib` MiB of it.
pub fn card_tool(nap: Duration, pid: u32, mib: u64) -> impl Fn() -> Command + Send + 'static {
    let nap = nap.as_secs_f64();
    let cards = format!("sleep {nap}; echo 'card-a, 250.5, 61'");
    let processes = format!("echo 'card-a, {pid}, {mib}'");
    // The shell reads the question, the first word behind the script, as `$0`.
    let script = format!("case $0 in --query-gpu=*) {cards};; *) {processes};; esac");
    move || {
        let mut tool = Command::new("sh");
        tool.args(["-c", &script]);
        tool
    }
}

/// The cgroup tree of a machine that runs the attempt `key` as its one process `pid`.
pub fn cgroups_of(key: Id, pid: u32) -> tempfile::TempDir {
    let tree = tempfile::tempdir().expect("a temporary folder");
    let slice = tree.path().join(format!(
        "oneiron.slice/oneiron-job.slice/oneiron-job-{}.slice",
        key.to_hex()
    ));
    std::fs::create_dir_all(&slice).expect("the attempt's cgroup");
    std::fs::write(slice.join("cgroup.procs"), format!("{pid}\n")).expect("its process");
    tree
}
