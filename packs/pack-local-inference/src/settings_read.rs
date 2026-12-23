//! The pack's Settings read into the values its rules take (the brief's section 2 keys; each module's numbers were
//! the old code's constants). An act's values come in `cx.settings`; NEEDS[G32]: the organ host hands them to the
//! organ. A key that is missing or of another type reads as today's number (the module's `Default`); a negative
//! number reads as today's number too (none of these counts can be negative).

use crate::dispatch_turns::DispatchCaps;
use crate::engine_preference::PreferenceMargins;
use crate::keys;
use crate::session_planner::{ParkSettings, PlannerSettings};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;

fn int_or(settings: &SettingsInForce, key: &Name, default: u64) -> u64 {
    match settings.get(key) {
        Some(Value::Int(value)) if *value >= 0 => *value as u64,
        _ => default,
    }
}

fn bool_or(settings: &SettingsInForce, key: &Name, default: bool) -> bool {
    match settings.get(key) {
        Some(Value::Bool(value)) => *value,
        _ => default,
    }
}

fn count(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn permille(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// The five `local.dispatch.*` keys.
pub fn dispatch_caps(settings: &SettingsInForce) -> DispatchCaps {
    let today = DispatchCaps::default();
    DispatchCaps {
        live_streak_cap: count(int_or(settings, &keys::DISPATCH_LIVE_STREAK_CAP, today.live_streak_cap as u64)),
        live_batch_cap: count(int_or(settings, &keys::DISPATCH_LIVE_BATCH_CAP, today.live_batch_cap as u64)),
        bulk_batch_cap: count(int_or(settings, &keys::DISPATCH_BULK_BATCH_CAP, today.bulk_batch_cap as u64)),
        live_pending_cap: count(int_or(settings, &keys::DISPATCH_LIVE_PENDING_CAP, today.live_pending_cap as u64)),
        bulk_pending_cap: count(int_or(settings, &keys::DISPATCH_BULK_PENDING_CAP, today.bulk_pending_cap as u64)),
    }
}

/// The two `local.engine.*` margins.
pub fn preference_margins(settings: &SettingsInForce) -> PreferenceMargins {
    let today = PreferenceMargins::default();
    PreferenceMargins {
        p50_gain_permille: permille(int_or(settings, &keys::ENGINE_PREFERRED_P50_GAIN_PERMILLE, today.p50_gain_permille.into())),
        p95_slack_permille: permille(int_or(settings, &keys::ENGINE_PREFERRED_P95_SLACK_PERMILLE, today.p95_slack_permille.into())),
    }
}

/// The park of an idle session.
pub fn park_settings(settings: &SettingsInForce) -> ParkSettings {
    let today = ParkSettings::default();
    ParkSettings {
        idle_after_secs: int_or(settings, &keys::SESSION_PARK_IDLE_AFTER_SECS, today.idle_after_secs),
        snapshot_min_frontier_tokens: int_or(settings, &keys::SESSION_SNAPSHOT_MIN_FRONTIER_TOKENS, today.snapshot_min_frontier_tokens),
    }
}

/// The tail planner: its bindings from the key, its three other numbers today's.
pub fn planner_settings(settings: &SettingsInForce) -> PlannerSettings {
    let today = PlannerSettings::default();
    PlannerSettings { bindings: count(int_or(settings, &keys::SESSION_PLANNER_BINDINGS, today.bindings as u64)), ..today }
}

/// The machine's switches and numbers that are not a module's: whether the organ runs here, whether it stops when
/// idle, whether a non-commercial or unknown licence is taken without the yes, the park's sweep, the fetch's
/// back-off, the embed's forward tokens and the trace's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineSettings {
    pub on: bool,
    pub idle_stop: bool,
    pub warm: Vec<String>,
    pub licences_noncommercial: bool,
    pub park_sweep_every_secs: u64,
    pub fetch_retry_first_secs: u64,
    pub fetch_retry_longest_secs: u64,
    pub embed_forward_tokens: u64,
    pub trace_capacity: u64,
}

/// The machine's settings, today's numbers where a key is missing.
pub fn machine_settings(settings: &SettingsInForce) -> MachineSettings {
    let warm = match settings.get(&keys::WARM) {
        Some(Value::List(items)) => items.iter().filter_map(|item| if let Value::Text(text) = item { Some(text.clone()) } else { None }).collect(),
        _ => vec!["embed".to_string(), "tag".to_string()],
    };
    MachineSettings {
        on: bool_or(settings, &keys::ON, true),
        idle_stop: bool_or(settings, &keys::IDLE_STOP, false),
        warm,
        licences_noncommercial: bool_or(settings, &keys::LICENCES_NONCOMMERCIAL, true),
        park_sweep_every_secs: int_or(settings, &keys::SESSION_PARK_SWEEP_EVERY_SECS, 30),
        fetch_retry_first_secs: int_or(settings, &keys::FETCH_RETRY_FIRST_SECS, 5),
        fetch_retry_longest_secs: int_or(settings, &keys::FETCH_RETRY_LONGEST_SECS, 60),
        embed_forward_tokens: int_or(settings, &keys::EMBED_FORWARD_TOKENS, 512),
        trace_capacity: int_or(settings, &keys::TRACE_CAPACITY, 1024),
    }
}

/// Optional idle unload timeout read from Settings.
/// Default (`local.idle_stop` unset or false): `None`, so loaded models stay alive.
pub fn idle_unload_timeout(settings: &SettingsInForce) -> Option<std::time::Duration> {
    if !bool_or(settings, &keys::IDLE_STOP, false) {
        return None;
    }
    let secs = int_or(
        settings,
        &keys::SESSION_PARK_IDLE_AFTER_SECS,
        ParkSettings::default().idle_after_secs,
    );
    (secs > 0).then(|| std::time::Duration::from_secs(secs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declaration;
    use crate::forms::Licence;
    use crate::weights_licence::{LicenceAnswer, admit_want};
    use proptest::prelude::*;

    /// The values the declaration gives every key by default.
    fn declared_defaults() -> SettingsInForce {
        declaration().keys.into_iter().map(|key| (key.name, key.default)).collect()
    }

    #[test]
    fn the_declared_defaults_are_the_old_codes_numbers_in_every_module() {
        let defaults = declared_defaults();
        assert_eq!(dispatch_caps(&defaults), DispatchCaps::default());
        assert_eq!(preference_margins(&defaults), PreferenceMargins::default());
        assert_eq!(park_settings(&defaults), ParkSettings::default());
        assert_eq!(planner_settings(&defaults), PlannerSettings::default());
        assert_eq!(machine_settings(&defaults), machine_settings(&SettingsInForce::new()), "each key's default is the number read when it is missing");
    }

    /// A person runs any model on their own machine, a research-licensed one too: it asks a yes only where the key is
    /// set to false.
    #[test]
    fn a_noncommercial_licence_asks_no_yes_until_the_key_is_set_to_false() {
        let asks = |settings: &SettingsInForce| {
            let free = machine_settings(settings).licences_noncommercial;
            let licence = Licence {
                id: "cc-by-nc-4.0".into(),
                file: "LICENSE".into(),
            };
            let answer = admit_want("m", Some(&licence.id), &licence, free, false);
            matches!(answer, LicenceAnswer::ShowFirst { .. })
        };
        let mut settings = declared_defaults();
        assert!(!asks(&settings));
        settings.insert(keys::LICENCES_NONCOMMERCIAL, Value::Bool(false));
        assert!(asks(&settings));
    }

    #[test]
    fn every_declared_key_is_read_by_one_reader() {
        // A key no code reads is a promise not kept: each key's change moves one reader's value.
        let defaults = declared_defaults();
        for key in declaration().keys {
            let mut changed = defaults.clone();
            let value = match &key.default {
                Value::Int(n) => Value::Int(n + 7),
                Value::Bool(b) => Value::Bool(!b),
                Value::List(_) => Value::List(vec![Value::Text("generate".into())]),
                other => other.clone(),
            };
            changed.insert(key.name.clone(), value);
            let moved = dispatch_caps(&changed) != dispatch_caps(&defaults)
                || preference_margins(&changed) != preference_margins(&defaults)
                || park_settings(&changed) != park_settings(&defaults)
                || planner_settings(&changed) != planner_settings(&defaults)
                || machine_settings(&changed) != machine_settings(&defaults);
            // `local.update` is stored and read by no code of the pack: no change hook of the season is declared.
            assert!(moved || key.name == keys::UPDATE, "{} is read by no reader", key.name);
        }
    }

    #[test]
    fn idle_unload_timeout_is_none_by_default_and_honors_settings_when_enabled() {
        assert_eq!(idle_unload_timeout(&SettingsInForce::new()), None);
        assert_eq!(idle_unload_timeout(&declared_defaults()), None);
        let mut enabled = declared_defaults();
        enabled.insert(keys::IDLE_STOP, Value::Bool(true));
        assert_eq!(
            idle_unload_timeout(&enabled),
            Some(std::time::Duration::from_secs(300))
        );
        enabled.insert(keys::SESSION_PARK_IDLE_AFTER_SECS, Value::Int(12));
        assert_eq!(
            idle_unload_timeout(&enabled),
            Some(std::time::Duration::from_secs(12))
        );
        enabled.insert(keys::SESSION_PARK_IDLE_AFTER_SECS, Value::Int(0));
        assert_eq!(idle_unload_timeout(&enabled), None);
    }

    proptest! {
        /// A non-negative number set reads back as itself; a negative one reads as today's.
        #[test]
        fn a_number_reads_back_and_a_negative_one_as_todays(value in -1000i64..100_000) {
            let mut settings = SettingsInForce::new();
            settings.insert(keys::DISPATCH_LIVE_STREAK_CAP, Value::Int(value));
            let read = dispatch_caps(&settings).live_streak_cap;
            prop_assert_eq!(read, if value >= 0 { value as usize } else { DispatchCaps::default().live_streak_cap });
        }
    }
}
