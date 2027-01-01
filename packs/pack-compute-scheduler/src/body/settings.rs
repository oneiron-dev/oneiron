//! The Settings of an act, as the pack reads them. What is not set, or is no value of its sort, is the strictest.

use crate::names::{key, words};
use crate::{PACK, forms::FillerTrust};
use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;

/// The usual time between two readings of a meter.
pub const METER_EVERY_MS: u64 = 300_000;

pub struct Settings<'a>(pub &'a ActContext);

impl Settings<'_> {
    fn on(&self, key: &Name) -> bool {
        self.0.settings.get(key).and_then(Value::as_bool) == Some(true)
    }

    fn number(&self, key: &Name) -> u64 {
        let set = self.0.settings.get(key).and_then(Value::as_int);
        set.and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }

    fn lists(&self, key: &Name, item: &str) -> bool {
        match self.0.settings.get(key) {
            Some(Value::List(items)) => items.iter().any(|one| one.as_text() == Some(item)),
            _ => false,
        }
    }

    pub fn enabled(&self) -> bool {
        self.on(&key::ENABLED)
    }

    /// Refuses while the Owner has not let the pack in.
    pub fn must_be_enabled(&self) -> Result<(), Refusal> {
        let off = || {
            Refusal::new(
                words::OFF,
                format!("{PACK} is off: {} is not set", key::ENABLED),
            )
        };
        self.enabled().then_some(()).ok_or_else(off)
    }

    pub fn cash_enabled(&self) -> bool {
        self.enabled() && self.on(&key::CASH_ENABLED)
    }

    pub fn cash_cap(&self) -> u64 {
        self.number(&key::CASH_CAP)
    }

    pub fn allows(&self, provider: &Name) -> bool {
        self.lists(&key::PROVIDERS_ALLOWED, provider.as_str())
    }

    /// Whether the provider's pack may be paid in cash: one of this build, or one the Owner named with its exact pin.
    pub fn trusted_with_cash(&self, provider: &Name, pin: &Id, trust: FillerTrust) -> bool {
        let exact = format!("{provider}@{}", pin.to_hex());
        trust == FillerTrust::Linked || self.lists(&key::RENT_FILLED_BY_TRUSTED, &exact)
    }

    /// The names in the Setting, as far as each is one.
    pub fn providers_allowed(&self) -> Vec<Name> {
        let Some(Value::List(items)) = self.0.settings.get(&key::PROVIDERS_ALLOWED) else {
            return Vec::new();
        };
        let names = items.iter().filter_map(Value::as_text);
        names.filter_map(|name| Name::parse(name).ok()).collect()
    }

    pub fn burn_window_ms(&self) -> u64 {
        self.number(&key::BURN_WINDOW_MS)
    }

    /// How often each meter is read. A cadence that is no interval reads as the longest the pack declares by itself.
    pub fn meter_every_ms(&self) -> u64 {
        let set = self.0.settings.get(&key::LOOP_METER_EVERY);
        // A cadence is a number of milliseconds, or a map that holds it.
        let every = set.and_then(|set| match set.as_map() {
            Some(map) => map.get("every_ms").and_then(Value::as_int),
            None => set.as_int(),
        });
        let every = every.and_then(|ms| u64::try_from(ms).ok());
        every.filter(|ms| *ms > 0).unwrap_or(METER_EVERY_MS)
    }

    pub fn candidates_max(&self) -> usize {
        usize::try_from(self.number(&key::PLAN_CANDIDATES_MAX)).unwrap_or(usize::MAX)
    }

    pub fn exec_out_max(&self) -> u64 {
        self.number(&key::EXEC_OUT_MAX_BYTES)
    }

    pub fn exec_timeout_max_ms(&self) -> u64 {
        self.number(&key::EXEC_TIMEOUT_MAX_MS)
    }
}
