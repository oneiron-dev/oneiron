//! The tools' own audits of what a result took for granted (the design, part 4.2): never typed by the writer of a
//! proof. The adapter reads them from the tool's text and output and writes each as one assumption of the row.
//! `// CHOICE[FV-audit-from-memory]`: the commands and markers below are the design's list, written from memory and
//! not yet checked against each tool's own documentation (no request leaves this build); NOTES.md says so.

/// The markers of a proof with a gap: Lean's `sorry` and `admit`, Rocq's `admit` and `Admitted`.
pub const PROOF_GAPS: [&str; 3] = ["sorry", "admit", "Admitted"];

/// The markers of an assumption in a statement's text, by tool: Verus' `assume` and `external_body`, Kani's
/// `kani::assume` and stubs.
pub const ASSUMPTION_MARKERS: [&str; 4] = ["assume", "external_body", "kani::assume", "kani::stub"];

/// The prefix of an assumption that names a proof gap: `gap:<marker> x<count>`.
pub const GAP_PREFIX: &str = "gap:";

/// True when `c` can be part of a word of code.
fn word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// How many times `word` stands as a whole word in `text` (one pass; a word inside a comment counts too: a gap
/// written in a comment is read as a gap, the stricter side).
pub fn count_word(text: &str, word: &str) -> u32 {
    let (bytes, w) = (text.as_bytes(), word.as_bytes());
    let mut count = 0u32;
    let mut at = 0;
    while let Some(off) = text[at..].find(word) {
        let start = at + off;
        let end = start + w.len();
        let before = start == 0 || !word_byte(bytes[start - 1]);
        let after = end == bytes.len() || !word_byte(bytes[end]);
        if before && after {
            count = count.saturating_add(1);
        }
        at = end;
    }
    count
}

/// The gaps of a proof's text, one assumption per marker found: `gap:sorry x2`.
pub fn proof_gaps(text: &str) -> Vec<String> {
    PROOF_GAPS.iter().filter_map(|m| Some(count_word(text, m)).filter(|n| *n > 0).map(|n| format!("{GAP_PREFIX}{m} x{n}"))).collect()
}

/// True when an assumption names a proof gap: such a proof is no `holds` at rung 4.
pub fn is_proof_gap(assumption: &str) -> bool {
    assumption.starts_with(GAP_PREFIX)
}
