// PORTED FROM crates/oneiron/src/origin/smart_http/advertise.rs @ fc850abbb26
//! The ref advertisement of `git http-backend`, rewritten so that a ref is shown only when it is published with that
//! exact id (GIT-I3): a pkt-line state machine over the backend's bytes. What is published is resolved by the
//! caller and handed in; "cannot tell" is `None`, and then no ref is shown. The bound of a pkt-line is git's own.

use std::collections::BTreeSet;

/// The hex width of an advertised object id (SHA-1, the only width this wire carries).
pub const ADVERTISED_OID_HEX_LEN: usize = 40;
/// The largest pkt-line held, length prefix included (git's `LARGE_PACKET_MAX`).
pub const PKT_LINE_MAX_BYTES: usize = 65_524;
/// The all-zero id of an empty repository's advertisement.
pub const ADVERTISED_ZERO_OID: &str = "0000000000000000000000000000000000000000";
/// The pseudo-ref an advertisement with no refs carries its capabilities on.
pub const ADVERTISED_CAPABILITIES_REF: &str = "capabilities^{}";
/// Refs under this prefix hold what the vault still needs; they are never shown.
pub const KEEP_REF_PREFIX: &str = "refs/oneiron/keep/";

/// One pkt-line, or the flush that ends a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PktLine<'a> {
    Flush,
    Data(&'a [u8]),
}

/// Why the backend's advertisement was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvertisementRefusal(pub &'static str);

/// What may be shown: the published refs with their ids, and the refs the publication manages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishedRefs {
    pub published: Vec<(String, String)>,
    pub managed: BTreeSet<String>,
}

/// The next complete pkt-line at the start of `bytes` and the bytes it takes, or `None` when it is not all there.
pub fn take_pkt_line(bytes: &[u8]) -> Result<Option<(PktLine<'_>, usize)>, AdvertisementRefusal> {
    let Some(prefix) = bytes.get(..4) else { return Ok(None) };
    let text = std::str::from_utf8(prefix)
        .map_err(|_| AdvertisementRefusal("git http-backend produced a non-ASCII pkt-line length"))?;
    let length = usize::from_str_radix(text, 16)
        .map_err(|_| AdvertisementRefusal("git http-backend produced a non-hex pkt-line length"))?;
    if length == 0 {
        return Ok(Some((PktLine::Flush, 4)));
    }
    if !(4..=PKT_LINE_MAX_BYTES).contains(&length) {
        return Err(AdvertisementRefusal("git http-backend produced a malformed pkt-line"));
    }
    Ok(bytes.get(4..length).map(|line| (PktLine::Data(line), length)))
}

/// Whether an answer of the backend is an advertisement to rewrite: status 200 and a content type
/// `application/x-git-*-advertisement`. Any other answer passes untouched.
#[must_use]
pub fn is_gated_advertisement(status: u16, headers: &[(String, String)]) -> bool {
    status == 200
        && headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("Content-Type")
                && value.starts_with("application/x-git-")
                && value.contains("-advertisement")
        })
}

/// The headers of a rewritten advertisement: without `Content-Length`, since the rewritten body is shorter than the
/// one the backend measured and a client would wait on the difference for ever.
#[must_use]
pub fn gated_advertisement_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers.iter().filter(|(name, _)| !name.eq_ignore_ascii_case("Content-Length")).cloned().collect()
}

/// Appends one data pkt-line holding `payload` to `out`.
pub fn write_pkt_line(payload: &[u8], out: &mut Vec<u8>) -> Result<(), AdvertisementRefusal> {
    let length = payload
        .len()
        .checked_add(4)
        .filter(|length| *length <= PKT_LINE_MAX_BYTES)
        .ok_or(AdvertisementRefusal("a gated pkt-line does not fit the wire"))?;
    out.extend_from_slice(format!("{length:04x}").as_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Banner,
    Refs,
    Trailer,
}

/// The rewrite of one advertisement: feed it the backend's bytes in any chunks; it appends what may be shown.
#[derive(Debug, Clone)]
pub struct AdvertisementRewrite {
    shown: Option<PublishedRefs>,
    phase: Phase,
    carry: Vec<u8>,
    capabilities: Option<Vec<u8>>,
    emitted_ref: bool,
}

impl AdvertisementRewrite {
    /// A rewrite that shows what `shown` publishes; `None` (cannot tell) shows no ref.
    #[must_use]
    pub fn new(shown: Option<PublishedRefs>) -> Self {
        Self { shown, phase: Phase::Banner, carry: Vec::new(), capabilities: None, emitted_ref: false }
    }

    /// Takes one chunk of the backend's advertisement and appends the rewritten lines to `out`. A partial line is
    /// carried to the next chunk; each byte is read once.
    pub fn feed(&mut self, chunk: &[u8], out: &mut Vec<u8>) -> Result<(), AdvertisementRefusal> {
        let mut carry = std::mem::take(&mut self.carry);
        carry.extend_from_slice(chunk);
        let mut at = 0;
        while let Some((line, used)) = take_pkt_line(&carry[at..])? {
            self.handle_line(line, out)?;
            at += used;
        }
        carry.drain(..at);
        if carry.len() > PKT_LINE_MAX_BYTES {
            return Err(AdvertisementRefusal("git http-backend produced an oversized pkt-line"));
        }
        self.carry = carry;
        Ok(())
    }

    fn handle_line(&mut self, line: PktLine<'_>, out: &mut Vec<u8>) -> Result<(), AdvertisementRefusal> {
        match (self.phase, line) {
            (Phase::Banner, PktLine::Flush) => {
                self.phase = Phase::Refs;
                out.extend_from_slice(b"0000");
                Ok(())
            }
            (Phase::Refs, PktLine::Flush) => {
                self.phase = Phase::Trailer;
                self.close_ref_list(out)
            }
            (Phase::Trailer, PktLine::Flush) => {
                out.extend_from_slice(b"0000");
                Ok(())
            }
            (Phase::Refs, PktLine::Data(data)) => self.handle_ref_line(data, out),
            (_, PktLine::Data(data)) => write_pkt_line(data, out),
        }
    }

    /// Ends the ref list. A stock client reads the capabilities off the first ref line, so when every ref was taken
    /// away they go on git's own `capabilities^{}` line, as an empty repository sends.
    fn close_ref_list(&mut self, out: &mut Vec<u8>) -> Result<(), AdvertisementRefusal> {
        if !self.emitted_ref && self.capabilities.is_some() {
            let mut payload = Vec::new();
            payload.extend_from_slice(ADVERTISED_ZERO_OID.as_bytes());
            payload.push(b' ');
            payload.extend_from_slice(ADVERTISED_CAPABILITIES_REF.as_bytes());
            self.attach_capabilities(&mut payload);
            payload.push(b'\n');
            write_pkt_line(&payload, out)?;
        }
        out.extend_from_slice(b"0000");
        Ok(())
    }

    fn handle_ref_line(&mut self, line: &[u8], out: &mut Vec<u8>) -> Result<(), AdvertisementRefusal> {
        let (oid, rest) =
            split_advertised_ref(line).ok_or(AdvertisementRefusal("git http-backend produced a malformed advertised ref"))?;
        let (name, capabilities) = split_capabilities(rest);
        if self.capabilities.is_none() {
            self.capabilities = capabilities.map(<[u8]>::to_vec);
        }
        if !self.keeps_advertised_ref(oid, name) {
            return Ok(());
        }
        let mut payload = Vec::with_capacity(line.len());
        payload.extend_from_slice(oid);
        payload.push(b' ');
        payload.extend_from_slice(name);
        if !self.emitted_ref {
            self.attach_capabilities(&mut payload);
        }
        payload.push(b'\n');
        self.emitted_ref = true;
        write_pkt_line(&payload, out)
    }

    /// The capabilities after a NUL. `push-cert` is never offered (a signed push writes its certificate before any
    /// hook runs); `symref=HEAD:<target>` only when the target is published.
    fn attach_capabilities(&self, payload: &mut Vec<u8>) {
        let Some(capabilities) = self.capabilities.as_ref() else { return };
        payload.push(0);
        let mut first = true;
        for capability in capabilities.split(|byte| *byte == b' ') {
            if capability == b"push-cert" || capability.starts_with(b"push-cert=") {
                continue;
            }
            if let Some(target) = capability.strip_prefix(b"symref=HEAD:") {
                let visible = self
                    .shown
                    .as_ref()
                    .is_some_and(|shown| shown.published.iter().any(|(name, _)| name.as_bytes() == target));
                if !visible {
                    continue;
                }
            }
            if !first {
                payload.push(b' ');
            }
            payload.extend_from_slice(capability);
            first = false;
        }
    }

    /// Whether one advertised line is shown. Every "cannot tell" is no.
    fn keeps_advertised_ref(&self, oid: &[u8], name: &[u8]) -> bool {
        let (Ok(name), Ok(oid)) = (std::str::from_utf8(name), std::str::from_utf8(oid)) else { return false };
        if name == ADVERTISED_CAPABILITIES_REF {
            return oid == ADVERTISED_ZERO_OID;
        }
        if name.starts_with(KEEP_REF_PREFIX) || !is_lower_hex_oid(oid) {
            return false;
        }
        let Some(shown) = self.shown.as_ref() else { return false };
        if name == "HEAD" {
            return shown.published.iter().any(|(_, published)| published == oid);
        }
        // A peeled line authorizes nothing apart from its ref's exact pair.
        let base = name.strip_suffix("^{}").unwrap_or(name);
        if crate::push_ref_requests::check_full_ref_name(base).is_err() || !shown.managed.contains(base) {
            return false;
        }
        shown.published.iter().any(|(published, published_oid)| published == base && published_oid == oid)
    }
}

fn is_lower_hex_oid(oid: &str) -> bool {
    crate::push_ref_requests::parse_git_oid(oid).is_ok()
}

/// Splits `<oid> <rest>` out of one advertised line, its newline removed; the oid is exactly 40 characters.
#[must_use]
pub fn split_advertised_ref(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let trimmed = line.strip_suffix(b"\n").unwrap_or(line);
    let space = trimmed.iter().position(|byte| *byte == b' ')?;
    if space != ADVERTISED_OID_HEX_LEN {
        return None;
    }
    Some((&trimmed[..space], &trimmed[space + 1..]))
}

/// Splits the NUL-led capability suffix off an advertised ref line.
#[must_use]
pub fn split_capabilities(rest: &[u8]) -> (&[u8], Option<&[u8]>) {
    match rest.iter().position(|byte| *byte == 0) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn pkt(payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_pkt_line(payload, &mut out).unwrap();
        out
    }

    fn advertisement() -> Vec<u8> {
        let mut bytes = pkt(b"# service=git-upload-pack\n");
        bytes.extend_from_slice(b"0000");
        bytes.extend(pkt(format!("{A} HEAD\0multi_ack push-cert=x symref=HEAD:refs/heads/main agent=git\n").as_bytes()));
        bytes.extend(pkt(format!("{A} refs/heads/main\n").as_bytes()));
        bytes.extend(pkt(format!("{B} refs/heads/hidden\n").as_bytes()));
        bytes.extend(pkt(format!("{A} refs/oneiron/keep/x\n").as_bytes()));
        bytes.extend_from_slice(b"0000");
        bytes
    }

    fn shown() -> PublishedRefs {
        PublishedRefs {
            published: vec![("refs/heads/main".into(), A.into())],
            managed: ["refs/heads/main".to_owned(), "refs/heads/hidden".to_owned()].into_iter().collect(),
        }
    }

    fn rewrite(shown: Option<PublishedRefs>, chunk: usize) -> Vec<u8> {
        let mut rewrite = AdvertisementRewrite::new(shown);
        let mut out = Vec::new();
        for piece in advertisement().chunks(chunk) {
            rewrite.feed(piece, &mut out).unwrap();
        }
        out
    }

    #[test]
    fn only_a_published_ref_with_its_exact_id_is_shown() {
        let out = rewrite(Some(shown()), 7);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains(&format!("{A} HEAD\0multi_ack symref=HEAD:refs/heads/main agent=git")));
        assert!(text.contains(&format!("{A} refs/heads/main\n")));
        assert!(!text.contains("hidden"), "an unpublished id is not shown");
        assert!(!text.contains("refs/oneiron/keep/"), "a keep ref is never shown");
        assert!(!text.contains("push-cert"), "push-cert is never offered");
        assert_eq!(out, rewrite(Some(shown()), 4096), "chunking changes nothing");
    }

    #[test]
    fn cannot_tell_shows_no_ref_and_keeps_capabilities_on_the_pseudo_ref() {
        let out = rewrite(None, 13);
        let text = String::from_utf8_lossy(&out);
        assert!(!text.contains("refs/heads/main"));
        assert!(text.contains(&format!("{ADVERTISED_ZERO_OID} {ADVERTISED_CAPABILITIES_REF}\0multi_ack agent=git\n")));
    }

    #[test]
    fn a_pkt_line_past_the_bound_and_a_bad_length_are_refused() {
        assert!(take_pkt_line(b"fff5").is_err());
        assert!(take_pkt_line(b"0003").is_err());
        assert!(take_pkt_line(b"zzzz").is_err());
        assert_eq!(take_pkt_line(b"000"), Ok(None));
        assert_eq!(take_pkt_line(b"0008ab"), Ok(None));
        assert!(write_pkt_line(&vec![b'x'; PKT_LINE_MAX_BYTES - 3], &mut Vec::new()).is_err());
    }

    #[test]
    fn only_a_200_advertisement_is_rewritten_and_it_loses_its_length() {
        let headers = vec![
            ("Content-Type".to_owned(), "application/x-git-upload-pack-advertisement".to_owned()),
            ("content-length".to_owned(), "120".to_owned()),
        ];
        assert!(is_gated_advertisement(200, &headers));
        assert!(!is_gated_advertisement(404, &headers));
        assert!(!is_gated_advertisement(200, &[("Content-Type".into(), "application/x-git-upload-pack-result".into())]));
        assert_eq!(gated_advertisement_headers(&headers), headers[..1].to_vec());
    }

    #[test]
    fn a_ref_line_whose_id_is_not_forty_wide_is_refused() {
        let mut rewrite = AdvertisementRewrite::new(Some(shown()));
        let mut bytes = b"0000".to_vec();
        bytes.extend(pkt(b"abc refs/heads/main\n"));
        assert!(rewrite.feed(&bytes, &mut Vec::new()).is_err());
    }
}
