//! Source-side resolution of `lens.theme.worn`. The host supplies a provider,
//! the Gate supplies Settings and the private-render Grant, never a surface.
use super::{ThemeChoice, ThemeDelta, ThemeProvider, theme_provider::house};
use crate::forms::{AvatarCastRef, ThemeProjection, ThemeV1, ThemeWornLayers, ViewerOverride};
use crate::{Error, Result, keys};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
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

#[derive(Debug, Serialize)]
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
    origins: BTreeMap<String, ThemeOrigin>,
    private: bool,
}

impl Cascade {
    fn new(private: bool) -> Self {
        Self {
            value: Value::Object(ThemeDelta::new()),
            origins: BTreeMap::new(),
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
                merge(object, path, path, fields, &layer, &mut self.origins);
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
    origins: &mut BTreeMap<String, ThemeOrigin>,
) {
    if let Some(fields) = field.as_object() {
        let entry = target.entry(key).or_insert(Value::Null);
        if !entry.is_object() {
            *entry = Value::Object(ThemeDelta::new());
            origins.remove(path);
        }
        let children = entry.as_object_mut().expect("object delta");
        for (name, value) in fields {
            merge(
                children,
                name,
                &format!("{path}.{name}"),
                value,
                layer,
                origins,
            );
        }
        return;
    }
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
        self.resolve_at(Preferences(settings), at, None)
    }

    /// The privileged basis is chosen by the Gate on lens.render. It does
    /// not transfer to agents acting for others, packs or nested reads.
    pub(crate) fn native(&self, cx: &ActContext, core: &dyn CoreCalls) -> Result<ResolvedTheme> {
        let viewer = cx.actor.person_id().filter(|_| {
            cx.actor == cx.for_whom && !core.called_by_a_body() && core.grant_basis().is_granted()
        });
        self.resolve_at(Preferences(&cx.settings), cx.at, viewer)
    }

    fn resolve_at(
        &self,
        prefs: Preferences<'_>,
        at: Moment,
        viewer: Option<Id>,
    ) -> Result<ResolvedTheme> {
        let text = prefs.text(keys::THEME_WORN, "")?;
        let layers: ThemeWornLayers<ThemeDelta> =
            serde_json::from_str(if text.is_empty() { "{}" } else { text })
                .map_err(|_| invalid(&keys::THEME_WORN))?;
        let choice = self.choose(
            prefs.choice(keys::THEME_SEASONAL_MODE, &["auto_calendar", "pin", "off"])?,
            prefs.text(keys::THEME_SEASONAL_PIN, "")?,
            at,
            prefs.text(keys::THEME_CALENDAR_LOCALE, "en-US")?,
            prefs.choice(keys::THEME_HEMISPHERE, &["north", "south"])?,
        );
        let mut cascade = Cascade::new(viewer.is_some());
        cascade.apply(ThemeLayer::Seed, house().as_object().expect("house"));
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
            origins: cascade.origins,
            choice,
        })
    }
}
