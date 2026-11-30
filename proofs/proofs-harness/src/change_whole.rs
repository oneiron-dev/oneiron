//! H6 Change equals whole: old whole plus change equals new whole, with lost, repeated and late messages
//! (VW-3, VW-4; design chapter 6, "A view and its change").
//!
//! A view with a reader sends the whole, a change, or a gap. Any message may be lost, repeated or late: the
//! reader still ends with the value as it is now, or asks for the whole. It holds no value that no moment had.

use crate::{Held, claim, hold};
use proptest::arbitrary::any;
use proptest::collection::vec;
use proptest::sample::Index;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H6: &str = "H6 change equals whole";

// TRIAL[seam-h6-message]: a view with a reader joins by its declaration and the one message type (whole, change, gap), which no seam crate holds yet; until then by this trait.
/// A view that is sent to a reader.
pub trait Sent {
    /// The sending side: the rows, and what this reader may read. Plain values, or a vault in a folder of its own.
    type Source;
    /// The view's value for the reader: the narrowed whole.
    type Whole: PartialEq + Debug;
    // CHOICE[T8]: a row that leaves a reader's sight (erased, its kind no longer known, moved by place or level) is a step like a remove: the change tells it, or the reader gets a gap.
    /// One step of the source: a row put or removed, a change of what the reader may read.
    type Step: Clone + Debug;
    /// What is sent: the whole, or a change from one version to the next.
    type Message;
    /// What a reader holds.
    type Reader;
    fn start() -> Self::Source;
    fn steps() -> BoxedStrategy<Self::Step>;
    /// One step of the source. Answers the change it sends this reader, from the whole before the step to the
    /// whole after it; `None` when the step changed nothing of the reader's view, and nothing is sent.
    fn step(source: &mut Self::Source, by: &Self::Step) -> Option<Self::Message>;
    /// The view's value as it is now.
    fn now(source: &Self::Source) -> Self::Whole;
    /// The message that carries the whole as it is now: at open, on a version that does not match, when asked.
    fn whole(source: &Self::Source) -> Self::Message;
    /// A reader that holds nothing yet.
    fn reader() -> Self::Reader;
    /// The reader takes one message. `false`: it cannot use it and asks for the whole (a gap).
    fn receive(reader: &mut Self::Reader, message: &Self::Message) -> bool;
    /// The value the reader holds, if any.
    fn held(reader: &Self::Reader) -> Option<Self::Whole>;
}

/// The law: a reader that took the whole at open and then every change in turn holds, after each step, the
/// value as it is. Under delivery in any order, with losses and repeats: after every message the reader holds
/// a value that some moment had, and once the newest change arrives it holds the value as it is now, or asks
/// for the whole and then holds it.
pub fn equals<V: Sent>() -> Held {
    hold(H6, (vec(V::steps(), 1..10), vec(any::<Index>(), 0..20)), |(steps, deliveries)| {
        let mut source = V::start();
        let opening = V::whole(&source);
        let (mut in_turn, mut reader) = (V::reader(), V::reader());
        claim(V::receive(&mut in_turn, &opening) && V::receive(&mut reader, &opening), "a reader that holds nothing could not take the whole")?;
        let (mut wholes, mut changes) = (vec![V::now(&source)], Vec::new());
        for by in &steps {
            let change = V::step(&mut source, by);
            let taken = change.as_ref().is_none_or(|change| V::receive(&mut in_turn, change));
            claim(taken && V::held(&in_turn) == Some(V::now(&source)), "old whole plus change is not the new whole")?;
            wholes.push(V::now(&source));
            changes.extend(change);
        }
        let Some(newest) = changes.len().checked_sub(1) else { return Ok(()) };
        for at in deliveries.iter().map(|at| at.index(changes.len())).chain([newest]) {
            if !V::receive(&mut reader, &changes[at]) {
                claim(V::receive(&mut reader, &V::whole(&source)), "a reader that asked for the whole could not take it")?;
            }
            claim(V::held(&reader).is_some_and(|held| wholes.contains(&held)), "the reader holds a value that no moment had")?;
        }
        claim(V::held(&reader) == Some(V::now(&source)), "the newest change arrived and the reader does not hold the value as it is now")
    })
}
