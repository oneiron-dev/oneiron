//! A stored verdict has no line ending. A worker file may end in one LF.

pub(crate) const COMPLETE_FILE: &str = "COMPLETE";
pub(crate) const PRODUCT_MAX_BYTES: usize = 65_536;
pub(crate) const COMPLETE_MAX_BYTES: usize = 4_096;
pub(crate) const VERDICT_MAX_BYTES: usize = 256;

pub(crate) fn valid_verdict_shape(verdict: &str) -> bool {
    !verdict.trim().is_empty()
        && verdict.len() <= VERDICT_MAX_BYTES
        && !verdict.contains(['\n', '\r', '\0'])
}

pub(crate) fn validate_verdict_line(text: &str) -> Option<&str> {
    let line = text.strip_suffix('\n').unwrap_or(text);
    valid_verdict_shape(line).then_some(line)
}
