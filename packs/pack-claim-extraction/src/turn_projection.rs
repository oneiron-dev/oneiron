// PORTED FROM crates/oneiron/src/dreamer_consolidation/turn_text.rs @ fc850abbb26
//! The exact text of one turn as a reading sees it, with who said each piece (lines 1 to 22, 56 to 95, 119 to 320
//! and 737 to 771 of the old file). A turn that carries its own text is read exactly as stored, even when empty.
//! A turn without it (a witnessed turn) takes its text from its message children: the visible, final rows of the
//! turn's own author bucket, ordered by `(order, id)` and joined with exactly `"\n"`, never trimmed. `system`
//! interleave never enters it, and a row of another bucket refuses the turn instead of being read as its speaker.
//! A range cited over the text is kept as the message-local slices it covers, so a citation names its words after
//! the turn's other rows move. The reads (which children are live, final, readable; their revisions and source
//! speakers, FIX 15412) are the spine's; this module takes their values.

use std::collections::BTreeMap;

/// The author bucket of interleaved system rows, which never enter a turn's words.
pub const SYSTEM_AUTHOR: &str = "system";

/// One message child as read: its author bucket, its words, whether it is visible, whether its words are final
/// (committed whole, or its stream ended `Final`), and its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageWords<Id> {
    pub id: Id,
    pub author: String,
    pub content: String,
    pub visible: bool,
    pub final_words: bool,
    pub order: u64,
}

/// What a reading pins of one message: its revision, its document frontier, its source attribution and the one
/// person its source names as speaker (FIX 15412), each as the spine read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePin<Id> {
    pub revision: [u8; 32],
    pub frontier: Option<Vec<u8>>,
    pub attribution: Option<[u8; 32]>,
    pub speaker: Option<Id>,
}

/// One message-local slice behind a range of a witnessed turn's text, at the revision it was read at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSpan<Id> {
    pub message: Id,
    pub start: usize,
    pub end: usize,
    pub revision: [u8; 32],
    pub frontier: Option<Vec<u8>>,
    pub attribution: Option<[u8; 32]>,
}

/// Why a turn's text cannot be read or cited.
pub const MIXED_BUCKETS: &str = "witnessed turn mixes author buckets";
pub const LAYOUT_OUT_OF_ORDER: &str = "projected message layout is out of order";
pub const NOT_PINNED: &str = "projected message is not pinned";
pub const RANGE_NAMES_NO_WORDS: &str = "evidence range names no message text";

/// The text of one turn: its words, the pins of its message children (`None` for a turn with its own text), and
/// where each projected message sits in the text: `(id, offset, len)` in text order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnText<Id: Ord> {
    text: Option<String>,
    messages: Option<BTreeMap<Id, MessagePin<Id>>>,
    layout: Vec<(Id, usize, usize)>,
}

impl<Id: Ord + Clone> TurnText<Id> {
    /// A turn that carries its own text, read exactly as stored.
    #[must_use]
    pub fn inline(text: String) -> Self {
        Self {
            text: Some(text),
            messages: None,
            layout: Vec::new(),
        }
    }

    /// A witnessed turn's text projected from its children's words under the turn's own author `bucket`, with
    /// the pins of its whole live child set.
    ///
    /// # Errors
    ///
    /// [`MIXED_BUCKETS`] when a non-system row of another bucket is among the children.
    pub fn witnessed(
        bucket: &str,
        children: Vec<MessageWords<Id>>,
        pins: BTreeMap<Id, MessagePin<Id>>,
    ) -> Result<Self, &'static str> {
        let mut visible = Vec::new();
        for message in children {
            if message.author == SYSTEM_AUTHOR {
                continue;
            }
            if message.author != bucket {
                return Err(MIXED_BUCKETS);
            }
            if message.visible && message.final_words {
                visible.push((message.order, message.id, message.content));
            }
        }
        if visible.is_empty() {
            return Ok(Self {
                text: None,
                messages: Some(pins),
                layout: Vec::new(),
            });
        }
        visible.sort_unstable_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut text = String::new();
        let mut layout = Vec::with_capacity(visible.len());
        for (index, (_, id, content)) in visible.into_iter().enumerate() {
            if index != 0 {
                text.push('\n');
            }
            layout.push((id, text.len(), content.len()));
            text.push_str(&content);
        }
        Ok(Self {
            text: Some(text),
            messages: Some(pins),
            layout,
        })
    }

    /// The words, when the turn has any.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Where each projected message sits in the text: its id, the byte offset its words start at and their length.
    #[must_use]
    pub fn message_places(&self) -> &[(Id, usize, usize)] {
        &self.layout
    }

    /// The words piece by piece, as they read: each projected message's words with its id, or the turn's own
    /// words alone (`None`). The `"\n"` joins belong to no piece.
    ///
    /// # Errors
    ///
    /// [`LAYOUT_OUT_OF_ORDER`] for a layout that does not cut the text.
    pub fn pieces(&self) -> Result<Vec<(Option<&Id>, &str)>, &'static str> {
        let Some(text) = self.text.as_deref() else {
            return Ok(Vec::new());
        };
        if self.messages.is_none() {
            return Ok(vec![(None, text)]);
        }
        self.layout
            .iter()
            .map(|(message, offset, len)| {
                text.get(*offset..offset + len)
                    .map(|words| (Some(message), words))
                    .ok_or(LAYOUT_OUT_OF_ORDER)
            })
            .collect()
    }

    /// The one person the source names as the speaker of every projected message (FIX 15412); `None` for a turn
    /// with its own text, or one whose projected messages name no one or different people.
    #[must_use]
    pub fn source_speaker(&self) -> Option<&Id> {
        let pins = self.messages.as_ref()?;
        let mut speakers = self
            .layout
            .iter()
            .map(|(id, _, _)| pins.get(id).and_then(|pin| pin.speaker.as_ref()));
        let first = speakers.next()??;
        speakers
            .all(|speaker| speaker == Some(first))
            .then_some(first)
    }

    /// The message-local slices a byte range of the text covers (the whole text when `range` is `None`), each at
    /// the revision it was read at. A turn with its own text has none.
    ///
    /// # Errors
    ///
    /// [`RANGE_NAMES_NO_WORDS`] for a range covering no message byte (only the joins); [`NOT_PINNED`].
    pub fn spans(
        &self,
        range: Option<(usize, usize)>,
    ) -> Result<Vec<MessageSpan<Id>>, &'static str> {
        let Some(pins) = &self.messages else {
            return Ok(Vec::new());
        };
        let (start, end) = range.unwrap_or((0, self.text.as_ref().map_or(0, String::len)));
        let mut spans = Vec::new();
        for (message, offset, len) in &self.layout {
            let (from, to) = (start.max(*offset), end.min(offset + len));
            if from >= to {
                continue;
            }
            let pin = pins.get(message).ok_or(NOT_PINNED)?;
            spans.push(MessageSpan {
                message: message.clone(),
                start: from - offset,
                end: to - offset,
                revision: pin.revision,
                frontier: pin.frontier.clone(),
                attribution: pin.attribution,
            });
        }
        if range.is_some() && spans.is_empty() {
            return Err(RANGE_NAMES_NO_WORDS);
        }
        Ok(spans)
    }

    /// The text as a reader reads it for whom `mask` reads a piece other than as stored (`None`: as stored), with
    /// the joins as they are. The layout moves with the pieces and the pins stay, so [`Self::spans`] of the copy
    /// names slices of each message's words as that reader reads them. `None` when every piece reads as stored.
    ///
    /// # Errors
    ///
    /// [`LAYOUT_OUT_OF_ORDER`] for a layout that does not cut the text in order.
    pub fn masked_by(
        &self,
        mask: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, &'static str> {
        let Some(text) = self.text.as_deref() else {
            return Ok(None);
        };
        if self.messages.is_none() {
            return Ok(mask(text).map(Self::inline));
        }
        let cut = |range: std::ops::Range<usize>| text.get(range).ok_or(LAYOUT_OUT_OF_ORDER);
        let mut shown = String::with_capacity(text.len());
        let mut layout = Vec::with_capacity(self.layout.len());
        let (mut at, mut changed) = (0, false);
        for (message, offset, len) in &self.layout {
            shown.push_str(cut(at..*offset)?);
            let words = cut(*offset..offset + len)?;
            let piece = match mask(words) {
                Some(masked) => {
                    changed = true;
                    masked
                }
                None => words.to_owned(),
            };
            layout.push((message.clone(), shown.len(), piece.len()));
            shown.push_str(&piece);
            at = offset + len;
        }
        shown.push_str(cut(at..text.len())?);
        Ok(changed.then(|| Self {
            text: Some(shown),
            messages: self.messages.clone(),
            layout,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(
        id: &'static str,
        author: &str,
        content: &str,
        order: u64,
    ) -> MessageWords<&'static str> {
        MessageWords {
            id,
            author: author.to_owned(),
            content: content.to_owned(),
            visible: true,
            final_words: true,
            order,
        }
    }

    fn pin(speaker: Option<&'static str>) -> MessagePin<&'static str> {
        MessagePin {
            revision: [7; 32],
            frontier: None,
            attribution: None,
            speaker,
        }
    }

    fn pins(
        ids: &[&'static str],
        speaker: Option<&'static str>,
    ) -> BTreeMap<&'static str, MessagePin<&'static str>> {
        ids.iter().map(|id| (*id, pin(speaker))).collect()
    }

    /// Visible final rows of the turn's bucket, by (order, id), joined by one newline, never trimmed.
    #[test]
    fn a_witnessed_turn_joins_its_own_buckets_final_visible_rows_in_order() {
        let mut hidden = words("m-hidden", "user", "hidden", 0);
        hidden.visible = false;
        let mut streaming = words("m-stream", "user", "half a rep", 1);
        streaming.final_words = false;
        let children = vec![
            words("m-b", "user", " second ", 2),
            words("m-sys", "system", "interleave", 0),
            words("m-a", "user", "first", 2),
            hidden,
            streaming,
        ];
        let turn = TurnText::witnessed("user", children, pins(&["m-a", "m-b"], None)).unwrap();
        assert_eq!(turn.text(), Some("first\n second "));
        assert_eq!(turn.message_places(), &[("m-a", 0, 5), ("m-b", 6, 8)]);
        assert_eq!(
            turn.pieces().unwrap(),
            vec![(Some(&"m-a"), "first"), (Some(&"m-b"), " second ")]
        );
        assert_eq!(
            TurnText::witnessed(
                "user",
                vec![words("m-c", "companion", "x", 0)],
                BTreeMap::new()
            ),
            Err(MIXED_BUCKETS)
        );
        assert_eq!(
            TurnText::<&str>::witnessed("user", vec![], BTreeMap::new())
                .unwrap()
                .text(),
            None
        );
        assert_eq!(
            TurnText::<&str>::inline(String::new()).pieces().unwrap(),
            vec![(None, "")]
        );
    }

    /// A citation is kept as message-local slices; a range over the joins alone names no words.
    #[test]
    fn a_cited_range_becomes_message_local_slices_and_the_join_alone_names_nothing() {
        let turn = TurnText::witnessed(
            "user",
            vec![
                words("m-a", "user", "first", 0),
                words("m-b", "user", "second", 1),
            ],
            pins(&["m-a", "m-b"], None),
        )
        .unwrap();
        let spans = turn.spans(Some((3, 9))).unwrap();
        assert_eq!(
            spans
                .iter()
                .map(|s| (s.message, s.start, s.end))
                .collect::<Vec<_>>(),
            vec![("m-a", 3, 5), ("m-b", 0, 3)]
        );
        assert_eq!(turn.spans(Some((5, 6))), Err(RANGE_NAMES_NO_WORDS));
        assert_eq!(turn.spans(None).unwrap().len(), 2);
        let unpinned = TurnText::witnessed(
            "user",
            vec![words("m-a", "user", "first", 0)],
            BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(unpinned.spans(None), Err(NOT_PINNED));
        assert_eq!(
            TurnText::<&str>::inline("own".into())
                .spans(Some((0, 3)))
                .unwrap(),
            vec![]
        );
    }

    /// FIX 15412: one source speaker only when every projected message names the same person.
    #[test]
    fn the_source_speaker_is_one_person_named_by_every_projected_message() {
        let children = || {
            vec![
                words("m-a", "counterparty", "hi", 0),
                words("m-b", "counterparty", "there", 1),
            ]
        };
        let same = TurnText::witnessed(
            "counterparty",
            children(),
            pins(&["m-a", "m-b"], Some("person-1")),
        )
        .unwrap();
        assert_eq!(same.source_speaker(), Some(&"person-1"));
        let mut mixed = pins(&["m-a", "m-b"], Some("person-1"));
        mixed.insert("m-b", pin(Some("person-2")));
        assert_eq!(
            TurnText::witnessed("counterparty", children(), mixed)
                .unwrap()
                .source_speaker(),
            None
        );
        let mut one_unnamed = pins(&["m-a", "m-b"], Some("person-1"));
        one_unnamed.insert("m-b", pin(None));
        assert_eq!(
            TurnText::witnessed("counterparty", children(), one_unnamed)
                .unwrap()
                .source_speaker(),
            None
        );
        assert_eq!(TurnText::<&str>::inline("x".into()).source_speaker(), None);
    }

    /// A reader's mask moves the layout with the pieces, keeps the joins and the pins; no change is `None`.
    #[test]
    fn a_masked_copy_moves_its_layout_with_the_pieces_and_keeps_the_joins() {
        let turn = TurnText::witnessed(
            "user",
            vec![
                words("m-a", "user", "call Kai", 0),
                words("m-b", "user", "ok", 1),
            ],
            pins(&["m-a", "m-b"], None),
        )
        .unwrap();
        let masked = turn
            .masked_by(|w| w.contains("Kai").then(|| w.replace("Kai", "[a person]")))
            .unwrap()
            .unwrap();
        assert_eq!(masked.text(), Some("call [a person]\nok"));
        assert_eq!(masked.message_places(), &[("m-a", 0, 15), ("m-b", 16, 2)]);
        assert_eq!(masked.spans(Some((16, 18))).unwrap()[0].message, "m-b");
        assert_eq!(turn.masked_by(|_| None).unwrap(), None);
        assert_eq!(
            TurnText::<&str>::inline("Kai".into())
                .masked_by(|_| Some("x".into()))
                .unwrap()
                .unwrap()
                .text(),
            Some("x")
        );
    }
}
