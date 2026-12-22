// PORTED FROM crates/oneiron/src/work_order/fit.rs @ fc850abbb26
//! Whether an order can run on a machine now, from the facts the machine offered, or every reason it cannot.
//! The placing side computes it to place and to explain; the serving machine computes it again from its own facts
//! before a launch, and the serving machine's answer is the one that counts. A stale fact costs an attempt of
//! zero seconds, never a wrong start. A fact a machine does not offer limits nothing.
//!
//! Ported from the old `crates/oneiron/src/work_order/fit.rs`: values in, values out.
use crate::forms::{Blocker, NETWORK_NONE, OfferRow, OrderRow, Request, RunningHere, Tool, WorkloadPin};
use std::collections::BTreeSet;
use crate::fleet::disk;
use crate::{blocker, device, keys, scope_bounds, words};
use core_pack_api::base::register::Name;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// Every reason `order` cannot run on `machine` now, as its `offer` stands; empty when it fits. The reasons of the
/// order itself (a retry's time, an open or unconfirmed attempt, the order it comes after, a cap) are the loop's.
/// In the old order: the machine's standing and switches first (not ready, execution not `on`, paused, draining,
/// a network the machine does not allow, resumable only, the role), then what it cannot do (the scope form, a
/// bound, a tool, a warm input that is no cache, a limit that excludes it), then devices, then room.
/// Old: `fit`, `fit_devices`, `fit_room` of `work_order/fit.rs`.
pub fn fit(order: &OrderRow, pin: &WorkloadPin, machine: Id, offer: &OfferRow, now: Moment) -> Vec<Blocker> {
    let facts = &offer.facts;
    let on = |word: Name| blocker::because(word, Some(machine));
    let mut blocked = Vec::new();
    // The machine's standing and switches.
    if !facts.ready {
        blocked.push(on(words::MACHINE_NOT_READY));
    }
    match offer.execution.as_str() {
        EXECUTION_ON => {}
        EXECUTION_DRAINING => blocked.push(Blocker { key: Some(keys::MACHINE_EXECUTION), ..on(words::MACHINE_DRAINING) }),
        // `off`, `paused`, or a value this pack does not know: no work starts there.
        _ => blocked.push(on(words::EXECUTION_OFF)),
    }
    // A drain that began before the recorded clear moment is cleared (#10490); the whole-second rule is the scope's.
    if facts.drained_since.is_some_and(|since| !offer.drain_cleared_at.is_some_and(|cleared| since < cleared)) {
        blocked.push(on(words::MACHINE_DRAINING));
    }
    // The network opens only when the workload and the machine's own row both allow its mode (#10667).
    if pin.network != NETWORK_NONE && !offer.network.contains(&pin.network) {
        blocked.push(on(words::NETWORK_CLOSED));
    }
    if offer.accepts.as_str() == ACCEPTS_RESUMABLE_ONLY && !pin.resumable {
        blocked.push(on(words::RESUMABLE_ONLY));
    }
    // What the machine cannot do.
    if !facts.scopes.contains(&pin.scope_form) || !scope_bounds::meets_minimum_contract(&facts.bounds) {
        blocked.push(on(words::NO_SCOPE));
    }
    if !scope_bounds::missing(&facts.bounds, &scope_bounds::required_of(pin)).is_empty() {
        blocked.push(on(words::BOUND_MISSING));
    }
    // Sets, so a long list on either side costs a lookup each, never a scan of the other list.
    let tools: BTreeSet<(&str, &str)> = facts.tools.iter().map(|tool| (tool.name.as_str(), tool.version.as_str())).collect();
    let has_tool = |tool: &Tool| match tool.version.as_str() {
        "" => tools.range((tool.name.as_str(), "")..).next().is_some_and(|(name, _)| *name == tool.name),
        version => tools.contains(&(tool.name.as_str(), version)),
    };
    if !order.request.tools.iter().all(has_tool) {
        blocked.push(on(words::NO_TOOL));
    }
    // A warm input that is no cache and is absent: no launch at zero seconds (#10498); an absent cache blocks nothing.
    let warm: BTreeSet<&str> = facts.warm.iter().map(String::as_str).collect();
    if order.wishes.warm.iter().any(|input| !input.is_cache && !warm.contains(input.name.as_str())) {
        blocked.push(on(words::WARM_INPUT_ABSENT));
    }
    if !order.limits.machines.is_empty() && !order.limits.machines.contains(&machine) {
        blocked.push(on(words::NOT_THIS_MACHINE));
    }
    fit_devices(order, machine, offer, &mut blocked);
    // The scalar is the scratch's. It says nothing for or against a disk the pin names: `fleet::disk` judges that.
    let by_scalar = disk::named(&pin.require).is_empty();
    fit_room(&order.request, by_scalar, machine, offer, now, &mut blocked);
    blocked
}

/// Whether the stamp `since` (an offer's `seen_at`, a placement's `at`) lies more than `window_ms` before `now`:
/// the machine that wrote the offer went away, or no machine took the placement in its start window. Both sides
/// read the same stamp of the same row against the moment of their own act, so the same rows give the same state.
/// Old: `jobs.status.stale_after_steps` (two job steps) and `DispatchClose::StartWindowPassed`.
pub fn window_passed(since: Moment, now: Moment, window_ms: u64) -> bool {
    now.0.saturating_sub(since.0) > window_ms
}

/// The window `gpu.offer.stale_after_ms` stands for under a serving loop of `cadence_ms`: a value under two
/// cadences is read as two cadences. A machine writes its offer once a cadence, so a shorter window would read
/// every machine as gone and take every placement back. Old: `jobs.status.stale_after_steps` counted steps, and
/// meant two.
pub fn window_of(value_ms: u64, cadence_ms: u64) -> u64 {
    value_ms.max(cadence_ms.saturating_mul(2))
}

/// The value of `gpu.machine.execution` under which a machine serves.
pub const EXECUTION_ON: &str = "on";
/// The value of `gpu.machine.execution` while a machine finishes what runs and takes nothing new.
pub const EXECUTION_DRAINING: &str = "draining";
/// The value of `gpu.machine.accepts` under which a machine takes only resumable work.
pub const ACCEPTS_RESUMABLE_ONLY: &str = "resumable_only";

/// The earliest cutoff of the attempts that run on the machine: when held room first frees. Old: `Room::frees_at_ms`.
fn frees_at(offer: &OfferRow) -> Option<Moment> {
    offer.facts.running.iter().filter_map(|running| running.cutoff_at).min()
}

/// A request for the whole machine waits while anything runs there, until the last cutoff (none known: no moment);
/// then the device claims by the one placement rule. Old: `fit_devices`.
fn fit_devices(order: &OrderRow, machine: Id, offer: &OfferRow, blocked: &mut Vec<Blocker>) {
    let running = &offer.facts.running;
    if order.request.whole_machine && !running.is_empty() {
        let last = running.iter().map(|attempt| attempt.cutoff_at).collect::<Option<Vec<_>>>().and_then(|cutoffs| cutoffs.into_iter().max());
        blocked.push(Blocker { clears_at: last, ..blocker::because(words::THREADS_BUSY, Some(machine)) });
    }
    if let Err(reasons) = device::place_devices(&order.request, &offer.facts.devices, &order.limits.devices) {
        blocked.extend(reasons.into_iter().map(|reason| Blocker { machine: Some(machine), ..reason }));
    }
}

/// Threads, memory, disk, then what the Owner keeps free, which counts only when nothing else blocks. A total of 0
/// is a measure the machine does not offer, and limits nothing. Old: `fit_room`.
fn fit_room(
    request: &Request,
    by_scalar: bool,
    machine: Id,
    offer: &OfferRow,
    now: Moment,
    blocked: &mut Vec<Blocker>,
) {
    let facts = &offer.facts;
    let on = |word: Name| blocker::because(word, Some(machine));
    let busy = |word: Name| Blocker { clears_at: frees_at(offer).filter(|at| *at > now), ..on(word) };
    let measured = |total: u64| total > 0;
    if measured(u64::from(facts.threads_total)) && facts.threads_total < request.threads {
        blocked.push(on(words::ABOVE_CEILING));
    } else if measured(u64::from(facts.threads_total)) && facts.threads_free < request.threads {
        blocked.push(busy(words::THREADS_BUSY));
    }
    if measured(facts.memory_total_mib) && facts.memory_total_mib < request.memory_mib {
        blocked.push(on(words::ABOVE_CEILING));
    } else if measured(facts.memory_total_mib) && facts.memory_free_mib < request.memory_mib {
        blocked.push(busy(words::MEMORY_BUSY));
    }
    if by_scalar && facts.disk_free_mib < request.disk_mib {
        blocked.push(on(words::DISK_SHORT));
    }
    let keep = offer.keep_free;
    let short = |free: u64, need: u64, kept: u64| kept > 0 && free.saturating_sub(need) < kept;
    if blocked.is_empty() && (short(u64::from(facts.threads_free), u64::from(request.threads), u64::from(keep.threads)) || short(facts.memory_free_mib, request.memory_mib, keep.memory_mib)) {
        blocked.push(on(words::KEEP_FREE));
    }
}

/// The devices of `offer` that `request` would take among `allowed` (empty: any), by the one placement rule;
/// `None` when they cannot be placed now. A request with no device claim takes none (`Some(empty)`).
/// Old: `MachineFacts::devices_for`.
pub fn devices_for(request: &Request, offer: &OfferRow, allowed: &[String]) -> Option<Vec<String>> {
    device::place_devices(request, &offer.facts.devices, allowed).ok()
}

/// `offer` after `request` was placed there on `devices` under `key` until `until`: the room and the devices a
/// later order of the same pass no longer finds free. Old: `MachineFacts::hold`.
pub fn hold(offer: &mut OfferRow, request: &Request, devices: &[String], key: Id, until: Option<Moment>) {
    let facts = &mut offer.facts;
    if request.whole_machine {
        facts.threads_free = 0;
        facts.memory_free_mib = 0;
    } else {
        facts.threads_free = facts.threads_free.saturating_sub(request.threads);
        facts.memory_free_mib = facts.memory_free_mib.saturating_sub(request.memory_mib);
    }
    facts.disk_free_mib = facts.disk_free_mib.saturating_sub(request.disk_mib);
    let taken: BTreeSet<&String> = devices.iter().collect();
    for device in facts.devices.iter_mut().filter(|device| request.whole_machine || taken.contains(&device.id)) {
        device.held_by = Some(key);
        device.busy_until = until;
    }
    facts.running.push(RunningHere { key, cutoff_at: until });
}

/// The room left on the machine after `request`, in tenths of its whole; `None` when the machine offers no
/// measure. Old: `MachineFacts::headroom_after_tenths`.
pub fn headroom_after_tenths(offer: &OfferRow, request: &Request) -> Option<u64> {
    let facts = &offer.facts;
    let share = |total: u64, free: u64, need: u64| (total > 0).then(|| free.saturating_sub(need).saturating_mul(10) / total);
    let threads = share(u64::from(facts.threads_total), u64::from(facts.threads_free), u64::from(request.threads));
    let memory = share(facts.memory_total_mib, facts.memory_free_mib, request.memory_mib);
    match (threads, memory) {
        (Some(threads), Some(memory)) => Some(threads.min(memory)),
        (one, None) | (None, one) => one,
    }
}

/// The rows the tests of the pure modules build on: one order, one pin and one machine's offer, plain.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::forms::*;
    use crate::purposes;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;

    pub fn id(text: &str) -> Id {
        Id::of(purposes::ATTEMPT_KEY, &[text.as_bytes()])
    }
    pub fn pin() -> WorkloadPin {
        WorkloadPin { spec: Vec::new(), scope_form: Name::new("a.scope"), args: Vec::new(), request: Request::default(), network: NETWORK_NONE, require: Vec::new(), outputs: Vec::new(), retry_safe: true, resumable: false }
    }
    pub fn order(request: Request) -> OrderRow {
        OrderRow { workload: id("workload"), request, cutoff_ms: Some(60_000), limits: Limits::default(), wishes: Wishes::default(), class: OrderClass::Normal, wait: Wait::Open, retry_on: Vec::new(), rent_from: None, after: None, output_to: None, network: NETWORK_NONE, placed_at: Moment(0) }
    }
    pub fn gpu(id: &str, memory_mib: u64) -> DeviceFacts {
        DeviceFacts { id: id.into(), kind: Name::new("gpu"), memory_mib, features: Vec::new(), held_by: None, busy_until: None }
    }
    pub fn offer(machine: Id, devices: Vec<DeviceFacts>) -> OfferRow {
        let bounds = ["gpu.require.tree_kill", "gpu.require.cutoff_without_engine", "gpu.require.emptiness", "gpu.require.file_wall", "gpu.require.own_account", "gpu.require.closed_network"];
        let facts = ScopeFacts { machine, scopes: vec![Name::new("a.scope")], bounds: bounds.iter().map(|b| Name::new(b)).collect(), tools: Vec::new(), warm: Vec::new(), devices, threads_total: 32, threads_free: 32, memory_total_mib: 65_536, memory_free_mib: 65_536, disk_free_mib: 100_000, running: Vec::new(), ended: Vec::new(), ready: true, drained_since: None };
        OfferRow { facts, execution: Name::new("on"), network: Vec::new(), roles: Vec::new(), accepts: Name::new("any"), keep_free: KeepFree::default(), drain_cleared_at: None, rented: None, seen_at: Moment(0) }
    }
    pub fn gpu_claim(count: u32) -> DeviceClaim {
        DeviceClaim { kind: Name::new("gpu"), count, memory_mib: 0, features: Vec::new(), sharing: Sharing::Exclusive }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::forms::{RunningHere, WarmInput};

    /// `gpu.offer.stale_after_ms` under two cadences of the serving loop is read as two cadences: at 0 every offer
    /// would be a gone machine's. Above two cadences the value stands; there is no other floor.
    #[test]
    fn a_window_under_two_cadences_of_the_serving_loop_is_read_as_two_cadences() {
        assert_eq!((window_of(0, 30_000), window_of(59_999, 30_000), window_of(60_001, 30_000)), (60_000, 60_000, 60_001));
        assert_eq!(window_of(1, u64::MAX), u64::MAX, "the floor saturates");
    }

    fn words_of(blocked: &[Blocker]) -> Vec<&str> {
        blocked.iter().map(|b| b.word.as_str()).collect()
    }
    fn threads(threads: u32) -> Request {
        Request { threads, memory_mib: 1_024, ..Request::default() }
    }

    /// The machine's standing first, then what it cannot do, then devices, then room; every reason, each about the
    /// machine.
    #[test]
    fn every_reason_comes_in_the_old_order_and_names_the_machine() {
        let m = id("m");
        let mut offer = offer(m, Vec::new());
        offer.facts.ready = false;
        offer.execution = Name::new("off");
        offer.facts.scopes.clear();
        let order = order(Request { threads: 64, devices: vec![gpu_claim(1)], ..Request::default() });
        let blocked = fit(&order, &pin(), m, &offer, Moment(0));
        assert_eq!(words_of(&blocked), ["gpu.machine_not_ready", "gpu.execution_off", "gpu.no_scope", "gpu.no_device", "gpu.above_ceiling"]);
        assert!(blocked.iter().all(|b| b.machine == Some(m)));
        assert_eq!(blocked[1].key, Some(keys::MACHINE_EXECUTION), "a check that refuses names the key that lets it through");
    }

    /// A drain that began before the recorded clear moment is cleared (#10490); one after it still drains.
    #[test]
    fn a_drain_cleared_after_it_began_blocks_nothing() {
        let m = id("m");
        let mut offer = offer(m, Vec::new());
        offer.facts.drained_since = Some(Moment(10));
        offer.drain_cleared_at = Some(Moment(11));
        assert!(fit(&order(threads(1)), &pin(), m, &offer, Moment(20)).is_empty());
        offer.drain_cleared_at = Some(Moment(10));
        assert_eq!(words_of(&fit(&order(threads(1)), &pin(), m, &offer, Moment(20))), ["gpu.machine_draining"]);
    }

    /// The network opens only when the workload and the machine's own row both allow its mode (#10667).
    #[test]
    fn a_network_opens_only_where_the_machine_allows_it() {
        let m = id("m");
        let mut offer = offer(m, Vec::new());
        let open = WorkloadPin { network: Name::new("egress"), ..pin() };
        assert_eq!(words_of(&fit(&order(threads(1)), &open, m, &offer, Moment(0))), ["gpu.network_closed"]);
        offer.network = vec![Name::new("egress")];
        assert!(fit(&order(threads(1)), &open, m, &offer, Moment(0)).is_empty());
    }

    /// A warm input that is no cache and is absent blocks (#10498); an absent cache blocks nothing.
    #[test]
    fn an_absent_warm_input_blocks_only_when_it_is_no_cache() {
        let m = id("m");
        let mut order = order(threads(1));
        order.wishes.warm = vec![WarmInput { name: "weights".into(), is_cache: true }];
        assert!(fit(&order, &pin(), m, &offer(m, Vec::new()), Moment(0)).is_empty());
        order.wishes.warm[0].is_cache = false;
        assert_eq!(words_of(&fit(&order, &pin(), m, &offer(m, Vec::new()), Moment(0))), ["gpu.warm_input_absent"]);
    }

    /// A request for the whole machine waits while anything runs there, until the last cutoff (#10665); holding it
    /// leaves no room for the next order of the pass.
    #[test]
    fn a_whole_machine_waits_for_everything_and_then_holds_everything() {
        let m = id("m");
        let mut offer = offer(m, vec![gpu("a", 16)]);
        let whole = Request { whole_machine: true, ..threads(1) };
        offer.facts.running = vec![RunningHere { key: id("k1"), cutoff_at: Some(Moment(50)) }, RunningHere { key: id("k2"), cutoff_at: Some(Moment(90)) }];
        let blocked = fit(&order(whole.clone()), &pin(), m, &offer, Moment(0));
        assert_eq!((words_of(&blocked), blocked[0].clears_at), (vec!["gpu.threads_busy"], Some(Moment(90))));
        offer.facts.running.clear();
        assert!(fit(&order(whole.clone()), &pin(), m, &offer, Moment(0)).is_empty());
        hold(&mut offer, &whole, &[], id("k3"), Some(Moment(100)));
        assert_eq!(words_of(&fit(&order(Request { devices: vec![gpu_claim(1)], ..threads(1) }), &pin(), m, &offer, Moment(0))), ["gpu.device_busy", "gpu.threads_busy", "gpu.memory_busy"]);
    }

    /// What the Owner keeps free counts only when nothing else blocks; a total the machine does not offer limits
    /// nothing.
    #[test]
    fn keep_free_counts_only_alone_and_an_unoffered_total_limits_nothing() {
        let m = id("m");
        let mut offer = offer(m, Vec::new());
        offer.keep_free.threads = 8;
        assert_eq!(words_of(&fit(&order(threads(30)), &pin(), m, &offer, Moment(0))), ["gpu.keep_free"]);
        assert_eq!(words_of(&fit(&order(threads(33)), &pin(), m, &offer, Moment(0))), ["gpu.above_ceiling"]);
        offer.facts.threads_total = 0;
        offer.facts.memory_total_mib = 0;
        offer.keep_free.threads = 0;
        assert!(fit(&order(threads(1_000)), &pin(), m, &offer, Moment(0)).is_empty());
        assert_eq!(headroom_after_tenths(&offer, &threads(1)), None);
    }

    /// The headroom is the tighter of threads and memory, in whole tenths.
    #[test]
    fn the_headroom_is_the_tighter_share_in_whole_tenths() {
        let offer = offer(id("m"), Vec::new());
        assert_eq!(headroom_after_tenths(&offer, &Request { threads: 16, memory_mib: 8_192, ..Request::default() }), Some(5));
    }
}
