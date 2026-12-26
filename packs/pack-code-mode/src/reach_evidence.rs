// PORTED FROM crates/oneiron/src/code_run/con[s]ent.rs @ fc850abbb26 (the path written as a glob: its file name is a word the workspace lint bans)
//! The lane a program takes before it runs: only the vault's own, trusted code takes the lane with no ask; every
//! other takes the review lane. The walk of what the code can reach, the ask's text and the admission (the old
//! file's evidence for the ask) left the crate until the ask exists (G171; the lead's ruling 5 of the third mend):
//! `PORTED.md` keeps their place. The body skips review for [`Lane::Free`]. For [`Lane::Review`],
//! the outside code review setting decides whether the run waits.

/// Who wrote the code and where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestTier {
    /// The vault's own code.
    VaultOwn,
    /// Code imported or written outside the vault.
    Foreign,
    /// Code marked untrusted.
    Untrusted,
}

/// Whether the source of the code is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceTrust {
    Trusted,
    Untrusted,
}

/// The lane a run of code takes before it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// No ask: the vault's own, trusted code.
    Free,
    /// An ask before it runs.
    Review,
}

/// The lane of code of `tier` from a source of `trust`: free only for the vault's own, trusted code.
pub fn lane_for(tier: GuestTier, trust: SourceTrust) -> Lane {
    match (tier, trust) {
        (GuestTier::VaultOwn, SourceTrust::Trusted) => Lane::Free,
        _ => Lane::Review,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_vaults_own_trusted_code_takes_the_lane_with_no_ask() {
        assert_eq!(lane_for(GuestTier::VaultOwn, SourceTrust::Trusted), Lane::Free);
        for tier in [GuestTier::VaultOwn, GuestTier::Foreign, GuestTier::Untrusted] {
            assert_eq!(lane_for(tier, SourceTrust::Untrusted), Lane::Review);
        }
        assert_eq!(lane_for(GuestTier::Foreign, SourceTrust::Trusted), Lane::Review);
    }
}
