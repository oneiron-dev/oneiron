//! Whose words stand on the turns already served to this act, judged before any header cut: the
//! Owner's own turns, and what a bound relay carried into the room for him from his phone.

use super::Call;
use crate::body::relay::{BindingRow, RelayBinding, binding_key};
use crate::forms::{End, RelayEvidence, RelayKind, TurnMark, TurnSeen, WordSource, opens_carried};
use crate::kept_forms::{conversation_of, conversation_prefix_of, turn_row_key_in};
use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::ConversationId;
use core_pack_api::rows::store::{RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// Reusable Owner-word classifier for a page or streaming wake scan: probes `RELAY_EVIDENCE`
/// once per room and caches decoded `RelayBinding` rows across turns.
pub(crate) struct OwnerWordsJudge {
    lead: Id,
    owners: Option<Vec<Id>>,
    convs: BTreeMap<Id, ConversationId>,
    relay_rooms: BTreeMap<Id, bool>,
    bindings: BTreeMap<(Id, Id), Option<RelayBinding>>,
}

impl OwnerWordsJudge {
    pub(crate) fn new(call: &Call<'_>, lead: Id) -> Self {
        Self {
            lead,
            owners: call.core.owners().ok(),
            convs: BTreeMap::new(),
            relay_rooms: BTreeMap::new(),
            bindings: BTreeMap::new(),
        }
    }

    pub(crate) fn is_owner(&self, author: Id) -> bool {
        self.owners
            .as_deref()
            .is_some_and(|owners| owners.contains(&author))
    }

    fn conv_for(&mut self, room: Id) -> ConversationId {
        *self
            .convs
            .entry(room)
            .or_insert_with(|| conversation_of(room))
    }

    fn room_has_relay(&mut self, call: &Call<'_>, room: Id) -> bool {
        if let Some(&has) = self.relay_rooms.get(&room) {
            return has;
        }
        let conv = self.conv_for(room);
        let prefix = conversation_prefix_of(conv);
        let end = super::prefix_upper_bound(&prefix);
        let has = !call
            .view
            .scan_range(&kinds::RELAY_EVIDENCE, &prefix, end.as_deref(), 1)
            .is_empty();
        self.relay_rooms.insert(room, has);
        has
    }

    /// Cheap turn-header prefilter: whether `turn` can possibly carry Owner words for `self.lead`.
    pub(crate) fn might_be_owner(&mut self, call: &Call<'_>, turn: &crate::forms::Turn) -> bool {
        let Some(owners) = self.owners.as_deref() else {
            return false;
        };
        if turn.author == self.lead
            || !(turn.addressed_to.is_empty() || turn.addressed_to.contains(&self.lead))
            || !matches!(turn.mark, None | Some(TurnMark::HostEnded))
            || turn.asks_again.is_some()
        {
            return false;
        }
        owners.contains(&turn.author) || self.room_has_relay(call, turn.room)
    }

    /// How an Owner speaks in `(room, turn_id, author)`: carried by a relay (`Some(true)`),
    /// directly signed (`Some(false)`), or not an Owner (`None`).
    /// The evidence is asked first: a relay made an Owner since has still not signed what it carried.
    fn through_a_relay(
        &mut self,
        call: &Call<'_>,
        room: Id,
        turn_id: Id,
        author: Id,
    ) -> Option<bool> {
        let has_relay = self.room_has_relay(call, room);
        if !has_relay {
            return self.is_owner(author).then_some(false);
        }
        let conv = self.conv_for(room);
        let key = RowKey::new(kinds::RELAY_EVIDENCE, turn_row_key_in(conv, turn_id).key);
        let Some(row) = call.view.get(&key) else {
            return self.is_owner(author).then_some(false);
        };
        let proof: RelayEvidence = row.read_in_form().ok()?;
        let bound = self
            .bindings
            .entry((room, proof.binding))
            .or_insert_with(|| {
                let row = call.view.get(&binding_key(room, proof.binding))?;
                bound_by(&row.body)
            })
            .as_ref()?;
        let owners = self.owners.as_deref()?;
        carried_for_an_owner(&proof, bound, room, author, owners).then_some(true)
    }

    /// Classifies one complete turn whose ordered message texts are already held.
    pub(crate) fn classify_texts<'a>(
        &mut self,
        call: &Call<'_>,
        turn_id: Id,
        turn: &crate::forms::Turn,
        start: Option<&'a str>,
        texts: impl Iterator<Item = &'a str> + Clone,
    ) -> Option<bool> {
        if !self.might_be_owner(call, turn) {
            return None;
        }
        let relayed = self.through_a_relay(call, turn.room, turn_id, turn.author)?;
        let words = if relayed {
            carried_words_texts(start, texts)
        } else {
            has_words_texts(texts)
                || crate::body::turn_files::holds_a_file(call, turn.room, turn_id)
        };
        words.then_some(relayed)
    }
}

/// Only the Gate can identify an Owner. If it cannot tell us, the page still reads,
/// but nothing on it is attributed.
pub(crate) fn sources(call: &Call<'_>, lead: Id, turns: &[TurnSeen]) -> Vec<WordSource> {
    if turns.is_empty() {
        return Vec::new();
    }
    let mut judge = OwnerWordsJudge::new(call, lead);
    if judge.owners.is_none() {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    turns
        .iter()
        .filter(|t| t.end == End::Complete)
        .filter_map(|t| {
            let start = t.messages.first().and_then(|m| m.text.as_deref());
            let texts = t.messages.iter().filter_map(|m| m.text.as_deref());
            let relayed = judge.classify_texts(call, t.turn, &t.row, start, texts)?;
            seen.insert(t.turn).then_some(WordSource {
                turn: t.turn,
                relayed,
            })
        })
        .collect()
}

/// The binding a stored row holds. The ceiling behind it is for what the phone is shown, and
/// decides nothing of what the phone says.
fn bound_by(row: &[u8]) -> Option<RelayBinding> {
    BindingRow::decode(row).map(|row| row.binding)
}

/// The words are an Owner's when the evidence `talk.relay.say` committed with the turn says so, and
/// its every link holds: the relay that signed the turn, the binding of this room it spoke under,
/// and the Owner who bound it. The Grant is not asked again. It was a condition of the say, and its
/// end takes back no word.
fn carried_for_an_owner(
    proof: &RelayEvidence,
    bound: &RelayBinding,
    room: Id,
    author: Id,
    owners: &[Id],
) -> bool {
    proof.kind == RelayKind::Words
        && proof.actor == author
        && owners.contains(&proof.owner)
        && bound.room == room
        && bound.binding == proof.binding
        && bound.giver == proof.owner
        && bound.grant == proof.grant
        && bound.route == proof.source.route
}

/// The phone's own words, below the line that says they were carried. No heading among them is a
/// mover's: he sent them himself.
#[cfg(test)]
fn carried_words(turn: &TurnSeen) -> bool {
    let start = turn.messages.first().and_then(|m| m.text.as_deref());
    let texts = turn.messages.iter().filter_map(|m| m.text.as_deref());
    carried_words_texts(start, texts)
}

fn carried_words_texts<'a>(start: Option<&'a str>, texts: impl Iterator<Item = &'a str>) -> bool {
    let mut chars = texts.flat_map(str::chars);
    opens_carried(start) && chars.any(|c| c == '\n') && chars.any(|c| !c.is_whitespace())
}

fn has_words_texts<'a>(mut texts: impl Iterator<Item = &'a str> + Clone) -> bool {
    if !texts.clone().any(|text| !text.trim().is_empty()) {
        return false;
    }
    let Some(first) = texts.next() else {
        return false;
    };
    // A mover posts one part, which Talk can split between messages. Read only its
    // title and blank line, never search the body for a mention of the move.
    // Ordinary single-message posts (single-line or multi-line) need no copy.
    if let Some((line, rest)) = first.split_once('\n') {
        let next = rest.chars().next().or_else(|| texts.next()?.chars().next());
        return !(next == Some('\n') && moved(line));
    }
    if !texts.clone().any(|text| text.contains('\n')) {
        return true;
    }
    let mut title = String::from(first);
    while let Some(text) = texts.next() {
        if let Some((line, rest)) = text.split_once('\n') {
            title.push_str(line);
            let next = rest.chars().next().or_else(|| texts.next()?.chars().next());
            return !(next == Some('\n') && moved(&title));
        }
        title.push_str(text);
    }
    true
}

/// The file headings of move_resident_in.sh and move_company_in.sh. Their
/// optional record and piece annotations precede the final colon.
fn moved(title: &str) -> bool {
    let Some((record, note)) = title
        .strip_suffix(':')
        .and_then(|line| line.rsplit_once(", carried in at the move"))
    else {
        return false;
    };
    if !(note.is_empty() || note.starts_with(" (a record: ") || note.starts_with(", piece ")) {
        return false;
    }
    if let Some((letter, _date)) = record.rsplit_once(", dated ") {
        return resident_letter(letter);
    }
    if record.starts_with("ORDER-") || record.starts_with("FROM-") {
        return record.ends_with(".md");
    }
    let (file, detail) = record.rsplit_once(", ").unwrap_or((record, ""));
    match file {
        "loop.log" | "turns.log" => detail.starts_with("its bytes "),
        "REQUEST-ANSWERS.md" | "TURN-CONTEXT.md" => {
            detail == "the answers of the loop's scripts to the turn's requests"
        }
        "ASK-THE-OWNER.md" => detail == "the company's asks to the Owner",
        _ => {
            file.starts_with("turns/")
                && detail == "the answer of the loop's scripts to the turn's request"
        }
    }
}

fn resident_letter(letter: &str) -> bool {
    // Resident filenames are case insensitive and may themselves contain commas.
    [
        ", an ask to you from ",
        ", the open asks between you and ",
        ", a letter to you from ",
        ", an order to you",
        ", the resident's asks to the Owner",
        ", your ask to ",
        ", your letter to ",
    ]
    .iter()
    .filter_map(|marker| letter.rsplit_once(marker))
    .any(|(file, _)| {
        file.len() >= 3 && file.as_bytes()[file.len() - 3..].eq_ignore_ascii_case(b".md")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::relay::Watermark;
    use crate::forms::{
        BodyLimit, CARRIED_WORDS, Message, MessageSeen, RelaySource, RoomPage, RoomPageWithSources,
        Turn, TurnHeader,
    };
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::{Moment, Place};
    use proptest::prelude::*;

    fn id(n: usize) -> Id {
        Id::of(Purpose::new("talk.owner_words_test"), &[&n.to_be_bytes()])
    }

    /// What one say commits in room 1, by relay 2 for Owner 3, and the binding it names.
    fn said(event: String, at: u64) -> (RelayEvidence, RelayBinding) {
        let proof = RelayEvidence {
            kind: RelayKind::Words,
            actor: id(2),
            owner: id(3),
            binding: id(4),
            grant: id(5),
            call: id(6),
            source: RelaySource {
                route: "phone".into(),
                id: event,
                at: Moment(at),
            },
            ask: None,
            option: None,
        };
        let bound = RelayBinding {
            binding: id(4),
            grant: id(5),
            place: Place::whole_world(id(7)),
            room: id(1),
            lead: id(8),
            giver: id(3),
            route: "phone".into(),
            bound_watermark: Watermark {
                at: Moment(0),
                at_ids: Vec::new(),
            },
        };
        (proof, bound)
    }

    /// A turn of `text`, a message for every `split` characters.
    fn turn(text: &str, split: usize) -> TurnSeen {
        let row = Turn {
            room: id(1),
            session: id(9),
            author: id(2),
            at: Moment(0),
            follows: None,
            thread: None,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let text: Vec<char> = text.chars().collect();
        let pieces = text.chunks(split).enumerate();
        let messages = pieces.map(|(n, piece)| MessageSeen {
            message: id(100 + n),
            row: Message {
                turn: id(10),
                order: u32::try_from(n).unwrap(),
                parent: None,
                answers: None,
                quote: None,
                end: None,
            },
            text: Some(piece.iter().collect()),
            reactions: Vec::new(),
        });
        TurnSeen {
            turn: id(10),
            row,
            messages: messages.collect(),
            end: End::Complete,
            answered: None,
            reactions: Vec::new(),
        }
    }

    /// The page that tells of `turn`, whole or cut to `limit`, read back as the door reads the
    /// body's bytes and as a caller reads the door's text.
    fn told(turn: &TurnSeen, relayed: bool, limit: Option<u64>) -> bool {
        let page = RoomPageWithSources {
            page: RoomPage {
                turns: limit.map_or(vec![turn.clone()], |_| Vec::new()),
                next_after: None,
                head: None,
                read_on: None,
                turn_headers: limit
                    .map(|limit| TurnHeader::of(turn, BodyLimit(limit)))
                    .into_iter()
                    .collect(),
            },
            word_sources: vec![WordSource {
                turn: turn.turn,
                relayed,
            }],
            exchanges: Vec::new(),
        };
        let bytes = postcard::to_allocvec(&page).unwrap();
        let text = serde_json::to_string(&page).unwrap();
        let read: Option<RoomPageWithSources> = postcard::from_bytes(&bytes).ok();
        assert_eq!(serde_json::from_str(&text).ok(), read);
        assert!(read.as_ref().is_none_or(|read| *read == page));
        read.is_some()
    }

    proptest! {
        // What the phone calls the event, and when it says it was, decide nothing.
        #[test]
        fn a_carried_word_is_an_owners_only_while_every_link_holds(
            broken in prop::option::of(0u8..10),
            event in "\\PC{0,12}",
            at in any::<u64>(),
        ) {
            // Another Owner of the vault, so that being one is never enough.
            let other = id(11);
            let (mut proof, bound) = said(event, at);
            let (mut bound, mut room, mut author) = (bound, id(1), id(2));
            let mut owners = vec![id(3), other];
            match broken {
                None => {}
                Some(0) => proof.kind = RelayKind::Press,
                Some(1) => proof.actor = other,
                Some(2) => proof.owner = other,
                Some(3) => proof.binding = other,
                Some(4) => proof.grant = other,
                Some(5) => proof.source.route.push('2'),
                Some(6) => bound.giver = other,
                Some(7) => room = other,
                Some(8) => author = other,
                Some(_) => owners = vec![other],
            }
            let carried = carried_for_an_owner(&proof, &bound, room, author, &owners);
            prop_assert_eq!(carried, broken.is_none());
        }

        // A row stored before there was a ceiling ends without one. Any other ending is no binding.
        #[test]
        fn a_binding_reads_the_same_under_every_ceiling(
            tail in prop::collection::vec(0u8..8, 0..3),
        ) {
            let (_, bound) = said(String::new(), 0);
            let row = [postcard::to_allocvec(&bound).unwrap(), tail.clone()].concat();
            let stands = matches!(tail[..], [] | [0..=3]);
            prop_assert_eq!(bound_by(&row), stands.then_some(bound));
        }

        // However a header cuts the text and a post split it.
        #[test]
        fn a_page_reads_back_only_what_says_it_was_carried_as_relayed(
            words in "\\PC{0,30}",
            split in 1usize..70,
            limit in prop::option::of(0u64..70),
        ) {
            let carried = turn(&format!("{CARRIED_WORDS}\n{words}"), split);
            prop_assert_eq!(carried_words(&carried), !words.trim().is_empty());
            prop_assert!(told(&carried, true, limit));
            let signed = turn(&format!("~{words}"), split);
            prop_assert!(!carried_words(&signed));
            prop_assert!(!told(&signed, true, limit));
            prop_assert!(told(&signed, false, limit));
        }
    }
}
