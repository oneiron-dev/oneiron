//! Device boundary. No device types, allocation handles or graph APIs escape it.
use crate::{snapshot::Tensor, Result};
use serde::Serialize;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

pub trait DecodeBackend: Send + Sync + 'static {
    type Cache: Clone + Default + Send + Sync + 'static;
    fn model_id(&self) -> &str;
    fn model_digest(&self) -> String;
    fn backend(&self) -> &'static str;
    fn library_version(&self) -> &'static str;
    /// Hash the loaded kernel library, or name the executable digest if statically linked.
    fn kernel_sha256(&self, executable_sha256: &str) -> Result<String>;
    /// Upper bound for the state tensors per committed token, excluding token IDs.
    fn state_bytes_per_token(&self) -> usize;
    fn state_kinds(&self) -> &'static [&'static str];
    fn extra_dtypes(&self) -> &'static [&'static str] { &[] }
    fn gpu_bytes(&self) -> u64;
    fn vocab_size(&self) -> usize;
    fn max_prompt_id(&self) -> usize { self.vocab_size() }
    fn context_limit(&self) -> usize { usize::MAX }
    fn ingest(&self, cache: &mut Self::Cache, ids: &[u32]) -> Result<()>;
    fn logits(&self, cache: &Self::Cache, width: usize) -> Result<Vec<f32>>;
    fn pick(&self, cache: &Self::Cache, width: usize) -> Result<Pick> {
        greedy(&self.logits(cache, width)?)
    }
    fn is_stop(&self, _token: u32) -> bool { false }
    /// Untrusted proposals. A proposal never mutates the target cache.
    fn draft(&self, _cache: &Self::Cache, _limit: usize) -> Result<Vec<u32>> { Ok(vec![]) }
    fn draft_identity(&self) -> Option<(&'static str, String)> { None }
    fn tensors(&self, cache: &Self::Cache) -> Vec<Tensor>;
    fn restore(&self, ids: &[u32], tensors: &[Tensor]) -> Result<Self::Cache>;
    fn piece(&self, id: u32) -> (&'static str, String);
    /// How this model runs (the `execution` object beside the identity pins,
    /// never part of them). The default names the backend: one path, no
    /// packed form, nothing fallen back.
    fn execution(&self) -> serde_json::Value {
        crate::execution::Execution::Fixed { backend: self.backend() }.to_json()
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Pick { pub id: u32, pub margin: f64 }

/// EXACT ties go to the LOWEST token id (including +0 vs -0). Margin is
/// winner minus runner-up; tied maxima therefore have margin zero.
pub fn greedy(logits: &[f32]) -> Result<Pick> {
    let (mut best, mut next, mut id) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0);
    for (i, &x) in logits.iter().enumerate() {
        if x.is_nan() || x == f32::INFINITY { return Err("invalid logit".into()); }
        if x > best {
            next = best;
            best = x;
            id = u32::try_from(i).map_err(|_| "token id overflow")?;
        } else if x > next { next = x; }
    }
    if !best.is_finite() { return Err("no selectable token".into()); }
    Ok(Pick { id, margin: f64::from(best) - f64::from(next) })
}

#[derive(Debug, Serialize)]
pub struct Trace { pub width: usize, pub picks: Vec<Pick> }
#[derive(Debug, Serialize)]
pub struct Flip { pub index: usize, pub reference: Option<Pick>, pub candidate: Option<Pick> }
#[derive(Debug, Serialize)]
pub struct Comparison { pub width: usize, pub flip_count: usize, pub flips: Vec<Flip> }

pub fn compare(a: &Trace, b: &Trace) -> Result<Comparison> {
    if a.width == 0 || a.width != b.width { return Err("unmatched verification widths".into()); }
    let mut flips = vec![];
    for index in 0..a.picks.len().max(b.picks.len()) {
        let reference = a.picks.get(index).copied();
        let candidate = b.picks.get(index).copied();
        if reference.map(|p| p.id) != candidate.map(|p| p.id) {
            flips.push(Flip { index, reference, candidate });
        }
    }
    Ok(Comparison { width: a.width, flip_count: flips.len(), flips })
}

pub struct Run { pub trace: Trace, pub proposed: usize, pub accepted: usize }
impl Run {
    pub fn ids(&self) -> Vec<u32> { self.trace.picks.iter().map(|p| p.id).collect() }
}

/// Reference verifier: commit the target's pick at each position, abandon the
/// rest of a speculative batch at the first mismatch. `emit` includes every
/// sampled token, before display, tool or thinking filters.
pub fn decode<B: DecodeBackend>(device: &B, cache: &mut B::Cache, count: usize, width: usize,
                               emit: impl FnMut(u32) -> Result<()>) -> Result<Run> {
    run_decode(device, cache, count, width, true, None, emit)
}

/// The chat branch is discarded, not committed. Never run a full model
/// step for the logits *after* the last returned token.
#[cfg(test)]
fn complete<B: DecodeBackend>(device: &B, cache: B::Cache, count: usize,
                                         emit: impl FnMut(u32) -> Result<()>) -> Result<Run> {
    complete_mixed(device, cache, count, None, emit)
}

/// A step between the target's logits and the pick: the exact memory (rule page 4.5, the
/// mix after `logits()` and before `pick()`). `commit` takes every token of the sequence in order: the
/// prompt's before the first step, then each pick right after it. An error of either ends the decode.
pub trait TokenMix {
    fn mix(&mut self, logits: &mut [f32]) -> Result<()>;
    fn commit(&mut self, id: u32) -> Result<()>;
}

/// The chat cache is discarded. With `mix` on every position, the pick is the greedy pick of the mixed logits, and a draft
/// is accepted only where it equals that pick. With `None` the pick is `device.pick`, as before.
pub(crate) fn complete_mixed<B: DecodeBackend>(device: &B, mut cache: B::Cache, count: usize,
                                               mix: Option<&mut dyn TokenMix>,
                                               emit: impl FnMut(u32) -> Result<()>) -> Result<Run> {
    let width = if device.draft_identity().is_some() { 4 } else { 1 };
    run_decode(device, &mut cache, count, width, false, mix, emit)
}

fn run_decode<B: DecodeBackend>(device: &B, cache: &mut B::Cache, count: usize, width: usize,
                                commit_last: bool, mut mix: Option<&mut dyn TokenMix>,
                                mut emit: impl FnMut(u32) -> Result<()>) -> Result<Run> {
    if width == 0 { return Err("zero width".into()); }
    let mut run = Run { trace: Trace { width, picks: vec![] }, proposed: 0, accepted: 0 };
    while run.trace.picks.len() < count {
        let left = count - run.trace.picks.len();
        let proposals = device.draft(cache, left.min(width))?;
        if proposals.len() > left.min(width) { return Err("too many proposals".into()); }
        run.proposed += proposals.len();
        for i in 0..proposals.len().max(1) {
            let pick = match mix.as_deref_mut() {
                None => device.pick(cache, width)?,
                Some(mix) => {
                    let mut logits = device.logits(cache, width)?;
                    mix.mix(&mut logits)?;
                    greedy(&logits)?
                }
            };
            run.trace.picks.push(pick);
            emit(pick.id)?;
            let last = run.trace.picks.len() == count || device.is_stop(pick.id);
            if commit_last || !last { device.ingest(cache, &[pick.id])?; }
            if let Some(mix) = mix.as_deref_mut() { mix.commit(pick.id)?; }
            let accepted = proposals.get(i) == Some(&pick.id);
            if accepted { run.accepted += 1; }
            if last { return Ok(run); }
            if !accepted { break; }
        }
    }
    Ok(run)
}

/// Cache capacity, measured in logical pages (including in-flight reservations).
pub const PAGE: usize = 256;
pub struct Budget { limit: usize, used: AtomicUsize }
pub struct Reservation { budget: Arc<Budget>, pages: usize }
impl Budget {
    pub fn new(limit: usize) -> Arc<Self> { Arc::new(Self { limit, used: AtomicUsize::new(0) }) }
    pub fn unbounded() -> Arc<Self> { Arc::new(Self { limit: usize::MAX, used: AtomicUsize::new(0) }) }
    pub fn limit(&self) -> Option<usize> { (self.limit != usize::MAX).then_some(self.limit) }
    pub fn capacity(&self) -> usize {
        if self.limit == usize::MAX { usize::MAX } else { self.limit.saturating_mul(PAGE) }
    }
    pub fn used(&self) -> usize { self.used.load(Ordering::Acquire) }
    pub fn reserve(self: &Arc<Self>, tokens: usize) -> Result<Reservation> {
        let pages = tokens.div_ceil(PAGE);
        self.used.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            n.checked_add(pages).filter(|v| *v <= self.limit)
        }).map_err(|_| "snapshot_busy")?;
        Ok(Reservation { budget: Arc::clone(self), pages })
    }
}

/// Queries available host/unified device memory when `gpu_budget_bytes` is omitted.
pub fn device_memory_bytes() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
            for line in info.lines() {
                if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    if let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                        if kb > 0 { return kb.saturating_mul(1024); }
                    }
                }
            }
        }
        // SAFETY: sysconf with standard POSIX constants has no preconditions.
        let pages = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) };
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if pages > 0 && page_size > 0 {
            return (pages as u64).saturating_mul(page_size as u64);
        }
        u64::MAX
    }
    #[cfg(target_os = "macos")]
    {
        let mut mem: u64 = 0;
        let mut size = std::mem::size_of::<u64>();
        // SAFETY: NUL-terminated C string and writable u64 buffer of exact size.
        let rc = unsafe {
            libc::sysctlbyname(
                b"hw.memsize\0".as_ptr().cast::<libc::c_char>(),
                (&mut mem as *mut u64).cast::<libc::c_void>(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc == 0 && mem > 0 { mem } else { u64::MAX }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        u64::MAX
    }
}
impl Drop for Reservation {
    fn drop(&mut self) { self.budget.used.fetch_sub(self.pages, Ordering::AcqRel); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::Reference;
    #[test]
    fn lowest_id_and_all_flips() {
        let tie = greedy(&[-1., 5., 5., 5.]).unwrap();
        assert_eq!(tie, Pick { id: 1, margin: 0. });
        assert_eq!(greedy(&[-0., 0.]).unwrap().id, 0);
        assert!(greedy(&[f32::NAN]).is_err());
        let near = greedy(&[5., 5. - 0.00001]).unwrap();
        let a = Trace { width: 1, picks: vec![tie, tie] };
        let mut b = Trace { width: 2, picks: vec![near] };
        assert!(compare(&a, &b).is_err());
        b.width = 1;
        let report = compare(&a, &b).unwrap();
        assert_eq!(report.flip_count, 2);
        assert!(report.flips[0].candidate.unwrap().margin > 0.);
        assert_eq!(report.flips[1].candidate, None);
        println!("{}", serde_json::to_string(&report).unwrap());
    }
    /// A mix that records what it is handed and, with `force`, makes that token win at every position.
    #[derive(Default)]
    struct Recording { force: Option<u32>, steps: usize, commits: Vec<u32>, fail_at: Option<usize> }
    impl TokenMix for Recording {
        fn mix(&mut self, logits: &mut [f32]) -> Result<()> {
            if self.fail_at == Some(self.steps) { return Err("exact_memory: index: a read failed".into()); }
            self.steps += 1;
            if let Some(token) = self.force { logits[token as usize] = 10.; }
            Ok(())
        }
        fn commit(&mut self, id: u32) -> Result<()> { self.commits.push(id); Ok(()) }
    }

    #[test]
    fn a_mix_decides_the_pick_and_a_draft_is_checked_against_the_mixed_pick() {
        let spec = Reference { drafting: true };
        // A mix that leaves the logits as they are gives the old path's run bit for bit, drafts included.
        let plain = complete(&spec, Default::default(), 64, |_| Ok(())).unwrap();
        let mut untouched = Recording::default();
        let same = complete_mixed(&spec, Default::default(), 64, Some(&mut untouched), |_| Ok(())).unwrap();
        assert_eq!(plain.trace.picks, same.trace.picks);
        assert_eq!((plain.proposed, plain.accepted), (same.proposed, same.accepted));
        assert!(plain.accepted > 0);
        assert_eq!(untouched.commits, same.ids());
        assert_eq!(untouched.steps, 64);
        // A mix that decides every pick: each pick is its token, each is committed after it, and a draft is
        // accepted only where it equals the mixed pick.
        let mut forcing = Recording { force: Some(3), ..Recording::default() };
        let mut emitted = Vec::new();
        let forced = complete_mixed(&spec, Default::default(), 32, Some(&mut forcing), |id| {
            emitted.push(id);
            Ok(())
        }).unwrap();
        assert_eq!(forced.ids(), vec![3; 32]);
        assert_eq!(forcing.commits, emitted);
        assert!(forced.accepted < plain.accepted);
        // An error of the mix ends the decode at that step: no pick, no emit, no commit after it.
        let mut failing = Recording { fail_at: Some(5), ..Recording::default() };
        let mut count = 0;
        let error = complete_mixed(&spec, Default::default(), 32, Some(&mut failing), |_| {
            count += 1;
            Ok(())
        }).err().unwrap();
        assert!(error.contains("a read failed"), "{error}");
        assert_eq!((count, failing.commits.len()), (5, 5));
    }

    #[test]
    fn lossless_drafts_and_accounting() {
        let plain = Reference { drafting: false };
        let spec = Reference { drafting: true };
        let a = decode(&plain, &mut Default::default(), 128, 4, |_| Ok(())).unwrap();
        let b = decode(&spec, &mut Default::default(), 128, 4, |_| Ok(())).unwrap();
        assert!(b.proposed > b.accepted && b.accepted > 0);
        assert_eq!(compare(&a.trace, &b.trace).unwrap().flip_count, 0);
        let pool = Budget::new(2);
        let guard = pool.reserve(PAGE + 1).unwrap();
        assert!(pool.reserve(1).is_err());
        drop(guard);
        assert_eq!(pool.used(), 0);
    }
}
