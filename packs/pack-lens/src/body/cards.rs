//! A card and its states: `lens.card.emit`, `.patch`, `.respond`, `.archive`, `.read`.
//!
//! A card is rows of `lens.card`: every change is a NEW row, so the changes of two machines meet as a set and the
//! card's state is worked out from the rows that stand, in the order of their moments. Every row names its turn as
//! its source: its readers are the turn's readers, and it goes when the turn is erased.

use super::render::{lower, tree_refused};
use super::{LensBody, done, no_such, writer};
use crate::forms::{CardArgs, CardEmitArgs, CardPatchArgs, CardPhase, CardRead, CardReadArgs, CardRespondArgs, CardState};
use crate::wire::bounds::check_wire_bounds;
use crate::wire::generated_ui::{GeneratedUiRender, GeneratedUiSegment, GeneratedUiStatePatch, GeneratedUiStream, GeneratedUiStreamOutcome, apply_generated_ui_state_patch};
use crate::wire::validate::validate_lens_token;
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};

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

/// The ceilings of a card, in code: every write and every read of a card replays its rows, so what one card may
/// hold is held. They keep the process alive and are no policy. An archive is taken at the ceiling too.
const CARD_CEILING_ROWS: usize = 4 * 1024;
const CARD_CEILING_BYTES: usize = 64 * 1024 * 1024;

/// One more part, patch or response keeps the card under its ceilings, or the refusal names the ceiling passed.
fn under_the_card_ceiling(changes: &[Stored], more: &CardChange) -> Result<(), Refusal> {
    let bytes = changes.iter().map(|stored| stored.change.bytes()).sum::<usize>() + more.bytes();
    if changes.len() >= CARD_CEILING_ROWS {
        return Err(Refusal::new(words::OVER_BOUND, format!("a card holds at most {CARD_CEILING_ROWS} rows (the ceiling in code CARD_CEILING_ROWS)")));
    }
    match bytes > CARD_CEILING_BYTES {
        true => Err(Refusal::new(words::OVER_BOUND, format!("a card's parts and patches of {bytes} bytes are over the ceiling of {CARD_CEILING_BYTES} bytes (the ceiling in code CARD_CEILING_BYTES)"))),
        false => Ok(()),
    }
}

/// A card is ended by its emitter alone: an archive row of anyone else (written before this rule, or by another
/// machine's build) ends nothing, as a part of anyone else takes no slot.
fn archived(changes: &[Stored]) -> bool {
    let emitter = emitter(changes);
    changes.iter().any(|stored| stored.change == CardChange::Archive && Some(stored.who) == emitter)
}

/// The state the rows that stand give: an archive wins, then a response, then a whole card. Whether the card is
/// WHOLE is the stream's to say (its parts, read in order), never a caller's flag.
fn phase_of(changes: &[Stored], whole: bool) -> CardPhase {
    if archived(changes) {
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
    let is_start = |segment: &str| matches!(serde_json::from_str(segment), Ok(GeneratedUiSegment::CardStart(_)));
    changes.iter().find(|stored| matches!(&stored.change, CardChange::Part { segment, .. } if is_start(segment))).map(|stored| stored.who)
}

fn not_the_emitter(why: &str) -> Refusal {
    Refusal::new(words::NOT_THE_EMITTER, why)
}

/// The stream of a card's stored parts, in their order. A part by anyone but the card's emitter is left out: no
/// other holder of the verb takes a slot of the card, replaces it or patches its tree. A part the stream refuses
/// is left out too, as a patch that no longer fits is: two machines' rows meet as a set, and no row makes a card
/// unreadable. A refused push leaves the stream as it was.
fn stream_of(changes: &[Stored]) -> GeneratedUiStream {
    let mut stream = GeneratedUiStream::new();
    let emitter = emitter(changes);
    for stored in changes {
        if let CardChange::Part { segment, .. } = &stored.change
            && Some(stored.who) == emitter
        {
            let _ = stream.push_json(segment);
        }
    }
    stream
}

impl LensBody {
    /// The changes of one card that this act's view gives, at the place of the call, in the card's order
    /// ([`in_order`]), so the same rows give the same state.
    fn card_changes(&self, cx: &ActContext, view: &dyn View, turn: &RowKey, card: &str) -> Vec<Stored> {
        let rows = view.scan(&kinds::TABLE_CARD, &card_prefix(turn, card)).into_iter().filter(|(_, row): &(Vec<u8>, Row)| row.kind == kinds::CARD && row.place.is_inside(&cx.place));
        in_order(rows.filter_map(|(key, row)| row.read_in_form::<CardRow>().ok().map(|form| Stored { change: form.change, who: row.stamp.who, read: form.read, when: row.stamp.when.0, key })).collect())
    }

    /// The key of the row an act writes for a card. A part, a patch and an archive are rows of their own by the
    /// act that wrote them: a repeat of the call writes the same row. A RESPONSE is one row for each writer of a
    /// card (a later response of the same writer replaces it), so responses alone never fill the card's ceiling.
    fn card_row_key(&self, cx: &ActContext, core: &dyn CoreCalls, turn: &RowKey, card: &str, response: bool) -> Vec<u8> {
        match response {
            true => [card_prefix(turn, card).as_slice(), b"response/", &writer(cx, core).writer.id.to_stored()].concat(),
            false => [card_prefix(turn, card), cx.act.to_stored().to_vec()].concat(),
        }
    }

    /// One more row of a card, from this act, beside the `changes` its caller read: the batch, and the state the
    /// card has with it. `whole`: whether the card's stream is whole with this row.
    fn card_change(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, card: &str, mut changes: Vec<Stored>, whole: bool, change: CardChange) -> Result<Answer, Refusal> {
        // The row this write replaces, if one stands at its key, is not counted and gives no state.
        let key = self.card_row_key(cx, core, turn, card, matches!(change, CardChange::Response { .. }));
        changes.retain(|stored| stored.key != key);
        // An archived card takes no part, patch or response more. (Two machines' rows still meet as a set: a row
        // that arrives beside an archive leaves the card archived.)
        if change != CardChange::Archive {
            if archived(&changes) {
                return Err(no_such("open card"));
            }
            under_the_card_ceiling(&changes, &change)?;
        }
        let stored = Stored { change, who: writer(cx, core).writer.id, read: changes.len() as u32, when: cx.at.0, key };
        let form = CardRow { change: stored.change.clone(), read: stored.read };
        let draft = Draft::in_form(RowKey::new(kinds::TABLE_CARD, stored.key.clone()), kinds::CARD, cx.place, &form).map_err(|_| tree_refused("the card's row does not encode"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::CARD), &writer(cx, core), draft, std::slice::from_ref(turn))?;
        changes.push(stored);
        done(&CardState { phase: phase_of(&changes, whole), rows: changes.len() as u32 }, batch)
    }

    fn within_bounds<T: Serialize>(&self, cx: &ActContext, value: &T) -> Result<(), Refusal> {
        check_wire_bounds(value, &self.bounds(cx)).map_err(|why| Refusal::new(words::OVER_BOUND, why.to_string()))
    }

    pub(super) fn card_emit(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardEmitArgs) -> Result<Answer, Refusal> {
        crate::file::under_the_ceiling("a part of a card", args.segment.len())?;
        let mut json: serde_json::Value = serde_json::from_str(&args.segment).map_err(tree_refused)?;
        if self.refuses_addresses(cx) {
            crate::file::address_in_leaf(&json)?;
        }
        // A long literal is kept whole, framed at the bound in force; the row keeps the segment as it was framed.
        crate::file::reframe_literals(&mut json, self.bounds(cx).text_max);
        let framed = json.to_string();
        let segment: GeneratedUiSegment = serde_json::from_value(json).map_err(tree_refused)?;
        self.within_bounds(cx, &segment)?;
        let card = segment.card_id().as_str().to_string();
        validate_lens_token("the id of a card", &card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &card);
        if archived(&changes) {
            return Err(no_such("open card"));
        }
        // A card's parts are its emitter's alone: a part by another holder of the verb is refused before a row is
        // written, so nobody else takes a slot of a card that is being made, or replaces a card that is whole.
        if emitter(&changes).is_some_and(|emitter| emitter != writer(cx, core).writer.id) {
            return Err(not_the_emitter("a part of a card is taken only from the writer of the card's first card_start"));
        }
        // One act writes one part: a second part under the same act would replace the row the first one wrote.
        let key = self.card_row_key(cx, core, &args.turn, &card, false);
        if changes.iter().any(|stored| stored.key == key) {
            return Err(tree_refused("this act already wrote a part of the card"));
        }
        // The STREAM is asked before a row is written: the emitter's stored parts in their order, then this one. A
        // part the stream refuses (a second `card_start`, a part out of order, a part of another card) is refused
        // here and nothing is stored: one more row never makes a card unreadable, and none keeps it from being whole.
        let mut stream = stream_of(&changes);
        stream.push_json(&framed).map_err(tree_refused)?;
        let whole = stream.into_render().is_ok();
        self.card_change(cx, view, core, &args.turn, &card, changes, whole, CardChange::Part { segment: framed, last: args.last })
    }

    pub(super) fn card_patch(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardPatchArgs) -> Result<Answer, Refusal> {
        crate::file::under_the_ceiling("a patch of a card", args.patch.len())?;
        let json: serde_json::Value = serde_json::from_str(&args.patch).map_err(tree_refused)?;
        if self.refuses_addresses(cx) {
            crate::file::address_in_leaf(&json)?;
        }
        let patch: Vec<GeneratedUiStatePatch> = serde_json::from_value(json).map_err(tree_refused)?;
        self.within_bounds(cx, &patch)?;
        // A patch is typed against the card's own `$state` as it reads now: a card that is not whole has none yet.
        validate_lens_token("the id of a card", &args.card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let Drawn::Whole(render) = drawn(&changes)? else { return Err(no_such("whole card")) };
        apply_generated_ui_state_patch(&render.state, &render.state, &patch).map_err(tree_refused)?;
        self.card_change(cx, view, core, &args.turn, &args.card, changes, true, CardChange::Patch { patch: args.patch })
    }

    pub(super) fn card_respond(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardRespondArgs) -> Result<Answer, Refusal> {
        // A response is to a card that is whole and open (not archived), and names the tree its clicker saw: the
        // fingerprint `lens.card.read` answered. The receipt it names is data: a pack's body cannot read an act's
        // receipt (request LENS-N7), so the row records what its caller SAID and proves nothing by itself. It
        // therefore does not close the card: a later response is taken on the same checks, and a made-up one by
        // any holder of the verb shuts out nobody.
        validate_lens_token("the id of a card", &args.card).map_err(tree_refused)?;
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let Drawn::Whole(render) = drawn(&changes)? else { return Err(no_such("whole card")) };
        if archived(&changes) {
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
        // An archive is for good (no verb opens a card again), so it is the emitter's alone: another holder of
        // the verb is refused before a row is written. An Owner ends another writer's card by erasing its turn.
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
        let surface = self.surface_of(cx, &args.surface)?;
        // A card that is whole is drawn lowered to the surface; a card not yet whole gives what its parts hold.
        let card = drawn(&changes)?;
        let phase = phase_of(&changes, matches!(card, Drawn::Whole(_)));
        let (render, fingerprint, lowered) = match card {
            Drawn::Whole(mut render) => {
                // A stored card is held to the bounds in force now, as a stored version is at each drawing.
                self.within_bounds(cx, &render)?;
                let fingerprint = card_fingerprint(&render);
                let lowered = lower(&mut render, &surface);
                (serde_json::to_string(&render).map_err(tree_refused)?, Some(fingerprint), lowered)
            }
            Drawn::Partial(text) => (text, None, 0),
        };
        done(&CardRead { phase, render, fingerprint, lowered }, Default::default()).map(|answer| super::render::ending_lowered(answer, lowered))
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
fn drawn(changes: &[Stored]) -> Result<Drawn, Refusal> {
    Ok(match stream_of(changes).outcome() {
        GeneratedUiStreamOutcome::Render(mut render) => {
            for stored in changes {
                if let CardChange::Patch { patch } = &stored.change {
                    let patch: Vec<GeneratedUiStatePatch> = serde_json::from_str(patch).map_err(tree_refused)?;
                    // A patch that no longer fits the state (two machines patched apart) is left out.
                    if let Ok(state) = apply_generated_ui_state_patch(&render.state, &render.state, &patch) {
                        render.state = state;
                    }
                }
            }
            Drawn::Whole(render)
        }
        GeneratedUiStreamOutcome::Partial(tree) => Drawn::Partial(serde_json::to_string(&tree).map_err(tree_refused)?),
        GeneratedUiStreamOutcome::Fallback(fallback) => Drawn::Partial(serde_json::to_string(fallback.fallback_text.as_str()).map_err(tree_refused)?),
        GeneratedUiStreamOutcome::Text(text) => Drawn::Partial(serde_json::to_string(&text).map_err(tree_refused)?),
    })
}

#[cfg(test)]
mod tests {
    use super::{CARD_CEILING_BYTES, CARD_CEILING_ROWS, CardChange, Drawn, Stored, archived, drawn, in_order, phase_of, under_the_card_ceiling};
    use crate::forms::CardPhase;
    use core_pack_api::base::fingerprint::Id;
    use proptest::prelude::*;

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
    fn two_parts_of_one_moment_are_read_in_the_order_the_emit_accepted_whatever_their_keys() {
        // One moment for every row, and keys that sort the other way round: the count each write read decides.
        let (parts, _) = parts_and_a_stray();
        let count = parts.len();
        let rows: Vec<Stored> = stored(parts).into_iter().map(|row| Stored { key: vec![(count as u32 - row.read) as u8], ..row }).rev().collect();
        assert!(matches!(drawn(&in_order(rows)), Ok(Drawn::Whole(_))));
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
    fn a_stored_archive_by_another_writer_than_the_cards_emitter_ends_nothing_and_the_emitters_ends_the_card() {
        // Rows of two machines met: beside the emitter's whole card stands an archive by another holder of the verb.
        let mut rows = stored(parts_and_a_stray().0);
        let archive = |who: &[u8], at: u8| Stored { change: CardChange::Archive, who: person(who), read: u32::from(at), when: 0, key: vec![9, at] };
        rows.push(archive(b"ben", 2));
        assert!(!archived(&rows) && matches!(drawn(&rows), Ok(Drawn::Whole(_))));
        assert_eq!(phase_of(&rows, true), CardPhase::Active);
        rows.push(archive(b"ann", 3));
        assert_eq!((archived(&rows), phase_of(&rows, true)), (true, CardPhase::Archived));
        // Rows with no start have no emitter: nobody's archive ends them.
        assert!(!archived(&stored([CardChange::Archive])));
    }

    fn change() -> impl Strategy<Value = CardChange> {
        let id = Id::of(crate::PURPOSE_REF, &[b"a receipt"]);
        prop_oneof![
            // A part is the card's start: the rows' one writer is its emitter, so an archive among them counts.
            any::<bool>().prop_map(|last| CardChange::Part { segment: start_line(), last }),
            Just(CardChange::Patch { patch: String::new() }),
            Just(CardChange::Response { receipt: id, saw: id }),
            Just(CardChange::Archive),
        ]
    }

    proptest! {
        /// The same rows give the same state, in whatever order two machines' changes met; and a state never goes
        /// back: one more row leaves a card where it was or moves it on.
        #[test]
        fn a_cards_state_is_the_same_for_its_rows_in_any_order_and_never_goes_back(changes in proptest::collection::vec(change(), 0..12), more in change(), seed in any::<u64>(), whole in any::<bool>()) {
            let mut shuffled = changes.clone();
            let len = shuffled.len().max(1);
            for at in 0..shuffled.len() {
                shuffled.swap(at, (seed as usize).wrapping_mul(at + 7) % len);
            }
            prop_assert_eq!(phase_of(&stored(shuffled), whole), phase_of(&stored(changes.clone()), whole));
            let mut longer = changes.clone();
            longer.push(more);
            // One more row never makes a whole card less than whole: the stream leaves out a part it refuses.
            prop_assert!(phase_of(&stored(longer), whole) >= phase_of(&stored(changes.clone()), whole));
            prop_assert!(phase_of(&stored(changes.clone()), true) >= phase_of(&stored(changes), false));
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
    fn a_stored_part_the_stream_refuses_is_left_out_and_the_card_still_draws() {
        use crate::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
        use crate::wire::generated_ui::GeneratedUiCard;
        use crate::wire::wire_ids::{LensAtomId, LensRenderId};
        let title = || LensText::new("This week").expect("a text");
        let root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: title(), lines: Vec::new() }), title());
        let lines = GeneratedUiCard::card(LensRenderId::new("card-1").expect("an id"), root).expect("a card").json_lines().expect("segments");
        let part = |line: &String| CardChange::Part { segment: line.clone(), last: false };
        // Rows of two machines met: a second start after the first, and an element after the card was whole.
        let mut changes: Vec<CardChange> = lines.iter().map(part).collect();
        changes.insert(1, part(&lines[0]));
        changes.push(part(&lines[1]));
        assert!(matches!(drawn(&stored(changes)), Ok(Drawn::Whole(_))), "the rows the stream refuses are left out");
    }

    #[test]
    fn a_card_at_its_ceiling_of_rows_or_bytes_takes_no_row_more_and_the_refusal_names_the_ceiling() {
        let part = |bytes: usize| CardChange::Part { segment: "x".repeat(bytes), last: false };
        let full = stored((0..CARD_CEILING_ROWS).map(|_| part(0)));
        assert!(under_the_card_ceiling(&full[1..], &part(1)).is_ok());
        let refusal = under_the_card_ceiling(&full, &part(1)).expect_err("a card at its ceiling of rows");
        assert_eq!(refusal.word, crate::words::OVER_BOUND);
        assert!(refusal.why.contains("CARD_CEILING_ROWS"), "{}", refusal.why);
        let heavy = stored([part(CARD_CEILING_BYTES)]);
        assert!(under_the_card_ceiling(&heavy, &CardChange::Patch { patch: String::new() }).is_ok());
        let refusal = under_the_card_ceiling(&heavy, &part(1)).expect_err("a card at its ceiling of bytes");
        assert!(refusal.why.contains("CARD_CEILING_BYTES"), "{}", refusal.why);
    }
}
