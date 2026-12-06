// PORTED FROM crates/oneiron/src/origin/smart_http/cgi_finish.rs @ fc850abbb26
//! The CGI header block of `git http-backend`'s answer, read ahead of a body that streams through untouched, and
//! the moves a push really made: what the landing records is what receive-pack DID, never more.

use crate::push_ref_requests::RefUpdate;

/// The bound of the CGI header block (a preamble, not a body: bodies stream).
pub const CGI_HEADER_MAX_BYTES: usize = 64 * 1024;

/// Why the backend's answer was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CgiRefusal(pub &'static str);

/// The status, the headers in order, and the first bytes of the body that came with the header block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CgiHead {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body_start: Vec<u8>,
}

/// Reads the header block from the backend's output in any chunks; each byte is searched once.
#[derive(Debug, Clone, Default)]
pub struct CgiHeadReader {
    raw: Vec<u8>,
    searched: usize,
}

impl CgiHeadReader {
    /// Takes the next chunk: the head once its block ends (`\r\n\r\n` or `\n\n`, whichever starts first), else
    /// `None`. A block that passes `CGI_HEADER_MAX_BYTES` is refused.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Option<CgiHead>, CgiRefusal> {
        self.raw.extend_from_slice(chunk);
        let from = self.searched.saturating_sub(3);
        if let Some((end, body)) = header_terminator(&self.raw, from) {
            let body_start = self.raw.split_off(body);
            self.raw.truncate(end);
            let (status, headers) = parse_cgi_headers(&self.raw)?;
            return Ok(Some(CgiHead { status, headers, body_start }));
        }
        self.searched = self.raw.len();
        if self.raw.len() > CGI_HEADER_MAX_BYTES {
            return Err(CgiRefusal("git http-backend produced an oversized header"));
        }
        Ok(None)
    }

    /// The backend's output ended before its header block did.
    pub fn end(&self) -> CgiRefusal {
        CgiRefusal("git http-backend produced no CGI header block")
    }
}

/// `(header_end, body_start)` of the first terminator at or after `from`.
fn header_terminator(raw: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    while at < raw.len() {
        let rest = &raw[at..];
        if rest.starts_with(b"\n\n") {
            return Some((at, at + 2));
        }
        if rest.starts_with(b"\r\n\r\n") {
            return Some((at, at + 4));
        }
        at += 1;
    }
    None
}

/// The status (`Status: <code> <text>`, 200 when absent) and the other headers, trimmed, in order; a line with no
/// `:` is passed over.
pub fn parse_cgi_headers(raw: &[u8]) -> Result<(u16, Vec<(String, String)>), CgiRefusal> {
    let text = std::str::from_utf8(raw).map_err(|_| CgiRefusal("git http-backend CGI headers must be UTF-8"))?;
    let mut status = 200_u16;
    let mut headers = Vec::new();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else { continue };
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("Status") {
            status = value
                .split(' ')
                .next()
                .and_then(|code| code.parse::<u16>().ok())
                .ok_or(CgiRefusal("git http-backend produced an unparsable status"))?;
            continue;
        }
        headers.push((name.to_owned(), value.to_owned()));
    }
    Ok((status, headers))
}

/// The commit a landing opens the repository at: the first new id, else the first old one; `None` when no move
/// carries an id, and then there is nothing to record.
#[must_use]
pub fn landing_pin(updates: &[RefUpdate]) -> Option<&str> {
    updates
        .iter()
        .find_map(|update| update.new_oid.as_deref())
        .or_else(|| updates.iter().find_map(|update| update.old_oid.as_deref()))
}

/// The proposed moves the repository carries now, `observed` holding each proposed ref's id read after the
/// exchange, in the same order. A move the backend declined is unmoved and dropped; a delete stands when the ref
/// is absent. One comparison for both.
#[must_use]
pub fn realized_updates(proposed: &[RefUpdate], observed: &[Option<String>]) -> Vec<RefUpdate> {
    proposed
        .iter()
        .zip(observed)
        .filter(|(update, seen)| update.new_oid == **seen)
        .map(|(update, _)| update.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_is_read_across_chunks_and_the_body_passes_untouched() {
        let answer = b"Status: 403 Forbidden\r\nContent-Type: text/plain\r\n\r\nbody\n\nmore";
        let mut reader = CgiHeadReader::default();
        let mut head = None;
        for chunk in answer.chunks(3) {
            if let Some(found) = reader.feed(chunk).unwrap() {
                head = Some(found);
                break;
            }
        }
        let head = head.unwrap();
        assert_eq!(head.status, 403);
        assert_eq!(head.headers, vec![("Content-Type".to_owned(), "text/plain".to_owned())]);
        assert!(b"body\n\nmore".starts_with(&head.body_start));
    }

    #[test]
    fn the_terminator_that_starts_first_wins() {
        let mut reader = CgiHeadReader::default();
        let head = reader.feed(b"A: 1\n\nB: 2\r\n\r\n").unwrap().unwrap();
        assert_eq!(head.status, 200);
        assert_eq!(head.body_start, b"B: 2\r\n\r\n");
    }

    #[test]
    fn an_oversized_head_and_a_bad_status_are_refused() {
        let mut reader = CgiHeadReader::default();
        assert!(reader.feed(&vec![b'x'; CGI_HEADER_MAX_BYTES + 1]).is_err());
        assert!(CgiHeadReader::default().feed(b"Status: abc\n\n").is_err());
    }

    #[test]
    fn only_moves_the_repository_carries_are_realized_and_a_delete_stands_when_absent() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let moved = RefUpdate { name: "refs/heads/m".into(), old_oid: None, new_oid: Some(a.clone()) };
        let declined = RefUpdate { name: "refs/heads/d".into(), old_oid: Some(a.clone()), new_oid: Some(b.clone()) };
        let deleted = RefUpdate { name: "refs/heads/x".into(), old_oid: Some(b.clone()), new_oid: None };
        let proposed = [moved.clone(), declined.clone(), deleted.clone()];
        let realized = realized_updates(&proposed, &[Some(a.clone()), Some(a.clone()), None]);
        assert_eq!(realized, vec![moved, deleted.clone()]);
        assert_eq!(landing_pin(&proposed), Some(a.as_str()));
        assert_eq!(landing_pin(&[deleted]), Some(b.as_str()));
    }
}
