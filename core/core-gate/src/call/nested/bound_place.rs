//! Where a Setting a body reads was set (`core_pack_api::CoreCalls::setting_decided`): every place whose own value is
//! the one in force, the narrowest first, and the signed acts behind it.
//!
//! The places are those of the ONE read the Gate judged for the act (`core_setting::value_with_contributors`): a bound
//! set at another Project of its chain is told at that Project, never at the one the caller stands in. An act is named
//! from the vault's log of acts: its moment, and the person its frame names, else the person its key speaks for, or the
//! machine its key stood for.

use crate::folded::Folded;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{DecidedAt, SettingDecided, SigningAct};
use core_rows::store::View;
use core_setting::{KeyTable, ReadAt};

/// The act `act` of the vault's log, with who signed it; `None` where the vault cannot name its signer.
pub(crate) fn signing_act(whole: &dyn View, folded: &Folded, act: &Id) -> Option<SigningAct> {
    let signed = core_vault::log::act(whole, &core_vault::ActId(*act))?;
    let person = signed.body.actor.or_else(|| {
        let person = folded.people.person_of_key(&signed.body.signer);
        person.map(Into::into)
    });
    let machine = || {
        let machine = folded.machine.machine_of_key(&signed.body.signer)?;
        let (act, seen) = (signed.id(), &signed.body.parents);
        let stood = folded
            .machine
            .stood_for(&machine, &act, seen, folded.ancestry());
        stood.then_some(Holder::machine(machine.0))
    };
    let who = person.map(Holder::person).or_else(machine)?;
    Some(SigningAct {
        act: *act,
        at: signed.body.at,
        who,
    })
}

/// The value of `key`, a key of the pack `owner`, for the reader `at`, with every place that decided it.
pub(crate) fn decided(
    whole: &dyn View,
    folded: &Folded,
    keys: &KeyTable,
    owner: &Name,
    key: &Name,
    at: &ReadAt,
) -> Result<SettingDecided, Refusal> {
    let (origin, by) = core_setting::value_with_contributors(
        whole,
        &folded.setting,
        keys,
        owner,
        key,
        at,
        folded.rooted,
    )?;
    let by = by.into_iter().map(|(place, acts)| {
        let named = acts
            .iter()
            .filter_map(|act| signing_act(whole, folded, act));
        DecidedAt {
            place,
            acts: named.collect(),
        }
    });
    Ok(SettingDecided {
        value: origin.in_force.value,
        mark: origin.mark,
        by: by.collect(),
    })
}
