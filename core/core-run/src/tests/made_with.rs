//! What made the words of a try's acts (need N4 of the continuity plan; `record::keep_made_with`), on one Store.

use super::*;
use core_rows::act::MadeWith;
use proptest::prelude::*;

fn keep(a: &Bench, t: TryId, model: Option<(&str, Option<&str>)>, kit: Option<Id>, now: u64) -> Result<Batch, Refusal> {
    let model = model.map(|(model, named)| (model.to_string(), named.map(str::to_string)));
    keep_made_with(&a.view(), &a.here(now), a.tr(t).reference(), model, kit)
}

/// The try keeps the LAST of each: a kit alone names no model; a model that answers takes the place of the model
/// kept and of the other model its answer named, and leaves the kit; what is kept already is not written again.
/// RN-3 holds for it as for every move of a try: a closed try keeps nothing more.
#[test]
fn a_try_keeps_the_last_model_and_the_last_kit_and_a_closed_try_keeps_nothing_more() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    assert_eq!((a.tr(t).made_with(), a.tr(t).handed_kit()), (None, None));
    a.apply(keep(&a, t, None, Some(id("kit 1")), 1), 1);
    assert_eq!((a.tr(t).made_with(), a.tr(t).handed_kit()), (None, Some(id("kit 1"))), "a kit alone made no words");
    a.apply(keep(&a, t, Some(("stand-in/a@1", Some("stand-in/quiet@7"))), None, 2), 2);
    let says = |model: &str, answered: Option<&str>, kit: &str| Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit: Some(id(kit)) });
    assert_eq!(a.tr(t).made_with(), says("stand-in/a@1", Some("stand-in/quiet@7"), "kit 1"));
    let again = keep(&a, t, Some(("stand-in/a@1", Some("stand-in/quiet@7"))), Some(id("kit 1")), 3).expect("the move is allowed");
    assert!(again.wants.is_empty() && again.expects.is_empty(), "what is kept already is not written again");
    a.apply(keep(&a, t, Some(("stand-in/b@1", None)), None, 4), 4);
    assert_eq!(a.tr(t).made_with(), says("stand-in/b@1", None, "kit 1"), "the other model the answer before named does not outlive it");
    a.apply(keep(&a, t, None, Some(id("kit 2")), 5), 5);
    assert_eq!(a.tr(t).made_with(), says("stand-in/b@1", None, "kit 2"));

    a.apply(end(&a.view(), &a.here(6), a.tr(t).reference(), &worker(ma(), "boot 1"), EndHow::Done), 6);
    assert_eq!(word(keep(&a, t, Some(("stand-in/c@1", None)), None, 7)), words::TRY_CLOSED);
    assert_eq!(a.tr(t).made_with(), says("stand-in/b@1", None, "kit 2"), "the closed try says what made its words");
}

/// A next try of a work says what the try it goes on from kept, until one of its own steps names a model or a
/// kit: it is given the kept answers of the first try and asks no model again. The first step of it that names one
/// takes over what was kept, so its row says both. A try of another work says none.
#[test]
fn a_next_try_says_what_the_try_it_goes_on_from_kept_until_its_own_steps_name_one() {
    let mut a = Bench::a();
    let t1 = a.running(new_work("w", retaken()), 0);
    a.apply(keep(&a, t1, Some(("stand-in/a@1", None)), Some(id("kit 1")), 1), 1);
    let (work, holder) = (a.tr(t1).work(), worker(ma(), "boot 1"));
    a.apply(end(&a.view(), &a.here(2), a.tr(t1).reference(), &holder, EndHow::Failed { cause: Name::new("test.flaky") }), 2);
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Core).unwrap();
    a.apply(Ok(batch), 3);
    let says = |model: &str, kit: &str| Some(MadeWith { model: model.to_string(), answered: None, kit: Some(id(kit)) });
    assert_eq!((a.tr(t2).made_with(), a.tr(t2).goes_on_from()), (None, Some(t1)), "the row of the second try names nothing yet");
    assert_eq!(made_with_so_far(&a.view(), &a.tr(t2)), (says("stand-in/a@1", "kit 1"), Some(id("kit 1"))));
    a.claim(t2, holder, 4);
    a.start(t2, holder, 4);
    a.apply(keep(&a, t2, None, Some(id("kit 2")), 5), 5);
    assert_eq!(a.tr(t2).made_with(), says("stand-in/a@1", "kit 2"), "its first step that names one takes over the model that was kept");
    assert_eq!(a.tr(t1).made_with(), says("stand-in/a@1", "kit 1"), "and the row of the first try is as it was");
    let other = a.running(new_work("another", effect()), 6);
    assert_eq!(made_with_so_far(&a.view(), &a.tr(other)), (None, None), "a try of another work says none");
}

proptest! {
    /// "The last of each", for every order of steps: after any run of steps that name a model, a kit, both or
    /// neither, the try says the model of the last step that named one, with the other model that same step
    /// named, and the kit of the last step that handed one.
    #[test]
    fn after_any_steps_a_try_says_the_last_model_named_and_the_last_kit_handed(
        steps in proptest::collection::vec((proptest::option::of((0u8..3, proptest::option::of(0u8..3))), proptest::option::of(0u8..3)), 0..12),
    ) {
        let mut a = Bench::a();
        let t = a.running(new_work("w", effect()), 0);
        let (mut model, mut kit) = (None, None);
        for (n, (named, handed)) in steps.into_iter().enumerate() {
            let now = n as u64 + 1;
            let named = named.map(|(asked, said)| (format!("stand-in/{asked}@1"), said.map(|said| format!("stand-in/{said}@1"))));
            let handed = handed.map(|kit| id(&format!("kit {kit}")));
            let batch = keep_made_with(&a.view(), &a.here(now), a.tr(t).reference(), named.clone(), handed).expect("the move is allowed");
            if !batch.wants.is_empty() {
                a.apply(Ok(batch), now);
            }
            (model, kit) = (named.or(model), handed.or(kit));
        }
        prop_assert_eq!(a.tr(t).handed_kit(), kit);
        prop_assert_eq!(a.tr(t).made_with(), model.map(|(model, answered)| MadeWith { model, answered, kit }));
    }
}
