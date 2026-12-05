//! CF-13's own row (a pack's name and version -> the first hash that stood under them): no removal, forget, replace,
//! upgrade or reinstall deletes or changes it, so no path through those verbs brings another hash in under a version.
//! And card T13, PK-2: code switched off before its tick owes its test run again at switch-on.
use super::{
    WORK_TEST_RUN, accept_upgrade_given, forget, install_given, lift_hold, pins_owed_a_test_run, read_row, remove, switch_off, switch_on, upgrade,
    version_hash_key,
};
use crate::declaration::{ContentHash, Declaration, Version};
use crate::tests::{apply, mail, place, refused_with, store_with_core};
use crate::words;
use core_base::register::Name;
use core_rows::store::{View, Want};

fn changed(d: &Declaration) -> Declaration {
    let mut d = d.clone();
    d.words.receipt_words.push(Name::new("mail.changed"));
    d
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Install the declaration of that index, with Pack's hold of code on (true) or off.
    Install(usize, bool),
    Lift,
    Remove,
    Forget,
    Upgrade(usize),
    Accept,
}

/// Every path of the three readings, each ending with no catalogue row or a removed one: another hash under a version
/// that stood is refused at install, hold on or off. A candidate that never stood leaves no memory and stays free.
#[test]
fn cf_13_a_version_keeps_the_first_hash_that_stood_under_it_on_every_path() {
    use Step::*;
    let a = mail(Version::new(1, 0, 0));
    let c = mail(Version::new(1, 0, 1));
    let decls = [a.clone(), c.clone()];
    let paths: [(&str, Vec<Step>, Vec<&Declaration>); 5] = [
        ("hold on, install, lift, remove, install again, remove as a candidate", vec![Install(0, true), Lift, Remove, Install(0, true), Remove], vec![&a]),
        ("hold off, install, remove, hold on, install again, remove as a candidate", vec![Install(0, false), Remove, Install(0, true), Remove], vec![&a]),
        ("in force, removed and forgotten", vec![Install(0, false), Remove, Forget], vec![&a]),
        ("an accepted upgrade, removed and forgotten", vec![Install(0, false), Upgrade(1), Accept, Remove, Forget], vec![&a, &c]),
        ("two removals, the second version installed between", vec![Install(0, false), Remove, Install(1, false), Remove, Install(0, true), Remove], vec![&a, &c]),
    ];
    for (path, steps, stood) in paths {
        let (store, mut w) = store_with_core();
        for step in steps {
            let view = store.snapshot();
            let batch = match step {
                Install(i, hold) => install_given(&view, &decls[i], hold, place()).map(|r| r.1),
                Lift => lift_hold(&view, &a.name, place()),
                Remove => remove(&view, &a.name, place()),
                Forget => forget(&view, &a.name),
                Upgrade(i) => upgrade(&view, &decls[i], place()).map(|r| r.1),
                Accept => accept_upgrade_given(&view, &a.name, true, false, place()),
            };
            apply(&mut w, batch.unwrap_or_else(|e| panic!("{path}: {step:?} refused: {e}")));
        }
        for first in stood {
            let row = store.snapshot().get(&version_hash_key(&first.name, first.version)).unwrap_or_else(|| panic!("{path}: {} is remembered", first.version));
            assert_eq!(row.read::<ContentHash>(), Some(first.content_hash()), "{path}: the first hash of {}", first.version);
            for hold in [true, false] {
                refused_with(install_given(&store.snapshot(), &changed(first), hold, place()), words::ALREADY_INSTALLED);
            }
            install_given(&store.snapshot(), first, true, place()).unwrap_or_else(|e| panic!("{path}: the hash that stood comes back: {e}"));
        }
    }
    // The door as it reads today: a candidate that never stood, removed with no rows of its kinds, leaves nothing.
    let (store, mut w) = store_with_core();
    apply(&mut w, install_given(&store.snapshot(), &a, true, place()).unwrap().1);
    apply(&mut w, remove(&store.snapshot(), &a.name, place()).unwrap());
    assert!(store.snapshot().get(&version_hash_key(&a.name, a.version)).is_none());
    install_given(&store.snapshot(), &changed(&a), true, place()).expect("a candidate that never stood is free to change");
}

/// Card T13, PK-2: code in force with the hold off and switched off before its tick (whose run the tick drops) owes its
/// test run again at switch-on; code with a verdict for its hash owes none.
#[test]
fn t13_code_switched_off_before_its_tick_owes_its_test_run_again_at_switch_on() {
    let (store, mut w) = store_with_core();
    let a = mail(Version::new(1, 0, 0));
    apply(&mut w, install_given(&store.snapshot(), &a, false, place()).unwrap().1);
    apply(&mut w, switch_off(&store.snapshot(), &a.name, place()).unwrap());
    let owes = |b: &core_rows::store::Batch| b.wants.iter().any(|want| matches!(want, Want::Owe { work, .. } if *work == WORK_TEST_RUN));
    let on = switch_on(&store.snapshot(), &a.name, place()).unwrap();
    assert!(owes(&on), "the run is owed at switch-on: no verdict for the hash in force");
    apply(&mut w, on);
    assert_eq!(pins_owed_a_test_run(&read_row(&store.snapshot(), &a.name).unwrap().unwrap().1), vec![a.pin()]);
}
