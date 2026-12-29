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
    Did, RECEIPTS, ReceiptListed, ReceiptRangeError, ReceiptsAsk, ReceiptsByGrantAsk,
    ReceiptsCursor, ReceiptsOrder, ReceiptsRecordAsk, TABLE_RECEIPT, TABLE_RECEIPT_LINE,
    TABLE_RECEIPT_LINE_HERE,
};
use crate::types::{Receipt, ReceiptEnd};
use core_base::register::Refusal;
use core_decls::grant::Holder;
use core_rows::scope::Moment;
use core_rows::store::View;
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
    /// The receipts one page holds: `1` to [`super::RECEIPTS_PAGE`], a larger one cut to it;
    /// `None` is [`super::RECEIPTS_PAGE`]; `0` is refused as a bad form.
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
        // Legacy pages end after `next`, before the option tag, never inside its value.
        #[derive(Deserialize)]
        #[serde(expecting = "the fields of vault.receipts_page")]
        struct Bytes(
            Vec<ReceiptListed>,
            Option<ReceiptsCursor>,
            #[serde(
                default,
                deserialize_with = "core_gate_read::opening::read_trailing_option"
            )]
            Option<u64>,
        );
        let Bytes(receipts, next, upkeep) = Bytes::deserialize(d)?;
        Ok(ReceiptsCountedPage {
            receipts,
            next,
            upkeep,
        })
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
    match indexed_page(view, ask, size) {
        Ok(page) => page,
        Err(ReceiptRangeError::MissingIndex) => scan_page(view, ask, size),
    }
}

fn is_upkeep(r: &Receipt) -> bool {
    matches!(r.verb.as_str(), VERB_TICK | VERB_HEAR)
}

/// The first key past every key that begins with `prefix` (`None`: there is none).
pub(super) fn past_prefix(prefix: &[u8]) -> Option<Vec<u8>> {
    next_prefix(prefix)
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

/// Tracks per-page filtering and separates committed upkeep (up through the page's last
/// returned match) from lookahead upkeep (after the page is full, held until exhaustion and
/// discarded if another match exists for the next page).
struct FilterState {
    size: usize,
    counted: bool,
    admitted: usize,
    upkeep_committed: u64,
    upkeep_lookahead: u64,
}

impl FilterState {
    fn new(size: usize, counted: bool) -> Self {
        Self {
            size,
            counted,
            admitted: 0,
            upkeep_committed: 0,
            upkeep_lookahead: 0,
        }
    }

    fn note_upkeep(&mut self) {
        if self.admitted < self.size {
            self.upkeep_committed += 1;
        } else {
            self.upkeep_lookahead += 1;
        }
    }

    fn admit(
        &mut self,
        view: &dyn View,
        ask: &ReceiptsFilterAsk,
        r: &Receipt,
    ) -> Option<ReceiptListed> {
        if ask.under.is_some_and(|grant| !r.under.contains(&grant)) {
            return None;
        }
        if ask.actor.is_some_and(|actor| r.actor != actor) {
            return None;
        }
        if self.counted && is_upkeep(r) {
            self.note_upkeep();
            return None;
        }
        if ask.non_applied == Some(true) && r.end == ReceiptEnd::Applied {
            return None;
        }
        if self.admitted == self.size {
            return (ask.acts_only != Some(true) || wrote(view, r)).then(|| listed(r, Did::Read));
        }
        let did = if wrote(view, r) { Did::Act } else { Did::Read };
        if ask.acts_only == Some(true) && did != Did::Act {
            return None;
        }
        self.admitted += 1;
        Some(listed(r, did))
    }

    fn finish(
        self,
        receipts: Vec<ReceiptListed>,
        next: Option<ReceiptsCursor>,
    ) -> ReceiptsCountedPage {
        let upkeep = self.counted.then(|| {
            if next.is_some() {
                self.upkeep_committed
            } else {
                self.upkeep_committed + self.upkeep_lookahead
            }
        });
        ReceiptsCountedPage {
            receipts,
            next,
            upkeep,
        }
    }
}

/// One page by an index: one actor's receipts by the index by actor where the ask names an actor and the view keeps
/// that index (job oneiron-engine-perf-build-opus-20261229), else every receipt by the time index. The filter passes
/// over a head of another actor before it counts or classes it ([`FilterState::admit`]), so the actor's walk gives the
/// same page, cursor and count of upkeep as the walk of every head.
fn indexed_page(
    view: &dyn View,
    ask: &ReceiptsFilterAsk,
    size: usize,
) -> Result<ReceiptsCountedPage, ReceiptRangeError> {
    if let Some(actor) = ask.actor {
        match walked_page(view, ask, size, &super::ReceiptsWalk::OfActor(actor)) {
            Err(ReceiptRangeError::MissingIndex) => {}
            page => return page,
        }
    }
    walked_page(view, ask, size, &super::ReceiptsWalk::ByTime)
}

fn walked_page(
    view: &dyn View,
    ask: &ReceiptsFilterAsk,
    size: usize,
    walk: &super::ReceiptsWalk,
) -> Result<ReceiptsCountedPage, ReceiptRangeError> {
    let mut state = FilterState::new(size, ask.is_counted());
    let (receipts, next) = super::fold_receipt_walk(
        view,
        walk,
        ask.from,
        ask.to,
        ask.order,
        ask.after,
        size,
        &mut |head| state.admit(view, ask, head),
    )?;
    Ok(state.finish(receipts, next))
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
    let mut state = FilterState::new(size, ask.is_counted());
    let mut receipts = Vec::new();
    let mut last_cursor = None;
    let mut next = None;
    for head in &heads {
        let Some(item) = state.admit(view, ask, head) else {
            continue;
        };
        if receipts.len() == size {
            next = last_cursor;
            break;
        }
        last_cursor = Some(ReceiptsCursor {
            at: head.at,
            receipt: head.id,
        });
        receipts.push(item);
    }
    state.finish(receipts, next)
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
    fn receipts_counted_page_rejects_malformed_upkeep_while_accepting_legacy_two_field() {
        let legacy = ReceiptsPage {
            receipts: Vec::new(),
            next: None,
        };
        let bytes = postcard::to_allocvec(&legacy).unwrap();
        let decode = |tail: &[u8]| {
            postcard::from_bytes::<ReceiptsCountedPage>(&[bytes.as_slice(), tail].concat())
        };
        assert_eq!(decode(&[]).unwrap().upkeep, None);
        assert_eq!(decode(&[0]).unwrap().upkeep, None);
        assert_eq!(decode(&[1, 0]).unwrap().upkeep, Some(0));
        assert!(decode(&[2]).is_err());
        assert!(decode(&[1]).is_err());
        assert!(decode(&[1, 0x80]).is_err());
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
