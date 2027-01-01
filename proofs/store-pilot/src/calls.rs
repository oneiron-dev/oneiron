//! Calls refer to short indices. Resolving them at execution time keeps shrunk traces
//! valid after earlier operations, including marker takes, disappear.

use crate::model::Break;
use proptest::prelude::*;
use proptest_state_machine::ReferenceStateMachine;

#[derive(Clone, Debug)]
pub enum OpPlan {
    Put { key: usize, kind: usize, value: u8, place: usize },
    Delete { key: usize },
    Owe { work: usize, key: usize },
    /// Index into the previously taken markers. A forged token must leave the marker intact.
    Clear { pick: usize, made_up: bool },
    UseBlob { blob: usize },
    DropBlob { blob: usize },
    Acknowledge { reader: usize, to: Target },
    UseBlobFor { key: usize, blob: usize },
    DropBlobFor { key: usize, blob: usize },
}

#[derive(Clone, Copy, Debug)]
pub enum ExpectPlan {
    Absent,
    Present,
    Current,
    /// A version the row had in a snapshot held earlier, or one it never had: stale on purpose.
    Old,
}

#[derive(Clone, Debug)]
pub struct ChangePlan {
    pub expects: Vec<(usize, ExpectPlan)>,
    pub ops: Vec<OpPlan>,
}

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Back(u64),
    Same,
    Forward(u64),
    Last,
    /// Past the last commit.
    Ahead(u64),
}

#[derive(Clone, Copy, Debug)]
pub enum Source {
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

#[derive(Clone, Copy, Debug)]
pub enum PackingPlan {
    Whole,
    /// zstd at level 3, in pieces of the smallest size.
    Packed,
}

/// A read tries copies in order. At least one must be on disk.
#[derive(Clone, Copy, Debug)]
pub enum PairsPlan {
    One(PackingPlan),
    Two(PackingPlan, PackingPlan),
    MemoryWithFolder(PackingPlan, PackingPlan),
}

#[derive(Clone, Copy, Debug)]
pub enum ScanView {
    Raw,
    Shown,
    /// A snapshot held earlier (in its own mode); the shown view now when none is held.
    Held(usize),
}

#[derive(Clone, Debug)]
pub enum Call {
    Apply(ChangePlan),
    ApplyProved(ChangePlan),
    CrashApply { change: ChangePlan, step: usize, proved: bool },
    /// Kind changes and prunes never reach step 7 (freeing blobs).
    CrashSetKinds { known: u8, step: usize },
    CrashPrune { prune: PrunePlan, step: usize },
    Compact,
    CrashCompact { step: usize },
    /// `compact_when_larger(limit)`, with a compaction step armed when `crash_step` is given: a
    /// call that finds the log small reaches no step, and the point must go with it.
    CompactWhenLarger { limit: u64, crash_step: Option<usize> },
    ScanRange { table: usize, from: usize, to: Option<usize>, limit: usize, view: ScanView },
    Reopen { wrong_stamp_first: bool },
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
    Scrub,
    MoveLarge { blob: usize, pairs: PairsPlan },
    CrashMoveLarge { blob: usize, pairs: PairsPlan, step: usize },
    /// None returns the body to its row page.
    MoveText { key: usize, packing: Option<PackingPlan> },
    CrashMoveText { key: usize, packing: Option<PackingPlan>, step: usize },
    MoveTextTwo { key: usize, first: PackingPlan, second: PackingPlan, step: Option<usize> },
    /// Damage one closed file, read through its peer and repack. The stop applies to the repair.
    ReadDamagedCopy { key: usize, step: Option<usize> },
    /// Pack the four rows together as one cold unit.
    PackUnit { step: Option<usize> },
    /// Reading the rest of a woken unit must need no disk reads.
    WakeUnit { key: usize, step: Option<usize> },
    /// S2 covers both the delete commit and the following erasing compaction.
    Erase { key: usize },
    CrashErase { key: usize, in_compaction: bool, step: usize },
}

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

/// Bias toward the large-file lifecycle and its crash points.
fn large_file_call() -> BoxedStrategy<Call> {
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

pub struct StoreCalls<const LARGE: bool>;

impl<const LARGE: bool> ReferenceStateMachine for StoreCalls<LARGE> {
    type State = Plan;
    type Transition = Call;

    fn init_state() -> BoxedStrategy<Plan> {
        Just(Plan::default()).boxed()
    }

    fn transitions(_: &Plan) -> BoxedStrategy<Call> {
        if LARGE { large_file_call() } else { call() }
    }

    fn apply(plan: Plan, _: &Call) -> Plan {
        plan
    }
}
