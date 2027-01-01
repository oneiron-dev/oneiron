//! Vault deletion and erasure declare guarded effects. With multiple Owners,
//! Check-in enforces the veto window before either operation can proceed.

use super::{draft, effects, needs_root, output, read, write};
use crate::types::{CallId, CoreAnswer, CoreFacts, CoreVerb, Receipt, ReceiptEnd, ReceiptId};
use core_decls::grant::Holder;
use core_grant::{Reach, ReachRule};
use core_rows::scope::{Moment, Place};
use core_checkin::{classes, effects as guarded};
use core_decls::grant::powers;
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_secret::PublicKey;
use core_decls::setting::Loss;
use core_rows::store::{Batch, View};
use core_vault::end::EndAct;
use core_vault::{ActId, RootedBy, VaultId};
use serde::{Deserialize, Serialize};

pub const DELETE: Name = Name::new("vault.delete");
pub const ERASE: Name = Name::new("vault.erase");
pub const HAND_ROOT_ON: Name = Name::new("vault.hand_root_on");
pub const READ: Name = Name::new("vault.read");
pub const RECEIPTS: Name = Name::new("vault.receipts");

/// The most receipts one page of `vault.receipts` gives.
pub const RECEIPTS_PAGE: usize = 500;
/// The Gate's tables of receipts as `core-gate` names them (`core_gate::kinds`): the heads that travel, and the lines
/// (that travel, and that stay on this machine), each keyed under its receipt's id. This crate never names `core-gate`.
const TABLE_RECEIPT: Name = Name::new("gate.receipt");
/// The time index kept over these heads by the Gate.
pub const RECEIPT_BY_TIME: Name = Name::new("gate.receipt_by_time");
/// The heads by their actor, each actor's in the time order of [`RECEIPT_BY_TIME`] (job
/// oneiron-engine-perf-build-opus-20261229): a record of one actor reads that actor's receipts, not every receipt of
/// the vault. Kept by the Gate as the time index is ([`actor_index_key`]).
pub const RECEIPT_BY_ACTOR: Name = Name::new("gate.receipt_by_actor");

/// The first bytes of every key [`RECEIPT_BY_ACTOR`] files an actor's receipts under: the actor in its stored form (its
/// kind and id, the same length for every holder, so one actor's keys never run into another's).
pub fn actor_index_prefix(actor: &Holder) -> Vec<u8> {
    postcard::to_allocvec(actor).unwrap_or_default()
}

/// The key [`RECEIPT_BY_ACTOR`] files a head under: its actor's prefix, then the key of [`RECEIPT_BY_TIME`].
pub fn actor_index_key(actor: &Holder, cursor: ReceiptsCursor) -> Vec<u8> {
    [actor_index_prefix(actor), cursor.index_key()].concat()
}

/// Which index a walk of the heads reads: the time index, or one actor's part of the index by actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptsWalk {
    ByTime,
    OfActor(Holder),
}

impl ReceiptsWalk {
    fn index(&self) -> Name {
        match self {
            ReceiptsWalk::ByTime => RECEIPT_BY_TIME,
            ReceiptsWalk::OfActor(_) => RECEIPT_BY_ACTOR,
        }
    }
    /// What every key of this walk begins with.
    fn prefix(&self) -> Vec<u8> {
        match self {
            ReceiptsWalk::ByTime => Vec::new(),
            ReceiptsWalk::OfActor(actor) => actor_index_prefix(actor),
        }
    }
}
const TABLE_RECEIPT_LINE: Name = Name::new("gate.receipt_line");
const TABLE_RECEIPT_LINE_HERE: Name = Name::new("gate.receipt_line_here");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandRootOnArgs {
    pub to: PublicKey,
}

/// `vault.hand_root_on` in a vault whose root is PINNED (every vault rooted since signature format 2): the next root's
/// key with ITS OWN proof of the post-quantum keys it pins, made where that key is kept
/// (`core_vault::signer_pinned(&keystore, &key, vault)`). The Gate can NOT make this proof for a key it does not keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandPinnedRootOnArgs {
    pub to: PublicKey,
    pub pinned: core_vault::part::SignerPinned,
}

/// `vault.read`: the vault's identity and how it is rooted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSeen {
    pub vault: Option<VaultId>,
    pub first: Option<ActId>,
    pub rooted: bool,
    pub rooted_by: Option<RootedBy>,
    pub root: Option<PublicKey>,
    pub state: core_vault::life::RootState,
}

/// `vault.receipts`: the stretch of time asked, both ends in, and where the page before ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptsAsk {
    pub from: Moment,
    pub to: Moment,
    /// The `next` of the page before; `None` for the first page.
    #[serde(default)]
    pub after: Option<ReceiptsCursor>,
}

/// `vault.receipts` with an optional Grant filter (`under`): narrows the answer to
/// receipts whose `under` list includes that Grant id; `None` matches [`ReceiptsAsk`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptsByGrantAsk {
    pub from: Moment,
    pub to: Moment,
    /// The `next` of the page before; `None` for the first page.
    #[serde(default)]
    pub after: Option<ReceiptsCursor>,
    /// Optional Grant id filter; `None` returns every receipt in the time stretch.
    #[serde(default)]
    pub under: Option<core_base::fingerprint::Id>,
}

/// The order of a page of `vault.receipts` by (time, receipt): the oldest first, as every
/// older form of the ask lists, or the newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReceiptsOrder {
    #[default]
    Oldest,
    Newest,
}

impl ReceiptsOrder {
    /// How two receipts, each by (time, receipt), stand in this order. A page is sorted by it
    /// and a cursor keeps only what comes after it, so no receipt is on two pages of one walk,
    /// whatever arrives between them.
    fn compare(self, a: (Moment, ReceiptId), b: (Moment, ReceiptId)) -> std::cmp::Ordering {
        match self {
            Self::Oldest => a.cmp(&b),
            Self::Newest => b.cmp(&a),
        }
    }
}

/// `vault.receipts` as [`ReceiptsByGrantAsk`] with the order and the size of its page. An ask
/// of an older form answers as before: the oldest first, a page of [`RECEIPTS_PAGE`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptsRecordAsk {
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
}

/// Where a page of `vault.receipts` ended: the time and the id of its last receipt (the list's order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReceiptsCursor {
    pub at: Moment,
    pub receipt: ReceiptId,
}

impl ReceiptsCursor {
    /// The Gate files heads in exactly the order in which a cursor compares them.
    pub fn index_key(self) -> Vec<u8> {
        let mut key = self.at.0.to_be_bytes().to_vec();
        key.extend(self.receipt.0.to_stored());
        key
    }
}

/// An act (it wrote: its commit changed a row or appended a signed act) or a read (it changed nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Did {
    Act,
    Read,
}

/// One receipt as the Owner's list gives it: what its head says of the call, and nothing of a row or a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptListed {
    pub at: Moment,
    pub did: Did,
    pub verb: Name,
    pub actor: Holder,
    pub call: CallId,
    /// The outer act's call when a body called this one; `None` for a call through a door.
    pub outer: Option<CallId>,
    pub end: ReceiptEnd,
    pub receipt: ReceiptId,
}

/// `vault.receipts`: one page, and where the next starts (`None`: the stretch is listed to its end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptsPage {
    pub receipts: Vec<ReceiptListed>,
    pub next: Option<ReceiptsCursor>,
}

/// Errors returned by [`fold_receipt_range`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptRangeError {
    /// The view does not keep the `gate.receipt_by_time` index.
    MissingIndex,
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

fn fold_batch<T>(
    rows: &[(Vec<u8>, core_rows::store::Row)],
    size: usize,
    values: &mut Vec<T>,
    last_cursor: &mut Option<ReceiptsCursor>,
    collect: &mut dyn FnMut(&Receipt) -> Option<T>,
) -> bool {
    for (_, row) in rows {
        let Ok(head) = row.read_in_form::<Receipt>() else {
            continue;
        };
        let Some(value) = collect(&head) else {
            continue;
        };
        if values.len() == size {
            return true;
        }
        *last_cursor = Some(ReceiptsCursor {
            at: head.at,
            receipt: head.id,
        });
        values.push(value);
    }
    false
}

/// Walks the `gate.receipt_by_time` index over the inclusive `[from, to]` stretch in `order`,
/// strictly after `after`, collecting at most `size` admitted values from `collect`.
///
/// Filtering happens before page sizing and visible lookahead: returning `None` from `collect`
/// rejects the head without consuming a page slot or lookahead, and only the last admitted head
/// advances the returned cursor. Returns [`ReceiptRangeError::MissingIndex`] when the view does
/// not keep `gate.receipt_by_time`, never falling back to a full table scan.
pub fn fold_receipt_range<T>(
    view: &dyn View,
    from: Moment,
    to: Moment,
    order: ReceiptsOrder,
    after: Option<ReceiptsCursor>,
    size: usize,
    collect: &mut dyn FnMut(&Receipt) -> Option<T>,
) -> Result<(Vec<T>, Option<ReceiptsCursor>), ReceiptRangeError> {
    fold_receipt_walk(view, &ReceiptsWalk::ByTime, from, to, order, after, size, collect)
}

/// [`fold_receipt_range`] over the index `walk` names: the same heads in the same order where every head the collect
/// keeps is one of the walk's (one actor's walk gives that actor's heads alone, in the time order).
/// [`ReceiptRangeError::MissingIndex`] when the view does not keep that index.
#[allow(clippy::too_many_arguments)]
pub fn fold_receipt_walk<T>(
    view: &dyn View,
    walk: &ReceiptsWalk,
    from: Moment,
    to: Moment,
    order: ReceiptsOrder,
    after: Option<ReceiptsCursor>,
    size: usize,
    collect: &mut dyn FnMut(&Receipt) -> Option<T>,
) -> Result<(Vec<T>, Option<ReceiptsCursor>), ReceiptRangeError> {
    let newest = order == ReceiptsOrder::Newest;
    let prefix = walk.prefix();
    let index = walk.index();
    let mut lo = [prefix.as_slice(), &from.0.to_be_bytes()].concat();
    let mut hi = match to.0.checked_add(1) {
        Some(t) => Some([prefix.as_slice(), &t.to_be_bytes()].concat()),
        // The end of the time index, or of this actor's keys.
        None => crate::core_body::past_prefix(&prefix),
    };
    if let Some(cursor) = after {
        advance(&mut lo, &mut hi, [prefix.as_slice(), &cursor.index_key()].concat(), newest);
    }
    let mut values = Vec::new();
    let mut last_cursor = None;
    let mut batch = size.saturating_add(1);
    let cap = (RECEIPTS_PAGE + 1).max(batch);
    loop {
        let rows = view
            .indexed_range(&index, &lo, hi.as_deref(), batch, newest)
            .ok_or(ReceiptRangeError::MissingIndex)?;
        let full = rows.len() == batch;
        if fold_batch(&rows, size, &mut values, &mut last_cursor, collect) {
            return Ok((values, last_cursor));
        }
        let Some((last, _)) = full.then(|| rows.last()).flatten() else {
            return Ok((values, None));
        };
        advance(&mut lo, &mut hi, last.clone(), newest);
        batch = batch.saturating_mul(2).min(cap);
    }
}

#[path = "record_filter.rs"]
mod record_filter;
pub use record_filter::{
    ReceiptMeta, ReceiptsCountedPage, ReceiptsFilterAsk, ReceiptsMetaPage, ReceiptsScopedAsk,
};

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let gone = [Loss::DataWithNoCopy];
    vec![
        // "delete, fully delete. erase, meganuke" [his, 9 Oct 2026]. Check-in's classes carry the
        // veto window with two or more Owners (`veto_window_with_two_owners`).
        CoreVerb { decl: write(DELETE, "vault.nothing", "vault.nothing", classes::VAULT_DELETE, Undo::OneWay, &[effects::END, guarded::VAULT_DELETE], &gone, powers::VAULT_DELETE), run: delete },
        CoreVerb { decl: write(ERASE, "vault.nothing", "vault.nothing", classes::ERASE, Undo::OneWay, &[effects::END, guarded::ERASE], &gone, ERASE), run: erase },
        // Handing the root on hands over ownership and changes the vault's keys; one way to own
        // and one way to open must both remain (DESIGN.md part 5: locked out).
        CoreVerb {
            decl: write(
                HAND_ROOT_ON,
                "vault.hand_root_on_args",
                "vault.nothing",
                classes::OWNERSHIP_TRANSFER,
                Undo::OneWay,
                &[effects::ROOT, guarded::OWNERSHIP_TRANSFER, guarded::KEYS_OR_RECOVERY_CHANGE],
                &[Loss::OwnerLockedOut],
                HAND_ROOT_ON,
            ),
            run: hand_root_on,
        },
        CoreVerb { decl: read(READ, "vault.nothing", "vault.vault_seen", powers::READ), run: read_vault },
        CoreVerb { decl: read(RECEIPTS, "vault.receipts_ask", "vault.receipts_page", powers::READ), run: receipts },
    ]
}

/// The end of the vault, asked. The body runs after Check-in let the act go: with two or more
/// Owners after the veto window, with one at once. The vault's own wait therefore starts and ends
/// at the act's moment; the Gate writes Schedule's due row at `VaultEnd::wait_ends` and lands it at
/// `tick` (`core_vault::end::land`).
// TRIAL[verbs-b-27]: the veto window and the Owners' objections are carried twice: by Check-in (the class's delay window, `object`, `end_objection`) and by Vault's own end row (`wait_ends`, `object`, `objections_end`, END_LIFE's Held). Built: Check-in carries them, and Vault's wait is zero; one of the two must go.
fn end(cx: &ActContext, view: &dyn View, act: EndAct) -> Result<CoreAnswer, Refusal> {
    // The ruling ERASE-WAIT: the entry of the vault's activity, in the act's own commit; it ends with the vault.
    let verb = match act { EndAct::Delete => DELETE, EndAct::Erase => ERASE };
    let batch = core_vault::end::ask(view, act, cx.at)?.and(crate::core_body::erase_entry(cx, verb, core_checkin::Erased::WholeVault, None));
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn delete(cx: &ActContext, view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    end(cx, view, EndAct::Delete)
}

fn erase(cx: &ActContext, view: &dyn View, _input: &[u8], _facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    end(cx, view, EndAct::Erase)
}

/// Hand the root on (step 3, 1.4). Signed by the root key in force, not by the acting key: `call::sign` names that
/// signer for this act kind (gate-ja-1), and signs it under the root's own rule where the root is pinned. A pinned
/// root hands over ONLY with the next root's proved pins in the same act (Vault's `PinnedRootHandedOn`): asked for
/// here with Vault's own word, before anything is signed, since Vault's fold counts a bare hand-over of a pinned
/// root for nothing. A vault rooted before pins hands over as before.
fn hand_root_on(_cx: &ActContext, _view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    needs_root(&HAND_ROOT_ON, facts)?;
    let vault = &facts.folded.vault;
    let root_is_pinned = vault.root().is_some_and(|root| vault.pins_of(&root.key).is_some());
    let payload = match super::args::<HandPinnedRootOnArgs>(&HAND_ROOT_ON, input) {
        Ok(a) => draft(core_vault::part::KIND_ROOT_HANDED_ON, &core_vault::part::PinnedRootHandedOn { handed: core_vault::part::RootHandedOn { to: a.to }, pinned: a.pinned }),
        Err(_) if root_is_pinned => {
            return Err(Refusal::new(core_vault::words::ROOT_HAND_OVER_UNPROVEN, "this vault's root is pinned: the next root comes with its own proof of the keys it pins (HandPinnedRootOnArgs), made where its key is kept"));
        }
        Err(_) => draft(core_vault::part::KIND_ROOT_HANDED_ON, &core_vault::part::RootHandedOn { to: super::args::<HandRootOnArgs>(&HAND_ROOT_ON, input)?.to }),
    };
    Ok(CoreAnswer { output: Vec::new(), batch: Batch::new(), acts: vec![payload] })
}

fn read_vault(_cx: &ActContext, _view: &dyn View, _input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let v = &facts.folded.vault;
    let seen = VaultSeen {
        vault: v.vault(),
        first: v.first(),
        rooted: facts.folded.rooted,
        rooted_by: v.rooted_by(),
        root: v.root().map(|r| r.key),
        state: v.state(),
    };
    Ok(CoreAnswer { output: output(&seen), batch: Batch::new(), acts: Vec::new() })
}

/// A receipt page has no walk at all until at least one reach has been proved.
enum ReceiptScope<'a> {
    Vault,
    Reach(ReceiptReach<'a>),
}

struct ReceiptReach<'a> {
    within: crate::core_body::WithinReach<'a>,
    facts: &'a CoreFacts<'a>,
    actor: Holder,
    holders: Vec<Holder>,
}

impl<'a> ReceiptScope<'a> {
    fn standing(
        cx: &'a ActContext,
        view: &'a dyn View,
        facts: &'a CoreFacts<'a>,
        basis: Option<core_grant::GrantId>,
    ) -> Option<Self> {
        // A nested call carries the first actor. The calling pack must also hold the
        // power: a call by an Owner through a pack is not a direct Owner read.
        let mut holders = vec![cx.actor];
        if cx.for_whom != cx.actor {
            holders.push(cx.for_whom);
        }
        if let Some(pack) = facts.called_by {
            holders.push(core_decls::grant::pack_holder(pack));
        }
        let reach = ReceiptReach {
            within: crate::core_body::within_reach(cx, view, facts, powers::VAULT_RECEIPTS),
            facts,
            actor: cx.actor,
            holders,
        };
        let grants = &facts.folded.grant;
        if reach.holds(view, &Reach::Vault, &core_scope::ParentChain::default()) {
            // Only take the unfiltered walk when the Gate's own Grant reaches the vault.
            let vault = basis
                .and_then(|id| grants.grant(&id))
                .is_some_and(|(g, _)| g.reach == Reach::Vault && !g.kind.is_proposal());
            return Some(if vault { Self::Vault } else { Self::Reach(reach) });
        }
        // The Gate tests this optional power at Vault, so a place Grant may have
        // entered on plain READ. Look for a common place without touching the record.
        let at = reach
            .holders
            .iter()
            .flat_map(|h| grants.standing_of(h))
            .filter_map(|g| match g.reach {
                Reach::At(p) if !g.kind.is_proposal() => Some(p),
                _ => None,
            });
        let any = at
            .chain(grants.role_power_places())
            .any(|p| reach.holds(view, &Reach::At(p), &receipt_chain(view, &p)));
        any.then_some(Self::Reach(reach))
    }

    fn admits(&self, view: &dyn View, place: &Place, filter: Option<&Place>) -> bool {
        if filter.is_none() && matches!(self, Self::Vault) {
            return true;
        }
        let chain = receipt_chain(view, place);
        let at = Reach::At(*place);
        if filter.is_some_and(|p| !Reach::At(*p).reaches(&at, &chain)) {
            return false;
        }
        match self {
            Self::Vault => true,
            Self::Reach(reach) => reach.holds(view, &at, &chain),
        }
    }
}

fn receipt_chain(view: &dyn View, place: &Place) -> core_scope::ParentChain {
    crate::core_body::chain_at(view, place)
        .unwrap_or_else(|_| core_scope::ParentChain::alone(*place))
}

impl ReceiptReach<'_> {
    fn holds(&self, view: &dyn View, at: &Reach, chain: &core_scope::ParentChain) -> bool {
        // WithinReach alone assumes the call place was authorized for this power.
        // Here READ can admit the call, so require a standing, non-proposal basis
        // for every holder even there, before counting upkeep or looking at lines.
        if !self.within.covers_reach(at) {
            return false;
        }
        let f = self.facts.folded;
        let core_grant::Verdict::Yes(allowed) =
            core_gate_read::judge::judge_all_with_table_max_hops_folded(
                f,
                &self.facts.tables.keys,
                &self.holders,
                &powers::VAULT_RECEIPTS,
                at,
                f.role_table(),
                chain,
                self.facts.times.authority,
            )
        else {
            return false;
        };
        let has_standing_grant = allowed
            .under
            .iter()
            .any(|u| matches!(u.basis, core_grant::Basis::Grant(_)));
        if !has_standing_grant {
            return false;
        }
        let pause = crate::core_body::pause_after_in_force(view, self.facts.tables, chain);
        allowed.under.iter().all(|u| match u.basis {
            core_grant::Basis::Owner(_) => {
                self.facts.called_by.is_some() || u.holder != self.actor
            }
            core_grant::Basis::Grant(id) => f.grant.grant(&id).is_some_and(|(g, _)| {
                !g.kind.is_proposal()
                    && core_gate_read::judge::grant_chain_not_paused_with_view(
                        f,
                        view,
                        g,
                        &pause,
                        self.facts.times.recording,
                    )
                    .is_ok()
            }),
            _ => false,
        })
    }
}

/// `vault.receipts` (q183, the trial's record): list the visible receipts by time. Given `from` and `to`
/// (both ends in) it gives the receipts whose head says a moment in that stretch, in (time, receipt) order, a page of
/// at most [`RECEIPTS_PAGE`] with the cursor of the next: each its time, act or read, the verb, the actor, the call,
/// the outer call, how it ended and its id. An act is a receipt whose commit changed a row (it has a line) or
/// appended a signed act; every other one is a read. It reads the heads that travel (an act or a read made on any
/// machine of the vault; this machine's receipts of arrivals are no call and are not listed) and gives NO content
/// of any row and no key. Without direct Owner authority or a standing receipts Grant, the caller
/// gets the same bytes as an empty stretch before any receipt is read. A plain read leaves no receipt (core-gate,
/// `call/plain_read.rs`), this one neither: a read listed here was refused, held or nested, or has a row beside
/// it. The Gate seeks the page on the whole snapshot without marking heads as served.
/// A view without that index still scans the heads it shows and sorts them here.
///
/// [`ReceiptsScopedAsk`] can narrow the caller's reach by place and request metadata alongside
/// each match. Without either selector the page has exactly the older form's bytes.
pub fn receipts(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let ask = record_filter::decode_ask(input)?;
    let size = page_size(ask.size)?;
    let by_grant = |basis| match ReceiptScope::standing(cx, view, facts, basis) {
        Some(scope) => record_filter::collect_page(view, &ask, size, &scope),
        None => ReceiptsMetaPage::empty(ask.is_counted(), ask.wants_meta()),
    };
    let page = if facts.grant_basis().is_granted() {
        let basis = facts.grant_basis();
        if basis.once_ask().is_some() {
            // A one-shot approval is not a standing Grant.
            by_grant(None)
        } else if let Some(id) = basis.grant().filter(|_| !basis.is_direct_owner()) {
            by_grant(Some(id))
        } else {
            record_filter::collect_page(view, &ask, size, &ReceiptScope::Vault)
        }
    } else {
        by_grant(None)
    };
    Ok(CoreAnswer {
        output: output(&page),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

/// The receipts one page holds: the `size` asked, cut to [`RECEIPTS_PAGE`]; none asked is a
/// whole page. A page of no receipt is no page: `0` is refused as a bad form, before the Owner is
/// looked for and before any receipt is read.
fn page_size(size: Option<usize>) -> Result<usize, Refusal> {
    if size == Some(0) {
        let why = format!("a page of {RECEIPTS} holds 1 to {RECEIPTS_PAGE} receipts, not 0");
        return Err(Refusal::new(super::words::INPUT_UNREADABLE, why));
    }
    Ok(size.unwrap_or(RECEIPTS_PAGE).min(RECEIPTS_PAGE))
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::types::Receipt;

    #[test]
    fn deleting_and_erasing_ask_the_end_of_the_vault_once() {
        let mut bed = Bed::with_owner("ann");
        let asked_at = bed.at;
        let a = bed.run(&verb("vault.erase"), person("ann"), "erase", &()).expect("the ask");
        bed.apply(a.batch);
        let e = core_vault::end::end(&bed.store.snapshot()).expect("the end row");
        assert_eq!(e.act, EndAct::Erase);
        assert_eq!(e.wait_ends.0, asked_at, "the act's moment: Check-in carried the veto window before the body ran");
        assert!(bed.run(&verb("vault.delete"), person("ann"), "delete", &()).is_err());
    }

    #[test]
    fn the_root_is_handed_on_only_in_a_rooted_vault() {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let h = ks.generate();
        let to = ks.public(&h).unwrap();
        assert_eq!(word(bed.run(&verb("vault.hand_root_on"), person("ann"), "h", &HandRootOnArgs { to })), super::super::words::NEEDS_ROOT);
        bed.folded.rooted = true;
        let a = bed.run(&verb("vault.hand_root_on"), person("ann"), "h", &HandRootOnArgs { to }).unwrap();
        assert_eq!(a.acts[0].kind, core_vault::part::KIND_ROOT_HANDED_ON);
    }

    fn stored_receipt(
        bed: &mut Bed,
        name: &str,
        at: u64,
        wrote: bool,
        under: Vec<core_base::fingerprint::Id>,
    ) -> Receipt {
        let head = receipt(name, at, under);
        store(bed, &head, wrote);
        head
    }

    fn receipt(name: &str, at: u64, under: Vec<core_base::fingerprint::Id>) -> Receipt {
        let ann = Holder::person(person("ann"));
        Receipt {
            id: ReceiptId(id(name)),
            call: CallId(id(&format!("call {name}"))),
            verb: Name::new("notes.find"),
            actor: ann,
            for_whom: ann,
            place: place(),
            at: Moment(at),
            machine: id("machine one"),
            under,
            end: ReceiptEnd::Applied,
            word: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: None,
            made_with: None,
            carried: None,
            cost: None,
            partial: false,
            versions_beside: Vec::new(),
        }
    }

    fn store(bed: &mut Bed, receipt: &Receipt, wrote: bool) {
        use core_rows::store::{Draft, RowKey};
        let key = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
        let head = Draft::in_form(key, TABLE_RECEIPT, receipt.place, receipt).unwrap();
        let mut batch = Batch::new().put(head);
        if wrote {
            let line = core_rows::store::RowKey::new(
                TABLE_RECEIPT_LINE,
                [receipt.id.0.to_stored(), id("row").to_stored()].concat(),
            );
            batch = batch.put(core_rows::store::Draft::new(
                line,
                TABLE_RECEIPT_LINE,
                receipt.place,
                vec![0],
            ));
        }
        bed.apply(batch);
    }

    #[test]
    fn the_owner_lists_the_receipts_of_a_stretch_in_time_order_and_no_one_else_does() {
        let mut bed = Bed::with_owner("ann");
        let late = stored_receipt(&mut bed, "late", 3_000, false, Vec::new());
        let early = stored_receipt(&mut bed, "early", 1_000, true, Vec::new());
        stored_receipt(&mut bed, "after", 9_000, false, Vec::new());
        let ask = ReceiptsAsk { from: Moment(500), to: Moment(5_000), after: None };
        let page: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("ann"), "r", &ask).unwrap().output).unwrap();
        let listed: Vec<(ReceiptId, Did)> = page.receipts.iter().map(|r| (r.receipt, r.did)).collect();
        assert_eq!(listed, vec![(early.id, Did::Act), (late.id, Did::Read)], "the stretch alone, in time order: an act has a line");
        assert_eq!(page.receipts[0].call, early.call);
        assert_eq!(page.next, None, "one page holds the stretch");
        let bobs: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("bob"), "r", &ask).unwrap().output).unwrap();
        assert_eq!(bobs, ReceiptsPage { receipts: Vec::new(), next: None }, "anyone else is given the page of a stretch with no receipt");
    }

    #[test]
    fn a_non_owner_gets_an_empty_page_even_with_a_grant_filter() {
        let mut bed = Bed::with_owner("ann");
        let grant = id("grant one");
        stored_receipt(&mut bed, "under grant", 1_000, false, vec![grant]);
        let ask = ReceiptsByGrantAsk { from: Moment(500), to: Moment(5_000), after: None, under: Some(grant) };
        let owners: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("ann"), "r", &ask).unwrap().output).unwrap();
        assert_eq!(owners.receipts.len(), 1, "the Owner sees the receipt under that Grant");
        let bobs: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("bob"), "r", &ask).unwrap().output).unwrap();
        assert_eq!(bobs, ReceiptsPage { receipts: Vec::new(), next: None }, "a non-owner naming a Grant learns no receipt");
    }

    #[test]
    fn receipt_reach_intersects_actor_and_beneficiary_before_counting_or_listing() {
        use core_decls::grant::GrantBasis;
        use core_people::PersonKind;
        use core_rows::act::{Cost, MadeWith};
        use core_rows::scope::Axis;
        let [owner, reader, bob, agent, vault_reader] =
            ["ann", "reader", "bob", "agent", "vault_reader"].map(person);
        let mut bed = Bed::with_owner("ann");
        bed.folded.people.admit(bob, PersonKind::Human);
        for who in [reader, agent, vault_reader] {
            bed.folded.people.admit(who, PersonKind::Agent);
        }
        let home = place();
        let away = Place::whole_world(id("other"));
        let child = Place {
            facet: Axis::One(id("room")),
            ..home
        };
        let mut grant = |who, reach, label| {
            let give = core_grant::fold::Give::new(
                Holder::person(who),
                None,
                [powers::VAULT_RECEIPTS].into(),
                reach,
                core_grant::GrantKind::Ordinary,
            );
            bed.give_as(owner, label, &give);
            bed.folded.grant.standing_of(&give.holder)[0].id
        };
        let local = grant(reader, Reach::At(home), "local");
        let global = grant(vault_reader, Reach::Vault, "global");
        let mut run = receipt("run", 10, vec![local.0]);
        run.end = ReceiptEnd::Refused;
        run.word = Some(Name::new("notes.refused"));
        run.made_with = Some(MadeWith {
            model: "test/model@1".into(),
            answered: None,
            kit: None,
        });
        run.cost = Some(Cost::actual(Name::new("unit"), 7));
        let other = Receipt {
            place: away,
            ..receipt("other", 20, vec![local.0])
        };
        let tick = Receipt {
            place: away,
            verb: Name::new("gate.tick"),
            ..receipt("tick", 30, vec![local.0])
        };
        let room = Receipt {
            place: child,
            ..receipt("room", 40, vec![local.0])
        };
        for head in [&run, &other, &tick, &room] {
            store(&mut bed, head, false);
        }

        let ask = ReceiptsScopedAsk {
            include_meta: Some(true),
            ..ReceiptsFilterAsk::from(ReceiptsAsk {
                from: Moment(0),
                to: Moment(50),
                after: None,
            })
            .into()
        };
        let read = |actor, target, basis, query: &ReceiptsScopedAsk| -> ReceiptsMetaPage {
            let mut cx = bed.cx(actor, "list");
            cx.for_whom = Holder::person(target);
            let facts = CoreFacts {
                grant_basis: basis,
                ..bed.facts()
            };
            let answer =
                (verb(RECEIPTS.as_str()).run)(&cx, &bed.store.snapshot(), &frame(query), &facts)
                    .unwrap();
            assert!(answer.acts.is_empty() && answer.batch.is_empty());
            postcard::from_bytes(&answer.output).unwrap()
        };
        let empty = ReceiptsMetaPage {
            receipts: vec![],
            next: None,
            upkeep: Some(0),
            meta: Some(vec![]),
        };
        let ids =
            |page: &ReceiptsMetaPage| page.receipts.iter().map(|r| r.receipt).collect::<Vec<_>>();
        let outside = ReceiptsScopedAsk {
            place: Some(away),
            ..ask.clone()
        };
        let basis = bed.grant_basis(owner);
        let everyone = read(owner, owner, basis.clone(), &ask);
        assert_eq!(ids(&everyone), [run.id, other.id, room.id]);
        assert_eq!(everyone.upkeep, Some(1));
        let owners = read(owner, owner, basis, &outside);
        assert_eq!(ids(&owners), [other.id]);
        assert_eq!(owners.upkeep, Some(1));
        assert_eq!(owners.meta.unwrap()[0].place, away);

        for basis in [
            GrantBasis::None,
            GrantBasis::Explicit {
                grant: global,
                giver: Some(owner),
            },
        ] {
            assert_eq!(read(vault_reader, owner, basis, &ask), everyone);
        }
        for basis in [GrantBasis::None, GrantBasis::Once { ask: id("once") }] {
            assert_eq!(read(owner, owner, basis, &ask), empty);
        }
        assert_eq!(read(agent, owner, GrantBasis::None, &ask), empty);
        let here = read(reader, owner, GrantBasis::None, &ask);
        assert_eq!(ids(&here), [run.id, room.id]);
        assert_eq!(here.receipts[0].verb, run.verb);
        assert_eq!(here.receipts[0].end, ReceiptEnd::Refused);
        assert_eq!(here.upkeep, Some(0));
        let meta = here.meta.as_ref().unwrap();
        assert_eq!(meta.len(), 2);
        assert_eq!(meta[0].place, home);
        assert_eq!(meta[0].word, run.word);
        assert_eq!(meta[0].made_with, run.made_with);
        assert_eq!(meta[0].cost, run.cost);
        assert_eq!(meta[1].place, child);

        for under in [None, Some(local.0)] {
            let local_ask = ReceiptsScopedAsk {
                under,
                ..ask.clone()
            };
            assert_eq!(read(reader, reader, GrantBasis::None, &local_ask), here);
            for (actor, target) in [(bob, bob), (reader, bob)] {
                assert_eq!(read(actor, target, GrantBasis::None, &local_ask), empty);
            }
            let other_world = ReceiptsScopedAsk {
                under,
                ..outside.clone()
            };
            for target in [reader, owner] {
                assert_eq!(read(reader, target, GrantBasis::None, &other_world), empty);
            }
            let inside = ReceiptsScopedAsk {
                place: Some(child),
                include_meta: Some(false),
                ..local_ask
            };
            let narrow = read(reader, reader, GrantBasis::None, &inside);
            assert_eq!(narrow.receipts, [here.receipts[1].clone()]);
            assert_eq!(narrow.meta, None);
        }
    }

    fn indexed_receipts() -> (Bed, core_store::Snapshot, core_decls::grant::GrantId) {
        use core_rows::store::RowIndex;
        let mut bed = Bed::with_owner("ann");
        bed.folded
            .people
            .admit(person("bob"), core_people::PersonKind::Human);
        let grant = bed.grant_basis(person("ann")).grant().unwrap();
        bed.handle.keep_index(RowIndex {
            name: RECEIPT_BY_TIME,
            table: TABLE_RECEIPT,
            keys: |row| {
                let r = row.read_in_form::<Receipt>().unwrap();
                let cursor = ReceiptsCursor {
                    at: r.at,
                    receipt: r.id,
                };
                [cursor.index_key()].into()
            },
        });
        let empty = bed.store.snapshot();
        let machine = Holder::machine(bed.machine);
        for n in 0..8 {
            let mut tick = receipt(&format!("tick-{n}"), 100 + n, vec![]);
            tick.verb = Name::new("gate.tick");
            tick.actor = machine;
            tick.for_whom = machine;
            store(&mut bed, &tick, false);
            let under = if n % 2 == 0 { vec![grant.0] } else { vec![] };
            let mut act = receipt(&format!("receipt-{}", 200 + n), 200 + n, under);
            act.verb = Name::new("notes.create");
            store(&mut bed, &act, true);
        }
        let mut read = receipt("read", 220, vec![]);
        read.verb = Name::new("notes.read");
        store(&mut bed, &read, false);
        bed.at = 300;
        (bed, empty, grant)
    }

    #[test]
    fn owner_standing_is_checked_before_any_index_or_line_lookup_with_no_leak() {
        use crate::core_body::part_a::testing::direct_basis;
        use core_pack_api::ActInput;
        use core_store::{Snapshot, thread_rows_read};
        use proofs_harness::proptest::arbitrary::any;
        use proofs_host::openings::plain;

        let (bed, empty, grant) = indexed_receipts();
        let owner = Holder::person(person("ann"));
        let others = [
            Holder::person(person("bob")),
            Holder::machine(bed.machine),
            Holder::pack(id("pack")),
        ];
        let full = bed.store.snapshot();
        let run = verb(RECEIPTS.as_str()).run;
        let call = |actor: Holder, view: &Snapshot, input: ActInput| {
            let mut cx = bed.cx(person("ann"), "list");
            cx.actor = actor;
            cx.for_whom = actor;
            cx.scope = core_rows::scope::ScopeValue::nothing(actor.id, cx.at);
            let facts = CoreFacts {
                grant_basis: direct_basis(&bed.folded, &actor),
                ..bed.facts()
            };
            run(&cx, view, &input.encode(), &facts)
        };
        let answer = |actor, view: &Snapshot, ask: &ReceiptsFilterAsk| {
            call(actor, view, plain(ask)).unwrap().output
        };
        let before = thread_rows_read();
        let legacy = ReceiptsAsk {
            from: Moment(100),
            to: Moment(210),
            after: None,
        };
        let under = ReceiptsByGrantAsk {
            from: legacy.from,
            to: legacy.to,
            after: None,
            under: Some(grant.0),
        };
        let newest = ReceiptsRecordAsk {
            from: legacy.from,
            to: legacy.to,
            after: None,
            under: under.under,
            order: ReceiptsOrder::Newest,
            size: Some(3),
        };
        for (frame, times) in [
            (
                plain(&legacy),
                (100..108).chain(200..208).collect::<Vec<_>>(),
            ),
            (plain(&under), vec![200, 202, 204, 206]),
            (plain(&newest), vec![206, 204, 202]),
        ] {
            let bytes = call(owner, &full, frame).unwrap().output;
            let page: ReceiptsCountedPage = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(page.upkeep, None);
            assert_eq!(
                page.receipts.iter().map(|r| r.at.0).collect::<Vec<_>>(),
                times
            );
            assert_eq!(
                bytes,
                postcard::to_allocvec(&(page.receipts, page.next)).unwrap()
            );
        }
        assert!(thread_rows_read() > before);
        let mut malformed = plain(&newest);
        malformed.args.push(0x99);
        let error = call(owner, &full, malformed).unwrap_err();
        assert_eq!(error.word, super::super::words::INPUT_UNREADABLE);

        let all = ReceiptsFilterAsk::from(ReceiptsAsk {
            from: Moment(0),
            to: Moment(1000),
            after: None,
        });
        let counted = ReceiptsFilterAsk {
            acts_only: Some(false),
            ..all.clone()
        };
        let filtered = ReceiptsFilterAsk {
            under: Some(grant.0),
            ..all.clone()
        };
        let page =
            |ask| postcard::from_bytes::<ReceiptsCountedPage>(&answer(owner, &full, ask)).unwrap();
        assert_eq!(page(&counted).receipts.len(), 9);
        assert_eq!(page(&counted).upkeep, Some(8));
        assert_eq!(page(&filtered).receipts.len(), 4);

        let check = |ask: &ReceiptsFilterAsk| -> Result<(), String> {
            let expected = answer(owner, &empty, ask);
            let page: ReceiptsCountedPage = postcard::from_bytes(&expected).unwrap();
            if !page.receipts.is_empty()
                || page.next.is_some()
                || page.upkeep != ask.is_counted().then_some(0)
            {
                return Err(format!("nonempty owner's page on empty store {ask:?}"));
            }
            for actor in others {
                let before = thread_rows_read();
                let actual = answer(actor, &full, ask);
                if thread_rows_read() != before {
                    return Err(format!("receipt rows read for {actor:?} {ask:?}"));
                }
                if actual != expected {
                    return Err(format!("receipt bytes disclosed for {actor:?} {ask:?}"));
                }
            }
            Ok(())
        };
        for ask in [
            all.clone(),
            filtered,
            ReceiptsFilterAsk {
                after: Some(ReceiptsCursor {
                    at: Moment(201),
                    receipt: ReceiptId(id("receipt-201")),
                }),
                ..all.clone()
            },
            ReceiptsFilterAsk {
                acts_only: Some(true),
                size: Some(2),
                ..all.clone()
            },
            ReceiptsFilterAsk {
                order: ReceiptsOrder::Newest,
                size: Some(2),
                ..counted
            },
            ReceiptsFilterAsk {
                actor: Some(owner),
                non_applied: Some(true),
                ..all.clone()
            },
        ] {
            check(&ask).unwrap();
        }

        let filters = (
            0..=220u64,
            0..=220u64,
            1..=20usize,
            any::<Option<bool>>(),
            any::<Option<bool>>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        );
        proofs_harness::hold(
            "receipt filters disclose neither rows nor reads",
            filters,
            |(a, b, size, acts_only, non_applied, mine, under, newest)| {
                check(&ReceiptsFilterAsk {
                    from: Moment(a.min(b)),
                    to: Moment(a.max(b)),
                    after: None,
                    order: if newest {
                        ReceiptsOrder::Newest
                    } else {
                        ReceiptsOrder::Oldest
                    },
                    size: Some(size),
                    acts_only,
                    non_applied,
                    actor: mine.then_some(owner),
                    under: under.then_some(grant.0),
                })
            },
        )
        .unwrap();
    }

    #[test]
    fn a_page_holds_at_most_five_hundred_and_the_cursor_gives_the_rest() {
        let mut bed = Bed::with_owner("ann");
        for n in 0..RECEIPTS_PAGE + 2 {
            stored_receipt(&mut bed, &format!("r{n}"), 1_000 + n as u64, false, Vec::new());
        }
        let mut ask = ReceiptsAsk { from: Moment(0), to: Moment(u64::MAX), after: None };
        let first: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("ann"), "r", &ask).unwrap().output).unwrap();
        assert_eq!(first.receipts.len(), RECEIPTS_PAGE);
        ask.after = first.next;
        let rest: ReceiptsPage = postcard::from_bytes(&bed.run(&verb("vault.receipts"), person("ann"), "r", &ask).unwrap().output).unwrap();
        assert_eq!(rest.receipts.len(), 2);
        assert_eq!(rest.next, None);
        assert!(first.receipts.last().unwrap().at < rest.receipts[0].at);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("vault.nothing"));
    // A pinned root (every vault rooted since signature format 2) hands on only with the next root's proof; the bare
    // `HandRootOnArgs` is read for a vault rooted before pins.
    w.form::<HandPinnedRootOnArgs>(Name::new("vault.hand_root_on_args"));
    w.form::<VaultSeen>(Name::new("vault.vault_seen"));
    w.form::<ReceiptsScopedAsk>(Name::new("vault.receipts_ask"));
    w.form::<ReceiptsMetaPage>(Name::new("vault.receipts_page"));
}
