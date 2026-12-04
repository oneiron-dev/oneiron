// PORTED FROM crates/oneiron-server/src/conversation_training/shipper/window.rs @ fc850abbb26
//! The cut of a batch into requests: values in, values out. Ported from old
//! `crates/oneiron-server/src/conversation_training/shipper/window.rs` (`Bounds::split` with its four bounds,
//! `stricter`, `half`, and the packing of `plan`/`fit`). Its `Bounds::slow`, which halved bounds on a timeout, is not
//! carried: the brief learns bounds from a refusal for size only. The intake's sizes are not carried (section 9): the
//! bounds start open and only tighten after the intake refused a size. The head over the intake's cap is ported from
//! old `stream.rs` 262 to 318 (FIX 7415, FIX 7468). NOT YET PORTED: the cut of one piece into resumable subwindows by
//! `part_bytes` and `items_per_page` (old `window.rs` 237 to 332); until then a piece that fits no request goes alone.

use serde::{Deserialize, Serialize};

/// The intake's bounds on one request, as this batch has learned them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    /// The most bytes one request carries, counted as the bytes that will be sent.
    pub request_bytes: u64,
    /// The most bytes one part of a request carries.
    pub part_bytes: u64,
    /// The most items one page of a piece carries.
    pub items_per_page: u64,
    /// The most pieces one request carries.
    pub pieces_per_request: u64,
}

/// What a refusal for size (a 413) advertised, if anything, and the dimension it named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SizeRefusal {
    pub max_request_bytes: Option<u64>,
    pub max_part_bytes: Option<u64>,
    pub max_items_per_page: Option<u64>,
    pub max_pieces_per_request: Option<u64>,
    pub dimension: Option<String>,
}

impl Bounds {
    /// Open: no bound is known until the intake refuses a size.
    pub const OPEN: Bounds = Bounds { request_bytes: u64::MAX, part_bytes: u64::MAX, items_per_page: u64::MAX, pieces_per_request: u64::MAX };

    /// Learns from a refusal for size: each bound it advertises is taken where it is stricter; when that tightens
    /// nothing, the dimension it names halves (the request bytes when it names none). Whether any bound tightened;
    /// `false` once the request is cut as small as it goes.
    pub fn split(&mut self, refusal: &SizeRefusal) -> bool {
        let before = *self;
        if let Some(advertised) = refusal.max_request_bytes {
            self.request_bytes = stricter(self.request_bytes, advertised);
        }
        if let Some(advertised) = refusal.max_part_bytes {
            self.part_bytes = stricter(self.part_bytes, advertised);
        }
        if let Some(advertised) = refusal.max_items_per_page {
            self.items_per_page = stricter(self.items_per_page, advertised);
        }
        if let Some(advertised) = refusal.max_pieces_per_request {
            self.pieces_per_request = stricter(self.pieces_per_request, advertised);
        }
        if *self == before {
            let named = refusal.dimension.as_deref().map(|name| name.strip_prefix("max_").unwrap_or(name));
            let dimension = match named {
                Some("part_bytes") => &mut self.part_bytes,
                Some("items_per_page") => &mut self.items_per_page,
                Some("pieces_per_batch") => &mut self.pieces_per_request,
                _ => &mut self.request_bytes,
            };
            *dimension = half(*dimension);
        }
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

/// The intake's cap on a piece head's compact JSON, counted in its UTF-8 bytes (old `stream.rs`, `HEAD_JSON_MAX`).
pub const HEAD_JSON_MAX: usize = 8 * 1024;
/// The most characters of the filter's model (or stack) a head over the cap keeps beside its digest.
pub const MODEL_PREVIEW_CHARS: usize = 64;

/// A head's filter fields within the intake's cap (old `stream.rs` `within_cap`, FIX 7415): as they are when the
/// head's compact JSON (`json_len` of the two fields) fits [`HEAD_JSON_MAX`]; else the model in [`digest_form`], its
/// preview cut a character shorter until the head fits; then, while it still does not, the stack the same way (FIX
/// 7468). A stack no longer than its digest form keeps its own value. A head that fits not even with no preview on
/// either goes in that smallest form: the piece is never refused or dropped here.
pub fn head_within_cap(model: String, stack: Option<String>, json_len: impl Fn(&str, Option<&str>) -> usize) -> (String, Option<String>) {
    if json_len(&model, stack.as_deref()) <= HEAD_JSON_MAX {
        return (model, stack);
    }
    let mut preview = MODEL_PREVIEW_CHARS;
    let digested = loop {
        let digested = digest_form(&model, preview);
        if preview == 0 || json_len(&digested, stack.as_deref()) <= HEAD_JSON_MAX {
            break digested;
        }
        preview -= 1;
    };
    if json_len(&digested, stack.as_deref()) <= HEAD_JSON_MAX {
        return (digested, stack);
    }
    let stack = match stack {
        Some(stack) if stack.len() > digest_form(&stack, 0).len() => stack,
        other => return (digested, other),
    };
    let mut preview = MODEL_PREVIEW_CHARS;
    loop {
        let short = digest_form(&stack, preview);
        if preview == 0 || json_len(&digested, Some(&short)) <= HEAD_JSON_MAX {
            return (digested, Some(short));
        }
        preview -= 1;
    }
}

/// A filter field in the form a head over the cap carries it (old `stream.rs` `digest_form`): `blake3:`, the BLAKE3
/// of the value's UTF-8 bytes as 64 lower-case hex, `:`, then its first `preview` characters, cut on a character
/// boundary.
pub fn digest_form(value: &str, preview: usize) -> String {
    use core_pack_api::base::{fingerprint::file_hash, hex};
    let end = value.char_indices().nth(preview).map_or(value.len(), |(at, _)| at);
    format!("blake3:{}:{}", hex::encode(&file_hash(value.as_bytes())), &value[..end])
}
