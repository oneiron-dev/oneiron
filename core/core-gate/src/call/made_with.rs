//! Need N4 of the continuity plan (needs G61 and G114): what made the words of an act, from a body's answer and
//! the act's try to its receipt.
//!
//! A body names a model or a kit only with its answer (`Answer::served_by_model`, `Answer::handed_kit`), and only
//! the body of a verb whose declaration lists the effect for it; from any other verb the act is refused. A model
//! is named only AT THE MODEL SLOT ([`at_the_model_slot`]): by the pack that offers the slot, or by the entry that
//! fills the slot when that pack called it. The effect is a pack's own word; the slot is not. The
//! Gate keeps the last of each on the try the act is a step of (`core_run::keep_made_with`), in the act's own
//! commit, and from then on every receipt of that try says it, the receipt of a refusal and of a hold too. An
//! act that is a step of no try says what its own answer named and hands nothing on: a person's own act says none.
//!
//! An act that was held and goes on is a step of no try any more (`Flight::work_of_try`), and its request was made
//! before the hold: it says what the receipt of its hold said ([`at_the_hold`]), and so do the acts its body starts
//! after the go ([`handed_on`]). The held row keeps nothing of it.
//!
//! A second try of a work is given the kept answers of the first (GA-3) and asks no model again: until one of its
//! own steps names a model or a kit, its acts say what the try it goes on from kept (`core_run::made_with_so_far`).

use super::Flight;
use crate::Gate;
use crate::types::{Origin, ReadState, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_pack_api::body::{EFFECT_A_MODEL_ANSWERS, EFFECT_COMPILES_A_KIT, MODEL_NAME_BYTES};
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
    core_run::open_try_of(view, f.work_of_try()?)
}

/// What the receipt of this act's hold said, for an act that was held, or waited on a held act, and goes on now:
/// the key of its call names that receipt while the act is open (GA-3). None for every other act.
fn at_the_hold(view: &dyn View, f: &Flight) -> Option<MadeWith> {
    if f.resumed.is_none() && f.waited.is_none() {
        return None;
    }
    let hold =
        crate::commit::find_call(view, &f.call).filter(|kept| kept.end == ReceiptEnd::Held)?;
    crate::commit::read_receipt(view, &hold.receipt)?.made_with
}

/// What an act that is a step of no try hands to the acts its body starts: what the receipt of its hold said, or
/// what it was handed itself by the act whose body started it. An act of a try hands on its work instead.
pub(super) fn handed_on(view: &dyn View, f: &Flight) -> Option<MadeWith> {
    at_the_hold(view, f).or_else(|| f.from_outer.made_with.clone())
}

/// What stands for this act before its own answer, with its open try and the kit last handed on in it: what the
/// try keeps so far, or else what the receipt of its hold said or the act whose body started it handed on.
fn before_its_answer(
    view: &dyn View,
    f: &Flight,
) -> (Option<core_run::TryRow>, Option<MadeWith>, Option<Id>) {
    let open = open_try(view, f);
    let (of_try, kit) = open
        .as_ref()
        .map(|tr| core_run::made_with_so_far(view, tr))
        .unwrap_or_default();
    (open, of_try.or_else(|| handed_on(view, f)), kit)
}

/// What the receipt of a refusal or of a hold of the act says ([`before_its_answer`]).
pub(super) fn kept(view: &dyn View, f: &Flight) -> Option<MadeWith> {
    before_its_answer(view, f).1
}

/// Whether an act stands at the model slot (`tables::ports::MODEL_SLOT`): its verb is of the pack that offers the
/// slot, or the act is a fill of an operation of the slot that a verb of that pack called, for the filler its body
/// named (`Origin::Nested::fills`, which only the Gate's port call makes). A pack's own list of the ports it fills
/// gives nothing, and neither does a call of the slot by any other pack: a pack cannot fill the slot for itself to
/// name a model inside the try of the pack that called it.
pub(super) fn at_the_model_slot(gate: &Gate, owner: &Name, origin: &Origin) -> bool {
    let slot = crate::tables::ports::MODEL_SLOT;
    let Some(offers) = gate.tables.ports.owner_of(&slot) else {
        return false;
    };
    offers == owner
        || matches!(origin, Origin::Nested { fills: Some(fill), .. } if fill.line.port == slot && fill.by_pack == *offers)
}

/// The door of what a body named. A kit from a verb whose declaration does not list the effect for it refuses the
/// act (`gate.made_with_not_declared`), and so does a model from a verb that does not list its effect or does not
/// stand at the model slot (`at_the_slot`). The two names of a model are a pack's words that receipts
/// carry to every machine: a name that is empty or longer than [`MODEL_NAME_BYTES`] refuses the act
/// (`gate.model_name_out_of_bounds`); they are read by Secret's scan as a put of the pack's is (need SKILL-N4), and
/// a name that holds a value of a pattern other than `scan_allows` refuses the act. A model the answer named that
/// is the model asked is no other model: it is left out.
pub(super) fn checked(
    verb: &core_pack_api::VerbDecl,
    at_the_slot: bool,
    named: Named,
    scan_allows: Option<&Name>,
) -> Result<Named, Refusal> {
    let not_declared = |why: String| {
        Err(Refusal::new(
            crate::words::MADE_WITH_NOT_DECLARED,
            format!("{} answered with {why}", verb.name),
        ))
    };
    if named.model.is_some() && !(at_the_slot && verb.effects.contains(&EFFECT_A_MODEL_ANSWERS)) {
        return not_declared(format!(
            "the model that made its words: only a verb that lists the effect {EFFECT_A_MODEL_ANSWERS}, of the pack that offers the port {} or filling an operation of it that this pack called, names a model",
            crate::tables::ports::MODEL_SLOT
        ));
    }
    if named.kit.is_some() && !verb.effects.contains(&EFFECT_COMPILES_A_KIT) {
        return not_declared(format!(
            "a kit it compiled, and its declaration does not list the effect {EFFECT_COMPILES_A_KIT}"
        ));
    }
    let model = named
        .model
        .map(|(model, answered)| (answered.filter(|other| *other != model), model))
        .map(|(answered, model)| (model, answered));
    let names = || {
        model
            .iter()
            .flat_map(|(model, answered)| std::iter::once(model).chain(answered))
    };
    if names().any(|name| name.trim().is_empty() || name.len() > MODEL_NAME_BYTES) {
        return Err(Refusal::new(
            crate::words::MODEL_NAME_OUT_OF_BOUNDS,
            format!(
                "{} answered with a name of a model that is empty or longer than {MODEL_NAME_BYTES} bytes",
                verb.name
            ),
        ));
    }
    if let Some(pattern) =
        names().find_map(|name| core_secret::scan::first_pattern_in(name.as_bytes(), scan_allows))
    {
        return Err(core_secret::scan::refused_for_pattern(
            &pattern,
            "the name of the model a body answered with",
        ));
    }
    Ok(Named {
        model,
        kit: named.kit,
    })
}

/// What the receipt of this act says made its words, from what its body named ([`checked`]) and what stands for it
/// before its answer, and Run's batch that keeps what the body named for the later acts of the try. Run refuses for
/// a try whose fence no longer stands.
pub(super) fn of_act(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    named: Named,
    times: Times,
) -> Result<(Option<MadeWith>, Batch), Refusal> {
    let view = &read.snapshot;
    let (open, kept, kit_of_try) = before_its_answer(view, f);
    let kit = named
        .kit
        .or(kit_of_try)
        .or(kept.as_ref().and_then(|kept| kept.kit));
    let model = named
        .model
        .clone()
        .or(kept.map(|kept| (kept.model, kept.answered)));
    let made_with = model.map(|(model, answered)| MadeWith {
        model,
        answered,
        kit,
    });
    // The entry of a pack's work ends its try in this same commit (`work::batch_of`): no act of that try follows it.
    let keep = match open {
        Some(tr)
            if (named.model.is_some() || named.kit.is_some())
                && !matches!(f.origin, Origin::Work { .. }) =>
        {
            let here = core_run::Here {
                machine: MachineId(gate.machine),
                copy: gate.copy,
                now: times.authority,
            };
            core_run::keep_made_with(view, &here, tr.reference(), named.model, named.kit)?
        }
        _ => Batch::new(),
    };
    Ok((made_with, keep))
}
