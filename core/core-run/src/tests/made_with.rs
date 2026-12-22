//! What made the words of a try's acts (need N4 of the continuity plan; `record::keep_made_with`), on one Store.

use super::*;
use core_rows::act::MadeWith;
use proptest::prelude::*;

fn keep(a: &Bench, t: TryId, model: Option<(&str, Option<&str>)>, kit: Option<Id>, now: u64) -> Result<Batch, Refusal> {
    let model = model.map(|(model, named)| (model.to_string(), named.map(str::to_string)));
    keep_made_with(&a.view(), &a.here(now), a.tr(t).reference(), model, kit)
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
}
