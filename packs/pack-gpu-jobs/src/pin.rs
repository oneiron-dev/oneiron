// PORTED FROM crates/oneiron/src/job_workload/pin.rs @ fc850abbb26
//! The pinned workload: its shape is checked before it is hashed and again before a machine takes it; a pin is
//! written once under its digest.
//!
//! Ported from the old `crates/oneiron/src/job_workload/pin.rs`, `job_workload/pin_shape.rs` and the digest key of
//! `job_workload/record.rs` (with the old `request_within` of `job_workload/screen.rs`): values in, values out.

use std::collections::BTreeMap;

use crate::forms::{DeviceClaim, Request, Sharing, WorkloadPin};
use crate::{keys, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ContentHash, SettingsInForce};
use serde::{Deserialize, Serialize};

/// The scope form of a workload that runs as one unit of the Linux host.
pub(crate) const UNIT_SCOPE_FORM: Name = Name::new("linux-scope.form.unit");

/// The spec of such a workload, mirrored by its postcard wire alone: the form is the host's (`UnitSpec` of `host-node`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WireUnitSpec {
    pub entry: String,
    pub pin: ContentHash,
    pub inputs: Vec<(String, ContentHash)>,
    pub tasks: u32,
    pub grace_ms: u64,
}

/// The job's own grace: how long its unit may take to end once it is told to, before it is killed. It is pinned with
/// the workload. `None`: this pack does not read the spec of that scope form.
pub fn grace_ms(pin: &WorkloadPin) -> Option<u64> {
    if pin.scope_form != UNIT_SCOPE_FORM {
        return None;
    }
    let spec: WireUnitSpec = postcard::from_bytes(&pin.spec).ok()?;
    Some(spec.grace_ms)
}

/// The grammar of a name a pin carries. Old: `NAME_GRAMMAR`.
const NAME_GRAMMAR: &str = "a name of 1-64 characters a-z, 0-9, '-', '_' or '.'";

/// The bounds of a pin's shape, each a Setting that starts not set: a pin of any size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinBounds {
    /// `gpu.workload.args_max`.
    pub args_max: usize,
    /// `gpu.workload.arg_bytes_max`.
    pub arg_bytes_max: usize,
    /// `gpu.workload.outputs_max`.
    pub outputs_max: usize,
    /// `gpu.request.device_claims_max`.
    pub device_claims_max: usize,
}

impl PinBounds {
    /// The bounds in force; one that is not set bounds nothing.
    pub fn of_settings(settings: &SettingsInForce) -> PinBounds {
        let read = |key: &Name| {
            let most = settings.get(key).and_then(Value::as_int);
            most.map_or(usize::MAX, |most| {
                usize::try_from(most.max(0)).unwrap_or(usize::MAX)
            })
        };
        PinBounds {
            args_max: read(&keys::WORKLOAD_ARGS_MAX),
            arg_bytes_max: read(&keys::WORKLOAD_ARG_BYTES_MAX),
            outputs_max: read(&keys::WORKLOAD_OUTPUTS_MAX),
            device_claims_max: read(&keys::REQUEST_DEVICE_CLAIMS_MAX),
        }
    }
}

/// Whether `text` follows [`NAME_GRAMMAR`]. Old: `is_name`.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte))
}

/// Whether `path` is a plain relative path: not empty, not absolute, no empty, `.` or `..` part, no backslash
/// and no NUL. Old: `is_relative_path`.
fn is_relative_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && !path.contains('\\') && !path.contains('\0') && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Why `pin` is not a pin, in one phrase; `Ok` when its shape holds: the counts and lengths inside `bounds`, a
/// name's grammar (1 to 64 of a-z, 0-9, `-`, `_`, `.`) for the scope form, an output that is a relative path with
/// no `..`, no output named twice, and the request's own shape. The order of the checks is the old one.
/// Old: `check_pin_shape`, `is_name`, `is_relative_path`.
pub fn check_pin_shape(pin: &WorkloadPin, bounds: &PinBounds) -> Result<(), String> {
    if !is_name(pin.scope_form.as_str()) {
        return Err(format!("scope_form is {NAME_GRAMMAR}"));
    }
    if pin.args.len() > bounds.args_max {
        return Err(format!("args carries at most {} strings", bounds.args_max));
    }
    if pin.args.iter().map(String::len).sum::<usize>() > bounds.arg_bytes_max {
        return Err(format!("args carries at most {} bytes together", bounds.arg_bytes_max));
    }
    if pin.args.iter().any(|arg| arg.contains('\0')) {
        return Err("an argument holds no NUL".into());
    }
    check_request_shape(&pin.request, bounds)?;
    if pin.outputs.len() > bounds.outputs_max {
        return Err(format!("outputs declares at most {}", bounds.outputs_max));
    }
    if pin.outputs.iter().any(|name| !is_relative_path(name)) {
        return Err("an output name is a relative path".into());
    }
    let mut names: Vec<&str> = pin.outputs.iter().map(String::as_str).collect();
    names.sort_unstable();
    if names.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("output names are distinct".into());
    }
    Ok(())
}

/// Why `request` is not a request, in one phrase: at most `device_claims_max` claims, a claim's count above 0,
/// a kind's and a feature's grammar. A request with no claim is a CPU-only run (old pass 34 row G1); a claim of 0
/// devices would take no lease, so it is refused. Old: the request part of `check_pin_shape`.
pub fn check_request_shape(request: &Request, bounds: &PinBounds) -> Result<(), String> {
    if request.devices.len() > bounds.device_claims_max {
        return Err(format!("request.devices carries at most {} claims", bounds.device_claims_max));
    }
    for claim in &request.devices {
        if claim.count == 0 {
            return Err("a device claim's count is at least 1".into());
        }
        if !is_name(claim.kind.as_str()) {
            return Err(format!("a device kind is {NAME_GRAMMAR}"));
        }
        if !claim.features.iter().all(|feature| is_name(feature)) {
            return Err(format!("a device feature is {NAME_GRAMMAR}"));
        }
    }
    Ok(())
}

/// A pin's digest: the id of its stored bytes. The same pin gives the same digest on every machine: the stored
/// form has one encoding, its fields in their declared order. Old: `WorkloadPin::digest`.
pub fn digest(pin: &WorkloadPin) -> Id {
    let bytes = postcard::to_allocvec(pin).expect("a pin is plain data");
    Id::of(purposes::WORKLOAD, &[&bytes])
}

/// True when every part of `request` is within `bound` (an order's request within its workload's): threads,
/// memory, disk, every tool among the bound's, and every claimed device taking its own device of the bound, of
/// the same kind, features and sharing, with at least its memory (0, any device, counts as the most), no device
/// of the bound serving two. Old: `request_within`, `devices_within`, `memory_fits` of `job_workload/screen.rs`.
pub fn request_within(request: &Request, bound: &Request) -> bool {
    request.threads <= bound.threads
        && request.memory_mib <= bound.memory_mib
        && request.disk_mib <= bound.disk_mib
        && request.tools.iter().all(|tool| bound.tools.contains(tool))
        && devices_within(&request.devices, &bound.devices)
}

/// A device class: kind, sharing and the features as a set. Old: `same_device_class`, `feature_set`.
type DeviceClass<'a> = (&'a str, bool, Vec<&'a str>);

fn class_of(claim: &DeviceClaim) -> DeviceClass<'_> {
    let mut features: Vec<&str> = claim.features.iter().map(String::as_str).collect();
    features.sort_unstable();
    features.dedup();
    (claim.kind.as_str(), claim.sharing == Sharing::Shared, features)
}

/// The claims grouped by class, as runs of (memory per device, how many), most memory first; a claim of any
/// device (0) counts as the most. Old: `device_runs`. One pass and a sort: no scan per claim.
fn runs_by_class(claims: &[DeviceClaim]) -> BTreeMap<DeviceClass<'_>, Vec<(u64, u64)>> {
    let mut by_class: BTreeMap<DeviceClass<'_>, Vec<(u64, u64)>> = BTreeMap::new();
    for claim in claims {
        let memory = if claim.memory_mib == 0 { u64::MAX } else { claim.memory_mib };
        by_class.entry(class_of(claim)).or_default().push((memory, u64::from(claim.count)));
    }
    for runs in by_class.values_mut() {
        runs.sort_unstable_by_key(|run| std::cmp::Reverse(run.0));
    }
    by_class
}

fn devices_within(asked: &[DeviceClaim], bound: &[DeviceClaim]) -> bool {
    let bound = runs_by_class(bound);
    runs_by_class(asked).iter().all(|(class, runs)| bound.get(class).is_some_and(|held| memory_fits(runs, held)))
}

/// Whether the asked devices, most memory first, each take the next bound device, most memory first, with at
/// least as much memory: a matching of each asked device to its own bound one exists exactly then.
/// Old: `memory_fits`.
fn memory_fits(asked: &[(u64, u64)], bound: &[(u64, u64)]) -> bool {
    let mut bound = bound.iter().copied();
    let mut held: Option<(u64, u64)> = None;
    for &(needed, mut count) in asked {
        while count > 0 {
            let (memory, left) = match held.take() {
                Some(run) if run.1 > 0 => run,
                _ => match bound.next() {
                    Some(run) => run,
                    None => return false,
                },
            };
            if memory < needed {
                return false;
            }
            let taken = left.min(count);
            count -= taken;
            held = Some((memory, left - taken));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::NETWORK_NONE;

    /// The bounds an Owner set, each read from its Setting.
    fn bounds() -> PinBounds {
        let set = [
            (keys::WORKLOAD_ARGS_MAX, Value::Int(64)),
            (keys::WORKLOAD_ARG_BYTES_MAX, Value::Int(4096)),
            (keys::WORKLOAD_OUTPUTS_MAX, Value::Int(32)),
            (keys::REQUEST_DEVICE_CLAIMS_MAX, Value::Int(8)),
        ];
        PinBounds::of_settings(&SettingsInForce::from_iter(set))
    }

    fn claim(kind: &'static str, count: u32, memory_mib: u64) -> DeviceClaim {
        DeviceClaim { kind: Name::new(kind), count, memory_mib, features: Vec::new(), sharing: Sharing::Exclusive }
    }

    fn pin() -> WorkloadPin {
        WorkloadPin {
            spec: b"spec".to_vec(),
            scope_form: Name::new("host"),
            args: vec!["--steps".into(), "10".into()],
            request: Request { threads: 4, memory_mib: 1024, disk_mib: 10, devices: vec![claim("gpu", 1, 0)], ..Request::default() },
            network: NETWORK_NONE,
            require: Vec::new(),
            outputs: vec!["out/model.bin".into(), "log.txt".into()],
            retry_safe: true,
            resumable: false,
        }
    }

    /// Nobody set a bound: a pin past every one of the old numbers is a pin.
    #[test]
    fn a_pin_has_no_bound_until_one_is_set() {
        let declared = crate::declaration().keys.into_iter();
        let unset = SettingsInForce::from_iter(declared.map(|key| (key.name, key.default)));
        let mut large = pin();
        large.args = vec!["x".repeat(100); 100];
        large.outputs = (0..100).map(|n| format!("out/{n}")).collect();
        large.request.devices = vec![claim("gpu", 1, 0); 100];
        assert_eq!(
            check_pin_shape(&large, &PinBounds::of_settings(&unset)),
            Ok(())
        );
    }

    /// Door 2's refusals: each bound and each grammar, by the old phrase.
    #[test]
    fn a_pin_out_of_shape_is_refused_by_its_first_broken_rule() {
        assert_eq!(check_pin_shape(&pin(), &bounds()), Ok(()));
        let refused = |change: fn(&mut WorkloadPin)| {
            let mut pin = pin();
            change(&mut pin);
            check_pin_shape(&pin, &bounds()).unwrap_err()
        };
        assert!(refused(|pin| pin.args = vec![String::new(); 65]).contains("at most 64 strings"));
        assert!(refused(|pin| pin.args = vec!["x".repeat(4097)]).contains("4096 bytes"));
        assert!(refused(|pin| pin.args = vec!["a\0b".into()]).contains("NUL"));
        assert!(refused(|pin| pin.request.devices = vec![claim("gpu", 1, 0); 9]).contains("at most 8 claims"));
        assert!(refused(|pin| pin.request.devices = vec![claim("gpu", 0, 0)]).contains("at least 1"));
        assert!(refused(|pin| pin.request.devices[0].features = vec!["Big".into()]).contains("feature"));
        assert!(refused(|pin| pin.outputs = vec!["o".into(); 33]).contains("at most 32"));
        for bad in ["", "/abs", "a/../b", "./a", "a//b", "a\\b", "a\0"] {
            let mut pin = pin();
            pin.outputs = vec![bad.into()];
            assert!(check_pin_shape(&pin, &bounds()).unwrap_err().contains("relative path"), "{bad:?}");
        }
        assert!(refused(|pin| pin.outputs = vec!["a".into(), "b".into(), "a".into()]).contains("distinct"));
    }

    /// The old `memory_fits`: each asked device takes its own bound device, of the same class, with at least its
    /// memory; a device of any memory (0) counts as the most; no bound device serves two.
    #[test]
    fn a_request_is_within_its_workload_when_each_device_takes_its_own() {
        let bound = Request { threads: 8, memory_mib: 4096, disk_mib: 100, devices: vec![claim("gpu", 1, 80_000), claim("gpu", 1, 24_000)], ..Request::default() };
        let asked = |devices| Request { threads: 8, memory_mib: 4096, disk_mib: 100, devices, ..Request::default() };
        assert!(request_within(&asked(vec![claim("gpu", 2, 24_000)]), &bound));
        assert!(request_within(&asked(vec![claim("gpu", 1, 80_000), claim("gpu", 1, 1)]), &bound));
        assert!(!request_within(&asked(vec![claim("gpu", 2, 80_000)]), &bound), "one bound device serves one");
        assert!(!request_within(&asked(vec![claim("gpu", 3, 1)]), &bound));
        assert!(!request_within(&asked(vec![claim("gpu", 1, 0)]), &bound), "any memory counts as the most");
        assert!(!request_within(&asked(vec![claim("npu", 1, 1)]), &bound), "another kind");
        let mut shared = claim("gpu", 1, 1);
        shared.sharing = Sharing::Shared;
        assert!(!request_within(&asked(vec![shared]), &bound), "another sharing is another class");
        assert!(!request_within(&Request { threads: 9, ..asked(Vec::new()) }, &bound));
        assert!(!request_within(&Request { memory_mib: 4097, ..asked(Vec::new()) }, &bound));
        assert!(!request_within(&Request { disk_mib: 101, ..asked(Vec::new()) }, &bound));
        let tool = crate::forms::Tool { name: "cc".into(), version: String::new() };
        assert!(!request_within(&Request { tools: vec![tool], ..asked(Vec::new()) }, &bound), "a tool the workload does not name");
    }
}
