// SPDX-License-Identifier: Apache-2.0
//! Single-owner, synchronous bindings to the sealed arithmetic. No native
//! pointer, uninitialized output or borrowed device storage escapes this API.
#![deny(unsafe_op_in_unsafe_fn)]
use neon_decode_room_turn::{
    cow_pool::Hybrid,
    session_score::{Reason, ScoreBatchTarget, ScoreRefusal},
};
use std::{
    ffi::{c_char, c_int, c_void},
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, OnceLock,
    },
};

pub mod generate;
pub mod parity;
pub mod proof;

pub const MAX_BATCH_WIDTH: usize = 32;
const LABELS: usize = 64;
#[repr(C)]
struct Row {
    state: [u32; 9],
    closing: u32,
    count: u32,
    ids: [u32; LABELS],
    q: *const f32,
    gate: *const f32,
    tail_k: *const f32,
    tail_v: *const f32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Scores {
    nf: u32,
    lp: [f32; LABELS],
}
type Poll = extern "C" fn(*mut c_void, u32) -> c_int;
/// `nm_check` of `metal/neon_3abc_abi.h`: 840 bytes, no padding.
#[repr(C)]
struct Check {
    max_abs_diff: f64,
    live: u32,
    apple_family: u32,
    passed: u32,
    cases: u32,
    comparisons: u32,
    failed_case: u32,
    advisory_comparisons: u32,
    advisory_mismatches: u32,
    device: [u8; 128],
    contract: [u8; 160],
    failure: [u8; 256],
    advisory_first_mismatch: [u8; 256],
}
const _: () = assert!(std::mem::size_of::<Check>() == 840);
extern "C" {
    fn nm_open(kind: u32, sources: *const *const c_char) -> *mut c_void;
    fn nm_close(c: *mut c_void);
    fn nm_live() -> c_int;
    fn nm_upload(c: *mut c_void, slot: u32, data: *const u8, len: usize) -> c_int;
    fn nm_freeze(c: *mut c_void) -> c_int;
    fn nm_readonly(c: *mut c_void) -> c_int;
    fn nm_residency(c: *mut c_void, enabled: c_int) -> c_int;
    fn nm_fault(c: *mut c_void, fault: u32) -> c_int;
    fn nm_score(
        c: *mut c_void,
        prefix: u32,
        k: u32,
        legacy: u32,
        mode: u32,
        rows: *const Row,
        scores: *mut Scores,
        fp64: *mut f64,
        gpu_ms: *mut f64,
        poll: Option<Poll>,
        cookie: *mut c_void,
    ) -> c_int;
    fn nm_decode(
        c: *mut c_void,
        base: u32,
        width: u32,
        q8: u32,
        baseline: u32,
        splits: u32,
        iters: u32,
        check: u32,
        q: *const f32,
        k: *const f32,
        v: *const f32,
        gate: *const f32,
        out: *mut f32,
        gpu_ms: *mut f64,
        max_error: *mut f64,
    ) -> c_int;
    fn nm_startup_check(sources: *const *const c_char, report: *mut Check) -> c_int;
    fn nm_check_selftest(
        sources: *const *const c_char,
        flip_case: u32,
        flip_output: u32,
        report: *mut Check,
    ) -> c_int;
}

/// True only for the ObjC++ bridge. An oracle build cannot emit M4 timings.
pub fn metal_live() -> bool {
    unsafe { nm_live() != 0 }
}

/// `nm21_sdpa_splitk`, the C99 mirror of the v21 baseline decode arm, keeps
/// its scratch in static storage: one CPU run of it at a time per process.
/// Held by the startup check, its oracle self-test and every baseline decode
/// that runs the mirror (an oracle-only build, or checked mode).
fn splitk_oracle() -> MutexGuard<'static, ()> {
    static SPLITK_ORACLE: Mutex<()> = Mutex::new(());
    SPLITK_ORACLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The only contract of this pack: what a caller receives from the device has
/// THE SAME BITS as the compiled-in C99 oracle. A nonzero bound would be
/// another contract and another `backend_epoch`.
pub const CONTRACT: &str = "neon-metal-3abc-vs-c99/1: bit-exact (memcmp) on log-probs, non-finite flags, decode outputs, appended caches and read-only inputs";
/// The largest admitted |device - oracle| over the gating outputs: none.
pub const BOUND: f64 = 0.0;

/// Report of the startup parity check of the live Metal device. Gating
/// outputs decide `passed`; the score intermediates (final attention output,
/// tile summaries, label logits) are advisory: compared and reported only.
#[derive(Clone, Debug, PartialEq)]
pub struct StartupCheck {
    /// The MTLDevice name; empty when there is no device.
    pub device: String,
    /// Highest N in 1..=10 with `supportsFamily(1000 + N)` (9 = MTLGPUFamilyApple9); 0 = none.
    pub apple_family: u32,
    pub passed: bool,
    pub contract: &'static str,
    /// Largest |device - oracle| over the gating binary32 values (0 when passed).
    pub max_abs_diff: f64,
    pub bound: f64,
    pub cases: u32,
    /// Gating outputs compared with memcmp, over all cases run.
    pub comparisons: u32,
    pub failed_case: Option<u32>,
    /// One sentence; `None` when passed.
    pub failure: Option<String>,
    /// Advisory outputs compared with memcmp, over all cases run.
    pub advisory_comparisons: u32,
    /// Advisory outputs whose bits differed. Not a failure: a finding to report.
    pub advisory_mismatches: u32,
    /// The first advisory difference (case, output, byte) as one sentence.
    pub advisory_first_mismatch: Option<String>,
}
impl StartupCheck {
    /// The sentence a refused context creation returns.
    fn refusal(&self) -> String {
        let why = self
            .failure
            .as_deref()
            .unwrap_or("the startup check did not pass");
        if self.device.is_empty() {
            return why.to_string();
        }
        let family = match self.apple_family {
            0 => "no Apple GPU family".to_string(),
            n => format!("apple{n}"),
        };
        format!(
            "Metal device {} ({family}) refused by the startup check: {why}",
            self.device
        )
    }
}
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}
impl Check {
    fn empty() -> Self {
        Self {
            max_abs_diff: 0.,
            live: 0,
            apple_family: 0,
            passed: 0,
            cases: 0,
            comparisons: 0,
            failed_case: u32::MAX,
            advisory_comparisons: 0,
            advisory_mismatches: 0,
            device: [0; 128],
            contract: [0; 160],
            failure: [0; 256],
            advisory_first_mismatch: [0; 256],
        }
    }
    fn report(&self) -> StartupCheck {
        let passed = self.passed != 0;
        StartupCheck {
            device: text(&self.device),
            apple_family: self.apple_family,
            passed,
            contract: CONTRACT,
            max_abs_diff: self.max_abs_diff,
            bound: BOUND,
            cases: self.cases,
            comparisons: self.comparisons,
            failed_case: (self.failed_case != u32::MAX).then_some(self.failed_case),
            failure: (!passed).then(|| text(&self.failure)),
            advisory_comparisons: self.advisory_comparisons,
            advisory_mismatches: self.advisory_mismatches,
            advisory_first_mismatch: (self.advisory_mismatches != 0)
                .then(|| text(&self.advisory_first_mismatch)),
        }
    }
}

/// The process-wide startup check, run once before the first context of a
/// live build: on small fixed inputs the device and the compiled-in C99
/// oracle must give bit-identical gating outputs (`memcmp`, bound zero; see
/// `CONTRACT`); advisory differences are counted in the report. `Ok` only
/// when the device passed; `Err` is the one-sentence reason (a refused
/// device, the first differing case) and, in an oracle-only build, says that
/// no device is live.
pub fn startup_check() -> Result<StartupCheck, String> {
    static CHECK: OnceLock<Result<StartupCheck, String>> = OnceLock::new();
    CHECK
        .get_or_init(|| {
            let mut raw = Check::empty();
            let _serial = splitk_oracle();
            // The bridge borrows the static sources and fills one report. The
            // OnceLock makes this its only call and orders it before every
            // nm_open of a live build.
            unsafe { nm_startup_check(sources().as_ptr(), &mut raw) };
            let report = raw.report();
            if report.passed {
                Ok(report)
            } else {
                Err(report.refusal())
            }
        })
        .clone()
}

/// The comparison routine of the startup check with the C99 oracle as its own
/// candidate; no device arithmetic runs. `flip = Some((case, output))` makes
/// the candidate flip bit 0 of byte 0 of that output (numbered in comparison
/// order) in that case, so the check must fail and name the case.
pub fn startup_check_with_oracle(flip: Option<(u32, u32)>) -> StartupCheck {
    let (case, output) = flip.unwrap_or((u32::MAX, u32::MAX));
    let mut raw = Check::empty();
    let _serial = splitk_oracle();
    // The bridge borrows the static sources and fills one report.
    unsafe { nm_check_selftest(sources().as_ptr(), case, output, &mut raw) };
    raw.report()
}

/// A live build creates contexts only for a device that passed the startup
/// check. An oracle-only build has no device to admit.
fn admit() -> Result<(), String> {
    #[cfg(test)]
    if let Some(report) = injection::injected() {
        if !report.passed {
            return Err(report.refusal());
        }
    }
    if metal_live() {
        startup_check().map(drop)
    } else {
        Ok(())
    }
}

/// Test-only: a startup report that replaces the real one for this thread.
#[cfg(test)]
mod injection {
    use super::StartupCheck;
    use std::cell::RefCell;
    thread_local! {
        static INJECTED: RefCell<Option<StartupCheck>> = const { RefCell::new(None) };
    }
    pub(crate) fn injected() -> Option<StartupCheck> {
        INJECTED.with(|c| c.borrow().clone())
    }
    /// Holds the injected report until dropped.
    pub(crate) struct Injection;
    impl Injection {
        pub(crate) fn set(report: StartupCheck) -> Self {
            INJECTED.with(|c| *c.borrow_mut() = Some(report));
            Self
        }
    }
    impl Drop for Injection {
        fn drop(&mut self) {
            INJECTED.with(|c| *c.borrow_mut() = None);
        }
    }
}

/// Independent source units in ABI order, embedded so neither cwd nor a
/// post-build file substitution can change a dispatched function.
fn sources() -> [*const c_char; 9] {
    [
        concat!(
            include_str!("../../../metal/shaders/v21_baseline.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/v24_w1_regpage.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/v23_coop_bf_8k.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3b_w1_serial.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3b_grouped_16k.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3b_grouped_k1_regpage.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3c_lm_baseline.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3c_lm_wide_b8.metal"),
            "\0"
        ),
        concat!(
            include_str!("../../../metal/shaders/step3c_lm_coop_wide.metal"),
            "\0"
        ),
    ]
    .map(|s| s.as_ptr().cast::<c_char>())
}
struct Handle(NonNull<c_void>);
impl Handle {
    /// A live build waits for the startup check and fails with its reason.
    fn open(kind: u32) -> Result<Self, String> {
        admit()?;
        // nm_open borrows the nine static strings until it returns.
        NonNull::new(unsafe { nm_open(kind, sources().as_ptr()) })
            .map(Self)
            .ok_or_else(|| {
                format!(
                    "bridge initialization failed (kind={kind}): the context's host or device buffers could not be created"
                )
            })
    }
    fn raw(&mut self) -> *mut c_void {
        self.0.as_ptr()
    }
    fn upload(&mut self, slot: u32, bytes: &[u8]) -> Result<(), String> {
        if unsafe { nm_upload(self.raw(), slot, bytes.as_ptr(), bytes.len()) } == 0 {
            Ok(())
        } else {
            Err("invalid packed buffer length or slot".into())
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { nm_close(self.raw()) }
    }
}

/// Per-lane model inputs. The vectors contain Q and gate [Hq,D] and
/// contiguous private K and V [closing_len,Hkv,D], in row-major order.
pub struct ScoreFrontier {
    pub query: Vec<f32>,
    pub gate: Vec<f32>,
    pub key: Vec<f32>,
    pub value: Vec<f32>,
}
type Projection = dyn Fn(Hybrid, usize, usize) -> Result<ScoreFrontier, Reason>;

/// Persistent pair of alternating paged q8_0 KV banks, a q8_0 vocabulary
/// projection, and private pass scratch. The default contents are fixtures.
pub struct Neon3abcContext {
    h: Handle,
    vocab: usize,
    capacity: usize,
    gpu_ms: f64,
    stop_at: u32,
    projection: Option<Box<Projection>>,
}
impl Neon3abcContext {
    pub fn small() -> Result<Self, String> {
        Ok(Self {
            h: Handle::open(0)?,
            vocab: 257,
            capacity: 129,
            gpu_ms: 0.,
            stop_at: 0,
            projection: None,
        })
    }
    pub fn full() -> Result<Self, String> {
        Ok(Self {
            h: Handle::open(1)?,
            vocab: 262144,
            capacity: 131072,
            gpu_ms: 0.,
            stop_at: 0,
            projection: None,
        })
    }
    /// Replace the fixture projection for both scoring arms. The callback
    /// takes (frontier state, prefix length, closing length); it must be a
    /// deterministic function of that lane and the pinned model only.
    pub fn set_projection(
        &mut self,
        f: impl Fn(Hybrid, usize, usize) -> Result<ScoreFrontier, Reason> + 'static,
    ) {
        self.projection = Some(Box::new(f));
    }
    pub fn engine(&mut self) -> ScoreEngine3abc<'_> {
        ScoreEngine3abc(self)
    }
    pub fn legacy(&mut self) -> LegacyScoreBaseline<'_> {
        LegacyScoreBaseline(self)
    }
    /// Slot 0 or 1: K then V in page/head/token order. Slot 2: lm_head rows.
    pub fn upload(&mut self, slot: u32, bytes: &[u8]) -> Result<(), String> {
        self.h.upload(slot, bytes)
    }
    pub fn freeze_inputs(&mut self) -> Result<(), String> {
        if unsafe { nm_freeze(self.h.raw()) } == 0 {
            Ok(())
        } else {
            Err("snapshot allocation failed".into())
        }
    }
    pub fn check_inputs(&mut self) -> Result<(), String> {
        if unsafe { nm_readonly(self.h.raw()) } == 0 {
            Ok(())
        } else {
            Err("KV or weight snapshot mismatch".into())
        }
    }
    pub fn set_residency_hint(&mut self, on: bool) -> bool {
        unsafe { nm_residency(self.h.raw(), on.into()) == 0 }
    }
    pub fn take_gpu_ms(&mut self) -> f64 {
        std::mem::take(&mut self.gpu_ms)
    }
    /// Parity diagnostic: fault only the last vocabulary row (exclude it from labels).
    pub fn inject_non_label(&mut self, x: f32) -> Result<(), String> {
        let fault = if x.is_nan() {
            1
        } else if x.is_infinite() {
            2
        } else {
            return Err("expected nonfinite".into());
        };
        if unsafe { nm_fault(self.h.raw(), fault) } == 0 {
            Ok(())
        } else {
            Err("fault injection failed".into())
        }
    }
    pub fn clear_fault(&mut self) {
        unsafe {
            nm_fault(self.h.raw(), 0);
        }
    }
    /// Diagnostic one-shot stop on a real completed layer of a cancellable read.
    pub fn cancel_after_layer(&mut self, layer: u32) {
        self.stop_at = layer;
    }

    fn batch(
        &mut self,
        prefix: usize,
        states: &[Hybrid],
        lens: &[usize],
        ids: &[&[u32]],
        cancel: Option<&AtomicBool>,
        legacy: bool,
    ) -> Result<Vec<Vec<f32>>, ScoreRefusal> {
        let k = states.len();
        let invalid = |tail| ScoreRefusal {
            tail,
            reason: Reason::InvalidInput,
        };
        if !(1..=MAX_BATCH_WIDTH).contains(&k)
            || (legacy && k != 1)
            || lens.len() != k
            || ids.len() != k
            || prefix > self.capacity
        {
            return Err(invalid(None));
        }
        let mut result = vec![Vec::new(); k];
        let chunks = ids.iter().map(|v| v.len()).max().unwrap().div_ceil(LABELS);
        let mut total = 0;
        let mut inputs = Vec::new();
        for i in 0..k {
            if lens[i] > 131072 - total
                || ids[i].is_empty()
                || ids[i].iter().any(|&x| x as usize >= self.vocab)
            {
                return Err(invalid(Some(i)));
            }
            total += lens[i];
            if let Some(project) = &self.projection {
                if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                    return Err(ScoreRefusal {
                        tail: Some(i),
                        reason: Reason::Cancelled,
                    });
                }
                let row = project(states[i], prefix, lens[i]).map_err(|reason| ScoreRefusal {
                    tail: Some(i),
                    reason,
                })?;
                let h = if self.vocab == 257 { 256 } else { 4096 };
                if row.query.len() != h
                    || row.gate.len() != h
                    || row.key.len() != lens[i] * (h / 4)
                    || row.value.len() != row.key.len()
                {
                    return Err(invalid(Some(i)));
                }
                inputs.push(row);
            }
        }
        // >64 labels: repeat the same full-vocabulary read, gathering only
        // the next label window. Keep every row at the original dispatch K.
        for chunk in 0..chunks {
            if cancel.is_some_and(|f| f.load(Ordering::Acquire)) {
                return Err(ScoreRefusal {
                    tail: Some(0),
                    reason: Reason::Cancelled,
                });
            }
            let rows: Vec<_> = (0..k)
                .map(|i| {
                    let start = chunk * LABELS;
                    let labels = if start >= ids[i].len() {
                        &ids[i][..1]
                    } else {
                        &ids[i][start..ids[i].len().min(start + LABELS)]
                    };
                    let mut r = Row::new(states[i], lens[i], labels);
                    // inputs owns the checked vectors until all gathers complete.
                    if let Some(x) = inputs.get(i) {
                        r.q = x.query.as_ptr();
                        r.gate = x.gate.as_ptr();
                        r.tail_k = x.key.as_ptr();
                        r.tail_v = x.value.as_ptr();
                    }
                    r
                })
                .collect();
            let mut scores = vec![
                Scores {
                    nf: u32::MAX,
                    lp: [f32::NAN; LABELS]
                };
                k
            ];
            let mut ms = 0.;
            let mut cookie = (cancel, std::mem::take(&mut self.stop_at));
            // All arrays are initialized and cover k rows. The bridge never
            // retains pointers and calls poll only on this thread.
            let rc = unsafe {
                nm_score(
                    self.h.raw(),
                    prefix as u32,
                    k as u32,
                    legacy.into(),
                    0,
                    rows.as_ptr(),
                    scores.as_mut_ptr(),
                    ptr::null_mut(),
                    &mut ms,
                    cancel.map(|_| poll as Poll),
                    ptr::from_mut(&mut cookie).cast(),
                )
            };
            self.gpu_ms += ms;
            if rc == 3 {
                return Err(ScoreRefusal {
                    tail: Some(0),
                    reason: Reason::Cancelled,
                });
            }
            if rc != 0 {
                return Err(invalid(None));
            }
            for (i, y) in scores.iter().enumerate() {
                let lp = &y.lp[..rows[i].count as usize];
                if y.nf > 1 {
                    return Err(invalid(Some(i)));
                }
                if y.nf == 1 || lp.iter().any(|v| !v.is_finite()) {
                    return Err(ScoreRefusal {
                        tail: Some(i),
                        reason: Reason::NonFiniteLogit,
                    });
                }
                if chunk * LABELS < ids[i].len() {
                    result[i].extend_from_slice(lp);
                }
            }
        }
        Ok(result)
    }
}
impl Row {
    fn new(s: Hybrid, len: usize, ids: &[u32]) -> Self {
        let mut r = Self {
            state: [0; 9],
            closing: len as u32,
            count: ids.len() as u32,
            ids: [0; LABELS],
            q: ptr::null(),
            gate: ptr::null(),
            tail_k: ptr::null(),
            tail_v: ptr::null(),
        };
        r.state[..4].copy_from_slice(&s.gdn);
        r.state[4..8].copy_from_slice(&s.conv);
        r.state[8] = s.phase;
        r.ids[..ids.len()].copy_from_slice(ids);
        r
    }
}
extern "C" fn poll(cookie: *mut c_void, n: u32) -> c_int {
    // cookie points to batch's live stack tuple, with a shared atomic only.
    let &(flag, stop) = unsafe { &*cookie.cast::<(Option<&AtomicBool>, u32)>() };
    if let Some(f) = flag {
        if n == stop {
            f.store(true, Ordering::Release);
        }
        return f.load(Ordering::Acquire).into();
    }
    0
}
pub struct ScoreEngine3abc<'a>(&'a mut Neon3abcContext);
pub struct LegacyScoreBaseline<'a>(&'a mut Neon3abcContext);
impl ScoreBatchTarget for ScoreEngine3abc<'_> {
    fn vocab_size(&self) -> usize {
        self.0.vocab
    }
    fn score_batch(
        &mut self,
        prefix_len: usize,
        states: &[Hybrid],
        closing_lens: &[usize],
        label_ids: &[&[u32]],
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<Vec<f32>>, ScoreRefusal> {
        self.0
            .batch(prefix_len, states, closing_lens, label_ids, cancel, false)
    }
}
impl ScoreBatchTarget for LegacyScoreBaseline<'_> {
    fn vocab_size(&self) -> usize {
        self.0.vocab
    }
    fn score_batch(
        &mut self,
        prefix_len: usize,
        states: &[Hybrid],
        closing_lens: &[usize],
        label_ids: &[&[u32]],
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<Vec<f32>>, ScoreRefusal> {
        self.0
            .batch(prefix_len, states, closing_lens, label_ids, cancel, true)
    }
}

/// Persistent paged KV, D=128, 32 query heads, 8 KV heads. `run` writes
/// precisely the W fresh token positions and returns [W,4096] attention.
pub struct DecodeSdpaSession(Handle);
pub struct DecodeInput<'a> {
    pub base: u32,
    pub width: u32,
    pub q8: bool,
    pub q: &'a [f32],
    pub key: &'a [f32],
    pub value: &'a [f32],
    pub gate: Option<&'a [f32]>,
}
pub struct DecodeOutput {
    pub values: Vec<f32>,
    pub gpu_ms: f64,
    pub max_error: f64,
}
impl DecodeSdpaSession {
    pub fn edges() -> Result<Self, String> {
        Ok(Self(Handle::open(2)?))
    }
    pub fn long() -> Result<Self, String> {
        Ok(Self(Handle::open(3)?))
    }
    /// K then V, full page capacity (including append padding). The edge
    /// context accepts both formats, distinguished by length. Switching
    /// formats on dispatch starts a new fixture cache in that format.
    pub fn upload_kv(&mut self, kv: &[u8]) -> Result<(), String> {
        self.0.upload(0, kv)
    }
    pub fn run(&mut self, x: &DecodeInput<'_>) -> Result<DecodeOutput, String> {
        self.dispatch(x, false, 0, 1, false)
    }
    /// Diagnostic path: splits=0 uses production policy. Times are totals over iters.
    pub fn dispatch(
        &mut self,
        x: &DecodeInput<'_>,
        baseline: bool,
        splits: u32,
        iters: u32,
        check: bool,
    ) -> Result<DecodeOutput, String> {
        if !matches!(x.width, 1 | 8) {
            return Err("invalid SDPA width".into());
        }
        let n = x.width as usize * 4096;
        if x.q.len() != n
            || x.key.len() != n / 4
            || x.value.len() != n / 4
            || x.gate.is_some_and(|g| g.len() != n)
        {
            return Err("invalid SDPA input shape".into());
        }
        let mut y = DecodeOutput {
            values: vec![0.; n],
            gpu_ms: 0.,
            max_error: 0.,
        };
        let _serial = (baseline && (check || !metal_live())).then(splitk_oracle);
        // Shape validation above covers every pointer read by the C ABI.
        let rc = unsafe {
            nm_decode(
                self.0.raw(),
                x.base,
                x.width,
                x.q8.into(),
                baseline.into(),
                splits,
                iters,
                check.into(),
                x.q.as_ptr(),
                x.key.as_ptr(),
                x.value.as_ptr(),
                x.gate.map_or(ptr::null(), |g| g.as_ptr()),
                y.values.as_mut_ptr(),
                &mut y.gpu_ms,
                &mut y.max_error,
            )
        };
        if rc != 0 {
            return Err(format!(
                "decode rc={rc}, base={}, width={}, splits={splits}, max_error={}",
                x.base, x.width, y.max_error
            ));
        }
        Ok(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The fixed suite of neon_3abc_cpu_oracle.c: 8 score cases of 6 compared
    // outputs (3 advisory, then 3 gating), then 10 decode cases of 4 gating.
    const SCORE_CASES: u32 = 8;
    const CASES: u32 = 18;
    const COMPARISONS: u32 = 8 * 3 + 10 * 4;
    const ADVISORY_COMPARISONS: u32 = 8 * 3;
    /// Score outputs 0..=2 are advisory, 3..=5 gate; flips are numbered so.
    const SCORE_OUTPUTS: [&str; 6] = [
        "final attention output",
        "tile summaries",
        "label logits",
        "log-probs",
        "non-finite flags",
        "KV banks and lm_head weights (read-only)",
    ];
    const DECODE_OUTPUTS: [&str; 4] = [
        "inputs and page table (read-only)",
        "attention output",
        "K cache after append",
        "V cache after append",
    ];
    const NO_DEVICE: &str = "no Metal device is live: this build runs only the C99 oracle on the CPU";

    /// Gating comparisons of the cases before `case`.
    fn gating_before(case: u32) -> u32 {
        if case < SCORE_CASES {
            case * 3
        } else {
            SCORE_CASES * 3 + (case - SCORE_CASES) * 4
        }
    }

    #[test]
    fn oracle_as_candidate_passes_every_comparison() {
        let mut raw = Check::empty();
        let serial = splitk_oracle();
        // The bridge borrows the static sources and fills one report.
        let rc = unsafe { nm_check_selftest(sources().as_ptr(), u32::MAX, u32::MAX, &mut raw) };
        drop(serial);
        assert_eq!(rc, 0);
        assert_eq!(text(&raw.contract), CONTRACT);
        assert_eq!(raw.live != 0, metal_live());
        let r = raw.report();
        assert!(r.passed, "{r:?}");
        assert_eq!((r.cases, r.comparisons), (CASES, COMPARISONS));
        assert_eq!((r.max_abs_diff, r.bound), (0.0, BOUND));
        assert_eq!((r.failed_case, r.failure), (None, None));
        assert_eq!(
            (r.advisory_comparisons, r.advisory_mismatches, r.advisory_first_mismatch),
            (ADVISORY_COMPARISONS, 0, None)
        );
    }

    #[test]
    fn one_flipped_bit_in_a_gating_output_fails_and_names_the_case() {
        let mut flips = Vec::new();
        for (o, name) in (0..).zip(SCORE_OUTPUTS).skip(3) {
            flips.push((7, o, "score K=32 prefix=33", name));
        }
        for (o, name) in (0..).zip(DECODE_OUTPUTS) {
            flips.push((17, o, "decode q8 W=8 base=32 no gate", name));
        }
        flips.push((0, 3, "score K=1 prefix=33 legacy", "log-probs"));
        flips.push((8, 1, "decode fp16 W=1 base=129", "attention output"));
        for (case, output, case_name, output_name) in flips {
            let r = startup_check_with_oracle(Some((case, output)));
            let failure = r.failure.clone().unwrap_or_default();
            assert!(!r.passed, "{r:?}");
            assert_eq!(r.failed_case, Some(case), "{failure}");
            assert!(
                failure.starts_with(&format!("case {case} ({case_name}")),
                "{failure}"
            );
            assert!(failure.contains(&format!("): {output_name}: ")), "{failure}");
            // The suite stops at the flipped output; everything before it passed.
            let (position, advisory) = if case < SCORE_CASES {
                (output - 3, 3 * (case + 1))
            } else {
                (output, ADVISORY_COMPARISONS)
            };
            assert_eq!(r.cases, case + 1, "{failure}");
            assert_eq!(r.comparisons, gating_before(case) + position + 1, "{failure}");
            assert_eq!((r.advisory_comparisons, r.advisory_mismatches), (advisory, 0));
            let binary32 = if case < SCORE_CASES {
                output == 3
            } else {
                output == 1
            };
            if binary32 {
                assert!(r.max_abs_diff > 0.0 && r.max_abs_diff < 1e-3, "{r:?}");
            } else {
                assert_eq!(r.max_abs_diff, 0.0, "{r:?}");
            }
        }
    }

    #[test]
    fn one_flipped_bit_in_an_intermediate_is_one_advisory_mismatch() {
        let mut flips = Vec::new();
        for (o, name) in (0..).zip(SCORE_OUTPUTS).take(3) {
            flips.push((7, o, "score K=32 prefix=33", name));
        }
        flips.push((0, 1, "score K=1 prefix=33 legacy", "tile summaries"));
        flips.push((3, 2, "score K=3 prefix=129", "label logits"));
        for (case, output, case_name, output_name) in flips {
            let r = startup_check_with_oracle(Some((case, output)));
            let first = r.advisory_first_mismatch.clone().unwrap_or_default();
            assert!(r.passed, "{r:?}");
            assert_eq!((r.cases, r.comparisons), (CASES, COMPARISONS), "{first}");
            assert_eq!((r.failed_case, r.failure.clone(), r.max_abs_diff), (None, None, 0.0));
            assert_eq!(
                (r.advisory_comparisons, r.advisory_mismatches),
                (ADVISORY_COMPARISONS, 1),
                "{first}"
            );
            assert!(
                first.starts_with(&format!("case {case} ({case_name}")),
                "{first}"
            );
            assert!(
                first.contains(&format!(
                    "): {output_name}: bits differ from the C99 oracle at byte 0 of "
                )),
                "{first}"
            );
            assert_eq!(first.contains("(max |diff| "), output != 1, "{first}");
        }
    }

    #[test]
    fn failed_check_refuses_contexts_with_its_reason() -> Result<(), String> {
        let failed = startup_check_with_oracle(Some((6, 3)));
        let failure = failed.failure.clone().ok_or("the flipped check passed")?;
        assert!(
            failure.starts_with("case 6 (score K=17 prefix=33"),
            "{failure}"
        );
        let refused_device = StartupCheck {
            device: "Apple M1".into(),
            apple_family: 7,
            failure: Some("the GPU does not support MTLGPUFamilyApple7".into()),
            ..failed.clone()
        };
        for (report, want) in [
            (failed, failure.clone()),
            (
                refused_device,
                "Metal device Apple M1 (apple7) refused by the startup check: \
                 the GPU does not support MTLGPUFamilyApple7"
                    .to_string(),
            ),
        ] {
            let _injection = injection::Injection::set(report);
            let small = Neon3abcContext::small().err().ok_or("context despite a failed check")?;
            let edges = DecodeSdpaSession::edges().err().ok_or("session despite a failed check")?;
            assert_eq!((small.as_str(), edges.as_str()), (want.as_str(), want.as_str()));
        }
        // Without the injection this build's own admission applies again.
        Neon3abcContext::small().map(drop)
    }

    #[test]
    fn startup_report_is_filled() {
        match startup_check() {
            Ok(r) => {
                assert!(metal_live(), "an oracle-only build reported a device: {r:?}");
                assert!(r.passed && !r.device.is_empty() && r.apple_family >= 7, "{r:?}");
                assert_eq!(
                    (r.cases, r.comparisons, r.max_abs_diff, r.bound),
                    (CASES, COMPARISONS, 0.0, BOUND)
                );
                assert_eq!((r.contract, r.failed_case, r.failure), (CONTRACT, None, None));
                // Advisory differences are findings to report, never a failure.
                assert_eq!(r.advisory_comparisons, ADVISORY_COMPARISONS);
                assert_eq!(
                    r.advisory_first_mismatch.is_some(),
                    r.advisory_mismatches != 0
                );
                if let Some(first) = &r.advisory_first_mismatch {
                    eprintln!(
                        "startup check: {} advisory mismatch(es), first: {first}",
                        r.advisory_mismatches
                    );
                }
            }
            Err(e) => {
                assert!(!metal_live(), "the live device was refused: {e}");
                assert_eq!(e, NO_DEVICE);
            }
        }
        // The stored C report, after the check above has run.
        let mut raw = Check::empty();
        // The bridge borrows the static sources and copies its stored report.
        let rc = unsafe { nm_startup_check(sources().as_ptr(), &mut raw) };
        assert_eq!(text(&raw.contract), CONTRACT);
        assert_eq!((rc == 0, raw.live != 0), (metal_live(), metal_live()));
        if !metal_live() {
            assert_eq!((text(&raw.device), raw.apple_family), (String::new(), 0));
            assert_eq!((raw.cases, raw.failed_case), (0, u32::MAX));
            assert_eq!((raw.advisory_comparisons, raw.advisory_mismatches), (0, 0));
            assert_eq!(text(&raw.failure), NO_DEVICE);
            assert!(text(&raw.advisory_first_mismatch).is_empty());
        }
    }
}
