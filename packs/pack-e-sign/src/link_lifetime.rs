// PORTED FROM crates/oneiron/src/blob_artifact/esign/capability.rs @ fc850abbb26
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
