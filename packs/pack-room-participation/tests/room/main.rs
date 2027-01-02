//! Signed room calls in a rooted vault. A memory record stands for a turn naming nobody.
//! Talk tests exercise real posts and dispatch wakes, and the facet tests their runs too.

mod cards;
mod facets;
mod line;
mod talk;

use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_room_participation::forms::{Who, WhoArgs};
use pack_room_participation::{body, declaration, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, models::id};
use serde::Serialize;

fn home() -> Place {
    Place::whole_world(id("home world"))
}

fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}

fn room() -> Id {
    id("a room")
}

fn installed(build: Build) -> Vault {
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in packs {
        vault.install(&pack);
    }
    vault
}

fn vault() -> Vault {
    installed(
        Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()),
    )
}

fn id_of(turn: &RowKey) -> Id {
    Id::from_stored(&turn.key[..33]).expect("a note's key is its id")
}

fn task_from(vault: &mut Vault, turn: &RowKey, holder: &LetIn) {
    assign_work(vault, home(), id_of(turn), holder);
}

fn assign_work(vault: &mut Vault, place: Place, origin: Id, speaker: &LetIn) -> Id {
    use pack_tasks::forms::{CreateArgs, Created};
    let create = CreateArgs {
        assignee: Some(speaker.person.0),
        origin: Some(origin),
        ..CreateArgs::line("inspect the pump")
    };
    let made: Created = vault.owner(pack_tasks::verbs::CREATE, &create, place);
    made.task
}

fn turn(vault: &mut Vault, text: &str) -> RowKey {
    vault.keep_record(text, home())
}

fn agent(vault: &mut Vault, label: &str) -> LetIn {
    let agent = vault.let_in_agent(label, Some(home()));
    vault.give(
        Holder::person(agent.person),
        None,
        &[verbs::CLAIM, verbs::OFFER_POST, pack_tasks::verbs::LIST],
        Reach::At(home()),
    );
    agent
}

fn write_as<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T) -> Result<(), Refusal> {
    write_as_at(vault, who, verb, args, home())
}

fn write_as_at<T: Serialize>(
    vault: &mut Vault,
    who: &LetIn,
    verb: Name,
    args: &T,
    place: Place,
) -> Result<(), Refusal> {
    let answer = vault.call_at(Some(*who), verb.clone(), args, place);
    let (_, receipt) = vault.settled(answer).map_err(|(reason, _)| reason)?;
    assert_eq!((receipt.verb, receipt.end), (verb, ReceiptEnd::Applied));
    Ok(())
}

fn who(vault: &mut Vault, turns: &[RowKey]) -> Who {
    vault.owner(verbs::WHO, &WhoArgs { room: room(), thread: None, turns: turns.to_vec() }, home())
}

fn rows_of_the_pack(vault: &mut Vault) -> [usize; 4] {
    let rows = vault.rows_and_reopen();
    [kinds::CLAIM, kinds::OFFER, kinds::OFFER_ANSWER, kinds::VOTE]
        .map(|table| rows.iter().filter(|(key, _)| key.table == table).count())
}

fn own_acts(receipts: &[Receipt], verb: &Name) -> usize {
    receipts
        .iter()
        .filter(|receipt| {
            &receipt.verb == verb && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack
        })
        .count()
}
