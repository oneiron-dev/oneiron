// PORTED FROM crates/oneiron-server/src/voice_host/media_bridge.rs @ fc850abbb26
//! The order of the words a live hearing hands in (lines 368 to 381, 753 to
//! 866): an utterance is cut and finished by the same call that hears it.
//! While one final is being prepared, each later final waits, in order, and
//! only the latest unfinished words wait beside them; when the final is
//! done, the waiting finals go first, then the words. A hearing that closed
//! closes the utterance it was building. A plain value the spine carries.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// The most finals that wait at once. A ceiling set high: past it the
/// hearing is refused (`LiveWordsRefusal::TooManyWaitingFinals`) and ends.
pub const MAX_WAITING_FINALS: usize = 1_024;

/// Why the live words were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveWordsRefusal {
    /// More than [`MAX_WAITING_FINALS`] finals waiting.
    TooManyWaitingFinals,
}

/// One update of a live hearing, in the order it came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveUpdate {
    /// Unfinished words of the utterance.
    Partial(String),
    /// The utterance's words so far, to be finalized.
    Final(String),
    /// The person's cut was finalized: the last `Final` is the utterance's.
    Finalized,
    /// The hearing closed.
    Closed,
}

/// What a batch of updates or a resume did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveTaken {
    /// Finals taken, whether they started work or not.
    pub consumed_finals: usize,
    /// The hearing closed: close the utterance it was building.
    pub closed: bool,
}

/// The words waiting while a final is prepared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveWords {
    waiting_finals: VecDeque<String>,
    waiting_partial: Option<String>,
}

impl LiveWords {
    /// Takes `updates`. `final_pending` says a final is being prepared now.
    /// `on_final(text)` hands a final on and answers whether it started
    /// work (a final then is pending; an empty final waits too, so its cut
    /// is taken in turn); `on_partial(text)` hands on words that are not
    /// blank.
    ///
    /// # Errors
    /// [`LiveWordsRefusal::TooManyWaitingFinals`].
    pub fn take_updates(
        &mut self,
        updates: impl IntoIterator<Item = LiveUpdate>,
        mut final_pending: bool,
        mut on_final: impl FnMut(String) -> bool,
        mut on_partial: impl FnMut(String),
    ) -> Result<LiveTaken, LiveWordsRefusal> {
        let mut taken = LiveTaken::default();
        let mut words = None;
        let mut finalized = String::new();
        for update in updates {
            match update {
                LiveUpdate::Partial(text) => words = Some(text),
                LiveUpdate::Final(text) => finalized = text,
                LiveUpdate::Closed => {
                    taken.closed = true;
                    words = None;
                }
                LiveUpdate::Finalized => {
                    words = None;
                    let text = std::mem::take(&mut finalized);
                    if final_pending {
                        if self.waiting_finals.len() >= MAX_WAITING_FINALS {
                            return Err(LiveWordsRefusal::TooManyWaitingFinals);
                        }
                        self.waiting_partial = None;
                        self.waiting_finals.push_back(text);
                    } else {
                        taken.consumed_finals += 1;
                        final_pending = on_final(text);
                    }
                }
            }
        }
        if taken.closed {
            self.waiting_partial = None;
            return Ok(taken);
        }
        if let Some(text) = words.filter(|text| !text.trim().is_empty()) {
            if final_pending {
                self.waiting_partial = Some(text);
            } else {
                on_partial(text);
            }
        }
        Ok(taken)
    }

    /// The pending final is done: the next waiting final, else the words
    /// heard since. Every waiting final taken counts, work or none.
    pub fn resume(&mut self, mut on_final: impl FnMut(String) -> bool, on_partial: impl FnOnce(String)) -> LiveTaken {
        let mut taken = LiveTaken::default();
        while let Some(text) = self.waiting_finals.pop_front() {
            taken.consumed_finals += 1;
            if on_final(text) {
                return taken;
            }
        }
        if let Some(text) = self.waiting_partial.take() {
            on_partial(text);
        }
        taken
    }

    /// The hearing failed: nothing waits any more.
    pub fn failed(&mut self) {
        self.waiting_finals.clear();
        self.waiting_partial = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finals_wait_in_order_while_one_is_prepared_and_only_the_latest_words_wait() {
        let mut live = LiveWords::default();
        let mut finals = Vec::new();
        let mut partials = Vec::new();
        let updates = vec![
            LiveUpdate::Final("one".into()),
            LiveUpdate::Finalized,
            LiveUpdate::Final("two".into()),
            LiveUpdate::Finalized,
            LiveUpdate::Partial("thr".into()),
            LiveUpdate::Partial("three".into()),
        ];
        let taken = live
            .take_updates(updates, false, |text| { finals.push(text); true }, |text| partials.push(text))
            .expect("taken");
        assert_eq!((taken.consumed_finals, finals.as_slice()), (1, ["one".to_owned()].as_slice()));
        assert!(partials.is_empty(), "the words wait behind the pending final");
        let taken = live.resume(|text| { finals.push(text); false }, |text| partials.push(text));
        assert_eq!(taken.consumed_finals, 1);
        assert_eq!(finals, vec!["one".to_owned(), "two".to_owned()]);
        assert_eq!(partials, vec!["three".to_owned()]);
    }

    #[test]
    fn a_closed_hearing_drops_the_waiting_words_and_blank_words_are_not_handed_on() {
        let mut live = LiveWords::default();
        let mut partials = Vec::new();
        live.take_updates([LiveUpdate::Partial("  ".into())], false, |_| false, |text| partials.push(text)).expect("taken");
        assert!(partials.is_empty());
        live.take_updates([LiveUpdate::Partial("half".into())], true, |_| false, |text| partials.push(text)).expect("taken");
        let taken = live.take_updates([LiveUpdate::Closed], true, |_| false, |text| partials.push(text)).expect("taken");
        assert!(taken.closed);
        live.resume(|_| false, |text| partials.push(text));
        assert!(partials.is_empty());
    }

    #[test]
    fn the_waiting_finals_have_a_ceiling() {
        let mut live = LiveWords::default();
        let updates = std::iter::repeat_n(LiveUpdate::Finalized, MAX_WAITING_FINALS + 1);
        assert_eq!(live.take_updates(updates, true, |_| false, |_| {}), Err(LiveWordsRefusal::TooManyWaitingFinals));
        live.failed();
        assert_eq!(live, LiveWords::default());
    }
}
