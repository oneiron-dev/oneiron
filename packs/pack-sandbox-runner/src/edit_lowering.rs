// PORTED FROM crates/oneiron/src/code_sandbox/proposal.rs @ fc850abbb26
//! A whole-file write of a foreign guest, lowered to one edit against the exact bytes the guest booted with
//! (SBX-I4): review sees a bounded document operation, never an implicit replacement. One pass from each end; no
//! scan is quadratic.

/// One edit in Unicode scalars: the base's chars `start..end` (which read `expected`) become `replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeFileEdit {
    pub start: usize,
    pub end: usize,
    pub expected: String,
    pub replacement: String,
}

/// The edit that turns `base` into `body`, or `None` when they are the same bytes. The shared prefix and suffix are
/// the base's own text, cut back to a char boundary of the base; the body must be UTF-8 exactly where it changed.
///
/// # Errors
/// `code edit base is not UTF-8`; `code edit output is not UTF-8`.
pub fn lower_whole_file_write(
    base: &[u8],
    body: &[u8],
) -> Result<Option<WholeFileEdit>, &'static str> {
    if body == base {
        return Ok(None);
    }
    let old = std::str::from_utf8(base).map_err(|_| "code edit base is not UTF-8")?;
    let shared = body.len().min(base.len());
    let mut prefix = body.iter().zip(base).take_while(|(a, b)| a == b).count();
    // Equal bytes share their char boundaries, so one boundary in the base is a boundary in the body too.
    while !old.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = body
        .iter()
        .rev()
        .zip(base.iter().rev())
        .take(shared - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(base.len() - suffix) {
        suffix -= 1;
    }
    let replacement = std::str::from_utf8(&body[prefix..body.len() - suffix])
        .map_err(|_| "code edit output is not UTF-8")?
        .to_owned();
    let expected = &old[prefix..old.len() - suffix];
    let start = old[..prefix].chars().count();
    let end = start + expected.chars().count();
    Ok(Some(WholeFileEdit {
        start,
        end,
        expected: expected.to_owned(),
        replacement,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_bytes_propose_no_edit() {
        assert_eq!(lower_whole_file_write(b"same", b"same"), Ok(None));
        assert_eq!(lower_whole_file_write(&[0xff], &[0xff]), Ok(None));
    }

    #[test]
    fn a_base_or_a_changed_span_that_is_not_utf8_is_refused() {
        assert_eq!(
            lower_whole_file_write(&[0xff, b'a'], b"a"),
            Err("code edit base is not UTF-8")
        );
        assert_eq!(
            lower_whole_file_write(b"ab", &[b'a', 0xff, b'b']),
            Err("code edit output is not UTF-8")
        );
    }
}
