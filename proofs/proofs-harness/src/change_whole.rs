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
    /// The view's value for one reader: the narrowed whole.
    type Whole: Clone + PartialEq + Debug;
    // CHOICE[T8]: a row that leaves a reader's sight (erased, its kind no longer known, moved by place or level) is a step like a remove: the change tells it, or the reader gets a gap.
    /// One step of the source: a row put or removed, a change of what the reader may read.
    type Step: Clone + Debug;
    /// What is sent: the whole, or a change from one version to the next.
    type Message: Debug;
    /// What a reader holds.
    type Reader: Debug;
    fn start() -> Self::Whole;
    fn steps() -> BoxedStrategy<Self::Step>;
    fn step(whole: &Self::Whole, by: &Self::Step) -> Self::Whole;
    /// The message that carries the whole: at open, on a version that does not match, and when asked.
    fn whole(now: &Self::Whole) -> Self::Message;
    /// The message that carries the change from one whole to a later one.
    fn change(from: &Self::Whole, to: &Self::Whole) -> Self::Message;
    /// A reader that holds nothing yet.
    fn reader() -> Self::Reader;
    /// The reader takes one message. `false`: it cannot use it and asks for the whole (a gap).
    fn receive(reader: &mut Self::Reader, message: &Self::Message) -> bool;
    /// The value the reader holds, if any.
    fn held(reader: &Self::Reader) -> Option<Self::Whole>;
}

/// A reader that was sent `from` whole, then `message`.
fn after<V: Sent>(from: &V::Whole, message: &V::Message) -> Option<V::Whole> {
    let mut reader = V::reader();
    V::receive(&mut reader, &V::whole(from));
    V::receive(&mut reader, message);
    V::held(&reader)
}

/// The law: a reader that holds one whole and takes the change to a later one holds the later one, for one
/// step and for several in one change. Under delivery in any order, with losses and repeats: the reader holds
/// a value that some moment had after every message, and once the newest change arrives it holds the value as
/// it is now, or asks for the whole and then holds it.
pub fn equals<V: Sent>() -> Held {
    hold(H6, (vec(V::steps(), 1..10), vec(any::<Index>(), 0..20)), |(steps, deliveries)| {
        let mut wholes = vec![V::start()];
        for by in &steps {
            wholes.push(V::step(&wholes[wholes.len() - 1], by));
        }
        let now = &wholes[wholes.len() - 1];
        for pair in wholes.windows(2) {
            claim(after::<V>(&pair[0], &V::change(&pair[0], &pair[1])).as_ref() == Some(&pair[1]), "old whole plus change is not the new whole")?;
        }
        claim(after::<V>(&wholes[0], &V::change(&wholes[0], now)).as_ref() == Some(now), "several changes in one are not the changes in turn")?;

        let mut reader = V::reader();
        claim(V::receive(&mut reader, &V::whole(&wholes[0])), "a reader that holds nothing could not take the whole")?;
        let newest = steps.len() - 1;
        for step in deliveries.iter().map(|at| at.index(steps.len())).chain([newest]) {
            if !V::receive(&mut reader, &V::change(&wholes[step], &wholes[step + 1])) {
                claim(V::receive(&mut reader, &V::whole(now)), "a reader that asked for the whole could not take it")?;
            }
            claim(V::held(&reader).is_some_and(|held| wholes.contains(&held)), "the reader holds a value that no moment had")?;
        }
        claim(V::held(&reader).as_ref() == Some(now), "the newest change arrived and the reader does not hold the value as it is now")
    })
}
