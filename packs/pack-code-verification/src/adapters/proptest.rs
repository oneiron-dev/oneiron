//! proptest (rung 2, a sampler): a function inside `proptest! { }` is a property; its sample count is the
//! block's `ProptestConfig::with_cases(N)`, else proptest's own default.

/// proptest's default number of cases (`ProptestConfig::default().cases`).
pub const DEFAULT_CASES: u64 = 256;

/// The cases a line states: `ProptestConfig::with_cases(N)` or `cases: N`.
pub fn cases(line: &str) -> Option<u64> {
    let after = line.split_once("with_cases(").map(|(_, r)| r).or_else(|| line.split_once("cases:").map(|(_, r)| r))?;
    let digits: String = after.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '_').filter(|c| *c != '_').collect();
    digits.parse().ok()
}
