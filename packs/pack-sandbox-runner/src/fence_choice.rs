// PORTED FROM crates/oneiron/src/code_sandbox/microvm/backend.rs @ fc850abbb26
//! Behind which fence a guest runs. Own code gets the fence inside the program. Foreign code gets the small machine
//! where one can start, else the container, else no run (old lines 332 to 352): there is no silent run without a
//! fence. The order is the Setting `sandbox.foreign.fence`; its weaker values are the Owner's to set.

/// Whose code the guest is. The old tiers `FirstPartyDreamer` (own) and `Foreign`, `Untrusted` (foreign).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeOrigin {
    Own,
    Foreign,
}

/// A fence, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fence {
    MicroVm,
    Container,
    InProgram,
    None,
}

impl Fence {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MicroVm => "microvm",
            Self::Container => "container",
            Self::InProgram => "in_program",
            Self::None => "none",
        }
    }
}

/// The values of `sandbox.foreign.fence`, strictest first: the weakest fence foreign code may get.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForeignFenceFloor {
    MicroVm,
    MicroVmElseContainer,
    InProgram,
    None,
}

impl ForeignFenceFloor {
    /// The Setting's default.
    pub const DEFAULT: Self = Self::MicroVmElseContainer;

    /// The Setting's value by name. A value that does not read counts as the strictest.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "microvm_else_container" => Self::MicroVmElseContainer,
            "in_program" => Self::InProgram,
            "none" => Self::None,
            _ => Self::MicroVm,
        }
    }

    const fn weakest(self) -> Fence {
        match self {
            Self::MicroVm => Fence::MicroVm,
            Self::MicroVmElseContainer => Fence::Container,
            Self::InProgram => Fence::InProgram,
            Self::None => Fence::None,
        }
    }
}

/// What this machine can start, as the host detected it: the small machine needs the virtualisation device AND its
/// program installed (a machine with the device and no program takes the container; old `installed_firecracker`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FencesHere {
    pub kvm_device: bool,
    pub microvm_installed: bool,
    pub container: bool,
}

/// The error word when no fence the Setting allows can start here.
pub const NO_FENCE_HERE: &str = "sandbox.no_fence_here";

/// The fence a guest runs behind. Foreign code takes the strongest fence this machine has, down to the Setting's
/// floor, and never a weaker one; the old code had no floor below the container.
///
/// # Errors
/// [`NO_FENCE_HERE`] when no fence the floor allows can start on this machine.
pub fn choose_fence(
    origin: CodeOrigin,
    floor: ForeignFenceFloor,
    here: FencesHere,
) -> Result<Fence, &'static str> {
    if origin == CodeOrigin::Own {
        return Ok(Fence::InProgram);
    }
    // CHOICE[SBX-1-floor]: `in_program` and `none` lower the floor; a strong fence still wins where one can start.
    // `none` is the Owner's "no fence" (the old merge queue's check on the host): where no strong fence can start it
    // is answered as no fence, never with the in-program fence put in its place.
    let candidates = [
        (Fence::MicroVm, here.kvm_device && here.microvm_installed),
        (Fence::Container, here.container),
        (Fence::InProgram, floor != ForeignFenceFloor::None),
        (Fence::None, true),
    ];
    candidates
        .into_iter()
        .find(|(fence, available)| *available && *fence <= floor.weakest())
        .map(|(fence, _)| fence)
        .ok_or(NO_FENCE_HERE)
}

/// A browser or native session: the small machine where installed, else the session container; own code has no
/// session fence (old `select_backend_for_session`).
///
/// # Errors
/// [`NO_FENCE_HERE`].
pub fn choose_session_fence(origin: CodeOrigin, here: FencesHere) -> Result<Fence, &'static str> {
    if origin == CodeOrigin::Own {
        return Err(NO_FENCE_HERE);
    }
    if here.kvm_device && here.microvm_installed {
        return Ok(Fence::MicroVm);
    }
    if here.container {
        return Ok(Fence::Container);
    }
    Err(NO_FENCE_HERE)
}

/// Whether foreign code on this fence can reach the engine's files and memory: the run's manifest, its receipt and
/// the vault's status then carry the taint line.
#[must_use]
pub fn foreign_code_reaches_the_engine(origin: CodeOrigin, fence: Fence) -> bool {
    origin == CodeOrigin::Foreign && matches!(fence, Fence::InProgram | Fence::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: FencesHere = FencesHere {
        kvm_device: true,
        microvm_installed: true,
        container: true,
    };
    const NONE: FencesHere = FencesHere {
        kvm_device: false,
        microvm_installed: false,
        container: false,
    };

    #[test]
    fn own_code_runs_inside_the_program_whatever_the_machine_has() {
        for floor in [ForeignFenceFloor::MicroVm, ForeignFenceFloor::None] {
            assert_eq!(
                choose_fence(CodeOrigin::Own, floor, NONE),
                Ok(Fence::InProgram)
            );
        }
    }

    #[test]
    fn foreign_code_by_default_takes_the_small_machine_else_the_container_else_no_run() {
        let floor = ForeignFenceFloor::DEFAULT;
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, floor, ALL),
            Ok(Fence::MicroVm)
        );
        // The device without the program installed takes the container.
        let device_only = FencesHere {
            microvm_installed: false,
            ..ALL
        };
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, floor, device_only),
            Ok(Fence::Container)
        );
        let program_only = FencesHere {
            kvm_device: false,
            ..ALL
        };
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, floor, program_only),
            Ok(Fence::Container)
        );
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, floor, NONE),
            Err(NO_FENCE_HERE)
        );
        assert_eq!(
            choose_fence(
                CodeOrigin::Foreign,
                ForeignFenceFloor::MicroVm,
                program_only
            ),
            Err(NO_FENCE_HERE)
        );
    }

    #[test]
    fn a_weaker_floor_set_by_the_owner_runs_foreign_code_with_the_taint_line() {
        let fence = choose_fence(CodeOrigin::Foreign, ForeignFenceFloor::InProgram, NONE).unwrap();
        assert_eq!(fence, Fence::InProgram);
        assert!(foreign_code_reaches_the_engine(CodeOrigin::Foreign, fence));
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, ForeignFenceFloor::InProgram, ALL),
            Ok(Fence::MicroVm)
        );
        assert!(!foreign_code_reaches_the_engine(
            CodeOrigin::Foreign,
            Fence::Container
        ));
        assert!(!foreign_code_reaches_the_engine(
            CodeOrigin::Own,
            Fence::InProgram
        ));
    }

    /// SECOND-READING MED `body.rs:76`, READING MED `fence_choice.rs:97`: the Owner's `none` is no fence where no
    /// strong fence can start, never the in-program fence put in its place; a strong fence still wins.
    #[test]
    fn the_owners_none_gives_no_fence_where_no_strong_fence_can_start() {
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, ForeignFenceFloor::None, NONE),
            Ok(Fence::None)
        );
        assert_eq!(
            choose_fence(CodeOrigin::Foreign, ForeignFenceFloor::None, ALL),
            Ok(Fence::MicroVm)
        );
        assert!(foreign_code_reaches_the_engine(CodeOrigin::Foreign, Fence::None));
    }

    #[test]
    fn a_setting_value_that_does_not_read_counts_as_the_strictest() {
        assert_eq!(
            ForeignFenceFloor::from_name("in_program"),
            ForeignFenceFloor::InProgram
        );
        assert_eq!(
            ForeignFenceFloor::from_name("In_Program"),
            ForeignFenceFloor::MicroVm
        );
        assert_eq!(ForeignFenceFloor::from_name(""), ForeignFenceFloor::MicroVm);
    }

    #[test]
    fn a_session_takes_a_strong_fence_or_none() {
        assert_eq!(
            choose_session_fence(CodeOrigin::Foreign, ALL),
            Ok(Fence::MicroVm)
        );
        let container = FencesHere {
            kvm_device: true,
            microvm_installed: false,
            container: true,
        };
        assert_eq!(
            choose_session_fence(CodeOrigin::Foreign, container),
            Ok(Fence::Container)
        );
        assert_eq!(
            choose_session_fence(CodeOrigin::Foreign, NONE),
            Err(NO_FENCE_HERE)
        );
        assert_eq!(
            choose_session_fence(CodeOrigin::Own, ALL),
            Err(NO_FENCE_HERE)
        );
    }
}
