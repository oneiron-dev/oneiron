//! The link between one person in both vaults (old `crates/oneiron/src/federation/coreference.rs`): a row of the
//! pack's own table, keyed under the person HERE and written from that person's own row, so an erase of the person
//! takes it. Ids and a state: it says only that the two are one, pools no claims, carries no weight, and is shared
//! with no vault in this build. It is NOT a Claim of Memory's: the core's own reads give a Claim to every member
//! who reaches its place, and a link is the Owner's to read (`fed.read`).

use super::{Act, done, own_row, owner_decided, unreadable};
use crate::forms::{Link, LinkAnswer, LinkArgs, LinkStateSeen};
use crate::{kinds, others, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, read_entity};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::Answer;

/// The part of a link's key after its person: of the place, the other vault and that vault's id of the person.
const PURPOSE_LINK: Purpose = Purpose::new("fed.person_link");

/// The key of the link of `args` at the call's place: the stored id of the person here, then `/` and a
/// fingerprint. It hangs on the person's own row.
fn key(act: &Act, args: &LinkArgs) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    let rest = Id::of(PURPOSE_LINK, &[&place, &args.vault.to_stored(), &args.there.to_stored()]);
    RowKey::new(kinds::PERSON_LINK, [&args.here.to_stored()[..], b"/", &rest.to_stored()[..]].concat())
}

/// Writes the link in `state`, from the person's own row: Memory's move brings the lineage, so the reader rule and
/// an erase of the person reach the row. A person whose row the act is not shown refuses the move.
fn set(act: &Act, args: &LinkArgs, state: LinkStateSeen) -> Result<Answer, Refusal> {
    let writer = act.core.memory().writer().ok_or_else(|| Refusal::new(words::OWNER_ONLY, "a link is written by the Owner, and this act has no proved writer"))?;
    let row = Link { persons: *args, state, changed_at: act.cx.at };
    let draft = Draft::in_form(key(act, args), kinds::PERSON_LINK, act.cx.place, &row).map_err(|_| unreadable("a link"))?;
    let kind = act.d.kinds.iter().find(|kind| kind.name == kinds::PERSON_LINK).expect("a kind of the pack");
    let batch = act.core.memory().put_table_row(act.view, kind, &WriteContext { writer, at: act.cx.at }, draft, &[RowKey::by_id(TABLE_ENTITY, args.here)])?;
    Ok(done(&LinkAnswer { state }, batch))
}

/// The state of the link of `args` when it stands (proposed or confirmed) at the call's place.
fn standing(act: &Act, args: &LinkArgs) -> Result<Option<LinkStateSeen>, Refusal> {
    Ok(own_row::<Link>(act, &key(act, args))?.map(|link| link.state).filter(|state| *state != LinkStateSeen::Removed))
}

fn no_such_link() -> Refusal {
    Refusal::new(words::NO_SUCH_LINK, "no link of that person to that person of the other vault stands here")
}

/// `fed.link.put`: a link is PROPOSED between a person of this vault, whose row the act is shown here and who is
/// in, and a person of another vault. Proposing a link that stands writes nothing and answers its state.
pub fn put(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let person = read_entity(act.view, &EntityId(args.here)).filter(|(row, entity)| {
        row.place.is_inside(&act.cx.place) && entity.kind == others::PERSON && entity.fields.get(others::PERSON_STANDING).map(String::as_str) == Some("in")
    });
    if person.is_none() {
        return Err(Refusal::new(words::NO_SUCH_PERSON, "no person by that id who is in the vault at this place"));
    }
    match standing(act, &args)? {
        Some(state) => Ok(done(&LinkAnswer { state }, Batch::new())),
        None => set(act, &args, LinkStateSeen::Proposed),
    }
}

/// `fed.link.confirm`: the Owner confirms a link that stands; nothing else confirms one (old lines 44 to 75).
pub fn confirm(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    match standing(act, &args)?.ok_or_else(no_such_link)? {
        LinkStateSeen::Confirmed => Ok(done(&LinkAnswer { state: LinkStateSeen::Confirmed }, Batch::new())),
        _ => set(act, &args, LinkStateSeen::Confirmed),
    }
}

/// `fed.link.remove`: the Owner removes a link that stands. Its row stays, removed (ids and a state), until the
/// person's erase: a row a body deletes comes back from a second machine, a state does not.
pub fn remove(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    standing(act, &args)?.ok_or_else(no_such_link)?;
    set(act, &args, LinkStateSeen::Removed)
}

/// The links inside the call's place, removed ones too.
pub fn links(act: &Act) -> Result<Vec<Link>, Refusal> {
    let inside = act.view.scan(&kinds::PERSON_LINK, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&act.cx.place));
    inside.map(|(_, row)| row.read_in_form::<Link>().map_err(|_| unreadable("a stored link"))).collect()
}
