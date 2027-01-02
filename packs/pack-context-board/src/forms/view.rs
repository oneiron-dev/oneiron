//! The forms of the board's VIEWS: what a caller that knows them says beside the plain form of a verb, and what
//! such a call alone is answered.
//!
//! A call that says nothing of a view has the bytes it always had, and so has its answer. A call that does has the
//! same bytes and its late part after them ([`BuildCall`], [`LayoutCall`], [`FrameReadCall`]); only the answer of a
//! build, a peek or a read that was asked so has one ([`FrameAnswer`]). By name (JSON) the late part is one more
//! field.
//!
//! No form here copies a type of the core: a block, an edit of one, and why a field is as it is are those of
//! `core_pack_api::definition`.

use super::{BuildArgs, Cut, Delta, Frame, FrameRef, FrameSection, LayoutEdit, LayoutEdits, Part};
use crate::facet_overlay::BoardFacetOverlay;
use core_pack_api::DecidedAt;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::definition::{
    self, BlockId, DefinitionDigest, Edit, LeftOut, PlannedBlock, PlannedValue, Reason, Reference,
    ReferenceRead, Size, Sparse,
};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::marker::PhantomData;

// ---------------------------------------------------------------------------------------------
// What a caller says
// ---------------------------------------------------------------------------------------------

/// Which of the board's two views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Select {
    /// What an agent sees before a turn (`board.turn`).
    #[default]
    Turn,
    /// What is asked when work starts (`board.start`): the answer is a [`StartPlan`]. A peek alone selects it.
    Start,
}

/// What a build or a peek is asked beside its plain arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAsked {
    pub select: Select,
    /// Answer why the view is as it is ([`FrameMore::derivation`]).
    pub explain: bool,
    /// The window of the model that will read the frame; `None`: not known, so that a share of it is no amount.
    pub window: Option<Window>,
    /// The number of the turn, the first is 1; `None`: a block that names turns is shown as in the first.
    pub turn: Option<u64>,
    /// When the turn this frame is for was opened. A peek that names it is the one its model call is made with: it
    /// shows the edits made before that moment, as a build of that turn does. A peek without it shows none that wait.
    pub opened: Option<Moment>,
    /// A definition laid over the reader's own view, for this call alone.
    pub template: Option<Reference>,
    /// What this call says of the view, over everything else.
    pub call: Sparse,
    /// The facet of the reader the frame is for. It only takes away: of the memories recalled it is shown its own and, as
    /// its sharing says, its person's, and never a sibling's. Its frames are its own, and none is told as a delta: the
    /// base may be another facet's.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "none_at_the_end"
    )]
    pub facet: Option<BoardFacetOverlay>,
}

/// Bytes from before this last field was there end where it would begin. Only an end reads as none: a facet that does
/// not read would otherwise be answered as no facet, with all that it may not be shown.
fn none_at_the_end<'de, D: Deserializer<'de>>(
    from: D,
) -> Result<Option<BoardFacetOverlay>, D::Error> {
    if from.is_human_readable() {
        return Option::deserialize(from);
    }
    struct Last;
    impl<'de> Visitor<'de> for Last {
        type Value = Option<BoardFacetOverlay>;
        fn expecting(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            to.write_str("a facet, or the end")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Self::Value, A::Error> {
            match parts.next_element::<u8>().ok().flatten() {
                None | Some(0) => Ok(None),
                Some(1) => parts.next_element(),
                Some(_) => Err(A::Error::custom("a byte that begins no facet")),
            }
        }
    }
    from.deserialize_tuple(2, Last)
}

/// The window a frame is fitted for, and whose it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub tokens: u64,
    /// The offer that will be asked, as the router names it.
    pub offer: String,
}

/// Edits of a view, by the ids of its blocks, beside those of the layout. The first makes the view the reader's own:
/// a document of the reader's that starts as the preset does. They wait for the next turn, as every edit here does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewEdits {
    #[serde(default)]
    pub select: Select,
    pub edits: Vec<Edit>,
}

/// What a read of a frame is asked beside the frame: the record of why it was as it was, made when it was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Explain {
    /// Of the kept frame `FrameRef::frame`.
    Frame,
    /// Of what this step of the reader's own agent run `FrameRef::run` was sent. Such a frame was shown to one model
    /// call and stands in that call's record alone, so it has no id, and `FrameRef::frame` is not read.
    Step(u64),
}

// ---------------------------------------------------------------------------------------------
// What it is answered
// ---------------------------------------------------------------------------------------------

/// What an answer holds beside the frame.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameMore {
    /// The blocks that stand before the talk, rendered; empty: none do. The frame's own texts then hold the others.
    pub prefix_text: String,
    pub start: Option<StartPlan>,
    /// Every row the view was made from: the sources of whatever its text is put into.
    pub sources: Vec<RowKey>,
    /// Why the view is as it is, where the call asked. It stands last, so that one who keeps it keeps the bytes that
    /// are left.
    pub derivation: Option<Derivation>,
}

/// The start view, asked as its reader: the answers to its questions, and what a start may carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartPlan {
    pub slots: Vec<StartSlot>,
    /// How many of the ranked rows a start carries.
    pub count: i64,
    /// The most bytes of all it carries.
    pub bytes: i64,
    pub fit: Value,
    pub ranking: Value,
    pub labels_min: i64,
}

/// One question of a start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSlot {
    pub block: BlockId,
    /// The read it asks; `None`: it is a program or words.
    pub read: Option<Name>,
    pub state: BlockState,
    /// What the read answered, in its own output form; empty where it did not.
    pub output: Vec<u8>,
}

/// Why a view was as it was: made with it, kept with it, and never made again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Derivation {
    /// The kind of the view.
    pub view: Name,
    pub reader: Id,
    pub run: Id,
    pub step: Id,
    pub at: Moment,
    /// The fingerprint of all it was resolved from and came to.
    pub digest: DefinitionDigest,
    pub room: RoomSeen,
    pub blocks: Vec<BlockSeen>,
    /// The typed values the view was drawn by, each with who said it.
    pub values: Vec<PlannedValue>,
    pub references: Vec<ReferenceRead>,
    /// What was said of the view and could not be followed.
    pub left_out: Vec<LeftOut>,
    /// The values set by the names these fields had as Settings, each a version of the preset.
    pub scoped: Vec<ScopedEdit>,
    pub render: RenderSeen,
}

/// The room of the whole view. A share is taken of the window once, and what is past a whole token is dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSeen {
    pub window: Option<Window>,
    /// What was asked for the whole view, and who asked it.
    pub asked: Option<Size>,
    pub reason: Option<Reason>,
    /// The tokens of that.
    pub tokens: u64,
    /// It is a share of a window that is not known: `tokens` is what the preset gives.
    pub window_unknown: bool,
    /// The blocks' own sizes, which stand beside a total nobody but the preset or a Setting says.
    pub beside: u64,
    pub ceiling: Option<Ceiling>,
    /// What the caller asked for (`BuildArgs::budget_tokens`): less, or more where nobody set a total.
    pub caller: Option<u32>,
    /// The cap that held.
    pub cap: u32,
}

/// A ceiling in force, and what it made of the whole view's room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ceiling {
    pub key: Name,
    pub most: u64,
    /// Every place that set it, with the signed acts that did.
    pub by: Vec<DecidedAt>,
    pub before: u64,
    pub after: u64,
}

/// A field of the preset set by the name it had as a Setting: the version that made of the preset, and who set it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedEdit {
    pub key: Name,
    pub cut: definition::Cut,
    pub by: DecidedAt,
}

/// One block as it was shown, or was not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockSeen {
    /// Its path, its source, its asked and effective size, and of each field who said it and what ceiling cut it.
    pub planned: PlannedBlock,
    pub state: BlockState,
    pub sized_by: SizedBy,
    /// Every row it was made from.
    pub sources: Vec<RowKey>,
    /// The rows it holds for this reader, those of them it was drawn from, and the lines shown.
    pub total: u64,
    pub read: u32,
    pub lines: u32,
    /// What it would count shown whole, and what it counts as shown.
    pub whole_tokens: u32,
    pub tokens: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockState {
    Included,
    /// One line stands for it.
    Folded,
    /// So many of its lines are not shown: its room or the view's had no more.
    Cut {
        lines: u32,
    },
    Omitted(WhyOmitted),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyOmitted {
    /// It is not for this turn, or what it waits for does not hold.
    NotNow,
    /// There is nothing in it for this reader.
    Nothing,
    /// It asks the section of a pack, and nobody named one.
    NoFiller,
    /// The pack that was asked for its section gave none by the rules of the port, or is not here.
    NoSection,
    /// Its read or its program was refused, with the word.
    Refused(Name),
    /// What it asks with, or what it was answered, does not read.
    Unreadable,
}

/// Whose room a block is kept to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SizedBy {
    /// Its own (`PlannedBlock::size`). `rounded_down`: the share came to a part of a token more.
    Own { rounded_down: bool },
    /// It says none: it shares the view's.
    View,
    /// It is a share of a window that is not known: it shares the view's.
    WindowUnknown,
}

/// The render: how often it was made until its own line of cuts was true, and what that came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderSeen {
    pub renders: u32,
    pub text_hash: Id,
    pub tokens: u32,
    pub cut: Cut,
}

// ---------------------------------------------------------------------------------------------
// A late part after a plain form
// ---------------------------------------------------------------------------------------------

/// The byte after a plain form that says its late part follows.
const FOLLOWS: u8 = 1;

/// Reads the bytes of a plain form, alone or with its late part after it.
struct PlainThenLate<P, L>(PhantomData<(P, L)>);

impl<'de, P: Deserialize<'de>, L: Deserialize<'de>> Visitor<'de> for PlainThenLate<P, L> {
    type Value = (P, Option<L>);

    fn expecting(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str("a plain form, alone or with its late part")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Self::Value, A::Error> {
        let plain = parts.next_element()?;
        let plain = plain.ok_or_else(|| A::Error::custom("the plain form is not there"))?;
        // The bytes end here where the call says nothing of a view.
        match parts.next_element::<u8>().ok().flatten() {
            None => Ok((plain, None)),
            Some(FOLLOWS) => {
                let late = parts.next_element()?;
                let late = late.ok_or_else(|| A::Error::custom("its late part is not there"))?;
                Ok((plain, Some(late)))
            }
            Some(_) => Err(A::Error::custom("a byte past the plain form")),
        }
    }
}

/// A plain form with an optional late part beside it. As bytes: the plain form's own, to the byte, and after them,
/// only where there is a late part, [`FOLLOWS`] and the part. By name (JSON): the plain form's fields, and one more
/// where there is a late part.
macro_rules! with_a_late_part {
    (
        $(#[$about:meta])*
        $form:ident: $plain:ident { $($field:ident: $of:ty),+ $(,)? }, $late:ident: $part:ident
    ) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $form {
            pub plain: $plain,
            pub $late: Option<$part>,
        }

        impl From<$plain> for $form {
            fn from(plain: $plain) -> $form {
                $form { plain, $late: None }
            }
        }

        const _: () = {
            #[derive(Serialize, Deserialize)]
            struct ByName {
                $($field: $of,)+
                #[serde(default, skip_serializing_if = "Option::is_none")]
                $late: Option<$part>,
            }

            impl Serialize for $form {
                fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                    let $form { plain, $late } = self;
                    if to.is_human_readable() {
                        let ($plain { $($field),+ }, $late) = (plain.clone(), $late.clone());
                        return ByName { $($field,)+ $late }.serialize(to);
                    }
                    let mut parts = to.serialize_tuple(if $late.is_some() { 3 } else { 1 })?;
                    parts.serialize_element(plain)?;
                    if let Some(late) = $late {
                        parts.serialize_element(&FOLLOWS)?;
                        parts.serialize_element(late)?;
                    }
                    parts.end()
                }
            }

            impl<'de> Deserialize<'de> for $form {
                fn deserialize<D: Deserializer<'de>>(from: D) -> Result<$form, D::Error> {
                    if from.is_human_readable() {
                        let ByName { $($field,)+ $late } = ByName::deserialize(from)?;
                        return Ok($form { plain: $plain { $($field),+ }, $late });
                    }
                    let parts = PlainThenLate::<$plain, $part>(PhantomData);
                    let (plain, $late) = from.deserialize_tuple(3, parts)?;
                    Ok($form { plain, $late })
                }
            }
        };
    };
}

with_a_late_part! {
    /// `board.frame.build` and `board.frame.peek`: [`BuildArgs`], alone or with what is asked of the view.
    BuildCall: BuildArgs {
        run: Id,
        step: Id,
        turn: Option<RowKey>,
        part: Part,
        message: Option<String>,
        budget_tokens: Option<u32>,
        base: Option<Id>,
        filler: Option<Name>,
    }, view: ViewAsked
}

with_a_late_part! {
    /// What a build, a peek and a read answer: [`Frame`], and more where the call asked of the view.
    FrameAnswer: Frame {
        frame: Option<Id>,
        none: bool,
        sections: Vec<FrameSection>,
        state_text: String,
        query_text: Option<String>,
        text_hash: Id,
        delta: Option<Delta>,
        budget_tokens: u32,
        rendered_tokens: u32,
        cut: Cut,
    }, view: FrameMore
}

with_a_late_part! {
    /// `board.layout.set`: [`LayoutEdits`], alone or with edits of a view.
    LayoutCall: LayoutEdits { edits: Vec<LayoutEdit> }, view: ViewEdits
}

with_a_late_part! {
    /// `board.frame.read` and `board.frame.drop`: [`FrameRef`], for a read alone or with [`Explain`].
    FrameReadCall: FrameRef { run: Id, frame: Id }, explain: Explain
}
