// PORTED FROM crates/oneiron/src/code_sandbox/proposal.rs @ fc850abbb26
//! A change a foreign guest proposes to its caller's files, and the check at the door every proposal passes, from
//! whichever fence it came: only foreign code proposes, and a change names files of the workspace. The same rule
//! stood in `crates/oneiron-agent-runtime/src/code_sandbox/wasmtime_boundary.rs` (`validate_step_result`); it is
//! kept once, here.

use crate::fence_choice::CodeOrigin;
use crate::guest_path::{GuestMount, GuestPath};

/// One proposed change. A written file's bytes are spooled by the caller beside it, never held in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposedChange {
    Write(GuestPath),
    Delete(GuestPath),
    Rename {
        from: GuestPath,
        to: GuestPath,
    },
    /// The folder hides everything below it in the base.
    DirectoryOpaque(GuestPath),
}

/// The check at the door. Proposals are input too, not only a fence's output: a caller cannot pass the fence's
/// checks by handing one in.
///
/// # Errors
/// The old reason of the first rule the change breaks.
pub fn check_proposed_change(
    origin: CodeOrigin,
    change: &ProposedChange,
) -> Result<(), &'static str> {
    if origin != CodeOrigin::Foreign {
        return Err("sandbox proposal deltas are only for propose-only tiers");
    }
    match change {
        ProposedChange::Delete(path) if !workspace_file(path) => {
            Err("sandbox deletion must name a workspace file")
        }
        ProposedChange::Rename { from, to }
            if !workspace_file(from) || !workspace_file(to) || from == to =>
        {
            Err("sandbox rename must name distinct workspace files")
        }
        ProposedChange::DirectoryOpaque(path) if path.mount() != GuestMount::Workspace => {
            Err("opaque directory must be in workspace")
        }
        _ => Ok(()),
    }
}

fn workspace_file(path: &GuestPath) -> bool {
    path.mount() == GuestMount::Workspace && !path.relative().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_path::parse_guest_path;

    fn path(text: &str) -> GuestPath {
        parse_guest_path(text).unwrap()
    }

    #[test]
    fn own_code_proposes_nothing() {
        let write = ProposedChange::Write(path("/mnt/workspace/a"));
        assert_eq!(check_proposed_change(CodeOrigin::Foreign, &write), Ok(()));
        assert_eq!(
            check_proposed_change(CodeOrigin::Own, &write),
            Err("sandbox proposal deltas are only for propose-only tiers")
        );
    }

    #[test]
    fn a_change_handed_in_names_files_of_the_workspace() {
        let refused = [
            (
                ProposedChange::Delete(path("/mnt/workspace")),
                "sandbox deletion must name a workspace file",
            ),
            (
                ProposedChange::Delete(path("/mnt/outputs/a")),
                "sandbox deletion must name a workspace file",
            ),
            (
                ProposedChange::Rename {
                    from: path("/mnt/workspace/a"),
                    to: path("/mnt/workspace/a"),
                },
                "sandbox rename must name distinct workspace files",
            ),
            (
                ProposedChange::Rename {
                    from: path("/mnt/uploads/a"),
                    to: path("/mnt/workspace/b"),
                },
                "sandbox rename must name distinct workspace files",
            ),
            (
                ProposedChange::DirectoryOpaque(path("/mnt/skills/x")),
                "opaque directory must be in workspace",
            ),
        ];
        for (change, reason) in refused {
            assert_eq!(
                check_proposed_change(CodeOrigin::Foreign, &change),
                Err(reason),
                "{change:?}"
            );
        }
        let root_opaque = ProposedChange::DirectoryOpaque(path("/mnt/workspace"));
        assert_eq!(
            check_proposed_change(CodeOrigin::Foreign, &root_opaque),
            Ok(())
        );
    }
}
