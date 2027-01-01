//! Replaceable inputs for `theme.resolve`. Registration supplies data, not code
//! to run in a renderer. Nothing here reads a clock, a network or a location.
use crate::forms::ViewerOverride;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub type ThemeDelta = serde_json::Map<String, Value>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThemeSignal {
    Milestone(String),
    Weather,
    Mood,
    Agent(String),
}

#[derive(Clone, Debug)]
pub struct ThemeRule {
    pub input: ThemeSignal,
    pub equals: String,
    pub overlay: String,
}

#[derive(Clone, Debug)]
pub struct CalendarEntry {
    pub locale: String,
    pub hemisphere: String,
    /// Recurring Gregorian month (1..=12), UTC.
    pub month: u8,
    pub overlay: String,
}

#[derive(Clone, Debug)]
pub struct ThemeProvider {
    pub overlays: BTreeMap<String, ThemeDelta>,
    pub calendar: Vec<CalendarEntry>,
    /// First matching rule wins. Only keys explicitly named here are read.
    pub rules: Vec<ThemeRule>,
    pub signals: BTreeMap<ThemeSignal, String>,
    /// Trusted viewer preferences keyed by the proved viewer, then Being.
    pub viewers: BTreeMap<Id, BTreeMap<String, ViewerOverride>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Off,
    Pin(String),
    Signal(ThemeSignal, String),
    Calendar(String),
    /// An unbound pin never silently starts following the calendar.
    Unpinned,
    /// No matching rule or calendar entry. Keep the worn layers.
    Worn,
}

impl ThemeChoice {
    pub fn overlay(&self) -> Option<&str> {
        match self {
            Self::Pin(id) | Self::Signal(_, id) | Self::Calendar(id) => Some(id),
            _ => None,
        }
    }
}

impl ThemeProvider {
    pub(super) fn choose(
        &self,
        mode: &str,
        pin: &str,
        at: Moment,
        locale: &str,
        hemisphere: &str,
    ) -> ThemeChoice {
        match mode {
            "off" => return ThemeChoice::Off,
            "pin" if self.overlays.contains_key(pin) && !pin.is_empty() => {
                return ThemeChoice::Pin(pin.into());
            }
            "pin" => return ThemeChoice::Unpinned,
            _ => {}
        }
        for rule in &self.rules {
            if self.signals.get(&rule.input) == Some(&rule.equals)
                && self.overlays.contains_key(&rule.overlay)
            {
                return ThemeChoice::Signal(rule.input.clone(), rule.overlay.clone());
            }
        }
        // Missing signals fall back to the editable calendar, then to no delta.
        let month = utc_month(at);
        self.calendar
            .iter()
            .rev()
            .find(|day| {
                day.locale == locale
                    && day.hemisphere == hemisphere
                    && day.month == month
                    && self.overlays.contains_key(&day.overlay)
            })
            .map_or(ThemeChoice::Worn, |day| {
                ThemeChoice::Calendar(day.overlay.clone())
            })
    }
}

// Count from March 1 of year 0 in 400-year Gregorian eras. Putting February
// last means the leap day cannot move any earlier month's start.
pub(super) fn utc_month(at: Moment) -> u8 {
    let day = (at.0 / 86_400_000 + 719_468) % 146_097;
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let ordinal = day - (365 * year + year / 4 - year / 100);
    (((5 * ordinal + 2) / 153 + 2) % 12 + 1) as u8
}

static HOUSE: LazyLock<ThemeDelta> = LazyLock::new(|| {
    json!({
        "look": {
            "variant":"Day", "mood":"calm", "texture":"tea-paper",
            "surface":"#FFF9EE", "text":"#211B18", "focus":"#004C78",
            "selection":"#BDDDF0", "accent":"#865530",
            "series":{
                "categorical":["#005982","#90350B","#00644A"],
                "sequential":["#BCDDEC","#4485A4","#003450"],
                "diverging":["#933600","#EEEAE0","#00577F"],
                "markers":["circle","square","triangle"]
            },
            "typography":"serif", "spacing":8, "radii":6, "curves":"ease-out",
            "ornaments":{"divider":"leaf"}
        },
        "components":{
            "component_pack":"base", "chart":"precision-studio", "card":"paper",
            "divider":"hairline", "empty_state":"plain"
        }
    })
    .as_object()
    .expect("house")
    .clone()
});

pub(super) fn house() -> &'static ThemeDelta {
    &HOUSE
}

fn hourlight(variant: &str, surface: &str, night: bool) -> Value {
    let mut delta = json!({
        "look":{
            "variant":variant, "texture":"shikishi", "mood":"warm", "surface":surface,
            "text":"#211B18","focus":"#004C78","selection":"#BDDDF0",
            "series":{"categorical":["#005982","#90350B","#00644A"]},
            "accent":"#C97B84", "ornaments":{"thread":"gold"}
        },
        "components":{"chart":"watercolour-wash"},
        "style":{"medium":"watercolor"},
        "avatars":{
            "paper":[{"cast":"synthetic-a","voice":"synthetic-1","variant":variant,
                "animations":["sway"],"accessories":["gold-thread"]}],
            "light":[{"cast":"synthetic-b","voice":"synthetic-2","variant":variant}]
        }
    });
    if night {
        let look = &mut delta["look"];
        look["text"] = json!("#FFF8E8");
        look["focus"] = json!("#FFCE67");
        look["selection"] = json!("#53403D");
        look["series"] = json!({"categorical":["#97D8FF","#FFB794","#83EAC6"]});
    }
    delta
}

impl Default for ThemeProvider {
    fn default() -> Self {
        let mut overlays = BTreeMap::from([("Tea Paper".to_owned(), house().clone())]);
        let mut add = |id: &str, value: Value| {
            let Value::Object(delta) = value else {
                unreachable!()
            };
            overlays.insert(id.to_owned(), delta);
        };
        add(
            "Lamplight",
            json!({
                "look":{"variant":"Lamplight","surface":"#F9E9CF",
                    "text":"#211B18","focus":"#004C78","selection":"#BDDDF0","accent":"#9E4F22",
                    "series":{"categorical":["#005982","#90350B","#00644A"]}},
                "components":{"chart":"precision-studio"}
            }),
        );
        add(
            "Safelight",
            json!({
                "look":{"variant":"Darkroom","mood":"still","surface":"#1C1012",
                    "text":"#FFF0DF","focus":"#FF9980","selection":"#56242D","accent":"#FF765D",
                    "series":{"categorical":["#97D8FF","#FFB794","#83EAC6"]}},
                "components":{"chart":"precision-studio"}
            }),
        );
        add("Hourlight", hourlight("Noon", "#FFF8DF", false));
        add("Hourlight-dawn", hourlight("Dawn", "#FFEAE1", false));
        add("Hourlight-noon", hourlight("Noon", "#FFF8DF", false));
        add("Hourlight-dusk", hourlight("Dusk", "#F7DFEA", false));
        add("Hourlight-night", hourlight("Hearthlight", "#211821", true));
        add(
            "Sakura",
            json!({
                "look":{"variant":"Sakura","surface":"#FFF3F6","text":"#301D27",
                    "selection":"#F2C8D2","focus":"#702148","accent":"#AC4261",
                    "series":{"categorical":["#005982","#90350B","#00644A"]},
                    "ornaments":{"blossom":"petal"}},
                "components":{"chart":"precision-studio"}
            }),
        );
        let calendar = [("north", 4), ("south", 10)].map(|(side, month)| CalendarEntry {
            locale: "en-US".into(),
            hemisphere: side.into(),
            month,
            overlay: "Sakura".into(),
        });
        Self {
            overlays,
            calendar: calendar.into(),
            rules: Vec::new(),
            signals: BTreeMap::new(),
            viewers: BTreeMap::new(),
        }
    }
}
