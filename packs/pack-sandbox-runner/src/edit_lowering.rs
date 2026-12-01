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

    fn apply(base: &str, edit: &WholeFileEdit) -> String {
        let chars: Vec<char> = base.chars().collect();
        let before: String = chars[..edit.start].iter().collect();
        let taken: String = chars[edit.start..edit.end].iter().collect();
        assert_eq!(taken, edit.expected);
        let after: String = chars[edit.end..].iter().collect();
        format!("{before}{}{after}", edit.replacement)
    }

    #[test]
    fn the_same_bytes_propose_no_edit() {
        assert_eq!(lower_whole_file_write(b"same", b"same"), Ok(None));
        assert_eq!(lower_whole_file_write(&[0xff], &[0xff]), Ok(None));
    }

    #[test]
    fn the_edit_applied_to_the_base_gives_the_body_and_is_the_smallest_span() {
        let cases = [
            ("hello world", "hello brave world"),
            ("abc", ""),
            ("", "new file"),
            ("aaaa", "aa"),
            ("caf\u{e9}", "caf\u{e8}"),
            ("\u{e9}t\u{e9}", "\u{e8}t\u{e9}"),
            ("x\u{1f600}y", "x\u{1f601}y"),
            ("line 1\nline 2\n", "line 1\nline two\n"),
        ];
        for (base, body) in cases {
            let edit = lower_whole_file_write(base.as_bytes(), body.as_bytes())
                .unwrap()
                .unwrap();
            assert_eq!(apply(base, &edit), body, "{base:?} -> {body:?}");
        }
        let edit = lower_whole_file_write(b"hello world", b"hello brave world")
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                edit.start,
                edit.end,
                edit.expected.as_str(),
                edit.replacement.as_str()
            ),
            (6, 6, "", "brave ")
        );
    }

    #[test]
    fn a_shared_lead_byte_of_two_different_chars_is_cut_back_to_the_char_boundary() {
        // U+00E9 and U+00E8 share their first byte 0xC3: the prefix may not end inside the char.
        let edit = lower_whole_file_write("caf\u{e9}".as_bytes(), "caf\u{e8}".as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(
            (edit.start, edit.end, edit.expected.as_str()),
            (3, 4, "\u{e9}")
        );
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
