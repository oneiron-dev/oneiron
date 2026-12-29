// PORTED FROM crates/oneiron/src/skill_scan.rs @ fc850abbb26
//! The engine's own static pass over fetched bytes, the first filler of `hubs.scanner`: a pure, deterministic
//! pass whose receipt is a signal. It flags known bad shapes; it never declares bytes safe, so its verdict is
//! `Suspicious` or `Unknown`, never `Clean`, and it never mints `Critical` or `Prohibited`.

use crate::signal::{ScanCompleteness, ScanGovernance, ScanRisk, ScanVerdict, SignalReceipt};
use serde_json::{Map as JsonMap, Value as JsonValue};
use std::collections::BTreeSet;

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

const FRONTMATTER_MAX_BYTES: usize = 64 * 1024;
const FRONTMATTER_LINES_CEILING: usize = 4096;

/// Parses a `SKILL.md`'s declared capability surface (`requires-env`, `requires-bins`,
/// `requires-mcp`, `allowed-tools`, and `metadata.requires` blocks) from YAML frontmatter.
/// Returns an empty surface when no valid frontmatter is present.
#[must_use]
pub fn parse_declared_surface(bytes: &[u8]) -> DeclaredSurface {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return DeclaredSurface::default();
    };
    let Some(front) = extract_frontmatter(text) else {
        return DeclaredSurface::default();
    };
    let (mut env, mut bins, mut mcp, mut allowed_tools) = (
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
    );
    let (mut metadata_block, mut requires_block) = (false, false);
    for raw_line in front.lines().take(FRONTMATTER_LINES_CEILING) {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if requires_block {
            if let Some(req) = line
                .strip_prefix("    ")
                .filter(|s| !s.starts_with(char::is_whitespace))
            {
                if let Some((kind, value)) = req.split_once(':') {
                    let entries = parse_capability_list(value.trim());
                    add_requirement_strings(kind.trim(), entries, &mut env, &mut bins, &mut mcp);
                }
                continue;
            }
        }
        requires_block = false;
        if line.starts_with(char::is_whitespace) {
            if metadata_block {
                if let Some(nested) = line
                    .strip_prefix("  ")
                    .filter(|s| !s.starts_with(char::is_whitespace))
                {
                    if let Some((key, value)) = nested.split_once(':') {
                        let key = key.trim();
                        let value = value.trim();
                        if key == "requires" && value.is_empty() {
                            requires_block = true;
                        } else if value.starts_with('{')
                            && let Ok(JsonValue::Object(vendor)) =
                                serde_json::from_str::<JsonValue>(value)
                        {
                            let mut map = JsonMap::new();
                            map.insert(key.to_owned(), JsonValue::Object(vendor));
                            extract_metadata_requires(&map, &mut env, &mut bins, &mut mcp);
                        }
                    }
                }
            }
            continue;
        }
        metadata_block = false;
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "allowed-tools" => allowed_tools.extend(parse_capability_list(value)),
            "requires-bins" => bins.extend(parse_capability_list(value)),
            "requires-env" => env.extend(parse_capability_list(value)),
            "requires-mcp" => mcp.extend(parse_capability_list(value)),
            "metadata" if value.is_empty() => metadata_block = true,
            "metadata" => {
                if let Ok(JsonValue::Object(map)) = serde_json::from_str::<JsonValue>(value) {
                    extract_metadata_requires(&map, &mut env, &mut bins, &mut mcp);
                }
            }
            _ => {}
        }
    }
    DeclaredSurface {
        env: env.len(),
        bins: bins.len(),
        mcp: mcp.len(),
        allowed_tools: allowed_tools.len(),
    }
}

fn extract_frontmatter(text: &str) -> Option<&str> {
    let front = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let end = front
        .find("\n---\n")
        .or_else(|| front.find("\n---\r\n"))
        .or_else(|| front.strip_suffix("\n---").map(|rest| rest.len()))?;
    if end > FRONTMATTER_MAX_BYTES {
        return None;
    }
    Some(&front[..end])
}

fn parse_capability_list(value: &str) -> Vec<String> {
    if value.starts_with('[') {
        return serde_json::from_str::<Vec<String>>(value)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| !entry.is_empty())
            .collect();
    }
    let unquoted = if value.starts_with('"') {
        serde_json::from_str::<String>(value).unwrap_or_default()
    } else if let Some(inner) = value
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        inner.replace("''", "'")
    } else {
        value.to_owned()
    };
    let (mut entries, mut entry, mut depth) = (Vec::new(), String::new(), 0usize);
    for c in unquoted.chars() {
        match c {
            ',' | ' ' | '\t' if depth == 0 => {
                if !entry.is_empty() {
                    entries.push(std::mem::take(&mut entry));
                }
            }
            '(' => {
                depth += 1;
                entry.push(c);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                entry.push(c);
            }
            _ => entry.push(c),
        }
    }
    if !entry.is_empty() {
        entries.push(entry);
    }
    entries
}

fn extract_metadata_requires(
    metadata: &JsonMap<String, JsonValue>,
    env: &mut BTreeSet<String>,
    bins: &mut BTreeSet<String>,
    mcp: &mut BTreeSet<String>,
) {
    let vendors = metadata.values().filter_map(|v| v.as_object()?.get("requires"));
    for block in metadata.get("requires").into_iter().chain(vendors) {
        let Some(block) = block.as_object() else {
            continue;
        };
        for (kind, entries) in block {
            let Some(arr) = entries.as_array() else {
                continue;
            };
            let strings = arr
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            add_requirement_strings(kind, strings, env, bins, mcp);
        }
    }
}

fn add_requirement_strings(
    kind: &str,
    entries: impl IntoIterator<Item = String>,
    env: &mut BTreeSet<String>,
    bins: &mut BTreeSet<String>,
    mcp: &mut BTreeSet<String>,
) {
    match kind {
        "bins" | "anyBins" => bins.extend(entries),
        "env" => env.extend(entries),
        "mcp" => mcp.extend(entries),
        _ => {}
    }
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
    let mut risk = ScanRisk::None;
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
            risk = risk.max(ScanRisk::High);
        }
    }
    if carries_credential(record) {
        risk = risk.max(ScanRisk::High);
    }
    if surface.env > 0 {
        risk = risk.max(ScanRisk::Medium);
    } else if surface.bins + surface.mcp + surface.allowed_tools > 0 {
        risk = risk.max(ScanRisk::Low);
    }
    receipt(STATIC_SCAN_PROVIDER, scanned_at, risk, complete)
}

/// The static pass over a pack tree, every file whole (FIX 11142: a local pack takes any size, so a budget would
/// label an ordinary tree `Partial`); only an empty tree is `Partial`. The tree reaches it already bounded by
/// the package's own bounds.
#[must_use]
pub fn static_pack_scan(files: &[&[u8]], scanned_at: u64, carries_credential: impl Fn(&[u8]) -> bool) -> SignalReceipt {
    let risk = if files.iter().any(|content| carries_credential(content)) { ScanRisk::High } else { ScanRisk::None };
    receipt(STATIC_PACK_SCAN_PROVIDER, scanned_at, risk, !files.is_empty())
}

fn receipt(provider: &'static str, scanned_at: u64, risk: ScanRisk, complete: bool) -> SignalReceipt {
    let flagged = risk >= ScanRisk::High;
    SignalReceipt {
        provider: provider.to_owned(),
        scanned_at,
        verdict: if flagged { ScanVerdict::Suspicious } else { ScanVerdict::Unknown },
        risk,
        completeness: if complete { ScanCompleteness::Complete } else { ScanCompleteness::Partial },
        governance: if flagged { ScanGovernance::Discouraged } else { ScanGovernance::Recommended },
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
        assert_eq!((receipt.risk, receipt.verdict, receipt.governance), (ScanRisk::High, ScanVerdict::Suspicious, ScanGovernance::Discouraged));
        let receipt = static_skill_scan(&[b"plain"], b"record", DeclaredSurface::default(), BUDGET, 7, marked);
        assert_eq!((receipt.risk, receipt.verdict, receipt.completeness), (ScanRisk::None, ScanVerdict::Unknown, ScanCompleteness::Complete));
        assert_eq!(receipt.provider, STATIC_SCAN_PROVIDER);
    }

    #[test]
    fn fix_11142_the_pack_pass_reads_every_file_whole() {
        let big = [b'a'; 64];
        let mut tail = big.to_vec();
        tail.extend_from_slice(b"SECRET");
        let receipt = static_pack_scan(&[&tail], 3, marked);
        assert_eq!((receipt.risk, receipt.completeness), (ScanRisk::High, ScanCompleteness::Complete));
        assert_eq!(static_pack_scan(&[], 3, marked).completeness, ScanCompleteness::Partial);
        assert_eq!(static_pack_scan(&[&big], 3, marked).provider, STATIC_PACK_SCAN_PROVIDER);
    }
}
