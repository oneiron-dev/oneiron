//! Need N4 of the continuity plan (needs G61 and G114): what made the words of an act, from a body's answer and
//! the act's try to its receipt.
//!
//! A body names a model or a kit only with its answer (`Answer::served_by_model`, `Answer::handed_kit`), and only
//! the body of a verb whose declaration lists the effect for it; from any other verb the act is refused. The
//! Gate keeps the last of each on the try the act is a step of (`core_run::keep_made_with`), in the act's own
//! commit, and from then on every receipt of that try says it, the receipt of a refusal and of a hold too. An
//! act that is a step of no try says what its own answer named and hands nothing on: a person's own act says none.
//!
//! Not built: an act that was held and is resumed is a step of no try (`Flight::work_of_try`), so the receipt of
//! its end says none; the receipt of its hold, under the same call id, says what the try kept then. The held row
//! is written by position and cannot grow by the field that would freeze it.

use super::Flight;
use crate::types::{Origin, ReadState, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_pack_api::body::{EFFECT_A_MODEL_ANSWERS, EFFECT_COMPILES_A_KIT};
use core_rows::act::MadeWith;
use core_rows::store::{Batch, View};

/// What a body's answer named of what made its words.
#[derive(Clone, Debug, Default)]
pub(super) struct Named {
    pub(super) model: Option<(String, Option<String>)>,
    pub(super) kit: Option<Id>,
}

/// The try this act is a step of, while it is open on this machine.
fn open_try(view: &dyn View, f: &Flight) -> Option<core_run::TryRow> {
    core_run::read_work(view, f.work_of_try()?).and_then(|work| work.open_try()).and_then(|open| core_run::read_try(view, open))
}

/// What the try of this act keeps: what the receipt of a refusal or of a hold of the act says.
pub(super) fn kept(view: &dyn View, f: &Flight) -> Option<MadeWith> {
    open_try(view, f).as_ref().and_then(core_run::TryRow::made_with)
}

/// The door of what a body named. A model or a kit from a verb whose declaration does not list the effect for it
/// refuses the act (`gate.made_with_not_declared`). The two names of a model are a pack's words that receipts
/// carry to every machine: they are read by Secret's scan as a put of the pack's is (need SKILL-N4), and a name
/// that holds a value of a pattern other than `scan_allows` refuses the act. A model the answer named that is the
/// model asked is no other model: it is left out.
pub(super) fn checked(verb: &core_pack_api::VerbDecl, named: Named, scan_allows: Option<&Name>) -> Result<Named, Refusal> {
    let declared = |named: bool, effect: Name, what: &str| match named && !verb.effects.contains(&effect) {
        true => Err(Refusal::new(crate::words::MADE_WITH_NOT_DECLARED, format!("{} answered with {what}, and its declaration does not list the effect {effect}", verb.name))),
        false => Ok(()),
    };
    declared(named.model.is_some(), EFFECT_A_MODEL_ANSWERS, "the model that made its words")?;
    declared(named.kit.is_some(), EFFECT_COMPILES_A_KIT, "a kit it compiled")?;
    let model = named.model.map(|(model, answered)| (answered.filter(|other| *other != model), model)).map(|(answered, model)| (model, answered));
    let names = model.iter().flat_map(|(model, answered)| std::iter::once(model).chain(answered));
    if let Some(pattern) = names.into_iter().find_map(|name| core_secret::scan::first_pattern_in(name.as_bytes(), scan_allows)) {
        return Err(core_secret::scan::refused_for_pattern(&pattern, "the name of the model a body answered with"));
    }
    Ok(Named { model, kit: named.kit })
}

/// What the receipt of this act says made its words, from what its body named ([`checked`]) and what its try
/// keeps, and Run's batch that keeps what the body named for the later acts of the try. Run refuses for a try
/// whose fence no longer stands.
pub(super) fn of_act(gate: &Gate, read: &ReadState, f: &Flight, named: Named, times: Times) -> Result<(Option<MadeWith>, Batch), Refusal> {
    let view = &read.snapshot;
    let open = open_try(view, f);
    let kept = open.as_ref().and_then(core_run::TryRow::made_with);
    let kit = named.kit.or(open.as_ref().and_then(core_run::TryRow::handed_kit));
    let model = named.model.clone().or(kept.map(|kept| (kept.model, kept.answered)));
    let made_with = model.map(|(model, answered)| MadeWith { model, answered, kit });
    // The entry of a pack's work ends its try in this same commit (`work::batch_of`): no act of that try follows it.
    let keep = match open {
        Some(tr) if (named.model.is_some() || named.kit.is_some()) && !matches!(f.origin, Origin::Work { .. }) => {
            let here = core_run::Here { machine: MachineId(gate.machine), copy: gate.copy, now: times.authority };
            core_run::keep_made_with(view, &here, tr.reference(), named.model, named.kit)?
        }
        _ => Batch::new(),
    };
    Ok((made_with, keep))
}
