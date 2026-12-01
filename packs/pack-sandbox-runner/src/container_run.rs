// PORTED FROM crates/oneiron-agent-runtime/src/code_sandbox/microvm/container.rs @ fc850abbb26
//! The fenced container's run, as values: the guest it starts (who, with what limits, which program) and how a run
//! ends once the exchange with its guest is over. Starting the container, the watcher that holds it until its input
//! closes (FIX 8013) and the threads around the exchange are the host's (`PORTED.md`, left for the spine).

use crate::guest_frame::GuestExit;
use crate::microvm_launch::GuestBudget;

/// The identity the guest runs under inside the container: never root.
pub const CONTAINER_GUEST_UID: u32 = 10001;
/// The guest's share of a CPU, in thousandths.
pub const CONTAINER_GUEST_CPU_MILLIS: u32 = 1000;
/// The guest program and its one argument.
pub const CONTAINER_GUEST_COMMAND: [&str; 2] = ["/usr/local/bin/oneiron-guest", "--container"];

/// The guest the container starts: no mount of the host's (read-only or not), the engine's system-call fence, and a
/// scratch in memory as large as the guest's memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerGuest {
    pub uid: u32,
    pub gid: u32,
    pub memory_mib: u32,
    pub cpu_millis: u32,
    pub pids: u32,
    pub tmpfs_mib: u32,
}

/// The guest for one run, after its checks: a bounded budget and an armed relay for its network.
///
/// # Errors
/// `unbounded or unarmed container`.
pub fn container_guest(
    budget: GuestBudget,
    relay_armed: bool,
) -> Result<ContainerGuest, &'static str> {
    let bounded = budget.wall_clock_secs > 0 && budget.mem_mib > 0 && budget.pids > 0;
    if !bounded || !relay_armed {
        return Err("unbounded or unarmed container");
    }
    Ok(ContainerGuest {
        uid: CONTAINER_GUEST_UID,
        gid: CONTAINER_GUEST_UID,
        memory_mib: budget.mem_mib,
        cpu_millis: CONTAINER_GUEST_CPU_MILLIS,
        pids: budget.pids,
        tmpfs_mib: budget.mem_mib,
    })
}

/// Why an exchange with the guest ended without an exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeRefusal {
    /// A proposal or an output met the host's disk floor (FIX 7650).
    DiskFloor,
    /// The host's memory could not hold a lowering (FIX 8674).
    OutOfMemory,
    Other(&'static str),
}

/// How the run ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerRunEnd {
    /// The guest was abandoned and nothing of the run's own explains it: `sandbox abandoned`.
    Abandoned,
    /// The exchange's own refusal stands.
    Refused(ExchangeRefusal),
    /// The guest exited. Its proposals are kept for collection only when it exited 0: a failed guest keeps its program
    /// error and leaves nothing to collect (FIX 9209).
    Exited {
        exit: GuestExit,
        keep_proposals: bool,
    },
}

/// The end of a run, from the exchange's result, whether its session was abandoned (the watcher's or the session's
/// word) and whether the caller's output store refused a frame. A run the host itself ended (the disk floor, memory,
/// a refused output) keeps its own outcome; an abandoned one otherwise ends as abandoned, whatever the guest answered.
/// A cancel the caller saw wins over all of this, before it is called.
#[must_use]
pub fn container_run_end(
    exchange: Result<GuestExit, ExchangeRefusal>,
    abandoned: bool,
    output_failed: bool,
) -> ContainerRunEnd {
    let ended_by_host = matches!(
        exchange,
        Err(ExchangeRefusal::DiskFloor | ExchangeRefusal::OutOfMemory)
    ) || output_failed;
    if abandoned && !ended_by_host {
        return ContainerRunEnd::Abandoned;
    }
    match exchange {
        Err(refusal) => ContainerRunEnd::Refused(refusal),
        Ok(exit) => ContainerRunEnd::Exited {
            keep_proposals: exit.status == 0,
            exit,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exit(status: i32) -> GuestExit {
        GuestExit {
            status,
            result_json: None,
            guest_error: None,
            changes: Vec::new(),
        }
    }

    #[test]
    fn the_guest_runs_as_no_root_with_its_budget_and_an_armed_relay() {
        let budget = GuestBudget {
            wall_clock_secs: 30,
            mem_mib: 512,
            pids: 64,
        };
        let guest = container_guest(budget, true).unwrap();
        assert_eq!(
            (
                guest.uid,
                guest.gid,
                guest.memory_mib,
                guest.tmpfs_mib,
                guest.pids
            ),
            (10001, 10001, 512, 512, 64)
        );
        assert_eq!(
            container_guest(budget, false),
            Err("unbounded or unarmed container")
        );
        let unbounded = GuestBudget { pids: 0, ..budget };
        assert_eq!(
            container_guest(unbounded, true),
            Err("unbounded or unarmed container")
        );
    }

    #[test]
    fn fix_8013_an_abandoned_guest_ends_as_abandoned_even_with_an_answer() {
        assert_eq!(
            container_run_end(Ok(exit(0)), true, false),
            ContainerRunEnd::Abandoned
        );
        let other = Err(ExchangeRefusal::Other("guest frame read failed"));
        assert_eq!(
            container_run_end(other, true, false),
            ContainerRunEnd::Abandoned
        );
    }

    #[test]
    fn fix_7650_and_8674_a_run_the_host_ended_keeps_its_own_outcome() {
        for refusal in [ExchangeRefusal::DiskFloor, ExchangeRefusal::OutOfMemory] {
            assert_eq!(
                container_run_end(Err(refusal.clone()), true, false),
                ContainerRunEnd::Refused(refusal)
            );
        }
        assert_eq!(
            container_run_end(Err(ExchangeRefusal::Other("x")), true, true),
            ContainerRunEnd::Refused(ExchangeRefusal::Other("x"))
        );
    }

    #[test]
    fn fix_9209_only_a_guest_that_exited_0_leaves_proposals_to_collect() {
        assert_eq!(
            container_run_end(Ok(exit(0)), false, false),
            ContainerRunEnd::Exited {
                exit: exit(0),
                keep_proposals: true
            }
        );
        assert_eq!(
            container_run_end(Ok(exit(3)), false, false),
            ContainerRunEnd::Exited {
                exit: exit(3),
                keep_proposals: false
            }
        );
    }
}
