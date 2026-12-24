//! A stand-in for a machine's cards, for a test of what samples them (`host_node::outside::peaks`): their driver's
//! tool as a real program that takes its time, and the cgroup tree of one attempt. For a test of what offers them and
//! gives a unit one (`host_node::outside::local_scope`): the programs of a machine with two cards ([`two_cards`]).

use core_pack_api::base::fingerprint::Id;
use std::process::Command;
use std::time::Duration;

/// The ids of the cards of [`two_cards`]: their nodes are `nvidia0` and `nvidia1`.
pub const CARDS: [&str; 2] = [
    "GPU-11111111-2222-3333-4444-555555555555",
    "GPU-66666666-7777-8888-9999-000000000000",
];

/// The programs of a machine with two cards, each a real program that answers the one question the host asks it: the
/// tool of the cards' driver with its report, cut to what is read of it, and `python3` with its version.
pub fn two_cards() -> impl Fn(&str) -> Command + Send + Sync + 'static {
    let card = |(minor, id): (usize, &str)| {
        format!(
            "<gpu id=\"00000000:0{minor}:00.0\">
                <product_name>NVIDIA GeForce RTX 4090</product_name>
                <uuid>{id}</uuid>
                <minor_number>{minor}</minor_number>
                <fb_memory_usage><total>24564 MiB</total><used>1 MiB</used></fb_memory_usage>
            </gpu>"
        )
    };
    let cards: String = CARDS.into_iter().enumerate().map(card).collect();
    let report = format!(
        "<nvidia_smi_log><driver_version>580.95.05</driver_version>{cards}</nvidia_smi_log>"
    );
    move |program| {
        let (question, answer) = match program {
            "nvidia-smi" => ("-q -x", report.as_str()),
            "python3" => ("--version", "Python 3.13.1"),
            _ => panic!("{program} is no program of this machine"),
        };
        // The host adds its question behind these words.
        let script = "asked=$1; shift; [ \"$*\" = \"$asked\" ] && printf '%s\\n' \"$0\"";
        let mut tool = Command::new("sh");
        tool.args(["-c", script, answer, question]);
        tool
    }
}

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
