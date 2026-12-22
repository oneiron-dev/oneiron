//! A role's binding narrowed to the models its caller names ([`Bind::Scoped`]): values in, values out.
//!
//! The scope narrows and orders what the role is bound to here, for this caller. It binds no offer the role is not
//! bound to and lifts no rest, price or list of the caller's own. A scope that meets none of the role's offers leaves
//! none: the call ends as any call no offer can serve, and never on the role's own order.

use crate::forms::{Bind, Offer, PassedOver, Unable};
use crate::role_binding::{Binding, list_admits};
use std::collections::BTreeMap;

/// The offers of a scoped bind, by the FIRST named model that admits an offer's own; the offers of one named model
/// keep the order the role bound them in. An offer of no named model is passed over as one outside the list the call
/// was made with. Any other bind is handed back as it is.
pub(super) fn scoped(
    mut binding: Binding,
    bind: &Bind,
    offers: &BTreeMap<String, Offer>,
) -> Binding {
    let Bind::Scoped { models, .. } = bind else {
        return binding;
    };
    let place_of = |offer: &str| {
        let model = &offers.get(offer)?.model;
        models
            .iter()
            .position(|named| list_admits(std::slice::from_ref(named), model))
    };
    let mut admitted = Vec::new();
    for offer in std::mem::take(&mut binding.able) {
        match place_of(&offer) {
            Some(place) => admitted.push((place, offer)),
            None => binding.unable.push(PassedOver {
                offer,
                why: Unable::OutsideCallersModels,
            }),
        }
    }
    // A stable sort: within one named model the role's own order stands.
    admitted.sort_by_key(|(place, _)| *place);
    binding.able = admitted.into_iter().map(|(_, offer)| offer).collect();
    // Whose a voice that names no provider is: the first offer of the scope's, as of the role's in a plain bind.
    binding.first = binding.able.first().cloned();
    binding
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, PaidBy};
    use proptest::prelude::*;

    const MODELS: [&str; 5] = ["a/big", "a/big@2026-01", "b/mid", "c/small", "d/none"];

    fn offers(of: &[usize]) -> BTreeMap<String, Offer> {
        let offer = |(at, model): (usize, &usize)| {
            let name = format!("offer-{at}");
            let row = Offer {
                name: name.clone(),
                model: MODELS[*model].into(),
                provider: "p".into(),
                wire_model: name.clone(),
                kinds: vec![CallKind::Generate],
                paid: PaidBy::Free,
            };
            (name, row)
        };
        of.iter().enumerate().map(offer).collect()
    }

    fn bound(offers: &BTreeMap<String, Offer>) -> Binding {
        let able: Vec<String> = offers.keys().rev().cloned().collect();
        let gone = PassedOver {
            offer: "gone".into(),
            why: Unable::NotInCatalogue,
        };
        Binding {
            role: "chat".into(),
            first: able.first().cloned(),
            able,
            unable: vec![gone],
        }
    }

    fn scope(models: &[&str]) -> Bind {
        Bind::Scoped {
            role: "chat".into(),
            models: models.iter().map(|model| model.to_string()).collect(),
        }
    }

    #[test]
    fn a_scope_orders_by_its_own_models_and_keeps_the_roles_order_within_one() {
        let offers = offers(&[0, 2, 0, 3]);
        let role = bound(&offers);
        assert_eq!(role.able, ["offer-3", "offer-2", "offer-1", "offer-0"]);
        let scoped = scoped(role, &scope(&["b/mid", "a/big"]), &offers);
        assert_eq!(scoped.able, ["offer-1", "offer-2", "offer-0"]);
        assert_eq!(scoped.first.as_deref(), Some("offer-1"));
        let outside = PassedOver {
            offer: "offer-3".into(),
            why: Unable::OutsideCallersModels,
        };
        assert_eq!(scoped.unable.last(), Some(&outside));
    }

    #[test]
    fn a_scope_that_meets_no_offer_leaves_none_and_so_does_an_empty_one() {
        let offers = offers(&[0, 2]);
        for models in [&["d/none"][..], &[]] {
            let scoped = scoped(bound(&offers), &scope(models), &offers);
            assert!(scoped.able.is_empty() && scoped.first.is_none());
            assert_eq!(scoped.unable.len(), 3, "each is passed over, none is lost");
        }
    }

    proptest! {
        /// For every catalogue and every scope: nothing is bound that the role did not bind, nothing is lost, the
        /// order is the scope's and, within one named model, the role's. A plain bind is untouched.
        #[test]
        fn a_scope_only_narrows_and_orders(
            models in proptest::collection::vec(0..MODELS.len(), 0..12),
            named in proptest::collection::vec(0..MODELS.len(), 0..6),
        ) {
            let offers = offers(&models);
            let role = bound(&offers);
            let named: Vec<&str> = named.into_iter().map(|at| MODELS[at]).collect();
            let place = |offer: &String| {
                let model = &offers[offer].model;
                named.iter().position(|named| list_admits(&[named.to_string()], model))
            };
            let after = scoped(role.clone(), &scope(&named), &offers);
            let expected: Vec<String> = (0..named.len())
                .flat_map(|at| role.able.iter().filter(move |offer| place(offer) == Some(at)))
                .cloned()
                .collect();
            prop_assert_eq!(&after.able, &expected);
            let count = |binding: &Binding| binding.able.len() + binding.unable.len();
            prop_assert_eq!(count(&after), count(&role));
            let outside = |passed: &PassedOver| {
                passed.why == Unable::OutsideCallersModels && place(&passed.offer).is_none()
            };
            prop_assert!(after.unable.iter().skip(role.unable.len()).all(outside));
            prop_assert_eq!(scoped(role.clone(), &Bind::Role("chat".into()), &offers), role);
        }
    }

    #[test]
    fn a_scoped_bind_is_a_third_case_and_the_two_before_it_keep_their_bytes() {
        let bytes = |bind: &Bind| postcard::to_allocvec(bind).expect("plain data");
        assert_eq!(bytes(&Bind::Role("chat".into())), b"\x00\x04chat");
        assert_eq!(bytes(&Bind::Purpose("chat".into())), b"\x01\x04chat");
        assert_eq!(bytes(&scope(&["a/big"])), b"\x02\x04chat\x01\x05a/big");
        assert_eq!(bytes(&scope(&[])), b"\x02\x04chat\x00");
    }
}
