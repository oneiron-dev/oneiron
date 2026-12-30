//! The published forms of the `themes` pack: custom themes, layered worn state,
//! member avatars and spare faces, and paint/draft capability checks.
//!
//! Every other crate that sends or reads these forms names this crate: `pack-themes`
//! is the publisher, and no other crate spells a type of it again.
//!
//! Wire layout:
//! - In postcard (non-human-readable): positional fields and enum variants in the exact
//!   order written here. No `skip_serializing_if` or `#[serde(default)]` on positional
//!   wire structs, so every field is written and read unconditionally.
//! - In JSON (human-readable, at the door): field names match the client contract
//!   (`theme-names.ts`, `themes.ts`, `theme-faces.ts`) byte-for-byte. [`Face`] encodes
//!   as a JSON integer (`n`) for a built-in index or as `{"file", "version", "place"}`
//!   for a vaulted picture file, while using a tagged enum in binary formats (postcard).
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is
//! taken out or moved. Earlier bytes are pinned in `kept_bytes.tsv` (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use serde::de::{self, VariantAccess, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

/// The name of the stock theme every vault wears at the bottom of its layers.
pub const STOCK_THEME_NAME: &str = "default";

/// Purpose used to derive the deterministic identifier of the stock theme.
pub const STOCK_THEME_PURPOSE: Purpose = Purpose::new("themes.stock");

/// The deterministic [`Id`] of the stock `"default"` theme.
pub fn stock_theme_id() -> Id {
    Id::of(STOCK_THEME_PURPOSE, &[STOCK_THEME_NAME.as_bytes()])
}

/// The [`ThemeRow`] of the built-in stock `"default"` theme.
pub fn stock_theme_row() -> ThemeRow {
    ThemeRow {
        theme: stock_theme_id(),
        name: STOCK_THEME_NAME.to_string(),
        look: BTreeMap::new(),
        style: None,
        stock: true,
        maker: None,
        withdrawn: false,
    }
}

/// Empty object arguments (`{}`) for reads that take no parameters
/// (`themes.worn`, `themes.list`, `themes.can_paint`, `themes.can_draft`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmptyArgs {}

/// A picture file kept in the vault and used as an avatar face.
///
/// In writes (`themes.avatar.add`), `place` may be omitted (`None`).
/// In reads (`themes.read`, `themes.worn`), `place` is populated with the place
/// where the picture face lives.
///
/// A field it does not have is refused here and not at the door: the door finds such a field by
/// the schema, and a face's schema names no fields ([`FACE_SAYS`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileFace {
    pub file: Id,
    pub version: u64,
    pub place: Option<Place>,
}

/// An avatar face value: either a built-in numeric face index or a vaulted picture file.
///
/// - Human-readable formats (JSON): `Face::Index(n)` serializes as integer `n`;
///   `Face::File(f)` serializes as `{"file": "<id>", "version": n, "place": ...}`.
/// - Binary formats (postcard): externally tagged newtype enum (`0 => Index(u32)`,
///   `1 => File(FileFace)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Index(u32),
    File(FileFace),
}

impl Serialize for Face {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            match self {
                Face::Index(n) => serializer.serialize_u32(*n),
                Face::File(file) => file.serialize(serializer),
            }
        } else {
            match self {
                Face::Index(n) => serializer.serialize_newtype_variant("Face", 0, "Index", n),
                Face::File(file) => serializer.serialize_newtype_variant("Face", 1, "File", file),
            }
        }
    }
}

impl<'de> Deserialize<'de> for Face {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            deserializer.deserialize_any(HumanFaceVisitor)
        } else {
            deserializer.deserialize_enum("Face", &["Index", "File"], BinaryFaceVisitor)
        }
    }
}

/// What a face is, in the words a caller reads in the door's schema of a form that holds one.
/// "any of" is the door's word for a value of more than one kind (`hosts/node/src/shape.rs`).
const FACE_SAYS: &str = "any of two values: a face number (non-negative whole number) \
    or a picture file {\"file\": <file id>, \"version\": <version>, \
    \"place\": <place of the file, may be left out>}";

struct HumanFaceVisitor;

impl<'de> de::Visitor<'de> for HumanFaceVisitor {
    type Value = Face;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(FACE_SAYS)
    }

    /// Null is no face, said in this type's own words. After serde's "invalid type" the door would
    /// list a picture's fields as far as it finds them, which is `file` alone, and then refuse
    /// `version` as a field no face has. After these words it shows [`FACE_SAYS`].
    fn visit_unit<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Err(E::custom("a face is a number or a picture file, not null"))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        u32::try_from(value)
            .map(Face::Index)
            .map_err(|_| E::custom("face index out of u32 range"))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        u32::try_from(value)
            .map(Face::Index)
            .map_err(|_| E::custom("face index must be a non-negative u32"))
    }

    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: de::MapAccess<'de>,
    {
        FileFace::deserialize(MapAccessDeserializer::new(map)).map(Face::File)
    }
}

enum FaceVariant {
    Index,
    File,
}

impl<'de> Deserialize<'de> for FaceVariant {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct VariantVisitor;

        impl<'de> de::Visitor<'de> for VariantVisitor {
            type Value = FaceVariant;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("Face variant Index (0) or File (1)")
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    0 => Ok(FaceVariant::Index),
                    1 => Ok(FaceVariant::File),
                    other => Err(E::invalid_value(de::Unexpected::Unsigned(other), &self)),
                }
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    "Index" => Ok(FaceVariant::Index),
                    "File" => Ok(FaceVariant::File),
                    other => Err(E::unknown_variant(other, &["Index", "File"])),
                }
            }

            fn visit_bytes<E>(self, value: &[u8]) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    b"Index" => Ok(FaceVariant::Index),
                    b"File" => Ok(FaceVariant::File),
                    other => Err(E::invalid_value(de::Unexpected::Bytes(other), &self)),
                }
            }
        }

        deserializer.deserialize_identifier(VariantVisitor)
    }
}

struct BinaryFaceVisitor;

impl<'de> de::Visitor<'de> for BinaryFaceVisitor {
    type Value = Face;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Face enum (Index or File)")
    }

    fn visit_enum<A>(self, data: A) -> Result<Self::Value, A::Error>
    where
        A: de::EnumAccess<'de>,
    {
        let (variant, access) = data.variant::<FaceVariant>()?;
        match variant {
            FaceVariant::Index => access.newtype_variant::<u32>().map(Face::Index),
            FaceVariant::File => access.newtype_variant::<FileFace>().map(Face::File),
        }
    }
}

/// One theme row as returned by `themes.list`, `themes.read`, and inside `themes.worn` layers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeRow {
    pub theme: Id,
    pub name: String,
    pub look: BTreeMap<String, String>,
    pub style: Option<String>,
    pub stock: bool,
    pub maker: Option<Id>,
    pub withdrawn: bool,
}

/// One layer in the worn stack of `themes.worn`, bottom first.
///
/// - Stock bottom layer: `place: None`, `person: None`, `theme.stock == true`.
/// - Place layer: `place: Some(p)`, `person: None`.
/// - Person layer: `place: Some(p)`, `person: Some(actor_id)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornLayer {
    pub theme: ThemeRow,
    pub place: Option<Place>,
    pub person: Option<Id>,
}

/// The active face resolved for a member (`who`) from the top worn layer holding one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornFace {
    pub who: Id,
    pub avatar: Id,
    pub face: Face,
    pub theme: Id,
}

/// An unassigned spare face held by a worn layer's theme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornSpare {
    pub avatar: Id,
    pub face: Face,
    pub theme: Id,
}

/// Answer of `themes.worn`: the layers worn bottom-first, the folded look map,
/// resolved faces per member, spare faces, and the place and person read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WornOutput {
    pub layers: Vec<WornLayer>,
    pub look: BTreeMap<String, String>,
    pub faces: Vec<WornFace>,
    pub spares: Vec<WornSpare>,
    pub place: Option<Place>,
    pub person: Option<Id>,
}

/// Answer of `themes.list`: all visible non-withdrawn themes (stock `"default"` first).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListOutput {
    pub themes: Vec<ThemeRow>,
}

/// Arguments of `themes.register`: name, CSS look token map, and optional style notes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterArgs {
    pub name: String,
    pub look: BTreeMap<String, String>,
    pub style: Option<String>,
}

/// Answer of `themes.register`: only the new theme's [`Id`] (no user words kept by the Gate).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterOutput {
    pub theme: Id,
}

/// Arguments referencing one theme by id (`themes.wear`, `themes.place.wear`,
/// `themes.withdraw`, `themes.restore`, `themes.read`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeRefArgs {
    pub theme: Id,
}

/// Answer of `themes.wear` and `themes.place.wear`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WearOutput {
    pub theme: Id,
}

/// Arguments of `themes.take_off` and `themes.place.take_off`.
///
/// When `theme` is `Some(id)`, the wearing row is removed only if it currently names `id`.
/// When `theme` is `None`, any current wearing row at the call's place is removed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeOffArgs {
    pub theme: Option<Id>,
}

/// Answer of `themes.take_off` and `themes.place.take_off`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeOffOutput {
    pub theme: Option<Id>,
    pub taken_off: bool,
}

/// Answer of `themes.withdraw`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawOutput {
    pub theme: Id,
    pub withdrawn: bool,
}

/// Answer of `themes.restore`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreOutput {
    pub theme: Id,
    pub restored: bool,
}

/// One avatar entry belonging to a theme (returned by `themes.read`).
///
/// `who: Some(id)` binds the avatar to that member; `who: None` marks a spare avatar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Avatar {
    pub avatar: Id,
    pub theme: Id,
    pub who: Option<Id>,
    pub face: Face,
    pub label: String,
}

/// Answer of `themes.read`: the theme and all of its visible avatars.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub theme: ThemeRow,
    pub avatars: Vec<Avatar>,
}

/// Arguments of `themes.avatar.add`: target theme, optional member (`None` for a spare),
/// face (index or `{file, version}`), and optional label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarAddArgs {
    pub theme: Id,
    pub who: Option<Id>,
    pub face: Option<Face>,
    pub label: Option<String>,
}

/// Answer of `themes.avatar.add`: only the new avatar's [`Id`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarAddOutput {
    pub avatar: Id,
}

/// Arguments of `themes.avatar.remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarRemoveArgs {
    pub avatar: Id,
}

/// Answer of `themes.avatar.remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarRemoveOutput {
    pub avatar: Id,
    pub removed: bool,
}

/// Arguments of `themes.avatar.pick`: choose `avatar` as `who`'s active face in `theme`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarPickArgs {
    pub theme: Id,
    pub who: Id,
    pub avatar: Id,
}

/// Answer of `themes.avatar.pick`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarPickOutput {
    pub theme: Id,
    pub who: Id,
    pub avatar: Id,
}

/// One unavailable offer reported by `themes.can_paint` or `themes.can_draft`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnableOffer {
    pub offer: String,
    pub why: String,
}

/// Answer of `themes.can_paint` and `themes.can_draft`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbleOutput {
    pub able: bool,
    pub offers: Vec<String>,
    pub unable: Vec<UnableOffer>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("themes.forms.test"), &[tag])
    }

    #[test]
    fn face_json_and_postcard_round_trip() {
        let index = Face::Index(4);
        let json = serde_json::to_string(&index).expect("json");
        assert_eq!(json, "4");
        assert_eq!(serde_json::from_str::<Face>(&json).expect("decode"), index);
        let bin = postcard::to_allocvec(&index).expect("postcard");
        assert_eq!(postcard::from_bytes::<Face>(&bin).expect("decode"), index);

        let file_id = test_id(b"picture");
        let place = Place::whole_world(test_id(b"world"));
        let pic = Face::File(FileFace {
            file: file_id,
            version: 2,
            place: Some(place),
        });
        let pic_json = serde_json::to_string(&pic).expect("json");
        let parsed: serde_json::Value = serde_json::from_str(&pic_json).expect("value");
        assert_eq!(parsed["version"], 2);
        assert!(parsed["file"].is_string());
        assert!(!parsed["place"].is_null());
        assert_eq!(
            serde_json::from_str::<Face>(&pic_json).expect("decode"),
            pic
        );
        let pic_bin = postcard::to_allocvec(&pic).expect("postcard");
        assert_eq!(postcard::from_bytes::<Face>(&pic_bin).expect("decode"), pic);

        // Input JSON omits `place` (as `theme-faces.ts` `faceArg` emits it).
        let input_json = format!(
            r#"{{"file":{},"version":3}}"#,
            serde_json::to_string(&file_id).expect("id json")
        );
        let decoded: Face = serde_json::from_str(&input_json).expect("decode without place");
        assert_eq!(
            decoded,
            Face::File(FileFace {
                file: file_id,
                version: 3,
                place: None,
            })
        );
    }

    #[test]
    fn face_rejects_negative_or_invalid_json() {
        assert!(serde_json::from_str::<Face>("-1").is_err());
        assert!(serde_json::from_str::<Face>("1.5").is_err());
        assert!(serde_json::from_str::<Face>(r#""nope""#).is_err());
        assert!(serde_json::from_str::<Face>("true").is_err());
    }

    #[test]
    fn empty_args_accepts_empty_json_object_and_empty_postcard() {
        let from_json: EmptyArgs = serde_json::from_str("{}").expect("empty object");
        assert_eq!(from_json, EmptyArgs {});
        let bin = postcard::to_allocvec(&from_json).expect("postcard");
        assert!(bin.is_empty());
        assert_eq!(
            postcard::from_bytes::<EmptyArgs>(&bin).expect("decode"),
            EmptyArgs {}
        );
    }

    #[test]
    fn register_and_avatar_add_accept_omitted_optional_json_fields() {
        let reg: RegisterArgs =
            serde_json::from_str(r##"{"name":"Moss","look":{"canvas":"#111"}}"##)
                .expect("register without style");
        assert_eq!(reg.name, "Moss");
        assert_eq!(reg.style, None);
        assert_eq!(reg.look.get("canvas").map(String::as_str), Some("#111"));

        let theme = stock_theme_id();
        let add_json = format!(
            r#"{{"theme":{},"who":null,"face":null,"label":"spare"}}"#,
            serde_json::to_string(&theme).expect("id json")
        );
        let add: AvatarAddArgs = serde_json::from_str(&add_json).expect("avatar add with nulls");
        assert_eq!(add.theme, theme);
        assert_eq!(add.who, None);
        assert_eq!(add.face, None);
        assert_eq!(add.label.as_deref(), Some("spare"));
    }
}
