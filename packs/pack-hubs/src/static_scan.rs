// PORTED FROM crates/oneiron/src/skill_scan.rs @ fc850abbb26
//! The engine's own static pass over fetched bytes, the first filler of `hubs.scanner`: a pure, deterministic
//! pass whose receipt is a signal. It flags known bad shapes; it never declares bytes safe, so its verdict is
//! `Suspicious` or `Unknown`, never `Clean`, and it never mints `Critical` or `Prohibited`.

use crate::signal::{ScanCompleteness, ScanRiskLevel, ScanVerdict, SignalReceipt, SkillGovernance};

/// The provider of the static pass over a skill package. Versioned in the word: a pass with other checks is
/// another provider, whose records stand beside these.
pub const STATIC_SCAN_PROVIDER: &str = "oneiron.static.v1";
/// The provider of the static pass over a whole pack tree, knowledge-only parts included.
pub const STATIC_PACK_SCAN_PROVIDER: &str = "oneiron.static.pack.v1";

/// How many entries of each kind a package's declared capability surface holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeclaredSurface {
    pub env: usize,
    pub bins: usize,
    pub mcp: usize,
    pub allowed_tools: usize,
}

/// The scan budget IS the admission envelope: the values of `hubs.package.file_max_bytes` and
/// `hubs.package.max_bytes`. A smaller budget was a bypass (a credential parked past the prefix rode in while the
/// receipt said only `Partial`), so everything a package may carry is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanBudget {
    pub file_max_bytes: usize,
    pub package_max_bytes: usize,
}

/// The static pass over a skill package's files and its encoded record, at `scanned_at`.
///
/// Three checks; the receipt carries the highest risk: (1) a credential in a file (read up to the budget) or in
/// the record is `High`; (2) a declared `env` need is `Medium`, any other declared surface `Low`; (3) an empty
/// tree, or a file read only to the budget, makes the scan `Partial`. `carries_credential` is the core's
/// credential detector, handed in: the pack keeps no second set of patterns.
#[must_use]
pub fn static_skill_scan(
    files: &[&[u8]],
    record: &[u8],
    surface: DeclaredSurface,
    budget: ScanBudget,
    scanned_at: u64,
    carries_credential: impl Fn(&[u8]) -> bool,
) -> SignalReceipt {
    let mut risk = ScanRiskLevel::None;
    let mut complete = !files.is_empty();
    let mut remaining = budget.package_max_bytes;
    for content in files {
        let limit = budget.file_max_bytes.min(remaining);
        let scanned = if content.len() > limit {
            complete = false;
            &content[..limit]
        } else {
            content
        };
        remaining -= scanned.len();
        if carries_credential(scanned) {
            risk = risk.max(ScanRiskLevel::High);
        }
    }
    if carries_credential(record) {
        risk = risk.max(ScanRiskLevel::High);
    }
    if surface.env > 0 {
        risk = risk.max(ScanRiskLevel::Medium);
    } else if surface.bins + surface.mcp + surface.allowed_tools > 0 {
        risk = risk.max(ScanRiskLevel::Low);
    }
    receipt(STATIC_SCAN_PROVIDER, scanned_at, risk, complete)
}

/// The static pass over a pack tree, every file whole (FIX 11142: a local pack takes any size, so a budget would
/// label an ordinary tree `Partial`); only an empty tree is `Partial`. The tree reaches it already bounded by
/// the package's own bounds.
#[must_use]
pub fn static_pack_scan(files: &[&[u8]], scanned_at: u64, carries_credential: impl Fn(&[u8]) -> bool) -> SignalReceipt {
    let risk = if files.iter().any(|content| carries_credential(content)) { ScanRiskLevel::High } else { ScanRiskLevel::None };
    receipt(STATIC_PACK_SCAN_PROVIDER, scanned_at, risk, !files.is_empty())
}

fn receipt(provider: &'static str, scanned_at: u64, risk: ScanRiskLevel, complete: bool) -> SignalReceipt {
    let flagged = risk >= ScanRiskLevel::High;
    SignalReceipt {
        provider: provider.to_owned(),
        scanned_at,
        verdict: if flagged { ScanVerdict::Suspicious } else { ScanVerdict::Unknown },
        risk,
        completeness: if complete { ScanCompleteness::Complete } else { ScanCompleteness::Partial },
        governance: if flagged { SkillGovernance::Discouraged } else { SkillGovernance::Recommended },
        scanned_at_declared: None,
        static_input_digest: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: ScanBudget = ScanBudget { file_max_bytes: 16, package_max_bytes: 24 };

    fn marked(bytes: &[u8]) -> bool {
        bytes.windows(6).any(|window| window == b"SECRET")
    }

    #[test]
    fn a_credential_is_high_and_suspicious_never_clean() {
        let receipt = static_skill_scan(&[b"a SECRET here"], b"record", DeclaredSurface::default(), BUDGET, 7, marked);
        assert_eq!((receipt.risk, receipt.verdict, receipt.governance), (ScanRiskLevel::High, ScanVerdict::Suspicious, SkillGovernance::Discouraged));
        let receipt = static_skill_scan(&[b"plain"], b"record", DeclaredSurface::default(), BUDGET, 7, marked);
        assert_eq!((receipt.risk, receipt.verdict, receipt.completeness), (ScanRiskLevel::None, ScanVerdict::Unknown, ScanCompleteness::Complete));
        assert_eq!(receipt.provider, STATIC_SCAN_PROVIDER);
    }

    #[test]
    fn a_credential_in_the_record_counts() {
        let receipt = static_skill_scan(&[b"plain"], b"SECRET", DeclaredSurface::default(), BUDGET, 7, marked);
        assert_eq!(receipt.risk, ScanRiskLevel::High);
    }

    #[test]
    fn env_is_medium_and_other_surface_is_low() {
        let env = DeclaredSurface { env: 1, bins: 1, ..DeclaredSurface::default() };
        assert_eq!(static_skill_scan(&[b"x"], b"", env, BUDGET, 0, marked).risk, ScanRiskLevel::Medium);
        let tools = DeclaredSurface { allowed_tools: 1, ..DeclaredSurface::default() };
        assert_eq!(static_skill_scan(&[b"x"], b"", tools, BUDGET, 0, marked).risk, ScanRiskLevel::Low);
    }

    #[test]
    fn an_empty_tree_or_a_file_past_the_budget_is_partial() {
        assert_eq!(static_skill_scan(&[], b"", DeclaredSurface::default(), BUDGET, 0, marked).completeness, ScanCompleteness::Partial);
        let receipt = static_skill_scan(&[&[b'a'; 17]], b"", DeclaredSurface::default(), BUDGET, 0, marked);
        assert_eq!(receipt.completeness, ScanCompleteness::Partial);
        // The package budget runs out across files: the second file is read only 8 bytes far.
        let receipt = static_skill_scan(&[&[b'a'; 16], b"12345678SECRET"], b"", DeclaredSurface::default(), BUDGET, 0, marked);
        assert_eq!((receipt.completeness, receipt.risk), (ScanCompleteness::Partial, ScanRiskLevel::None));
    }

    #[test]
    fn a_credential_parked_past_the_first_megabyte_is_still_found() {
        let budget = ScanBudget { file_max_bytes: 16 * 1024 * 1024, package_max_bytes: 32 * 1024 * 1024 };
        let mut content = vec![b'a'; 1024 * 1024 + 1];
        content.extend_from_slice(b"SECRET");
        let receipt = static_skill_scan(&[&content], b"", DeclaredSurface::default(), budget, 0, marked);
        assert_eq!((receipt.risk, receipt.completeness), (ScanRiskLevel::High, ScanCompleteness::Complete));
    }

    #[test]
    fn fix_11142_the_pack_pass_reads_every_file_whole() {
        let big = [b'a'; 64];
        let mut tail = big.to_vec();
        tail.extend_from_slice(b"SECRET");
        let receipt = static_pack_scan(&[&tail], 3, marked);
        assert_eq!((receipt.risk, receipt.completeness), (ScanRiskLevel::High, ScanCompleteness::Complete));
        assert_eq!(static_pack_scan(&[], 3, marked).completeness, ScanCompleteness::Partial);
        assert_eq!(static_pack_scan(&[&big], 3, marked).provider, STATIC_PACK_SCAN_PROVIDER);
    }
}
