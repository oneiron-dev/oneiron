//! Links are provisional, local and private. A Memory claim would disclose
//! the association to every member with access to the place.

use super::{Act, done, not_of_this_vault, own_row, put_from};
use crate::forms::{Link, LinkAnswer, LinkArgs, LinkStateSeen};
use crate::{kinds, others, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, read_entity};
use core_pack_api::rows::store::{Batch, RowKey};

const PURPOSE_LINK: Purpose = Purpose::new("fed.person_link");

/// The local person's stored ID is the key prefix.
fn key(act: &Act, args: &LinkArgs) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    let rest = Id::of(
        PURPOSE_LINK,
        &[&place, &args.vault.to_stored(), &args.there.to_stored()],
    );
    RowKey::new(
        kinds::PERSON_LINK,
        [&args.here.to_stored()[..], b"/", &rest.to_stored()[..]].concat(),
    )
}

fn check_proposal(act: &Act, args: &LinkArgs) -> Result<(), Refusal> {
    let person = read_entity(act.view, &EntityId(args.here)).filter(|(row, entity)| {
        row.place.is_inside(&act.cx.place)
            && entity.kind == others::PERSON
            && entity
                .fields
                .get(others::PERSON_STANDING)
                .map(String::as_str)
                == Some("in")
    });
    if person.is_none() {
        return Err(Refusal::new(
            words::NO_SUCH_PERSON,
            "no person by that id who is in the vault at this place",
        ));
    }
    not_of_this_vault(act, &[args.vault])
}

fn unchanged(state: LinkStateSeen) -> Answer {
    done(
        &LinkAnswer {
            state,
            changed: false,
        },
        Batch::new(),
    )
}

/// A confirmation proves only this side's approval. Removal keeps a tombstone
/// until erasure so another replica cannot bring the link back.
pub(super) fn change(act: &Act, args: LinkArgs, state: LinkStateSeen) -> Result<Answer, Refusal> {
    let key = key(act, &args);
    let standing = || {
        own_row::<Link>(act, &key).map(|row| {
            row.map(|link| link.state)
                .filter(|state| *state != LinkStateSeen::Removed)
        })
    };
    let there = || read_entity(act.view, &EntityId(args.there)).map(|(_, entity)| entity.kind);
    let local_person_there = match state {
        LinkStateSeen::Proposed => {
            check_proposal(act, &args)?;
            let kind = there();
            if kind.as_ref().is_some_and(|kind| *kind != others::PERSON) {
                return Err(Refusal::new(
                    words::ID_OF_THIS_VAULT,
                    "the person there is a row of this vault that is no person; nothing was kept",
                ));
            }
            if let Some(existing) = standing()? {
                return Ok(unchanged(existing));
            }
            kind.is_some()
        }
        LinkStateSeen::ConfirmedHere | LinkStateSeen::Removed => {
            let existing = standing()?.ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_LINK,
                    "no link of that person to that person of the other vault stands here",
                )
            })?;
            if existing == state {
                return Ok(unchanged(existing));
            }
            there() == Some(others::PERSON)
        }
    };

    // A remote ID may also name a visible person here. Erasing either must remove the link.
    let mut sources = vec![RowKey::by_id(TABLE_ENTITY, args.here)];
    if local_person_there {
        sources.push(RowKey::by_id(TABLE_ENTITY, args.there));
    }
    let row = Link {
        persons: args,
        state,
        changed_at: act.cx.at,
    };
    let batch = put_from(act, key, &kinds::PERSON_LINK, &row, &sources)?;
    Ok(done(
        &LinkAnswer {
            state,
            changed: true,
        },
        batch,
    ))
}
