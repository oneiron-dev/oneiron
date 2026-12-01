// PORTED FROM crates/oneiron/src/code_run/compaction_home.rs @ fc850abbb26
//! The home a writer wears when it writes a fold in the agent's own voice, read once per pass (FIX 4465): its parts
//! in the order a call wears them (voice, self-model, lessons, then the diary newest first), each part it has none of
//! with why, and every row each part's text was read from at the revision it was read at (FIX 4817). The home is
//! read for the pass and never stored a second time. The span is never cut for the home; a home that does not fit
//! is cut, visibly.
//!
//! Pure: the reads are the caller's (through its view); this module orders, filters and renders what was read. `R`
//! is the caller's reference to a row at the revision its words were read at.

/// The predicates of the craft notes a home wears as lessons.
pub const PREDICATE_ACTOR_LESSON: &str = "actor.lesson";
pub const PREDICATE_ACTOR_FAILURE_MODE: &str = "actor.failure_mode";
/// The state of a part a call wore whole, and of one it cut.
pub const HOME_PART_WORN: &str = "present";
pub const HOME_PART_CUT: &str = "truncated";

/// One part of a home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomePart {
    Voice,
    SelfModel,
    Diary,
    Lessons,
}

impl HomePart {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::SelfModel => "self_model",
            Self::Diary => "diary",
            Self::Lessons => "lessons",
        }
    }
}

/// One home part and every row its text was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeItem<R> {
    pub part: HomePart,
    pub rows: Vec<R>,
    pub text: String,
}

/// A home: its worn parts in order and each absent part with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterHome<R> {
    pub items: Vec<HomeItem<R>>,
    pub absent: Vec<(HomePart, &'static str)>,
}

/// One part of a home as a call wore it, so a receipt shows what was worn, cut or absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomePartRef<R> {
    pub part: &'static str,
    pub row: Option<R>,
    pub state: String,
}

/// A home as one call wears it: its text and every part by ref with its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedHome<R> {
    pub text: String,
    pub refs: Vec<HomePartRef<R>>,
}

/// A craft note about some agent, as its claim reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftNote<R> {
    pub row: R,
    pub predicate: String,
    pub about_the_agent: bool,
    pub proposed: bool,
    pub active: bool,
    pub stale: bool,
    pub text: Option<String>,
}

/// A diary entry of the agent's, as its own reader reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiaryEntry<R> {
    pub row: R,
    pub learned_at: u64,
    pub text: String,
}

/// The tokens one call's home may take: what the admitted model's context leaves once the span's input, its pins and
/// the reply's reserve, and the home's frame, are counted. No constant of its own.
#[must_use]
pub const fn home_budget(context_tokens: u64, input_tokens: u64, output_reserve: u64, frame_tokens: u64) -> u64 {
    context_tokens.saturating_sub(input_tokens).saturating_sub(output_reserve).saturating_sub(frame_tokens)
}

/// The admitted, active craft notes about the agent: its lessons and failure modes, never a proposed candidate nor a
/// stale one, each as `<predicate>: <text>`.
pub fn worn_lessons<R>(notes: impl IntoIterator<Item = CraftNote<R>>) -> Vec<HomeItem<R>> {
    notes
        .into_iter()
        .filter(|note| {
            (note.predicate == PREDICATE_ACTOR_LESSON || note.predicate == PREDICATE_ACTOR_FAILURE_MODE)
                && note.about_the_agent
                && !note.proposed
                && note.active
                && !note.stale
        })
        .filter_map(|note| {
            let text = format!("{}: {}", note.predicate, note.text?);
            Some(HomeItem { part: HomePart::Lessons, rows: vec![note.row], text })
        })
        .collect()
}

impl<R: Clone + Ord> WriterHome<R> {
    /// The home from what each door read, in the order a call wears it. `voice` is the persona compiled at the
    /// scenario its host selected (a scenario that no longer reads leaves the voice absent, never another mask: FIX
    /// 4571); `self_model` the summary its binding names; `lessons` the craft notes about the agent; `diary` the
    /// granted entries (`Err("not_granted")` when the diary door did not grant). An `Err` names why the part is
    /// absent; an empty list of lessons or entries is absent as `none`.
    pub fn assemble(
        voice: Result<(Vec<R>, String), &'static str>,
        self_model: Result<(R, String), &'static str>,
        lessons: Result<Vec<CraftNote<R>>, &'static str>,
        diary: Result<Vec<DiaryEntry<R>>, &'static str>,
    ) -> Self {
        let mut home = Self { items: Vec::new(), absent: Vec::new() };
        match voice {
            Ok((rows, text)) => home.items.push(HomeItem { part: HomePart::Voice, rows, text }),
            Err(_) => home.absent.push((HomePart::Voice, "no_readable_persona")),
        }
        match self_model {
            Ok((row, text)) => home.items.push(HomeItem { part: HomePart::SelfModel, rows: vec![row], text }),
            Err(why) => home.absent.push((HomePart::SelfModel, why)),
        }
        match lessons.map(worn_lessons) {
            Ok(lessons) if !lessons.is_empty() => home.items.extend(lessons),
            Ok(_) => home.absent.push((HomePart::Lessons, "none")),
            Err(_) => home.absent.push((HomePart::Lessons, "unreadable")),
        }
        match diary {
            Ok(mut entries) if !entries.is_empty() => {
                entries.sort_by(|a, b| b.learned_at.cmp(&a.learned_at).then(b.row.cmp(&a.row)));
                home.items.extend(entries.into_iter().map(|entry| HomeItem {
                    part: HomePart::Diary,
                    rows: vec![entry.row],
                    text: entry.text,
                }));
            }
            Ok(_) => home.absent.push((HomePart::Diary, "none")),
            Err("not_granted") => home.absent.push((HomePart::Diary, "not_granted")),
            Err(_) => home.absent.push((HomePart::Diary, "unreadable")),
        }
        home
    }

    /// The home as one call wears it, inside `budget` tokens: each item in order while it fits, under its part's
    /// heading, the rest marked cut (once one is cut, every later one is), and every absent part named.
    pub fn render(&self, budget: u64, count_tokens: impl Fn(&str) -> u64) -> RenderedHome<R> {
        let mut text = String::new();
        let mut used = 0_u64;
        let mut refs = Vec::new();
        let mut cut = false;
        let mut heading = None;
        for item in &self.items {
            let section = (heading != Some(item.part)).then(|| format!("## {}\n", item.part.as_str()));
            let line = format!("{}{}\n", section.as_deref().unwrap_or_default(), item.text);
            let tokens = count_tokens(&line);
            let fits = !cut && used.saturating_add(tokens) <= budget;
            if fits {
                text.push_str(&line);
                used = used.saturating_add(tokens);
                heading = Some(item.part);
            } else {
                cut = true;
            }
            let state = if fits { HOME_PART_WORN } else { HOME_PART_CUT };
            refs.extend(item.rows.iter().map(|row| HomePartRef {
                part: item.part.as_str(),
                row: Some(row.clone()),
                state: state.to_owned(),
            }));
        }
        for (part, why) in &self.absent {
            refs.push(HomePartRef { part: part.as_str(), row: None, state: format!("absent:{why}") });
        }
        RenderedHome { text, refs }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> u64 {
        text.len() as u64
    }

    fn note(row: u32, predicate: &str) -> CraftNote<u32> {
        CraftNote {
            row,
            predicate: predicate.to_owned(),
            about_the_agent: true,
            proposed: false,
            active: true,
            stale: false,
            text: Some(format!("note {row}")),
        }
    }

    #[test]
    fn a_home_is_worn_voice_self_model_lessons_then_the_diary_newest_first() {
        let diary = vec![
            DiaryEntry { row: 7, learned_at: 10, text: "old".to_owned() },
            DiaryEntry { row: 8, learned_at: 30, text: "new".to_owned() },
        ];
        let home = WriterHome::assemble(
            Ok((vec![1], "voice".to_owned())),
            Ok((2, "self".to_owned())),
            Ok(vec![note(3, PREDICATE_ACTOR_LESSON)]),
            Ok(diary),
        );
        let parts: Vec<_> = home.items.iter().map(|i| (i.part, i.text.as_str())).collect();
        assert_eq!(
            parts,
            vec![
                (HomePart::Voice, "voice"),
                (HomePart::SelfModel, "self"),
                (HomePart::Lessons, "actor.lesson: note 3"),
                (HomePart::Diary, "new"),
                (HomePart::Diary, "old"),
            ]
        );
        assert!(home.absent.is_empty());
    }

    #[test]
    fn a_proposed_stale_inactive_or_foreign_note_is_not_a_lesson() {
        let mut proposed = note(1, PREDICATE_ACTOR_LESSON);
        proposed.proposed = true;
        let mut stale = note(2, PREDICATE_ACTOR_FAILURE_MODE);
        stale.stale = true;
        let mut foreign = note(3, PREDICATE_ACTOR_LESSON);
        foreign.about_the_agent = false;
        let mut retired = note(4, PREDICATE_ACTOR_LESSON);
        retired.active = false;
        let other = note(5, "actor.taste");
        let worn = worn_lessons(vec![proposed, stale, foreign, retired, other, note(6, PREDICATE_ACTOR_FAILURE_MODE)]);
        assert_eq!(worn.iter().map(|i| i.rows[0]).collect::<Vec<_>>(), vec![6]);
    }

    #[test]
    fn fix_4571_an_unreadable_scenario_leaves_the_voice_absent_and_every_absent_part_is_named() {
        let home: WriterHome<u32> =
            WriterHome::assemble(Err("scenario_gone"), Err("unbound"), Ok(vec![]), Err("not_granted"));
        assert!(home.items.is_empty());
        let rendered = home.render(100, tokens);
        let states: Vec<_> = rendered.refs.iter().map(|r| (r.part, r.state.as_str())).collect();
        assert_eq!(
            states,
            vec![
                ("voice", "absent:no_readable_persona"),
                ("self_model", "absent:unbound"),
                ("lessons", "absent:none"),
                ("diary", "absent:not_granted"),
            ]
        );
    }

    #[test]
    fn fix_4465_a_home_past_its_budget_is_cut_visibly_and_stays_cut() {
        let home = WriterHome::assemble(
            Ok((vec![1], "v".repeat(10))),
            Ok((2, "s".repeat(50))),
            Ok(vec![]),
            Ok(vec![DiaryEntry { row: 9, learned_at: 1, text: "d".to_owned() }]),
        );
        let rendered = home.render(30, tokens);
        assert_eq!(rendered.text, format!("## voice\n{}\n", "v".repeat(10)));
        let states: Vec<_> = rendered.refs.iter().filter(|r| r.row.is_some()).map(|r| r.state.as_str()).collect();
        assert_eq!(states, vec![HOME_PART_WORN, HOME_PART_CUT, HOME_PART_CUT], "the short diary after a cut is cut too");
    }

    #[test]
    fn the_home_budget_is_what_the_context_leaves_and_never_wraps() {
        assert_eq!(home_budget(1000, 600, 200, 50), 150);
        assert_eq!(home_budget(100, 600, 200, 50), 0);
    }
}
