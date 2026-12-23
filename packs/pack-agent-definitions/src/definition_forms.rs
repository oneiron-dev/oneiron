//! The forms of a definition kept as a document: a save of its blocks, a named partial fork, a promoted run, and the
//! read that expands a fork from its root (`agentdef.resolve`).
//!
//! The forms a published name had before stay byte for byte ([`crate::forms`]). What is new beside one is told apart by
//! its first byte: an old save begins with the byte of an `Option` (0 or 1) and so does an old list, so each new form
//! begins with a tag from 2 on. As text there is no tag: the fields that are there say which form it is. In every form
//! that gives the fields whole, the labels of the models stand behind its last byte where there are any.
//!
//! What a launch asks and is answered ([`ResolveInput`], [`Resolved`]) and a fork's change ([`Patch`]) stand in
//! `forms-agentdef`: the packs that start and run an agent send and read them.

use crate::forms::{Definition, DefinitionWithEntries, EntryLabel, ListArgs, SaveArgs, VersionRef};
use crate::rules::tree::Entry;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::definition::{Block, ContextPatch, Cut, ForkedContext};
use core_pack_api::rows::scope::Moment;
use forms_agentdef::IN_CONTEXT;
pub use forms_agentdef::{Patch, ResolveInput, Resolved, ResolvedInContext};
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// `agentdef.save` in each of its forms. `definition` and `after` are [`SaveArgs`]'s in all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveInput {
    /// The fields whole, the instructions as one text.
    Fields(SaveArgs<DefinitionWithEntries>),
    /// Tag 2: a named definition that says only what it changes of another, whose rest it takes from there.
    Partial {
        definition: Option<Id>,
        after: Option<u32>,
        name: String,
        template: Patch,
    },
    /// Tag 3: the change that the run `from_child` was started with, kept under a name on the version it ran on.
    Promote { name: String, from_child: Id },
    /// Tag 4: the fields whole, the instructions as `entries`; what `fields.instructions` says does not count.
    Entries {
        definition: Option<Id>,
        after: Option<u32>,
        fields: DefinitionWithEntries,
        entries: Vec<Entry>,
    },
    /// Tag 5: the fields whole, the instructions as blocks of every kind, listed in their order with a zone before
    /// what it holds.
    Blocks {
        definition: Option<Id>,
        after: Option<u32>,
        fields: DefinitionWithEntries,
        blocks: Vec<Block>,
    },
    /// Tag 6: what a start from the definition changes of the view its child is given, in place of what it changed
    /// before; an empty change is none. All else of the definition stays.
    Context {
        definition: Id,
        after: Option<u32>,
        context: ContextPatch,
    },
}

/// A save as text.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveText {
    definition: Option<Id>,
    after: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<DefinitionWithEntries>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<Patch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_child: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entries: Option<Vec<Entry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocks: Option<Vec<Block>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<ContextPatch>,
}

impl SaveInput {
    /// The versions that stand and that this save is made on: the one it comes after, and the base it changes. `None`:
    /// it names neither, or a definition and not the version of it that was read.
    pub(crate) fn made_on(&self) -> Option<Vec<VersionRef>> {
        let (definition, after, base) = match self {
            SaveInput::Fields(SaveArgs {
                definition, after, ..
            })
            | SaveInput::Entries {
                definition, after, ..
            }
            | SaveInput::Blocks {
                definition, after, ..
            } => (definition, after, None),
            SaveInput::Partial {
                definition,
                after,
                template,
                ..
            } => (definition, after, template.base),
            SaveInput::Context {
                definition, after, ..
            } => (&Some(*definition), after, None),
            SaveInput::Promote { .. } => return None,
        };
        let mut on = Vec::from_iter(base);
        if let Some(definition) = *definition {
            let version = (*after)?;
            on.push(VersionRef {
                definition,
                version,
            });
        }
        (!on.is_empty()).then_some(on)
    }

    fn text(&self) -> SaveText {
        let of = |definition: &Option<Id>, after: &Option<u32>| SaveText {
            definition: *definition,
            after: *after,
            ..SaveText::default()
        };
        match self {
            SaveInput::Fields(args) => SaveText {
                fields: Some(args.fields.clone()),
                ..of(&args.definition, &args.after)
            },
            SaveInput::Partial {
                definition,
                after,
                name,
                template,
            } => SaveText {
                name: Some(name.clone()),
                template: Some(template.clone()),
                ..of(definition, after)
            },
            SaveInput::Promote { name, from_child } => SaveText {
                name: Some(name.clone()),
                from_child: Some(*from_child),
                ..SaveText::default()
            },
            SaveInput::Entries {
                definition,
                after,
                fields,
                entries,
            } => SaveText {
                fields: Some(fields.clone()),
                entries: Some(entries.clone()),
                ..of(definition, after)
            },
            SaveInput::Blocks {
                definition,
                after,
                fields,
                blocks,
            } => SaveText {
                fields: Some(fields.clone()),
                blocks: Some(blocks.clone()),
                ..of(definition, after)
            },
            SaveInput::Context {
                definition,
                after,
                context,
            } => SaveText {
                context: Some(context.clone()),
                ..of(&Some(*definition), after)
            },
        }
    }

    fn of_text(text: SaveText) -> Option<SaveInput> {
        let SaveText {
            definition,
            after,
            fields,
            name,
            template,
            from_child,
            entries,
            blocks,
            context,
        } = text;
        let said = (fields, name, template, from_child, entries, blocks);
        if let Some(context) = context {
            let alone = said == (None, None, None, None, None, None);
            let definition = definition.filter(|_| alone);
            return definition.map(|definition| SaveInput::Context {
                definition,
                after,
                context,
            });
        }
        match said {
            (Some(fields), None, None, None, None, None) => Some(SaveInput::Fields(SaveArgs {
                definition,
                after,
                fields,
            })),
            (Some(fields), None, None, None, Some(entries), None) => Some(SaveInput::Entries {
                definition,
                after,
                fields,
                entries,
            }),
            (Some(fields), None, None, None, None, Some(blocks)) => Some(SaveInput::Blocks {
                definition,
                after,
                fields,
                blocks,
            }),
            (None, Some(name), Some(template), None, None, None) => Some(SaveInput::Partial {
                definition,
                after,
                name,
                template,
            }),
            (None, Some(name), None, Some(from_child), None, None)
                if definition.is_none() && after.is_none() =>
            {
                Some(SaveInput::Promote { name, from_child })
            }
            _ => None,
        }
    }
}

impl Serialize for SaveInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            return self.text().serialize(s);
        }
        match self {
            SaveInput::Fields(args) => args.serialize(s),
            SaveInput::Partial {
                definition,
                after,
                name,
                template,
            } => (2u8, definition, after, name, template).serialize(s),
            SaveInput::Promote { name, from_child } => (3u8, name, from_child).serialize(s),
            SaveInput::Entries {
                definition,
                after,
                fields,
                entries,
            } => labels_last(s, fields, (4u8, definition, after, &**fields, entries)),
            SaveInput::Blocks {
                definition,
                after,
                fields,
                blocks,
            } => labels_last(s, fields, (5u8, definition, after, &**fields, blocks)),
            SaveInput::Context {
                definition,
                after,
                context,
            } => (6u8, definition, after, context).serialize(s),
        }
    }
}

/// `form`, and behind it the labels of the models of `fields`, where they have any.
fn labels_last<S: Serializer>(
    s: S,
    fields: &DefinitionWithEntries,
    form: impl Serialize,
) -> Result<S::Ok, S::Error> {
    match fields.labels() {
        [] => form.serialize(s),
        labels => (form, labels).serialize(s),
    }
}

impl<'de> Deserialize<'de> for SaveInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<SaveInput, D::Error> {
        if d.is_human_readable() {
            let one_form = "a save is its fields, with entries or blocks or neither, \
                            or a name with a template or with the run it is from, \
                            or a definition with a context";
            let read = SaveInput::of_text(SaveText::deserialize(d)?);
            return read.ok_or_else(|| D::Error::custom(one_form));
        }
        // As many fields as the longest form has: the last of it, the labels, is read only where bytes are left.
        d.deserialize_tuple(6, SaveBytes)
    }
}

/// The next field of a form read from bytes.
fn next<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(seq: &mut A) -> Result<T, A::Error> {
    seq.next_element()?
        .ok_or_else(|| A::Error::custom("the form ends before its last field"))
}

/// The fields a form gave, with the labels of their models: the one field left to read, unless the form ends before it.
fn with_labels<'de, A: SeqAccess<'de>>(
    seq: &mut A,
    fields: Definition,
) -> Result<DefinitionWithEntries, A::Error> {
    // Postcard's slice reader gives no hint when fewer bytes are left than fields: for one field, none at all.
    if seq.size_hint().is_none() {
        return Ok(fields.into());
    }
    let labels: Vec<EntryLabel> = next(seq)?;
    DefinitionWithEntries::labelled(fields, labels)
        .ok_or_else(|| A::Error::custom("expected one label for each model"))
}

struct SaveBytes;

impl<'de> Visitor<'de> for SaveBytes {
    type Value = SaveInput;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a save of a definition")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<SaveInput, A::Error> {
        let seq = &mut seq;
        Ok(match next::<u8, _>(seq)? {
            // The byte of the old form's first `Option`.
            some @ (0 | 1) => SaveInput::Fields(SaveArgs {
                definition: if some == 1 { Some(next(seq)?) } else { None },
                after: next(seq)?,
                fields: next(seq)?,
            }),
            2 => SaveInput::Partial {
                definition: next(seq)?,
                after: next(seq)?,
                name: next(seq)?,
                template: next(seq)?,
            },
            3 => SaveInput::Promote {
                name: next(seq)?,
                from_child: next(seq)?,
            },
            4 => {
                let (definition, after, fields) = (next(seq)?, next(seq)?, next(seq)?);
                SaveInput::Entries {
                    definition,
                    after,
                    entries: next(seq)?,
                    fields: with_labels(seq, fields)?,
                }
            }
            5 => {
                let (definition, after, fields) = (next(seq)?, next(seq)?, next(seq)?);
                SaveInput::Blocks {
                    definition,
                    after,
                    blocks: next(seq)?,
                    fields: with_labels(seq, fields)?,
                }
            }
            6 => SaveInput::Context {
                definition: next(seq)?,
                after: next(seq)?,
                context: next(seq)?,
            },
            _ => return Err(A::Error::custom("no form of a save has this tag")),
        })
    }
}

/// `agentdef.list` in both its forms: the old one, and (tag 2, or `usable` as text) the definitions a launch at this
/// place can take its content from: on, not retired, shown to the caller, and expanding whole there. Then `words` is a
/// name to the letter or a selector, and one whose name another has too is listed by its selector ([`selector`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListInput {
    pub args: ListArgs,
    pub usable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListText {
    words: Option<String>,
    #[serde(default)]
    with_retired: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    usable: bool,
}

impl Serialize for ListInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let ListArgs {
            words,
            with_retired,
        } = &self.args;
        if s.is_human_readable() {
            return ListText {
                words: words.clone(),
                with_retired: *with_retired,
                usable: self.usable,
            }
            .serialize(s);
        }
        match self.usable {
            false => self.args.serialize(s),
            true => (2u8, words, with_retired, true).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for ListInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ListInput, D::Error> {
        if d.is_human_readable() {
            let ListText {
                words,
                with_retired,
                usable,
            } = ListText::deserialize(d)?;
            let args = ListArgs {
                words,
                with_retired,
            };
            return Ok(ListInput { args, usable });
        }
        d.deserialize_tuple(4, ListBytes)
    }
}

struct ListBytes;

impl<'de> Visitor<'de> for ListBytes {
    type Value = ListInput;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of definitions")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ListInput, A::Error> {
        let seq = &mut seq;
        let tag = next::<u8, _>(seq)?;
        let words = match tag {
            0 => None,
            1 => Some(next(seq)?),
            2 => next(seq)?,
            _ => return Err(A::Error::custom("no form of a list has this tag")),
        };
        let args = ListArgs {
            words,
            with_retired: next(seq)?,
        };
        let usable = if tag == 2 { next(seq)? } else { false };
        Ok(ListInput { args, usable })
    }
}

/// What names a definition whatever others are called: `@` and its whole id in hex.
pub fn selector(definition: &Id) -> String {
    format!("@{}", definition.to_hex())
}

/// One exact cut saved under a label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutSeen {
    pub cut: Cut,
    /// The act that saved it: its receipt names the same.
    pub act: Id,
    pub saved_by: Id,
    pub saved_at: Moment,
}

/// What `agentdef.resolve` answers: to the first three questions and to `InspectCut` an `Option<Resolved>` and nothing
/// around it (`None`: a run started before a launch recorded what it ran on), to the others under a tag of their own.
/// So is a launch that changes the view its child is given: the bytes of every other one are what they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveAnswer {
    Resolved(Option<Resolved>),
    /// Tag 2.
    Cuts(Vec<CutSeen>),
    /// Tag 3.
    Blocks(Vec<Block>),
    /// Tag 4 ([`IN_CONTEXT`]).
    InContext(Box<ResolvedInContext>),
}

impl ResolveAnswer {
    /// What a launch runs on, with what it changes of the view.
    pub(crate) fn of(resolved: Resolved, context: Option<ForkedContext>) -> ResolveAnswer {
        match context {
            Some(context) => {
                ResolveAnswer::InContext(Box::new(ResolvedInContext { resolved, context }))
            }
            None => ResolveAnswer::Resolved(Some(resolved)),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum AnswerText {
    Cuts { cuts: Vec<CutSeen> },
    Blocks { blocks: Vec<Block> },
    InContext(Box<ResolvedInContext>),
    Resolved(Option<Resolved>),
}

impl Serialize for ResolveAnswer {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            let text = match self.clone() {
                ResolveAnswer::Resolved(resolved) => AnswerText::Resolved(resolved),
                ResolveAnswer::Cuts(cuts) => AnswerText::Cuts { cuts },
                ResolveAnswer::Blocks(blocks) => AnswerText::Blocks { blocks },
                ResolveAnswer::InContext(answer) => AnswerText::InContext(answer),
            };
            return text.serialize(s);
        }
        match self {
            ResolveAnswer::Resolved(resolved) => resolved.serialize(s),
            ResolveAnswer::Cuts(cuts) => (2u8, cuts).serialize(s),
            ResolveAnswer::Blocks(blocks) => (3u8, blocks).serialize(s),
            ResolveAnswer::InContext(answer) => (IN_CONTEXT, answer).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for ResolveAnswer {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ResolveAnswer, D::Error> {
        if d.is_human_readable() {
            return Ok(match AnswerText::deserialize(d)? {
                AnswerText::Resolved(resolved) => ResolveAnswer::Resolved(resolved),
                AnswerText::Cuts { cuts } => ResolveAnswer::Cuts(cuts),
                AnswerText::Blocks { blocks } => ResolveAnswer::Blocks(blocks),
                AnswerText::InContext(answer) => ResolveAnswer::InContext(answer),
            });
        }
        d.deserialize_tuple(2, AnswerBytes)
    }
}

struct AnswerBytes;

impl<'de> Visitor<'de> for AnswerBytes {
    type Value = ResolveAnswer;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("what a definition resolves to")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ResolveAnswer, A::Error> {
        let seq = &mut seq;
        Ok(match next::<u8, _>(seq)? {
            0 => ResolveAnswer::Resolved(None),
            1 => ResolveAnswer::Resolved(Some(next(seq)?)),
            2 => ResolveAnswer::Cuts(next(seq)?),
            3 => ResolveAnswer::Blocks(next(seq)?),
            IN_CONTEXT => ResolveAnswer::InContext(next(seq)?),
            _ => return Err(A::Error::custom("no answer has this tag")),
        })
    }
}
