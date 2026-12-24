//! WHAT WAS CARRIED IS SHOWN UNTIL IT WAS SEEN (row a-fresh-session-start-shows-carried-parts-until-seen). A harness that
//! gives every turn a new session makes every start its session's first. Such a start shows the handover carried for the
//! person whole and the titles of its carried memory notes until a turn whose start showed them has ended: the rule the
//! Owner's words follow ([`owner_words::ended_opening`]). From then on it gives each in one line.
//!
//! The room is the record: an opening names what its start showed ([`CARRIED_SHOWN`]). The key folder keeps what the
//! starts of this machine showed and whose turn is not seen to have ended yet, so none of them is read again. Where the
//! folder has none of it, a first start is told by the openings it reads anyway.
use super::frame::{digest, save};
use super::{
    ASKED, CARRIED_SHOWN, FIRST_TURNS, HANDOVER_NAMED, Hook, MEMORY_NAMED, NOT_SHOWN, Part,
    ROOM_TURNS, SEEN_BEFORE, memory_args, opened_of, owner_words, view,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

/// The folder, in a key folder, of what each room's starts showed of the carried parts.
const ROOMS_CARRIED: &str = "rooms-carried";

/// How far the carried parts were shown, by the moments the vault stamped them: through this version of the handover,
/// and through the memory note written then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Through {
    handover: Option<u64>,
    memory: Option<u64>,
}

impl Through {
    fn and(self, more: Through) -> Through {
        Through {
            handover: self.handover.max(more.handover),
            memory: self.memory.max(more.memory),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// What the turns that ended had been shown.
    seen: Through,
    /// The turns not seen to have ended, the oldest first, and what their starts showed.
    turns: Vec<(String, Through)>,
}

/// What a person has seen in a room of what was carried for it. A start asks it before it shows a part, tells it what
/// it shows, and gives it up with the turn it opened.
#[derive(Default)]
pub(super) struct Seen {
    me: Value,
    /// Its file; none for a holder, who has no key folder.
    path: Option<PathBuf>,
    kept: Kept,
    /// What the file holds.
    saved: Kept,
    shown: Through,
    /// A frame of this session gave it the handover whole: it has it, so no other form of it is for this session.
    pub given: bool,
}

impl Seen {
    /// What `me` has seen in `room`, by the turns of the room's newest page (`headers`). A turn that page no longer
    /// holds is read by its id, at a start that may be its session's `first`: no other start shows a carried part.
    pub fn find(
        hook: &Hook,
        room: Option<&str>,
        me: &Value,
        headers: &[Value],
        first: bool,
    ) -> Seen {
        let mut found = Seen {
            me: me.clone(),
            ..Seen::default()
        };
        let Some((room, folder)) = room.filter(|_| !me.is_null()).zip(hook.folder.as_ref()) else {
            return found;
        };
        let key = digest(json!([me, hook.place, room]).to_string().as_bytes());
        let path = folder.join(ROOMS_CARRIED).join(key);
        found.saved = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        found.kept = found.saved.clone();
        found.path = Some(path);
        let gone: Vec<Value> = found
            .saved
            .turns
            .iter()
            .rev()
            .filter(|(turn, _)| first && !headers.iter().any(|t| t["turn"] == **turn))
            .take(FIRST_TURNS)
            .map(|(turn, _)| json!(turn))
            .collect();
        let gone = hook.whole_turns(room, &gone).unwrap_or_default();
        for t in headers.iter().chain(&gone) {
            for (turn, shown) in &found.saved.turns {
                if t["turn"] == **turn && owner_words::ended_opening(t, me) {
                    found.kept.seen = found.kept.seen.and(*shown);
                }
            }
        }
        found
    }

    /// What the opening of `turn` says its start gave of the carried parts, when that turn has ended. Whatever was
    /// carried before it was shown there, or had been seen by then.
    pub fn read(&mut self, turn: &Value) {
        if !owner_words::ended_opening(turn, &self.me) {
            return;
        }
        let at = turn["row"]["at"].as_u64();
        let opening = turn["messages"][0]["text"].as_str().unwrap_or_default();
        let head = opening
            .split_once(&format!("\n{ASKED}"))
            .map_or(opening, |(head, _)| head);
        let record = head.lines().find_map(|l| l.strip_prefix(CARRIED_SHOWN));
        let gave = match record {
            Some(record) => {
                let how = record
                    .split_once(HANDOVER_NAMED)
                    .and_then(|(_, of)| of.split_once(" (note "))
                    .and_then(|(_, how)| how.split(')').next());
                let had = |how: &str| how.contains(SEEN_BEFORE) || !how.contains(NOT_SHOWN);
                Through {
                    handover: at.filter(|_| how.is_some_and(had)),
                    memory: at.filter(|_| record.contains(MEMORY_NAMED)),
                }
            }
            // A holder's opening is posted before the carried parts are read: it names none, whatever was shown.
            None if self.path.is_none() && opened_of(head).0.is_some() => Through {
                handover: at,
                memory: at,
            },
            None => return,
        };
        self.kept.seen = self.kept.seen.and(gave);
    }

    /// Whether the person has seen this version of the handover whole, in another session's start.
    pub fn handover(&self, note: &Value) -> bool {
        !self.given && self.kept.seen.handover.is_some_and(|at| edited(note) <= at)
    }

    /// Whether the person has seen the title of this memory note.
    pub fn memory(&self, note: &Value) -> bool {
        self.kept.seen.memory.is_some_and(|at| written(note) <= at)
    }

    /// This start shows the handover whole.
    pub fn shows_handover(&mut self, note: &Value) {
        self.shown.handover = Some(edited(note));
    }

    /// This start shows the title of this memory note.
    pub fn shows_memory(&mut self, note: &Value) {
        self.shown.memory = self.shown.memory.max(Some(written(note)));
    }

    /// Whether this start shows the handover whole.
    pub fn handover_shown(&self) -> bool {
        self.shown.handover.is_some()
    }

    /// Keeps what the start showed under the turn it opened (none: it opened none, so no turn can end that saw it).
    pub fn keep(mut self, turn: Option<String>) {
        let Some(path) = &self.path else { return };
        self.kept.turns.extend(turn.map(|turn| (turn, self.shown)));
        let seen = self.kept.seen;
        self.kept.turns.retain(|(_, shown)| shown.and(seen) != seen);
        let old = self.kept.turns.len().saturating_sub(ROOM_TURNS);
        self.kept.turns.drain(..old);
        if self.kept != self.saved {
            save(path, &self.kept);
        }
    }
}

/// When a note was first written, and when its newest version was.
fn written(note: &Value) -> u64 {
    note["written"].as_u64().unwrap_or_default()
}

fn edited(note: &Value) -> u64 {
    note["edited"].as_u64().unwrap_or_else(|| written(note))
}

/// The ONE line of the `count` carried memory notes a person has seen (`more`: the list the start read may hold others
/// behind them), as a part of the start, and how the opening names it.
pub(super) fn memory_line(count: usize, more: bool) -> (Part, String) {
    let (least, call) = (if more { "at least " } else { "" }, memory_args());
    let line = view::line(format!(
        "- {least}{count} memory notes were carried for you (you have seen their titles); list them: {}",
        view::call(format!("notes.list {call}"))
    ));
    let name = "the one line of the memory notes carried for you".into();
    let part = Part::of(&line, 1, name, "notes.list", &call, None);
    let named = format!(
        "{least}{count} carried{MEMORY_NAMED}{SEEN_BEFORE}one line with the call that lists them)"
    );
    (part, named)
}
