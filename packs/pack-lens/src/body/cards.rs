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
    /// A response: the act of the verb call it stands for, and the fingerprint of the tree the clicker saw.
    Response { receipt: Id, saw: Id },
    Archive,
}

/// The stored form of a row of `lens.card`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CardRow {
    change: CardChange,
}

/// The keys of a card's rows begin with their turn's key, then `/card/<the turn's table>/<card>/`: they go with
/// the turn, and two turns of two tables that share a key's bytes do not share a card.
fn card_prefix(turn: &RowKey, card: &str) -> Vec<u8> {
    [turn.key.as_slice(), b"/card/", turn.table.as_str().as_bytes(), b"/", card.as_bytes(), b"/"].concat()
}

/// The state the rows that stand give: an archive wins, then a response, then a whole card.
fn phase_of(changes: &[CardChange]) -> CardPhase {
    let any = |wanted: fn(&CardChange) -> bool| changes.iter().any(wanted);
    if any(|change| matches!(change, CardChange::Archive)) {
        CardPhase::Archived
    } else if any(|change| matches!(change, CardChange::Response { .. })) {
        CardPhase::Responded
    } else if any(|change| matches!(change, CardChange::Part { last: true, .. })) {
        CardPhase::Active
    } else {
        CardPhase::Generating
    }
}

impl LensBody {
    /// The changes of one card that this act's view gives, at the place of the call, oldest first; two of one
    /// moment by their key, so the same rows give the same state.
    fn card_changes(&self, cx: &ActContext, view: &dyn View, turn: &RowKey, card: &str) -> Vec<CardChange> {
        let mut rows: Vec<(Vec<u8>, Row)> = view.scan(&kinds::TABLE_CARD, &card_prefix(turn, card)).into_iter().filter(|(_, row)| row.kind == kinds::CARD && row.place.is_inside(&cx.place)).collect();
        rows.sort_by(|a, b| a.1.stamp.when.cmp(&b.1.stamp.when).then_with(|| a.0.cmp(&b.0)));
        rows.into_iter().filter_map(|(_, row)| row.read_in_form::<CardRow>().ok()).map(|row| row.change).collect()
    }

    /// One more row of a card, from this act: the batch, and the state the card has with it.
    fn card_change(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, card: &str, change: CardChange) -> Result<Answer, Refusal> {
        validate_lens_token("the id of a card", card).map_err(tree_refused)?;
        let mut changes = self.card_changes(cx, view, turn, card);
        // An archived card takes no part, patch or response more. (Two machines' rows still meet as a set: a row
        // that arrives beside an archive leaves the card archived.)
        if phase_of(&changes) == CardPhase::Archived && change != CardChange::Archive {
            return Err(no_such("open card"));
        }
        // The row is one of its own by the act that wrote it: a repeat of the call writes the same row.
        let key = RowKey::new(kinds::TABLE_CARD, [card_prefix(turn, card), cx.act.to_stored().to_vec()].concat());
        let draft = Draft::in_form(key, kinds::CARD, cx.place, &CardRow { change: change.clone() }).map_err(|_| tree_refused("the card's row does not encode"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::CARD), &writer(cx), draft, std::slice::from_ref(turn))?;
        changes.push(change);
        done(&CardState { phase: phase_of(&changes), rows: changes.len() as u32 }, batch)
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
        self.card_change(cx, view, core, &args.turn, &card, CardChange::Part { segment: framed, last: args.last })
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
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let Drawn::Whole(render) = drawn(&changes)? else { return Err(no_such("whole card")) };
        apply_generated_ui_state_patch(&render.state, &render.state, &patch).map_err(tree_refused)?;
        self.card_change(cx, view, core, &args.turn, &args.card, CardChange::Patch { patch: args.patch })
    }

    pub(super) fn card_respond(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardRespondArgs) -> Result<Answer, Refusal> {
        // A response is to a card that is whole and open, and names the tree its clicker saw: the fingerprint
        // `lens.card.read` answered. The receipt it names is data: a pack's body cannot read an act's receipt
        // (request LENS-N7), so it is kept as the caller gave it and proves nothing by itself.
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        let Drawn::Whole(render) = drawn(&changes)? else { return Err(no_such("whole card")) };
        if phase_of(&changes) != CardPhase::Active {
            return Err(no_such("open card"));
        }
        if card_fingerprint(&render) != args.saw {
            return Err(Refusal::new(words::STALE_REF, "the card is not the tree this response saw"));
        }
        self.card_change(cx, view, core, &args.turn, &args.card, CardChange::Response { receipt: args.receipt, saw: args.saw })
    }

    pub(super) fn card_archive(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CardArgs) -> Result<Answer, Refusal> {
        if self.card_changes(cx, view, &args.turn, &args.card).is_empty() {
            return Err(no_such("card"));
        }
        self.card_change(cx, view, core, &args.turn, &args.card, CardChange::Archive)
    }

    pub(super) fn card_read(&self, cx: &ActContext, view: &dyn View, _core: &dyn CoreCalls, args: CardReadArgs) -> Result<Answer, Refusal> {
        let changes = self.card_changes(cx, view, &args.turn, &args.card);
        if changes.is_empty() {
            return Err(no_such("card"));
        }
        let surface = self.surface_of(cx, &args.surface)?;
        // A card that is whole is drawn lowered to the surface; a card not yet whole gives what its parts hold.
        let (render, fingerprint, lowered) = match drawn(&changes)? {
            Drawn::Whole(mut render) => {
                // A stored card is held to the bounds in force now, as a stored version is at each drawing.
                self.within_bounds(cx, &render)?;
                let fingerprint = card_fingerprint(&render);
                let lowered = lower(&mut render, &surface);
                (serde_json::to_string(&render).map_err(tree_refused)?, Some(fingerprint), lowered)
            }
            Drawn::Partial(text) => (text, None, 0),
        };
        done(&CardRead { phase: phase_of(&changes), render, fingerprint, lowered }, Default::default())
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
fn drawn(changes: &[CardChange]) -> Result<Drawn, Refusal> {
    let mut stream = GeneratedUiStream::new();
    for change in changes {
        if let CardChange::Part { segment, .. } = change {
            stream.push_json(segment).map_err(tree_refused)?;
        }
    }
    Ok(match stream.outcome() {
        GeneratedUiStreamOutcome::Render(mut render) => {
            for change in changes {
                if let CardChange::Patch { patch } = change {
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
    use super::{CardChange, phase_of};
    use crate::forms::CardPhase;
    use core_pack_api::base::fingerprint::Id;
    use proptest::prelude::*;

    fn change() -> impl Strategy<Value = CardChange> {
        let id = Id::of(crate::PURPOSE_REF, &[b"a receipt"]);
        prop_oneof![
            any::<bool>().prop_map(|last| CardChange::Part { segment: String::new(), last }),
            Just(CardChange::Patch { patch: String::new() }),
            Just(CardChange::Response { receipt: id, saw: id }),
            Just(CardChange::Archive),
        ]
    }

    proptest! {
        /// The same rows give the same state, in whatever order two machines' changes met; and a state never goes
        /// back: one more row leaves a card where it was or moves it on.
        #[test]
        fn a_cards_state_is_the_same_for_its_rows_in_any_order_and_never_goes_back(changes in proptest::collection::vec(change(), 0..12), more in change(), seed in any::<u64>()) {
            let mut shuffled = changes.clone();
            let len = shuffled.len().max(1);
            for at in 0..shuffled.len() {
                shuffled.swap(at, (seed as usize).wrapping_mul(at + 7) % len);
            }
            prop_assert_eq!(phase_of(&shuffled), phase_of(&changes));
            let mut longer = changes.clone();
            longer.push(more);
            prop_assert!(phase_of(&longer) >= phase_of(&changes));
        }
    }

    #[test]
    fn a_card_is_generating_until_its_last_part_then_active_then_responded_and_an_archive_wins() {
        let id = Id::of(crate::PURPOSE_REF, &[b"a receipt"]);
        let part = |last| CardChange::Part { segment: String::new(), last };
        assert_eq!(phase_of(&[]), CardPhase::Generating);
        assert_eq!(phase_of(&[part(false), part(false)]), CardPhase::Generating);
        assert_eq!(phase_of(&[part(false), part(true)]), CardPhase::Active);
        assert_eq!(phase_of(&[part(true), CardChange::Response { receipt: id, saw: id }]), CardPhase::Responded);
        assert_eq!(phase_of(&[CardChange::Archive, part(true), CardChange::Response { receipt: id, saw: id }]), CardPhase::Archived);
    }
}
