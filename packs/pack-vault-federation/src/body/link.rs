//! The link between one person in both vaults (old `crates/oneiron/src/federation/coreference.rs`): a row of the
//! pack's own table, keyed under the person HERE and written from that person's own row, so an erase of the person
//! takes it. Ids and a state: it says only that the two are one, pools no claims, carries no weight, and is shared
//! with no vault in this build. It is NOT a Claim of Memory's: the core's own reads give a Claim to every member
//! who reaches its place, and a link is the Owner's to read (`fed.read`). Its kind declares no shared reader rule,
//! so no pack that hears the kind is handed a link.

use super::{Act, done, not_of_this_vault, own_row, put_from, require_access, rows_here};
use crate::forms::{Link, LinkAnswer, LinkArgs, LinkStateSeen};
use crate::{kinds, others, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, read_entity};
use core_pack_api::rows::store::{Batch, RowKey};

/// The part of a link's key after its person: of the place, the other vault and that vault's id of the person.
const PURPOSE_LINK: Purpose = Purpose::new("fed.person_link");

/// The key of the link of `args` at the call's place: the stored id of the person here, then `/` and a
/// fingerprint. It hangs on the person's own row.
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

/// Writes the link in `state`, from the person's own row AND, when `there` is a person of this vault the act is
/// shown, from that person's row too: Memory's move brings the lineage, so an erase of EITHER person reaches the
/// row. A `there` that is no person the act is shown is an id the Owner typed of another vault's person, not an
/// id of this vault (NOTES.md). A person here whose row the act is not shown refuses the move.
fn set(act: &Act, args: &LinkArgs, state: LinkStateSeen) -> Result<Answer, Refusal> {
    let row = Link {
        persons: *args,
        state,
        changed_at: act.cx.at,
    };
    let mut sources = vec![RowKey::by_id(TABLE_ENTITY, args.here)];
    if read_entity(act.view, &EntityId(args.there))
        .is_some_and(|(_, entity)| entity.kind == others::PERSON)
    {
        sources.push(RowKey::by_id(TABLE_ENTITY, args.there));
    }
    let batch = put_from(act, key(act, args), &kinds::PERSON_LINK, &row, &sources)?;
    Ok(done(
        &LinkAnswer {
            state,
            changed: true,
        },
        batch,
    ))
}

/// The answer of a call that found the link standing in `state` and wrote nothing.
fn unchanged(state: LinkStateSeen) -> Answer {
    done(
        &LinkAnswer {
            state,
            changed: false,
        },
        Batch::new(),
    )
}

/// The state of the link of `args` when it stands (proposed or confirmed) at the call's place.
fn standing(act: &Act, args: &LinkArgs) -> Result<Option<LinkStateSeen>, Refusal> {
    Ok(own_row::<Link>(act, &key(act, args))?
        .map(|link| link.state)
        .filter(|state| *state != LinkStateSeen::Removed))
}

fn no_such_link() -> Refusal {
    Refusal::new(
        words::NO_SUCH_LINK,
        "no link of that person to that person of the other vault stands here",
    )
}

/// `fed.link.put`: a link is PROPOSED between a person of this vault, whose row the act is shown here and who is
/// in, and a person of another vault (an id the caller hands in: nothing proves that person before G59).
/// Proposing a link that stands writes nothing and answers its state with `changed: false`.
pub fn put(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    require_access(act)?;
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
    // The other vault and its person are ids the Owner typed of ANOTHER vault: a `vault` that is a row of this
    // vault, or a `there` that is a row of this vault and no person, would keep an id here no erase reaches.
    not_of_this_vault(act, &[args.vault])?;
    if read_entity(act.view, &EntityId(args.there))
        .is_some_and(|(_, entity)| entity.kind != others::PERSON)
    {
        return Err(Refusal::new(
            words::ID_OF_THIS_VAULT,
            "the person there is a row of this vault that is no person; nothing was kept",
        ));
    }
    match standing(act, &args)? {
        Some(state) => Ok(unchanged(state)),
        None => set(act, &args, LinkStateSeen::Proposed),
    }
}

/// `fed.link.confirm`: the caller says yes to a standing link on this side (old lines 44 to 75).
/// It records this side's yes alone, and the link stays PROVISIONAL: the far end is proved by nothing
/// here (`there` is an id the caller handed in), so the state it writes is `ConfirmedHere`, never a linked pair
/// (`LinkStateSeen::is_linked_pair` says what the run that joins the peer's verified yes owes).
pub fn confirm(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    require_access(act)?;
    match standing(act, &args)?.ok_or_else(no_such_link)? {
        LinkStateSeen::ConfirmedHere => Ok(unchanged(LinkStateSeen::ConfirmedHere)),
        _ => set(act, &args, LinkStateSeen::ConfirmedHere),
    }
}

/// `fed.link.remove`: remove a link that stands. Its row stays, removed (ids and a state), until the
/// person's erase: a row a body deletes comes back from a second machine, a state does not.
pub fn remove(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    require_access(act)?;
    standing(act, &args)?.ok_or_else(no_such_link)?;
    set(act, &args, LinkStateSeen::Removed)
}

/// The links inside the call's place, removed ones too. Every one is provisional.
pub fn links(act: &Act) -> Result<Vec<Link>, Refusal> {
    rows_here(act, &kinds::PERSON_LINK)
}
