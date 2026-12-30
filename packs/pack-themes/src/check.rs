//! Pure validation, normalization, and look-folding rules for themes.
//!
//! Mirrors the client-side safety boundaries of `themes.ts`:
//! - Forbidden CSS injection fragments (`url(`, `var(`, `attr(`, `env(`, `;`, `{`, `}`, `<`, `\`).
//! - CSS-wide keywords (`inherit`, `initial`, `unset`, `revert`, `revert-layer`, `currentcolor`).
//! - Maximum look value length of 100 bytes.
//! - Corner radius range `0..=16` (`px` optional) normalizing to `<px>px`.
//! - Bottom-first look folding across layers, resetting when an overriding stock layer appears.

use crate::forms::{STOCK_THEME_NAME, WornLayer};
use std::collections::BTreeMap;

/// Maximum byte length of a single trimmed look value (matching `themes.ts` `trimmed.length > 100`).
pub const MAX_LOOK_VALUE_BYTES: usize = 100;

/// Substrings forbidden inside any look value (checked case-insensitively, matching `themes.ts`).
pub const FORBIDDEN_LOOK_PARTS: &[&str] =
    &["url(", "var(", "attr(", "env(", ";", "{", "}", "<", "\\"];

/// CSS-wide keywords rejected as look values (checked case-insensitively, matching `themes.ts`).
pub const WIDE_CSS_KEYWORDS: &[&str] = &[
    "inherit",
    "initial",
    "unset",
    "revert",
    "revert-layer",
    "currentcolor",
];

/// Why a theme name or look map was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeFault {
    EmptyName,
    ReservedStockName,
    EmptyLookKey,
    BadLookKey,
    EmptyLookValue,
    LookValueTooLong,
    WideCssKeyword,
    ForbiddenLookToken,
}

/// Validates and trims a theme's display name.
///
/// Rejects empty/whitespace-only names and the reserved stock name `"default"`.
pub fn check_name(raw: &str) -> Result<String, ThemeFault> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ThemeFault::EmptyName);
    }
    if trimmed == STOCK_THEME_NAME {
        return Err(ThemeFault::ReservedStockName);
    }
    Ok(trimmed.to_string())
}

/// Returns true when `key` is a safe look token name (e.g. `canvas`, `canvas.day`, `ink.night`, `radius`).
pub fn is_valid_look_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('.')
        && !key.ends_with('.')
        && !key.contains("..")
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// Validates and trims a single look token value against CSS injection and CSS-wide keywords.
pub fn check_look_value(raw: &str) -> Result<String, ThemeFault> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ThemeFault::EmptyLookValue);
    }
    if trimmed.len() > MAX_LOOK_VALUE_BYTES {
        return Err(ThemeFault::LookValueTooLong);
    }
    let lower = trimmed.to_ascii_lowercase();
    if WIDE_CSS_KEYWORDS.contains(&lower.as_str()) {
        return Err(ThemeFault::WideCssKeyword);
    }
    if FORBIDDEN_LOOK_PARTS.iter().any(|part| lower.contains(part)) {
        return Err(ThemeFault::ForbiddenLookToken);
    }
    Ok(trimmed.to_string())
}

/// Validates and normalizes an entire theme `look` map.
///
/// An empty map is valid (for themes that customize avatars only).
pub fn check_look(look: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, ThemeFault> {
    let mut clean = BTreeMap::new();
    for (key, raw_value) in look {
        if key.is_empty() {
            return Err(ThemeFault::EmptyLookKey);
        }
        if !is_valid_look_key(key) {
            return Err(ThemeFault::BadLookKey);
        }
        let value = check_look_value(raw_value)?;
        clean.insert(key.clone(), value);
    }
    Ok(clean)
}

/// Parses and normalizes a corner radius value identically to `cornerValue` in `themes.ts`:
/// `^(\d{1,2}(?:\.\d+)?)(?:px)?$` with `0 <= px <= 16`, normalized to `<px>px`.
pub fn corner_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let num_str = trimmed.strip_suffix("px").unwrap_or(trimmed);
    let (int_part, frac_part) = match num_str.split_once('.') {
        Some((int_part, frac_part)) => (int_part, Some(frac_part)),
        None => (num_str, None),
    };
    if int_part.is_empty() || int_part.len() > 2 || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(frac) = frac_part {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let px: f64 = num_str.parse().ok()?;
    if !px.is_finite() || !(0.0..=16.0).contains(&px) {
        return None;
    }
    if px == 0.0 {
        return Some("0px".to_string());
    }
    Some(format!("{px}px"))
}

/// Normalizes an optional theme style note: trims whitespace and turns blank text into `None`.
pub fn normalize_style(style: Option<String>) -> Option<String> {
    style.and_then(|raw| {
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

/// Normalizes an optional avatar label: trims whitespace and defaults `None` to `""`.
pub fn normalize_label(label: Option<String>) -> String {
    label.map(|raw| raw.trim().to_string()).unwrap_or_default()
}

/// Folds the `look` maps of worn layers in bottom-first order.
///
/// Higher layers override keys defined by lower layers while inheriting unspecified keys.
/// If a higher layer explicitly wears the stock `"default"` theme (`theme.stock == true`),
/// the accumulated look resets cleanly to stock's empty look before applying its entries.
pub fn fold_look(layers: &[WornLayer]) -> BTreeMap<String, String> {
    let mut folded = BTreeMap::new();
    for layer in layers {
        if layer.theme.stock {
            folded.clear();
        }
        for (key, value) in &layer.theme.look {
            folded.insert(key.clone(), value.clone());
        }
    }
    folded
}
