//! `proofs-harness`: the eight harnesses that hold the rules (design chapter 3, "The eight harnesses, and how
//! 301 rules are held"). This is the joining side: for each harness the trait a type, a view, a verb or a move
//! claims, and the property every claim is held to.
//!
//! | Harness | Module | Who joins, by what | The line |
//! |---|---|---|---|
//! | H1 laws | [`laws`] | a type, by [`laws::Meet`], [`laws::Join`] or [`laws::Monoid`]; a step, by naming it | `join!(h1_x: laws::meet(values()));` |
//! | H2 two copies | [`two_copies`] | a move, by [`two_copies::Apart`] | `join!(h2_x: two_copies::converge::<X>());` |
//! | H3 used once | [`used_once`] | a thing used once, by [`used_once::UsedOnce`] | `join!(h3_x: used_once::at_most_one::<X>());` |
//! | H4 twin vaults | [`twin_vaults`] | a read verb, by its declaration ([`twin_vaults::ReadVerb`]) | `join!(h4_x: twin_vaults::same_bytes(&verb, twins()));` |
//! | H5 fold equals stored | [`fold_stored`] | a kept view, by [`fold_stored::KeptView`] | `join!(h5_x: fold_stored::equals::<X>());` |
//! | H6 change equals whole | [`change_whole`] | a view with a reader, by [`change_whole::Sent`] | `join!(h6_x: change_whole::equals::<X>());` |
//! | H7 one form | [`one_form`] | a form, by [`one_form::Form`] and its golden bytes | `join!(h7_x: one_form::holds(values()));` |
//! | H8 it ends | [`it_ends`] | a loop, by its measure ([`it_ends::Measured`]) or its row on the wait list ([`it_ends::Declared`]) | `join!(h8_x: it_ends::within_its_measure::<X>());` |
//!
//! A joining crate names this crate under `[dev-dependencies]` and writes one [`join!`] line in its tests; the
//! test's name starts with the harness (`h4_`), so `cargo test -- --list` is the list of who joined what. This
//! crate names the value crates only and gets everything else handed in. The model checks inside H2 and H3
//! (every order of events) come after gate G1; until then each runs its twin as a property test.
//!
//! Beside the harnesses, [`recording`] holds the two helpers the tests of several crates share: a sandbox and a
//! recipient that record what they are handed, and the search of a value in bytes. For the first it names Secret,
//! whose two port traits it fills.

pub mod change_whole;
pub mod fold_stored;
pub mod it_ends;
pub mod laws;
pub mod one_form;
pub mod recording;
pub mod twin_vaults;
pub mod two_copies;
pub mod used_once;

/// The generator of cases. A joining crate takes it from here and needs no line of its own for it.
pub use proptest;

use proptest::strategy::Strategy;
use proptest::test_runner::{Config, TestCaseError, TestError, TestRunner};
use std::fmt;

/// A rule that did not hold, with the smallest case found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub harness: &'static str,
    pub what: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.harness, self.what)
    }
}

/// What every check of a harness answers with.
pub type Held = Result<(), Fault>;

/// One rule inside a property: `Err(rule)` when it does not hold.
pub fn claim(holds: bool, rule: &str) -> Result<(), String> {
    if holds { Ok(()) } else { Err(rule.to_string()) }
}

/// Holds one property over generated cases. A case that breaks it is shrunk, and the fault names the smallest.
/// The number of cases is proptest's own (`PROPTEST_CASES` at run time; 256 without it).
pub fn hold<S>(harness: &'static str, cases: S, property: impl Fn(S::Value) -> Result<(), String>) -> Held
where
    S: Strategy,
    S::Value: fmt::Debug,
{
    let mut runner = TestRunner::new(Config { failure_persistence: None, ..Config::default() });
    match runner.run(&cases, |case| property(case).map_err(TestCaseError::fail)) {
        Ok(()) => Ok(()),
        Err(TestError::Fail(rule, smallest)) => Err(Fault { harness, what: format!("{rule}\nsmallest case: {smallest:#?}") }),
        Err(TestError::Abort(why)) => Err(Fault { harness, what: format!("no cases could be made: {why}") }),
    }
}

/// The one line that joins a harness: a test of the name given, which fails with the fault a check answers.
///
/// `proofs_harness::join!(h1_level_is_a_meet: laws::meet(levels()));`
#[macro_export]
macro_rules! join {
    ($test:ident: $held:expr) => {
        #[test]
        fn $test() {
            let held: $crate::Held = $held;
            if let Err(fault) = held {
                panic!("{fault}");
            }
        }
    };
}
