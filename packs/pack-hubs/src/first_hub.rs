// PORTED FROM crates/oneiron/src/skill_hub/default_hub.rs @ fc850abbb26
//! The first hub and the restore of defaults: one pinned first hub, seeded offline (its row is written at the
//! first open, never fetched); a first hub an Owner deleted is not made again; a restore brings back what is
//! missing and leaves a fork alone. Also ported here: the seed rule of
//! crates/oneiron/src/store/default_skill_hub.rs and the presence rule `default_skill_present_in_txn` that
//! crates/oneiron/src/skill_hub/bootstrap.rs held for this file.

use crate::ref_policy::{HubKind, HubPin, HubSyncPolicy};

/// The released revision the first hub is pinned to: a floating branch or a lookup never changes an opened
/// vault's source.
pub const FIRST_HUB_COMMIT: &str = "cb5c8bed81981161e70db3668776dc8d34abcce9";
/// The first hub's transport and policy.
pub const FIRST_HUB_KIND: HubKind = HubKind::Git;
pub const FIRST_HUB_POLICY: HubSyncPolicy = HubSyncPolicy::PinnedCommit;
/// The folder of the hub whose entries are skills a restore brings back.
pub const SKILLS_FOLDER: &str = "skills/";

/// Whether the first open writes the first hub's row: only when no row is there (a reopen never reverts an
/// Owner's endpoint or policy) and no deletion by the Owner is recorded (a deleted first hub comes back only by
/// an explicit restore).
#[must_use]
pub const fn first_hub_needs_seed(row_present: bool, deleted_by_owner: bool) -> bool {
    !row_present && !deleted_by_owner
}

/// The entries of the first hub's listing a restore looks at: those under [`SKILLS_FOLDER`], in listing order.
pub fn restore_candidates<'a>(listing: impl IntoIterator<Item = &'a str>) -> impl Iterator<Item = &'a str> {
    listing.into_iter().filter(|entry| entry.starts_with(SKILLS_FOLDER))
}

/// One skill a taker holds, as a restore reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldSkill<'a> {
    pub name: &'a str,
    pub content_hash: &'a str,
    /// A candidate or in use (not retired or declined).
    pub in_use: bool,
    /// Its origins: `(hub, ref, pin)`.
    pub origins: &'a [(&'a str, &'a str, HubPin)],
}

/// A default is present when a skill held in use has its name and its exact bytes and an origin of exactly this
/// hub, entry and commit. A fork (other bytes) is not the default: the restore brings the default back beside it
/// and writes nothing over the fork; a present default makes the restore a no-op, with no lookup outside.
#[must_use]
pub fn default_is_present<'a>(
    held: impl IntoIterator<Item = &'a HeldSkill<'a>>,
    name: &str,
    content_hash: &str,
    origin: (&str, &str, &HubPin),
) -> bool {
    held.into_iter().any(|skill| {
        skill.in_use
            && skill.name == name
            && skill.content_hash == content_hash
            && skill.origins.iter().any(|(hub, entry, pin)| (*hub, *entry, pin) == origin)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_hub_is_seeded_once_and_never_over_a_deletion() {
        assert!(first_hub_needs_seed(false, false));
        assert!(!first_hub_needs_seed(true, false));
        assert!(!first_hub_needs_seed(false, true));
        assert_eq!((FIRST_HUB_KIND, FIRST_HUB_POLICY), (HubKind::Git, HubSyncPolicy::PinnedCommit));
        assert_eq!(FIRST_HUB_COMMIT.len(), 40);
    }

    #[test]
    fn a_restore_looks_at_skills_only() {
        let got: Vec<_> = restore_candidates(["skills/a", "packs/p", "skills/b", "models/m"]).collect();
        assert_eq!(got, ["skills/a", "skills/b"]);
    }

    #[test]
    fn a_fork_or_a_retired_skill_is_not_the_default() {
        let pin = HubPin::Commit(FIRST_HUB_COMMIT.into());
        let origins = [("first", "skills/a", pin.clone())];
        let default = HeldSkill { name: "a", content_hash: "h1", in_use: true, origins: &origins };
        let origin = ("first", "skills/a", &pin);
        assert!(default_is_present([&default], "a", "h1", origin));
        let fork = HeldSkill { content_hash: "h2", ..default.clone() };
        assert!(!default_is_present([&fork], "a", "h1", origin));
        let retired = HeldSkill { in_use: false, ..default.clone() };
        assert!(!default_is_present([&retired], "a", "h1", origin));
        let other_commit = HubPin::Commit("0".repeat(40));
        assert!(!default_is_present([&default], "a", "h1", ("first", "skills/a", &other_commit)));
    }
}
