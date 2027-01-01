//! Source-side resolution of `lens.theme.worn`. The host supplies a provider,
//! the Gate supplies Settings and the private-render Grant, never a surface.
use super::{
    ThemeChoice, ThemeDelta, ThemeProvider,
    theme_provider::{house, utc_month},
};
use crate::forms::{AvatarCastRef, ThemeProjection, ThemeV1, ThemeWornLayers, ViewerOverride};
use crate::{Error, Result, keys};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{ActContext, CoreCalls, SettingsInForce};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeLayer {
    Seed,
    Vault,
    World,
    Project,
    Person,
    Variation,
    Overlay(String),
    DeviceAccessibility,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeOrigin {
    pub layer: ThemeLayer,
    pub cleared: bool,
}

/// Source evidence is not serializable. In particular a milestone's name,
/// calendar locale and the raw Setting never travel to a renderer.
#[derive(Debug)]
pub struct ResolvedTheme {
    pub choice: ThemeChoice,
    pub origins: BTreeMap<String, ThemeOrigin>,
    pub public: ThemeProjection,
    pub(crate) private: Option<PrivateTheme>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PrivateTheme {
    pub style: BTreeMap<String, String>,
    pub avatars: BTreeMap<String, Vec<AvatarCastRef>>,
    pub nicknames: BTreeMap<String, String>,
}

impl PrivateTheme {
    fn resolve(
        mut theme: ThemeV1,
        overrides: Option<&BTreeMap<String, ViewerOverride>>,
        frozen: bool,
    ) -> Self {
        let mut nicknames = BTreeMap::new();
        for (being, preferences) in overrides.into_iter().flatten() {
            if let Some(name) = &preferences.nickname {
                nicknames.insert(being.clone(), name.clone());
            }
            if let Some(avatar) = &preferences.avatar {
                theme.avatars.insert(being.clone(), vec![avatar.clone()]);
            }
        }
        if frozen {
            for avatar in theme.avatars.values_mut().flatten() {
                avatar.animations.clear();
            }
        }
        Self {
            style: theme.style,
            avatars: theme.avatars,
            nicknames,
        }
    }
}

struct Cascade {
    value: Value,
    origins: Option<BTreeMap<String, ThemeOrigin>>,
    private: bool,
}

impl Cascade {
    fn new(private: bool, track_origins: bool) -> Self {
        Self {
            value: Value::Object(ThemeDelta::new()),
            origins: track_origins.then(BTreeMap::new),
            private,
        }
    }

    fn apply(&mut self, layer: ThemeLayer, delta: &ThemeDelta) {
        let object = self.value.as_object_mut().expect("object root");
        for slot in ["look", "components", "style", "styleDelta", "avatars"] {
            if !self.private && !matches!(slot, "look" | "components") {
                continue;
            }
            if let Some(fields) = delta.get(slot) {
                // Painting words from a styleDelta edit the style at this
                // layer, before any narrower layer supplies its own style.
                let path = if slot == "styleDelta" { "style" } else { slot };
                merge(object, path, path, fields, &layer, self.origins.as_mut());
            }
        }
    }
}

/// JSON merge deltas: lists are atomic. A tombstone has provenance too;
/// omitting a member leaves both the inherited value and its origin alone.
fn merge(
    target: &mut ThemeDelta,
    key: &str,
    path: &str,
    field: &Value,
    layer: &ThemeLayer,
    mut origins: Option<&mut BTreeMap<String, ThemeOrigin>>,
) {
    if let Some(fields) = field.as_object() {
        let entry = target.entry(key).or_insert(Value::Null);
        if !entry.is_object() {
            *entry = Value::Object(ThemeDelta::new());
            if let Some(origins) = origins.as_deref_mut() {
                origins.remove(path);
            }
        }
        let children = entry.as_object_mut().expect("object delta");
        for (name, value) in fields {
            if let Some(origins) = origins.as_deref_mut() {
                let child_path = format!("{path}.{name}");
                merge(children, name, &child_path, value, layer, Some(origins));
            } else {
                merge(children, name, "", value, layer, None);
            }
        }
        return;
    }
    if let Some(origins) = origins {
        if target.get(key).is_some_and(Value::is_object) {
            let prefix = format!("{path}.");
            origins.retain(|k, _| !k.starts_with(&prefix));
        }
        origins.insert(
            path.into(),
            ThemeOrigin {
                layer: layer.clone(),
                cleared: field.is_null(),
            },
        );
    }
    if field.is_null() {
        target.remove(key);
    } else {
        target.insert(key.into(), field.clone());
    }
}

pub(super) struct Preferences<'a>(pub &'a SettingsInForce);

impl<'a> Preferences<'a> {
    pub fn text(&self, key: Name, seed: &'a str) -> Result<&'a str> {
        match self.0.get(&key) {
            None => Ok(seed),
            Some(v) => v.as_text().ok_or_else(|| invalid(&key)),
        }
    }

    pub fn flag(&self, key: Name, seed: bool) -> Result<bool> {
        match self.0.get(&key) {
            None => Ok(seed),
            Some(v) => v.as_bool().ok_or_else(|| invalid(&key)),
        }
    }

    pub fn choice(&self, key: Name, choices: &[&'a str]) -> Result<&'a str> {
        let value = self.text(key.clone(), choices[0])?;
        choices
            .contains(&value)
            .then_some(value)
            .ok_or_else(|| invalid(&key))
    }
}

fn invalid(key: &Name) -> Error {
    // Do not echo even malformed private input in a refusal.
    Error::InvalidConfig(format!("invalid {key}"))
}

impl ThemeProvider {
    /// Resolve for a generic viewer, including an isolated app.
    pub fn resolve(&self, settings: &SettingsInForce, at: Moment) -> Result<ResolvedTheme> {
        self.resolve_at(Preferences(settings), at, None, true)
    }

    /// The proved native viewer id when `lens.render` holds the optional private-render Grant.
    pub(crate) fn native_viewer(&self, cx: &ActContext, core: &dyn CoreCalls) -> Option<Id> {
        cx.actor.person_id().filter(|_| {
            cx.actor == cx.for_whom && !core.called_by_a_body() && core.grant_basis().is_granted()
        })
    }

    /// Deterministic cache key covering every Setting, UTC month, and viewer identity read by theme resolution.
    pub(crate) fn cache_key(
        &self,
        settings: &SettingsInForce,
        at: Moment,
        viewer: Option<Id>,
    ) -> Result<BlobHash> {
        let prefs = Preferences(settings);
        // Only a source-local lookup key. Render ETags use the resolved projection.
        let inputs = (
            prefs.text(keys::THEME_WORN, "")?,
            prefs.choice(keys::THEME_SEASONAL_MODE, &["auto_calendar", "pin", "off"])?,
            prefs.text(keys::THEME_SEASONAL_PIN, "")?,
            prefs.text(keys::THEME_CALENDAR_LOCALE, "en-US")?,
            prefs.choice(keys::THEME_HEMISPHERE, &["north", "south"])?,
            prefs.choice(
                keys::THEME_CONTRAST_PROFILE,
                &["standard", "high", "colorblind_safe"],
            )?,
            prefs.flag(keys::THEME_QUIET_FOCUS, false)?,
            prefs.flag(keys::THEME_REDUCED_MOTION, false)?,
            prefs.text(keys::THEME_SOUND_HAPTICS, "off")?,
            prefs.flag(keys::THEME_ORNAMENTS, true)?,
            utc_month(at),
            viewer,
        );
        Ok(BlobHash::of(
            &postcard::to_allocvec(&inputs).expect("theme inputs encode"),
        ))
    }

    pub(crate) fn resolve_native(
        &self,
        settings: &SettingsInForce,
        at: Moment,
        viewer: Option<Id>,
    ) -> Result<ResolvedTheme> {
        self.resolve_at(Preferences(settings), at, viewer, false)
    }

    fn resolve_at(
        &self,
        prefs: Preferences<'_>,
        at: Moment,
        viewer: Option<Id>,
        track_origins: bool,
    ) -> Result<ResolvedTheme> {
        let text = prefs.text(keys::THEME_WORN, "")?;
        let layers: ThemeWornLayers<ThemeDelta> = if text.is_empty() {
            ThemeWornLayers {
                seed: None,
                vault: None,
                world: None,
                project: None,
                person: None,
                variation: None,
                device_accessibility: None,
            }
        } else {
            serde_json::from_str(text).map_err(|_| invalid(&keys::THEME_WORN))?
        };
        let choice = self.choose(
            prefs.choice(keys::THEME_SEASONAL_MODE, &["auto_calendar", "pin", "off"])?,
            prefs.text(keys::THEME_SEASONAL_PIN, "")?,
            at,
            prefs.text(keys::THEME_CALENDAR_LOCALE, "en-US")?,
            prefs.choice(keys::THEME_HEMISPHERE, &["north", "south"])?,
        );
        let mut cascade = Cascade::new(viewer.is_some(), track_origins);
        cascade.apply(ThemeLayer::Seed, house());
        if let Some(id) = layers.seed {
            let delta = self
                .overlays
                .get(&id)
                .ok_or_else(|| invalid(&keys::THEME_WORN))?;
            cascade.apply(ThemeLayer::Seed, delta);
        }
        for (layer, delta) in [
            (ThemeLayer::Vault, layers.vault),
            (ThemeLayer::World, layers.world),
            (ThemeLayer::Project, layers.project),
            (ThemeLayer::Person, layers.person),
            (ThemeLayer::Variation, layers.variation),
        ] {
            if let Some(delta) = delta {
                cascade.apply(layer, &delta);
            }
        }
        if let Some(id) = choice.overlay() {
            cascade.apply(ThemeLayer::Overlay(id.into()), &self.overlays[id]);
        }
        if let Some(device) = layers.device_accessibility {
            cascade.apply(ThemeLayer::DeviceAccessibility, &device);
        }
        let theme: ThemeV1 =
            serde_json::from_value(cascade.value).map_err(|_| invalid(&keys::THEME_WORN))?;
        let public = super::theme_projection::project(&theme, &prefs)?;
        let private =
            viewer.map(|id| PrivateTheme::resolve(theme, self.viewers.get(&id), public.frozen()));
        Ok(ResolvedTheme {
            public,
            private,
            origins: cascade.origins.unwrap_or_default(),
            choice,
        })
    }
}
