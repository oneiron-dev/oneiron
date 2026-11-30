//! H1 Laws: one generic test per kind of law (design chapter 5). A type joins by claiming the trait; a step
//! joins by being named in the line. A law gives one of three things for free: any order, twice, or apart and
//! merged later.
//!
//! The traits here hold no rule: each points at the type's own operation, which stays where it is.

use crate::{Held, claim, hold};
use proptest::strategy::Strategy;
use std::fmt::Debug;

const H1: &str = "H1 laws";

// TRIAL[seam-h1-meet]: the shape of `core_scope::stricter::Meet`, which a proof crate may not name; when that trait is a seam, this one is it.
/// A value with a meet, the stricter of two: the widest value inside both, or `None` when they share nothing.
pub trait Meet: Sized {
    fn meet(&self, other: &Self) -> Option<Self>;
}

/// Two versions of one row from two machines, joined (one of the eight merge classes).
pub trait Join: Sized {
    fn join(&self, other: &Self) -> Self;
}

/// Parts that add up: an amount, a count, a sequence.
pub trait Monoid: Sized {
    /// True for a sum, where the order of the parts does not matter; false for a sequence, where the order is
    /// the content.
    const ANY_ORDER: bool;
    /// The part that changes nothing. A fold over a set that may be empty starts here.
    fn nothing() -> Self;
    fn add(&self, other: &Self) -> Self;
}

/// The meet of two results, where "they share nothing" absorbs.
fn meet_of<T: Meet>(a: &Option<T>, b: &Option<T>) -> Option<T> {
    a.as_ref().zip(b.as_ref()).and_then(|(a, b)| a.meet(b))
}

/// LAW-1: a meet is the same either way round, in any grouping, and applied to itself.
pub fn meet<T: Meet + Clone + PartialEq + Debug>(values: impl Strategy<Value = T> + Clone) -> Held {
    hold(H1, (values.clone(), values.clone(), values), |(a, b, c)| {
        claim(a.meet(&b) == b.meet(&a), "the meet differs with the side a value stands on")?;
        claim(a.meet(&a) == Some(a.clone()), "the meet of a value with itself is not that value")?;
        claim(meet_of(&a.meet(&b), &Some(c.clone())) == meet_of(&Some(a), &b.meet(&c)), "the meet differs with the grouping")
    })
}

/// LAW-16: a join is the same either way round, in any grouping, and applied to itself; so copies that took
/// in the same rows agree, in any order of arrival, with repeats.
pub fn join<T: Join + Clone + PartialEq + Debug>(values: impl Strategy<Value = T> + Clone) -> Held {
    hold(H1, (values.clone(), values.clone(), values), |(a, b, c)| {
        claim(a.join(&b) == b.join(&a), "the join differs with the side a value stands on")?;
        claim(a.join(&a) == a, "the join of a value with itself is not that value")?;
        claim(a.join(&b).join(&c) == a.join(&b.join(&c)), "the join differs with the grouping")
    })
}

/// A sum or a sequence: any grouping, and `nothing` changes nothing; for a sum also any order.
pub fn monoid<T: Monoid + Clone + PartialEq + Debug>(values: impl Strategy<Value = T> + Clone) -> Held {
    hold(H1, (values.clone(), values.clone(), values), |(a, b, c)| {
        claim(a.add(&b).add(&c) == a.add(&b.add(&c)), "the sum differs with the grouping")?;
        claim(T::nothing().add(&a) == a && a.add(&T::nothing()) == a, "adding nothing changes the value")?;
        claim(!T::ANY_ORDER || a.add(&b) == b.add(&a), "the sum differs with the order of its parts")
    })
}

/// A step that keeps the order of a meet: a value that is no wider goes to a value that is no wider.
pub fn monotone<A, B>(values: impl Strategy<Value = A> + Clone, step: impl Fn(&A) -> B) -> Held
where
    A: Meet + Clone + Debug,
    B: Meet + Clone + PartialEq + Debug,
{
    hold(H1, (values.clone(), values), |(a, b)| {
        let Some(narrower) = a.meet(&b) else { return Ok(()) };
        let stepped = step(&narrower);
        claim(stepped.meet(&step(&a)) == Some(stepped.clone()), "a narrower value went to a wider one")
    })
}

/// A move that changes nothing the second time: an applied act sent again, a take-back, a delete, a close.
pub fn idempotent<T: Clone + PartialEq + Debug>(values: impl Strategy<Value = T>, step: impl Fn(&T) -> T) -> Held {
    hold(H1, values, |a| {
        let once = step(&a);
        claim(step(&once) == once, "the step changed something the second time")
    })
}

/// A map that keeps sums: the map of a sum is the sum of the maps, and nothing goes to nothing. A count kept
/// in parts and added is the count of the whole.
pub fn homomorphism<A, B>(values: impl Strategy<Value = A> + Clone, map: impl Fn(&A) -> B) -> Held
where
    A: Monoid + Clone + Debug,
    B: Monoid + PartialEq + Debug,
{
    hold(H1, (values.clone(), values), |(a, b)| {
        claim(map(&A::nothing()) == B::nothing(), "nothing did not go to nothing")?;
        claim(map(&a.add(&b)) == map(&a).add(&map(&b)), "the map of a sum is not the sum of the maps")
    })
}

/// Two steps that give the same state in either order.
pub fn commute<T: Clone + PartialEq + Debug>(
    values: impl Strategy<Value = T>,
    first: impl Fn(&T) -> T,
    second: impl Fn(&T) -> T,
) -> Held {
    hold(H1, values, |a| claim(second(&first(&a)) == first(&second(&a)), "the two steps give another state in the other order"))
}
