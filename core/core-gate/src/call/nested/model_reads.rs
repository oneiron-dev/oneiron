//! The three doors by which a body reads which model made a thing (needs CORR-MADE-WITH, PERSONA-N5-RECEIPT-READ and
//! MR-SAID-DROP of the core wave): the model on the receipt of the act that wrote a row at a version the act is
//! shown, the models of a person's acts as that person's own data, and Secret's scan run for a body before it puts.
//! Each reads the receipt heads (`Receipt::made_with`, need N4) through the Gate's own snapshot and hands on no other
//! word of a receipt.

use crate::types::{Receipt, ReceiptId};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, Reach};
use core_pack_api::{MODELS_OF_ACTS_PAGE, ModelOfAct, READ_MODELS_OF_ACTS};
use core_rows::act::MadeWith;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;

/// The model named on the head of the receipt `basis` (a row's `Stamp::basis`), read through `store`. A receipt
/// that travels is read whether it was signed here or on another machine of the vault.
pub(super) fn made_with_of_receipt(store: &dyn View, basis: Id) -> Option<MadeWith> {
    store
        .get(&crate::commit::receipt_key(&ReceiptId(basis)))?
        .read_in_form::<Receipt>()
        .ok()?
        .made_with
}

/// Whether the act may read the models of `person`'s acts. Every pack the answer reaches is judged, whoever's hand
/// started the act: the `pack` whose body asks and, when another body called this act, the `calling` pack it
/// answers to. Each must hold a standing yes of `person`'s over their own data that names [`READ_MODELS_OF_ACTS`]
/// for the whole vault (Grant's own judgement, `core_grant::judge_own_data`, which refuses first a person who is not
/// in the vault), and the act must be `person`'s own or the asking pack's own work: a pack the person said yes to
/// does not read them inside another person's act, whose answer would tell that person. No Owner, role or Grant
/// given by anyone else lets a pack through, and neither does the person's own hand without that yes.
pub(super) fn may_read_models_of(
    folded: &crate::folded::Folded,
    actor: &Holder,
    pack: &Name,
    calling: Option<&Name>,
    person: Id,
    place: Place,
) -> Result<(), Refusal> {
    let holder = core_decls::grant::pack_holder(pack);
    let theirs_or_the_packs = actor.person_id() == Some(person) || *actor == holder;
    let chain = core_scope::ParentChain::alone(place);
    let yes = |pack: &Name| {
        // Explicitly allowlisted by the live `max_hops` source guard: `OwnData` grants are
        // strictly non-delegable (no `Delegate` chains).
        matches!(
            core_grant::judge_own_data(
                &core_decls::grant::pack_holder(pack),
                &READ_MODELS_OF_ACTS,
                core_people::PersonId(person),
                &Reach::Vault,
                &folded.grant,
                &folded.people,
                &chain
            ),
            core_grant::Verdict::Yes(_)
        )
    };
    if theirs_or_the_packs && std::iter::once(pack).chain(calling).all(yes) {
        return Ok(());
    }
    let why = format!(
        "the models of a person's acts are that person's own data: read only by a pack they gave {READ_MODELS_OF_ACTS}, in their own act or the pack's own work"
    );
    Err(Refusal::new(
        core_pack_api::words::PERSONS_MODELS_NOT_SHOWN,
        why,
    ))
}

/// The acts of `person` (proved actor, or the one the act was for) whose receipt heads name a model, by (moment,
/// receipt) strictly after `after`, at most [`MODELS_OF_ACTS_PAGE`]. As built, every travelling receipt head is
/// read for each page; a receipt that arrives later from another machine with an earlier moment sorts before a
/// page already read.
pub(super) fn models_of_acts(
    store: &dyn View,
    person: Id,
    after: Option<(Moment, Id)>,
) -> Vec<ModelOfAct> {
    let heads = store
        .scan(&crate::kinds::TABLE_RECEIPT, b"")
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok());
    let theirs = heads.filter(|r| {
        [r.actor, r.for_whom]
            .iter()
            .any(|h| h.person_id() == Some(person))
    });
    let mut acts: Vec<ModelOfAct> = theirs
        .filter_map(|r| {
            Some(ModelOfAct {
                receipt: r.id.0,
                verb: r.verb,
                at: r.at,
                made_with: r.made_with?,
            })
        })
        .filter(|m| after.is_none_or(|after| (m.at, m.receipt) > after))
        .collect();
    acts.sort_by_key(|m| (m.at, m.receipt));
    acts.truncate(MODELS_OF_ACTS_PAGE);
    acts
}
