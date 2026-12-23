//! A measured length of time (the design's chapter 9, "The five kinds of time" and "The measurement row"): how long
//! something took, read from one steady clock by the host that ran it and handed in as a value. A length is never
//! worked out by subtracting two stamps: two stamps may come from two clocks, or from one clock that was set
//! between them. So this type has no constructor from two moments and no arithmetic.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a length of time was not measured: the six reasons of the measurement row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NotMeasured {
    /// The thing came in from outside the vault.
    Imported,
    /// It is from before lengths were kept.
    FromBeforeThisWasKept,
    /// The far side ran it and did not say how long it took.
    TheFarSideDidNotSay,
    /// This host has no steady clock to measure it with.
    NotSupportedHere,
    /// It was cut short before its end was reached.
    CutShort,
    /// A restart fell between its start and its end, so no one clock saw both.
    SpannedARestart,
}

/// A measured length of time, or why there is none. No zero and no default stands in for "not measured".
// CHOICE[measured-unit]: whole microseconds: a step of the core takes less than a millisecond, which is the unit of a `Moment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Measured {
    /// Whole microseconds on the steady clock of the machine that measured.
    Micros(u64),
    NotMeasured(NotMeasured),
}

impl Measured {
    /// The length in microseconds; `None` when it was not measured.
    pub fn micros(&self) -> Option<u64> {
        match self {
            Measured::Micros(micros) => Some(*micros),
            Measured::NotMeasured(_) => None,
        }
    }
}

/// A host's steady clock as the step profile reads it: microseconds since a point of the host's choosing, never less
/// than an earlier answer. The host hands in the clock it hands the Gate (`core_gate::Ports::steady`); this crate
/// sits below the Gate and names that port by this shape alone.
pub type StepClock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// THE TWELVE STEPS OF ONE CALL, as a step profile names them (row step-profile-of-notes-find-and-create), in the
/// order it prints them, read in the design's six steps of one call (1 Replica; 2 People, Grant, Setting, Scope;
/// 3 Check-in; 4 Line and Secret; 5 the body runs; 6 one commit):
///
/// - `queue` and `parse` come before step 1 and are the host's own: the line waits from the door's reader to the
///   host's loop, then the host reads it and makes the call (its stamp, the caller's proof) up to the Gate's entry.
/// - `admission` is steps 1 to 3: the verb looked up, the actor proved, the request's digest, the repeat, the
///   judgement, the hooks before, the body's setup.
/// - step 4 takes no time for `notes.find` and `notes.create`.
/// - `pack_body` and `memory_reads` are step 5: the body's span, from its entry to its return, cut in two: the raw
///   reads of its snapshot copies (`memory_reads`, the spans of the reads summed) and the rest (`pack_body`).
/// - `commit_prepare`, `store_build`, `journal_append`, `journal_sync` and `publish` are step 6: the body's result made
///   into one commit, the store's change built, the record sealed and written, the ONE sync of the journal, then the
///   moment published, the Gate's fold and the call's tail.
/// - `receipt_view` and `reply` come after step 6 and are the host's own: the receipt as its caller may see it, then
///   the reply made, written and flushed.
///
/// Every step but `memory_reads` is an OUTER step: each ends where the next begins, at one reading of the host's
/// steady clock, so there is no gap and no overlap, and their lengths sum to the span from the line read to the reply
/// flushed. The marks are readings of ONE steady clock, never two stamps of a clock that may be set between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Step {
    Queue,
    Parse,
    Admission,
    PackBody,
    MemoryReads,
    CommitPrepare,
    StoreBuild,
    JournalAppend,
    JournalSync,
    Publish,
    ReceiptView,
    Reply,
}

impl Step {
    /// The twelve, in the order a profile prints them.
    pub const ALL: [Step; 12] = [
        Step::Queue,
        Step::Parse,
        Step::Admission,
        Step::PackBody,
        Step::MemoryReads,
        Step::CommitPrepare,
        Step::StoreBuild,
        Step::JournalAppend,
        Step::JournalSync,
        Step::Publish,
        Step::ReceiptView,
        Step::Reply,
    ];

    /// The step's name in a profile.
    pub const fn name(self) -> &'static str {
        match self {
            Step::Queue => "queue",
            Step::Parse => "parse",
            Step::Admission => "admission",
            Step::PackBody => "pack_body",
            Step::MemoryReads => "memory_reads",
            Step::CommitPrepare => "commit_prepare",
            Step::StoreBuild => "store_build",
            Step::JournalAppend => "journal_append",
            Step::JournalSync => "journal_sync",
            Step::Publish => "publish",
            Step::ReceiptView => "receipt_view",
            Step::Reply => "reply",
        }
    }

    /// This step begins now on the call's handle, when the call has one ([`StepHandle::begin`]); with none, nothing is
    /// read: the one line each place of the profile writes.
    pub fn begins(self, steps: Option<&StepHandle>) {
        if let Some(steps) = steps {
            steps.begin(self);
        }
    }

    /// The outer step that ends where this one begins: none for the first, and none for `memory_reads`, which lies
    /// inside the body's span and begins at no mark of its own.
    const fn after(self) -> Option<Step> {
        match self {
            Step::Queue | Step::MemoryReads => None,
            Step::Parse => Some(Step::Queue),
            Step::Admission => Some(Step::Parse),
            Step::PackBody => Some(Step::Admission),
            Step::CommitPrepare => Some(Step::PackBody),
            Step::StoreBuild => Some(Step::CommitPrepare),
            Step::JournalAppend => Some(Step::StoreBuild),
            Step::JournalSync => Some(Step::JournalAppend),
            Step::Publish => Some(Step::JournalSync),
            Step::ReceiptView => Some(Step::Publish),
            Step::Reply => Some(Step::ReceiptView),
        }
    }
}

/// What a read of a body asked of the vault: the parts `memory_reads` is told apart in. `Rows` is a raw read of the
/// snapshot (a row by its key, a scan, a range); the others are the reads Memory's door answers from what is kept
/// beside the rows: the words of a search, its vectors, the order of a place by time, a walk of the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReadKind {
    Rows,
    Words,
    Vector,
    Time,
    Walk,
}

impl ReadKind {
    /// The five, in the order a profile prints them.
    pub const ALL: [ReadKind; 5] = [
        ReadKind::Rows,
        ReadKind::Words,
        ReadKind::Vector,
        ReadKind::Time,
        ReadKind::Walk,
    ];

    /// The kind's name in a profile.
    pub const fn name(self) -> &'static str {
        match self {
            ReadKind::Rows => "rows",
            ReadKind::Words => "words",
            ReadKind::Vector => "vector",
            ReadKind::Time => "time",
            ReadKind::Walk => "walk",
        }
    }
}

/// The parts of a code guest's execution inside a call's `pack_body` span, in the order the
/// `host.guest:` companion line prints them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GuestPhase {
    /// Whole span around `pack-recall-ranking`'s call to `codemode.view` (0 for direct Code Mode calls).
    ViewCall,
    /// `pack-recall-ranking`'s input building / serialization and decision decoding around `codemode.view`.
    PackInput,
    /// Code Mode's source read and preparation (`program_of`, `prepare`).
    Prepare,
    /// Code Mode's `pack.list_verbs` call inside `stage_guest`.
    ListVerbs,
    /// Code Mode's caller surface, `placed_by_input`, `help_answer`, and `stage_blob` in `stage_guest`.
    Surface,
    /// Runner port + host runner wrapper overhead (runner port time minus Wasmtime start/run/drop).
    Runner,
    /// Wasmtime instance start (`Store::new` + `instantiate_async`).
    WasmStart,
    /// Wasmtime guest execution (`call_run_step`, excluding host import waits).
    WasmRun,
    /// Wasmtime `Store` and guest drop.
    WasmDrop,
}

impl GuestPhase {
    /// The nine phases, in the order `host.guest:` prints them.
    pub const ALL: [GuestPhase; 9] = [
        GuestPhase::ViewCall,
        GuestPhase::PackInput,
        GuestPhase::Prepare,
        GuestPhase::ListVerbs,
        GuestPhase::Surface,
        GuestPhase::Runner,
        GuestPhase::WasmStart,
        GuestPhase::WasmRun,
        GuestPhase::WasmDrop,
    ];

    /// The phase's name in a profile.
    pub const fn name(self) -> &'static str {
        match self {
            GuestPhase::ViewCall => "view_call",
            GuestPhase::PackInput => "pack_input",
            GuestPhase::Prepare => "prepare",
            GuestPhase::ListVerbs => "list_verbs",
            GuestPhase::Surface => "surface",
            GuestPhase::Runner => "runner",
            GuestPhase::WasmStart => "wasm_start",
            GuestPhase::WasmRun => "wasm_run",
            GuestPhase::WasmDrop => "wasm_drop",
        }
    }
}

/// One phase of a start or a stop, as the profile tells it: its name, how long it took, and by how many bytes the
/// heap grew (or shrank) while it ran (0 where the host counts no heap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    pub name: &'static str,
    pub micros: u64,
    pub heap: i64,
}

/// The phases of one start or one stop: each ends where the next begins, at one reading of the clock.
#[derive(Default)]
struct Phases {
    done: Vec<Phase>,
    open: Option<(&'static str, u64, u64)>,
    counts: Vec<(&'static str, u64)>,
}

/// The mark of the reply's end, after the twelve steps' own places.
const END: usize = 12;

/// The marks in the order the outer steps begin, then the reply's end.
const OUTER: [usize; 12] = [
    Step::Queue as usize,
    Step::Parse as usize,
    Step::Admission as usize,
    Step::PackBody as usize,
    Step::CommitPrepare as usize,
    Step::StoreBuild as usize,
    Step::JournalAppend as usize,
    Step::JournalSync as usize,
    Step::Publish as usize,
    Step::ReceiptView as usize,
    Step::Reply as usize,
    END,
];

/// A mark not read (yet).
const UNREAD: u64 = u64::MAX;

/// How many empty spans [`StepObserver::empty_span_ns`] times.
const EMPTY_SPANS: u64 = 1_000_000;

/// THE STEP PROFILE'S OBSERVER: what a host hands in through the Gate's ports, beside its steady clock, when its
/// profile is on, and nothing at all when it is off. It reads that one clock: every mark of a step is one reading of
/// it, in its microseconds. The host takes a handle for each line its door reads whole ([`StepObserver::line_read`])
/// and arms it for the one call the line makes ([`StepObserver::arm`]); the Gate takes it as that call enters
/// ([`StepObserver::take_armed`]), and the body's snapshot copies and the store's write path carry it for the length
/// of the call. No static, no state of a thread, no build flag: a host that hands in none pays not one reading.
///
/// It is switched on and off while the host runs ([`StepObserver::switch`]): off, it gives no handle and marks no
/// phase, so not one reading of the clock is made for a profile.
pub struct StepObserver {
    clock: StepClock,
    armed: Mutex<Option<StepHandle>>,
    on: AtomicBool,
    /// The verbs whose calls are recorded; `None`: every verb.
    verbs: Mutex<Option<BTreeSet<String>>>,
    phases: Mutex<Phases>,
    /// The bytes live on the program's heap now, where the host counts them.
    heap: Option<fn() -> u64>,
}

impl StepObserver {
    pub fn new(clock: StepClock) -> StepObserver {
        StepObserver {
            clock,
            armed: Mutex::new(None),
            on: AtomicBool::new(true),
            verbs: Mutex::new(None),
            phases: Mutex::default(),
            heap: None,
        }
    }

    /// The observer with the host's own count of its heap: each phase then says how much the heap grew in it.
    pub fn counting_heap(mut self, heap: fn() -> u64) -> StepObserver {
        self.heap = Some(heap);
        self
    }

    /// Turns the profile on for `verbs` (none named: every verb), or off. A call under way ends as it began.
    pub fn switch(&self, on: bool, verbs: Option<BTreeSet<String>>) {
        *locked(&self.verbs) = verbs;
        self.on.store(on, Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Whether the calls of `verb` are recorded now.
    pub fn records(&self, verb: &str) -> bool {
        self.is_on() && locked(&self.verbs).as_ref().is_none_or(|verbs| verbs.contains(verb))
    }

    /// The phase `name` of a start or a stop begins now, and the one before it ends at the same reading of the clock.
    pub fn phase(&self, name: &'static str) {
        if self.is_on() {
            self.next_phase(Some(name));
        }
    }

    /// Time a phase took before this observer could read a clock (a program's load, before its first line).
    pub fn phase_before(&self, name: &'static str, micros: u64) {
        if self.is_on() {
            let heap = 0;
            locked(&self.phases).done.push(Phase { name, micros, heap });
        }
    }

    /// A number told beside the phases (records replayed, bytes read).
    pub fn phase_count(&self, name: &'static str, n: u64) {
        if self.is_on() {
            locked(&self.phases).counts.push((name, n));
        }
    }

    /// The last phase ends now: every phase since the last time this was asked, in order, and the numbers told.
    pub fn end_phases(&self) -> (Vec<Phase>, Vec<(&'static str, u64)>) {
        if locked(&self.phases).open.is_some() {
            self.next_phase(None);
        }
        let taken = std::mem::take(&mut *locked(&self.phases));
        (taken.done, taken.counts)
    }

    fn next_phase(&self, name: Option<&'static str>) {
        let (now, heap) = (self.read(), self.heap.map_or(0, |live| live()));
        let mut phases = locked(&self.phases);
        if let Some((name, began, held)) = phases.open.take() {
            let grew = i64::try_from(heap).unwrap_or(i64::MAX) - i64::try_from(held).unwrap_or(i64::MAX);
            phases.done.push(Phase { name, micros: now.saturating_sub(began), heap: grew });
        }
        phases.open = name.map(|name| (name, now, heap));
    }

    /// One reading of the host's steady clock.
    pub fn read(&self) -> u64 {
        (self.clock)()
    }

    /// One empty span: the two readings a step's span costs, with nothing between them.
    pub fn empty_span(&self) -> u64 {
        let began = self.read();
        self.read().saturating_sub(began)
    }

    /// What one probe costs here, in nanoseconds: 1,000,000 empty spans timed by ONE pair of readings around all of
    /// them, divided by their number. The clock counts microseconds, so one span cannot be read alone.
    pub fn empty_span_ns(&self) -> u64 {
        let began = self.read();
        for _ in 0..EMPTY_SPANS {
            std::hint::black_box(self.empty_span());
        }
        self.read().saturating_sub(began) * 1_000 / EMPTY_SPANS
    }

    /// The handle of one line, as the door's reader returned it whole: the whole span's first reading, then the
    /// queue begins.
    pub fn line_read(&self) -> StepHandle {
        let marks = Marks {
            clock: self.clock.clone(),
            whole: [AtomicU64::new(UNREAD), AtomicU64::new(UNREAD)],
            began: std::array::from_fn(|_| AtomicU64::new(UNREAD)),
            in_body: AtomicBool::new(false),
            read_us: std::array::from_fn(|_| AtomicU64::new(0)),
            in_named: AtomicBool::new(false),
            reads: AtomicU64::new(0),
            guest_us: std::array::from_fn(|_| AtomicU64::new(0)),
            guest_runs: AtomicU64::new(0),
            kept: OnceLock::new(),
        };
        marks.whole[0].store(self.read(), Ordering::Relaxed);
        marks.began[Step::Queue as usize].store(self.read(), Ordering::Relaxed);
        StepHandle(Arc::new(marks))
    }

    /// [`StepObserver::line_read`] while the profile is on; `None`, and not one reading of the clock, while it is off.
    pub fn line_read_when_on(&self) -> Option<StepHandle> {
        self.is_on().then(|| self.line_read())
    }

    /// Arms `handle` for the next call that enters the Gate; it replaces one armed before and never taken.
    pub fn arm(&self, handle: StepHandle) {
        *locked(&self.armed) = Some(handle);
    }

    /// The handle armed for this call, once: the Gate takes it as the call enters, the host takes back one that no
    /// call took.
    pub fn take_armed(&self) -> Option<StepHandle> {
        locked(&self.armed).take()
    }
}

/// The marks of one call: the readings of the host's steady clock at which its steps began, read in order.
#[derive(Clone)]
pub struct StepHandle(Arc<Marks>);

struct Marks {
    clock: StepClock,
    /// The whole span's own pair of readings: the line read, the reply flushed.
    whole: [AtomicU64; 2],
    /// Where each outer step began, at its place in [`Step::ALL`], and the reply's end at [`END`].
    began: [AtomicU64; 13],
    /// The body's span is open: a raw read of its snapshot copies is timed.
    in_body: AtomicBool,
    /// The spans of the reads in the body's span, summed by [`ReadKind`], and how many raw reads.
    read_us: [AtomicU64; 5],
    reads: AtomicU64,
    /// A read of a kind Memory's door answers is open: a raw read inside it is counted, and its time is that read's.
    in_named: AtomicBool,
    /// Spans of code-guest phases inside the body's span, summed by [`GuestPhase`], and guest run count.
    guest_us: [AtomicU64; 9],
    guest_runs: AtomicU64,
    /// The verb a host keeps the call's record under, once the call met what the record asks.
    kept: OnceLock<String>,
}

impl StepHandle {
    /// The step `step` begins now, at one reading of the clock: once, and only after the outer step before it began.
    /// A mark out of that order, or a second one, reads nothing: an inner act's commit or a second commit of the
    /// call stays inside the step it falls in, and a chain that broke off stays broken. `queue` begins with the
    /// handle and `memory_reads` at no mark.
    pub fn begin(&self, step: Step) {
        if let Some(after) = step.after() {
            self.mark(step as usize, after as usize);
        }
    }

    /// The reply's flush returned: the last step ends, then the whole span's second reading.
    pub fn end(&self) {
        self.mark(END, Step::Reply as usize);
        let whole = &self.0.whole[1];
        if whole.load(Ordering::Relaxed) == UNREAD {
            whole.store((self.0.clock)(), Ordering::Relaxed);
        }
    }

    fn mark(&self, at: usize, after: usize) {
        let marks = &self.0;
        if marks.began[after].load(Ordering::Relaxed) == UNREAD
            || marks.began[at].load(Ordering::Relaxed) != UNREAD
        {
            return;
        }
        if at == Step::CommitPrepare as usize {
            marks.in_body.store(false, Ordering::Relaxed);
        }
        marks.began[at].store((marks.clock)(), Ordering::Relaxed);
        if at == Step::PackBody as usize {
            marks.in_body.store(true, Ordering::Relaxed);
        }
    }

    /// The span of one raw read of a snapshot copy, from now until the span is dropped ([`ReadSpan`]): inside the
    /// body's span it is added to `memory_reads` and the read is counted (a miss too); `None`, and no reading of the
    /// clock, outside the body's span.
    pub fn read_span(&self) -> Option<ReadSpan<'_>> {
        let marks = &*self.0;
        if !marks.in_body.load(Ordering::Relaxed) {
            return None;
        }
        if marks.in_named.load(Ordering::Relaxed) {
            marks.reads.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        Some(ReadSpan {
            marks,
            kind: ReadKind::Rows,
            began: (marks.clock)(),
        })
    }

    /// The span of one read Memory's door answers, from now until the span is dropped: inside the body's span its
    /// whole length is added to `memory_reads` under `kind`, the raw reads made inside it included (they are still
    /// counted). `None`, and no reading of the clock, outside the body's span or inside another such read.
    pub fn read_span_of(&self, kind: ReadKind) -> Option<ReadSpan<'_>> {
        let marks = &*self.0;
        if !marks.in_body.load(Ordering::Relaxed) || marks.in_named.swap(true, Ordering::Relaxed) {
            return None;
        }
        Some(ReadSpan {
            marks,
            kind,
            began: (marks.clock)(),
        })
    }

    /// Opens a write-only span for a code-guest phase while the body's span is open; outside it,
    /// returns an inactive guard and reads no clock.
    pub fn guest_span(&self, phase: GuestPhase) -> GuestSpan {
        if !self.0.in_body.load(Ordering::Relaxed) {
            return GuestSpan::off();
        }
        let began = (self.0.clock)();
        GuestSpan(Some(ActiveGuestSpan {
            marks: Arc::clone(&self.0),
            phase,
            began,
        }))
    }

    /// Notes that a code guest ran during this call (while the body's span is open).
    pub fn note_guest_run(&self) {
        if self.0.in_body.load(Ordering::Relaxed) {
            self.0.guest_runs.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Sub-breakdown of code-guest phases recorded during this call; `None` when no code guest ran.
    pub fn guest_times(&self) -> Option<GuestTimes> {
        let runs = self.0.guest_runs.load(Ordering::Relaxed);
        if runs == 0 {
            return None;
        }
        let mut by_phase =
            std::array::from_fn(|phase| self.0.guest_us[phase].load(Ordering::Relaxed));
        let wasm = by_phase[GuestPhase::WasmStart as usize]
            .saturating_add(by_phase[GuestPhase::WasmRun as usize])
            .saturating_add(by_phase[GuestPhase::WasmDrop as usize]);
        by_phase[GuestPhase::Runner as usize] =
            by_phase[GuestPhase::Runner as usize].saturating_sub(wasm);
        Some(GuestTimes { runs, by_phase })
    }

    /// Keeps the call's record under `verb`, once: the host's word that the call is one a profile records.
    pub fn keep(&self, verb: &str) {
        let _ = self.0.kept.set(verb.to_string());
    }

    /// The verb the call's record is kept under, if it is kept.
    pub fn kept(&self) -> Option<&str> {
        self.0.kept.get().map(String::as_str)
    }

    /// The call's twelve lengths and its whole span, once every mark of the chain was read in order and the reply's
    /// end closed it; `None` for a chain that broke off (a body that never ran for the proved Owner, a repeat, a
    /// commit that never reached the journal's sync).
    pub fn times(&self) -> Option<StepTimes> {
        let [start, end] = &self.0.whole;
        self.times_between(start, end)
    }

    /// The host log measures just the chain: from the queue's mark to the reply's end.
    /// Unlike [`Self::times`], this excludes any time between those marks and the
    /// observer's surrounding readings.
    pub fn profile_times(&self) -> Option<StepTimes> {
        let began = &self.0.began;
        self.times_between(&began[Step::Queue as usize], &began[END])
    }

    fn times_between(&self, start: &AtomicU64, end: &AtomicU64) -> Option<StepTimes> {
        let marks = &self.0;
        let read = |mark: &AtomicU64| Some(mark.load(Ordering::Relaxed)).filter(|at| *at != UNREAD);
        let mut steps = [0u64; 12];
        for pair in OUTER.windows(2) {
            steps[pair[0]] =
                read(&marks.began[pair[1]])?.checked_sub(read(&marks.began[pair[0]])?)?;
        }
        let body = steps[Step::PackBody as usize];
        let by_kind = std::array::from_fn(|kind| marks.read_us[kind].load(Ordering::Relaxed));
        let memory = by_kind.iter().sum::<u64>().min(body);
        steps[Step::MemoryReads as usize] = memory;
        steps[Step::PackBody as usize] = body - memory;
        let whole = read(end)?.checked_sub(read(start)?)?;
        Some(StepTimes {
            whole,
            steps,
            by_kind,
            reads: marks.reads.load(Ordering::Relaxed),
        })
    }
}

/// The span of one read in a body's span ([`StepHandle::read_span`], [`StepHandle::read_span_of`]): dropped, it adds
/// its length to `memory_reads` under its kind; a raw read is counted.
pub struct ReadSpan<'a> {
    marks: &'a Marks,
    kind: ReadKind,
    began: u64,
}

impl Drop for ReadSpan<'_> {
    fn drop(&mut self) {
        let took = (self.marks.clock)().saturating_sub(self.began);
        self.marks.read_us[self.kind as usize].fetch_add(took, Ordering::Relaxed);
        if self.kind == ReadKind::Rows {
            self.marks.reads.fetch_add(1, Ordering::Relaxed);
        } else {
            self.marks.in_named.store(false, Ordering::Relaxed);
        }
    }
}

/// The lengths of the steps in [`Step::ALL`]'s order and their enclosing span, in microseconds,
/// and how many raw reads `memory_reads` holds (a miss counted too). The span uses the observer's
/// own readings for [`StepHandle::times`] and the step boundaries for [`StepHandle::profile_times`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepTimes {
    pub whole: u64,
    pub steps: [u64; 12],
    /// `memory_reads` by [`ReadKind`], in [`ReadKind::ALL`]'s order.
    pub by_kind: [u64; 5],
    pub reads: u64,
}

impl StepTimes {
    /// The length of one step.
    pub fn of(&self, step: Step) -> u64 {
        self.steps[step as usize]
    }
}

/// Write-only span of one code-guest phase ([`StepHandle::guest_span`]): dropped, it adds its
/// length to the call's step profile. Exposes no clock reading or elapsed duration to its holder.
pub struct GuestSpan(Option<ActiveGuestSpan>);

struct ActiveGuestSpan {
    marks: Arc<Marks>,
    phase: GuestPhase,
    began: u64,
}

impl GuestSpan {
    /// An inactive span that reads no clock and records nothing.
    pub fn off() -> Self {
        Self(None)
    }
}

impl Drop for GuestSpan {
    fn drop(&mut self) {
        if let Some(active) = self.0.take() {
            let took = (active.marks.clock)().saturating_sub(active.began);
            active.marks.guest_us[active.phase as usize].fetch_add(took, Ordering::Relaxed);
        }
    }
}

/// Code-guest phase lengths for a call that ran at least one code guest, in microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestTimes {
    pub runs: u64,
    /// Lengths by [`GuestPhase`], in [`GuestPhase::ALL`]'s order.
    pub by_phase: [u64; 9],
}

impl GuestTimes {
    /// The length of one code-guest phase.
    pub fn of(&self, phase: GuestPhase) -> u64 {
        self.by_phase[phase as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{decode, encode};

    #[test]
    fn a_measured_length_and_each_reason_for_none_read_back_from_the_stored_form_as_written() {
        let reasons = [
            NotMeasured::Imported,
            NotMeasured::FromBeforeThisWasKept,
            NotMeasured::TheFarSideDidNotSay,
            NotMeasured::NotSupportedHere,
            NotMeasured::CutShort,
            NotMeasured::SpannedARestart,
        ];
        let mut written = std::collections::BTreeSet::new();
        for value in reasons.map(Measured::NotMeasured).into_iter().chain([Measured::Micros(0), Measured::Micros(3_000)]) {
            let stored = encode(&value).expect("a measured length has a stored form");
            assert_eq!(decode::<Measured>(&stored), Ok(value));
            assert!(written.insert(stored), "two values share one stored form");
        }
        // A length of nothing was measured; "not measured" is not a length of nothing.
        assert_eq!(Measured::Micros(0).micros(), Some(0));
        assert_eq!(Measured::NotMeasured(NotMeasured::CutShort).micros(), None);
    }

    /// A steady clock for the tests: each reading moves on by the next of `steps` (by 0 once they run out); the
    /// readings are counted.
    fn script(steps: Vec<u64>) -> (StepClock, Arc<AtomicU64>) {
        let readings = Arc::new(AtomicU64::new(0));
        let (count, held) = (readings.clone(), Mutex::new((0u64, steps.into_iter())));
        let clock: StepClock = Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            let mut held = held.lock().expect("one reader at a time");
            held.0 += held.1.next().unwrap_or(0);
            held.0
        });
        (clock, readings)
    }

    /// The chain of one call walked in order: `inside` raw reads in the body's span, and one read before it and one
    /// after it that are not the body's.
    fn walk(observer: &StepObserver, inside: usize) -> StepHandle {
        let handle = observer.line_read();
        handle.begin(Step::Parse);
        handle.begin(Step::Admission);
        drop(handle.read_span());
        handle.begin(Step::PackBody);
        for _ in 0..inside {
            drop(handle.read_span());
        }
        handle.begin(Step::CommitPrepare);
        drop(handle.read_span());
        for step in [
            Step::StoreBuild,
            Step::JournalAppend,
            Step::JournalSync,
            Step::Publish,
            Step::ReceiptView,
            Step::Reply,
        ] {
            handle.begin(step);
        }
        handle.end();
        handle
    }

    /// Each step is the span between its own two marks: a reading moved on by a number of its own at every mark
    /// shows each length where it belongs, the body's span cut into its read and the rest, and the whole span's pair
    /// of readings around them all.
    #[test]
    fn each_step_spans_its_mark_to_the_next_and_the_body_is_cut_into_its_reads_and_the_rest() {
        let (clock, readings) =
            script(vec![100, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        let observer = StepObserver::new(clock);
        let times = walk(&observer, 1).times().expect("a whole chain");
        assert_eq!(times.steps, [2, 3, 4, 12, 6, 8, 9, 10, 11, 12, 13, 14]);
        assert_eq!((times.whole, times.reads), (120, 1));
        assert_eq!(
            times.steps.iter().sum::<u64>(),
            205 - 101,
            "the outer steps sum to the span from the queue's mark to the reply's end"
        );
        assert_eq!(times.of(Step::JournalSync), 11);
        assert_eq!(
            readings.load(Ordering::Relaxed),
            16,
            "two readings a raw read in the body, none for a read outside it"
        );
        let names: Vec<&str> = Step::ALL.iter().map(|step| step.name()).collect();
        assert_eq!(
            names,
            [
                "queue",
                "parse",
                "admission",
                "pack_body",
                "memory_reads",
                "commit_prepare",
                "store_build",
                "journal_append",
                "journal_sync",
                "publish",
                "receipt_view",
                "reply"
            ]
        );
    }

    /// A read Memory's door answers is told under its kind, with the raw reads made inside it: they are counted and
    /// their time is not told twice.
    #[test]
    fn a_read_of_a_kind_holds_the_raw_reads_made_inside_it() {
        let (clock, readings) = script(vec![1; 64]);
        let handle = StepObserver::new(clock).line_read();
        assert!(handle.read_span_of(ReadKind::Words).is_none(), "outside the body");
        for step in [Step::Parse, Step::Admission, Step::PackBody] {
            handle.begin(step);
        }
        let words = handle.read_span_of(ReadKind::Words);
        let before = readings.load(Ordering::Relaxed);
        assert!(handle.read_span().is_none() && handle.read_span_of(ReadKind::Time).is_none());
        assert_eq!(readings.load(Ordering::Relaxed), before, "no reading inside another read's span");
        drop(words);
        drop(handle.read_span());
        for step in OUTER_AFTER_THE_BODY {
            handle.begin(step);
        }
        handle.end();
        let times = handle.times().expect("a whole chain");
        assert_eq!(times.by_kind, [1, 1, 0, 0, 0], "one step of the clock each: the rows, the words");
        assert_eq!((times.of(Step::MemoryReads), times.reads), (2, 2));
    }

    const OUTER_AFTER_THE_BODY: [Step; 7] = [
        Step::CommitPrepare,
        Step::StoreBuild,
        Step::JournalAppend,
        Step::JournalSync,
        Step::Publish,
        Step::ReceiptView,
        Step::Reply,
    ];

    /// The phases of a start end where the next begins, with the heap each grew; switched off, the observer gives no
    /// handle, marks no phase and reads no clock, and switched to some verbs it records those alone.
    #[test]
    fn phases_follow_each_other_and_a_profile_switched_off_reads_no_clock() {
        static HEAP: AtomicU64 = AtomicU64::new(0);
        let (clock, readings) = script(vec![5, 7, 11, 13]);
        let observer = StepObserver::new(clock).counting_heap(|| HEAP.fetch_add(100, Ordering::Relaxed));
        observer.phase_before("process", 3);
        observer.phase("files");
        observer.phase("rows");
        observer.phase_count("records", 9);
        let (phases, counts) = observer.end_phases();
        let told: Vec<(&str, u64, i64)> = phases.iter().map(|p| (p.name, p.micros, p.heap)).collect();
        assert_eq!(told, [("process", 3, 0), ("files", 7, 100), ("rows", 11, 100)]);
        assert_eq!(counts, [("records", 9)]);
        assert_eq!(observer.end_phases(), (Vec::new(), Vec::new()));

        let before = readings.load(Ordering::Relaxed);
        observer.switch(false, None);
        observer.phase("files");
        assert!(observer.line_read_when_on().is_none() && !observer.records("notes.find"));
        assert_eq!(observer.end_phases(), (Vec::new(), Vec::new()));
        assert_eq!(readings.load(Ordering::Relaxed), before);
        observer.switch(true, Some(["memory.search".to_string()].into()));
        assert!(observer.records("memory.search") && !observer.records("notes.find"));
        observer.switch(true, None);
        assert!(observer.records("notes.find"));
    }

    /// A mark out of the chain's order, or a second one, reads nothing and moves nothing, and a chain that broke off
    /// (a body that never ran for the proved Owner, a repeat) gives no times at all.
    #[test]
    fn a_mark_out_of_order_or_twice_reads_nothing_and_a_chain_that_broke_off_gives_no_times() {
        let (clock, readings) = script(vec![1; 64]);
        let observer = StepObserver::new(clock);
        let handle = observer.line_read();
        handle.begin(Step::StoreBuild);
        handle.begin(Step::Queue);
        handle.begin(Step::MemoryReads);
        drop(handle.read_span());
        assert_eq!(
            readings.load(Ordering::Relaxed),
            2,
            "only the line's two readings"
        );
        handle.begin(Step::Parse);
        handle.begin(Step::Parse);
        assert_eq!(readings.load(Ordering::Relaxed), 3, "a step begins once");
        handle.begin(Step::Admission);
        // No body: every mark after it is out of order.
        for step in [
            Step::CommitPrepare,
            Step::StoreBuild,
            Step::JournalAppend,
            Step::JournalSync,
            Step::Publish,
            Step::ReceiptView,
            Step::Reply,
        ] {
            handle.begin(step);
        }
        handle.end();
        assert_eq!(
            readings.load(Ordering::Relaxed),
            5,
            "the admission's mark and the whole span's second reading"
        );
        assert_eq!(handle.times(), None);
    }

    /// The observer arms a handle for ONE call: the Gate takes it once, and a second take finds none. A kept verb is
    /// kept once.
    #[test]
    fn an_armed_handle_is_taken_once_and_a_record_is_kept_under_one_verb() {
        let (clock, _) = script(Vec::new());
        let observer = StepObserver::new(clock);
        assert!(observer.take_armed().is_none(), "nothing armed");
        let handle = observer.line_read();
        observer.arm(handle.clone());
        assert!(observer.take_armed().is_some());
        assert!(observer.take_armed().is_none(), "taken once");
        assert_eq!(handle.kept(), None);
        handle.keep("notes.find");
        handle.keep("notes.create");
        assert_eq!(handle.kept(), Some("notes.find"));
    }

    /// Code-guest phase spans record only inside the body's span, subtract Wasmtime phases from the
    /// enclosing runner span, and read no clock outside the body or when off.
    #[test]
    fn guest_phases_record_when_in_body_and_read_no_clock_outside_or_when_off() {
        let (clock, readings) = script(vec![1; 64]);
        let handle = StepObserver::new(clock).line_read();
        let before = readings.load(Ordering::Relaxed);
        drop(GuestSpan::off());
        drop(handle.guest_span(GuestPhase::Prepare));
        handle.note_guest_run();
        assert_eq!(
            readings.load(Ordering::Relaxed),
            before,
            "no clock read outside body or when off"
        );
        assert_eq!(handle.guest_times(), None);

        for step in [Step::Parse, Step::Admission, Step::PackBody] {
            handle.begin(step);
        }
        assert_eq!(handle.guest_times(), None, "none until a guest runs");
        handle.note_guest_run();
        {
            let _view = handle.guest_span(GuestPhase::ViewCall);
            drop(handle.guest_span(GuestPhase::Prepare));
            {
                let _runner = handle.guest_span(GuestPhase::Runner);
                drop(handle.guest_span(GuestPhase::WasmStart));
                drop(handle.guest_span(GuestPhase::WasmRun));
                drop(handle.guest_span(GuestPhase::WasmDrop));
            }
        }
        let guest = handle.guest_times().expect("a guest ran");
        assert_eq!(guest.runs, 1);
        assert_eq!(guest.of(GuestPhase::Prepare), 1);
        assert_eq!(guest.of(GuestPhase::WasmStart), 1);
        assert_eq!(guest.of(GuestPhase::WasmRun), 1);
        assert_eq!(guest.of(GuestPhase::WasmDrop), 1);
        // Runner span opened before WasmStart (t0), WasmStart/Run/Drop each took 1 (6 ticks total inside),
        // and runner closed at t0+7 => runner total 7 minus wasm (3) = 4.
        assert_eq!(guest.of(GuestPhase::Runner), 4);
        assert!(guest.of(GuestPhase::ViewCall) > guest.of(GuestPhase::Runner));
        let names: Vec<&str> = GuestPhase::ALL.iter().map(|phase| phase.name()).collect();
        assert_eq!(
            names,
            [
                "view_call",
                "pack_input",
                "prepare",
                "list_verbs",
                "surface",
                "runner",
                "wasm_start",
                "wasm_run",
                "wasm_drop",
            ]
        );
    }

    proptest::proptest! {
        /// THE SUM RULE's law, for any clock that never goes back: the twelve steps sum to the span from the queue's
        /// mark to the reply's end with no gap and no overlap; the whole span's own pair lies around them, by the two
        /// readings outside the chain alone; `memory_reads` is the reads' own spans, summed, and with `pack_body` it
        /// is the body's span.
        #[test]
        fn the_twelve_steps_sum_to_the_span_from_line_read_to_reply_flushed_with_no_gap_or_overlap(
            inside in 0usize..24,
            moves in proptest::collection::vec(0u64..50_000, 62),
        ) {
            let count = 14 + 2 * inside;
            let moves: Vec<u64> = moves.into_iter().take(count).collect();
            let (clock, readings) = script(moves.clone());
            let observer = StepObserver::new(clock);
            let times = walk(&observer, inside).times().expect("a whole chain");
            proptest::prop_assert_eq!(readings.load(Ordering::Relaxed), count as u64);
            let sum: u64 = times.steps.iter().sum();
            proptest::prop_assert_eq!(sum, moves[2..=12 + 2 * inside].iter().sum::<u64>());
            proptest::prop_assert_eq!(times.whole - sum, moves[1] + moves[13 + 2 * inside]);
            let read_spans: u64 = (0..inside).map(|j| moves[6 + 2 * j]).sum();
            proptest::prop_assert_eq!(times.of(Step::MemoryReads), read_spans);
            let body: u64 = moves[5..=5 + 2 * inside].iter().sum();
            proptest::prop_assert_eq!(times.of(Step::PackBody) + times.of(Step::MemoryReads), body);
            proptest::prop_assert_eq!(times.reads, inside as u64);
        }
    }
}
