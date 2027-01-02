//! Retirement of the Python watchers and `sol`: the systemd units that replace them (as plain strings, printed by
//! `kagebunshin --print-systemd-units`), the map of what replaces what, and the cutover checklist.

use std::fmt::Write as _;
use std::path::PathBuf;

/// What one unit set is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitSpec {
    pub resident: String,
    pub vault: String,
    pub vault_dir: PathBuf,
    pub exe: PathBuf,
    pub home: PathBuf,
    pub door: PathBuf,
    pub key_dir: PathBuf,
    pub state_dir: PathBuf,
    pub cpa_url: String,
    pub default_model: String,
    pub default_effort: String,
}

impl UnitSpec {
    /// The Nyx unit set of the Move-In vault, as the Python watchers ran it.
    pub fn movein(resident: &str, exe: PathBuf) -> Self {
        let home = PathBuf::from("/home/lexi");
        let vault_dir = home.join(".local/share/oneiron/movein-20261228");
        let lower = resident.to_lowercase();
        Self {
            resident: resident.into(),
            vault: "movein-20261228".into(),
            door: vault_dir.join("seats/door"),
            key_dir: vault_dir.join(format!("keys/{lower}")),
            state_dir: home.join(format!(".local/state/oneiron-{lower}-kagebunshin")),
            vault_dir,
            exe,
            home,
            cpa_url: "http://127.0.0.1:8317/v1".into(),
            default_model: "muse-ember-1.1".into(),
            default_effort: "max".into(),
        }
    }
}

/// One retired piece and what replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retirement {
    pub retired: &'static str,
    pub replaced_by: &'static str,
    pub unit: &'static str,
}

pub const RETIRED: [Retirement; 9] = [
    Retirement {
        retired: "movein-20261228/bin/nyx_seat_runner.py (room seat + lane supervisor)",
        replaced_by: "kagebunshin::room_seat (settler 3.5/6.5/18 s, /stop bypass, sub.open bridge + safety scan, sha256 delivery) on clock lanes",
        unit: "oneiron-kagebunshin-room@<resident>.service",
    },
    Retirement {
        retired: "movein-20261228/bin/nyx_seatattach_worker.py (Nyx seatattach daemon)",
        replaced_by: "kagebunshin::supervisor::Supervisor::serve (attach/take/alive/ack/result, fenced lanes, run-id cancel)",
        unit: "oneiron-kagebunshin@<resident>.service",
    },
    Retirement {
        retired: "movein-20261228/bin/seatattach_cli_adapter.py (multi-harness worker)",
        replaced_by: "kagebunshin::supervisor + kagebunshin::drivers registry",
        unit: "oneiron-kagebunshin@<resident>.service",
    },
    Retirement {
        retired: "patches/seatattach-driver (unlanded Rust port: CliDoor subprocess, non-atomic state, /proc kill)",
        replaced_by: "kagebunshin::{door::HostDoor, persist, process}",
        unit: "oneiron-kagebunshin@<resident>.service",
    },
    Retirement {
        retired: "movein-20261228/bin/nyx-seat-client + `oneiron --as … call` subprocess hop",
        replaced_by: "kagebunshin::door::HostDoor (host_door_client::call_as)",
        unit: "(in-process)",
    },
    Retirement {
        retired: "tools/neon_seat_turn.py (agy account pool, private homes, fallback)",
        replaced_by: "kagebunshin::drivers::antigravity (AccountPool, CLI + ACP JSON-RPC, start-up quiesce)",
        unit: "(in-process)",
    },
    Retirement {
        retired: "tools/fable_review.py (direct CPA credit call)",
        replaced_by: "kagebunshin::drivers::raw_api (Anthropic /v1/messages flavor on the CPA)",
        unit: "(in-process)",
    },
    Retirement {
        retired: "sol (prime-agent wrapper) and rlm.spawn",
        replaced_by: "kagebunshin::drivers::raw_api::OneironNativeDriver + fork.spawn_shadow (DoorShadowSpawner / LocalShadowSpawner)",
        unit: "oneiron-kagebunshin@<resident>.service",
    },
    Retirement {
        retired: "room watchers (per-room Python lanes, prctl PDEATHSIG)",
        replaced_by: "clock lanes (hosts/node/src/clock/lanes.rs, lane-keyed F18) + kagebunshin room seat",
        unit: "oneiron-kagebunshin-room@<resident>.service",
    },
];

fn environment(spec: &UnitSpec) -> String {
    let mut env = String::new();
    for (k, v) in [
        ("HOME", spec.home.display().to_string()),
        ("PATH", format!("{}/.local/bin:/usr/local/bin:/usr/bin:/bin", spec.home.display())),
        ("KAGEBUNSHIN_RESIDENT", spec.resident.clone()),
        ("ONEIRON_VAULT_NAME", spec.vault.clone()),
        ("ONEIRON_VAULT_DIR", spec.vault_dir.display().to_string()),
        ("ONEIRON_DOOR", spec.door.display().to_string()),
        ("ONEIRON_AS", spec.key_dir.display().to_string()),
        ("KAGEBUNSHIN_STATE", spec.state_dir.display().to_string()),
        ("KAGEBUNSHIN_CPA_URL", spec.cpa_url.clone()),
        ("KAGEBUNSHIN_DEFAULT_MODEL", spec.default_model.clone()),
        ("KAGEBUNSHIN_DEFAULT_EFFORT", spec.default_effort.clone()),
    ] {
        let _ = writeln!(env, "Environment={k}={v}");
    }
    env
}

fn unit(spec: &UnitSpec, description: &str, verb: &str) -> String {
    format!(
        "[Unit]\nDescription={description} ({resident}, {vault})\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\n{env}ExecStart={exe} {verb}\nRestart=on-failure\nRestartSec=5\n# SIGTERM ends every fork's process group (grace, then SIGKILL) and saves the state atomically.\nKillMode=mixed\nKillSignal=SIGTERM\nTimeoutStopSec=30\nUMask=0077\nNoNewPrivileges=yes\n\n[Install]\nWantedBy=default.target\n",
        resident = spec.resident,
        vault = spec.vault,
        env = environment(spec),
        exe = spec.exe.display(),
    )
}

/// The unit files, by name.
pub fn units(spec: &UnitSpec) -> Vec<(String, String)> {
    let lower = spec.resident.to_lowercase();
    vec![
        (
            format!("oneiron-kagebunshin@{lower}.service"),
            unit(spec, "Kagebunshin native fork supervisor (seat attach, Wood/Shadow clones)", "serve"),
        ),
        (
            format!("oneiron-kagebunshin-room@{lower}.service"),
            unit(spec, "Kagebunshin native room seat", "room-seat"),
        ),
    ]
}

/// The units the new ones replace (stopped and disabled at cutover).
pub const RETIRED_UNITS: [&str; 4] = [
    "nyx-seat-runner.service",
    "nyx-seatattach-worker.service",
    "seatattach-cli-adapter.service",
    "sol-door.service",
];

/// The ordered cutover checklist.
pub fn cutover_checklist(spec: &UnitSpec) -> String {
    let lower = spec.resident.to_lowercase();
    let mut out = String::from("# Kagebunshin cutover checklist\n\n");
    let steps = [
        format!("Build `kagebunshin` on the runner and install it at {}.", spec.exe.display()),
        format!("`{} probe` — every driver answers (CPA {} reached, claude-pool/agy/codex found, agy pool ready).", spec.exe.display(), spec.cpa_url),
        "Quiesce the Python watchers: post nothing new to the seat; wait for every carried run to post its result.".into(),
        format!("`systemctl --user stop {}`; `systemctl --user disable` the same.", RETIRED_UNITS.join(" ")),
        format!("Copy the Python state's cursor into {}/kagebunshin-state.json (or start at cursor 0: spawns re-register, results are idempotent by call name).", spec.state_dir.display()),
        "Install the units (`kagebunshin --print-systemd-units`) into ~/.config/systemd/user/ and `systemctl --user daemon-reload`.".into(),
        format!("`systemctl --user enable --now oneiron-kagebunshin@{lower}.service oneiron-kagebunshin-room@{lower}.service`."),
        "Prove: one dispatch.spawn Wood Clone posts `wood_clone.report`; one Shadow Clone posts `shadow_clone.summary`; `/stop` mid-turn ends the run's process group; a muse-ember-1.1@max turn spawns a nested Shadow Clone through fork.spawn_shadow.".into(),
        "Delete the retired executables (nyx_seat_runner.py, nyx_seatattach_worker.py, seatattach_cli_adapter.py, neon_seat_turn.py imports, nyx-seat-client, sol) once a day has passed clean.".into(),
        "Roll back: stop the two kagebunshin units, re-enable the retired units; the vault state is untouched (results are idempotent).".into(),
    ];
    for (n, step) in steps.iter().enumerate() {
        let _ = writeln!(out, "{}. {step}", n + 1);
    }
    out.push_str("\n## What replaces what\n\n| Retired | Replaced by | Unit |\n|---|---|---|\n");
    for r in RETIRED {
        let _ = writeln!(out, "| {} | {} | {} |", r.retired, r.replaced_by, r.unit.replace("<resident>", &lower));
    }
    out
}

/// `kagebunshin --print-systemd-units [--resident R] [--exe PATH]` and `--print-cutover`: the text to print, or
/// `None` when the arguments ask for neither.
pub fn print_args(args: &[String]) -> Option<String> {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let resident = value("--resident").unwrap_or_else(|| "Nyx".into());
    let exe = value("--exe").map_or_else(
        || std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/home/lexi/.local/bin/kagebunshin")),
        PathBuf::from,
    );
    let spec = UnitSpec::movein(&resident, exe);
    if args.iter().any(|a| a == "--print-systemd-units") {
        let mut out = String::new();
        for (name, text) in units(&spec) {
            let _ = writeln!(out, "# ---- {name}\n{text}");
        }
        return Some(out);
    }
    if args.iter().any(|a| a == "--print-cutover") {
        return Some(cutover_checklist(&spec));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_name_every_setting_and_the_checklist_maps_every_retired_piece() {
        let args: Vec<String> = ["--print-systemd-units", "--resident", "Nyx", "--exe", "/opt/kagebunshin"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let text = print_args(&args).unwrap();
        assert!(text.contains("# ---- oneiron-kagebunshin@nyx.service"));
        assert!(text.contains("# ---- oneiron-kagebunshin-room@nyx.service"));
        assert!(text.contains("ExecStart=/opt/kagebunshin serve"));
        assert!(text.contains("ExecStart=/opt/kagebunshin room-seat"));
        for key in ["ONEIRON_DOOR", "ONEIRON_AS", "ONEIRON_VAULT_NAME", "KAGEBUNSHIN_STATE", "KAGEBUNSHIN_CPA_URL"] {
            assert!(text.contains(&format!("Environment={key}=")), "{key}");
        }
        assert!(text.contains("Environment=KAGEBUNSHIN_DEFAULT_MODEL=muse-ember-1.1"));
        assert!(!text.contains("python"), "no Python in any unit");
        let checklist = print_args(&["--print-cutover".to_owned()]).unwrap();
        for piece in ["nyx_seat_runner.py", "nyx_seatattach_worker.py", "seatattach_cli_adapter.py", "neon_seat_turn.py", "sol"] {
            assert!(checklist.contains(piece), "{piece}");
        }
        assert!(print_args(&["serve".to_owned()]).is_none());
        // The units carry the settings SupervisorConfig::from_env requires.
        let spec = UnitSpec::movein("Nyx", "/x".into());
        let env = environment(&spec);
        let get = |k: &str| {
            env.lines()
                .find_map(|l| l.strip_prefix("Environment=")?.strip_prefix(&format!("{k}=")).map(str::to_owned))
        };
        let cfg = crate::kagebunshin::supervisor::SupervisorConfig::from_env(get).unwrap();
        assert_eq!(cfg.vault, "movein-20261228");
        assert_eq!(cfg.default_tuple.model, "muse-ember-1.1");
    }
}
