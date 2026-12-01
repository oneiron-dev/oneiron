// PORTED FROM crates/oneiron/src/blob_artifact/esign/capability.rs @ fc850abbb26
// (with the spelling, page address and life of a sealed copy's code of
// crates/oneiron/src/blob_artifact/esign/qr_capability.rs)
//! How long a link lives, and the spelling of a link. The vault keeps the hash of a link and never the link; the
//! random bytes and the hash are the core's, so neither is made here.
use crate::request_forms::{Checked, EsignDocument, Refused};

/// The length of a link: 256 bits as lower-case hex.
pub const LINK_HEX_LEN: usize = 64;

/// Whether `raw` is spelled as a link is: 64 lower-case hex characters. Anything else is no link.
pub fn check_link_spelling(raw: &str) -> Checked<()> {
    let spelled = raw.len() == LINK_HEX_LEN
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if spelled {
        Ok(())
    } else {
        Err(Refused("invalid capability"))
    }
}

/// How long one link made now lives: until the earlier of the request's deadline and its cap end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkLifetime {
    /// When the link stops signing.
    pub hard_expires_at: u64,
    /// The earlier of the making plus the rules' cap and the request's own link deadline; `None` when neither is set.
    pub cap_expires_at: Option<u64>,
}

/// The lifetime of a link `document` makes at `now`. Each notice makes its own, so a resend after a link's cap
/// makes a live one; a cap past the request's deadline changes nothing; a recipient's window is judged at use.
pub fn link_lifetime(document: &EsignDocument, now: u64) -> LinkLifetime {
    let per_link = document
        .lifecycle
        .as_ref()
        .and_then(|rules| rules.token_cap_seconds)
        .map(|cap| now.saturating_add(cap));
    let cap_expires_at = match (per_link, document.token_expires_at) {
        (Some(link), Some(absolute)) => Some(link.min(absolute)),
        (link, absolute) => link.or(absolute),
    };
    let hard_expires_at =
        cap_expires_at.map_or(document.expires_at, |cap| cap.min(document.expires_at));
    LinkLifetime {
        hard_expires_at,
        cap_expires_at,
    }
}

/// The latest moment a link may live to under `document`'s current deadline: its own cap end, else the request's
/// link deadline, never past the request's deadline. An extended window dates a live link to this, never past it.
pub fn link_reach(cap_expires_at: Option<u64>, document: &EsignDocument) -> u64 {
    cap_expires_at
        .or(document.token_expires_at)
        .map_or(document.expires_at, |cap| cap.min(document.expires_at))
}

/// Whether a link still signs at `now`: not revoked, before its end, and its end not short of its reach.
pub fn link_usable(
    hard_expires_at: u64,
    cap_expires_at: Option<u64>,
    revoked: bool,
    document: &EsignDocument,
    now: u64,
) -> bool {
    !revoked && now < hard_expires_at && link_reach(cap_expires_at, document) <= hard_expires_at
}

/// Whether `raw` is spelled as the code printed on a sealed copy is: as a link is. Anything else gets the refusal an
/// unknown, revoked or expired code gets.
pub fn check_code_spelling(raw: &str) -> Checked<()> {
    check_link_spelling(raw).map_err(|_| Refused("invalid QR capability"))
}

/// The address a sealed copy prints for `code`: the check page, with the code as its fragment, so the code never
/// reaches a server's log. A page that already carries a fragment is refused.
pub fn sealed_copy_check_address(page: &str, code: &str) -> Checked<String> {
    if page.contains('#') {
        return Err(Refused("the check page carries a fragment"));
    }
    Ok(format!("{page}#{code}"))
}

/// Whether a sealed copy's code still opens its report at `now`: not revoked, and before the Owner's end if one is set.
pub fn code_usable(expires_at: Option<u64>, revoked: bool, now: u64) -> bool {
    !revoked && expires_at.is_none_or(|end| now < end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_copys_code_is_spelled_as_a_link_and_ends_when_revoked_or_due() {
        let code = "0".repeat(LINK_HEX_LEN);
        assert!(check_code_spelling(&code).is_ok());
        assert_eq!(
            check_code_spelling("0"),
            Err(Refused("invalid QR capability"))
        );
        let address = sealed_copy_check_address("https://example.com/check", &code).unwrap();
        assert_eq!(address, format!("https://example.com/check#{code}"));
        assert!(sealed_copy_check_address("https://example.com/check#x", &code).is_err());
        assert!(code_usable(None, false, u64::MAX));
        assert!(
            code_usable(Some(10), false, 9)
                && !code_usable(Some(10), false, 10)
                && !code_usable(None, true, 0)
        );
    }
}
