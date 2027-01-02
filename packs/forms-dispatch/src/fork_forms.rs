//! The single walked spawn form. Postcard's first byte distinguishes the fork
//! codecs, each with a change of the view and without, and with a spec of the fork, from the length of the
//! stored id of an old named start. Its bytes are held by the publisher's
//! `tests/fork_spawn/wire.rs`.
use crate::{ForkSpec, Narrowing, SpawnArgs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::definition::ContextPatch;
use core_pack_api::rows::store::RowKey;
use forms_agentdef::Patch;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnInput {
    Legacy(SpawnArgs),
    Fork {
        anchor: Option<(Id, Option<u32>)>,
        args: ForkArgs,
    },
    /// A fork whose call changes the view the child is given, beside whatever
    /// template is picked: it stands in for none.
    InContext {
        anchor: Option<(Id, Option<u32>)>,
        args: ForkArgs,
        context: Box<ContextPatch>,
    },
    /// A fork whose call says what kind of fork it is, with a change of the view or without.
    WithSpec {
        anchor: Option<(Id, Option<u32>)>,
        args: ForkArgs,
        context: Option<Box<ContextPatch>>,
        spec: Box<ForkSpec>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<Box<ContextPatch>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fork_spec: Option<Box<ForkSpec>>,
}

impl Serialize for SpawnInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (anchor, args, context, spec) = match self {
            Self::Legacy(old) => return old.serialize(s),
            Self::Fork { anchor, args } => (anchor, args, None, None),
            Self::InContext {
                anchor,
                args,
                context,
            } => (anchor, args, Some(context), None),
            Self::WithSpec {
                anchor,
                args,
                context,
                spec,
            } => (anchor, args, context.as_ref(), Some(spec)),
        };
        if !s.is_human_readable() {
            if let Some(spec) = spec {
                return match anchor {
                    None => (6u8, args, context, spec).serialize(s),
                    Some(named) => (7u8, named, args, context, spec).serialize(s),
                };
            }
            return match (anchor, context) {
                (None, None) => (2u8, args).serialize(s),
                (Some(named), None) => (3u8, named, args).serialize(s),
                (None, Some(context)) => (4u8, args, context).serialize(s),
                (Some(named), Some(context)) => (5u8, named, args, context).serialize(s),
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
            context: context.cloned(),
            fork_spec: spec.cloned(),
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
            context,
            fork_spec,
        } = Object::deserialize(d)?;
        if let Some(definition) = definition {
            let plain = kind.is_none() && template.is_none() && one_shot.is_none();
            if plain && context.is_none() && fork_spec.is_none() {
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
        let anchor = definition.map(|d| (d, version));
        let args = ForkArgs {
            kind: kind.unwrap_or_else(|| "solo".into()),
            template,
            one_shot,
            need,
            prompt,
            narrowing,
            id,
        };
        Ok(match (context, fork_spec) {
            (context, Some(spec)) => Self::WithSpec {
                anchor,
                args,
                context,
                spec,
            },
            (None, None) => Self::Fork { anchor, args },
            (Some(context), None) => Self::InContext {
                anchor,
                args,
                context,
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
            4 | 5 => Ok(SpawnInput::InContext {
                anchor: if tag == 5 {
                    Some(take(&mut seq)?)
                } else {
                    None
                },
                args: take(&mut seq)?,
                context: take(&mut seq)?,
            }),
            6 | 7 => Ok(SpawnInput::WithSpec {
                anchor: if tag == 7 {
                    Some(take(&mut seq)?)
                } else {
                    None
                },
                args: take(&mut seq)?,
                context: take(&mut seq)?,
                spec: take(&mut seq)?,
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
