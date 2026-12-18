//! Record filtering and per-page upkeep accounting for `vault.receipts`.
//!
//! `ReceiptsFilterAsk` is the single walked input form of `vault.receipts_ask` and extends
//! [`ReceiptsRecordAsk`] with `acts_only`, `actor`, and `non_applied`. Supplying any of those
//! three selectors (including `acts_only: Some(false)` or `non_applied: Some(false)`) opts into
//! counted Record mode: `gate.tick` and `gate.hear` upkeep entries are omitted from `receipts`
//! and counted in [`ReceiptsCountedPage::upkeep`]. When none of the three selectors is supplied,
//! legacy [`super::ReceiptsPage`] output bytes are preserved untouched.

use super::super::words::INPUT_UNREADABLE;
use super::{
    Did, RECEIPT_BY_TIME, RECEIPTS, RECEIPTS_PAGE, ReceiptListed, ReceiptsAsk, ReceiptsByGrantAsk,
    ReceiptsCursor, ReceiptsOrder, ReceiptsRecordAsk, TABLE_RECEIPT, TABLE_RECEIPT_LINE,
    TABLE_RECEIPT_LINE_HERE,
};
use crate::types::{Receipt, ReceiptEnd};
use core_base::register::Refusal;
use core_decls::grant::Holder;
use core_rows::scope::Moment;
use core_rows::store::View;
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// The Gate's own upkeep verbs counted and omitted in counted Record mode.
const VERB_TICK: &str = "gate.tick";
const VERB_HEAR: &str = "gate.hear";

/// `vault.receipts` in its fullest walked form: time window, optional Grant filter, order, page
/// size, and optional Record selectors (`acts_only`, `actor`, `non_applied`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptsFilterAsk {
    pub from: Moment,
    pub to: Moment,
    /// The `next` of the page before; `None` for the first page.
    #[serde(default)]
    pub after: Option<ReceiptsCursor>,
    /// Optional Grant id filter; `None` returns every receipt in the time stretch.
    #[serde(default)]
    pub under: Option<core_base::fingerprint::Id>,
    /// The oldest first (the default) or the newest first.
    #[serde(default)]
    pub order: ReceiptsOrder,
    /// The receipts one page holds: `1` to [`RECEIPTS_PAGE`], a larger one cut to it; `None` is
    /// [`RECEIPTS_PAGE`]; `0` is refused as a bad form.
    #[serde(default)]
    pub size: Option<usize>,
    /// When `Some(true)`, keep only acts (`Did::Act`); when `Some(false)`, keep acts and reads
    /// while explicitly opting into counted Record mode.
    #[serde(default)]
    pub acts_only: Option<bool>,
    /// Optional actor filter matched against `Receipt.actor` (not `for_whom`).
    #[serde(default)]
    pub actor: Option<Holder>,
    /// When `Some(true)`, keep only receipts whose `end != ReceiptEnd::Applied`; when
    /// `Some(false)`, keep every outcome while explicitly opting into counted Record mode.
    #[serde(default)]
    pub non_applied: Option<bool>,
}

impl ReceiptsFilterAsk {
    /// True when at least one Record selector (`acts_only`, `actor`, or `non_applied`) was
    /// supplied, opting into counted Record mode (`upkeep: Some(count)`).
    pub fn is_counted(&self) -> bool {
        self.acts_only.is_some() || self.actor.is_some() || self.non_applied.is_some()
    }
}

impl From<ReceiptsRecordAsk> for ReceiptsFilterAsk {
    fn from(ask: ReceiptsRecordAsk) -> Self {
        Self {
            from: ask.from,
            to: ask.to,
            after: ask.after,
            under: ask.under,
            order: ask.order,
            size: ask.size,
            acts_only: None,
            actor: None,
            non_applied: None,
        }
    }
}

impl From<ReceiptsByGrantAsk> for ReceiptsFilterAsk {
    fn from(ask: ReceiptsByGrantAsk) -> Self {
        Self::from(ReceiptsRecordAsk {
            from: ask.from,
            to: ask.to,
            after: ask.after,
            under: ask.under,
            order: ReceiptsOrder::Oldest,
            size: None,
        })
    }
}

impl From<ReceiptsAsk> for ReceiptsFilterAsk {
    fn from(ask: ReceiptsAsk) -> Self {
        Self::from(ReceiptsByGrantAsk {
            from: ask.from,
            to: ask.to,
            after: ask.after,
            under: None,
        })
    }
}

/// Output of `vault.receipts`: one page of receipts, the cursor for the next page, and, in counted
/// Record mode, the per-page count of omitted `gate.tick` / `gate.hear` upkeep entries.
///
/// When `upkeep` is `None`, postcard encodes the exact two-field legacy [`super::ReceiptsPage`]
/// bytes and JSON omits the `upkeep` field. Legacy two-field postcard bytes decode back with
/// `upkeep: None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptsCountedPage {
    pub receipts: Vec<ReceiptListed>,
    pub next: Option<ReceiptsCursor>,
    pub upkeep: Option<u64>,
}

impl ReceiptsCountedPage {
    /// An empty page for a stretch with no matches (or a non-owner caller).
    pub(super) fn empty(counted: bool) -> Self {
        Self {
            receipts: Vec::new(),
            next: None,
            upkeep: counted.then_some(0),
        }
    }
}

impl Serialize for ReceiptsCountedPage {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            #[derive(Serialize)]
            #[serde(rename = "ReceiptsCountedPage")]
            struct JsonPage<'a> {
                receipts: &'a [ReceiptListed],
                next: &'a Option<ReceiptsCursor>,
                #[serde(skip_serializing_if = "Option::is_none")]
                upkeep: Option<u64>,
            }
            return JsonPage {
                receipts: &self.receipts,
                next: &self.next,
                upkeep: self.upkeep,
            }
            .serialize(s);
        }
        if let Some(upkeep) = self.upkeep {
            let mut t = s.serialize_tuple(3)?;
            t.serialize_element(&self.receipts)?;
            t.serialize_element(&self.next)?;
            t.serialize_element(&Some(upkeep))?;
            t.end()
        } else {
            let mut t = s.serialize_tuple(2)?;
            t.serialize_element(&self.receipts)?;
            t.serialize_element(&self.next)?;
            t.end()
        }
    }
}

impl<'de> Deserialize<'de> for ReceiptsCountedPage {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "ReceiptsCountedPage")]
            struct JsonPage {
                receipts: Vec<ReceiptListed>,
                next: Option<ReceiptsCursor>,
                #[serde(default)]
                upkeep: Option<u64>,
            }
            let page = JsonPage::deserialize(d)?;
            return Ok(Self {
                receipts: page.receipts,
                next: page.next,
                upkeep: page.upkeep,
            });
        }
        struct Bytes;
        impl<'de> Visitor<'de> for Bytes {
            type Value = ReceiptsCountedPage;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the fields of vault.receipts_page")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<ReceiptsCountedPage, A::Error> {
                let lacks = |n| de::Error::invalid_length(n, &"the fields of vault.receipts_page");
                let receipts = seq.next_element()?.ok_or_else(|| lacks(0))?;
                let next = seq.next_element()?.ok_or_else(|| lacks(1))?;
                // Legacy `ReceiptsPage` bytes end after `next`; counted pages carry `Option<u64>`.
                let upkeep: Option<u64> =
                    seq.next_element::<Option<u64>>().ok().flatten().flatten();
                Ok(ReceiptsCountedPage {
                    receipts,
                    next,
                    upkeep,
                })
            }
        }
        d.deserialize_tuple(3, Bytes)
    }
}

fn decode_exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (value, rest) = postcard::take_from_bytes::<T>(bytes).ok()?;
    rest.is_empty().then_some(value)
}

/// Decodes the ask of `vault.receipts` from its frame as [`ReceiptsFilterAsk`], else
/// [`ReceiptsRecordAsk`], else [`ReceiptsByGrantAsk`], else [`ReceiptsAsk`]. Every byte of
/// `frame.args` must be consumed by the matched layout.
pub(super) fn decode_ask(input: &[u8]) -> Result<ReceiptsFilterAsk, Refusal> {
    let frame: core_pack_api::ActInput = postcard::from_bytes(input).map_err(|_| {
        Refusal::new(
            INPUT_UNREADABLE,
            format!("the input of {RECEIPTS} is not a frame"),
        )
    })?;
    let bytes = &frame.args;
    if let Some(ask) = decode_exact::<ReceiptsFilterAsk>(bytes) {
        return Ok(ask);
    }
    if let Some(ask) = decode_exact::<ReceiptsRecordAsk>(bytes) {
        return Ok(ask.into());
    }
    if let Some(ask) = decode_exact::<ReceiptsByGrantAsk>(bytes) {
        return Ok(ask.into());
    }
    if let Some(ask) = decode_exact::<ReceiptsAsk>(bytes) {
        return Ok(ask.into());
    }
    Err(Refusal::new(
        INPUT_UNREADABLE,
        format!("the arguments of {RECEIPTS} do not decode as its input form"),
    ))
}

/// Collects one page of receipts on the bounded range index when available, falling back to a full
/// table scan only when the view has no `gate.receipt_by_time` index.
pub(super) fn collect_page(
    view: &dyn View,
    ask: &ReceiptsFilterAsk,
    size: usize,
) -> ReceiptsCountedPage {
    indexed_page(view, ask, size).unwrap_or_else(|| scan_page(view, ask, size))
}

fn is_upkeep(r: &Receipt) -> bool {
    matches!(r.verb.as_str(), VERB_TICK | VERB_HEAR)
}

fn next_prefix(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if let Some(next) = last.checked_add(1) {
            end.push(next);
            return Some(end);
        }
    }
    None
}

fn wrote(view: &dyn View, r: &Receipt) -> bool {
    if !r.acts.is_empty() {
        return true;
    }
    let prefix = r.id.0.to_stored();
    let end = next_prefix(&prefix);
    [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE]
        .iter()
        .any(|table| {
            !view
                .scan_range(table, &prefix, end.as_deref(), 1)
                .is_empty()
        })
}

fn listed(r: &Receipt, did: Did) -> ReceiptListed {
    ReceiptListed {
        at: r.at,
        did,
        verb: r.verb.clone(),
        actor: r.actor,
        call: r.call,
        outer: r.outer,
        end: r.end,
        receipt: r.id,
    }
}

/// Accumulates one page of matches and separates committed upkeep (up through the page's last
/// returned match) from lookahead upkeep (after the page is full, held until exhaustion and
/// discarded if another match exists for the next page).
struct PageCollector {
    size: usize,
    counted: bool,
    receipts: Vec<ReceiptListed>,
    more: bool,
    upkeep_committed: u64,
    upkeep_lookahead: u64,
}

impl PageCollector {
    fn new(size: usize, counted: bool) -> Self {
        Self {
            size,
            counted,
            receipts: Vec::new(),
            more: false,
            upkeep_committed: 0,
            upkeep_lookahead: 0,
        }
    }

    fn done(&self) -> bool {
        self.more
    }

    fn note_upkeep(&mut self) {
        if self.receipts.len() < self.size {
            self.upkeep_committed += 1;
        } else {
            self.upkeep_lookahead += 1;
        }
    }

    fn push(&mut self, view: &dyn View, ask: &ReceiptsFilterAsk, r: &Receipt) {
        if ask.under.is_some_and(|grant| !r.under.contains(&grant)) {
            return;
        }
        if ask.actor.is_some_and(|actor| r.actor != actor) {
            return;
        }
        if self.counted && is_upkeep(r) {
            self.note_upkeep();
            return;
        }
        if ask.non_applied == Some(true) && r.end == ReceiptEnd::Applied {
            return;
        }
        if self.receipts.len() == self.size {
            if ask.acts_only != Some(true) || wrote(view, r) {
                self.more = true;
            }
            return;
        }
        let did = if wrote(view, r) { Did::Act } else { Did::Read };
        if ask.acts_only == Some(true) && did != Did::Act {
            return;
        }
        self.receipts.push(listed(r, did));
    }

    fn finish(self) -> ReceiptsCountedPage {
        let next = self
            .more
            .then(|| {
                self.receipts.last().map(|r| ReceiptsCursor {
                    at: r.at,
                    receipt: r.receipt,
                })
            })
            .flatten();
        let upkeep = self.counted.then(|| {
            if self.more {
                self.upkeep_committed
            } else {
                self.upkeep_committed + self.upkeep_lookahead
            }
        });
        ReceiptsCountedPage {
            receipts: self.receipts,
            next,
            upkeep,
        }
    }
}

/// Move a half-open range past a cursor or the last key of a filtered fetch.
/// Appending zero gives the first byte string strictly greater than a key.
fn advance(lo: &mut Vec<u8>, hi: &mut Option<Vec<u8>>, mut key: Vec<u8>, newest: bool) {
    if newest {
        if hi.as_ref().is_none_or(|end| key < *end) {
            *hi = Some(key);
        }
    } else {
        key.push(0);
        if key > *lo {
            *lo = key;
        }
    }
}

fn indexed_page(
    view: &dyn View,
    ask: &ReceiptsFilterAsk,
    size: usize,
) -> Option<ReceiptsCountedPage> {
    let newest = ask.order == ReceiptsOrder::Newest;
    let mut lo = ask.from.0.to_be_bytes().to_vec();
    let mut hi = ask.to.0.checked_add(1).map(|t| t.to_be_bytes().to_vec());
    if let Some(cursor) = ask.after {
        advance(&mut lo, &mut hi, cursor.index_key(), newest);
    }
    let mut collector = PageCollector::new(size, ask.is_counted());
    let mut batch = size + 1;
    let cap = RECEIPTS_PAGE + 1;
    loop {
        let rows = view.indexed_range(&RECEIPT_BY_TIME, &lo, hi.as_deref(), batch, newest)?;
        let full = rows.len() == batch;
        for (_, row) in &rows {
            let Ok(head) = row.read_in_form::<Receipt>() else {
                continue;
            };
            collector.push(view, ask, &head);
            if collector.done() {
                return Some(collector.finish());
            }
        }
        if !full {
            return Some(collector.finish());
        }
        let Some((last, _)) = rows.last() else {
            return Some(collector.finish());
        };
        advance(&mut lo, &mut hi, last.clone(), newest);
        batch = batch.saturating_mul(2).min(cap);
    }
}

fn scan_page(view: &dyn View, ask: &ReceiptsFilterAsk, size: usize) -> ReceiptsCountedPage {
    let after = ask.after.map(|c| (c.at, c.receipt));
    let mut heads: Vec<Receipt> = view
        .scan(&TABLE_RECEIPT, b"")
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
        .filter(|r| ask.from <= r.at && r.at <= ask.to)
        .filter(|r| after.is_none_or(|after| ask.order.compare((r.at, r.id), after).is_gt()))
        .collect();
    heads.sort_by(|a, b| ask.order.compare((a.at, a.id), (b.at, b.id)));
    let mut collector = PageCollector::new(size, ask.is_counted());
    for head in &heads {
        collector.push(view, ask, head);
        if collector.done() {
            break;
        }
    }
    collector.finish()
}

#[cfg(test)]
mod tests {
    use super::super::ReceiptsPage;
    use super::*;
    use crate::types::{CallId, ReceiptId};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_pack_api::ActInput;

    fn id(label: &str) -> Id {
        Id::of(Purpose::new("test.record_filter.unit"), &[label.as_bytes()])
    }

    fn framed<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        }
        .encode()
    }

    #[test]
    fn counted_page_preserves_legacy_bytes_when_upkeep_is_none() {
        let item = ReceiptListed {
            at: Moment(1234),
            did: Did::Act,
            verb: Name::new("notes.create"),
            actor: Holder::person(id("ann")),
            call: CallId(id("call")),
            outer: None,
            end: ReceiptEnd::Applied,
            receipt: ReceiptId(id("receipt")),
        };
        let cursor = ReceiptsCursor {
            at: item.at,
            receipt: item.receipt,
        };
        let legacy = ReceiptsPage {
            receipts: vec![item.clone()],
            next: Some(cursor),
        };
        let uncounted = ReceiptsCountedPage {
            receipts: vec![item.clone()],
            next: Some(cursor),
            upkeep: None,
        };
        let legacy_bytes = postcard::to_allocvec(&legacy).unwrap();
        let uncounted_bytes = postcard::to_allocvec(&uncounted).unwrap();
        assert_eq!(uncounted_bytes, legacy_bytes);
        assert_eq!(
            postcard::from_bytes::<ReceiptsCountedPage>(&legacy_bytes).unwrap(),
            uncounted
        );

        let counted = ReceiptsCountedPage {
            receipts: vec![item],
            next: Some(cursor),
            upkeep: Some(7),
        };
        let counted_bytes = postcard::to_allocvec(&counted).unwrap();
        assert_ne!(counted_bytes, legacy_bytes);
        assert_eq!(
            postcard::from_bytes::<ReceiptsCountedPage>(&counted_bytes).unwrap(),
            counted
        );
    }

    #[test]
    fn decode_ask_accepts_every_legacy_layout_and_rejects_trailing_garbage() {
        let ask_old = ReceiptsAsk {
            from: Moment(10),
            to: Moment(20),
            after: None,
        };
        let d_old = decode_ask(&framed(&ask_old)).unwrap();
        assert!(!d_old.is_counted());
        assert_eq!(
            (d_old.from, d_old.to, d_old.order, d_old.size),
            (Moment(10), Moment(20), ReceiptsOrder::Oldest, None)
        );

        let grant = id("g");
        let ask_grant = ReceiptsByGrantAsk {
            from: Moment(10),
            to: Moment(20),
            after: None,
            under: Some(grant),
        };
        let d_grant = decode_ask(&framed(&ask_grant)).unwrap();
        assert!(!d_grant.is_counted());
        assert_eq!(d_grant.under, Some(grant));

        let ask_record = ReceiptsRecordAsk {
            from: Moment(10),
            to: Moment(20),
            after: None,
            under: Some(grant),
            order: ReceiptsOrder::Newest,
            size: Some(3),
        };
        let d_record = decode_ask(&framed(&ask_record)).unwrap();
        assert!(!d_record.is_counted());
        assert_eq!(
            (d_record.order, d_record.size),
            (ReceiptsOrder::Newest, Some(3))
        );

        let ask_opt_in = ReceiptsFilterAsk {
            acts_only: Some(false),
            ..ReceiptsFilterAsk::from(ask_record.clone())
        };
        let d_opt_in = decode_ask(&framed(&ask_opt_in)).unwrap();
        assert!(d_opt_in.is_counted());
        assert_eq!(d_opt_in.acts_only, Some(false));

        let mut bad_args = postcard::to_allocvec(&ask_record).unwrap();
        bad_args.push(0x99);
        let bad_frame = ActInput {
            args: bad_args,
            ..ActInput::default()
        }
        .encode();
        let err = decode_ask(&bad_frame).unwrap_err();
        assert_eq!(err.word, INPUT_UNREADABLE);
    }
}
