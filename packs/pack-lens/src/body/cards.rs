//! A card and its states: `lens.card.emit`, `.patch`, `.respond`, `.archive`, `.read`.
//!
//! A card is rows of `lens.card`: every change is a NEW row, so the changes of two machines meet as a set and the
//! card's state is worked out from the rows that stand, in the order of their moments. Every row names its turn as
//! its source: its readers are the turn's readers, and it goes when the turn is erased.

use super::render::{lower, tree_refused};
use super::{CachedCardRead, LensBody, done, etag_matches, limits_digest, no_such, writer};
use crate::forms::{CardArgs, CardEmitArgs, CardPatchArgs, CardPhase, CardRead, CardReadArgs, CardRespondArgs, CardState};
use crate::wire::bounds::{LensLimits, within};
use crate::wire::generated_ui::{
    GeneratedUiRender, GeneratedUiSegment, GeneratedUiStatePatch, GeneratedUiStateSnapshot,
    GeneratedUiStream, GeneratedUiStreamOutcome, LensElementRef, apply_generated_ui_state_patch,
    validate_generated_ui_state_bindings,
};
use crate::wire::validate::validate_lens_token;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{BlobHash, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One change of a card, as its row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum CardChange {
    /// One part: the JSON line of a segment of the wire; `last` on the part that makes the card whole.
    Part { segment: String, last: bool },
    /// Operations on the card's `$state`: the JSON text of a list of the wire's state patches.
    Patch { patch: String },
    /// A response AS ITS CALLER SAID IT: the act of the verb call it stands for (nothing checks it: request LENS-N7)
    /// and the fingerprint of the tree the clicker saw. Who said it is the writer of the row.
    Response { receipt: Id, saw: Id },
    Archive,
}

/// The stored form of a row of `lens.card`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CardRow {
    change: CardChange,
    /// The count of the card's other rows that the act read before it wrote this one: the order its write was
    /// accepted in. Two machines' rows of one count are read by their moment, then by their key.
    #[serde(default, skip_serializing_if = "is_nought")]
    read: u32,
}

fn is_nought(count: &u32) -> bool {
    *count == 0
}

/// One change of a card as its row gives it: who wrote the row (the writer the Gate proved for its act), and where
/// the row stands in the card's order.
#[derive(Clone, Debug)]
struct Stored {
    change: CardChange,
    who: Id,
    read: u32,
    when: u64,
    key: Vec<u8>,
}

/// A card's rows in the order their writes were accepted: by the count each write read, then by the moment, then by
/// the key. Two parts of one millisecond, and a part written after the clock stepped back, are read as they were
/// emitted; the same rows give the same order on every machine.
fn in_order(mut rows: Vec<Stored>) -> Vec<Stored> {
    rows.sort_by(|a, b| (a.read, a.when, &a.key).cmp(&(b.read, b.when, &b.key)));
    rows
}

/// The keys of a card's rows begin with their turn's key, then `/card/<the turn's table>/<card>/`: they go with
/// the turn, and two turns of two tables that share a key's bytes do not share a card.
fn card_prefix(turn: &RowKey, card: &str) -> Vec<u8> {
    [turn.key.as_slice(), b"/card/", turn.table.as_str().as_bytes(), b"/", card.as_bytes(), b"/"].concat()
}

impl CardChange {
    /// The bytes of content the change holds: what a later read of the card replays.
    fn bytes(&self) -> usize {
        match self {
            CardChange::Part { segment, .. } => segment.len(),
            CardChange::Patch { patch } => patch.len(),
            CardChange::Response { .. } | CardChange::Archive => 0,
        }
    }
}

#[cfg(test)]
const CARD_CEILING_ROWS: usize = 4_096;
#[cfg(test)]
const CARD_CEILING_BYTES: usize = 64 * 1024 * 1024;

/// An archive remains possible at the ceiling. Never charge its marker as content on replay.
fn under_the_card_ceiling(
    changes: &[Stored],
    more: Option<&CardChange>,
    limits: LensLimits,
) -> Result<(), Refusal> {
    let content = changes
        .iter()
        .map(|s| &s.change)
        .chain(more)
        .filter(|c| !matches!(c, CardChange::Archive));
    let (rows, bytes) = content.fold((0, 0usize), |(n, total), c| {
        (n + 1, total.saturating_add(c.bytes()))
    });
    limits.card(rows, bytes)
}

/// A card is ended by its emitter alone: an archive row of anyone else (written before this rule, or by another
/// machine's build) ends nothing, as a part of anyone else takes no slot.
fn archived_by(changes: &[Stored], card_emitter: Option<Id>) -> bool {
    changes
        .iter()
        .any(|stored| stored.change == CardChange::Archive && Some(stored.who) == card_emitter)
}

#[cfg(test)]
fn phase_of(changes: &[Stored], whole: bool) -> CardPhase {
    phase_of_by(changes, whole, emitter(changes))
}

/// The state the rows that stand give: an archive wins, then a response, then a whole card. Whether the card is
/// WHOLE is the stream's to say (its parts, read in order), never a caller's flag.
fn phase_of_by(changes: &[Stored], whole: bool, card_emitter: Option<Id>) -> CardPhase {
    if archived_by(changes, card_emitter) {
        CardPhase::Archived
    } else if changes.iter().any(|stored| matches!(stored.change, CardChange::Response { .. })) {
        CardPhase::Responded
    } else if whole {
        CardPhase::Active
    } else {
        CardPhase::Generating
    }
}

/// Who a card's parts are taken from: the writer of its first `card_start`, as the Gate proved them for that row.
/// None while no `card_start` stands.
fn emitter(changes: &[Stored]) -> Option<Id> {
    let is_start = |segment: &str| {
        (segment.contains("\"card_start\"") || segment.contains("\\u"))
            && matches!(
                serde_json::from_str(segment),
                Ok(GeneratedUiSegment::CardStart(_))
            )
    };
    changes.iter().find(|stored| matches!(&stored.change, CardChange::Part { segment, .. } if is_start(segment))).map(|stored| stored.who)
}

fn not_the_emitter(why: &str) -> Refusal {
    Refusal::new(words::NOT_THE_EMITTER, why)
}

/// The stream of a card's stored parts, in their order. A part by anyone but the card's emitter is left out: no
/// other holder of the verb takes a slot of the card, replaces it or patches its tree. A part the stream refuses
/// is left out too, as a patch that no longer fits is: two machines' rows meet as a set, and no row makes a card
/// unreadable. A refused push leaves the stream as it was.
fn stream_of_by(
    changes: &[Stored],
    limits: LensLimits,
    card_emitter: Option<Id>,
) -> Result<GeneratedUiStream, Refusal> {
    under_the_card_ceiling(changes, None, limits)?;
    let mut stream = GeneratedUiStream::with_limits(limits);
    for stored in changes {
        if let CardChange::Part { segment, .. } = &stored.change
            && Some(stored.who) == card_emitter
        {
            if let Err(why) = stream.push_json(segment) {
                // A policy change must be visible, not silently turn a stored card into a different one.
                if why.to_string().contains("lens.") {
                    return Err(Refusal::new(words::OVER_BOUND, why.to_string()));
                }
            }
        }
    }
    Ok(stream)
}

fn hash_card_changes(changes: &[Stored]) -> BlobHash {
    let mut buf = Vec::with_capacity(changes.len() * 64);
    for s in changes {
        buf.extend_from_slice(&s.who.to_stored());
        buf.extend_from_slice(&s.read.to_le_bytes());
        buf.extend_from_slice(&s.when.to_le_bytes());
        buf.extend_from_slice(&(s.key.len() as u32).to_le_bytes());
        buf.extend_from_slice(&s.key);
        match &s.change {
            CardChange::Part { segment, last } => {
                buf.push(0);
                buf.push(u8::from(*last));
                buf.extend_from_slice(&(segment.len() as u32).to_le_bytes());
                buf.extend_from_slice(segment.as_bytes());
            }
            CardChange::Patch { patch } => {
                buf.push(1);
                buf.extend_from_slice(&(patch.len() as u32).to_le_bytes());
                buf.extend_from_slice(patch.as_bytes());
            }
            CardChange::Response { receipt, saw } => {
                buf.push(2);
                buf.extend_from_slice(&receipt.to_stored());
                buf.extend_from_slice(&saw.to_stored());
            }
            CardChange::Archive => buf.push(3),
        }
    }
    BlobHash::of(&buf)
}

fn card_cache_key(
    changes_digest: BlobHash,
    surface_hash: BlobHash,
    limits: &LensLimits,
    theme_digest: BlobHash,
) -> BlobHash {
    let lim = limits_digest(limits);
    let mut buf = [0u8; 128];
    buf[..32].copy_from_slice(&changes_digest.0);
    buf[32..64].copy_from_slice(&surface_hash.0);
    buf[64..96].copy_from_slice(&lim.0);
    buf[96..128].copy_from_slice(&theme_digest.0);
    BlobHash::of(&buf)
}

fn card_etag(
    phase: CardPhase,
    fingerprint: Option<Id>,
    lowered: u32,
    render_bytes: &[u8],
) -> String {
    let mut buf = [0u8; 71];
    buf[0] = match phase {
        CardPhase::Generating => 0,
        CardPhase::Active => 1,
        CardPhase::Responded => 2,
        CardPhase::Archived => 3,
    };
    if let Some(fp) = fingerprint {
        buf[1] = 1;
        buf[2..35].copy_from_slice(&fp.to_stored());
    }
    buf[35..39].copy_from_slice(&lowered.to_le_bytes());
    buf[39..71].copy_from_slice(&BlobHash::of(render_bytes).0);
    format!("\"{}\"", BlobHash::of(&buf).to_hex())
}

impl CachedCardRead {
    fn answer(self: Arc<Self>, header: Option<&str>) -> Result<Answer, Refusal> {
        let unchanged = etag_matches(header, &self.etag);
        let read = CardRead {
            phase: self.phase,
            fingerprint: self.fingerprint,
            lowered: self.lowered,
            not_modified: unchanged.then_some(true),
            etag: Some(self.etag.clone()),
            render: if unchanged { String::new() } else { Arc::unwrap_or_clone(self).render },
        };
        done(&read, Default::default()).map(|answer| super::render::ending_lowered(answer, read.lowered))
    }
}

impl LensBody {
    fn card_changes(&self, cx: &ActContext, view: &dyn View, turn: &RowKey, card: &str) -> Vec<Stored> {
        let rows = view.scan(&kinds::TABLE_CARD, &card_prefix(turn, card));
        in_order(rows.into_iter().filter_map(|(key, row)| {
            if row.kind != kinds::CARD || !row.place.is_inside(&cx.place) {
                return None;
            }
            let form: CardRow = row.read_in_form().ok()?;
            Some(Stored {
                change: form.change,
                who: row.stamp.who,
                read: form.read,
                when: row.stamp.when.0,
                key,
            })
        }).collect())
    }

    /// One more row of a card, from this act, beside the `changes` its caller read: the batch, and the state the
    /// card has with it. `whole`: whether the card's stream is whole with this row.
    fn card_change(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, card: &str, mut changes: Vec<Stored>, whole: bool, change: CardChange) -> Result<Answer, Refusal> {
        let author = writer(cx, core);
        let mut key = card_prefix(turn, card);
        if matches!(change, CardChange::Response { .. }) {
            // A writer has one response slot, so retries cannot exhaust the card.
            key.extend_from_slice(b"response/");
            key.extend_from_slice(&author.writer.id.to_stored());
        } else {
            key.extend_from_slice(&cx.act.to_stored());
        }
        if matches!(change, CardChange::Part { .. }) && changes.iter().any(|row| row.key == key) {
            return Err(tree_refused("this act already wrote a part of the card"));
        }
        changes.retain(|stored| stored.key != key);
        let card_emitter = emitter(&changes);
        if change != CardChange::Archive {
            if archived_by(&changes, card_emitter) {
                return Err(no_such("open card"));
            }
            under_the_card_ceiling(&changes, Some(&change), self.bounds(cx))?;
        }
        let form = CardRow {
            change,
            read: u32::try_from(changes.len())
                .ok()
                .filter(|&n| n < u32::MAX)
                .ok_or_else(|| tree_refused("card row count does not fit u32"))?,
        };
        let draft = Draft::in_form(
            RowKey::new(kinds::TABLE_CARD, key.clone()),
            kinds::CARD,
            cx.place,
            &form,
        )
        .map_err(|_| tree_refused("the card's row does not encode"))?;
        let batch = core.memory().put_table_row(
            view,
            self.kind(&kinds::CARD),
            &author,
            draft,
            std::slice::from_ref(turn),
        )?;
        changes.push(Stored {
            change: form.change,
            who: author.writer.id,
            read: form.read,
            when: cx.at.0,
            key,
        });
        let final_emitter = card_emitter.or_else(|| emitter(&changes));
        done(
            &CardState {
                phase: phase_of_by(&changes, whole, final_emitter),
                rows: changes.len() as u32,
            },
            batch,
        )
    }

    fn within_bounds<T: Serialize>(limits: LensLimits, value: &T) -> Result<(), Refusal> {
        limits.check(value)
            .map_err(|why| Refusal::new(words::OVER_BOUND, why.to_string()))
    }

    pub(super) fn card_emit(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: CardEmitArgs,
    ) -> Result<Answer, Refusal> {
        let limits = self.bounds(cx);
        within(
            keys::FILE_BYTES_MAX,
            limits.file_bytes_max,
            args.segment.len(),
        )?;
        // Read the original header before JSON object normalization can hide
        // duplicate sequence fields, even when we must reframe a long literal.
        crate::wire::generated_ui::check_segment_header(&args.segment).map_err(tree_refused)?;
        let mut json: serde_json::Value =
            serde_json::from_str(&args.segment).map_err(tree_refused)?;
        if self.refuses_addresses(cx) {
            crate::file::address_in_leaf(&json)?;
        }
        // A long literal is kept whole, framed at the bound in force; the row keeps the segment as it was framed.
        crate::file::reframe_literals(&mut json, limits.text_max)?;
        let framed = json.to_string();
        let segment: GeneratedUiSegment = serde_json::from_value(json).map_err(tree_refused)?;
        Self::within_bounds(limits, &segment)?;
        let card = segment.card_id().as_str();
        validate_lens_token("the id of a card", card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, card);
        let card_emitter = emitter(&changes);
        if archived_by(&changes, card_emitter) {
            return Err(no_such("open card"));
        }
        if card_emitter.is_some_and(|emitter| emitter != writer(cx, core).writer.id) {
            return Err(not_the_emitter("a part of a card is taken only from the writer of the card's first card_start"));
        }
        // Validate against the whole stream before writing. Exact numbered retries are read-only.
        let mut stream = stream_of_by(&changes, limits, card_emitter)?;
        let before = stream.next_sequence();
        stream.push_json(&framed).map_err(tree_refused)?;
        let duplicate = before.is_some() && before == stream.next_sequence();
        let whole = stream.into_render().is_ok();
        if duplicate {
            let state = CardState {
                phase: phase_of_by(&changes, whole, card_emitter),
                rows: changes.len() as u32,
            };
            return done(&state, Default::default());
        }
        self.card_change(
            cx,
            view,
            core,
            &args.turn,
            card,
            changes,
            whole,
            CardChange::Part {
                segment: framed,
                last: args.last,
            },
        )
    }

    pub(super) fn card_patch(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: CardPatchArgs,
    ) -> Result<Answer, Refusal> {
        let limits = self.bounds(cx);
        within(
            keys::FILE_BYTES_MAX,
            limits.file_bytes_max,
            args.patch.len(),
        )?;
        let json: serde_json::Value = serde_json::from_str(&args.patch).map_err(tree_refused)?;
        if self.refuses_addresses(cx) {
            crate::file::address_in_leaf(&json)?;
        }
        let patch: Vec<GeneratedUiStatePatch> =
            serde_json::from_value(json).map_err(tree_refused)?;
        within(
            keys::PATCH_OPS_MAX,
            limits.patch_ops_max,
            patch.len(),
        )?;
        Self::within_bounds(limits, &patch)?;
        // A patch is typed against the card's own `$state` schema and bound controls.
        validate_lens_token("the id of a card", &args.card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let card_emitter = emitter(&changes);
        let (Drawn::Whole(render), initial_state) =
            draw_by(&changes, limits, card_emitter)?
        else {
            return Err(no_such("whole card"));
        };
        let initial_state = initial_state.as_ref().unwrap_or(&render.state);
        let candidate = apply_generated_ui_state_patch(initial_state, &render.state, &patch)
            .map_err(tree_refused)?;
        let elements = LensElementRef::collect_flat(&render.nodes);
        validate_generated_ui_state_bindings(&elements, &candidate).map_err(tree_refused)?;
        self.card_change(
            cx,
            view,
            core,
            &args.turn,
            &args.card,
            changes,
            true,
            CardChange::Patch { patch: args.patch },
        )
    }

    pub(super) fn card_respond(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardRespondArgs) -> Result<Answer, Refusal> {
        // The pack cannot verify a caller's receipt (LENS-N7). Recording one
        // response must leave the card open to other holders.
        validate_lens_token("the id of a card", &args.card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let card_emitter = emitter(&changes);
        let Drawn::Whole(render) = draw_by(&changes, self.bounds(cx), card_emitter)?.0 else {
            return Err(no_such("whole card"));
        };
        if archived_by(&changes, card_emitter) {
            return Err(no_such("open card"));
        }
        if card_fingerprint(&render) != args.saw {
            return Err(Refusal::new(words::STALE_REF, "the card is not the tree this response saw"));
        }
        self.card_change(cx, view, core, &args.turn, &args.card, changes, true, CardChange::Response { receipt: args.receipt, saw: args.saw })
    }

    pub(super) fn card_archive(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardArgs) -> Result<Answer, Refusal> {
        validate_lens_token("the id of a card", &args.card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        if changes.is_empty() {
            return Err(no_such("card"));
        }
        // Only the emitter can archive. Owners can still erase the enclosing turn.
        if emitter(&changes) != Some(writer(cx, core).writer.id) {
            return Err(not_the_emitter("a card is archived only by the writer of its first card_start"));
        }
        self.card_change(cx, view, core, &args.turn, &args.card, changes, false, CardChange::Archive)
    }

    pub(super) fn card_read(&self, cx: &ActContext, view: &dyn View, _core: &dyn CoreCalls, args: CardReadArgs) -> Result<Answer, Refusal> {
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        if changes.is_empty() {
            return Err(no_such("card"));
        }
        let limits = self.bounds(cx);
        let surface = self.surface_of(cx, &args.surface)?;
        // A partial stream needs no theme. Only a whole card propagates a
        // theme resolution failure, even if no cache entry can be read.
        let theme = self.resolve_theme_cached(&cx.settings, cx.at, None).map(|theme| {
            let key = card_cache_key(
                hash_card_changes(&changes),
                BlobHash::of(args.surface.as_bytes()),
                &limits,
                theme.digest,
            );
            (key, theme)
        });
        let header = args.if_none_match.as_deref();
        if let Ok((key, _)) = &theme && let Some(hit) = self.card_cache.get(key) {
            return hit.answer(header);
        }
        let card_emitter = emitter(&changes);
        let card = draw_by(&changes, limits, card_emitter)?.0;
        let phase = phase_of_by(&changes, matches!(card, Drawn::Whole(_)), card_emitter);
        let (render, fingerprint, lowered, cache_key) = match card {
            Drawn::Whole(mut render) => {
                Self::within_bounds(limits, &render)?;
                let fingerprint = card_fingerprint(&render);
                let lowered = lower(&mut render, &surface);
                let executable = self.execution_profiles(cx, &mut render);
                // Stored cards are shared, even when read by their writer.
                let (key, theme) = theme?;
                let json = render.to_themed_json(&theme.public, None).map_err(tree_refused)?;
                (json, Some(fingerprint), lowered, (!executable).then_some(key))
            }
            Drawn::Partial(text) => (text, None, 0, None),
        };
        let etag = card_etag(phase, fingerprint, lowered, render.as_bytes());
        let read = CachedCardRead { phase, render, fingerprint, lowered, etag };
        let result = match cache_key {
            Some(key) => self.card_cache.insert(key, read),
            None => Arc::new(read),
        };
        result.answer(header)
    }
}

/// The fingerprint of a whole card's tree, before it is lowered for any surface: its elements and its declared
/// actions, without its `$state`. A response names it as what its clicker saw.
fn card_fingerprint(render: &GeneratedUiRender) -> Id {
    let tree = serde_json::to_vec(&(&render.nodes, &render.actions)).expect("a card's tree is plain data");
    Id::of(crate::PURPOSE_FINGERPRINT, &[b"card", &tree])
}

/// A card as its rows give it.
enum Drawn {
    /// Every part arrived: the flat render, with every patch that stands applied in order.
    Whole(Box<GeneratedUiRender>),
    /// Not whole yet: the JSON text of what its parts hold so far.
    Partial(String),
}

/// Puts a card together from its changes: the parts through the wire's stream reader, then the patches.
/// Returns the drawn card alongside its initial `$state` schema when any patch row was seen.
fn draw_by(
    changes: &[Stored],
    limits: LensLimits,
    card_emitter: Option<Id>,
) -> Result<(Drawn, Option<GeneratedUiStateSnapshot>), Refusal> {
    Ok(match stream_of_by(changes, limits, card_emitter)?.into_outcome() {
        GeneratedUiStreamOutcome::Render(mut render) => {
            let mut initial_state = None;
            let mut elements = None;
            for stored in changes {
                let CardChange::Patch { patch } = &stored.change else { continue };
                let patch: Vec<GeneratedUiStatePatch> = serde_json::from_str(patch).map_err(tree_refused)?;
                within(keys::PATCH_OPS_MAX, limits.patch_ops_max, patch.len())?;
                let schema = initial_state.get_or_insert_with(|| render.state.clone());
                // Rows from different machines may no longer fit the same state or controls.
                let Ok(state) = apply_generated_ui_state_patch(schema, &render.state, &patch) else { continue };
                let elements = elements.get_or_insert_with(|| LensElementRef::collect_flat(&render.nodes));
                if validate_generated_ui_state_bindings(elements, &state).is_ok() {
                    render.state = state;
                }
            }
            (Drawn::Whole(render), initial_state)
        }
        GeneratedUiStreamOutcome::Partial(tree) => {
            (Drawn::Partial(serde_json::to_string(&tree).map_err(tree_refused)?), None)
        }
        GeneratedUiStreamOutcome::Fallback(fallback) => (
            Drawn::Partial(
                serde_json::to_string(fallback.fallback_text.as_str()).map_err(tree_refused)?,
            ),
            None,
        ),
        GeneratedUiStreamOutcome::Text(text) => {
            (Drawn::Partial(serde_json::to_string(&text).map_err(tree_refused)?), None)
        }
    })
}

/// Puts a card together from its changes: the parts through the wire's stream reader, then the patches.
#[cfg(test)]
fn drawn(changes: &[Stored]) -> Result<Drawn, Refusal> {
    draw_by(changes, LensLimits::SEED, emitter(changes)).map(|(card, _)| card)
}

#[cfg(test)]
mod tests {
    use super::{CARD_CEILING_BYTES, CARD_CEILING_ROWS, CardChange, Drawn, Stored, drawn, in_order, phase_of, under_the_card_ceiling};
    use crate::forms::CardPhase;
    use core_pack_api::base::fingerprint::Id;

    fn person(name: &[u8]) -> Id {
        Id::of(crate::PURPOSE_REF, &[name])
    }

    /// Rows of one writer, each written after it read the ones before it.
    fn stored(changes: impl IntoIterator<Item = CardChange>) -> Vec<Stored> {
        changes.into_iter().enumerate().map(|(at, change)| Stored { change, who: person(b"ann"), read: at as u32, when: 0, key: vec![at as u8] }).collect()
    }

    /// The parts of a card of one section, and an element of an id that card does not use, for the same card.
    fn parts_and_a_stray() -> (Vec<CardChange>, CardChange) {
        use crate::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
        use crate::wire::generated_ui::GeneratedUiCard;
        use crate::wire::wire_ids::{LensAtomId, LensRenderId};
        let title = || LensText::new("This week").expect("a text");
        let lines = |root: &str| {
            let root = LensNode::with_fallback_text(LensAtomId::new(root).expect("an id"), LensAtom::DossierSection(SectionAtom { title: title(), lines: Vec::new() }), title());
            GeneratedUiCard::card(LensRenderId::new("card-1").expect("an id"), root).expect("a card").json_lines().expect("segments")
        };
        let part = |line: &String| CardChange::Part { segment: line.clone(), last: false };
        (lines("root").iter().map(part).collect(), part(&lines("stray")[1]))
    }

    #[test]
    fn a_part_written_after_the_clock_stepped_back_is_read_after_the_parts_its_emit_read() {
        let (parts, _) = parts_and_a_stray();
        let rows: Vec<Stored> = stored(parts).into_iter().map(|row| Stored { when: 1_000 - u64::from(row.read), ..row }).rev().collect();
        assert!(matches!(drawn(&in_order(rows.clone())), Ok(Drawn::Whole(_))));
        // Rows of two machines that read the same count are read by their moment, then by their key.
        let tied = |when: u64, key: u8| Stored { read: 7, when, key: vec![key], ..rows[0].clone() };
        let order: Vec<(u64, Vec<u8>)> = in_order(vec![tied(2, 1), tied(1, 9), tied(1, 3)]).into_iter().map(|row| (row.when, row.key)).collect();
        assert_eq!(order, [(1, vec![3]), (1, vec![9]), (2, vec![1])]);
    }

    #[test]
    fn a_stored_part_by_another_writer_than_the_cards_emitter_is_left_out_and_the_card_is_whole() {
        // Rows of two machines met: between the emitter's start and its one element stands an element of an
        // unused id by another holder of the verb. It takes no slot of the card.
        let (parts, stray) = parts_and_a_stray();
        let mut rows = stored(parts);
        rows.insert(1, Stored { change: stray, who: person(b"ben"), read: 1, when: 0, key: vec![0, 1] });
        let Ok(Drawn::Whole(render)) = drawn(&rows) else { panic!("the card is whole with its emitter's parts") };
        assert!(render.nodes.iter().all(|node| node.id.as_str() != "stray"));
        // A card whose first start is another writer's is that writer's: the same rows give one emitter everywhere.
        let theirs: Vec<Stored> = rows.iter().cloned().map(|row| Stored { who: if row.who == person(b"ben") { person(b"ann") } else { person(b"ben") }, ..row }).collect();
        assert!(matches!(drawn(&theirs), Ok(Drawn::Whole(_))));
    }

    fn start_line() -> String {
        match parts_and_a_stray().0.remove(0) {
            CardChange::Part { segment, .. } => segment,
            _ => unreachable!("a card's first line is a part"),
        }
    }

    #[test]
    fn a_card_is_generating_until_its_stream_is_whole_then_active_then_responded_and_an_archive_wins() {
        let id = Id::of(crate::PURPOSE_REF, &[b"a receipt"]);
        let part = |last| CardChange::Part { segment: String::new(), last };
        assert_eq!(phase_of(&[], false), CardPhase::Generating);
        // The caller's flag `last` does not make a card whole: the stream says so.
        assert_eq!(phase_of(&stored([part(false), part(true)]), false), CardPhase::Generating);
        assert_eq!(phase_of(&stored([part(false), part(false)]), true), CardPhase::Active);
        assert_eq!(phase_of(&stored([part(true), CardChange::Response { receipt: id, saw: id }]), true), CardPhase::Responded);
        let start = CardChange::Part { segment: start_line(), last: false };
        assert_eq!(phase_of(&stored([CardChange::Archive, start, CardChange::Response { receipt: id, saw: id }]), true), CardPhase::Archived);
    }

    #[test]
    fn a_card_at_its_ceiling_of_rows_or_bytes_takes_no_row_more_and_the_refusal_names_the_ceiling() {
        let part = |bytes: usize| CardChange::Part { segment: "x".repeat(bytes), last: false };
        let full = stored((0..CARD_CEILING_ROWS).map(|_| part(0)));
        assert!(
            under_the_card_ceiling(&full[1..], Some(&part(1)), super::LensLimits::SEED).is_ok()
        );
        let refusal = under_the_card_ceiling(&full, Some(&part(1)), super::LensLimits::SEED)
            .expect_err("a card at its ceiling of rows");
        assert_eq!(refusal.word, crate::words::OVER_BOUND);
        assert!(
            refusal.why.contains("lens.card.rows_max"),
            "{}",
            refusal.why
        );
        let heavy = stored([part(CARD_CEILING_BYTES)]);
        assert!(
            under_the_card_ceiling(
                &heavy,
                Some(&CardChange::Patch {
                    patch: String::new()
                }),
                super::LensLimits::SEED
            )
            .is_ok()
        );
        let refusal = under_the_card_ceiling(&heavy, Some(&part(1)), super::LensLimits::SEED)
            .expect_err("a card at its ceiling of bytes");
        assert!(
            refusal.why.contains("lens.card.bytes_max"),
            "{}",
            refusal.why
        );
    }

    #[test]
    fn drawn_skips_stored_patch_outside_bound_control_domain() {
        use crate::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiActionDeclaration, GeneratedUiActionTier, GeneratedUiCard,
            SelfUiBindableProperty, SelfUiBinding,
        };
        use crate::wire::self_ui::{SegmentedControl, SelfUiAction, SelfUiControl, SelfUiOption};
        use crate::wire::wire_ids::{
            LensAtomId, LensRenderId, SelfUiActionId, SelfUiControlId, SelfUiOptionValue,
            SelfUiStateKey,
        };
        let text = |s: &str| LensText::new(s).expect("a text");
        let action = || SelfUiAction {
            command: SelfUiActionId::new("pace.set").expect("an action"),
            args: Vec::new(),
        };
        let option = |v: &str| SelfUiOption {
            value: SelfUiOptionValue::new(v).expect("a value"),
            label: text(v),
        };
        let control = SegmentedControl {
            id: SelfUiControlId::new("pace").expect("an id"),
            label: text("Pace"),
            options: vec![option("easy"), option("brisk")],
            selected: None,
            action: action(),
        };
        let mut pace = LensNode::with_fallback_text(
            LensAtomId::new("pace").expect("an id"),
            LensAtom::SelfUi(SelfUiControl::Segmented(control)),
            text("Pace"),
        );
        pace.state_bindings = vec![SelfUiBinding {
            state_key: SelfUiStateKey::new("pace").expect("a key"),
            property: SelfUiBindableProperty::Selected,
        }];
        let mut root = LensNode::with_fallback_text(
            LensAtomId::new("root").expect("an id"),
            LensAtom::DossierSection(SectionAtom { title: text("Walk"), lines: Vec::new() }),
            text("Walk"),
        );
        root.children.push(pace);
        let declared = GeneratedUiActionDeclaration {
            element_id: LensAtomId::new("pace").expect("an id"),
            action_id: SelfUiActionId::new("pace.set").expect("an action"),
            tier: GeneratedUiActionTier::Local,
            action: action(),
        };
        let state = serde_json::from_value(serde_json::json!({
            "pace": { "type": "token", "value": "easy" }
        }))
        .expect("a state");
        let lens = GeneratedLens::new(root).expect("a tree");
        let lines = GeneratedUiCard::interactive(
            LensRenderId::new("card-1").expect("an id"),
            lens,
            vec![declared],
            state,
        )
        .expect("a card")
        .json_lines()
        .expect("segments");
        let mut changes: Vec<CardChange> = lines
            .into_iter()
            .map(|segment| CardChange::Part { segment, last: false })
            .collect();
        changes.push(CardChange::Patch {
            patch: serde_json::json!([{
                "op": "replace",
                "path": "/$state/pace",
                "value": { "type": "token", "value": "sprint" }
            }])
            .to_string(),
        });
        let Ok(Drawn::Whole(render)) = drawn(&stored(changes)) else {
            panic!("the card is whole");
        };
        let key = SelfUiStateKey::new("pace").expect("a key");
        assert_eq!(
            serde_json::to_value(render.state.get(&key)).expect("state value"),
            serde_json::json!({ "type": "token", "value": "easy" })
        );
    }
}
