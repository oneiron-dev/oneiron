//! The streaming companion of the one release (`broker::release_all`): [`ReleasePrefix`] hands on
//! a reply that arrives in parts as its parts pass, and holds back only an end that more bytes
//! could still make part of a value.

use super::{
    NESTED_DEPTH, PlacedRequest, Span, answer_withheld, between_characters, blank, blanks_left_out,
    decoded_mapped, forms_of_all, holds_a_value, json_escape_at, some_decoding, strip_nested,
    with_forms_stripped,
};
use crate::Keystore;
use crate::envelope::{reserve_wiping, wipe_vec};
use core_base::register::Refusal;
use std::collections::BTreeSet;
use std::fmt;

/// A reply that arrives in parts, released as its parts pass: the streaming companion of
/// [`super::release_all`], with the same values (the three of the placed request, the short-lived
/// values a caller holds in plain, every value the keystore knows) and the same marks.
///
/// [`ReleasePrefix::feed`] gives back the longest beginning of what it was handed that no bytes
/// after it can make part of a value. Held back is only an end that could still begin one: a
/// proper beginning of a form, of a known value or of a base64 core of a value the keystore
/// remembered, as the bytes stand or under every reading of the final check (JSON and percent
/// escapes, nested; per byte; base64 also where blanks wrap it), an escape that more bytes
/// complete, and a character that is not whole yet (read afresh from the last bytes at every call:
/// a byte that is no text earlier on does not let it through). Nothing waits for a fixed count of
/// bytes or for the end: bytes that can begin nothing leave at once.
///
/// One exception, for a value the keystore read from disk whose deposit was settled before (the
/// value of a pending deposit is opened again at the read and remembered) and that it has not
/// kept again since: no save holds the beginnings of a value, so no end can be told to begin it.
/// Its windows are read whole, with the bytes held after the end, and an end shorter than it
/// waits for them: such a value holds back its length less a byte, and no more (never to the end
/// of the stream). Where the keystore knows no such value, nothing is read ahead.
///
/// Every release is judged by the final check of the one release read with EVERY byte that left
/// before it, so no value split over parts passes: where one stands, nothing more leaves, at that
/// call or at a later one (`secret.answer_withheld`). Bytes held or seen are wiped at the end, at
/// a cut and at a drop. One instance reads one stream: the bytes of a wire and the fields a reader
/// takes out of it are two streams, each with its own instance.
pub struct ReleasePrefix<'k> {
    keystore: &'k Keystore,
    /// Every form of each value handed in plain, longest first.
    forms: Vec<Vec<u8>>,
    /// Their base64 forms apart: the final check reads them also where blanks wrap them.
    b64: Vec<Vec<u8>>,
    /// The bytes taken and not released yet.
    held: Vec<u8>,
    /// Every byte released so far: each release is judged with all of them.
    sent: Vec<u8>,
    withheld: bool,
}

impl fmt::Debug for ReleasePrefix<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ReleasePrefix({} bytes held)", self.held.len())
    }
}

impl<'k> ReleasePrefix<'k> {
    /// A release for the reply of `placed` (its placed value, the kept value behind it, its
    /// client's secret; no value without one), with `extra_masks` (values a caller holds in plain,
    /// such as the short-lived values of other logins; an empty one is none) and every value
    /// `keystore` knows.
    pub fn new(
        keystore: &'k Keystore,
        placed: Option<&PlacedRequest>,
        extra_masks: &[&[u8]],
    ) -> Self {
        let mut values: Vec<&[u8]> =
            placed.map_or_else(Vec::new, |placed| placed.values().to_vec());
        values.extend_from_slice(extra_masks);
        let (b64, forms) = forms_of_all(&values);
        ReleasePrefix {
            keystore,
            forms,
            b64,
            held: Vec::new(),
            sent: Vec::new(),
            withheld: false,
        }
    }

    /// Takes the next part; gives back, marked, every byte that may leave now: the longest
    /// beginning of the bytes held whose end no continuation can make part of a value. Withheld
    /// (`secret.answer_withheld`) where what would leave, read with all that left before it, holds
    /// a value: then, and at every later call, nothing more leaves.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<u8>, Refusal> {
        if self.withheld {
            return Err(self.refusal());
        }
        reserve_wiping(&mut self.held, chunk.len());
        self.held.extend_from_slice(chunk);
        let whole = self.whole_characters();
        let (end, out) = self.release_point(whole);
        let mut rest = self.held.split_off(end);
        std::mem::swap(&mut self.held, &mut rest);
        wipe_vec(&mut rest);
        self.judged(out)
    }

    /// The end of the stream: what is still held, marked and judged as every release is (an end
    /// that could begin a value begins none now). Withheld where it, or the stream before it, was.
    pub fn finish(mut self) -> Result<Vec<u8>, Refusal> {
        if self.withheld {
            return Err(self.refusal());
        }
        let out = self.marked(&self.held);
        wipe_vec(&mut self.held);
        self.judged(out)
    }

    /// The stream was cut: nothing more leaves, and every byte held or seen is wiped, so none of
    /// it meets the bytes of a stream that starts after it.
    pub fn cut(mut self) {
        self.wipe();
    }

    /// How many of the held bytes leave, and what leaves of them, marked: the longest beginning
    /// (up to `end`) whose end is open in no reading, neither as the bytes stand nor as marked,
    /// and that no value the keystore knows whole only stands across ([`Self::crossed_from`]).
    fn release_point(&self, end: usize) -> (usize, Vec<u8>) {
        let lengths = self.keystore.lengths_known_whole_only();
        let mut ahead = if lengths.is_empty() {
            Vec::new()
        } else {
            self.marked(&self.held[..end])
        };
        let point = self.closed_point(end, &ahead, &lengths);
        wipe_vec(&mut ahead);
        point
    }

    /// [`Self::release_point`], read with `ahead` (the release of every byte held) for the values
    /// of `lengths`: none where there is nothing to read ahead for.
    fn closed_point(
        &self,
        mut end: usize,
        ahead: &[u8],
        lengths: &BTreeSet<usize>,
    ) -> (usize, Vec<u8>) {
        loop {
            let raw = &self.held[..end];
            let open = self.open_from(raw);
            if open < end {
                end = self.character_floor(open);
                continue;
            }
            let mut out = self.marked(raw);
            let open = self.marked_open_from(raw, &out, ahead, lengths);
            if open == out.len() {
                return (end, out);
            }
            end = self.character_floor(back_to_raw(&out, raw, open));
            wipe_vec(&mut out);
        }
    }

    /// Where `out`, the marked `raw`, is open: in a reading of its own where the marks changed it,
    /// and else across its end for a value of `lengths` ([`Self::crossed_from`]).
    fn marked_open_from(
        &self,
        raw: &[u8],
        out: &[u8],
        ahead: &[u8],
        lengths: &BTreeSet<usize>,
    ) -> usize {
        let open = if out == raw {
            out.len()
        } else {
            self.open_from(out)
        };
        if open < out.len() || lengths.is_empty() {
            return open;
        }
        self.crossed_from(out, ahead, lengths)
    }

    /// For the values the keystore knows whole only (read from disk: no beginning of them is known
    /// here, so an end cannot tell one), the release is read with what is held after it: `out`,
    /// the release up to a cut, is to begin `ahead`, the release of every byte held, and no value
    /// of `lengths` may stand across the cut in a reading of `ahead`. A window of a reading that
    /// reaches past its settled bytes may still become one, so such a value is held back for its
    /// length less a byte, and no more. The first place of `out` from which this fails:
    /// `out.len()` where none does.
    fn crossed_from(&self, out: &[u8], ahead: &[u8], lengths: &BTreeSet<usize>) -> usize {
        let same = out.iter().zip(ahead).take_while(|(a, b)| a == b).count();
        if same < out.len() {
            return same;
        }
        let at: Vec<Span> = (0..ahead.len()).map(|i| (i, i + 1)).collect();
        let mut from = out.len();
        some_decoding(ahead, Some(&at), 2 * NESTED_DEPTH, &mut |layer, spans| {
            let Some(spans) = spans else { return false };
            // A window that reaches an end more bytes can still change is not settled either.
            let settled = settled_in(layer);
            let (layer, spans) = (&layer[..settled], &spans[..settled]);
            from = from.min(self.crossing_at(layer, spans, out.len(), lengths));
            if (0..layer.len()).any(|i| per_byte_at(layer, i).is_some()) {
                let (mut view, view_at) = decoded_mapped(layer, Some(spans), per_byte_at);
                if let Some(view_at) = view_at {
                    from = from.min(self.crossing_at(&view, &view_at, out.len(), lengths));
                }
                wipe_vec(&mut view);
            }
            false
        });
        from
    }

    /// [`Self::crossed_from`] in one reading, `layer` (its settled bytes), whose bytes stand for
    /// `spans` of the release: the first place of a window of a length of `lengths` that begins
    /// before `cut` and ends after it, and is a value the keystore knows or ends past `layer`; or
    /// of a byte that stands across the cut. `cut` where none is.
    fn crossing_at(
        &self,
        layer: &[u8],
        spans: &[Span],
        cut: usize,
        lengths: &BTreeSet<usize>,
    ) -> usize {
        let before = spans.iter().take_while(|span| span.1 <= cut).count();
        let mut from = spans.get(before).map_or(cut, |span| span.0.min(cut));
        for &len in lengths {
            for p in before.saturating_sub(len.saturating_sub(1))..before {
                let window = layer.get(p..p + len);
                if window.is_none_or(|window| self.keystore.is_known_value(window)) {
                    from = from.min(spans[p].0);
                }
            }
        }
        from
    }

    /// The held bytes up to their last whole character: a character the end cuts waits for its
    /// last bytes. Read afresh at every call from the last three bytes alone (a character has at
    /// most four): a byte that is no text before them does not let a cut character through.
    fn whole_characters(&self) -> usize {
        let end = self.held.len();
        let cut_from = |start: usize| {
            std::str::from_utf8(&self.held[start..])
                .is_err_and(|read| read.valid_up_to() == 0 && read.error_len().is_none())
        };
        (end.saturating_sub(3)..end)
            .find(|&start| cut_from(start))
            .unwrap_or(end)
    }

    /// `at`, or the start of the character of the held bytes that `at` cuts, read from the bytes
    /// before it alone, whatever stands earlier.
    fn character_floor(&self, mut at: usize) -> usize {
        while !between_characters(true, &self.held, at) {
            at -= 1;
        }
        at
    }

    /// The first byte of `bytes` from which their end is open in a reading of the final check (as
    /// they stand and under every decoding step it reads): `bytes.len()` where it is open in none.
    fn open_from(&self, bytes: &[u8]) -> usize {
        let at: Vec<Span> = (0..bytes.len()).map(|i| (i, i + 1)).collect();
        let mut from = bytes.len();
        some_decoding(bytes, Some(&at), 2 * NESTED_DEPTH, &mut |layer, spans| {
            if let (Some(open), Some(spans)) = (self.layer_open_at(layer), spans) {
                from = from.min(spans[open].0);
            }
            false
        });
        from
    }

    /// Where the end of `layer` is open: an escape that more bytes complete, a lead byte that the
    /// per-byte reading joins with the next byte, or an end that begins a form or a known value in
    /// the layer or in its per-byte reading.
    fn layer_open_at(&self, layer: &[u8]) -> Option<usize> {
        let settled = settled_in(layer);
        let unsettled = (settled < layer.len()).then_some(settled);
        let readings = [self.view_open_at(layer), self.per_byte_open_at(layer)];
        [unsettled].into_iter().chain(readings).flatten().min()
    }

    /// Where the end of `view` begins a form (a base64 one also where blanks wrap it), a value the
    /// keystore knows, or a base64 core of one it remembered (also where blanks wrap it).
    fn view_open_at(&self, view: &[u8]) -> Option<usize> {
        let known = self.keystore.known_prefix_from(view);
        let known = (known < view.len()).then_some(known);
        [
            begins_a_form_at(view, &self.forms),
            self.wrapped_open_at(view),
            known,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Where the end of `view`, its blanks left out, begins a base64 form or a base64 core of a
    /// value the keystore remembered: the place of its first character in `view`.
    fn wrapped_open_at(&self, view: &[u8]) -> Option<usize> {
        if !view.iter().any(|&b| blank(b)) {
            return None;
        }
        let (mut compact, places) = blanks_left_out(view);
        let core = self.keystore.known_core_prefix_from(&compact);
        let core = (core < compact.len()).then_some(core);
        let open = begins_a_form_at(&compact, &self.b64)
            .into_iter()
            .chain(core)
            .min();
        wipe_vec(&mut compact);
        open.map(|k| places[k])
    }

    /// [`ReleasePrefix::view_open_at`] of the per-byte reading of `layer`, as a place of `layer`:
    /// `None` where no character of `layer` reads as one byte.
    fn per_byte_open_at(&self, layer: &[u8]) -> Option<usize> {
        if !(0..layer.len()).any(|i| per_byte_at(layer, i).is_some()) {
            return None;
        }
        let at: Vec<Span> = (0..layer.len()).map(|i| (i, i + 1)).collect();
        let (mut view, spans) = decoded_mapped(layer, Some(&at), per_byte_at);
        let open = self
            .view_open_at(&view)
            .zip(spans)
            .map(|(k, spans)| spans[k].0);
        wipe_vec(&mut view);
        open
    }

    /// The marks of the one release written in `bytes`: every form of the values handed in plain,
    /// then every value the keystore knows, as `broker::released` writes them.
    pub(super) fn marked(&self, bytes: &[u8]) -> Vec<u8> {
        let mut out = if self.forms.is_empty() {
            if self.keystore.knows_a_value() {
                strip_nested(bytes).unwrap_or_else(|| bytes.to_vec())
            } else {
                bytes.to_vec()
            }
        } else {
            with_forms_stripped(bytes, &self.forms, &self.b64)
        };
        let masked = self.keystore.with_known_masked(&out);
        wipe_vec(&mut out);
        masked
    }

    /// THE FINAL CHECK of a release (`broker::holds_a_value`), read with every byte that left
    /// before it: `out` leaves where all that has then left holds no value. Otherwise the stream
    /// is withheld for good, and every byte of it wiped.
    fn judged(&mut self, mut out: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        if out.is_empty() {
            return Ok(out);
        }
        reserve_wiping(&mut self.sent, out.len());
        self.sent.extend_from_slice(&out);
        if !holds_a_value(Some(self.keystore), &self.forms, &self.b64, &self.sent) {
            return Ok(out);
        }
        wipe_vec(&mut out);
        self.wipe();
        self.withheld = true;
        Err(self.refusal())
    }

    /// The refusal of a withheld stream: the one release's word and sentence, with no byte of it.
    fn refusal(&self) -> Refusal {
        answer_withheld(Some(self.keystore), &self.forms, &self.b64)
    }

    fn wipe(&mut self) {
        wipe_vec(&mut self.held);
        wipe_vec(&mut self.sent);
    }
}

impl Drop for ReleasePrefix<'_> {
    fn drop(&mut self) {
        self.wipe();
        for form in self.forms.iter_mut().chain(self.b64.iter_mut()) {
            wipe_vec(form);
        }
    }
}

/// Where `bytes` end in a non-empty proper beginning of one of `forms`: the first place of such an
/// end, so the longest one.
fn begins_a_form_at(bytes: &[u8], forms: &[Vec<u8>]) -> Option<usize> {
    let longest = forms.iter().map(Vec::len).max().unwrap_or(0);
    (bytes.len().saturating_sub(longest)..bytes.len()).find(|&i| {
        let end = &bytes[i..];
        forms
            .iter()
            .any(|form| form.len() > end.len() && form.starts_with(end))
    })
}

/// Where the end of `layer` that more bytes can still change begins: an escape they complete
/// ([`escape_open_at`]), or a lead byte that the per-byte reading joins with the next byte.
/// `layer.len()` where none does.
fn settled_in(layer: &[u8]) -> usize {
    let lead = layer.last().is_some_and(|b| matches!(b, 0xc2 | 0xc3));
    let end = layer.len() - usize::from(lead);
    escape_open_at(layer).map_or(end, |open| open.min(end))
}

/// Where `layer` ends in an escape that more bytes complete, as the strip's decoders read them: a
/// `%` with fewer than its two digits after it, or a JSON escape ([`json_open_at`]).
fn escape_open_at(layer: &[u8]) -> Option<usize> {
    let end = layer.len();
    let percent = (end.saturating_sub(2)..end)
        .find(|&i| layer[i] == b'%' && layer[i + 1..].iter().all(u8::is_ascii_hexdigit));
    percent.into_iter().chain(json_open_at(layer)).min()
}

/// Where `layer` ends in a JSON escape that more bytes complete: the escapes are walked as the
/// strip's decoder reads them, so a backslash that an escape before it reads starts none.
fn json_open_at(layer: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < layer.len() {
        if layer[i] == b'\\' && json_escape_grows(&layer[i..]) {
            return Some(i);
        }
        i += json_escape_at(layer, i).map_or(1, |(_, _, read)| read);
    }
    None
}

/// True when `rest`, from a backslash to the end of a layer, reads as no JSON escape yet but more
/// bytes can make it one: a backslash alone, `\u` with fewer than its four digits, or the `\u` of
/// a high surrogate that the `\u` of a low one may still follow.
fn json_escape_grows(rest: &[u8]) -> bool {
    match rest {
        [_] => true,
        [_, b'u', digits @ ..] if digits.len() < 4 => digits.iter().all(u8::is_ascii_hexdigit),
        [_, b'u', a, b, c, d, low @ ..] => high_surrogate([*a, *b, *c, *d]) && low_may_follow(low),
        _ => false,
    }
}

/// True when the four digits name a high surrogate (U+D800 to U+DBFF), in either case of hex.
fn high_surrogate(digits: [u8; 4]) -> bool {
    let unit = digits.iter().try_fold(0u32, |n, &b| {
        core_base::hex::nibble_any_case(b).map(|d| n << 4 | u32::from(d))
    });
    unit.is_some_and(|unit| (0xd800..=0xdbff).contains(&unit))
}

/// True when `low` is a proper beginning of the `\u` escape of a low surrogate (U+DC00 to U+DFFF).
fn low_may_follow(low: &[u8]) -> bool {
    low.len() < 6
        && low.iter().enumerate().all(|(k, &b)| match k {
            0 => b == b'\\',
            1 => b == b'u',
            2 => matches!(b, b'd' | b'D'),
            3 => matches!(b, b'c'..=b'f' | b'C'..=b'F'),
            _ => b.is_ascii_hexdigit(),
        })
}

/// The per-byte reading of the final check as an escape: a character up to U+00FF that stands as
/// two bytes of UTF-8 reads as its one byte.
fn per_byte_at(bytes: &[u8], i: usize) -> Option<([u8; 4], usize, usize)> {
    let (lead, next) = (bytes[i], *bytes.get(i + 1)?);
    let wide = matches!(lead, 0xc2 | 0xc3) && next & 0xc0 == 0x80;
    wide.then_some(([(lead & 0x03) << 6 | (next & 0x3f), 0, 0, 0], 1, 2))
}

/// Where to cut `raw` so that its marked form leaves out the bytes of `out` (the marked form of
/// all of `raw`) from `open` on. The bytes after the last mark are the same in both, so a place
/// among them maps back one for one; a place before them cuts into the bytes the last mark stands
/// for, which the next round then reads as they stand.
fn back_to_raw(out: &[u8], raw: &[u8], open: usize) -> usize {
    let same = out
        .iter()
        .rev()
        .zip(raw.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if open >= out.len() - same {
        raw.len() - (out.len() - open)
    } else {
        raw.len().saturating_sub(same + 1)
    }
}
