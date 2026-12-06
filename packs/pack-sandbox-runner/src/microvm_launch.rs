// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/firecracker/launch.rs @ fc850abbb26
//! The small machine's launch, as values: the checks of the host's jailer settings and of a guest's budget before
//! boot, the machine's configuration and the jailer's arguments. Starting the process, its process group, its
//! watchdog and the files it stages are the host's (`PORTED.md`, left for the spine). Also from the old
//! `firecracker.rs` (the budget's bounds) and `firecracker/config.rs` (the settings' checks).

use std::path::{Component, Path};

/// A guest's budget of one run. Every axis must be above zero (a zero read as "unbounded" and was refused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestBudget {
    pub wall_clock_secs: u64,
    pub mem_mib: u32,
    pub pids: u32,
}

/// Ceilings of a guest's budget: the guest protocol and the guest cgroup both cap processes at 4096.
pub const MAX_GUEST_WALL_CLOCK_SECS: u64 = 86_400;
pub const MAX_GUEST_MEM_MIB: u32 = 65_536;
pub const MAX_GUEST_PIDS: u32 = 4096;
/// The memory the machine's own process takes beside the guest's, in MiB.
pub const MACHINE_OVERHEAD_MIB: u64 = 128;

/// Refuses a budget the small machine cannot hold, before boot rather than at the first guest frame.
///
/// # Errors
/// `execution budget outside supported bounds`.
pub fn check_guest_budget(budget: GuestBudget) -> Result<(), &'static str> {
    let bounded = budget.wall_clock_secs > 0 && budget.mem_mib > 0 && budget.pids > 0;
    if !bounded
        || budget.wall_clock_secs > MAX_GUEST_WALL_CLOCK_SECS
        || budget.mem_mib > MAX_GUEST_MEM_MIB
        || budget.pids > MAX_GUEST_PIDS
    {
        return Err("execution budget outside supported bounds");
    }
    Ok(())
}

/// The host's settings for the jailer, as the host read them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JailerSettings<'a> {
    pub firecracker: &'a str,
    pub jailer: &'a str,
    pub scratch_root: &'a str,
    pub chroot_base: &'a str,
    /// The identity INSIDE the jail; never root (the jailer itself runs as root).
    pub uid: u32,
    pub gid: u32,
    pub vcpus: u8,
    /// The cgroup v2 parent, provisioned by the host.
    pub cgroup_parent: &'a str,
}

/// The checks of the settings that need no file, in the old order.
///
/// # Errors
/// The old reason of the first check that fails.
pub fn check_jailer_settings(settings: &JailerSettings<'_>) -> Result<(), &'static str> {
    if settings.uid == 0 || settings.gid == 0 || !(1..=32).contains(&settings.vcpus) {
        return Err("jailer requires non-root identity and bounded vcpus");
    }
    let parent = settings.cgroup_parent;
    if parent.is_empty()
        || parent.len() > 64
        || !parent
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("invalid cgroup parent");
    }
    if [settings.firecracker, settings.jailer]
        .into_iter()
        .any(|path| !absolute_and_normalized(path))
    {
        return Err("jailer binary path must be absolute and normalized");
    }
    if [settings.scratch_root, settings.chroot_base]
        .into_iter()
        .any(|path| !absolute_and_normalized(path))
    {
        return Err("jailer state path must be absolute and normalized");
    }
    Ok(())
}

fn absolute_and_normalized(path: &str) -> bool {
    let path = Path::new(path);
    path.is_absolute()
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
}

/// A program the jailer starts (the jailer, the machine) is owned by root, executable and written by no one else.
///
/// # Errors
/// `jailer binary ownership or permissions refused`.
pub fn check_executable_owner(uid: u32, mode: u32) -> Result<(), &'static str> {
    if uid != 0 || mode & 0o111 == 0 || mode & 0o022 != 0 {
        return Err("jailer binary ownership or permissions refused");
    }
    Ok(())
}

/// Each folder above such a program is a real folder, owned by root and written by no one else.
///
/// # Errors
/// `jailer binary ancestry is not root protected`.
pub fn check_executable_ancestor(
    is_dir: bool,
    is_symlink: bool,
    uid: u32,
    mode: u32,
) -> Result<(), &'static str> {
    if !is_dir || is_symlink || uid != 0 || mode & 0o022 != 0 {
        return Err("jailer binary ancestry is not root protected");
    }
    Ok(())
}

/// The host's `cgroup.controllers` text names memory, pids and cpu.
///
/// # Errors
/// `required cgroup controllers unavailable`.
pub fn check_cgroup_controllers(controllers: &str) -> Result<(), &'static str> {
    if !["memory", "pids", "cpu"]
        .iter()
        .all(|axis| controllers.split_whitespace().any(|c| c == *axis))
    {
        return Err("required cgroup controllers unavailable");
    }
    Ok(())
}

/// The machine's configuration file: a read-only root, no network device, the guest's vsock.
#[must_use]
pub fn machine_config(vcpus: u8, budget: GuestBudget) -> serde_json::Value {
    serde_json::json!({
        "boot-source": {
            "kernel_image_path": "/kernel",
            "boot_args": "console=ttyS0 reboot=k panic=1 pci=off root=/dev/vda ro init=/sbin/oneiron-guest"
        },
        "drives": [{"drive_id": "rootfs", "path_on_host": "/rootfs", "is_root_device": true, "is_read_only": true}],
        "machine-config": {"vcpu_count": vcpus, "mem_size_mib": budget.mem_mib, "smt": false},
        "vsock": {"guest_cid": 3, "uds_path": "/vsock.sock"}
    })
}

/// The jailer's arguments: no environment, shell, network device, daemon or extra host mount; the cgroup caps the
/// guest's processes, its memory (plus the machine's own), no swap, and its CPU. `cpu_millis` is the machine's
/// share in thousandths of a CPU (the old default: 1000 for each vCPU).
#[must_use]
pub fn jailer_arguments(
    vm_id: &str,
    settings: &JailerSettings<'_>,
    budget: GuestBudget,
    cpu_millis: u32,
) -> Vec<String> {
    let memory_max = (u64::from(budget.mem_mib) + MACHINE_OVERHEAD_MIB) * 1024 * 1024;
    [
        "--id",
        vm_id,
        "--exec-file",
        settings.firecracker,
        "--uid",
        &settings.uid.to_string(),
        "--gid",
        &settings.gid.to_string(),
        "--chroot-base-dir",
        settings.chroot_base,
        "--cgroup-version",
        "2",
        "--parent-cgroup",
        settings.cgroup_parent,
        "--cgroup",
        &format!("pids.max={}", budget.pids),
        "--cgroup",
        &format!("memory.max={memory_max}"),
        "--cgroup",
        "memory.swap.max=0",
        "--cgroup",
        &format!("cpu.max={} 100000", u64::from(cpu_millis) * 100),
        "--",
        "--no-api",
        "--config-file",
        "/machine.json",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> JailerSettings<'static> {
        JailerSettings {
            firecracker: "/usr/bin/firecracker",
            jailer: "/usr/bin/jailer",
            scratch_root: "/var/lib/sandbox/scratch",
            chroot_base: "/srv/jail",
            uid: 990,
            gid: 990,
            vcpus: 2,
            cgroup_parent: "sandbox",
        }
    }

    #[test]
    fn a_budget_with_a_zero_axis_or_past_a_ceiling_is_refused_before_boot() {
        let ok = GuestBudget {
            wall_clock_secs: 30,
            mem_mib: 512,
            pids: 64,
        };
        assert_eq!(check_guest_budget(ok), Ok(()));
        let at_ceiling = GuestBudget {
            wall_clock_secs: 86_400,
            mem_mib: 65_536,
            pids: 4096,
        };
        assert_eq!(check_guest_budget(at_ceiling), Ok(()));
        for budget in [
            GuestBudget {
                wall_clock_secs: 0,
                ..ok
            },
            GuestBudget { mem_mib: 0, ..ok },
            GuestBudget { pids: 0, ..ok },
            GuestBudget {
                wall_clock_secs: 86_401,
                ..ok
            },
            GuestBudget {
                mem_mib: 65_537,
                ..ok
            },
            GuestBudget { pids: 4097, ..ok },
        ] {
            assert_eq!(
                check_guest_budget(budget),
                Err("execution budget outside supported bounds"),
                "{budget:?}"
            );
        }
    }

    #[test]
    fn the_jailer_settings_refuse_root_unbounded_vcpus_a_bad_cgroup_or_a_relative_path() {
        assert_eq!(check_jailer_settings(&settings()), Ok(()));
        let identity = "jailer requires non-root identity and bounded vcpus";
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                uid: 0,
                ..settings()
            }),
            Err(identity)
        );
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                gid: 0,
                ..settings()
            }),
            Err(identity)
        );
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                vcpus: 0,
                ..settings()
            }),
            Err(identity)
        );
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                vcpus: 33,
                ..settings()
            }),
            Err(identity)
        );
        for parent in ["", "a/b", "a b", &"x".repeat(65)] {
            let refused = check_jailer_settings(&JailerSettings {
                cgroup_parent: parent,
                ..settings()
            });
            assert_eq!(refused, Err("invalid cgroup parent"), "{parent:?}");
        }
        let binary = "jailer binary path must be absolute and normalized";
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                jailer: "bin/jailer",
                ..settings()
            }),
            Err(binary)
        );
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                firecracker: "/usr/../fc",
                ..settings()
            }),
            Err(binary)
        );
        let state = "jailer state path must be absolute and normalized";
        assert_eq!(
            check_jailer_settings(&JailerSettings {
                chroot_base: "/srv/../x",
                ..settings()
            }),
            Err(state)
        );
    }

    #[test]
    fn a_started_program_is_roots_executable_and_written_by_no_one_else() {
        assert_eq!(check_executable_owner(0, 0o755), Ok(()));
        for (uid, mode) in [(1000, 0o755), (0, 0o775), (0, 0o757), (0, 0o644)] {
            assert!(check_executable_owner(uid, mode).is_err(), "{uid} {mode:o}");
        }
        assert_eq!(check_executable_ancestor(true, false, 0, 0o755), Ok(()));
        for (is_dir, is_symlink, uid, mode) in [
            (false, false, 0, 0o755),
            (true, true, 0, 0o755),
            (true, false, 1, 0o755),
            (true, false, 0, 0o775),
        ] {
            assert!(check_executable_ancestor(is_dir, is_symlink, uid, mode).is_err());
        }
    }

    #[test]
    fn the_three_cgroup_controllers_must_be_named_as_words() {
        assert_eq!(
            check_cgroup_controllers("cpuset cpu io memory hugetlb pids rdma"),
            Ok(())
        );
        assert!(check_cgroup_controllers("cpuset io memory pids").is_err());
        assert!(check_cgroup_controllers("cpu memorys pids").is_err());
    }

    #[test]
    fn the_machine_has_a_read_only_root_and_no_network_device() {
        let config = machine_config(
            2,
            GuestBudget {
                wall_clock_secs: 30,
                mem_mib: 512,
                pids: 64,
            },
        );
        assert_eq!(config["drives"][0]["is_read_only"], true);
        assert_eq!(config["machine-config"]["mem_size_mib"], 512);
        assert!(config.get("network-interfaces").is_none());
    }

    #[test]
    fn the_jailer_caps_processes_memory_swap_and_cpu() {
        let budget = GuestBudget {
            wall_clock_secs: 30,
            mem_mib: 512,
            pids: 64,
        };
        let arguments = jailer_arguments("vm-1", &settings(), budget, 2000);
        let caps: Vec<&str> = arguments
            .windows(2)
            .filter(|pair| pair[0] == "--cgroup")
            .map(|pair| pair[1].as_str())
            .collect();
        assert_eq!(
            caps,
            [
                "pids.max=64",
                "memory.max=671088640",
                "memory.swap.max=0",
                "cpu.max=200000 100000"
            ]
        );
        assert_eq!(arguments.last().map(String::as_str), Some("/machine.json"));
        assert!(
            !arguments
                .iter()
                .any(|argument| argument == "--daemonize" || argument.starts_with("--netns"))
        );
    }
}
