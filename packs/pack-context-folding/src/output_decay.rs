// PORTED FROM crates/oneiron/src/compaction/output.rs @ fc850abbb26
//! Old output shortened, the original behind a handle (ARCH-0026): after `overview_after_turns` turns (2) an
//! output's view drops from full to its overview, after `stub_after_turns` (5) to its stub, which keeps the handle to
//! read it again. The stored bytes never enter a decay: only the view changes, and the full output stays readable by
//! range. A span a fold landed over shows its outputs as stubs, even when young. A body that may not enter the model's
//! context as it stands (a secret scan's mark, a taint) shows the withheld mark in its full and its overview views,
//! and is never read (FIX 9839, FIX 9735).
//!
//! Pure: `R` is the caller's handle to the stored bytes; whether a body is clean and the bytes themselves are read by
//! the caller, through the core's large bytes.

/// What a view shows in place of a body that may not enter the model's context.
pub const WITHHELD_MARK: &str = "[preview withheld]";
/// The bytes of a stored output a windowed read carries for one observation (FIX 314).
pub const OUTPUT_WINDOW_BYTES: usize = 256 * 1024;

/// After how many turns an output's view drops to its overview, and to its stub (the Setting `fold.output.after_turns`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecayPolicy {
    pub overview_after_turns: u64,
    pub stub_after_turns: u64,
}

impl Default for DecayPolicy {
    fn default() -> Self {
        Self { overview_after_turns: 2, stub_after_turns: 5 }
    }
}

/// Why no view was planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecayRefusal {
    /// The overview comes after the stub.
    TiersReversed,
    /// An output was recorded at a turn before the last one recorded.
    TurnsNotOrdered,
}

/// One output as the working context keeps it: its handle and overview, never its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputEntry<R> {
    pub source: R,
    pub created_turn: u64,
    pub overview: String,
    /// A fold landed over its turn: it shows its stub at any age.
    pub recoverable_only: bool,
}

/// What one output's view shows at a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputView {
    /// The stored bytes: the caller reads them by the handle and checks them against it; a caller that will not hold
    /// them shows the stub.
    Full,
    /// The full view of a body that may not enter context: the withheld mark, never the body.
    FullWithheld,
    /// The overview, or the withheld mark when the body may not enter context.
    Overview(String),
    /// The handle alone, to read again or summarise.
    Stub,
}

impl DecayPolicy {
    /// The view of an output recorded at `created_turn`, at `turn`; `clean` says whether its body may enter the
    /// model's context and is asked only for a full or an overview view.
    pub fn view<E>(
        self,
        created_turn: u64,
        turn: u64,
        overview: &str,
        clean: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Result<OutputView, DecayRefusal>, E> {
        if self.overview_after_turns > self.stub_after_turns {
            return Ok(Err(DecayRefusal::TiersReversed));
        }
        let age = turn.saturating_sub(created_turn);
        let view = if age >= self.stub_after_turns {
            OutputView::Stub
        } else if age >= self.overview_after_turns {
            OutputView::Overview(if clean()? { overview.to_owned() } else { WITHHELD_MARK.to_owned() })
        } else if clean()? {
            OutputView::Full
        } else {
            OutputView::FullWithheld
        };
        Ok(Ok(view))
    }
}

/// A run's working outputs, in the order of their turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingOutputs<R> {
    entries: Vec<OutputEntry<R>>,
}

impl<R> Default for WorkingOutputs<R> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<R: Clone> WorkingOutputs<R> {
    /// The working outputs read back from their stored entries; refused when their turns are not in order.
    pub fn from_entries(entries: Vec<OutputEntry<R>>) -> Result<Self, DecayRefusal> {
        if entries.windows(2).any(|pair| pair[0].created_turn > pair[1].created_turn) {
            return Err(DecayRefusal::TurnsNotOrdered);
        }
        Ok(Self { entries })
    }

    #[must_use]
    pub fn entries(&self) -> &[OutputEntry<R>] {
        &self.entries
    }

    /// Records an output at `turn` by its handle and overview; refused for a turn before the last one recorded.
    pub fn record(&mut self, turn: u64, source: R, overview: String) -> Result<(), DecayRefusal> {
        if self.entries.last().is_some_and(|last| turn < last.created_turn) {
            return Err(DecayRefusal::TurnsNotOrdered);
        }
        self.entries.push(OutputEntry { source, created_turn: turn, overview, recoverable_only: false });
        Ok(())
    }

    /// A fold landed over turns `first..=last`: their outputs show their stubs from now on. No entry is removed.
    pub fn fold_span(&mut self, first: u64, last: u64) {
        for entry in &mut self.entries {
            if (first..=last).contains(&entry.created_turn) {
                entry.recoverable_only = true;
            }
        }
    }

    /// The views at `turn` of every output recorded by then, in order, with each one's handle.
    pub fn views<E>(
        &self,
        turn: u64,
        policy: DecayPolicy,
        mut clean: impl FnMut(&R, u64) -> Result<bool, E>,
    ) -> Result<Result<Vec<(R, OutputView)>, DecayRefusal>, E> {
        if policy.overview_after_turns > policy.stub_after_turns {
            return Ok(Err(DecayRefusal::TiersReversed));
        }
        let mut views = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.created_turn <= turn) {
            let view = if entry.recoverable_only {
                OutputView::Stub
            } else {
                match policy.view(entry.created_turn, turn, &entry.overview, || clean(&entry.source, entry.created_turn))? {
                    Ok(view) => view,
                    Err(refusal) => return Ok(Err(refusal)),
                }
            };
            views.push((entry.source.clone(), view));
        }
        Ok(Ok(views))
    }
}

/// How much of a stored output of `byte_len` bytes a windowed read of `cap` bytes reads: all of it within the cap,
/// else its first `cap` bytes (`Some(cap)`), then `window_note`. Nothing past the cap is read.
#[must_use]
pub fn window_read(byte_len: u64, cap: usize) -> Option<usize> {
    (byte_len > cap as u64).then_some(cap)
}

/// The note after a windowed head: how much of how much, and the handle that names the whole stored output.
#[must_use]
pub fn window_note(head_len: usize, byte_len: u64, handle: &str) -> String {
    format!("\n[the first {head_len} of {byte_len} bytes; the whole result is stored as {handle}]")
}

#[cfg(test)]
mod tests {
    use super::*;

    type Never = std::convert::Infallible;

    fn clean_yes() -> Result<bool, Never> {
        Ok(true)
    }

    #[test]
    fn an_output_drops_to_its_overview_after_2_turns_and_to_its_stub_after_5() {
        let policy = DecayPolicy::default();
        let view = |turn| policy.view(1, turn, "short overview", clean_yes).unwrap();
        assert_eq!(view(1), Ok(OutputView::Full));
        assert_eq!(view(3), Ok(OutputView::Overview("short overview".to_owned())));
        assert_eq!(view(6), Ok(OutputView::Stub));
    }

    #[test]
    fn fix_9839_a_body_that_may_not_enter_context_is_withheld_and_never_read() {
        let policy = DecayPolicy::default();
        let dirty = || Ok::<_, Never>(false);
        assert_eq!(policy.view(1, 1, "o", dirty).unwrap(), Ok(OutputView::FullWithheld));
        assert_eq!(policy.view(1, 3, "o", dirty).unwrap(), Ok(OutputView::Overview(WITHHELD_MARK.to_owned())));
        let asked = std::cell::Cell::new(false);
        let stub = policy.view(1, 9, "o", || {
            asked.set(true);
            Ok::<_, Never>(true)
        });
        assert_eq!(stub.unwrap(), Ok(OutputView::Stub));
        assert!(!asked.get(), "a stub reads nothing of the body");
    }

    #[test]
    fn reversed_tiers_and_unordered_turns_are_refused() {
        let reversed = DecayPolicy { overview_after_turns: 6, stub_after_turns: 5 };
        assert_eq!(reversed.view(1, 1, "o", clean_yes).unwrap(), Err(DecayRefusal::TiersReversed));
        let mut outputs = WorkingOutputs::default();
        outputs.record(4, "a", "o".to_owned()).expect("recorded");
        assert_eq!(outputs.record(3, "b", "o".to_owned()), Err(DecayRefusal::TurnsNotOrdered));
        let unordered = vec![
            OutputEntry { source: "a", created_turn: 4, overview: String::new(), recoverable_only: false },
            OutputEntry { source: "b", created_turn: 3, overview: String::new(), recoverable_only: false },
        ];
        assert_eq!(WorkingOutputs::from_entries(unordered), Err(DecayRefusal::TurnsNotOrdered));
    }

    #[test]
    fn a_folded_span_shows_stubs_even_when_young_and_keeps_every_entry() {
        let mut outputs = WorkingOutputs::default();
        for (turn, source) in [(1, "a"), (2, "b"), (3, "c"), (9, "later")] {
            outputs.record(turn, source, format!("overview {source}")).expect("recorded");
        }
        outputs.fold_span(2, 3);
        let views = outputs.views(3, DecayPolicy::default(), |_, _| Ok::<_, Never>(true)).unwrap().expect("views");
        assert_eq!(
            views,
            vec![("a", OutputView::Overview("overview a".to_owned())), ("b", OutputView::Stub), ("c", OutputView::Stub)]
        );
        assert_eq!(outputs.entries().len(), 4);
    }

    #[test]
    fn fix_314_a_windowed_read_reads_no_byte_past_its_cap() {
        assert_eq!(window_read(10, OUTPUT_WINDOW_BYTES), None);
        assert_eq!(window_read(OUTPUT_WINDOW_BYTES as u64 + 1, OUTPUT_WINDOW_BYTES), Some(OUTPUT_WINDOW_BYTES));
        assert_eq!(window_note(4, 10, "out:1"), "\n[the first 4 of 10 bytes; the whole result is stored as out:1]");
    }
}
