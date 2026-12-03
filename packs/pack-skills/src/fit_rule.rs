// PORTED FROM crates/oneiron/src/skill_hub/import_receipt/rule_fit.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/skill_hub/import_receipt.rs @ fc850abbb26 (lines 34-35, 58-158)
//! The fit step over taken bytes (FIX 9752, "everything installs; permissions ask"). A scan rule hit does not fit;
//! code, or a permission the caller does not hold, asks with an analysis naming it; a code-free package that
//! requests nothing new is ready. No model is consulted: the same package, scan and caller give the same answer.
//! What the sender says of its bytes is no input here, so it decides nothing. The analysis is bounded by
//! `skills.fit.analysis_bytes`, and whatever does not fit is counted, never dropped silently.

use crate::needs::{CapabilitySurface, permission_labels};

/// Today's number of `skills.fit.analysis_bytes`: the bytes of the analysis kept with a fit's decision.
pub const FIT_ANALYSIS_BYTES_DEFAULT: usize = 512;

/// Which fit an install runs (`skills.fit.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitKind {
    /// The rule fit below.
    RuleFit,
    /// Every install asks a person, whatever it requests.
    OwnerAsked,
    /// The bytes land unread (the risky third value).
    Unread,
}

/// The rung a fit gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitOutcome {
    /// The content suits the use and requests nothing the caller lacks.
    Ready,
    /// A person is asked once.
    Ask,
    /// A scan rule hit.
    NoFit,
}

/// The static scan's verdict of the taken bytes. // NAMES[hubs]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanVerdict {
    Clean,
    Suspicious,
    Malicious,
    Unknown,
}

/// The static scan's risk, in rising order. // NAMES[hubs]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScanRisk {
    None,
    Low,
    Medium,
    High,
    Critical,
}

/// The hub's governance of the skill. // NAMES[hubs]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanGovernance {
    Recommended,
    Discouraged,
    Prohibited,
}

/// What the static scan found in the bytes. // NAMES[hubs]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticScan {
    pub verdict: ScanVerdict,
    pub risk: ScanRisk,
    pub governance: ScanGovernance,
}

/// One fit's input: the package's file paths and needs, its scan, what the caller already holds (the spine's
/// answer; holding grants nothing), the advisory ids found for its dependencies and the Settings that bear on it.
pub struct FitInput<'a> {
    pub kind: FitKind,
    pub file_paths: &'a [String],
    pub surface: &'a CapabilitySurface,
    pub scan: &'a StaticScan,
    pub caller_holds: &'a dyn Fn(&str) -> bool,
    pub advisory_ids: &'a [String],
    /// `skills.fit.advisory_ask`.
    pub advisory_ask: bool,
    /// `skills.fit.analysis_bytes`.
    pub analysis_bytes: usize,
    /// `skills.hold_code_until_its_tests_pass`: code asks only while it is on.
    pub hold_code: bool,
}

/// A fit's rung and its analysis, at most `analysis_bytes` long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FitDecision {
    pub outcome: FitOutcome,
    pub analysis: String,
}

/// The fit of one package: the chosen fit, then its dependency advisories, within the analysis bound.
pub fn fit_package(input: &FitInput<'_>) -> FitDecision {
    let bound = input.analysis_bytes;
    let (outcome, analysis) = match input.kind {
        FitKind::RuleFit => rule_fit(input),
        FitKind::OwnerAsked => (
            FitOutcome::Ask,
            "the owner asked for this skill; its requested permissions wait for the owner".to_owned(),
        ),
        FitKind::Unread => (FitOutcome::Ready, "the fit is off; the bytes land unread".to_owned()),
    };
    let (outcome, analysis) = with_advisories(outcome, analysis, input.advisory_ids, input.advisory_ask, bound);
    FitDecision { outcome, analysis: cut_at_char(&analysis, bound).to_owned() }
}

/// A rule hit is the scan's own finding: a malicious verdict, a high or critical risk, or a prohibited governance.
/// Code is any `scripts/` file; it asks only while the hold is on (the owner's S44: off, it runs at once with a
/// warning). The order is the old one: a hit, then code, then a missing permission.
fn rule_fit(input: &FitInput<'_>) -> (FitOutcome, String) {
    let scan = input.scan;
    if scan.verdict == ScanVerdict::Malicious || scan.risk >= ScanRisk::High || scan.governance == ScanGovernance::Prohibited
    {
        return (
            FitOutcome::NoFit,
            format!(
                "a scan rule hit ({:?} verdict, {:?} risk, {:?} governance); it does not install",
                scan.verdict, scan.risk, scan.governance
            ),
        );
    }
    let code: Vec<String> = input.file_paths.iter().filter(|path| path.starts_with("scripts/")).cloned().collect();
    if input.hold_code && !code.is_empty() {
        let tail = "); code stays Candidate until the owner allows it";
        return (FitOutcome::Ask, bounded_list("it carries code (", &code, tail, input.analysis_bytes));
    }
    let missing: Vec<String> =
        permission_labels(input.surface).into_iter().filter(|label| !(input.caller_holds)(label)).collect();
    if !missing.is_empty() {
        let tail = ", which the caller does not hold";
        return (FitOutcome::Ask, bounded_list("it requests ", &missing, tail, input.analysis_bytes));
    }
    (FitOutcome::Ready, "code-free; it requests no permission the caller does not hold".to_owned())
}

/// Names `items` between `lead` and `tail` within `bound`; the ones that do not fit are counted.
fn bounded_list(lead: &str, items: &[String], tail: &str, bound: usize) -> String {
    // Room for the lead, the tail and an " and N more" note.
    let room = bound.saturating_sub(lead.len() + tail.len() + 32);
    let mut named = String::new();
    let mut shown = 0_usize;
    for item in items {
        let extra = item.len() + if named.is_empty() { 0 } else { 2 };
        if named.len() + extra > room {
            break;
        }
        if !named.is_empty() {
            named.push_str(", ");
        }
        named.push_str(item);
        shown += 1;
    }
    match (shown, items.len() - shown) {
        (_, 0) => format!("{lead}{named}{tail}"),
        (0, more) => format!("{lead}{more} items{tail}"),
        (_, more) => format!("{lead}{named} and {more} more{tail}"),
    }
}

/// Binds the dependency advisories into a fit. Each id is named in the analysis; with `advisory_ask` a hit turns a
/// ready fit into one ask. An ask or a no-fit keeps its rung, so a hit never blocks or holds an install.
fn with_advisories(
    outcome: FitOutcome,
    analysis: String,
    ids: &[String],
    advisory_ask: bool,
    bound: usize,
) -> (FitOutcome, String) {
    if ids.is_empty() {
        return (outcome, analysis);
    }
    if advisory_ask && outcome == FitOutcome::Ready {
        (FitOutcome::Ask, advisory_analysis(&analysis, "dependency advisories ask the owner once: ", ids, bound))
    } else {
        (outcome, advisory_analysis(&analysis, "dependency advisories: ", ids, bound))
    }
}

/// `analysis`, then `lead` and the advisory ids, within `bound`. The advisory note keeps at least half the bound:
/// the analysis is cut at a character boundary to fit beside it, and ids that do not fit are counted.
fn advisory_analysis(analysis: &str, lead: &str, ids: &[String], bound: usize) -> String {
    // Room for the "; " separator and an " and N more" count.
    let room = bound.saturating_sub(analysis.len().min(bound / 2)).saturating_sub(2);
    let mut note = String::from(lead);
    let mut shown = 0_usize;
    for id in ids {
        let extra = id.len() + if shown == 0 { 0 } else { 2 };
        if note.len() + extra + 24 > room {
            break;
        }
        if shown > 0 {
            note.push_str(", ");
        }
        note.push_str(id);
        shown += 1;
    }
    let note = match (shown, ids.len() - shown) {
        (_, 0) => note,
        (0, more) => format!("{note}{more} advisories"),
        (_, more) => format!("{note} and {more} more"),
    };
    let kept = cut_at_char(analysis, bound.saturating_sub(note.len()).saturating_sub(2)).trim_end();
    if kept.is_empty() { note } else { format!("{kept}; {note}") }
}

/// The longest start of `text` that is at most `bytes` long and ends on a character boundary.
fn cut_at_char(text: &str, bytes: usize) -> &str {
    let mut cut = text.len().min(bytes);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN: StaticScan =
        StaticScan { verdict: ScanVerdict::Clean, risk: ScanRisk::Low, governance: ScanGovernance::Recommended };

    fn fit(scan: &StaticScan, paths: &[&str], surface: &CapabilitySurface, ids: &[&str], bound: usize) -> FitDecision {
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        let ids: Vec<String> = ids.iter().map(|p| (*p).to_owned()).collect();
        let holds = |label: &str| label == "tool:read";
        fit_package(&FitInput {
            kind: FitKind::RuleFit,
            file_paths: &paths,
            surface,
            scan,
            caller_holds: &holds,
            advisory_ids: &ids,
            advisory_ask: true,
            analysis_bytes: bound,
            hold_code: true,
        })
    }

    fn surface(tools: &[&str], env: &[&str]) -> CapabilitySurface {
        CapabilitySurface {
            allowed_tools: tools.iter().map(|t| (*t).to_owned()).collect(),
            env: env.iter().map(|t| (*t).to_owned()).collect(),
            ..CapabilitySurface::default()
        }
    }

    /// The owner's S44: code asks only while `skills.hold_code_until_its_tests_pass` is on.
    #[test]
    fn code_alone_asks_only_while_the_hold_is_on() {
        let paths = vec!["scripts/a.js".to_owned()];
        let holds = |_: &str| false;
        let mut input = FitInput {
            kind: FitKind::RuleFit,
            file_paths: &paths,
            surface: &CapabilitySurface::default(),
            scan: &CLEAN,
            caller_holds: &holds,
            advisory_ids: &[],
            advisory_ask: true,
            analysis_bytes: FIT_ANALYSIS_BYTES_DEFAULT,
            hold_code: false,
        };
        assert_eq!(fit_package(&input).outcome, FitOutcome::Ready, "the hold off: code runs at once");
        input.hold_code = true;
        assert_eq!(fit_package(&input).outcome, FitOutcome::Ask, "the hold on keeps it held as before");
    }

    /// The order of the old fit: a scan hit, then code, then a permission the caller lacks, else ready.
    #[test]
    fn a_hit_wins_over_code_and_code_over_a_missing_permission() {
        let wide = surface(&["read", "write"], &["TOKEN"]);
        for hit in [
            StaticScan { verdict: ScanVerdict::Malicious, ..CLEAN },
            StaticScan { risk: ScanRisk::High, ..CLEAN },
            StaticScan { risk: ScanRisk::Critical, ..CLEAN },
            StaticScan { governance: ScanGovernance::Prohibited, ..CLEAN },
        ] {
            assert_eq!(fit(&hit, &["scripts/a.js"], &wide, &[], 512).outcome, FitOutcome::NoFit);
        }
        let medium = StaticScan { verdict: ScanVerdict::Suspicious, risk: ScanRisk::Medium, ..CLEAN };
        let code = fit(&medium, &["SKILL.md", "scripts/a.js"], &wide, &[], 512);
        assert_eq!(code.outcome, FitOutcome::Ask);
        assert!(code.analysis.contains("scripts/a.js"), "{}", code.analysis);
        let missing = fit(&CLEAN, &["SKILL.md"], &wide, &[], 512);
        assert_eq!(missing, FitDecision {
            outcome: FitOutcome::Ask,
            analysis: "it requests env:TOKEN, tool:write, which the caller does not hold".to_owned()
        });
        assert_eq!(fit(&CLEAN, &["SKILL.md"], &surface(&["read"], &[]), &[], 512).outcome, FitOutcome::Ready);
    }

    #[test]
    fn items_past_the_bound_are_counted_never_dropped() {
        let many: Vec<String> = (0..200).map(|i| format!("scripts/file-{i:03}.js")).collect();
        let paths: Vec<&str> = many.iter().map(String::as_str).collect();
        let decision = fit(&CLEAN, &paths, &CapabilitySurface::default(), &[], 512);
        assert!(decision.analysis.len() <= 512);
        let named = decision.analysis.matches("scripts/").count();
        assert!(decision.analysis.contains(&format!(" and {} more", 200 - named)), "{}", decision.analysis);
        let none = bounded_list("it carries code (", &many, ")", 40);
        assert_eq!(none, "it carries code (200 items)");
    }

    /// An advisory hit turns a ready fit into one ask; an ask or a no-fit keeps its rung; off, it is a note only.
    #[test]
    fn an_advisory_asks_once_and_never_blocks() {
        let ready = fit(&CLEAN, &["SKILL.md"], &CapabilitySurface::default(), &["GHSA-0001"], 512);
        assert_eq!(ready.outcome, FitOutcome::Ask);
        assert!(ready.analysis.ends_with("dependency advisories ask the owner once: GHSA-0001"), "{}", ready.analysis);
        let hit = StaticScan { verdict: ScanVerdict::Malicious, ..CLEAN };
        assert_eq!(fit(&hit, &[], &CapabilitySurface::default(), &["GHSA-0001"], 512).outcome, FitOutcome::NoFit);
        let (outcome, analysis) = with_advisories(FitOutcome::Ready, "fine".into(), &["GHSA-0002".into()], false, 512);
        assert_eq!((outcome, analysis.as_str()), (FitOutcome::Ready, "fine; dependency advisories: GHSA-0002"));
    }

    #[test]
    fn the_fit_kind_chooses_the_fit() {
        let paths = vec!["scripts/a.js".to_owned()];
        let holds = |_: &str| false;
        let mut input = FitInput {
            kind: FitKind::OwnerAsked,
            file_paths: &paths,
            surface: &CapabilitySurface::default(),
            scan: &CLEAN,
            caller_holds: &holds,
            advisory_ids: &[],
            advisory_ask: true,
            analysis_bytes: FIT_ANALYSIS_BYTES_DEFAULT,
            hold_code: true,
        };
        assert_eq!(fit_package(&input).outcome, FitOutcome::Ask);
        input.kind = FitKind::Unread;
        assert_eq!(fit_package(&input).outcome, FitOutcome::Ready);
    }

    /// Whatever the bound and however wide the characters, the analysis stays within it and is whole text.
    #[test]
    fn the_analysis_stays_within_any_bound() {
        let ids: Vec<String> = (0..100).map(|i| format!("GHSA-ü{i:04}")).collect();
        let long = "é".repeat(400);
        for bound in 0..=600 {
            let (_, analysis) = with_advisories(FitOutcome::Ready, long.clone(), &ids, true, bound);
            let kept = cut_at_char(&analysis, bound);
            assert!(kept.len() <= bound);
            let decision = fit(&CLEAN, &["scripts/ä.js"; 50], &CapabilitySurface::default(), &["GHSA-1"; 60], bound);
            assert!(decision.analysis.len() <= bound, "{bound}");
        }
        // At the default bound the advisory note keeps at least half of it.
        let (_, analysis) = with_advisories(FitOutcome::Ready, long, &ids, true, 512);
        assert!(analysis.len() <= 512 && analysis.contains("GHSA-"));
        assert!(analysis.split("; ").nth(1).is_some_and(|note| note.len() >= 200), "{analysis}");
    }
}
