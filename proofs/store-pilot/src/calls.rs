//! The calls the run makes at the Store's door, and their weights.
//!
//! A call names what to do in small numbers (a key out of four, a reader out of two, a marker
//! taken earlier by its place in a list); the pilot turns them into the Store's own values when
//! it makes the call. So generation needs no state, and every sequence that shrinking leaves is
//! still a sequence the pilot can run.

use crate::model::Break;
use proptest::prelude::*;
use proptest_state_machine::ReferenceStateMachine;

/// What a step of a change is to be, before the pilot resolves it.
#[derive(Clone, Debug)]
pub enum OpPlan {
    Put { key: usize, kind: usize, value: u8, place: usize },
    Delete { key: usize },
    Owe { work: usize, key: usize },
    /// Clear the marker taken `pick`-th (in the list of taken markers); or, `made_up`, with a
    /// token the Store never gave.
    Clear { pick: usize, made_up: bool },
    UseBlob { blob: usize },
    DropBlob { blob: usize },
    Acknowledge { reader: usize, to: Target },
    /// Fourth pass: a use of a blob that names its row, and its drop.
    UseBlobFor { key: usize, blob: usize },
    DropBlobFor { key: usize, blob: usize },
}

/// What a change expects of one row.
#[derive(Clone, Copy, Debug)]
pub enum ExpectPlan {
    Absent,
    Present,
    /// The version the row has now (holds when the row is there).
    Current,
    /// A version the row had in a snapshot held earlier, or one it never had: stale on purpose.
    Old,
}

#[derive(Clone, Debug)]
pub struct ChangePlan {
    pub expects: Vec<(usize, ExpectPlan)>,
    pub ops: Vec<OpPlan>,
}

/// Where an acknowledge puts a reader's cursor, from where it is now.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    Back(u64),
    Same,
    Forward(u64),
    Last,
    /// Past the last commit.
    Ahead(u64),
}

/// The state a resync puts the cursor at.
#[derive(Clone, Copy, Debug)]
pub enum Source {
    /// A snapshot taken now.
    Fresh,
    /// A snapshot held earlier (it may be older than the kept feed).
    Held(usize),
    /// A commit that does not exist yet.
    Ahead,
}

#[derive(Clone, Copy, Debug)]
pub struct PrunePlan {
    /// How far past the pilot's clock the prune's `now` is.
    pub later: u64,
    pub retention: u64,
}

/// The packing of one copy of a moved large file, from a small space.
#[derive(Clone, Copy, Debug)]
pub enum PackingPlan {
    /// Not packed, the thing whole: the packing the bytes have as staged.
    Whole,
    /// zstd at level 3, in pieces of the smallest size.
    Packed,
}

/// The pairs a move keeps a large file as (objective 52, piece A1), in the order a read takes them:
/// one copy, two, or memory with the folder. Each has a copy in the folder, so none is refused
/// for keeping a file in memory alone.
#[derive(Clone, Copy, Debug)]
pub enum PairsPlan {
    /// One copy in the folder.
    One(PackingPlan),
    /// Two copies in the folder.
    Two(PackingPlan, PackingPlan),
    /// A copy in memory, read first, and one in the folder.
    MemoryWithFolder(PackingPlan, PackingPlan),
}

/// Which moment a bounded scan reads.
#[derive(Clone, Copy, Debug)]
pub enum ScanView {
    Raw,
    Shown,
    /// A snapshot held earlier (in its own mode); the shown view now when none is held.
    Held(usize),
}

/// One transition of the run.
#[derive(Clone, Debug)]
pub enum Call {
    Apply(ChangePlan),
    /// The change through `apply_proved`: the proof must list exactly the bodies the commit put.
    ApplyProved(ChangePlan),
    /// The change, with the engine made to stop after step `step` of its commit; then the store is
    /// opened again. With `proved`, through `apply_proved`, which must then give no proof.
    CrashApply { change: ChangePlan, step: usize, proved: bool },
    /// Step 7 ("blobs freed") is a step a table of kinds and a prune never reach: the call must
    /// then end whole, and the point must be gone with it.
    CrashSetKinds { known: u8, step: usize },
    CrashPrune { prune: PrunePlan, step: usize },
    /// A clean compaction: the moment is the same, the log after it is empty.
    Compact,
    /// A compaction with the engine made to stop after step `step` of it; then the store is opened
    /// again, to the same moment.
    CrashCompact { step: usize },
    /// `compact_when_larger(limit)`, with a compaction step armed when `crash_step` is given: a
    /// call that finds the log small reaches no step, and the point must go with it.
    CompactWhenLarger { limit: u64, crash_step: Option<usize> },
    /// A bounded range read of `table`, from bound `from` to bound `to` (or the table's end), at
    /// most `limit` rows, compared with the model's rows of that moment.
    ScanRange { table: usize, from: usize, to: Option<usize>, limit: usize, view: ScanView },
    /// A clean close and open; first, when `wrong_stamp_first`, an open with another build's stamp.
    Reopen { wrong_stamp_first: bool },
    /// A second open of the folder while the store is open.
    SecondOpen,
    TakeMarker { pick: usize },
    ClearTaken { pick: usize, made_up: bool },
    Acknowledge { reader: usize, to: Target },
    ReadFeed { reader: usize, limit: usize, then_acknowledge: bool },
    Prune(PrunePlan),
    Resync { reader: usize, from: Source },
    /// A table of kinds: bit `i` of `known` declares kind `i`.
    SetKinds { known: u8 },
    TakeSnapshot { shown: bool },
    DropSnapshot { pick: usize },
    StageBlob { blob: usize },
    /// Fourth pass: `WriteHandle::scrub` (a compaction when the log is not empty, and the blob
    /// files no use holds removed).
    Scrub,
    /// Objective 52: `WriteHandle::move_large`, the bytes of blob `blob` kept from here on as
    /// `pairs`.
    MoveLarge { blob: usize, pairs: PairsPlan },
    /// The move with the engine made to stop after step `step` of it; then the store is opened
    /// again, with the bytes at the pairs before the switch or at the new ones, whole.
    CrashMoveLarge { blob: usize, pairs: PairsPlan, step: usize },
    /// Objective 52, piece A2: `WriteHandle::move_texts`, the body of row `key` kept from here on in
    /// a file of bodies packed as `packing` says, or with `None` in the page of its row again.
    MoveText { key: usize, packing: Option<PackingPlan> },
    /// The move of a text with the engine made to stop after step `step` of it; then the store is
    /// opened again, with the body where it lay before the switch or where the move put it, whole.
    CrashMoveText { key: usize, packing: Option<PackingPlan>, step: usize },
    /// Objective 52, piece A3: `WriteHandle::move_texts_to`, the body of row `key` kept from here on in TWO
    /// COPIES, each a file of bodies of its own, packed as `first` and as `second` say and read in that order.
    /// With `step`: the engine made to stop after that step of the move, then an open.
    MoveTextTwo { key: usize, first: PackingPlan, second: PackingPlan, step: Option<usize> },
    /// A DAMAGED FIRST COPY'S READ: where the body of row `key` has two copies, the store is closed, one byte
    /// of the first copy's file is changed, the store is opened and every row read: the second copy answers and
    /// nothing is removed. Then the copy is written again by the one way to move (`move_texts_to` with the
    /// packings it has). With `step` that move is stopped after its step, the store opened, and it is done again.
    ReadDamagedCopy { key: usize, step: Option<usize> },
    /// A COLD UNIT'S PACKING: `move_texts_to` of all four rows with a packing of one unit (zstd at level 19):
    /// one file of bodies holds every body. With `step`: stopped after that step, then an open.
    PackUnit { step: Option<usize> },
    /// A UNIT'S WAKE: row `key` is opened (its one piece), then `Store::wake_units` reads the rest of its unit,
    /// after which no thing of the unit asks the disk for a piece. The marks of the copies read good are written
    /// (`WriteHandle::keep_good_reads`). With `step`: a stop is armed first, which no step of a wake reaches, and
    /// then the store is opened.
    WakeUnit { key: usize, step: Option<usize> },
    /// Objective 52, row 2 (S2): an erase of row `key` (delete the row, then `compact_erasing`
    /// from before the delete; once done, no file of the folder holds the bytes of an erased blob).
    Erase { key: usize },
    /// The erase with the engine made to stop after step `step` (1..=7 of the delete commit when
    /// `in_compaction` is false, or 1..=7 of `compact_erasing` when `in_compaction` is true),
    /// then an open.
    CrashErase { key: usize, in_compaction: bool, step: usize },
}

/// What a whole run is set up with. The generation of calls does not depend on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Plan {
    pub broken: Option<Break>,
}

fn target() -> impl Strategy<Value = Target> {
    prop_oneof![
        2 => (1u64..4).prop_map(Target::Back),
        1 => Just(Target::Same),
        2 => (1u64..4).prop_map(Target::Forward),
        3 => Just(Target::Last),
        1 => (0u64..2).prop_map(Target::Ahead),
    ]
}

fn op() -> impl Strategy<Value = OpPlan> {
    prop_oneof![
        12 => (0usize..4, 0usize..3, 0u8..4, 0usize..2).prop_map(|(key, kind, value, place)| OpPlan::Put { key, kind, value, place }),
        4 => (0usize..4).prop_map(|key| OpPlan::Delete { key }),
        4 => (0usize..2, 0usize..3).prop_map(|(work, key)| OpPlan::Owe { work, key }),
        1 => (0usize..8, prop::bool::weighted(0.2)).prop_map(|(pick, made_up)| OpPlan::Clear { pick, made_up }),
        1 => (0usize..2).prop_map(|blob| OpPlan::UseBlob { blob }),
        1 => (0usize..2).prop_map(|blob| OpPlan::DropBlob { blob }),
        1 => (0usize..2, target()).prop_map(|(reader, to)| OpPlan::Acknowledge { reader, to }),
        2 => (0usize..4, 0usize..2).prop_map(|(key, blob)| OpPlan::UseBlobFor { key, blob }),
        1 => (0usize..4, 0usize..2).prop_map(|(key, blob)| OpPlan::DropBlobFor { key, blob }),
    ]
}

fn expect() -> impl Strategy<Value = (usize, ExpectPlan)> {
    let is = prop_oneof![Just(ExpectPlan::Absent), Just(ExpectPlan::Present), Just(ExpectPlan::Current), Just(ExpectPlan::Old)];
    (0usize..4, is)
}

fn change() -> impl Strategy<Value = ChangePlan> {
    let expects = prop_oneof![3 => Just(Vec::new()), 1 => prop::collection::vec(expect(), 1..=2)];
    (expects, prop::collection::vec(op(), 1..=4)).prop_map(|(expects, ops)| ChangePlan { expects, ops })
}

fn prune() -> impl Strategy<Value = PrunePlan> {
    let retention = prop_oneof![Just(0u64), Just(2), Just(6), Just(20), Just(u64::MAX)];
    (0u64..12, retention).prop_map(|(later, retention)| PrunePlan { later, retention })
}

fn source() -> impl Strategy<Value = Source> {
    prop_oneof![4 => Just(Source::Fresh), 2 => (0usize..4).prop_map(Source::Held), 1 => Just(Source::Ahead)]
}

fn scan() -> impl Strategy<Value = Call> {
    let view = prop_oneof![2 => Just(ScanView::Raw), 2 => Just(ScanView::Shown), 1 => (0usize..4).prop_map(ScanView::Held)];
    let to = prop_oneof![3 => (0usize..8).prop_map(Some), 1 => Just(None)];
    (0usize..2, 0usize..8, to, 0usize..5, view).prop_map(|(table, from, to, limit, view)| Call::ScanRange { table, from, to, limit, view })
}

fn compaction_limit() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0u64), Just(512), Just(4_096), Just(32_768), Just(u64::MAX)]
}

/// Whole, or with a stop after one of the seven steps.
fn stop() -> impl Strategy<Value = Option<usize>> {
    prop::option::weighted(0.4, 1usize..=7)
}

fn packing() -> impl Strategy<Value = PackingPlan> {
    prop_oneof![Just(PackingPlan::Whole), Just(PackingPlan::Packed)]
}

fn pairs() -> impl Strategy<Value = PairsPlan> {
    prop_oneof![
        packing().prop_map(PairsPlan::One),
        (packing(), packing()).prop_map(|(a, b)| PairsPlan::Two(a, b)),
        (packing(), packing()).prop_map(|(a, b)| PairsPlan::MemoryWithFolder(a, b)),
    ]
}

/// Every transition, weighted.
pub fn call() -> BoxedStrategy<Call> {
    prop_oneof![
        30 => change().prop_map(Call::Apply),
        6 => change().prop_map(Call::ApplyProved),
        10 => (change(), 1usize..=7, prop::bool::weighted(0.3)).prop_map(|(change, step, proved)| Call::CrashApply { change, step, proved }),
        2 => (0u8..8, 1usize..=7).prop_map(|(known, step)| Call::CrashSetKinds { known, step }),
        2 => (prune(), 1usize..=7).prop_map(|(prune, step)| Call::CrashPrune { prune, step }),
        3 => Just(Call::Compact),
        4 => (1usize..=7).prop_map(|step| Call::CrashCompact { step }),
        3 => (compaction_limit(), prop::option::weighted(0.4, 1usize..=7))
            .prop_map(|(limit, crash_step)| Call::CompactWhenLarger { limit, crash_step }),
        5 => scan(),
        5 => any::<bool>().prop_map(|wrong_stamp_first| Call::Reopen { wrong_stamp_first }),
        2 => Just(Call::SecondOpen),
        6 => (0usize..8).prop_map(|pick| Call::TakeMarker { pick }),
        6 => (0usize..8, prop::bool::weighted(0.1)).prop_map(|(pick, made_up)| Call::ClearTaken { pick, made_up }),
        8 => (0usize..2, target()).prop_map(|(reader, to)| Call::Acknowledge { reader, to }),
        8 => (0usize..2, 1usize..4, prop::bool::weighted(0.7))
            .prop_map(|(reader, limit, then_acknowledge)| Call::ReadFeed { reader, limit, then_acknowledge }),
        5 => prune().prop_map(Call::Prune),
        5 => (0usize..2, source()).prop_map(|(reader, from)| Call::Resync { reader, from }),
        4 => (0u8..8).prop_map(|known| Call::SetKinds { known }),
        4 => any::<bool>().prop_map(|shown| Call::TakeSnapshot { shown }),
        2 => (0usize..4).prop_map(|pick| Call::DropSnapshot { pick }),
        3 => (0usize..2).prop_map(|blob| Call::StageBlob { blob }),
        2 => Just(Call::Scrub),
        4 => (0usize..2, pairs()).prop_map(|(blob, pairs)| Call::MoveLarge { blob, pairs }),
        3 => (0usize..2, pairs(), 1usize..=7)
            .prop_map(|(blob, pairs, step)| Call::CrashMoveLarge { blob, pairs, step }),
        3 => (0usize..4).prop_map(|key| Call::Erase { key }),
        3 => (0usize..4, any::<bool>(), 1usize..=7)
            .prop_map(|(key, in_compaction, step)| Call::CrashErase { key, in_compaction, step }),
        3 => (0usize..4, prop::option::of(packing()))
            .prop_map(|(key, packing)| Call::MoveText { key, packing }),
        3 => (0usize..4, prop::option::of(packing()), 1usize..=7)
            .prop_map(|(key, packing, step)| Call::CrashMoveText { key, packing, step }),
        2 => (0usize..4, packing(), packing(), stop())
            .prop_map(|(key, first, second, step)| Call::MoveTextTwo { key, first, second, step }),
        2 => (0usize..4, stop()).prop_map(|(key, step)| Call::ReadDamagedCopy { key, step }),
        2 => stop().prop_map(|step| Call::PackUnit { step }),
        2 => (0usize..4, stop()).prop_map(|(key, step)| Call::WakeUnit { key, step }),
    ]
    .boxed()
}

#[allow(dead_code)] // used by the large-file mix, not by `after_merge`
fn large_file_change() -> impl Strategy<Value = ChangePlan> {
    let ops = prop_oneof![
        6 => (0usize..2).prop_map(|blob| vec![OpPlan::UseBlob { blob }]),
        6 => (0usize..2).prop_map(|blob| vec![OpPlan::DropBlob { blob }]),
        5 => (0usize..2, 0usize..2, 0u8..4, 0usize..2, 0usize..2).prop_map(
            |(key, kind, value, place, blob)| {
                vec![
                    OpPlan::Put { key, kind, value, place },
                    OpPlan::UseBlobFor { key, blob },
                ]
            },
        ),
        5 => (0usize..2).prop_map(|key| vec![OpPlan::Delete { key }]),
        2 => (0usize..2, 0usize..2).prop_map(|(key, blob)| vec![OpPlan::DropBlobFor { key, blob }]),
        1 => (0usize..2, 0usize..2, 0u8..4, 0usize..2)
            .prop_map(|(key, kind, value, place)| vec![OpPlan::Put { key, kind, value, place }]),
    ];
    ops.prop_map(|ops| ChangePlan { expects: Vec::new(), ops })
}

/// A second mix, heavy in large files (objective 52, row 2): stage, use, move, drop, delete,
/// erase, file again, open, and stops after every step, so the generator itself reaches the class
/// finding 1 belongs to.
#[allow(dead_code)]
pub fn large_file_call() -> BoxedStrategy<Call> {
    prop_oneof![
        18 => (0usize..2).prop_map(|blob| Call::StageBlob { blob }),
        36 => large_file_change().prop_map(Call::Apply),
        5 => (large_file_change(), 1usize..=7, prop::bool::weighted(0.2))
            .prop_map(|(change, step, proved)| Call::CrashApply { change, step, proved }),
        18 => (0usize..2, pairs()).prop_map(|(blob, pairs)| Call::MoveLarge { blob, pairs }),
        5 => (0usize..2, pairs(), 1usize..=7)
            .prop_map(|(blob, pairs, step)| Call::CrashMoveLarge { blob, pairs, step }),
        14 => prop::bool::weighted(0.05)
            .prop_map(|wrong_stamp_first| Call::Reopen { wrong_stamp_first }),
        2 => (0usize..2).prop_map(|key| Call::Erase { key }),
        2 => (0usize..2, any::<bool>(), 1usize..=7)
            .prop_map(|(key, in_compaction, step)| Call::CrashErase { key, in_compaction, step }),
        1 => Just(Call::Compact),
        2 => (1usize..=7).prop_map(|step| Call::CrashCompact { step }),
        1 => Just(Call::Scrub),
        1 => any::<bool>().prop_map(|shown| Call::TakeSnapshot { shown }),
    ]
    .boxed()
}

/// The calls of the large-file mix, with the same reference model.
#[allow(dead_code)]
pub struct StoreCallsLargeFiles;

impl ReferenceStateMachine for StoreCallsLargeFiles {
    type State = Plan;
    type Transition = Call;

    fn init_state() -> BoxedStrategy<Plan> {
        Just(Plan::default()).boxed()
    }
    fn transitions(_: &Plan) -> BoxedStrategy<Call> {
        large_file_call()
    }
    fn apply(plan: Plan, _: &Call) -> Plan {
        plan
    }
}

/// The calls of the run, with a model that is right.
pub struct StoreCalls;

impl ReferenceStateMachine for StoreCalls {
    type State = Plan;
    type Transition = Call;

    fn init_state() -> BoxedStrategy<Plan> {
        Just(Plan::default()).boxed()
    }
    fn transitions(_: &Plan) -> BoxedStrategy<Call> {
        call()
    }
    fn apply(plan: Plan, _: &Call) -> Plan {
        plan
    }
}

/// The same calls, with the model broken in one place: the run must fail.
pub struct StoreCallsWithBrokenModel<const BREAK: u8>;

impl<const BREAK: u8> ReferenceStateMachine for StoreCallsWithBrokenModel<BREAK> {
    type State = Plan;
    type Transition = Call;

    fn init_state() -> BoxedStrategy<Plan> {
        let broken = match BREAK {
            0 => Break::ClearIgnoresTheToken,
            1 => Break::CursorMayMoveBack,
            _ => Break::DeleteTellsTheFeedNothing,
        };
        Just(Plan { broken: Some(broken) }).boxed()
    }
    fn transitions(_: &Plan) -> BoxedStrategy<Call> {
        call()
    }
    fn apply(plan: Plan, _: &Call) -> Plan {
        plan
    }
}
