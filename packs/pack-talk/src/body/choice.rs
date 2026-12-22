//! Room choice cards (`talk.turn.choice`) and their single-winner settlement guard.

use super::{Call, carrier, kept, refuse};
use crate::forms::{
    Addressed, ChoiceArgs, ChoiceOption, ChoiceRec, End, PartArgs, PostArgs, Posted, TurnPlacing,
};
use crate::kept_forms::turn_row_key;
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Draft, Expected, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const MAX_TEXT_BYTES: usize = 4096;
pub(crate) const MAX_OPTIONS: usize = 16;
pub(crate) const MAX_OPTION_ID_BYTES: usize = 64;

/// Stored typed specification of a room choice card, keyed under its ask turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredChoice {
    pub owner: Id,
    pub what: String,
    pub options: Vec<ChoiceOption>,
    pub rec: Option<ChoiceRec>,
}

/// Stored single winner of a settled room choice card, keyed under its ask turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChoiceWinner {
    pub turn: Id,
}

/// A validated choice card spec; construction enforces every ceiling and option invariant.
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

/// Validates a choice card spec against all exact ceilings, id syntax, uniqueness, and
/// recommendation rules, preserving original strings unchanged.
pub(crate) fn validate_choice(args: &ChoiceArgs) -> Result<ValidatedChoice, Refusal> {
    if args.what.trim().is_empty() || args.what.len() > MAX_TEXT_BYTES {
        return Err(bad_option(
            "choice question must be nonblank and at most 4096 UTF-8 bytes",
        ));
    }
    if args.options.is_empty() || args.options.len() > MAX_OPTIONS {
        return Err(bad_option("choice must declare between 1 and 16 options"));
    }
    let mut seen = BTreeSet::new();
    for opt in &args.options {
        if !is_valid_option_id(&opt.id) {
            return Err(bad_option("option id must match [A-Za-z0-9_.-]{1,64}"));
        }
        if !seen.insert(opt.id.as_str()) {
            return Err(bad_option("choice option ids must be distinct"));
        }
        if opt.then.len() > MAX_TEXT_BYTES {
            return Err(bad_option(
                "option consequence must be at most 4096 UTF-8 bytes",
            ));
        }
    }
    if let Some(rec) = &args.rec {
        if !seen.contains(rec.option.as_str()) {
            return Err(bad_option(
                "choice recommendation must name a declared option id",
            ));
        }
        if rec.why.trim().is_empty() || rec.why.len() > MAX_TEXT_BYTES || rec.why.contains('\n') {
            return Err(bad_option(
                "choice recommendation reason must be nonblank, single-line without LF, and at most 4096 UTF-8 bytes",
            ));
        }
    }
    Ok(ValidatedChoice(StoredChoice {
        owner: args.owner,
        what: args.what.clone(),
        options: args.options.clone(),
        rec: args.rec.clone(),
    }))
}

/// `talk.turn.choice`: creates one Complete trunk ask addressed to one Owner, with its immutable
/// typed choice card attached under `kinds::CHOICE` in the same commit.
pub(super) fn create(call: &Call<'_>, args: ChoiceArgs) -> Result<Answer, Refusal> {
    let validated = validate_choice(&args)?;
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
        parts: vec![PartArgs {
            text: args.what,
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let ask = kept::Ask::post(call.cx, &post, call.body.ceilings(call.cx)?, None)?;
    let mut answer = kept::keep(call, ask)?;
    let Posted { turn, .. } =
        postcard::from_bytes(&answer.output).map_err(|_| super::relay::denied())?;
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
