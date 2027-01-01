//! The challenges this host handed out and heard no call for yet. The Gate keeps nothing between a
//! challenge and its call, so the host keeps the moment each was made for: the call's proof is over
//! that moment, and is refused (`people.bad_proof`) by a host that does not know it.
//!
//! So a host that leaves its listeners to the next one leaves it these moments too, in a file of
//! its keys folder ([`Challenges::leave`]): a caller may ask one host for its challenge and tell
//! the other the call.

use core_gate::types::{CallId, Clock, Times};
use core_rows::scope::Moment;
use std::collections::BTreeMap;
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long a challenge waits for its call. No caller in this tree waits longer for the answer to
/// one line of calls it proved together (`tools/m3/fill_lane_acts.py`), so the last call of such a
/// line is still in time.
const WINDOW: Duration = Duration::from_secs(600);

/// What [`Challenges::leave`] writes in the keys folder: JSON, for each challenge its call and the
/// two clocks' moments it was made for. No secret is in it, and one that does not read, cut short
/// by a full disk, holds none.
const FILE: &str = "challenges-waiting";

/// The host and its door share one set of outstanding challenges. A worker that
/// returns a line has already taken its challenge. Only that line on the writer
/// may take it back, even if a new challenge for the same id has since arrived.
pub(crate) struct HostChallenges {
    pub(crate) shared: Arc<Mutex<Challenges>>,
    restored: Option<(CallId, Times)>,
    #[cfg(test)]
    indexed: std::sync::OnceLock<BTreeMap<CallId, Times>>,
}

impl HostChallenges {
    pub fn left_in(keys: &Path, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Challenges::left_in(keys, clock))),
            restored: None,
            #[cfg(test)]
            indexed: Default::default(),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Challenges> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn insert(&mut self, call: CallId, at: Times) {
        #[cfg(test)]
        self.indexed.take();
        self.lock().insert(call, at);
    }

    pub fn restore(&mut self, call: CallId, at: Times) {
        self.restored = Some((call, at));
    }

    /// Reserve a live challenge for the immediately following Host::call. Unlike
    /// a local call made at dispatch time, a signed door call needs an issuance
    /// even when the clock hasn't advanced since the previous use.
    pub fn reserve(&mut self, call: CallId) -> bool {
        let at = match self.restored.take() {
            Some((id, at)) => (id == call && in_time(&at, self.lock().clock.now())).then_some(at),
            None => self.lock().remove(&call),
        };
        self.restored = at.map(|at| (call, at));
        at.is_some()
    }

    pub fn remove(&mut self, call: &CallId) -> Option<Times> {
        #[cfg(test)]
        self.indexed.take();
        if let Some((_, at)) = self.restored.take_if(|(id, _)| id == call) {
            return Some(at);
        }
        self.lock().remove(call)
    }

    #[cfg(test)]
    pub fn contains_key(&self, call: &CallId) -> bool {
        self.lock().contains_key(call)
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }
}

// The standalone WebSocket handshake tests borrow a timestamp by index. Keep
// their snapshot valid for the borrow without lending a reference past a lock.
#[cfg(test)]
impl std::ops::Index<&CallId> for HostChallenges {
    type Output = Times;

    fn index(&self, call: &CallId) -> &Times {
        let live = self.lock();
        let at = &self.indexed.get_or_init(|| live.asked.clone())[call];
        assert_eq!(live[call], *at);
        at
    }
}

/// The moment of each challenge by its call: a map that lets go of those whose window ended.
pub(crate) struct Challenges {
    asked: BTreeMap<CallId, Times>,
    clock: Arc<dyn Clock + Send + Sync>,
    file: PathBuf,
    /// Whether the file may be there: it goes with the first challenge taken.
    left: bool,
}

/// Those that wait can be looked at. They come and go by the methods below alone.
impl Deref for Challenges {
    type Target = BTreeMap<CallId, Times>;

    fn deref(&self) -> &Self::Target {
        &self.asked
    }
}

impl Challenges {
    /// Those the host before this one left in the folder `keys`. The file stays until this host
    /// takes one: when it never comes to serve, the host restored in its place reads it too.
    pub fn left_in(keys: &Path, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        let file = keys.join(FILE);
        let left = std::fs::read(&file).ok();
        let left = left.and_then(|left| serde_json::from_slice(&left).ok());
        let left: Vec<(CallId, Moment, Moment)> = left.unwrap_or_default();
        let made_for = |(call, recording, authority)| {
            let times = Times {
                recording,
                authority,
            };
            (call, times)
        };
        Self {
            asked: left.into_iter().map(made_for).collect(),
            clock,
            file,
            left: true,
        }
    }

    /// The challenge of `call` is handed out, made for `now`. Those nobody told a call for in time
    /// are let go.
    pub fn insert(&mut self, call: CallId, now: Times) {
        self.run_out();
        self.asked.insert(call, now);
    }

    /// Publish the whole validated list together, expiring old entries only once.
    pub fn insert_all(&mut self, calls: &[CallId], now: Times) {
        self.run_out();
        self.asked.extend(calls.iter().map(|&id| (id, now)));
    }

    /// The moment the challenge of `call` was made for, which the call's proof must be over: once,
    /// and none when its window ended.
    pub fn remove(&mut self, call: &CallId) -> Option<Times> {
        let at = self.asked.remove(call)?;
        if !in_time(&at, self.clock.now()) {
            return None;
        }
        // Should this host be cut off, the next one must not find this challenge again.
        if std::mem::take(&mut self.left) {
            let _ = std::fs::remove_file(&self.file);
        }
        Some(at)
    }

    /// Leaves those that wait to the next host that opens these keys, in place of any left before.
    pub fn leave(&mut self) -> io::Result<()> {
        self.run_out();
        if self.asked.is_empty() {
            return match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        self.left = true;
        let left = self.asked.iter();
        let left: Vec<_> = left
            .map(|(c, at)| (c, at.recording, at.authority))
            .collect();
        std::fs::write(&self.file, serde_json::to_vec(&left)?)
    }

    /// Lets go of those whose window ended: [`Challenges::remove`] gives none of them, so nothing
    /// need wait for their calls.
    pub fn run_out(&mut self) {
        let now = self.clock.now();
        self.asked.retain(|_, at| in_time(at, now));
    }
}

/// Whether the window of a challenge made for `at` is open `now`; it is when the clock stepped back
/// since.
fn in_time(at: &Times, now: Times) -> bool {
    u128::from(now.authority.0.saturating_sub(at.authority.0)) <= WINDOW.as_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// In milliseconds, as the clocks count.
    const IN_TIME: u64 = WINDOW.as_millis() as u64;

    /// What happens to the challenges of a few callers.
    #[derive(Clone, Debug)]
    enum Step {
        HandOut(u8),
        Take(u8),
        Later(u64),
        NextHost,
        CutOff,
    }

    fn step() -> impl Strategy<Value = Step> {
        let caller = 0..4u8;
        prop_oneof![
            4 => caller.clone().prop_map(Step::HandOut),
            3 => caller.prop_map(Step::Take),
            2 => prop_oneof![0..=IN_TIME + 1, Just(IN_TIME)].prop_map(Step::Later),
            2 => Just(Step::NextHost),
            1 => Just(Step::CutOff),
        ]
    }

    fn call(caller: u8) -> CallId {
        CallId::of(&[&[caller]])
    }

    /// The two clocks apart, so that neither is taken for the other.
    fn times(ms: u64) -> Times {
        Times {
            recording: Moment(ms + 7),
            authority: Moment(ms),
        }
    }

    /// A clock that stands at the milliseconds the test says.
    struct At(AtomicU64);

    impl Clock for At {
        fn now(&self) -> Times {
            times(self.0.load(Ordering::SeqCst))
        }
    }

    proptest! {
        /// Whichever host serves, a call is proved over the challenge last handed out for it: once,
        /// within its window. The next host is left those that wait, and no others. After a host
        /// that was cut off, the next finds what that one was left, unless it took one of them.
        #[test]
        fn a_challenge_is_taken_once_and_in_time_whoever_serves(
            steps in prop::collection::vec(step(), 1..40),
        ) {
            let keys = tempfile::tempdir().unwrap();
            let clock = Arc::new(At(AtomicU64::new(1_800_000_000_000)));
            let next_host = || Challenges::left_in(keys.path(), clock.clone());
            let mut host = next_host();
            let (mut handed_out, mut on_disk) = (BTreeMap::new(), BTreeMap::new());
            for step in steps {
                let now = clock.0.load(Ordering::SeqCst);
                match step {
                    Step::HandOut(caller) => {
                        host.insert(call(caller), times(now));
                        handed_out.insert(call(caller), now);
                    }
                    Step::Take(caller) => {
                        let at = handed_out.remove(&call(caller));
                        let at = at.filter(|at| now - at <= IN_TIME);
                        prop_assert_eq!(host.remove(&call(caller)), at.map(times));
                        if at.is_some() {
                            on_disk.clear();
                        }
                    }
                    Step::Later(ms) => clock.0.store(now + ms, Ordering::SeqCst),
                    Step::NextHost => {
                        host.leave().unwrap();
                        host = next_host();
                        handed_out.retain(|_, at| now - *at <= IN_TIME);
                        let left = handed_out.iter().map(|(call, at)| (*call, times(*at)));
                        prop_assert_eq!(&host.asked, &left.collect());
                        on_disk = handed_out.clone();
                    }
                    Step::CutOff => {
                        host = next_host();
                        handed_out = on_disk.clone();
                    }
                }
                prop_assert_eq!(keys.path().join(FILE).exists(), !on_disk.is_empty());
            }
        }
    }

    /// The disk was full while the file was written: the next host opens with what reads, which is
    /// all of it or none.
    #[test]
    fn a_file_cut_short_leaves_no_challenge() {
        let keys = tempfile::tempdir().unwrap();
        let clock = Arc::new(At(AtomicU64::new(2)));
        let next_host = || Challenges::left_in(keys.path(), clock.clone());
        let mut host = next_host();
        host.insert(call(1), times(1));
        host.insert(call(2), times(2));
        host.leave().unwrap();
        let whole = std::fs::read(&host.file).unwrap();
        assert_eq!(next_host().asked, host.asked);
        for cut in 0..whole.len() {
            std::fs::write(&host.file, &whole[..cut]).unwrap();
            assert!(next_host().asked.is_empty(), "{cut}");
        }
    }
}
