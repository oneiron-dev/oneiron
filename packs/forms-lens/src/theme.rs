//! `themes.worn` is source data. Only `ThemeProjection` crosses the generic
//! renderer boundary. In particular, neither a layer nor its provenance does.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An opaque sRGB color. The JSON spelling is always #RRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ThemeColor(pub [u8; 3]);

impl TryFrom<String> for ThemeColor {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let digits = value.strip_prefix('#').ok_or("expected #RRGGBB")?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("expected #RRGGBB");
        }
        let rgb = u32::from_str_radix(digits, 16).map_err(|_| "invalid RGB")?;
        let [_, r, g, b] = rgb.to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

impl From<ThemeColor> for String {
    fn from(ThemeColor([r, g, b]): ThemeColor) -> Self {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSeries {
    pub categorical: Vec<ThemeColor>,
    pub sequential: Vec<ThemeColor>,
    pub diverging: Vec<ThemeColor>,
    /// A non-color encoding for each category, in series order.
    pub markers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeLook {
    pub variant: String,
    pub mood: String,
    pub surface: ThemeColor,
    pub text: ThemeColor,
    pub focus: ThemeColor,
    pub selection: ThemeColor,
    pub accent: ThemeColor,
    pub series: ThemeSeries,
    pub typography: String,
    pub spacing: u16,
    pub radii: u16,
    pub curves: String,
    pub texture: String,
    #[serde(default)]
    pub ornaments: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeComponents {
    pub component_pack: String,
    pub chart: Option<String>,
    pub card: Option<String>,
    pub divider: Option<String>,
    pub empty_state: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, String>,
}

/// A Being can have several references for the same season. Animation is a
/// capability of a variant, never a requirement to play it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarCastRef {
    pub cast: String,
    pub variant: String,
    pub season: Option<String>,
    pub voice: Option<String>,
    #[serde(default)]
    pub accessories: Vec<String>,
    #[serde(default)]
    pub animations: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewerOverride {
    pub nickname: Option<String>,
    pub avatar: Option<AvatarCastRef>,
}

/// Public identity, not a cast identifier or a viewer-local nickname.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarIdentity {
    pub handle: String,
    pub name: String,
    pub origin: String,
    pub external: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeV1 {
    pub look: ThemeLook,
    pub components: ThemeComponents,
    #[serde(default)]
    pub style: BTreeMap<String, String>,
    #[serde(default, rename = "styleDelta")]
    pub style_delta: BTreeMap<String, String>,
    #[serde(default)]
    pub avatars: BTreeMap<String, Vec<AvatarCastRef>>,
}

/// D is a sparse delta in the provider's format. Omitted fields inherit;
/// an explicit null clears that field. No layer can reorder the cascade.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeWornLayers<D> {
    pub seed: Option<String>,
    pub vault: Option<D>,
    pub world: Option<D>,
    pub project: Option<D>,
    pub person: Option<D>,
    pub variation: Option<D>,
    pub device_accessibility: Option<D>,
}

/// `oneiron.theme`: the complete public interface of an isolated renderer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeProjection {
    pub variant: String,
    pub mood: String,
    pub components: ThemeComponents,
    pub tokens: BTreeMap<String, String>,
    pub quiet_focus: bool,
    pub reduced_motion: bool,
    pub sound_haptics: String,
    pub ornaments: BTreeMap<String, String>,
}

impl ThemeProjection {
    pub fn frozen(&self) -> bool {
        self.quiet_focus || self.reduced_motion
    }
}
