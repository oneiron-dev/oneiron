//! The Owner's signed provider limits in the vault: `budget.limits.change` takes ONE direct, signed
//! [`policy::Change`] into the append-only table `budget.limits`, and `budget.limits.read` and
//! [`limits_snapshot`] give back every entry kept, in the order they were accepted.
//!
//! The rules are [`policy::import`]'s. This module hands it the evidence of THIS act alone (its id,
//! its moment, its proved actor, the exact bytes it carried and the Owners the Gate read for it),
//! and keeps what it accepted. No body deletes or replaces a row of `budget.limits`.

use crate::forms::limits_key;
use crate::policy::{self, Acts, Entry, Error, Snapshot};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, SigningAct, VerbDecl, read_input};

/// The evidence of the one act a call of `budget.limits.change` is: it vouches for that act and
/// those bytes alone, with the Owners the Gate read for that act, and for nothing else.
struct ThisAct<'a> {
    signed: SigningAct,
    payload: &'a [u8],
    owners: Vec<Id>,
}

impl Acts for ThisAct<'_> {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        (act == self.signed.act && payload == self.payload).then_some(self.signed)
    }

    fn owners_at(&self, act: Id) -> Vec<Id> {
        if act == self.signed.act {
            self.owners.clone()
        } else {
            Vec::new()
        }
    }
}

/// The word a refusal of the policy ends in: `budget.limits_` and the error's name.
pub fn word(error: &Error) -> Name {
    match error {
        Error::Unauthenticated => words::LIMITS_UNAUTHENTICATED,
        Error::Invalid => words::LIMITS_INVALID,
        Error::Conflict => words::LIMITS_CONFLICT,
        Error::Widening => words::LIMITS_WIDENING,
        Error::WrongUnit => words::LIMITS_WRONG_UNIT,
        Error::Overflow => words::LIMITS_OVERFLOW,
    }
}

fn refusal(error: Error, why: &str) -> Refusal {
    Refusal::new(word(&error), format!("budget.limits: {why} ({error:?})"))
}

/// Every entry of `budget.limits` that `view` gives, in the order they were accepted (the order of
/// their keys): the same [`Snapshot`] the verb `budget.limits.read` answers, for a caller that
/// holds a view of the vault. No second store, no file, no Setting.
pub fn limits_snapshot(view: &dyn View) -> Result<Snapshot, Refusal> {
    let rows = view.scan(&kinds::TABLE_LIMITS, &[]);
    let history = rows.iter().map(|(_, row)| row.read_in_form::<Entry>());
    let history = history.collect::<Result<_, _>>().map_err(|e| {
        refusal(
            Error::Invalid,
            &format!("a kept entry does not read: {e:?}"),
        )
    })?;
    Ok(Snapshot { history })
}

/// `budget.limits.change`: the direct, signed change of the person who calls, for themselves.
/// Refused, and nothing kept, for an act made for someone else, a call another body made and a
/// caller who is not a person (`budget.limits_unauthenticated`), and for every error of
/// [`policy::import`] (`budget.limits_` and its name). The exact act again answers the entry it
/// kept and keeps nothing more. Else ONE row is added, after every row there is.
pub fn change(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    direct(cx, core)?;
    let frame: ActInput = postcard::from_bytes(input)
        .map_err(|_| refusal(Error::Invalid, "the input is not the core's frame"))?;
    let mut snapshot = limits_snapshot(view)?;
    let kept = snapshot.history.len();
    let evidence = ThisAct {
        signed: SigningAct {
            act: cx.act,
            at: cx.at,
            who: cx.actor,
        },
        payload: &frame.args,
        owners: core.owners()?,
    };
    let entry = policy::import(&mut snapshot, &evidence, cx.act, &frame.args)
        .map_err(|e| refusal(e, "the change is refused and nothing is kept"))?;
    let batch = if snapshot.history.len() == kept {
        Batch::new()
    } else {
        appended(cx, kept, &entry)?
    };
    let output = postcard::to_allocvec(&entry).expect("an entry is plain data");
    Ok(Answer {
        output,
        batch,
        ..Answer::default()
    })
}

/// Refused unless the act is the direct call of a person, for themselves.
fn direct(cx: &ActContext, core: &dyn CoreCalls) -> Result<(), Refusal> {
    let why = if cx.for_whom != cx.actor {
        "an act made for someone else"
    } else if core.called_by_a_body() {
        "a call another body made"
    } else if cx.actor.person_id().is_none() {
        "a caller who is not a person"
    } else {
        return Ok(());
    };
    Err(refusal(
        Error::Unauthenticated,
        &format!("{why} signs no change of the limits"),
    ))
}

/// The batch that adds `entry` as the row after the `index` rows kept. It expects no row at that
/// key, so it never replaces one.
fn appended(cx: &ActContext, index: usize, entry: &Entry) -> Result<Batch, Refusal> {
    let key = limits_key(index as u64);
    let draft = Draft::in_form(key.clone(), kinds::LIMITS, cx.place, entry)
        .map_err(|e| refusal(Error::Invalid, &format!("an entry does not encode: {e:?}")))?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// `budget.limits.read`: every entry kept, as [`limits_snapshot`] gives them.
pub fn read(
    verb: &VerbDecl,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
) -> Result<Answer, Refusal> {
    let unreadable = || {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "budget.limits.read expects a frame with no arguments",
        )
    };
    let frame = read_input(verb, &cx.place, input).map_err(|_| unreadable())?;
    // Postcard accepts trailing bytes, even for (). Check the whole frame, including optional fields.
    if !frame.args.is_empty()
        || !postcard::from_bytes::<ActInput>(input).is_ok_and(|f| f.encode() == input)
    {
        return Err(unreadable());
    }
    let snapshot = limits_snapshot(view)?;
    let output = postcard::to_allocvec(&snapshot).expect("a snapshot is plain data");
    Ok(Answer {
        output,
        ..Answer::default()
    })
}
