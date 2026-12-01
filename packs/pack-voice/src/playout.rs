// PORTED FROM crates/oneiron-server/src/voice_host/playout_queue.rs @ fc850abbb26
//! What waits to be played, with the check right before each chunk (FIX
//! 9542). Each chunk of sound keeps the epoch of the reply that made it;
//! right before it is played the spine asks again whether that reply still
//! plays to the people present (the floor's `admits_sound` and who may hear
//! it), so a stop, an entry or the end of the call between two chunks keeps
//! every later chunk of that reply from playing. Parts that are not sound
//! (a control's parts, a receipt) are never checked and never dropped with
//! a stopped reply's sound, nor is a later reply's.

use std::collections::VecDeque;

/// One item waiting to be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Queued<F, C> {
    /// A chunk of a reply's sound, checked right before it plays.
    Sound { epoch: u64, chunk: C },
    /// A part that is not sound: never checked, never dropped.
    Part(F),
}

/// What waits to be played, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayoutQueue<F, C> {
    queue: VecDeque<Queued<F, C>>,
}

impl<F, C> Default for PlayoutQueue<F, C> {
    fn default() -> Self {
        Self { queue: VecDeque::new() }
    }
}

impl<F, C> PlayoutQueue<F, C> {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Whether fewer than `capacity` items wait (`voice.playout.queue`,
    /// the old `PLAYOUT_QUEUE`): the spine holds the next chunk until there
    /// is room, as the old bounded channel did.
    #[must_use]
    pub fn has_room(&self, capacity: usize) -> bool {
        self.queue.len() < capacity
    }

    /// Queues the chunks of a reply's sound, in order. Sound of a reply that
    /// no longer plays is queued by nobody: the spine asks the floor first.
    pub fn push_sound(&mut self, epoch: u64, chunks: impl IntoIterator<Item = C>) {
        self.queue.extend(chunks.into_iter().map(|chunk| Queued::Sound { epoch, chunk }));
    }

    /// Queues parts that are not sound behind what already waits.
    pub fn push_parts(&mut self, parts: impl IntoIterator<Item = F>) {
        self.queue.extend(parts.into_iter().map(Queued::Part));
    }

    /// Queues parts that are not sound ahead of what already waits: a
    /// control that came while sound was queued goes before the next chunk.
    pub fn push_parts_first(&mut self, parts: Vec<F>) {
        for part in parts.into_iter().rev() {
            self.queue.push_front(Queued::Part(part));
        }
    }

    /// The next item to play: a part as queued, or a chunk while its reply
    /// still plays (`still_plays(epoch)`, asked right now). A chunk whose
    /// reply stopped is dropped, and so is every chunk of that reply queued
    /// right behind it; a part or another reply's chunk is never dropped
    /// with them.
    pub fn next_to_play(&mut self, still_plays: impl Fn(u64) -> bool) -> Option<Queued<F, C>> {
        while let Some(next) = self.queue.pop_front() {
            let Queued::Sound { epoch, .. } = next else {
                return Some(next);
            };
            if still_plays(epoch) {
                return Some(next);
            }
            while let Some(Queued::Sound { epoch: behind, .. }) = self.queue.front()
                && *behind == epoch
            {
                self.queue.pop_front();
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_9542_a_stopped_replys_chunks_are_dropped_and_parts_and_later_replies_are_not() {
        let mut queue: PlayoutQueue<&str, u8> = PlayoutQueue::default();
        queue.push_sound(1, [10, 11]);
        queue.push_parts(["receipt"]);
        queue.push_sound(1, [12]);
        queue.push_sound(2, [20]);
        queue.push_parts_first(vec!["stop"]);
        let plays = |epoch: u64| epoch == 2;
        assert_eq!(queue.next_to_play(plays), Some(Queued::Part("stop")));
        assert_eq!(queue.next_to_play(plays), Some(Queued::Part("receipt")), "the stopped reply's chunks before it are dropped");
        assert_eq!(queue.next_to_play(plays), Some(Queued::Sound { epoch: 2, chunk: 20 }));
        assert_eq!(queue.next_to_play(plays), None);
        assert!(queue.is_empty());
    }

    #[test]
    fn the_check_is_asked_right_before_each_chunk() {
        let mut queue: PlayoutQueue<(), u8> = PlayoutQueue::default();
        queue.push_sound(3, [1, 2]);
        assert!(!queue.has_room(2) && queue.has_room(3));
        assert_eq!(queue.next_to_play(|_| true), Some(Queued::Sound { epoch: 3, chunk: 1 }));
        assert_eq!(queue.next_to_play(|_| false), None, "someone entered between two chunks (VOICE-I2)");
    }
}
