// PORTED FROM crates/oneiron-server/src/conversation_training/shipper/window.rs @ fc850abbb26
//! The cut of a batch into requests: values in, values out. Ported from old
//! `crates/oneiron-server/src/conversation_training/shipper/window.rs` (`Bounds::split`, `Bounds::slow`, `stricter`,
//! `half`, and the packing of `plan`/`fit`). The multipart parts, the pages of facts and the cursor of a resumed
//! upload went with the old transport (brief section 3, DROP); the intake's sizes are not carried (section 9): the
//! bounds start open and only tighten after the intake refused a size. Nothing is capped or skipped: a piece that does
//! not fit goes in the next request, and one that fits no request is sent alone, as there is none smaller.

use serde::{Deserialize, Serialize};

/// The intake's bounds on one request, as this batch has learned them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    /// The most bytes one request carries, counted as the bytes that will be sent.
    pub request_bytes: u64,
    /// The most pieces one request carries.
    pub pieces_per_request: u64,
}

/// What a refusal for size (a 413) advertised, if anything, and the dimension it named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SizeRefusal {
    pub max_request_bytes: Option<u64>,
    pub max_pieces_per_request: Option<u64>,
    pub dimension: Option<String>,
}

impl Bounds {
    /// Open: no bound is known until the intake refuses a size.
    pub const OPEN: Bounds = Bounds { request_bytes: u64::MAX, pieces_per_request: u64::MAX };

    /// Learns from a refusal for size: each bound it advertises is taken where it is stricter; when that tightens
    /// nothing, the dimension it names halves (the request bytes when it names none). Whether any bound tightened;
    /// `false` once the request is cut as small as it goes.
    pub fn split(&mut self, refusal: &SizeRefusal) -> bool {
        let before = *self;
        if let Some(advertised) = refusal.max_request_bytes {
            self.request_bytes = stricter(self.request_bytes, advertised);
        }
        if let Some(advertised) = refusal.max_pieces_per_request {
            self.pieces_per_request = stricter(self.pieces_per_request, advertised);
        }
        if *self == before {
            let named = refusal.dimension.as_deref().map(|name| name.strip_prefix("max_").unwrap_or(name));
            let dimension = match named {
                Some("pieces_per_request") | Some("pieces_per_batch") => &mut self.pieces_per_request,
                _ => &mut self.request_bytes,
            };
            *dimension = half(*dimension);
        }
        *self != before
    }

    /// Learns from a request whose time ran out: the request bytes halve. Whether it tightened.
    pub fn slow(&mut self) -> bool {
        let before = *self;
        self.request_bytes = half(self.request_bytes);
        *self != before
    }
}

/// The stricter of a bound held and one advertised; never below 1.
fn stricter(held: u64, advertised: u64) -> u64 {
    held.min(advertised).max(1)
}

/// Half a bound; never below 1.
fn half(bound: u64) -> u64 {
    (bound / 2).max(1)
}

/// Cuts pieces of the given encoded sizes, in their order, into requests: a piece joins the request while it holds
/// fewer than the bound of pieces and the request's bytes (`base`, the request's own framing, plus each piece and one
/// separator after the first) stay within the bound. Answers the pieces' indices of each request, in order; every
/// piece is in exactly one.
pub fn cut(sizes: &[u64], base: u64, bounds: Bounds) -> Vec<Vec<usize>> {
    let mut requests: Vec<Vec<usize>> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut bytes = base;
    for (index, &size) in sizes.iter().enumerate() {
        let cost = size.saturating_add(u64::from(!open.is_empty()));
        let fits = (open.len() as u64) < bounds.pieces_per_request && bytes.saturating_add(cost) <= bounds.request_bytes;
        if !open.is_empty() && !fits {
            requests.push(std::mem::take(&mut open));
            bytes = base;
        }
        bytes = bytes.saturating_add(size.saturating_add(u64::from(!open.is_empty())));
        open.push(index);
    }
    if !open.is_empty() {
        requests.push(open);
    }
    requests
}
