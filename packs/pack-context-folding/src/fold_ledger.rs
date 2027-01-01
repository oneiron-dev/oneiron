// PORTED FROM crates/oneiron/src/compaction/folds.rs, compaction/fold_kinds.rs @ fc850abbb26 (with their records and wire halves)
//! Folds (ARCH-0067 §2.2): an agent marks spans of its own run's log at any time, an ask to fold folds every pending
//! mark in one batch, each fold leaves one stub where its span was, and an unfold appends a fold's raw turns back at
//! the end of the log: what the model saw is not rewritten, and the appended copy is a new span that can be marked
//! again. The log keeps every turn: a fold is a typed record over steps, never a rewrite of them, and no code path
//! parses a stub back.
//!
//! Folds by kind (owner 2026-11-03): the agent folds one kind of content over a span, such as old cell output
//! (`repl_output`: the program text and its speech stay, the console shows one stub keeping its result handles) or
//! the program text (`program`: its speech calls stay in the stub, the console stays). Such a stub is written from
//! the step's own typed record, with no model call, so a fold by kind keeps no summary.
//!
//! Pure: the ledger is a value the caller keeps in its rows; the step and the compacted prefix are handed in.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The most ids a stub lists itself; a description lists them all.
pub const STUB_IDS: usize = 64;
/// The most marks and folds one run's ledger holds. A ceiling that keeps the process alive (a mark is checked against
/// every fold and mark for overlap); a mark past it is refused by name.
pub const MAX_LEDGER_ENTRIES: usize = 4096;
/// The bound of a fold by kind that names none: past every step, and the largest a JavaScript number names exactly.
pub const UNBOUNDED_THROUGH: u64 = (1 << 53) - 1;

/// The kind of content one fold by kind folds in each step of its span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FoldKind {
    /// A step's cell output: the console its sandbox returned. The program text and its speech stay.
    ReplOutput,
    /// A step's program text. Its speech calls stay in the stub, with their text; its console stays.
    Program,
}

impl FoldKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReplOutput => "repl_output",
            Self::Program => "program",
        }
    }
}

/// One step a fold by kind folded: what its stub keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldedOutput {
    pub step: u64,
    /// The folded content's own handle first, then each stored result it names.
    pub handles: Vec<String>,
    /// Every id the folded content names.
    pub ids: Vec<String>,
    /// For a folded program, each speech call the step made, in order.
    pub said: Vec<FoldedSpeech>,
}

/// One speech call a folded program made: its verb and the call that made it. No words of it are kept: the stub
/// reads the call's text from the run's record each time it renders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldedSpeech {
    pub verb: String,
    pub call: u64,
}

/// A pending mark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldMark {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    pub note: Option<String>,
    /// Why its last pass did not fold it. A failed mark waits for the agent's next ask, not for the next breakpoint.
    pub failed: Option<String>,
    /// A mark by kind; `None` folds whole steps.
    pub kind: Option<FoldKind>,
    /// The step the agent marked it at.
    pub marked_at: Option<u64>,
}

/// One fold, written once when its batch landed. Its summary is the only copy of its words: the stub is rendered from
/// it, and it goes once a source is erased, while the fold keeps its span and references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldRecord {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    /// The accepted summary; `None` once a source is erased, and always on a fold by kind.
    pub summary: Option<String>,
    /// The ids the span's turns name.
    pub ids: Vec<String>,
    /// The result handles the span covers.
    pub handles: Vec<String>,
    pub kind: Option<FoldKind>,
    pub note: Option<String>,
    pub outputs: Vec<FoldedOutput>,
    pub marked_at: Option<u64>,
}

/// A fold's raw turns appended back at the end of the log, after step `at - 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldUnfold {
    pub fold: u64,
    pub at: u64,
}

/// One run's folds, in the order they were made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldLedger {
    /// The last handle number given out; a mark keeps its number as a fold.
    pub last: u64,
    pub marks: Vec<FoldMark>,
    /// The agent asked for a fold that has not started yet, with its note.
    pub compact: Option<Option<String>>,
    pub folds: Vec<FoldRecord>,
    pub unfolds: Vec<FoldUnfold>,
}

/// Why the ledger refused a call; it changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldRefusal {
    EmptySpan {
        from: u64,
        through: u64,
    },
    NotRunYet {
        through: u64,
        step: u64,
    },
    AlreadyCompacted {
        prefix_end: u64,
    },
    Overlap {
        from: u64,
        through: u64,
        fold: u64,
        first: u64,
        last: u64,
    },
    LedgerFull,
    PendingMark {
        fold: u64,
    },
    NoSuchFold {
        fold: u64,
    },
}

impl std::fmt::Display for FoldRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::EmptySpan { from, through } => {
                write!(f, "a span runs forward: t{from}–t{through} is empty")
            }
            Self::NotRunYet { through, step } => {
                write!(f, "step {through} has not run yet; this is step {step}")
            }
            Self::AlreadyCompacted { prefix_end } => {
                write!(f, "steps t0–t{prefix_end} are already compacted")
            }
            Self::Overlap {
                from,
                through,
                fold,
                first,
                last,
            } => {
                write!(
                    f,
                    "t{from}–t{through} overlaps {} (t{first}–t{last})",
                    fold_handle(fold)
                )
            }
            Self::LedgerFull => write!(
                f,
                "this run holds {MAX_LEDGER_ENTRIES} folds and marks, the most a ledger keeps"
            ),
            Self::PendingMark { fold } => write!(
                f,
                "{} is a pending mark; nothing is folded yet",
                fold_handle(fold)
            ),
            Self::NoSuchFold { fold } => write!(f, "no fold {}", fold_handle(fold)),
        }
    }
}

/// A fold's handle as the agent reads it: `f1`.
#[must_use]
pub fn fold_handle(fold: u64) -> String {
    format!("f{fold}")
}

/// The fold a handle names: `f1`, or a bare `1`; never `f0`.
#[must_use]
pub fn parse_fold_handle(handle: &str) -> Option<u64> {
    let digits = handle.trim().strip_prefix('f').unwrap_or(handle.trim());
    digits.parse::<u64>().ok().filter(|fold| *fold > 0)
}

/// A step as the agent names it: `40`, or its label `t40`.
pub fn parse_step(label: &str) -> Result<u64, String> {
    let text = label.trim();
    text.strip_prefix('t')
        .unwrap_or(text)
        .parse::<u64>()
        .map_err(|_| format!("`{label}` names no step; write 40 or \"t40\""))
}

/// The span of a fold by kind as the agent spells it: `from` (default the first step), and `through` (inclusive) or
/// `before` (exclusive), never both; with no bound it reaches every step that has run (the ledger cuts it).
pub fn kind_span(
    from: Option<u64>,
    through: Option<u64>,
    before: Option<u64>,
) -> Result<(u64, u64), String> {
    let through = match (through, before) {
        (Some(_), Some(_)) => {
            return Err("a fold by kind names `through` or `before`, not both".to_owned());
        }
        (Some(through), None) => through,
        (None, Some(before)) => before
            .checked_sub(1)
            .ok_or_else(|| "no step runs before t0".to_owned())?,
        (None, None) => UNBOUNDED_THROUGH,
    };
    Ok((from.unwrap_or(0), through))
}

/// Frame marks a summary may not forge: the record marks and the compacted frame.
#[must_use]
pub fn escape_compacted_text(text: &str) -> String {
    text.replace("<exec>", r"<\exec>")
        .replace("</exec>", r"<\/exec>")
        .replace("<console>", r"<\console>")
        .replace("</console>", r"<\/console>")
        .replace("<compacted", r"<\compacted")
        .replace("</compacted", r"<\/compacted")
}

/// The ids a stub lists itself, then how many more a description holds.
fn push_ids(stub: &mut String, ids: &[&str], fold: u64) {
    stub.push_str(&ids[..ids.len().min(STUB_IDS)].join(", "));
    if ids.len() > STUB_IDS {
        stub.push_str(&format!(
            " and {} more (describe({{fold: \"{}\"}}))",
            ids.len() - STUB_IDS,
            fold_handle(fold)
        ));
    }
}

impl FoldRecord {
    /// A fold by kind as its batch lands: the mark's span and note, what each folded step's stub keeps, and every
    /// id (once, in order) and handle of its steps.
    #[must_use]
    pub fn of_kind(mark: &FoldMark, kind: FoldKind, outputs: Vec<FoldedOutput>) -> Self {
        let mut seen = BTreeSet::new();
        let mut ids = Vec::new();
        let mut handles = Vec::new();
        for output in &outputs {
            for id in &output.ids {
                if seen.insert(id.as_str()) {
                    ids.push(id.clone());
                }
            }
            handles.extend(output.handles.iter().cloned());
        }
        Self {
            fold: mark.fold,
            from: mark.from,
            through: mark.through,
            summary: None,
            ids,
            handles,
            kind: Some(kind),
            note: mark.note.clone(),
            outputs,
            marked_at: mark.marked_at,
        }
    }

    /// The one stub the log shows in the span's place: its handle and span, the summary (escaped), the ids its turns
    /// name that the summary does not, and every result handle the span covers. The same bytes at every render, so
    /// the cached log holds, until the summary goes; then it keeps only the references. A fold by kind answers its
    /// head line; each folded step shows its own stub (`output_stub`).
    #[must_use]
    pub fn stub(&self) -> String {
        if let Some(kind) = self.kind {
            return self.kind_head(kind);
        }
        let mut stub = format!(
            "⟨{} · t{}–t{}⟩ ",
            fold_handle(self.fold),
            self.from,
            self.through
        );
        let summary = self.summary.as_deref().unwrap_or_default();
        match &self.summary {
            Some(summary) => stub.push_str(&escape_compacted_text(summary)),
            None => stub.push_str("(summary withdrawn)"),
        }
        let ids: Vec<&str> = self
            .ids
            .iter()
            .map(String::as_str)
            .filter(|id| !summary.contains(id))
            .collect();
        if !ids.is_empty() {
            stub.push_str("\nids: ");
            push_ids(&mut stub, &ids, self.fold);
        }
        for handle in &self.handles {
            stub.push('\n');
            stub.push_str(handle);
        }
        stub
    }

    /// Summary-free in-log reference for a whole-span fold: handle, optional epoch number, span,
    /// and kept ids/handles — never any words of `self.summary`.
    #[must_use]
    pub fn summary_free_ref(&self, epoch_number: Option<u64>) -> String {
        if let Some(kind) = self.kind {
            return self.kind_head(kind);
        }
        let mut text = match epoch_number {
            Some(number) => format!(
                "⟨{} · epoch {number} · t{}–t{}⟩",
                fold_handle(self.fold),
                self.from,
                self.through
            ),
            None => format!(
                "⟨{} · t{}–t{}⟩",
                fold_handle(self.fold),
                self.from,
                self.through
            ),
        };
        if !self.ids.is_empty() {
            text.push_str("\nids: ");
            let ids: Vec<&str> = self.ids.iter().map(String::as_str).collect();
            push_ids(&mut text, &ids, self.fold);
        }
        for handle in &self.handles {
            text.push('\n');
            text.push_str(handle);
        }
        text
    }

    /// A fold by kind's head line: its handle, kind and span, how many steps it folded, and the agent's note.
    #[must_use]
    pub fn kind_head(&self, kind: FoldKind) -> String {
        let count = self.outputs.len();
        let mut head = format!(
            "⟨{} · {} · t{}–t{}⟩ {count} {} folded",
            fold_handle(self.fold),
            kind.as_str(),
            self.from,
            self.through,
            if count == 1 { "step" } else { "steps" }
        );
        if let Some(note) = &self.note {
            head.push_str("\nnote: ");
            head.push_str(&escape_compacted_text(note));
        }
        head
    }

    /// What step `seq` shows in place of its folded content: the fold's handle and kind, the agent's note where
    /// `with_note` asks for it (the first step of the fold the log shows), each handle the content keeps and the ids
    /// it names. `None` when this fold did not fold the step. A program's stub reads no speech text here.
    #[must_use]
    pub fn output_stub(&self, seq: u64, with_note: bool) -> Option<String> {
        let kind = self.kind?;
        let output = self.outputs.iter().find(|output| output.step == seq)?;
        let note = self.note.as_deref().filter(|_| with_note);
        Some(output.stub_text(kind, self.fold, note))
    }

    /// A folded program's stub for step `seq`: comment lines, so the frame it stands in still holds a program.
    /// `text_of` reads a speech call's text (masked) from the run's record; a call it cannot read shows its verb and
    /// call. Every text is JSON-quoted on its own line. `None` when this fold did not fold the step.
    pub fn program_stub(
        &self,
        seq: u64,
        with_note: bool,
        text_of: impl Fn(&FoldedSpeech) -> Option<String>,
    ) -> Option<String> {
        let output = self.outputs.iter().find(|output| output.step == seq)?;
        let note = self.note.as_deref().filter(|_| with_note);
        Some(output.program_text(self.fold, note, text_of))
    }
}

impl FoldedOutput {
    pub(super) fn stub_text(&self, kind: FoldKind, fold: u64, note: Option<&str>) -> String {
        if kind == FoldKind::Program {
            return self.program_text(fold, note, |_| None);
        }
        let mut stub = format!("⟨{} · {} folded⟩", fold_handle(fold), kind.as_str());
        if let Some(note) = note {
            stub.push_str("\nnote: ");
            stub.push_str(&escape_compacted_text(note));
        }
        for handle in &self.handles {
            stub.push('\n');
            stub.push_str(handle);
        }
        if !self.ids.is_empty() {
            stub.push_str("\nids: ");
            let ids: Vec<&str> = self.ids.iter().map(String::as_str).collect();
            push_ids(&mut stub, &ids, fold);
        }
        stub
    }

    fn program_text(
        &self,
        fold: u64,
        note: Option<&str>,
        text_of: impl Fn(&FoldedSpeech) -> Option<String>,
    ) -> String {
        let quote = |text: &str| serde_json::to_string(text).unwrap_or_default();
        let handle = fold_handle(fold);
        let mut lines = vec![format!(
            "⟨{handle} · program folded⟩ self.unfold({{fold: \"{handle}\"}}) brings it back"
        )];
        if let Some(note) = note {
            lines.push(format!("note: {}", quote(note)));
        }
        for speech in &self.said {
            lines.push(match text_of(speech) {
                Some(text) => format!("{}: {}", speech.verb, quote(&text)),
                None => format!("{} (call {})", speech.verb, speech.call),
            });
        }
        if !self.ids.is_empty() {
            lines.push(format!(
                "ids: {}",
                self.ids[..self.ids.len().min(STUB_IDS)].join(", ")
            ));
        }
        format!("// {}", lines.join("\n// "))
    }
}

/// A mark the ledger made: it stays pending until a pass folds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marked {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    pub kind: Option<FoldKind>,
}

impl FoldLedger {
    /// The whole-step fold that covers step `seq`, if one does. A fold by kind never hides a step.
    #[must_use]
    pub fn covering(&self, seq: u64) -> Option<&FoldRecord> {
        self.folds
            .iter()
            .find(|fold| fold.kind.is_none() && fold.from <= seq && seq <= fold.through)
    }

    /// The fold by `kind` whose stub step `seq` shows: the first one made that folded it. Later folds of the same kind
    /// over the step keep it too, and unfolding one of them appends without changing this stub.
    #[must_use]
    pub fn kind_covering(&self, kind: FoldKind, seq: u64) -> Option<&FoldRecord> {
        self.folds.iter().find(|fold| {
            fold.kind == Some(kind) && fold.outputs.iter().any(|output| output.step == seq)
        })
    }

    /// Every step whose `kind` content some fold folds.
    #[must_use]
    pub fn kind_folded_steps(&self, kind: FoldKind) -> BTreeSet<u64> {
        self.folds
            .iter()
            .filter(|fold| fold.kind == Some(kind))
            .flat_map(|fold| fold.outputs.iter().map(|output| output.step))
            .collect()
    }

    #[must_use]
    pub fn fold(&self, fold: u64) -> Option<&FoldRecord> {
        self.folds.iter().find(|record| record.fold == fold)
    }

    /// Whether nothing folds, is marked or is unfolded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folds.is_empty() && self.marks.is_empty() && self.unfolds.is_empty()
    }

    /// The marks a pass at this boundary folds: each whose steps have all run (`through < completed`) and are not
    /// already in the compacted prefix, cut to its steps past that prefix. A failed mark waits for the agent's next
    /// ask (`asked`).
    #[must_use]
    pub fn applicable(
        &self,
        completed: u64,
        prefix_end: Option<u64>,
        asked: bool,
    ) -> Vec<FoldMark> {
        self.marks
            .iter()
            .filter(|mark| mark.through < completed && (asked || mark.failed.is_none()))
            .filter_map(|mark| {
                let from = prefix_end.map_or(mark.from, |end| mark.from.max(end.saturating_add(1)));
                (from <= mark.through).then(|| FoldMark {
                    from,
                    ..mark.clone()
                })
            })
            .collect()
    }

    /// One landed batch: each accepted fold replaces its mark, each failed mark keeps why. Every fold of the batch
    /// becomes visible at once; a fold already landed is not landed twice.
    pub fn land(&mut self, landed: Vec<FoldRecord>, failed: &[(u64, String)]) {
        for record in landed {
            self.marks.retain(|mark| mark.fold != record.fold);
            if self.fold(record.fold).is_none() {
                self.folds.push(record);
            }
        }
        for (fold, why) in failed {
            if let Some(mark) = self.marks.iter_mut().find(|mark| mark.fold == *fold) {
                mark.failed = Some(why.clone());
            }
        }
    }

    /// Ends every pending ask this run cannot answer, saying why; whether anything changed.
    pub fn refuse_pending(&mut self, why: &str) -> bool {
        let mut changed = self.compact.take().is_some();
        for mark in self.marks.iter_mut().filter(|mark| mark.failed.is_none()) {
            mark.failed = Some(why.to_owned());
            changed = true;
        }
        changed
    }

    /// The line the board's section shows: only fold handles, spans and pending marks, never a summary (the stubs
    /// hold those, in the cached log).
    #[must_use]
    pub fn board_line(&self) -> Option<String> {
        if self.folds.is_empty() && self.marks.is_empty() {
            return None;
        }
        let span = |fold: u64, from: u64, through: u64, kind: Option<FoldKind>| match kind {
            Some(kind) => format!("{} {} t{from}–t{through}", fold_handle(fold), kind.as_str()),
            None => format!("{} t{from}–t{through}", fold_handle(fold)),
        };
        let mut line = String::from("Folds:");
        if self.folds.is_empty() {
            line.push_str(" none");
        }
        for fold in &self.folds {
            line.push(' ');
            line.push_str(&span(fold.fold, fold.from, fold.through, fold.kind));
            line.push(';');
        }
        if !self.marks.is_empty() {
            line.push_str(" pending marks:");
            for mark in &self.marks {
                line.push(' ');
                line.push_str(&span(mark.fold, mark.from, mark.through, mark.kind));
                if mark.failed.is_some() {
                    line.push_str(" (failed)");
                }
                line.push(';');
            }
            if self.compact.is_some() {
                line.push_str(" folding at the next step.");
            }
        }
        Some(line.trim_end_matches(';').to_owned())
    }

    /// The agent's mark of `from..=through` during step `step`, with the run's compacted prefix ending at
    /// `prefix_end`. A fold by kind reaches at most the current step ("before t40" asked at step 30 folds what has
    /// run). Whole-step folds never overlap each other; a fold by kind folds part of each step, so it may lie over any
    /// fold.
    pub fn mark(
        &mut self,
        from: u64,
        through: u64,
        note: Option<String>,
        kind: Option<FoldKind>,
        step: u64,
        prefix_end: Option<u64>,
    ) -> Result<Marked, FoldRefusal> {
        let through = if kind.is_some() {
            through.min(step)
        } else {
            through
        };
        if from > through {
            return Err(FoldRefusal::EmptySpan { from, through });
        }
        if through > step {
            return Err(FoldRefusal::NotRunYet { through, step });
        }
        if let Some(end) = prefix_end.filter(|end| through <= *end) {
            return Err(FoldRefusal::AlreadyCompacted { prefix_end: end });
        }
        if self.folds.len().saturating_add(self.marks.len()) >= MAX_LEDGER_ENTRIES {
            return Err(FoldRefusal::LedgerFull);
        }
        let overlap = self
            .folds
            .iter()
            .filter(|fold| fold.kind.is_none())
            .map(|fold| (fold.fold, fold.from, fold.through))
            .chain(
                self.marks
                    .iter()
                    .filter(|mark| mark.kind.is_none())
                    .map(|mark| (mark.fold, mark.from, mark.through)),
            )
            .filter(|_| kind.is_none())
            .find(|(_, first, last)| from <= *last && *first <= through);
        if let Some((fold, first, last)) = overlap {
            return Err(FoldRefusal::Overlap {
                from,
                through,
                fold,
                first,
                last,
            });
        }
        self.last = self.last.saturating_add(1);
        self.marks.push(FoldMark {
            fold: self.last,
            from,
            through,
            note,
            failed: None,
            kind,
            marked_at: Some(step),
        });
        Ok(Marked {
            fold: self.last,
            from,
            through,
            kind,
        })
    }

    /// The agent's ask to fold at the next step boundary; a second ask before it starts joins its note to the first.
    /// Answers the handles of the pending marks the batch folds.
    pub fn ask_compact(&mut self, note: Option<String>) -> Vec<String> {
        let note = match (self.compact.take().flatten(), note) {
            (Some(earlier), Some(note)) => Some(format!("{earlier}\n{note}")),
            (earlier, note) => note.or(earlier),
        };
        self.compact = Some(note);
        self.marks
            .iter()
            .map(|mark| fold_handle(mark.fold))
            .collect()
    }

    /// The agent's unfold of `fold` during step `step`: its raw turns are appended after this step, once per step.
    /// Answers the span that comes back.
    pub fn unfold(&mut self, fold: u64, step: u64) -> Result<(u64, u64), FoldRefusal> {
        let Some(record) = self.fold(fold) else {
            return Err(if self.marks.iter().any(|mark| mark.fold == fold) {
                FoldRefusal::PendingMark { fold }
            } else {
                FoldRefusal::NoSuchFold { fold }
            });
        };
        let span = (record.from, record.through);
        let at = step.saturating_add(1);
        if !self
            .unfolds
            .iter()
            .any(|append| append.fold == fold && append.at == at)
        {
            self.unfolds.push(FoldUnfold { fold, at });
        }
        Ok(span)
    }
}
