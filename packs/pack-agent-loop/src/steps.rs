//! Where a step row is kept and how a page of steps is cut: values in, values out.

use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;

/// Which of a step's two parts a row holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Opened,
    Closed,
    /// What was recorded of the board the step was sent, beside its closed part.
    Board,
}

/// The key of one part of one step: the run's stored id, `/step/`, the step in 8 big-endian bytes, then `/0`
/// (opened), `/1` (closed) or `/2` (its board).
/// Keys of one run sort by step, the opened part first.
pub fn step_key(run: &Id, step: u64, half: Half) -> RowKey {
    let mut key = run_prefix(run);
    key.extend_from_slice(&step.to_be_bytes());
    key.extend_from_slice(match half {
        Half::Opened => b"/0",
        Half::Closed => b"/1",
        Half::Board => b"/2",
    });
    RowKey { table: kinds::STEP, key }
}

/// The bytes every step row of one run begins with.
pub fn run_prefix(run: &Id) -> Vec<u8> {
    let mut key = run.to_stored().to_vec();
    key.extend_from_slice(b"/step/");
    key
}

/// The page size a read of steps uses: the caller's, else the default; never above the most, never below 1 (a
/// stored 0 reads as 1).
pub fn page_size(asked: Option<u32>, default: i64, most: i64) -> u64 {
    let most = most.max(1) as u64;
    let wanted = asked.map_or(default.max(1) as u64, |size| u64::from(size).max(1));
    wanted.min(most)
}

/// One step of a run as the view gives it: its two parts, each when it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptStep {
    pub step: u64,
    pub opened: Option<crate::forms::StepOpened>,
    pub closed: Option<crate::forms::StepClosed>,
    /// What the step's request took of the run's recorded context; None: the run has none.
    pub context: Option<crate::forms::ContextMade>,
    /// What was recorded of the board it was sent.
    pub board: Option<Vec<u8>>,
}

/// The steps of `run` the view gives, in order. A row that does not read as its form, or that names another run or
/// step than its key, is passed over (it was validated whole at its put; a reader is never handed half a row).
pub fn kept_steps(view: &dyn core_pack_api::rows::store::View, run: &Id) -> Vec<KeptStep> {
    use crate::forms::{StepPart, StepRow};
    let mut steps: Vec<KeptStep> = Vec::new();
    for (_, row) in view.scan(&kinds::STEP, &run_prefix(run)) {
        let Ok(stored) = row.read_in_form::<StepRow>() else { continue };
        if &stored.run != run {
            continue;
        }
        if steps.last().is_none_or(|last| last.step != stored.step) {
            steps.push(KeptStep {
                step: stored.step,
                opened: None,
                closed: None,
                context: None,
                board: None,
            });
        }
        let last = steps.last_mut().expect("pushed above");
        match stored.part {
            StepPart::Opened(opened) => last.opened = Some(opened),
            StepPart::Closed(closed) => last.closed = Some(closed),
            StepPart::OpenedInContext { opened, context } => {
                last.opened = Some(opened);
                last.context = Some(context);
            }
            StepPart::Board(board) => last.board = Some(board),
        }
    }
    steps
}

/// Cuts `text` to at most `most` bytes at a character's boundary.
pub fn cut_to(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
