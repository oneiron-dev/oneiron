//! The tools' own audits of what a result took for granted (the design, part 4.2): never typed by the writer of a
//! proof. The adapter reads them from the tool's text and output and writes each as one assumption of the row.

/// The prefix of an assumption that names a proof gap: `gap:<marker> x<count>`.
pub const GAP_PREFIX: &str = "gap:";

/// True when an assumption names a proof gap: such a proof is no `holds` at rung 4.
pub fn is_proof_gap(assumption: &str) -> bool {
    assumption.starts_with(GAP_PREFIX)
}
