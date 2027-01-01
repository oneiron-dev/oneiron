//! Append-only provider limits. The Gate vouches for the direct caller and the owners
//! at this act. The pack validates the signed bytes against the same policy as offline import.

use crate::forms::limits_key;
use crate::policy::{self, Acts, Entry, Error, Snapshot};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, SigningAct, VerbDecl, read_input};

// Evidence applies only to this act and these bytes.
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

/// Returns the visible entries in append order, as in `budget.limits.read`.
pub fn limits_snapshot(view: &dyn View) -> Result<Snapshot, Refusal> {
    let history = view.scan(&kinds::TABLE_LIMITS, &[])
        .into_iter()
        .map(|(_, row)| row.read_in_form::<Entry>())
        .collect::<Result<_, _>>()
        .map_err(|e| refusal(Error::Invalid, &format!("a kept entry does not read: {e:?}")))?;
    Ok(Snapshot { history })
}

/// Only direct signatures count. A replay must authenticate again and writes no row.
pub fn change(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    direct(cx, core)?;
    let frame: ActInput = postcard::from_bytes(input)
        .map_err(|_| refusal(Error::Invalid, "the input is not the core's frame"))?;
    let snapshot = limits_snapshot(view)?;
    let evidence = ThisAct {
        signed: SigningAct {
            act: cx.act,
            at: cx.at,
            who: cx.actor,
        },
        payload: &frame.args,
        owners: core.owners()?,
    };
    let policy::Validated { entry, append_at } = policy::validate(&snapshot, &evidence, cx.act, &frame.args)
        .map_err(|e| refusal(e, "the change is refused and nothing is kept"))?;
    let batch = match append_at {
        Some(index) => appended(cx, index, &entry)?,
        None => Batch::new(),
    };
    let output = postcard::to_allocvec(&entry).expect("an entry is plain data");
    Ok(Answer {
        output,
        batch,
        ..Answer::default()
    })
}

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
