//! The single walked spawn form. Postcard's first byte distinguishes both fork
//! codecs from the length of the stored id of an old named start.
use crate::forms::{Narrowing, SpawnArgs};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRef {
    pub definition: Id,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub parent: Option<String>,
    pub key: String,
    pub labels: Vec<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    Replace(String, String),
    Drop(String),
    Add(Entry),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub base: Option<VersionRef>,
    pub pin: bool,
    pub edits: Vec<Edit>,
    pub models: Option<Vec<String>>,
    pub connectors: Option<Vec<String>>,
    pub verbs: Option<Vec<Name>>,
    pub places: Option<Vec<Place>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkArgs {
    pub kind: String,
    pub template: Option<String>,
    pub one_shot: Option<Patch>,
    pub need: Name,
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
    pub id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForkSeal {
    pub request: ContentHash,
    pub resolution: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnInput {
    Legacy(SpawnArgs),
    Fork {
        anchor: Option<(Id, Option<u32>)>,
        args: ForkArgs,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    #[serde(skip_serializing_if = "Option::is_none")]
    definition: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u32>,
    kind: Option<String>,
    template: Option<String>,
    one_shot: Option<Patch>,
    need: Name,
    prompt: RowKey,
    narrowing: Option<Narrowing>,
    id: Option<Id>,
}

impl Serialize for SpawnInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (anchor, args) = match self {
            Self::Legacy(old) => return old.serialize(s),
            Self::Fork { anchor, args } => (anchor, args),
        };
        if !s.is_human_readable() {
            return match anchor {
                None => (2u8, args).serialize(s),
                Some(named) => (3u8, named, args).serialize(s),
            };
        }
        Object {
            definition: anchor.map(|a| a.0),
            version: anchor.and_then(|a| a.1),
            kind: Some(args.kind.clone()),
            template: args.template.clone(),
            one_shot: args.one_shot.clone(),
            need: args.need.clone(),
            prompt: args.prompt.clone(),
            narrowing: args.narrowing.clone(),
            id: args.id,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for SpawnInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if !d.is_human_readable() {
            return d.deserialize_tuple(8, Binary);
        }
        let Object {
            definition,
            version,
            kind,
            template,
            one_shot,
            need,
            prompt,
            narrowing,
            id,
        } = Object::deserialize(d)?;
        if let Some(definition) = definition {
            if kind.is_none() && template.is_none() && one_shot.is_none() {
                return Ok(Self::Legacy(SpawnArgs {
                    definition,
                    version,
                    need,
                    prompt,
                    narrowing,
                    id,
                }));
            }
        } else if version.is_some() {
            return Err(de::Error::custom("version requires definition"));
        }
        Ok(Self::Fork {
            anchor: definition.map(|d| (d, version)),
            args: ForkArgs {
                kind: kind.unwrap_or_else(|| "solo".into()),
                template,
                one_shot,
                need,
                prompt,
                narrowing,
                id,
            },
        })
    }
}

struct Binary;
impl<'de> de::Visitor<'de> for Binary {
    type Value = SpawnInput;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a saved start or a fork")
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<SpawnInput, A::Error> {
        fn take<'de, T: Deserialize<'de>, A: de::SeqAccess<'de>>(
            seq: &mut A,
        ) -> Result<T, A::Error> {
            seq.next_element()?
                .ok_or_else(|| de::Error::custom("short spawn input"))
        }
        let tag: u8 = take(&mut seq)?;
        match tag {
            2 | 3 => Ok(SpawnInput::Fork {
                anchor: if tag == 3 {
                    Some(take(&mut seq)?)
                } else {
                    None
                },
                args: take(&mut seq)?,
            }),
            33 => {
                let (rule, hash): (u8, [u8; 32]) = take(&mut seq)?;
                let mut stored = [rule; 33];
                stored[1..].copy_from_slice(&hash);
                let definition = Id::from_stored(&stored)
                    .ok_or_else(|| de::Error::custom("invalid definition"))?;
                Ok(SpawnInput::Legacy(SpawnArgs {
                    definition,
                    version: take(&mut seq)?,
                    need: take(&mut seq)?,
                    prompt: take(&mut seq)?,
                    narrowing: take(&mut seq)?,
                    id: take(&mut seq)?,
                }))
            }
            _ => Err(de::Error::custom("unknown spawn codec")),
        }
    }
}
