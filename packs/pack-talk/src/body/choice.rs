//! Room choice cards (`talk.turn.choice`) and their single-winner settlement guard.

use super::{Call, carrier, kept, refuse};
use crate::forms::{
    Addressed, ChoiceArgs, ChoiceIntent, ChoiceOption, ChoiceRec, ChoiceSelection, End, PartArgs,
    PostArgs, Posted, QuoteArgs, TurnPlacing, ViewBlock, ViewPart, ViewRevision,
};
use crate::kept_forms::{conversation_prefix_of, message_of, message_row_key, turn_row_key};
use crate::turn_files::{PlacedView, ViewRow, view_key, view_part_id};
use crate::turn_messages::revision;
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::ConversationId;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const MAX_OPTION_ID_BYTES: usize = 64;

pub(super) fn room_has_choices(call: &Call<'_>, conv: ConversationId) -> bool {
    let prefix = conversation_prefix_of(conv);
    let end = kept::prefix_upper_bound(&prefix);
    !call
        .view
        .scan_range(&kinds::CHOICE, &prefix, end.as_deref(), 1)
        .is_empty()
}

/// Stored typed specification of a room choice card, keyed under its ask turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredChoice {
    pub owner: Id,
    pub what: String,
    pub options: Vec<ChoiceOption>,
    pub rec: Option<ChoiceRec>,
    /// Earlier relay-only cards have no view and cannot receive a revisioned selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<(Id, ViewRevision)>,
}

/// Stored single winner of a settled room choice card, keyed under its ask turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChoiceWinner {
    pub turn: Id,
}

/// A structurally valid card. Size limits are the posting place's, not part of the grammar.
#[derive(Debug)]
pub(crate) struct ValidatedChoice(StoredChoice);

impl ValidatedChoice {
    pub(crate) fn as_stored(&self) -> &StoredChoice {
        &self.0
    }
}

pub(crate) fn choice_key(room: Id, turn: Id) -> RowKey {
    RowKey::new(
        kinds::CHOICE,
        [turn_row_key(room, turn).key.as_slice(), b"/choice"].concat(),
    )
}

pub(crate) fn choice_winner_key(room: Id, turn: Id) -> RowKey {
    RowKey::new(
        kinds::CHOICE_WINNER,
        [turn_row_key(room, turn).key.as_slice(), b"/winner"].concat(),
    )
}

fn bad_option(why: &str) -> Refusal {
    refuse(words::RELAY_BAD_OPTION, why.into())
}

fn is_valid_option_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_OPTION_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Read the live ceilings, including the declaration defaults for absent or unreadable values.
fn check_limits(call: &Call<'_>, args: &ChoiceArgs) -> Result<(), Refusal> {
    let limit = |key: &core_pack_api::base::register::Name| {
        call.body
            .int(call.cx, key)
            .map(|n| usize::try_from(n.max(1)).unwrap_or(usize::MAX))
    };
    let most = limit(&keys::CHOICE_OPTIONS_MAX)?;
    if args.options.len() > most {
        return Err(bad_option(&format!(
            "{} allows {most} options",
            keys::CHOICE_OPTIONS_MAX
        )));
    }
    let bytes = limit(&keys::CHOICE_TEXT_BYTES_MAX)?;
    if args.what.len() > bytes
        || args.options.iter().any(|opt| opt.then.len() > bytes)
        || args.rec.as_ref().is_some_and(|rec| rec.why.len() > bytes)
    {
        return Err(bad_option(&format!(
            "{} allows {bytes} UTF-8 bytes per field",
            keys::CHOICE_TEXT_BYTES_MAX
        )));
    }
    Ok(())
}

pub(crate) fn validate_choice(args: &ChoiceArgs) -> Result<ValidatedChoice, Refusal> {
    if args.what.trim().is_empty() || args.options.is_empty() {
        return Err(bad_option(
            "a nonblank question and at least one option are required",
        ));
    }
    let mut seen = BTreeSet::new();
    for opt in &args.options {
        if !is_valid_option_id(&opt.id) {
            return Err(bad_option("option id must match [A-Za-z0-9_.-]{1,64}"));
        }
        if !seen.insert(opt.id.as_str()) {
            return Err(bad_option("choice option ids must be distinct"));
        }
    }
    if let Some(rec) = &args.rec {
        if !seen.contains(rec.option.as_str()) {
            return Err(bad_option(
                "choice recommendation must name a declared option id",
            ));
        }
        if rec.why.trim().is_empty() || rec.why.contains('\n') {
            return Err(bad_option(
                "choice recommendation reason must be nonblank and single-line without LF",
            ));
        }
    }
    Ok(ValidatedChoice(StoredChoice {
        owner: args.owner,
        what: args.what.clone(),
        options: args.options.clone(),
        rec: args.rec.clone(),
        target: None,
    }))
}

/// One accessible message. Each option block refers to its own line; neither "then" nor
/// the recommendation is an instruction to the Engine.
fn lowering(card: &StoredChoice) -> (String, ViewPart) {
    let mut text = card.what.clone();
    let mut end = text.chars().count() as u32;
    let mut blocks = Vec::new();
    for option in &card.options {
        let line = format!("{}: {}", option.id, option.then);
        text.push('\n');
        text.push_str(&line);
        let start = end + 1;
        end = start + line.chars().count() as u32;
        blocks.push(ViewBlock {
            start,
            end,
            data: option.id.clone(),
        });
    }
    if let Some(rec) = &card.rec {
        text.push_str(&format!("\nRecommended: {} — {}", rec.option, rec.why));
    }
    let view = ViewPart {
        version: 1,
        pack: crate::PACK.to_string(),
        component: "choice".into(),
        blocks,
    };
    (text, view)
}

pub(super) fn shown_options(
    call: &Call<'_>,
    room: Id,
    turn: Id,
    revision: ViewRevision,
) -> Vec<String> {
    let card = call
        .view
        .get(&choice_key(room, turn))
        .and_then(|r| r.read_in_form::<StoredChoice>().ok());
    match card {
        Some(card) if card.target.is_some_and(|(_, rev)| rev == revision) => {
            card.options.into_iter().map(|opt| opt.id).collect()
        }
        _ => Vec::new(),
    }
}

/// Turn a typed interaction into a normal post. Only the explicit press links an answer,
/// so that the keeper's intended-Owner and single-winner guard is shared with relay presses.
pub(super) fn select(
    call: &Call<'_>,
    post: &mut PostArgs,
    selection: ChoiceSelection,
) -> Result<Batch, Refusal> {
    let stale = || bad_option("missing or stale choice revision or option");
    let room = post.placing.room;
    let turn = selection.turn;
    let key = choice_key(room, turn);
    let stored = call
        .view
        .get(&key)
        .filter(|r| r.place == call.cx.place)
        .ok_or_else(stale)?;
    let card: StoredChoice = stored.read_in_form().map_err(|_| stale())?;
    let (part, expected) = card.target.ok_or_else(stale)?;
    if expected != selection.revision
        || post.placing.answers.is_some()
        || post.placing.continues.is_some()
        || post.placing.regenerates.is_some()
    {
        return Err(stale());
    }
    let mut proof = Batch::new().expect(key, Expected::Version(stored.version()));
    let key = view_key(room, turn, part);
    let stored = call.view.get(&key).ok_or_else(stale)?;
    let row: ViewRow = stored.read_in_form().map_err(|_| stale())?;
    proof = proof.expect(key, Expected::Version(stored.version()));
    let index = card
        .options
        .iter()
        .position(|o| o.id == selection.option)
        .ok_or_else(stale)?;
    let block = row.view.blocks.get(index).ok_or_else(stale)?;
    let mut text = String::new();
    let mut quote = None;
    let mut start = 0;
    for &message in &row.messages {
        let key = message_row_key(room, turn, message);
        let stored = call.view.get(&key).ok_or_else(stale)?;
        let (_, piece, _) = message_of(&stored).ok_or_else(stale)?;
        proof = proof.expect(key, Expected::Version(stored.version()));
        let end = start + piece.chars().count() as u32;
        if (start..end).contains(&block.start) {
            quote = Some(QuoteArgs {
                message,
                start: block.start - start,
                end: block.end.min(end) - start,
            });
        }
        text.push_str(&piece);
        start = end;
    }
    if row.revision != expected || revision(part, &text, &row.view) != expected {
        return Err(stale());
    }
    let quote = quote.ok_or_else(stale)?;
    match selection.intent {
        ChoiceIntent::Reference => {
            let first = post.parts.first_mut().ok_or_else(stale)?;
            if first.quote.is_some() {
                return Err(stale());
            }
            first.quote = Some(quote);
        }
        ChoiceIntent::Press => {
            if !post.parts.is_empty() {
                return Err(stale());
            }
            let picked = &card.options[index];
            post.placing.answers = Some(quote.message);
            post.parts.push(PartArgs {
                text: format!("{}: {}", picked.id, picked.then),
                quote: None,
            });
        }
    }
    Ok(proof)
}

/// `talk.turn.choice`: creates one Complete trunk ask addressed to one Owner, with its immutable
/// typed choice card attached under `kinds::CHOICE` in the same commit.
pub(super) fn create(call: &Call<'_>, args: ChoiceArgs) -> Result<Answer, Refusal> {
    check_limits(call, &args)?;
    let mut validated = validate_choice(&args)?;
    let (text, view) = lowering(validated.as_stored());
    let views = [PlacedView { at: 0, view }];
    if call.cx.actor.person_id().is_none() {
        return Err(super::relay::denied());
    }
    let is_owner = call
        .core
        .owners()
        .is_ok_and(|owners| owners.contains(&args.owner));
    if !is_owner {
        return Err(super::relay::denied());
    }
    let head = carrier::room_head(call, args.room)?;
    let post = PostArgs {
        placing: TurnPlacing {
            room: args.room,
            thread: None,
            head,
            answers: None,
            addressed: vec![Addressed::Person(args.owner)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs { text, quote: None }],
        end: End::Complete,
        level: None,
    };
    let ask = kept::Ask::post(call.cx, &post, call.body.ceilings(call.cx)?, None)?;
    let mut answer = kept::keep(
        &Call {
            views: &views,
            ..*call
        },
        ask,
    )?;
    let Posted { turn, messages, .. } =
        postcard::from_bytes(&answer.output).map_err(|_| super::relay::denied())?;
    let part = view_part_id(turn, *messages.first().ok_or_else(super::relay::denied)?);
    validated.0.target = Some((part, revision(part, &post.parts[0].text, &views[0].view)));
    let key = choice_key(args.room, turn);
    let draft = Draft::in_form(
        key.clone(),
        kinds::CHOICE,
        call.cx.place,
        validated.as_stored(),
    )
    .map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "choice card does not encode".into(),
        )
    })?;
    answer.batch = answer.batch.expect(key, Expected::Absent).put(draft);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::id;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn option_id_grammar_matches_ascii_class_and_bounds(s in "\\PC{0,80}") {
            let expected = !s.is_empty()
                && s.len() <= MAX_OPTION_ID_BYTES
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
            prop_assert_eq!(is_valid_option_id(&s), expected);
            let args = ChoiceArgs {
                room: id(1),
                owner: id(2),
                what: "choose".into(),
                options: vec![ChoiceOption { id: s, then: "ok".into() }],
                rec: None,
            };
            prop_assert_eq!(validate_choice(&args).is_ok(), expected);
        }
    }
}
