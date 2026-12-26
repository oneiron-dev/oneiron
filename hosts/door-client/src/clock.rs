//! The clock that this thread's deadlines are counted on, and the waits that end at one: the
//! machine's own, unless a test entered one that it moves itself ([`ManualClock`]). A program
//! enters none.

use std::cell::RefCell;
use std::io::{self, BufRead};
use std::marker::PhantomData;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

thread_local! {
    static ENTERED: RefCell<Option<ManualClock>> = const { RefCell::new(None) };
}

/// How often a wait on a manual clock looks at it: how soon it sees a move, and no limit.
const LOOK: Duration = Duration::from_millis(1);

/// A clock for tests: it stands still until it is moved, and its clones are one clock. On a thread
/// that entered it, a [`crate::Deadline`] and a [`crate::AnswerWait`] that are counted from
/// [`crate::Deadline::now`] end by it alone, however slow the machine is. How long the path to the
/// door may be silent ([`crate::SILENT_AFTER`]) stays the machine's time.
#[derive(Clone)]
pub struct ManualClock(Arc<Mutex<Hand>>);

struct Hand {
    began: Instant,
    passed: Duration,
    /// The end of each wait that stands on the clock.
    ends: Vec<Instant>,
}

impl Hand {
    fn now(&self) -> Instant {
        self.began + self.passed
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Hand {
            began: Instant::now(),
            passed: Duration::ZERO,
            ends: Vec::new(),
        })))
    }
}

impl ManualClock {
    /// This thread goes by this clock until what this gives is dropped.
    pub fn enter(&self) -> Entered {
        Entered(ENTERED.replace(Some(self.clone())), PhantomData)
    }

    /// `by` passes.
    pub fn advance(&self, by: Duration) {
        self.hand().passed += by;
    }

    /// How much has passed on it.
    pub fn elapsed(&self) -> Duration {
        self.hand().passed
    }

    /// How much is to pass until the first wait that stands on it ends; none while nothing waits.
    pub fn awaited(&self) -> Option<Duration> {
        let hand = self.hand();
        let first = hand.ends.iter().min()?;
        Some(first.saturating_duration_since(hand.now()))
    }

    fn hand(&self) -> MutexGuard<'_, Hand> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Holds its thread to a [`ManualClock`]. Dropped, it gives the thread back the clock from before.
pub struct Entered(Option<ManualClock>, PhantomData<Rc<()>>);

impl Drop for Entered {
    fn drop(&mut self) {
        ENTERED.set(self.0.take());
    }
}

/// The clock a thread goes by, to hand to the thread that waits for it.
#[derive(Clone)]
pub(crate) struct Clock(Option<ManualClock>);

impl Clock {
    /// This thread's.
    pub(crate) fn here() -> Self {
        Self(ENTERED.with_borrow(Option::clone))
    }

    pub(crate) fn now(&self) -> Instant {
        match &self.0 {
            None => Instant::now(),
            Some(clock) => clock.hand().now(),
        }
    }

    /// Lets the test that moves this clock see a wait until `end`; none on the machine's clock.
    pub(crate) fn wait(&self, end: Instant) -> Option<Wait> {
        let on = self.0.clone()?;
        on.hand().ends.push(end);
        Some(Wait { on, end })
    }

    /// What `from` gives before `end`.
    pub(crate) fn recv<T>(&self, from: &Receiver<T>, end: Instant) -> Result<T, RecvTimeoutError> {
        if self.0.is_none() {
            return from.recv_timeout(end.saturating_duration_since(Instant::now()));
        }
        loop {
            match from.recv_timeout(LOOK) {
                Err(RecvTimeoutError::Timeout) if self.now() < end => {}
                ended => return ended,
            }
        }
    }

    /// Lets each read of `stream` last `wait`: by the socket's own timeout on the machine's clock,
    /// else by the wait this gives [`read_line`].
    pub(crate) fn bound_reads(
        &self,
        stream: &UnixStream,
        wait: Duration,
    ) -> io::Result<Option<Wait>> {
        if self.0.is_none() {
            return stream.set_read_timeout(Some(wait)).map(|()| None);
        }
        stream.set_read_timeout(Some(LOOK))?;
        Ok(self.wait(self.now() + wait))
    }
}

/// A wait that stands on a manual clock until this is dropped.
pub(crate) struct Wait {
    on: ManualClock,
    end: Instant,
}

impl Wait {
    fn stands(&self) -> bool {
        self.on.hand().now() < self.end
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        let mut hand = self.on.hand();
        if let Some(at) = hand.ends.iter().position(|end| *end == self.end) {
            hand.ends.swap_remove(at);
        }
    }
}

/// Reads a line of `answers` into `line`. While `wait` stands, a socket timeout is one look at its
/// clock and the read goes on.
pub(crate) fn read_line(
    answers: &mut impl BufRead,
    line: &mut Vec<u8>,
    wait: Option<&Wait>,
) -> io::Result<usize> {
    loop {
        match answers.read_until(b'\n', line) {
            Err(e)
                if wait.is_some_and(Wait::stands)
                    && matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
            read => return read,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No other thread goes by a manual clock, nor its own once it is let go: no test hands its
    /// clock on to the next.
    #[test]
    fn a_manual_clock_is_its_threads_alone_and_only_while_it_is_entered() {
        let hour = Duration::from_secs(3_600);
        let clock = ManualClock::default();
        clock.advance(hour);
        let between = Instant::now() + hour / 2;
        let ahead = move || Clock::here().now() > between;
        let entered = clock.enter();
        assert!(ahead());
        assert!(!std::thread::spawn(ahead).join().unwrap());
        drop(entered);
        assert!(!ahead());
    }
}
