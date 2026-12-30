// PORTED FROM crates/oneiron/src/skill_scan.rs @ fc850abbb26
//! The engine's own static pass over fetched bytes, the first filler of `hubs.scanner`: a pure, deterministic
//! pass whose receipt is a signal. It flags known bad shapes; it never declares bytes safe, so its verdict is
//! `Suspicious` or `Unknown`, never `Clean`, and it never mints `Critical` or `Prohibited`.

use crate::signal::{ScanCompleteness, ScanGovernance, ScanRisk, ScanVerdict, SignalReceipt};
use crate::update_proposal::CapabilitySurface;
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
    let needs = declarations(bytes).needs;
    DeclaredSurface {
        env: needs.env.len(),
        bins: needs.bins.len(),
        mcp: needs.mcp.len(),
        allowed_tools: needs.allowed_tools.len(),
    }
}

/// The scanner counts even the needs it can recover from a broken record.
/// Only an explicit, fully understood declaration can authorize an update.
pub(crate) fn capability_surface(bytes: &[u8]) -> Option<CapabilitySurface> {
    let parsed = declarations(bytes);
    (parsed.explicit && !parsed.invalid).then_some(parsed.needs)
}

#[derive(Default)]
struct Declarations {
    needs: CapabilitySurface,
    explicit: bool,
    invalid: bool,
}

fn declarations(bytes: &[u8]) -> Declarations {
    let mut parsed = Declarations::default();
    let Some(front) = std::str::from_utf8(bytes).ok().and_then(extract_frontmatter) else {
        return parsed;
    };
    let mut fields = BTreeSet::new();
    let (mut metadata, mut requires) = (false, false);
    for (number, line) in front.lines().enumerate() {
        if number >= FRONTMATTER_LINES_CEILING {
            parsed.invalid = true;
            break;
        }
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            parsed.invalid = true;
            continue;
        };
        let value = value.trim();
        parsed.invalid |= !fields.insert(key) || key.trim_end() != key;
        if requires && let Some(kind) = key.strip_prefix("    ")
            && !kind.starts_with(char::is_whitespace)
        {
            let entries = parse_capability_list(value, &mut parsed.invalid);
            parsed.requirement(kind.trim(), entries);
            continue;
        }
        requires = false;
        if key.starts_with(char::is_whitespace) {
            if metadata && let Some(nested) = key.strip_prefix("  ")
                && !nested.starts_with(char::is_whitespace)
            {
                if nested.trim() == "requires" && value.is_empty() {
                    requires = true;
                } else if value.starts_with('{') {
                    parsed.metadata(Some(nested.trim()), value);
                } else if nested != "version" || value.is_empty() {
                    parsed.invalid = true;
                }
            } else {
                parsed.invalid = true;
            }
            continue;
        }
        metadata = false;
        match key.trim() {
            "allowed-tools" | "requires-bins" | "requires-env" | "requires-mcp" => {
                let list = match key.trim() {
                    "allowed-tools" => &mut parsed.needs.allowed_tools,
                    "requires-bins" => &mut parsed.needs.bins,
                    "requires-env" => &mut parsed.needs.env,
                    _ => &mut parsed.needs.mcp,
                };
                parsed.explicit = true;
                for entry in parse_capability_list(value, &mut parsed.invalid) {
                    parsed.invalid |= !valid_need(&entry);
                    parsed.invalid |= !list.insert(entry);
                }
                parsed.invalid |= list.len() > 1024;
            }
            "metadata" if value.is_empty() => metadata = true,
            "metadata" => parsed.metadata(None, value),
            "name" | "description" | "version" | "license" | "compatibility" | "role"
            | "homepage" | "model" | "argument-hint" | "user-invocable"
            | "disable-model-invocation" if !value.is_empty() => {}
            _ => parsed.invalid = true,
        }
    }
    parsed
}

// The skill reader's limits on a need and on each set of needs.
fn valid_need(entry: &str) -> bool {
    !entry.trim().is_empty() && entry.len() <= 512 && !entry.chars().any(char::is_control)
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

fn parse_capability_list(value: &str, invalid: &mut bool) -> Vec<String> {
    if value.starts_with('[') {
        let Ok(mut entries) = serde_json::from_str::<Vec<String>>(value) else {
            *invalid = true;
            return Vec::new();
        };
        *invalid |= entries.iter().any(String::is_empty);
        entries.retain(|entry| !entry.is_empty());
        return entries;
    }
    let unquoted = if value.starts_with('"') {
        serde_json::from_str::<String>(value).unwrap_or_default()
    } else if let Some(inner) = value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        let text = inner.replace("''", "'");
        *invalid |= text.replace('\'', "''") != inner;
        text
    } else {
        *invalid |= value.starts_with(['\'', '{', '!', '&', '*', '|', '>']) || value.contains('#');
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
                *invalid |= depth == 0;
                depth = depth.saturating_sub(1);
                entry.push(c);
            }
            _ => entry.push(c),
        }
    }
    if !entry.is_empty() {
        entries.push(entry);
    }
    *invalid |= depth != 0 || entries.is_empty();
    entries
}

impl Declarations {
    fn metadata(&mut self, nested: Option<&str>, value: &str) {
        let Ok(JsonValue::Object(mut map)) = serde_json::from_str(value) else {
            self.invalid = true;
            return;
        };
        if let Some(key) = nested {
            map = JsonMap::from_iter([(key.to_owned(), JsonValue::Object(map))]);
        }
        let vendors = map.values().filter_map(|v| v.as_object()?.get("requires"));
        for block in map.get("requires").into_iter().chain(vendors) {
            let Some(block) = block.as_object() else {
                self.invalid = true;
                continue;
            };
            for (kind, entries) in block {
                let Some(arr) = entries.as_array() else {
                    self.invalid = true;
                    continue;
                };
                let strings = arr.iter().filter_map(JsonValue::as_str)
                    .filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
                self.invalid |= strings.len() != arr.len();
                self.requirement(kind, strings);
            }
        }
    }

    fn requirement(&mut self, kind: &str, entries: Vec<String>) {
        let list = match kind {
            "bins" | "anyBins" => &mut self.needs.bins,
            "env" => &mut self.needs.env,
            "mcp" => &mut self.needs.mcp,
            _ => {
                self.invalid = true;
                return;
            }
        };
        self.explicit = true;
        self.invalid |= entries.iter().any(|entry| !valid_need(entry));
        list.extend(entries);
        self.invalid |= list.len() > 1024;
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
