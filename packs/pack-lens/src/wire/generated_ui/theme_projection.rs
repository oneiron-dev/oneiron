//! Validate the final palette, then project only public, inert CSS values.
use super::theme::Preferences;
use crate::forms::{AvatarIdentity, ThemeColor, ThemeLook, ThemeProjection, ThemeV1};
use crate::{Error, Result, keys};
use std::collections::{BTreeMap, BTreeSet};

/// Render origin as part of the label, not as a hover-only hint. A private
/// nickname can change the label, never the authority behind it.
pub fn avatar_label(
    identity: &AvatarIdentity,
    peers: &[AvatarIdentity],
    nickname: Option<&str>,
) -> String {
    let name = nickname.unwrap_or(&identity.name);
    let collision = peers.iter().any(|other| {
        other != identity
            && (other.handle == identity.handle
                || other.name == name
                || other.name == identity.name)
    });
    if identity.external || collision {
        format!("{name} (@{} · {})", identity.handle, identity.origin)
    } else {
        name.into()
    }
}

fn luminance(ThemeColor([r, g, b]): ThemeColor) -> f64 {
    fn linear(channel: u8) -> f64 {
        let c = f64::from(channel) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast(a: ThemeColor, b: ThemeColor) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn validate(look: &ThemeLook, profile: &str) -> Result<()> {
    let minimum = if profile == "high" { 7.0 } else { 4.5 };
    if contrast(look.text, look.surface) < minimum
        || contrast(look.text, look.selection) < minimum
        || contrast(look.focus, look.surface) < 3.0
    {
        return Err(Error::InvalidConfig("WCAG theme contrast".into()));
    }
    let series = &look.series;
    if series.categorical.is_empty() || series.sequential.len() < 2 || series.diverging.len() < 3 {
        return Err(Error::InvalidConfig("incomplete chart series".into()));
    }
    // Categories must be distinguishable without hue. Ordered scales are
    // encoded by position as well as color; do not permit a flat scale.
    let markers = series.markers.iter().collect::<BTreeSet<_>>();
    if markers.len() != series.markers.len()
        || markers.len() < series.categorical.len()
        || series.sequential.first() == series.sequential.last()
        || series.diverging.first() == series.diverging.last()
    {
        return Err(Error::InvalidConfig(
            "color-blind chart alternatives".into(),
        ));
    }
    if profile == "colorblind_safe"
        && series
            .categorical
            .iter()
            .any(|&c| contrast(c, look.surface) < 3.0)
    {
        return Err(Error::InvalidConfig("color-blind chart contrast".into()));
    }
    Ok(())
}

fn identifier(s: &str) -> Result<&str> {
    if s.is_empty()
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(Error::InvalidConfig("invalid theme token".into()));
    }
    Ok(s)
}

fn palette(look: &ThemeLook) -> Result<BTreeMap<String, String>> {
    let mut tokens = BTreeMap::new();
    for (key, color) in [
        ("text", look.text),
        ("surface", look.surface),
        ("accent", look.accent),
        ("focus", look.focus),
        ("selection", look.selection),
    ] {
        tokens.insert(format!("--oi-{key}"), color.into());
    }
    for (key, value) in [
        ("typography", &look.typography),
        ("curves", &look.curves),
        ("texture", &look.texture),
        ("variant", &look.variant),
        ("mood", &look.mood),
    ] {
        tokens.insert(format!("--oi-{key}"), identifier(value)?.into());
    }
    tokens.insert("--oi-spacing".into(), format!("{}px", look.spacing));
    tokens.insert("--oi-radii".into(), format!("{}px", look.radii));
    let series = &look.series;
    for (kind, colors) in [
        ("categorical", &series.categorical),
        ("sequential", &series.sequential),
        ("diverging", &series.diverging),
    ] {
        for (index, color) in colors.iter().enumerate() {
            tokens.insert(format!("--oi-chart-{kind}-{index}"), (*color).into());
        }
    }
    for (index, marker) in series.markers.iter().enumerate() {
        tokens.insert(
            format!("--oi-chart-marker-{index}"),
            identifier(marker)?.into(),
        );
    }
    Ok(tokens)
}

pub(super) fn project(theme: &ThemeV1, prefs: &Preferences<'_>) -> Result<ThemeProjection> {
    let profile = prefs.choice(
        keys::THEME_CONTRAST_PROFILE,
        &["standard", "high", "colorblind_safe"],
    )?;
    let look = &theme.look;
    validate(look, profile)?;
    let mut tokens = palette(look)?;
    let quiet_focus = prefs.flag(keys::THEME_QUIET_FOCUS, false)?;
    let reduced_motion = prefs.flag(keys::THEME_REDUCED_MOTION, false)?;
    let sound_haptics = identifier(prefs.text(keys::THEME_SOUND_HAPTICS, "off")?)?.to_owned();
    let ornaments = if prefs.flag(keys::THEME_ORNAMENTS, true)? {
        look.ornaments.clone()
    } else {
        BTreeMap::new()
    };
    for (key, value) in &ornaments {
        tokens.insert(
            format!("--oi-ornament-{}", identifier(key)?),
            identifier(value)?.into(),
        );
    }
    let bindings = super::ComponentBindings::from(&theme.components);
    tokens.insert(
        "--oi-component-pack".into(),
        identifier(&bindings.component_pack)?.into(),
    );
    for (slot, pack) in bindings.components {
        tokens.insert(
            format!("--oi-components-{}", identifier(&slot)?),
            identifier(&pack)?.into(),
        );
    }
    tokens.insert("--oi-contrast-profile".into(), profile.into());
    tokens.insert("--oi-sound-haptics".into(), sound_haptics.clone());
    tokens.insert("--oi-quiet-focus".into(), quiet_focus.to_string());
    tokens.insert("--oi-reduced-motion".into(), reduced_motion.to_string());
    let animation = if quiet_focus || reduced_motion {
        "paused"
    } else {
        "running"
    };
    tokens.insert("--oi-animation-play-state".into(), animation.into());
    Ok(ThemeProjection {
        variant: look.variant.clone(),
        mood: look.mood.clone(),
        components: theme.components.clone(),
        tokens,
        quiet_focus,
        reduced_motion,
        sound_haptics,
        ornaments,
    })
}
